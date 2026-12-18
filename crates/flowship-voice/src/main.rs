//! `flowship-voice`: FlowShip's Phonon voice worker (decisions D70 and D73).
//!
//! FlowShip starts it the first time a Phonon voice speaks, streams each
//! reply's audio from it, and closes it after a quiet spell, so the model's
//! memory goes back to the system. Inside FlowShip's own process, dropping
//! the model gave none of it back (docs/benchmarks.md).
//!
//! Protocol: one JSON object per line on stdin and stdout, like
//! flowship-engine (docs/engine-protocol.md). Logs go to stderr.
//!
//! | Request | Result |
//! |---|---|
//! | `{"id":1,"method":"load","params":{"dir":"<model folder>"}}` | `{sampleRate, voices, loadMs}` |
//! | `{"id":2,"method":"speak","params":{"text":"...","voice":"hadley"}}` | `{samples, stopped}`, after its `audio` events |
//! | the same with any of `temperature`, `pitch`, `range`, `dynamics`, `gain`, `center` | the reply shaped (below) |
//! | `{"id":3,"method":"stop","params":{"id":2}}` | `{}`; reply 2, if it is still being made, ends at its next piece (without `id`, whatever is being made) |
//! | `{"id":4,"method":"shutdown"}` | `{}`, then the process exits; so does closing stdin |
//!
//! While a reply is made, `{"event":"audio","data":{"id":2,"pcm":"<base64>","samples":1920}}`
//! carries each piece as 16-bit little-endian mono at `sampleRate`. A new
//! `speak` ends the one before it. Errors are `{"id":..,"error":{code, message}}`.
//!
//! How a reply sounds (docs/voices.md). Every one is optional, and without
//! them a reply is exactly what the model makes:
//!
//! | Param | Meaning |
//! |---|---|
//! | `temperature` | The model's sampling temperature, 0 to 1.2 (0.3 when missing): how much each moment may vary |
//! | `pitch` | Semitones up or down. The audio gets shorter or longer by the same factor, so play it at pace / 2^(pitch/12) |
//! | `range` | How far the melody moves: 1 as made, less flatter, more livelier |
//! | `dynamics` | How far the loudness moves: 1 as made |
//! | `gain` | Volume, 0 to 2: 1 as made |
//! | `center` | The voice's middle pitch in Hz, so `range` is right from the first word |
//! | `trim` | True takes the model's silence off both ends, so sound starts sooner |
//! | `pauses` | How long the pauses between clauses last, 1 to 2: 1 as made |
//! | `pauseAfterMs` | Silence after the last sound, before the next sentence |

mod pauses;
mod shape;
mod unigram;

use pauses::{Pacer, Pauses};
use ptts::checkpoint::{Checkpoint, ResolveOptions};
use ptts::preprocess::Lang;
use ptts::synth::{DeviceKind, Quant, SpeechOptions, Synth};
use serde_json::{Value, json};
use shape::{Shape, Shaper};
use std::io::{BufRead, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// xn keeps packed copies of the weights for its matrix multiplies, 256 MB by
/// default, and never lets them go: over ten replies that took the worker from
/// about 300 MB to about 600 MB without making it faster. A small budget keeps
/// the copies that matter (docs/benchmarks.md).
const PACKED_CACHE_MB: &str = "32";

struct Tokenizer(unigram::Unigram);

impl ptts::Tokenizer for Tokenizer {
    fn encode(&self, text: &str) -> xn::Result<Vec<u32>> {
        Ok(self.0.encode(text))
    }

    fn decode(&self, tokens: &[u32]) -> xn::Result<String> {
        Ok(self.0.decode(tokens))
    }
}

/// The only writer of stdout. Lines never interleave; once FlowShip is gone
/// there is nobody to talk to, so the process exits.
struct Output(Mutex<std::io::Stdout>);

impl Output {
    fn send(&self, value: &Value) {
        let mut out = self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if writeln!(out, "{value}").and_then(|()| out.flush()).is_err() {
            std::process::exit(0);
        }
    }

    fn respond(&self, id: &Value, result: Value) {
        self.send(&json!({ "id": id, "result": result }));
    }

    fn fail(&self, id: &Value, code: &str, message: &str) {
        self.send(&json!({ "id": id, "error": { "code": code, "message": message } }));
    }

    fn event(&self, name: &str, data: Value) {
        self.send(&json!({ "event": name, "data": data }));
    }
}

/// Loads the model from its folder: config.json, model.q8.gguf, tokenizer.json, voices/.
pub fn load(dir: &Path) -> Result<Synth, String> {
    let checkpoint = Checkpoint::resolve(dir, ResolveOptions { quant: Quant::Q80, weights: None }).map_err(|e| format!("the voice model could not be read: {e}"))?;
    let json = std::fs::read_to_string(dir.join("tokenizer.json")).map_err(|e| format!("the voice tokenizer could not be read: {e}"))?;
    let tokenizer = unigram::Unigram::from_json(&json)?;
    let mut synth = checkpoint.builder(Lang::En).device(DeviceKind::Cpu).tokenizer(Box::new(Tokenizer(tokenizer))).build().map_err(|e| format!("the voice model could not load: {e}"))?;
    checkpoint.register_voices(&mut synth);
    Ok(synth)
}

/// The model's own sampling temperature (ptts's default), and the most a request may ask for.
pub const TEMPERATURE: f32 = 0.3;
const MAX_TEMPERATURE: f32 = 1.2;

/// How one reply should sound: the model's temperature and the shaping of its audio.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Delivery {
    pub temperature: f32,
    pub shape: Shape,
    pub pauses: Pauses,
}

