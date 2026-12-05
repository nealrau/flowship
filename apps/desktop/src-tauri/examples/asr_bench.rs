//! Benchmarks an open speech model (Parakeet, Whisper) through transcribe.cpp
//! on the Swift engine's fixtures, scored the same way as the engine's own
//! `bench` (lowercase words, punctuation ignored).
//!
//! What it reports, for the English fixtures:
//! - WER without context, and with each fixture's `.context` terms passed as
//!   vocabulary (FlowShip passes names from context and dictionary terms the
//!   same way) where the model supports it;
//! - stop-to-text latency, mean and max: a cold pass (the first runs after
//!   loading, the very first one included) and a warm pass. The timed part is
//!   what FlowShip does after the key is released: the voice-activity gate and
//!   trim (with `--vad`) and the model run, on one session kept open;
//! - load time, resident memory (peak and after loading) and the physical
//!   footprint (what Activity Monitor calls Memory; mapped weights the system
//!   can drop do not count there).
//!
//! Fixtures in a language the model lists (Spanish for Parakeet v3) are scored
//! on their own. With `--vad`, silence and noise are checked too.
//!
//! `--warmup` first runs the model on two short clips of quiet noise, the way
//! FlowShip warms a model it has just loaded, so the cold pass shows what a
//! first dictation costs after that. `--unload` ends with what dropping the
//! model gives back and what loading it again costs (an idle unload).
//!
//! cargo run -p flowship --example asr_bench -- <model.gguf> <fixtures dir> [--vad <silero.gguf>] [--warmup] [--unload]

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;
use transcribe_cpp::{Feature, Model, RunOptions, Session, TimestampKind, VadOptions, VadSession};

fn read_wav(path: &Path) -> Result<Vec<f32>, String> {
    let bytes = fs::read(path).map_err(|e| e.to_string())?;
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("not a WAV file".into());
    }
    let (mut pos, mut channels, mut rate, mut bits) = (12usize, 0u16, 0u32, 0u16);
    while pos + 8 <= bytes.len() {
        let id = &bytes[pos..pos + 4];
        let len = u32::from_le_bytes(bytes[pos + 4..pos + 8].try_into().unwrap()) as usize;
        let body = &bytes[pos + 8..(pos + 8 + len).min(bytes.len())];
        if id == b"fmt " {
            channels = u16::from_le_bytes([body[2], body[3]]);
            rate = u32::from_le_bytes(body[4..8].try_into().unwrap());
            bits = u16::from_le_bytes([body[14], body[15]]);
        } else if id == b"data" {
            if channels != 1 || rate != 16_000 || bits != 16 {
                return Err(format!("expected 16 kHz mono 16-bit, got {rate} Hz {channels} ch {bits} bit"));
            }
            return Ok(body.as_chunks::<2>().0.iter().map(|c| i16::from_le_bytes(*c) as f32 / 32768.0).collect());
        }
        pos += 8 + len + (len & 1);
    }
    Err("no data chunk".into())
}

fn words(s: &str) -> Vec<String> {
    s.to_lowercase().chars().filter(|c| *c != '\'' && *c != '\u{2019}').map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect::<String>().split_whitespace().map(str::to_string).collect()
}

/// The same words with small numbers written as digits ("three" and "3" are
/// one word), for a second score that ignores number style.
fn numbers_as_digits(words: &[String]) -> Vec<String> {
    const NUMBERS: [&str; 21] = [
        "zero",
        "one",
        "two",
        "three",
        "four",
        "five",
        "six",
        "seven",
        "eight",
        "nine",
        "ten",
        "eleven",
        "twelve",
        "thirteen",
        "fourteen",
        "fifteen",
        "sixteen",
        "seventeen",
        "eighteen",
        "nineteen",
        "twenty",
    ];
    words.iter().map(|w| NUMBERS.iter().position(|n| n == w).map(|i| i.to_string()).unwrap_or_else(|| w.clone())).collect()
}

fn edit_distance(a: &[String], b: &[String]) -> usize {
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut cur = vec![i; b.len() + 1];
        for j in 1..=b.len() {
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + usize::from(a[i - 1] != b[j - 1]));
        }
        prev = cur;
    }
    prev[b.len()]
}

/* ---------------------------------------------------------------- memory */

