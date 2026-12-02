//! Phonon 31M English through the `ptts` crate (decision D70): five stock
//! voices on one local model.
//!
//! - The model loads the first time a Phonon voice speaks and stays loaded.
//! - Text is tokenized by FlowShip's reader of the checkpoint's own
//!   tokenizer.json (`unigram.rs`), so ptts's `hf` feature stays off.
//! - Audio is streamed to the Swift helper as it is made (`voice.begin`, then
//!   `voice.chunk`), which plays it through AVAudioEngine; a time-pitch unit
//!   applies the pace setting without changing the pitch.
//! - The helper cannot report word timing for raw audio, so the caption
//!   highlight follows an estimate: how far playback is through the audio made
//!   so far, spread over the words by length, with a little extra for pauses.

use super::unigram::Unigram;
use super::{SpeakRequest, VOICE_MODEL_ID};
use crate::engine::Engine;
use crate::state::AppState;
use ptts::checkpoint::{Checkpoint, ResolveOptions};
use ptts::preprocess::Lang;
use ptts::synth::{DeviceKind, Quant, SpeechOptions, Synth};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

/// How fast these voices talk at pace 1, in characters of text per second of
/// audio (measured on the five voices; docs/benchmarks.md). Only used for the
/// caption until the whole reply has been made.
const CHARS_PER_SECOND: f64 = 15.0;
/// How often the caption highlight moves.
const TICK: Duration = Duration::from_millis(50);
/// Audio already waiting is sent together, up to half a second at 24 kHz.
const MAX_BATCH_SAMPLES: usize = 12_000;
const HELPER_WAIT: Duration = Duration::from_secs(5);

static MODEL: Mutex<Option<Arc<Synth>>> = Mutex::new(None);
static LOAD_FAILED: AtomicBool = AtomicBool::new(false);
/// Moves on with every new reply and every stop; generation for an older
/// number winds down at its next piece of audio.
static GENERATION: AtomicU64 = AtomicU64::new(0);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

struct Tokenizer(Unigram);

impl ptts::Tokenizer for Tokenizer {
    fn encode(&self, text: &str) -> xn::Result<Vec<u32>> {
        Ok(self.0.encode(text))
    }

    fn decode(&self, tokens: &[u32]) -> xn::Result<String> {
        Ok(self.0.decode(tokens))
    }
}

/// True after the model failed to load; the Mac voice speaks instead until the
/// model is downloaded again or FlowShip restarts.
pub fn load_failed() -> bool {
    LOAD_FAILED.load(Ordering::SeqCst)
}

/// Stops any generation in progress.
pub fn cancel() {
    GENERATION.fetch_add(1, Ordering::SeqCst);
}

/// Forgets the loaded model, after the files were downloaded again or removed.
pub fn forget() {
    cancel();
    lock(&MODEL).take();
    LOAD_FAILED.store(false, Ordering::SeqCst);
}

fn is_current(generation: u64) -> bool {
    GENERATION.load(Ordering::SeqCst) == generation
}

/// The model's folder when every file is downloaded.
pub fn model_dir(models_dir: &Path) -> Option<PathBuf> {
    crate::models::ready_path(models_dir, VOICE_MODEL_ID)?.parent().map(Path::to_path_buf)
}

/// Loads the model from its folder: config.json, model.q8.gguf, tokenizer.json, voices/.
pub fn load(dir: &Path) -> Result<Synth, String> {
    let checkpoint = Checkpoint::resolve(dir, ResolveOptions { quant: Quant::Q80, weights: None }).map_err(|e| format!("the voice model could not be read: {e}"))?;
    let json = std::fs::read_to_string(dir.join("tokenizer.json")).map_err(|e| format!("the voice tokenizer could not be read: {e}"))?;
    let tokenizer = Unigram::from_json(&json)?;
    let mut synth = checkpoint
        .builder(Lang::En)
        .device(DeviceKind::Cpu)
        .tokenizer(Box::new(Tokenizer(tokenizer)))
        .build()
        .map_err(|e| format!("the voice model could not load: {e}"))?;
    checkpoint.register_voices(&mut synth);
    Ok(synth)
}