impl Default for Delivery {
    fn default() -> Self {
        Delivery { temperature: TEMPERATURE, shape: Shape::default(), pauses: Pauses::from_params(&Value::Null) }
    }
}

impl Delivery {
    /// From a `speak` request's params; anything missing stays as the model makes it.
    pub fn from_params(params: &Value) -> Delivery {
        let temperature = params.get("temperature").and_then(Value::as_f64).filter(|t| t.is_finite()).map_or(TEMPERATURE, |t| (t as f32).clamp(0.0, MAX_TEMPERATURE));
        Delivery { temperature, shape: Shape::from_params(params), pauses: Pauses::from_params(params) }
    }
}

/// Makes speech for `text` in `voice` (a file name under voices/), handing each
/// piece to `send` until it returns false. Returns false when it stopped early.
/// Dropping the stream stops ptts's workers.
pub fn generate(synth: &Synth, text: &str, voice: &str, delivery: &Delivery, mut send: impl FnMut(Vec<f32>) -> bool) -> Result<bool, String> {
    let options = SpeechOptions::default().voice(voice).temperature(delivery.temperature);
    let stream = synth.stream_with(text, &options).map_err(|e| format!("the voice could not start: {e}"))?;
    let mut shaper = Shaper::new(delivery.shape, synth.sample_rate());
    // The pacer listens to the voice as made, so a low volume is not taken for silence.
    let mut pacer = Pacer::new(delivery.pauses, synth.sample_rate());
    for piece in stream {
        let pcm = piece.map_err(|e| format!("the voice stopped partway: {e}"))?;
        let shaped = shaper.push(&pacer.push(&pcm));
        if !shaped.is_empty() && !send(shaped) {
            return Ok(false);
        }
    }
    let mut rest = shaper.push(&pacer.finish());
    rest.extend(shaper.finish());
    Ok(rest.is_empty() || send(rest))
}

/// Holds back the one or two samples that would leave a piece's bytes short of
/// a whole base64 group, so FlowShip can join pieces that are waiting together.
#[derive(Default)]
struct WholeGroups(Vec<f32>);

impl WholeGroups {
    /// `pcm` after whatever was held back, cut to a multiple of three samples.
    fn take(&mut self, pcm: Vec<f32>) -> Vec<f32> {
        let mut all = std::mem::take(&mut self.0);
        all.extend(pcm);
        self.0 = all.split_off(all.len() - all.len() % 3);
        all
    }

    fn rest(&mut self) -> Vec<f32> {
        std::mem::take(&mut self.0)
    }
}

/// Mono samples as base64 16-bit little-endian PCM, the form the Swift helper plays.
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

struct Worker {
    out: Output,
    model: Mutex<Option<Arc<Synth>>>,
    /// Moves on with every `speak` and `stop`; a reply for an older number ends.
    generation: AtomicU64,
    /// The request id of the reply being made, so a late `stop` for an older
    /// reply cannot end the next one.
    current: AtomicU64,
}