#[repr(C)]
#[derive(Default)]
struct RusageInfoV4 {
    ri_uuid: [u8; 16],
    ri_user_time: u64,
    ri_system_time: u64,
    ri_pkg_idle_wkups: u64,
    ri_interrupt_wkups: u64,
    ri_pageins: u64,
    ri_wired_size: u64,
    ri_resident_size: u64,
    ri_phys_footprint: u64,
    ri_proc_start_abstime: u64,
    ri_proc_exit_abstime: u64,
    ri_child_user_time: u64,
    ri_child_system_time: u64,
    ri_child_pkg_idle_wkups: u64,
    ri_child_interrupt_wkups: u64,
    ri_child_pageins: u64,
    ri_child_elapsed_abstime: u64,
    ri_diskio_bytesread: u64,
    ri_diskio_byteswritten: u64,
    ri_cpu_time_qos_default: u64,
    ri_cpu_time_qos_maintenance: u64,
    ri_cpu_time_qos_background: u64,
    ri_cpu_time_qos_utility: u64,
    ri_cpu_time_qos_legacy: u64,
    ri_cpu_time_qos_user_initiated: u64,
    ri_cpu_time_qos_user_interactive: u64,
    ri_billed_system_time: u64,
    ri_serviced_system_time: u64,
    ri_logical_writes: u64,
    ri_lifetime_max_phys_footprint: u64,
    ri_instructions: u64,
    ri_cycles: u64,
    ri_billed_energy: u64,
    ri_serviced_energy: u64,
    ri_interval_max_phys_footprint: u64,
    ri_runnable_time: u64,
}

#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn proc_pid_rusage(pid: i32, flavor: i32, buffer: *mut RusageInfoV4) -> i32;
}

/// (resident MB, footprint MB, peak footprint MB) of this process.
#[cfg(target_os = "macos")]
fn memory() -> (f64, f64, f64) {
    let mut info = RusageInfoV4::default();
    let ok = unsafe { proc_pid_rusage(std::process::id() as i32, 4, &mut info) } == 0;
    let mb = |b: u64| b as f64 / 1_048_576.0;
    if ok { (mb(info.ri_resident_size), mb(info.ri_phys_footprint), mb(info.ri_lifetime_max_phys_footprint)) } else { (0.0, 0.0, 0.0) }
}

#[cfg(not(target_os = "macos"))]
fn memory() -> (f64, f64, f64) {
    (0.0, 0.0, 0.0)
}

/// Peak resident memory of this process in MB (getrusage's ru_maxrss: bytes on macOS).
#[cfg(target_os = "macos")]
fn peak_resident_mb() -> f64 {
    #[repr(C)]
    #[derive(Default)]
    struct Rusage {
        utime: [i64; 2],
        stime: [i64; 2],
        maxrss: i64,
        rest: [i64; 13],
    }
    unsafe extern "C" {
        fn getrusage(who: i32, usage: *mut Rusage) -> i32;
    }
    let mut r = Rusage::default();
    if unsafe { getrusage(0, &mut r) } == 0 { r.maxrss as f64 / 1_048_576.0 } else { 0.0 }
}

#[cfg(not(target_os = "macos"))]
fn peak_resident_mb() -> f64 {
    0.0
}

/* ------------------------------------------------------------- the gate */

/// What FlowShip does with a finished recording before the model sees it:
/// no speech, no run; otherwise the leading and trailing silence goes.
fn gate(vad: &mut VadSession, samples: &[f32]) -> Option<(usize, usize)> {
    let options = VadOptions { threshold: 0.5, min_speech_ms: 90, min_silence_ms: 100, speech_pad_ms: 30, ..Default::default() };
    let result = vad.run(samples, &options).unwrap_or_else(|e| panic!("vad: {e}"));
    let first = result.segments.first()?;
    let last = result.segments.last()?;
    // Keep a quarter second on each side so no word edge is clipped.
    const MARGIN: usize = 4_000;
    let start = (first.start_sample.max(0) as usize).saturating_sub(MARGIN);
    let end = ((last.end_sample.max(0) as usize) + MARGIN).min(samples.len());
    (end > start).then_some((start, end))
}

struct Fixture {
    name: String,
    samples: Vec<f32>,
    reference: String,
    context: Vec<String>,
    language: String,
}