/// The loaded model, loading it the first time. Blocking.
fn model(dir: &Path) -> Result<Arc<Synth>, String> {
    let mut slot = lock(&MODEL);
    if let Some(synth) = slot.as_ref() {
        return Ok(synth.clone());
    }
    let started = Instant::now();
    match load(dir) {
        Ok(synth) => {
            log::info!("voice: Phonon loaded in {} ms", started.elapsed().as_millis());
            let synth = Arc::new(synth);
            *slot = Some(synth.clone());
            Ok(synth)
        }
        Err(e) => {
            log::warn!("voice: {e}");
            LOAD_FAILED.store(true, Ordering::SeqCst);
            Err(e)
        }
    }
}

/// Makes speech for `text` in `voice` (a file name under voices/), handing each
/// piece to `send` until it returns false or `generation` is no longer current.
/// Blocking; dropping the stream stops ptts's workers.
pub fn generate(synth: &Synth, text: &str, voice: &str, generation: u64, mut send: impl FnMut(Vec<f32>) -> bool) -> Result<(), String> {
    let options = SpeechOptions::default().voice(voice);
    let stream = synth.stream_with(text, &options).map_err(|e| format!("the voice could not start: {e}"))?;
    for piece in stream {
        if !is_current(generation) {
            break;
        }
        let pcm = piece.map_err(|e| format!("the voice stopped partway: {e}"))?;
        if !send(pcm) {
            break;
        }
    }
    Ok(())
}