impl Worker {
    fn handle(self: &Arc<Self>, line: &str) -> bool {
        let request: Value = match serde_json::from_str(line) {
            Ok(value) => value,
            Err(_) => {
                self.out.fail(&Value::Null, "parse_error", "Could not parse the line as JSON.");
                return true;
            }
        };
        let id = request.get("id").cloned().unwrap_or(Value::Null);
        let params = request.get("params").cloned().unwrap_or(Value::Null);
        match request.get("method").and_then(Value::as_str) {
            Some("load") => self.load(&id, &params),
            Some("speak") => self.speak(id, &params),
            Some("stop") => {
                let target = params.get("id").and_then(Value::as_u64);
                if target.is_none_or(|t| t == self.current.load(Ordering::SeqCst)) {
                    self.generation.fetch_add(1, Ordering::SeqCst);
                }
                self.out.respond(&id, json!({}));
            }
            Some("shutdown") => {
                self.generation.fetch_add(1, Ordering::SeqCst);
                self.out.respond(&id, json!({}));
                return false;
            }
            Some(other) => self.out.fail(&id, "unknown_method", &format!("Unknown method \"{other}\".")),
            None => self.out.fail(&id, "invalid_request", "The request has no method."),
        }
        true
    }

    fn load(&self, id: &Value, params: &Value) {
        let Some(dir) = params.get("dir").and_then(Value::as_str) else {
            return self.out.fail(id, "invalid_params", "Missing string parameter \"dir\".");
        };
        let started = Instant::now();
        match load(Path::new(dir)) {
            Ok(synth) => {
                let load_ms = started.elapsed().as_millis() as u64;
                eprintln!("flowship-voice: model loaded in {load_ms} ms");
                let result = json!({ "sampleRate": synth.sample_rate(), "voices": synth.voices(), "loadMs": load_ms });
                *self.model.lock().unwrap_or_else(|p| p.into_inner()) = Some(Arc::new(synth));
                self.out.respond(id, result);
            }
            Err(message) => self.out.fail(id, "load_failed", &message),
        }
    }

    fn speak(self: &Arc<Self>, id: Value, params: &Value) {
        let mine = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        self.current.store(id.as_u64().unwrap_or(0), Ordering::SeqCst);
        let text = params.get("text").and_then(Value::as_str).unwrap_or("").to_string();
        let voice = params.get("voice").and_then(Value::as_str).unwrap_or("").to_string();
        let delivery = Delivery::from_params(params);
        let Some(synth) = self.model.lock().unwrap_or_else(|p| p.into_inner()).clone() else {
            return self.out.fail(&id, "not_loaded", "Load the model first.");
        };
        if text.trim().is_empty() {
            return self.out.respond(&id, json!({ "samples": 0, "stopped": false }));
        }
        if !synth.voices().contains(&voice) {
            return self.out.fail(&id, "unknown_voice", &format!("There is no voice named \"{voice}\"."));
        }
        let worker = self.clone();
        std::thread::spawn(move || {
            let mut samples = 0;
            let mut groups = WholeGroups::default();
            let mut audio = |pcm: Vec<f32>| {
                if !pcm.is_empty() {
                    samples += pcm.len();
                    worker.out.event("audio", json!({ "id": id, "pcm": pcm16_base64(&pcm), "samples": pcm.len() }));
                }
            };
            let made = generate(&synth, &text, &voice, &delivery, |pcm| {
                if worker.generation.load(Ordering::SeqCst) != mine {
                    return false;
                }
                audio(groups.take(pcm));
                true
            });
            if matches!(made, Ok(true)) {
                audio(groups.rest());
            }
            match made {
                Ok(finished) => worker.out.respond(&id, json!({ "samples": samples, "stopped": !finished })),
                Err(message) => worker.out.fail(&id, "voice_error", &message),
            }
        });
    }
}

