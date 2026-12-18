//! Flow hears the Mac (the `hear` tool): during a screen task Flow listens
//! for a few seconds to what the Mac plays (a note on an ear-training page, a
//! recording, a video's speech) and gets a short, exact text of it, so it
//! can answer what it heard instead of asking the person to listen.
//!
//! How: the Swift engine captures the Mac's sound output with ScreenCaptureKit
//! (`hear.start`, `hear.finish`), audio only, leaving out FlowShip's own sound,
//! in memory. The samples come back here at 16 kHz and are read on the Mac:
//! tones, intervals and chords by `flowship_core::sound`, speech by the
//! speech model dictation uses (the voice gate finds where speech is and the
//! open model writes each part down, with its times), anything else by its
//! shape and loudness. The samples are dropped as soon as the text is made;
//! nothing is written to disk and no audio leaves the Mac. Only the text goes
//! to the model the person chose, like everything else a task reads.
//!
//! With `then`, Flow presses an element (a Play button) right after listening
//! starts, so the sound is heard from its first moment; the part kept starts
//! just before the press, however long the press waited for the person's OK.
//!
//! Needs Screen Recording, the permission `look` uses; without it the model is
//! told in one line and stops trying. Settings > Agent can turn hearing off
//! (`settings::hear`). While Flow listens, the notch shows "Listening to the
//! Mac" with the sound's level (`hear` and `hear-level` events).
//!
//! `flowship --hear-test` plays two known tones through the speakers while
//! listening and prints what `hear` reports, to check it on a real Mac.

use crate::code::tools::ToolSpec;
use crate::engine::{Engine, EngineError};
use crate::state::AppState;
use flowship_core::sound::{self, Analysis, Report, Speech, Want, Words};
use serde::Serialize;
use serde_json::{Value, json};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

pub const NAME: &str = "hear";
/// The step's title while Flow listens, on the Agent screen and the notch.
pub const STEP: &str = "Listening to the Mac";
const DEFAULT_SECONDS: f64 = 4.0;
const MIN_SECONDS: f64 = 0.5;
const MAX_SECONDS: f64 = 30.0;
/// How much more than the asked seconds the engine holds, for a press that waits for the person's OK.
const SLACK: f64 = 30.0;
/// The part kept starts this long before a press ends (pressing itself takes a moment).
const BEFORE_PRESS: f64 = 0.3;
/// Speech parts closer than this are written down together; none is longer than `LONGEST_PART`.
const JOIN_GAP: f32 = 0.5;
const LONGEST_PART: f32 = 20.0;
/// The most speech parts written down from one listen.
const MOST_PARTS: usize = 12;

/// What the model reads when Screen Recording is not allowed.
pub const NO_PERMISSION: &str = "Flow cannot hear the Mac's sound: FlowShip needs the Screen Recording permission (System Settings > Privacy & Security > Screen & System Audio Recording). Tell the person that in one sentence and do not try hear again in this task.";
/// What the model reads when the person turned hearing off.
pub const OFF: &str = "Hearing the Mac's sound is off in FlowShip's settings (Settings > Agent). Tell the person in one sentence that this task needs it on; do not try hear again in this task.";
/// What the model reads off a Mac.
pub const NOT_HERE: &str = "Hearing the computer's sound works only on a Mac for now. Say so in one sentence.";
/// What the model reads when the engine is older than this tool.
const OLD_ENGINE: &str = "FlowShip's helper cannot hear the Mac's sound yet; restarting FlowShip should fix it. Tell the person in one sentence.";

/// The tool as the model sees it.
pub fn spec() -> ToolSpec {
    ToolSpec {
        name: NAME,
        description: "Listen to what the Mac plays (its sound output, not the microphone) for a few seconds and get a short text of it: tones as notes with octave, Hz, cents and confidence, the interval between one tone and the next, chords, speech written down with times, other sounds by shape and loudness, or silence. Use it whenever a task depends on a sound: a played note or interval, a recording, a video's words. With then, Flow presses that element (a Play button) just after listening starts, so the start of the sound is heard. If a reading is unsure, listen again.",
        schema: json!({ "type": "object", "properties": {
            "seconds": { "type": "number", "minimum": MIN_SECONDS, "maximum": MAX_SECONDS, "description": "How long to listen; 4 when left out. Long enough for the whole sound." },
            "then": { "type": "string", "description": "An element id to press right after listening starts, such as the page's Play button." },
            "what": { "type": "string", "enum": ["auto", "music", "speech", "sound"], "description": "What to listen for: music (tones, notes, chords), speech (words), sound (anything else), or auto (decide from the sound; the default)." }
        } }),
    }
}

