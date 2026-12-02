//! Benchmarks FlowShip's open speech model (Parakeet TDT 0.6B v3 through
//! transcribe.cpp) on the Swift engine's fixtures, scored the same way as the
//! engine's own `bench` (lowercase words, punctuation ignored).
//!
//! cargo run -p flowship --example asr_bench -- <model.gguf> <fixtures dir>

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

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
            return Ok(body.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0).collect());
        }
        pos += 8 + len + (len & 1);
    }
    Err("no data chunk".into())
}

fn words(s: &str) -> Vec<String> {
    s.to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '\'' { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .map(str::to_string)
        .collect()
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

fn rss_mb() -> Option<f64> {
    let out = std::process::Command::new("ps").args(["-o", "rss=", "-p", &std::process::id().to_string()]).output().ok()?;
    String::from_utf8_lossy(&out.stdout).trim().parse::<f64>().ok().map(|kb| kb / 1024.0)
}

fn main() {
    let mut args = std::env::args().skip(1);
    let (Some(model_path), Some(dir)) = (args.next(), args.next()) else {
        eprintln!("usage: asr_bench <model.gguf> <fixtures dir>");
        std::process::exit(2);
    };
    let t = Instant::now();
    let model = transcribe_cpp::Model::load(Path::new(&model_path)).unwrap_or_else(|e| panic!("load failed: {e}"));
    println!("model loaded in {} ms, rss {:.0} MB", t.elapsed().as_millis(), rss_mb().unwrap_or(0.0));

    let mut wavs: Vec<PathBuf> = fs::read_dir(&dir).expect("fixtures dir").filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.extension().is_some_and(|x| x == "wav")).collect();
    wavs.sort();
    let (mut errors, mut total, mut ms_sum, mut audio_s) = (0usize, 0usize, 0u128, 0.0f64);
    let mut ms_max = 0u128;
    println!("{:<26} {:>6} {:>8} {:>7}  text", "fixture", "WER", "ms", "x real");
    for wav in &wavs {
        let reference = wav.with_extension("txt");
        let Ok(ref_text) = fs::read_to_string(&reference) else { continue };
        if ref_text.chars().any(|c| "áéíóúñ¿¡".contains(c)) {
            println!("{:<26} skipped (not English)", wav.file_stem().unwrap().to_string_lossy());
            continue;
        }
        let samples = read_wav(wav).unwrap_or_else(|e| panic!("{}: {e}", wav.display()));
        let secs = samples.len() as f64 / 16_000.0;
        let t = Instant::now();
        let mut session = model.session().unwrap_or_else(|e| panic!("session: {e}"));
        let options = transcribe_cpp::RunOptions { language: Some("en".into()), ..Default::default() };
        let out = session.run(&samples, &options).unwrap_or_else(|e| panic!("run: {e}"));
        let ms = t.elapsed().as_millis();
        let (r, h) = (words(&ref_text), words(&out.text));
        let e = edit_distance(&r, &h);
        errors += e;
        total += r.len();
        ms_sum += ms;
        ms_max = ms_max.max(ms);
        audio_s += secs;
        println!(
            "{:<26} {:>5.1}% {:>8} {:>6.0}x  {}",
            wav.file_stem().unwrap().to_string_lossy(),
            100.0 * e as f64 / r.len().max(1) as f64,
            ms,
            secs * 1000.0 / ms.max(1) as f64,
            out.text.trim()
        );
    }
    let n = wavs.len().max(1);
    println!(
        "\nTOTAL WER {:.1}% ({errors}/{total} words), latency mean {} ms max {} ms, {:.0}x real time, peak rss {:.0} MB",
        100.0 * errors as f64 / total.max(1) as f64,
        ms_sum / n as u128,
        ms_max,
        audio_s * 1000.0 / ms_sum.max(1) as f64,
        rss_mb().unwrap_or(0.0)
    );
}