/// Mono samples as base64 16-bit little-endian PCM, the form `voice.chunk` takes.
pub fn pcm16_base64(samples: &[f32]) -> String {
    let mut bytes = Vec::with_capacity(samples.len() * 2);
    for sample in samples {
        // `as` saturates, and NaN becomes 0.
        let value = (sample.clamp(-1.0, 1.0) * 32767.0).round() as i16;
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    base64(&bytes)
}

fn base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for group in bytes.chunks(3) {
        let n = (u32::from(group[0]) << 16) | (u32::from(*group.get(1).unwrap_or(&0)) << 8) | u32::from(*group.get(2).unwrap_or(&0));
        out.push(TABLE[(n >> 18) as usize & 63] as char);
        out.push(TABLE[(n >> 12) as usize & 63] as char);
        out.push(if group.len() > 1 { TABLE[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if group.len() > 2 { TABLE[n as usize & 63] as char } else { '=' });
    }
    out
}

/// The words of a reply as UTF-16 ranges, each with a share of the speaking
/// time: its length, plus a little for the pause after commas and sentences.
pub struct Words {
    spans: Vec<[usize; 2]>,
    /// Running total of the shares, at the end of each word.
    ends: Vec<f64>,
}

impl Words {
    pub fn new(text: &str) -> Words {
        let mut words = Words { spans: Vec::new(), ends: Vec::new() };
        let mut unit = 0;
        let mut start: Option<usize> = None;
        let mut chars = 0;
        let mut last = ' ';
        for c in text.chars() {
            if c.is_whitespace() {
                if let Some(s) = start.take() {
                    words.push([s, unit], chars, last);
                }
            } else {
                if start.is_none() {
                    start = Some(unit);
                    chars = 0;
                }
                chars += 1;
                last = c;
            }
            unit += c.len_utf16();
        }
        if let Some(s) = start {
            words.push([s, unit], chars, last);
        }
        words
    }

    fn push(&mut self, span: [usize; 2], chars: usize, last: char) {
        let pause = match last {
            '.' | '!' | '?' => 4.0,
            ',' | ';' | ':' => 2.0,
            _ => 0.0,
        };
        let total = self.ends.last().copied().unwrap_or(0.0);
        self.spans.push(span);
        self.ends.push(total + chars as f64 + 1.0 + pause);
    }

    /// The word being said `fraction` of the way through the reply.
    pub fn at(&self, fraction: f64) -> Option<[usize; 2]> {
        let total = *self.ends.last()?;
        let target = fraction.clamp(0.0, 1.0) * total;
        let i = self.ends.partition_point(|end| *end <= target).min(self.spans.len() - 1);
        Some(self.spans[i])
    }
}

/// How far through the reply playback is (0 to 1). `played` and `made` are
/// seconds of audio; until the last piece is made, the length is estimated
/// from the text, and playback can never be past what was made.
pub fn spoken_fraction(played: f64, made: f64, finished: bool, estimate: f64) -> f64 {
    let position = played.min(made);
    let total = if finished { made } else { made.max(estimate) };
    if total <= 0.0 { 0.0 } else { (position / total).clamp(0.0, 1.0) }
}

#[derive(Default)]
struct Progress {
    /// When the first audio went to the player.
    started: Option<Instant>,
    /// Seconds of audio sent so far.
    made: f64,
    finished: bool,
}

/// What a reply needs from the rest of the app while it plays.
pub struct Hooks {
    /// True while this reply is still the one being spoken.
    pub speaking: Arc<dyn Fn() -> bool + Send + Sync>,
    /// Moves the caption highlight.
    pub range: Arc<dyn Fn([usize; 2]) + Send + Sync>,
}

/// Says one reply. Returns an error only when nothing was played, so the
/// caller can say it with the Mac voice instead; a stop is not an error.
pub async fn speak(app: &AppHandle, request: &SpeakRequest) -> Result<(), String> {
    let state = app.try_state::<AppState>().ok_or("The app is still starting.")?;
    let dir = model_dir(&state.paths.models()).ok_or("The voices are not downloaded.")?;
    let (speaking_app, range_app) = (app.clone(), app.clone());
    let (speaking_token, range_token) = (request.token.clone(), request.token.clone());
    let hooks = Hooks {
        speaking: Arc::new(move || super::is_speaking(&speaking_app, &speaking_token)),
        range: Arc::new(move |range| super::set_range(&range_app, &range_token, range)),
    };
    stream_reply(&state.engine, dir, request, hooks).await
}

/// Loads the model if needed, then makes the reply and streams it to the
/// helper as it is made.
pub async fn stream_reply(engine: &Engine, dir: PathBuf, request: &SpeakRequest, hooks: Hooks) -> Result<(), String> {
    let generation = GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
    let synth = tauri::async_runtime::spawn_blocking(move || model(&dir)).await.map_err(|_| "the voice model could not load".to_string())??;
    if !is_current(generation) {
        return Ok(());
    }
    let sample_rate = f64::from(synth.sample_rate());
    let begin = json!({ "id": request.token, "sampleRate": sample_rate, "rate": request.pace });
    engine.request("voice.begin", begin, HELPER_WAIT).await.map_err(|e| format!("audio output could not start: {e}"))?;

    let (tx, mut rx) = tokio::sync::mpsc::channel::<Vec<f32>>(32);
    let voice = request.voice_id.strip_prefix("phonon-").unwrap_or(&request.voice_id).to_string();
    let text = request.text.clone();
    let worker = tauri::async_runtime::spawn_blocking(move || generate(&synth, &text, &voice, generation, |pcm| tx.blocking_send(pcm).is_ok()));

    let progress = Arc::new(Mutex::new(Progress::default()));
    follow_words(request, progress.clone(), hooks);
    let mut sent = false;
    let mut stopped = false;
    while let Some(mut pcm) = rx.recv().await {
        while pcm.len() < MAX_BATCH_SAMPLES {
            match rx.try_recv() {
                Ok(more) => pcm.extend(more),
                Err(_) => break,
            }
        }
        if !is_current(generation) {
            stopped = true;
            break;
        }
        let chunk = json!({ "id": request.token, "pcm": pcm16_base64(&pcm), "final": false });
        if let Err(e) = engine.request("voice.chunk", chunk, HELPER_WAIT).await {
            // "voice_stopped": Esc, Stop, or a newer reply got there first.
            if e.code() != "voice_stopped" {
                log::info!("voice: the helper did not take the audio ({})", e.code());
            }
            stopped = true;
            break;
        }
        sent = true;
        let mut p = lock(&progress);
        p.made += pcm.len() as f64 / sample_rate;
        p.started.get_or_insert_with(Instant::now);
    }
    // Lets the worker see the receiver is gone if it is still making audio.
    drop(rx);
    let made = worker.await.map_err(|_| "the voice stopped partway".to_string()).and_then(|r| r);
    if stopped || !is_current(generation) {
        return Ok(());
    }
    if let Err(e) = &made {
        if !sent {
            return Err(e.clone());
        }
        log::warn!("voice: {e}");
    }
    lock(&progress).finished = true;
    // The helper reports voiceDone once the last of it has played.
    engine.request("voice.chunk", json!({ "id": request.token, "final": true }), HELPER_WAIT).await.map_err(|e| format!("audio output stopped: {e}"))?;
    Ok(())
}

/// Moves the caption highlight while the reply plays.
fn follow_words(request: &SpeakRequest, progress: Arc<Mutex<Progress>>, hooks: Hooks) {
    let words = Words::new(&request.text);
    let estimate = request.text.chars().count() as f64 / CHARS_PER_SECOND;
    let pace = request.pace;
    tauri::async_runtime::spawn(async move {
        let mut shown = None;
        loop {
            tokio::time::sleep(TICK).await;
            if !(hooks.speaking)() {
                break;
            }
            let (played, made, finished) = {
                let p = lock(&progress);
                let Some(started) = p.started else { continue };
                (started.elapsed().as_secs_f64() * pace, p.made, p.finished)
            };
            let range = words.at(spoken_fraction(played, made, finished, estimate));
            if range != shown
                && let Some(range) = range
            {
                (hooks.range)(range);
                shown = Some(range);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_goes_out_as_base64_pcm16() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
        // 0, full scale up, full scale down (clamped), NaN as silence.
        assert_eq!(pcm16_base64(&[0.0, 1.0, -2.0, f32::NAN]), base64(&[0, 0, 0xFF, 0x7F, 0x01, 0x80, 0, 0]));
    }

    #[test]
    fn words_are_utf16_ranges_weighted_by_length() {
        let words = Words::new("Hi, I'm Flow. \u{1F600} ok");
        assert_eq!(words.spans, vec![[0, 3], [4, 7], [8, 13], [14, 16], [17, 19]]);
        assert_eq!(words.at(0.0), Some([0, 3]));
        assert_eq!(words.at(1.0), Some([17, 19]));
        // "Flow." carries a sentence pause, so it holds longer than "I'm".
        let share = |i: usize| words.ends[i] - if i == 0 { 0.0 } else { words.ends[i - 1] };
        assert!(share(2) > share(1));
        assert_eq!(Words::new("   ").at(0.5), None);
    }

    #[test]
    fn the_highlight_never_runs_ahead_of_the_audio() {
        // Nothing made yet.
        assert_eq!(spoken_fraction(1.0, 0.0, false, 4.0), 0.0);
        // Two of an estimated four seconds made, three played: held at what was made.
        assert_eq!(spoken_fraction(3.0, 2.0, false, 4.0), 0.5);
        // Finished at three seconds: the real length replaces the estimate.
        assert_eq!(spoken_fraction(1.5, 3.0, true, 4.0), 0.5);
        assert_eq!(spoken_fraction(9.0, 3.0, true, 4.0), 1.0);
    }

    /// Loads the real model and makes speech, to measure it on this machine.
    /// Needs the downloaded files: set FLOWSHIP_PHONON_DIR to the model folder.
    /// `cargo test -p flowship phonon_benchmark -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn phonon_benchmark() {
        let dir = PathBuf::from(std::env::var("FLOWSHIP_PHONON_DIR").expect("FLOWSHIP_PHONON_DIR"));
        let started = Instant::now();
        let synth = load(&dir).unwrap();
        let load_ms = started.elapsed().as_secs_f64() * 1000.0;
        let rate = f64::from(synth.sample_rate());
        println!("load {load_ms:.0} ms, {} Hz, voices {:?}", synth.sample_rate(), synth.voices());
        let lines = [
            "Here's my plan: find your default browser, pick a trusted ad blocker for it, and open its store page.",
            crate::voice::SAMPLE_LINE,
        ];
        // FLOWSHIP_PHONON_VOICES picks voices (comma separated; empty for none).
        let voices = std::env::var("FLOWSHIP_PHONON_VOICES").unwrap_or_else(|_| "hadley,preston,hugh,bryony,zoey".into());
        for voice in voices.split(',').filter(|v| !v.is_empty()) {
            for (n, text) in lines.iter().enumerate() {
                let generation = GENERATION.load(Ordering::SeqCst);
                let started = Instant::now();
                let mut first = None;
                let mut samples: Vec<f32> = Vec::new();
                generate(&synth, text, voice, generation, |pcm| {
                    first.get_or_insert_with(|| started.elapsed().as_secs_f64() * 1000.0);
                    samples.extend(pcm);
                    true
                })
                .unwrap();
                let total = started.elapsed().as_secs_f64();
                let seconds = samples.len() as f64 / rate;
                let peak = samples.iter().fold(0.0f32, |m, s| m.max(s.abs()));
                let rms = (samples.iter().map(|s| f64::from(*s) * f64::from(*s)).sum::<f64>() / samples.len().max(1) as f64).sqrt();
                println!(
                    "{voice} line {n}: first audio {:.0} ms, {seconds:.2} s of audio in {total:.2} s (RTF {:.3}), {:.1} chars/s, peak {peak:.2}, rms {rms:.3}",
                    first.unwrap_or(f64::NAN),
                    total / seconds,
                    text.chars().count() as f64 / seconds,
                );
                assert!(seconds > 1.0 && rms > 0.01, "{voice} made no real audio");
                // To listen, or to check the words with a recognizer.
                if let Some(out) = std::env::var_os("FLOWSHIP_PHONON_WAV_DIR") {
                    ptts::wav::write_wav_file(PathBuf::from(out).join(format!("{voice}-{n}.wav")), &samples, synth.sample_rate()).unwrap();
                }
            }
        }
    }

    /// Memory with the model loaded, after speaking, and after it is dropped
    /// again (what unloading when idle gives back).
    #[test]
    #[ignore]
    fn phonon_memory() {
        let rss = || {
            let out = std::process::Command::new("ps").args(["-o", "rss=", "-p", &std::process::id().to_string()]).output().unwrap();
            String::from_utf8_lossy(&out.stdout).trim().parse::<u64>().unwrap() / 1024
        };
        let dir = PathBuf::from(std::env::var("FLOWSHIP_PHONON_DIR").expect("FLOWSHIP_PHONON_DIR"));
        println!("before: {} MB", rss());
        let synth = load(&dir).unwrap();
        println!("loaded: {} MB", rss());
        let generation = GENERATION.load(Ordering::SeqCst);
        generate(&synth, crate::voice::SAMPLE_LINE, "hadley", generation, |_| true).unwrap();
        println!("after one reply: {} MB", rss());
        generate(&synth, crate::voice::SAMPLE_LINE, "hadley", generation, |_| true).unwrap();
        println!("after two replies: {} MB", rss());
        drop(synth);
        std::thread::sleep(Duration::from_millis(500));
        println!("dropped: {} MB", rss());
        let synth = load(&dir).unwrap();
        generate(&synth, crate::voice::SAMPLE_LINE, "hadley", generation, |_| true).unwrap();
        println!("loaded and spoke again: {} MB", rss());
    }

    /// The whole path a reply takes in FlowShip: model, generation, the real
    /// Swift helper, playback (it is audible), the caption clock, and a stop
    /// partway through. Needs FLOWSHIP_PHONON_DIR and FLOWSHIP_ENGINE_PATH (a
    /// built flowship-engine).
    /// `cargo test -p flowship phonon_plays_through_the_helper -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn phonon_plays_through_the_helper() {
        use tokio::sync::broadcast::Receiver;
        let dir = PathBuf::from(std::env::var("FLOWSHIP_PHONON_DIR").expect("FLOWSHIP_PHONON_DIR"));
        assert!(std::env::var_os("FLOWSHIP_ENGINE_PATH").is_some(), "set FLOWSHIP_ENGINE_PATH");
        async fn wait_for(events: &mut Receiver<crate::engine::EngineEvent>, token: &str, names: &[&str]) -> String {
            loop {
                let event = tokio::time::timeout(Duration::from_secs(20), events.recv()).await.expect("no event").expect("events closed");
                if event.data.get("id").and_then(serde_json::Value::as_str) == Some(token) && names.contains(&event.name.as_str()) {
                    return event.name;
                }
            }
        }
        let hooks = |speaking: &Arc<AtomicBool>, ranges: &Arc<Mutex<Vec<[usize; 2]>>>| {
            let (speaking, ranges) = (speaking.clone(), ranges.clone());
            Hooks { speaking: Arc::new(move || speaking.load(Ordering::SeqCst)), range: Arc::new(move |r| lock(&ranges).push(r)) }
        };
        tauri::async_runtime::block_on(async move {
            let engine = Engine::start(std::env::temp_dir());
            let mut events = engine.subscribe();

            // A whole reply, from a cold start (the model is not loaded yet).
            let text = "Here's my plan: find your default browser, pick a trusted ad blocker for it, and open its store page.";
            let request = SpeakRequest { token: "e2e-1".into(), text: text.into(), pace: 1.0, voice_id: "phonon-hadley".into() };
            let (speaking, ranges) = (Arc::new(AtomicBool::new(true)), Arc::new(Mutex::new(Vec::new())));
            let started = Instant::now();
            let reply = tokio::spawn({
                let (engine, dir, hooks) = (engine.clone(), dir.clone(), hooks(&speaking, &ranges));
                async move { stream_reply(&engine, dir, &request, hooks).await }
            });
            assert_eq!(wait_for(&mut events, "e2e-1", &["voiceStart"]).await, "voiceStart");
            let first_audio = started.elapsed();
            reply.await.unwrap().unwrap();
            let all_sent = started.elapsed();
            assert_eq!(wait_for(&mut events, "e2e-1", &["voiceDone", "voiceStopped"]).await, "voiceDone");
            let done = started.elapsed();
            speaking.store(false, Ordering::SeqCst);
            let shown = lock(&ranges).clone();
            println!(
                "cold reply: first audio playing after {} ms, all audio made and sent after {} ms, done after {} ms, {} caption moves",
                first_audio.as_millis(),
                all_sent.as_millis(),
                done.as_millis(),
                shown.len()
            );
            assert!(shown.len() > 5, "the caption should follow the words");
            assert!(shown.windows(2).all(|w| w[0][0] < w[1][0]), "the caption only moves forward");

            // A second reply at pace 1.2, warm, stopped 1.5 s in the way Esc stops it.
            let request = SpeakRequest { token: "e2e-2".into(), text: crate::voice::SAMPLE_LINE.into(), pace: 1.2, voice_id: "phonon-zoey".into() };
            let (speaking, ranges) = (Arc::new(AtomicBool::new(true)), Arc::new(Mutex::new(Vec::new())));
            let started = Instant::now();
            let reply = tokio::spawn({
                let (engine, dir, hooks) = (engine.clone(), dir.clone(), hooks(&speaking, &ranges));
                async move { stream_reply(&engine, dir, &request, hooks).await }
            });
            wait_for(&mut events, "e2e-2", &["voiceStart"]).await;
            let first_audio = started.elapsed();
            tokio::time::sleep(Duration::from_millis(1500)).await;
            cancel();
            engine.request("voice.stop", json!({}), HELPER_WAIT).await.unwrap();
            assert_eq!(wait_for(&mut events, "e2e-2", &["voiceDone", "voiceStopped"]).await, "voiceStopped");
            let stopped = started.elapsed();
            speaking.store(false, Ordering::SeqCst);
            reply.await.unwrap().unwrap();
            println!("warm reply: first audio playing after {} ms, stopped after {} ms", first_audio.as_millis(), stopped.as_millis());
            engine.shutdown();
        });
    }
}