/// The model's request.
#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    pub seconds: f64,
    pub then: Option<String>,
    pub want: Want,
}

impl Ask {
    pub fn parse(input: &Value) -> Ask {
        let seconds = input.get("seconds").and_then(Value::as_f64).filter(|s| s.is_finite()).unwrap_or(DEFAULT_SECONDS).clamp(MIN_SECONDS, MAX_SECONDS);
        let then = input.get("then").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
        let want = Want::parse(input.get("what").and_then(Value::as_str));
        Ask { seconds, then, want }
    }

    /// Seconds the engine holds: the asked seconds, and room for a press that waits for the person.
    fn hold(&self) -> f64 {
        if self.then.is_some() { (self.seconds + SLACK).min(60.0) } else { self.seconds }
    }
}

/// The `hear` event the notch follows (`HearState` in bridge/areas/hear.ts).
#[derive(Clone, Debug, Serialize)]
struct HearState {
    on: bool,
}

/// What an engine error means for the model.
fn said(e: &EngineError) -> String {
    match e.code() {
        "screen_permission" => NO_PERMISSION.to_string(),
        "unknown_method" => OLD_ENGINE.to_string(),
        "hear_cancelled" => "Stopped.".to_string(),
        _ => format!("Listening to the Mac's sound did not work: {e}"),
    }
}

/// Starts the engine's capture, holding up to `hold` seconds. Leaves out FlowShip's own process.
async fn start(engine: &Engine, hold: f64) -> Result<String, EngineError> {
    let params = json!({ "hold": hold, "excludePids": [std::process::id()] });
    let started = engine.request("hear.start", params, Duration::from_secs(10)).await?;
    started.get("id").and_then(Value::as_str).map(str::to_string).ok_or_else(|| EngineError::Remote { code: "hear_failed".into(), message: "The helper gave no capture id.".into(), data: None })
}

/// Takes `seconds` of the capture from `from` (seconds after it started), as 16 kHz samples.
async fn finish(engine: &Engine, id: &str, from: f64, seconds: f64) -> Result<Vec<f32>, EngineError> {
    let wait = Duration::from_secs_f64(from + seconds + 20.0);
    let answer = engine.request("hear.finish", json!({ "id": id, "from": from, "seconds": seconds }), wait).await?;
    let rate = answer.get("sampleRate").and_then(Value::as_u64).unwrap_or(u64::from(sound::RATE));
    if rate != u64::from(sound::RATE) {
        return Err(EngineError::Remote { code: "hear_failed".into(), message: format!("The helper sent audio at {rate} Hz."), data: None });
    }
    Ok(sound::samples_from_base64(answer.get("pcm16").and_then(Value::as_str).unwrap_or_default()))
}

/// One listen in progress. Dropping it without `end` stops the capture and
/// lets go of its audio, and the notch stops showing it.
pub struct Listening {
    app: AppHandle,
    engine: Engine,
    id: String,
    started: Instant,
    levels: tauri::async_runtime::JoinHandle<()>,
    finished: bool,
}

impl Listening {
    /// Starts listening, or says in one line why Flow cannot.
    pub async fn begin(app: &AppHandle, ask: &Ask) -> Result<Listening, String> {
        if !cfg!(target_os = "macos") {
            return Err(NOT_HERE.to_string());
        }
        crate::restricted::check()?;
        let state = app.try_state::<AppState>().ok_or_else(|| "The app is still starting.".to_string())?;
        if !state.settings.get().hear.mac_sound {
            return Err(OFF.to_string());
        }
        let engine = state.engine.clone();
        let mut events = engine.subscribe();
        let id = start(&engine, ask.hold()).await.map_err(|e| said(&e))?;
        let _ = app.emit("hear", HearState { on: true });
        // The sound's level for the notch's wing, from the engine's meter.
        let (to, mine) = (app.clone(), id.clone());
        let levels = tauri::async_runtime::spawn(async move {
            loop {
                match events.recv().await {
                    Ok(event) if event.name == "hearLevel" && event.data.get("id").and_then(Value::as_str) == Some(mine.as_str()) => {
                        let _ = to.emit("hear-level", event.data.get("level").and_then(Value::as_f64).unwrap_or(0.0));
                    }
                    Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                    Err(_) => break,
                }
            }
        });
        log::info!("hear: listening for up to {:.1} s", ask.hold());
        Ok(Listening { app: app.clone(), engine, id, started: Instant::now(), levels, finished: false })
    }