fn fixtures(dir: &str) -> Vec<Fixture> {
    let mut wavs: Vec<PathBuf> = fs::read_dir(dir).expect("fixtures dir").filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.extension().is_some_and(|x| x == "wav")).collect();
    wavs.sort();
    wavs.into_iter()
        .filter_map(|wav| {
            let reference = fs::read_to_string(wav.with_extension("txt")).ok()?;
            let context = fs::read_to_string(wav.with_extension("context")).map(|c| c.split(',').map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).collect()).unwrap_or_default();
            let name = wav.file_stem().unwrap().to_string_lossy().to_string();
            // "08-spanish.es-ES" names its locale; the rest are English.
            let language = name.split_once('.').map(|(_, l)| l.split('-').next().unwrap_or("en").to_string()).unwrap_or_else(|| "en".into());
            let samples = read_wav(&wav).unwrap_or_else(|e| panic!("{}: {e}", wav.display()));
            Some(Fixture { name, samples, reference: reference.trim().to_string(), context, language })
        })
        .collect()
}

struct Run {
    ms: f64,
    text: String,
}

fn transcribe(session: &mut Session, vad: Option<&mut VadSession>, samples: &[f32], language: &str, vocabulary: &[String]) -> Run {
    let t = Instant::now();
    let range = match vad {
        Some(vad) => gate(vad, samples),
        None => Some((0, samples.len())),
    };
    let text = match range {
        None => String::new(),
        Some((start, end)) => {
            // Text only, as FlowShip asks for it: no timestamps to align.
            let timestamps = if std::env::var_os("ASR_BENCH_TIMESTAMPS").is_some() { TimestampKind::Auto } else { TimestampKind::None };
            let options = RunOptions { language: Some(language.into()), vocabulary: vocabulary.to_vec(), timestamps, ..Default::default() };
            session.run(&samples[start..end], &options).unwrap_or_else(|e| panic!("run: {e}")).text.trim().to_string()
        }
    };
    Run { ms: t.elapsed().as_secs_f64() * 1000.0, text }
}

fn wer(fixtures: &[&Fixture], runs: &[Run], digits: bool) -> (usize, usize) {
    fixtures.iter().zip(runs).fold((0, 0), |(e, n), (f, r)| {
        let (mut reference, mut heard) = (words(&f.reference), words(&r.text));
        if digits {
            (reference, heard) = (numbers_as_digits(&reference), numbers_as_digits(&heard));
        }
        (e + edit_distance(&reference, &heard), n + reference.len())
    })
}

fn stats(runs: &[Run]) -> (f64, f64) {
    let mean = runs.iter().map(|r| r.ms).sum::<f64>() / runs.len().max(1) as f64;
    let max = runs.iter().map(|r| r.ms).fold(0.0, f64::max);
    (mean, max)
}