fn main() {
    if std::env::var_os("GEMM_PACKED_LHS_CACHE_MB").is_none() {
        // SAFETY: the first thing main does, before any other thread exists.
        unsafe { std::env::set_var("GEMM_PACKED_LHS_CACHE_MB", PACKED_CACHE_MB) };
    }
    let worker = Arc::new(Worker { out: Output(Mutex::new(std::io::stdout())), model: Mutex::new(None), generation: AtomicU64::new(0), current: AtomicU64::new(0) });
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        let line = line.trim();
        if !line.is_empty() && !worker.handle(line) {
            break;
        }
    }
    // Stdin closed (FlowShip quit or let the voice go) or shutdown: any reply
    // being made stops with the process, and all of its memory goes with it.
    std::process::exit(0);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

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
    fn a_request_without_delivery_params_is_what_the_model_makes() {
        assert_eq!(Delivery::from_params(&json!({ "text": "hi", "voice": "hadley" })), Delivery::default());
        assert_eq!(Delivery::default().temperature, TEMPERATURE);
        let asked = Delivery::from_params(&json!({ "temperature": 0.7, "pitch": -2, "range": 1.8, "dynamics": 1.4, "gain": 0.5, "center": 126 }));
        assert_eq!(asked, Delivery { temperature: 0.7, shape: Shape { pitch: -2.0, range: 1.8, dynamics: 1.4, gain: 0.5, center: Some(126.0) }, ..Delivery::default() });
        // Out of range or not a number: kept in range, or left as made.
        assert_eq!(Delivery::from_params(&json!({ "temperature": 9 })).temperature, MAX_TEMPERATURE);
        assert_eq!(Delivery::from_params(&json!({ "temperature": -1 })).temperature, 0.0);
        assert_eq!(Delivery::from_params(&json!({ "temperature": "warm" })).temperature, TEMPERATURE);
    }

    #[test]
    fn pieces_go_out_in_whole_base64_groups() {
        let mut groups = WholeGroups::default();
        let first = groups.take(vec![0.1; 1000]);
        assert_eq!(first.len(), 999);
        let second = groups.take(vec![0.2; 1000]);
        assert_eq!((second.len(), second[0], second[1]), (999, 0.1, 0.2));
        assert!(groups.take(vec![0.3]).len() == 3);
        assert!(groups.take(vec![0.4]).is_empty());
        assert_eq!(groups.rest(), vec![0.4]);
        assert!(groups.rest().is_empty());
    }

    fn worker() -> Arc<Worker> {
        Arc::new(Worker { out: Output(Mutex::new(std::io::stdout())), model: Mutex::new(None), generation: AtomicU64::new(0), current: AtomicU64::new(0) })
    }

    #[test]
    fn requests_are_checked_before_any_work() {
        let w = worker();
        // Malformed lines and unknown methods keep the worker running; shutdown ends it.
        assert!(w.handle("not json"));
        assert!(w.handle(r#"{"id":1,"method":"dance"}"#));
        assert!(w.handle(r#"{"id":2,"method":"speak","params":{"text":"hi","voice":"hadley"}}"#));
        assert!(w.handle(r#"{"id":3,"method":"stop"}"#));
        assert_eq!(w.generation.load(Ordering::SeqCst), 2, "speak and stop each end the reply before");
        // A stop aimed at an older reply leaves the current one (2) alone.
        assert!(w.handle(r#"{"id":4,"method":"stop","params":{"id":1}}"#));
        assert_eq!(w.generation.load(Ordering::SeqCst), 2);
        assert!(w.handle(r#"{"id":5,"method":"stop","params":{"id":2}}"#));
        assert_eq!(w.generation.load(Ordering::SeqCst), 3);
        assert!(!w.handle(r#"{"id":6,"method":"shutdown"}"#));
    }

    /// Loads the real model and makes speech, to measure it on this machine.
    /// Needs the downloaded files: set FLOWSHIP_PHONON_DIR to the model folder.
    /// FLOWSHIP_PHONON_VOICES picks voices (comma separated; empty for none),
    /// FLOWSHIP_PHONON_WAV_DIR saves each reply as a WAV file.
    /// `cargo test -p flowship-voice phonon_benchmark -- --ignored --nocapture`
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
            "Hi, I'm Flow. I'll tell you what I'm doing as I go, and you can stop me any time with Escape.",
        ];
        let voices = std::env::var("FLOWSHIP_PHONON_VOICES").unwrap_or_else(|_| "hadley,preston,hugh,bryony,zoey".into());
        for voice in voices.split(',').filter(|v| !v.is_empty()) {
            for (n, text) in lines.iter().enumerate() {
                let started = Instant::now();
                let mut first = None;
                let mut samples: Vec<f32> = Vec::new();
                generate(&synth, text, voice, &Delivery::default(), |pcm| {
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
                if let Some(out) = std::env::var_os("FLOWSHIP_PHONON_WAV_DIR") {
                    ptts::wav::write_wav_file(PathBuf::from(out).join(format!("{voice}-{n}.wav")), &samples, synth.sample_rate()).unwrap();
                }
            }
        }
    }
}