    /// Seconds since listening started.
    pub fn elapsed(&self) -> f64 {
        self.started.elapsed().as_secs_f64()
    }

    /// Stops listening and lets go of the audio.
    pub async fn cancel(mut self) {
        self.finished = true;
        let _ = self.engine.request("hear.cancel", json!({ "id": self.id }), Duration::from_secs(5)).await;
    }

    /// Waits out the listen, takes the part from `from` (seconds after the
    /// start; 0 without a press), and reads it. Stop ends it at once. Returns
    /// the text for the model, or an error line.
    pub async fn end(mut self, ask: &Ask, from: f64, pressed: bool, stop: &AtomicBool) -> Result<String, String> {
        let until = from + ask.seconds;
        while self.elapsed() < until {
            if stop.load(Ordering::SeqCst) {
                self.cancel().await;
                return Err("Stopped.".to_string());
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let taken = finish(&self.engine, &self.id, from, ask.seconds).await;
        self.finished = true;
        let app = self.app.clone();
        drop(self);
        let samples = taken.map_err(|e| said(&e))?;
        Ok(read(&app, samples, ask.want, pressed).await)
    }
}

impl Drop for Listening {
    fn drop(&mut self) {
        self.levels.abort();
        let _ = self.app.emit("hear", HearState { on: false });
        let _ = self.app.emit("hear-level", 0.0);
        if !self.finished {
            let (engine, id) = (self.engine.clone(), self.id.clone());
            tauri::async_runtime::spawn(async move {
                let _ = engine.request("hear.cancel", json!({ "id": id }), Duration::from_secs(5)).await;
            });
        }
    }
}

/// Where the kept part starts, given when the press ended (seconds after listening started).
pub fn kept_from(press_ended: f64) -> f64 {
    (press_ended - BEFORE_PRESS).max(0.0)
}

/// How the report starts.
fn lead(samples: usize, pressed: bool) -> String {
    format!("Heard {:.1} s of the Mac's sound{}", samples as f32 / sound::RATE as f32, if pressed { ", from just before the press" } else { "" })
}

/// Reads the samples into the text for the model, then drops them.
async fn read(app: &AppHandle, samples: Vec<f32>, want: Want, pressed: bool) -> String {
    let lead = lead(samples.len(), pressed);
    let Ok((mut analysis, samples)) = tauri::async_runtime::spawn_blocking(move || (sound::analyze(&samples, sound::RATE, want), samples)).await else {
        return "Reading what Flow heard stopped unexpectedly.".to_string();
    };
    let speech = if analysis.silent || matches!(want, Want::Music | Want::Sound) { Speech::NotLooked } else { written(app, &samples, &mut analysis, want).await };
    drop(samples);
    sound::describe(&Report { lead: &lead, want, analysis: &analysis, speech })
}

/// Parts of speech closer than `JOIN_GAP` joined, none longer than `LONGEST_PART`, a little room at each end.
fn speech_parts(found: &[(f32, f32)], seconds: f32) -> Vec<(f32, f32)> {
    let mut parts: Vec<(f32, f32)> = Vec::new();
    for &(a, b) in found {
        let (a, b) = ((a - 0.1).max(0.0), (b + 0.1).min(seconds));
        match parts.last_mut() {
            Some(last) if a - last.1 < JOIN_GAP && b - last.0 <= LONGEST_PART => last.1 = b,
            _ => parts.push((a, b)),
        }
    }
    parts
}

/// The open speech model dictation uses: the one chosen in Settings, else
/// any downloaded one. Never Apple speech.
fn open_backend(state: &AppState) -> Option<crate::speech::Backend> {
    use crate::speech::Backend;
    let chosen = state.settings.get().speech_engine.clone();
    if let Ok(b @ Backend::Open(_)) = state.speech.backend_for(&chosen) {
        return Some(b);
    }
    crate::models::SPEECH_MODELS.iter().find_map(|m| match state.speech.backend_for(m.id) {
        Ok(b @ Backend::Open(_)) => Some(b),
        _ => None,
    })
}

/// Writes down the speech in the samples, with times, on the Mac. In Auto it
/// first decides whether this is speech: the voice gate's parts cover at
/// least 30% of the sound, or the sound has speech's voicing; tones inside
/// speech that was written down are then dropped (held vowels are not notes).
async fn written(app: &AppHandle, samples: &[f32], analysis: &mut Analysis, want: Want) -> Speech {
    let Some(state) = app.try_state::<AppState>() else {
        return if want == Want::Speech { Speech::Failed(analysis.regions.clone()) } else { Speech::NotLooked };
    };
    let rate = sound::RATE as f32;
    let gate: Option<Vec<(f32, f32)>> = state.speech.voice_segments(samples.to_vec()).await.map(|found| found.iter().map(|&(a, b)| (a as f32 / rate, b as f32 / rate)).collect());
    let sounding: f32 = analysis.regions.iter().map(|(a, b)| b - a).sum();
    let spoken: f32 = gate.iter().flatten().map(|(a, b)| b - a).sum();
    let looks = match want {
        Want::Speech => true,
        Want::Auto => analysis.speech_like || (spoken >= 0.3 && spoken >= 0.3 * sounding),
        Want::Music | Want::Sound => false,
    };
    if !looks {
        return Speech::NotLooked;
    }
    let found = gate.filter(|g| !g.is_empty()).unwrap_or_else(|| analysis.regions.clone());
    let parts = speech_parts(&found, analysis.seconds);
    let Some(backend) = open_backend(&state) else { return Speech::NoModel(parts) };
    let locale = state.settings.get().language.clone();
    let mut words = Vec::new();
    for &(a, b) in parts.iter().take(MOST_PARTS) {
        let piece = samples[((a * rate) as usize).min(samples.len())..((b * rate) as usize).min(samples.len())].to_vec();
        match state.speech.transcribe_samples(backend, piece, &locale).await {
            Ok(text) if !text.trim().is_empty() => words.push(Words { start: a, end: b, text: text.trim().to_string() }),
            Ok(_) => {}
            Err(e) => {
                log::warn!("hear: writing down speech failed: {e}");
                return Speech::Failed(parts);
            }
        }
    }
    if words.is_empty() {
        return if want == Want::Speech { Speech::None } else { Speech::NotLooked };
    }
    if want == Want::Auto {
        analysis.heard.retain(|h| {
            let mid = (h.start + h.end) / 2.0;
            !words.iter().any(|w| mid >= w.start && mid <= w.end)
        });
    }
    Speech::Words(words)
}

/* ------------------------------------------------------------ the hear test */

pub const TEST_FLAG: &str = "--hear-test";
/// The two tones the test plays: C4 and E4, a major third apart.
const TEST_TONES: [f32; 2] = [261.63, 329.63];

/// `flowship --hear-test`: plays C4 and E4 quietly (0.5 s each, 0.4 s apart)
/// through the speakers with AVAudioEngine, in a helper process of their own,
/// while listening to the Mac for 3 s, then prints what `hear` reports and
/// whether it heard C4 then E4. Starts a helper of its own; the running
/// FlowShip is not touched. Screen Recording must be allowed for the app that
/// runs the command (Terminal, when run from Terminal).
pub fn test_from_args(args: &[String]) -> Option<i32> {
    if !args.iter().any(|a| a == TEST_FLAG) {
        return None;
    }
    Some(tauri::async_runtime::block_on(hear_test()))
}

async fn hear_test() -> i32 {
    if !cfg!(target_os = "macos") {
        println!("The hear test runs on a Mac.");
        return 2;
    }
    let Some(binary) = crate::engine::resolve_binary() else {
        println!("The FlowShip helper (flowship-engine) is missing next to this program.");
        return 2;
    };
    let dir = std::env::temp_dir().join(format!("flowship-hear-test-{}", std::process::id()));
    let engine = Engine::start(dir.clone());
    let code = run_test(&engine, &binary).await;
    engine.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
    code
}

async fn run_test(engine: &Engine, helper: &std::path::Path) -> i32 {
    println!("FlowShip hear test: playing C4 (261.6 Hz) and E4 (329.6 Hz) quietly, 0.5 s each, while Flow listens to the Mac for 3 s.");
    let granted = engine.request("screen.permission", json!({}), Duration::from_secs(8)).await.ok().and_then(|v| v.get("granted").and_then(Value::as_bool)).unwrap_or(false);
    if !granted {
        println!(
            "Screen Recording is not allowed for the app that ran this command (Terminal, when run from Terminal), so nothing can be heard. Allow it in System Settings > Privacy & Security > Screen & System Audio Recording and run the test again."
        );
        return 1;
    }
    let seconds = 3.0;
    let id = match start(engine, seconds).await {
        Ok(id) => id,
        Err(e) => {
            println!("Listening did not start: {}", said(&e));
            return 1;
        }
    };
    let mut args = vec!["tones".to_string()];
    args.extend(TEST_TONES.iter().map(|hz| format!("{hz}")));
    args.extend(["--seconds", "0.5", "--gap", "0.4", "--volume", "0.12"].map(str::to_string));
    match tokio::process::Command::from(flowship_mcp::process::command(helper)).args(&args).status().await {
        Ok(status) if status.success() => {}
        Ok(status) => println!("The tones did not play (the helper exited with {status})."),
        Err(e) => println!("The tones did not play: {e}"),
    }
    let samples = match finish(engine, &id, 0.0, seconds).await {
        Ok(s) => s,
        Err(e) => {
            println!("Listening did not finish: {}", said(&e));
            return 1;
        }
    };
    let analysis = sound::analyze(&samples, sound::RATE, Want::Auto);
    let text = sound::describe(&Report { lead: &lead(samples.len(), false), want: Want::Auto, analysis: &analysis, speech: Speech::NotLooked });
    println!("hear reports: {text}");
    let names: Vec<String> = analysis.heard.iter().filter(|h| h.notes.len() == 1).map(|h| sound::note_name(h.notes[0]).name).collect();
    if names == ["C4", "E4"] {
        println!("PASS: heard C4 then E4, up a major third.");
        0
    } else {
        println!("FAIL: expected C4 then E4, heard {names:?}.");
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_request_is_read_with_its_limits() {
        assert_eq!(Ask::parse(&json!({})), Ask { seconds: 4.0, then: None, want: Want::Auto });
        let ask = Ask::parse(&json!({ "seconds": 90, "then": " e3-12 ", "what": "music" }));
        assert_eq!(ask, Ask { seconds: 30.0, then: Some("e3-12".into()), want: Want::Music });
        assert_eq!(Ask::parse(&json!({ "seconds": 0.1 })).seconds, 0.5);
        assert_eq!(Ask::parse(&json!({ "seconds": "x", "then": "" })), Ask { seconds: 4.0, then: None, want: Want::Auto });
        // A press may wait for the person's OK: the engine holds more than the asked seconds, never past a minute.
        assert_eq!(ask.hold(), 60.0);
        assert_eq!(Ask::parse(&json!({ "seconds": 3 })).hold(), 3.0);
        assert_eq!(Ask::parse(&json!({ "seconds": 3, "then": "e1" })).hold(), 33.0);
    }

    #[test]
    fn the_kept_part_starts_just_before_the_press() {
        assert_eq!(kept_from(0.1), 0.0);
        assert!((kept_from(5.0) - 4.7).abs() < 1e-9);
    }

    #[test]
    fn the_tool_is_named_hear_and_says_what_it_gives() {
        let spec = spec();
        assert_eq!(spec.name, "hear");
        assert!(spec.description.contains("not the microphone"));
        assert_eq!(spec.schema["properties"]["what"]["enum"], json!(["auto", "music", "speech", "sound"]));
        for text in [spec.description, NO_PERMISSION, OFF, NOT_HERE, OLD_ENGINE, STEP] {
            assert!(!text.contains('\u{2014}'), "no em dashes: {text}");
        }
    }

    #[test]
    fn engine_errors_become_one_line_the_model_can_relay() {
        let remote = |code: &str| EngineError::Remote { code: code.into(), message: "m".into(), data: None };
        assert_eq!(said(&remote("screen_permission")), NO_PERMISSION);
        assert!(NO_PERMISSION.contains("Screen Recording") && NO_PERMISSION.contains("do not try hear again"));
        assert_eq!(said(&remote("unknown_method")), OLD_ENGINE);
        assert_eq!(said(&remote("hear_cancelled")), "Stopped.");
        assert!(said(&remote("hear_failed")).starts_with("Listening to the Mac's sound did not work"));
    }

    #[test]
    fn speech_parts_are_joined_padded_and_kept_short() {
        assert_eq!(speech_parts(&[(1.0, 2.0), (2.3, 3.0), (5.0, 6.0)], 10.0), vec![(0.9, 3.1), (4.9, 6.1)]);
        assert_eq!(speech_parts(&[(0.05, 0.5)], 0.55), vec![(0.0, 0.55)]);
        let long: Vec<(f32, f32)> = (0..30).map(|i| (i as f32, i as f32 + 0.8)).collect();
        assert!(speech_parts(&long, 40.0).iter().all(|(a, b)| b - a <= LONGEST_PART + 0.01));
    }

    #[test]
    fn the_lead_says_how_long_and_whether_a_press_started_it() {
        assert_eq!(lead(48_000, false), "Heard 3.0 s of the Mac's sound");
        assert_eq!(lead(64_000, true), "Heard 4.0 s of the Mac's sound, from just before the press");
    }
}