fn main() {
    let mut args = std::env::args().skip(1);
    let (Some(model_path), Some(dir)) = (args.next(), args.next()) else {
        eprintln!("usage: asr_bench <model.gguf> <fixtures dir> [--vad <silero.gguf>] [--warmup] [--unload]");
        std::process::exit(2);
    };
    let (mut vad_path, mut warmup, mut unload) = (None, false, false);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--vad" => vad_path = args.next(),
            "--warmup" => warmup = true,
            "--unload" => unload = true,
            other => panic!("unknown option {other}"),
        }
    }
    let fixtures = fixtures(&dir);
    let english: Vec<&Fixture> = fixtures.iter().filter(|f| f.language == "en").collect();
    let (rss0, fp0, _) = memory();
    println!("before loading: resident {rss0:.0} MB, footprint {fp0:.0} MB");

    let t = Instant::now();
    let model = Model::load(Path::new(&model_path)).unwrap_or_else(|e| panic!("load failed: {e}"));
    let load_ms = t.elapsed().as_secs_f64() * 1000.0;
    let t = Instant::now();
    let mut session = model.session().unwrap_or_else(|e| panic!("session: {e}"));
    let session_ms = t.elapsed().as_secs_f64() * 1000.0;
    let caps = model.capabilities().unwrap_or_else(|e| panic!("capabilities: {e}"));
    let vocabulary = model.supports(Feature::Vocabulary);
    let (rss1, fp1, _) = memory();
    println!(
        "{} ({} {}), backend {}, {} languages, vocabulary {}\nloaded in {load_ms:.0} ms, session in {session_ms:.0} ms; resident {rss1:.0} MB, footprint {fp1:.0} MB",
        Path::new(&model_path).file_name().unwrap().to_string_lossy(),
        model.arch(),
        model.variant(),
        model.backend(),
        caps.languages.len(),
        if vocabulary { "yes" } else { "no" },
    );

    let mut vad = vad_path.as_ref().map(|p| {
        let t = Instant::now();
        let m = Model::load(Path::new(p)).unwrap_or_else(|e| panic!("vad load failed: {e}"));
        let session = m.vad_session().unwrap_or_else(|e| panic!("vad session: {e}"));
        println!("voice-activity gate loaded in {:.0} ms", t.elapsed().as_secs_f64() * 1000.0);
        (m, session)
    });

    if warmup {
        let t = Instant::now();
        warm_up(&mut session);
        println!("warm-up (1 s and 8 s of quiet noise) took {:.0} ms", t.elapsed().as_secs_f64() * 1000.0);
    }

    let pass = |label: &str, with_context: bool, session: &mut Session, vad: &mut Option<(Model, VadSession)>| -> Vec<Run> {
        let runs: Vec<Run> = english
            .iter()
            .map(|f| {
                let terms: &[String] = if with_context && vocabulary { &f.context } else { &[] };
                transcribe(session, vad.as_mut().map(|(_, s)| s), &f.samples, "en", terms)
            })
            .collect();
        println!("\n{label}\n{:<24} {:>6} {:>8}  text", "fixture", "WER", "ms");
        for (f, r) in english.iter().zip(&runs) {
            let (reference, heard) = (words(&f.reference), words(&r.text));
            println!("{:<24} {:>5.1}% {:>8.0}  {}", f.name, 100.0 * edit_distance(&reference, &heard) as f64 / reference.len().max(1) as f64, r.ms, r.text);
        }
        runs
    };
    let cold = pass("cold pass (first runs after loading, no context)", false, &mut session, &mut vad);
    // Three warm passes; a busy machine shows up as outliers, so the median is printed too.
    let mut warm = pass("warm pass (no context)", false, &mut session, &mut vad);
    for _ in 0..2 {
        let more = english.iter().map(|f| transcribe(&mut session, vad.as_mut().map(|(_, s)| s), &f.samples, "en", &[])).collect::<Vec<_>>();
        warm.extend(more);
    }
    let context = vocabulary.then(|| pass("warm pass with each fixture's context as vocabulary", true, &mut session, &mut vad));

    // Other languages the model lists, scored on their own.
    let mut other = Vec::new();
    for f in fixtures.iter().filter(|f| f.language != "en") {
        if caps.languages.iter().any(|l| l == &f.language) {
            let r = transcribe(&mut session, vad.as_mut().map(|(_, s)| s), &f.samples, &f.language, &[]);
            let (reference, heard) = (words(&f.reference), words(&r.text));
            let e = edit_distance(&reference, &heard);
            println!("\n{} ({}): {:.1}% ({e}/{} words), {:.0} ms: {}", f.name, f.language, 100.0 * e as f64 / reference.len() as f64, reference.len(), r.ms, r.text);
            other.push((e, reference.len()));
        } else {
            println!("\n{} skipped: the model does not list {:?}", f.name, f.language);
        }
    }

    // Silence and noise: what the gate does, and what the model says without it.
    if let Some((_, gate_session)) = vad.as_mut() {
        println!("\nsilence and noise (2 s each)");
        let mut seed = 0x2545_f491_u32;
        let mut noise = |level: f32| -> Vec<f32> {
            (0..32_000)
                .map(|_| {
                    seed ^= seed << 13;
                    seed ^= seed >> 17;
                    seed ^= seed << 5;
                    (seed as f32 / u32::MAX as f32 * 2.0 - 1.0) * level
                })
                .collect()
        };
        let cases = [("digital silence", vec![0.0f32; 32_000]), ("noise at -60 dBFS", noise(0.001 * 1.732)), ("noise at -40 dBFS", noise(0.01 * 1.732)), ("noise at -30 dBFS", noise(0.0316 * 1.732))];
        for (label, samples) in cases {
            let t = Instant::now();
            let gated = gate(gate_session, &samples);
            let gate_ms = t.elapsed().as_secs_f64() * 1000.0;
            let raw = transcribe(&mut session, None, &samples, "en", &[]);
            println!("{label:<20} gate: {} in {gate_ms:.1} ms; the model alone heard {:?}", if gated.is_some() { "speech" } else { "no speech" }, raw.text);
        }
        // What the gate costs and trims on the fixtures.
        let mut kept = 0usize;
        let mut total = 0usize;
        let mut gate_ms = 0.0;
        for f in &english {
            let t = Instant::now();
            let range = gate(gate_session, &f.samples);
            gate_ms += t.elapsed().as_secs_f64() * 1000.0;
            total += f.samples.len();
            if let Some((s, e)) = range {
                kept += e - s;
            } else {
                println!("the gate found no speech in {}", f.name);
            }
        }
        println!("gate on the fixtures: {:.1} ms mean, kept {:.0}% of the audio", gate_ms / english.len() as f64, 100.0 * kept as f64 / total as f64);
    }

    let (e, n) = wer(&english, &warm[..english.len()], false);
    let (ed, _) = wer(&english, &warm[..english.len()], true);
    let (cold_mean, cold_max) = stats(&cold);
    let (warm_mean, warm_max) = stats(&warm);
    let audio_s: f64 = english.iter().map(|f| f.samples.len() as f64 / 16_000.0).sum();
    let (rss, fp, fp_peak) = memory();
    println!("\nSUMMARY {}", Path::new(&model_path).file_name().unwrap().to_string_lossy());
    println!("WER {:.1}% ({e}/{n} words) without context; {:.1}% ({ed}) with small numbers as digits on both sides", 100.0 * e as f64 / n.max(1) as f64, 100.0 * ed as f64 / n.max(1) as f64);
    if let Some(runs) = &context {
        let (e, n) = wer(&english, runs, false);
        let (ed, _) = wer(&english, runs, true);
        let (mean, max) = stats(runs);
        println!(
            "WER {:.1}% ({e}/{n} words) with context as vocabulary; {:.1}% ({ed}) with numbers as digits (warm {mean:.0} ms mean, {max:.0} ms max)",
            100.0 * e as f64 / n.max(1) as f64,
            100.0 * ed as f64 / n.max(1) as f64
        );
    }
    for (e, n) in other {
        println!("other language: {e}/{n} words wrong");
    }
    println!("first run after loading {:.0} ms", cold.first().map(|r| r.ms).unwrap_or(0.0));
    println!("stop to text, cold pass: mean {cold_mean:.0} ms, max {cold_max:.0} ms");
    let mut sorted: Vec<f64> = warm.iter().map(|r| r.ms).collect();
    sorted.sort_by(f64::total_cmp);
    println!(
        "stop to text, warm (3 passes, {} runs): mean {warm_mean:.0} ms, median {:.0} ms, max {warm_max:.0} ms ({:.0}x real time)",
        warm.len(),
        sorted[sorted.len() / 2],
        3.0 * audio_s * 1000.0 / warm.iter().map(|r| r.ms).sum::<f64>()
    );
    println!("load {load_ms:.0} ms (+ session {session_ms:.0} ms)");
    println!("memory: resident now {rss:.0} MB, peak resident {:.0} MB; footprint now {fp:.0} MB, peak footprint {fp_peak:.0} MB", peak_resident_mb());

    if unload {
        drop(session);
        drop(model);
        std::thread::sleep(std::time::Duration::from_millis(500));
        let (rss_u, fp_u, _) = memory();
        println!("unloaded: resident {rss_u:.0} MB, footprint {fp_u:.0} MB (gave back {:.0} MB of footprint)", fp - fp_u);
        let t = Instant::now();
        let model = Model::load(Path::new(&model_path)).unwrap_or_else(|e| panic!("load failed: {e}"));
        let mut session = model.session().unwrap_or_else(|e| panic!("session: {e}"));
        let reload_ms = t.elapsed().as_secs_f64() * 1000.0;
        let first = english.first().map(|f| transcribe(&mut session, None, &f.samples, "en", &[]));
        println!(
            "loaded again in {reload_ms:.0} ms; first run after that {:.0} ms (so load plus run: {:.0} ms)",
            first.as_ref().map(|r| r.ms).unwrap_or(0.0),
            reload_ms + first.as_ref().map(|r| r.ms).unwrap_or(0.0)
        );
    }
}

/// What FlowShip runs once after loading a model: a short and a longer clip,
/// so the GPU kernels the first dictation needs are ready before it.
fn warm_up(session: &mut Session) {
    let mut seed = 0x9e37_79b9_u32;
    for seconds in [1usize, 8] {
        let clip: Vec<f32> = (0..seconds * 16_000)
            .map(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                (seed as f32 / u32::MAX as f32 - 0.5) * 0.002
            })
            .collect();
        let _ = session.run(&clip, &RunOptions { language: None, ..Default::default() });
    }
}
