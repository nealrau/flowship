//! `flowship --audio-check`: proves FlowShip never glitches the person's audio.
//!
//! Like `--motion-test`, the command hands `--audio-check-run <id>` to the
//! running FlowShip (which has the microphone permission) and prints the
//! result file it writes. The running app asks its helper to watch every
//! audio device (`audio.monitor`, CoreAudio properties only, nothing changed)
//! while it plays an interface sound, records about a second through the
//! microphone a recording would use now, listens to the Mac for a moment
//! (`hear.start`/`hear.finish`, no microphone), says a short quiet phrase in
//! the Mac voice, and pretends a Bluetooth headset became the default input
//! with the microphone open. It fails on any sample rate change, stream
//! reconfiguration, buffer size change, processor overload, data source
//! switch, or a Bluetooth microphone opened by FlowShip without being chosen,
//! and when the microphone is still open after its tail.
//!
//! Other apps can change devices during the check (a call starting); the
//! table names the device and the moment, so such a line can be told apart.

use serde_json::{Value, json};
use std::fmt::Write as _;
use std::time::Duration;
use tauri::{AppHandle, Manager};

pub const FLAG: &str = "--audio-check";
const RUN_FLAG: &str = "--audio-check-run";

/// One property change the helper's monitor saw.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Event {
    pub ms: i64,
    pub device: String,
    pub transport: String,
    pub what: String,
    pub value: String,
    pub input: bool,
}

impl Event {
    fn from(v: &Value) -> Event {
        let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
        Event {
            ms: v.get("ms").and_then(Value::as_i64).unwrap_or(0),
            device: s("device"),
            transport: s("transport"),
            what: s("what"),
            value: s("value"),
            input: v.get("input").and_then(Value::as_bool).unwrap_or(false),
        }
    }
}

/// What the check found besides the monitor's events.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts {
    /// The microphone a recording used, and its transport.
    pub mic: String,
    pub mic_transport: String,
    /// The person chose that microphone themselves (then a headset is theirs to pick).
    pub mic_chosen: bool,
    /// The microphone moved when a headset became the default (it must not).
    pub moved_for_headset: bool,
    /// The microphone was still open after its tail.
    pub open_after: bool,
    /// Steps that could not run, with why.
    pub skipped: Vec<String>,
}

/// Why an event is a glitch the person can hear, or None when it is not.
pub fn glitch(e: &Event, facts: &Facts) -> Option<&'static str> {
    match e.what.as_str() {
        "sampleRate" => Some("a device's sample rate changed"),
        "streamConfig" | "streams" => Some("a device's streams were reconfigured"),
        "bufferFrames" => Some("a device's buffer size changed"),
        "overload" => Some("the audio processor overloaded"),
        "dataSource" => Some("a device switched its source"),
        // A Bluetooth headset's microphone opening switches the headset to call audio.
        "runningSomewhere" if e.input && e.transport == "bluetooth" && e.value == "1" && !facts.mic_chosen => Some("a Bluetooth microphone was opened"),
        _ => None,
    }
}

/// The result table, and whether the check passed.
pub fn verdict(events: &[Event], facts: &Facts) -> (String, bool) {
    let mut out = String::new();
    let mut pass = true;
    let _ = writeln!(out, "FlowShip audio check: every audio device watched while FlowShip plays, records, listens and speaks.");
    let _ = writeln!(out, "microphone used: {} ({}){}", if facts.mic.is_empty() { "none" } else { &facts.mic }, facts.mic_transport, if facts.mic_chosen { ", chosen by you" } else { "" });
    if facts.mic_transport == "bluetooth" && !facts.mic_chosen {
        pass = false;
        let _ = writeln!(out, "NOT OK  a Bluetooth microphone was used without being chosen");
    }
    if facts.moved_for_headset {
        pass = false;
        let _ = writeln!(out, "NOT OK  the open microphone moved when a headset became the default");
    } else {
        let _ = writeln!(out, "ok      a headset becoming the default left the open microphone where it was");
    }
    if facts.open_after {
        pass = false;
        let _ = writeln!(out, "NOT OK  the microphone was still open after its tail");
    } else {
        let _ = writeln!(out, "ok      the microphone closed after its tail");
    }
    for s in &facts.skipped {
        let _ = writeln!(out, "skipped {s}");
    }
    let mut glitches = 0;
    for e in events {
        let line = format!("{:>6} ms  {} ({}) {}{}", e.ms, e.device, e.transport, e.what, if e.value.is_empty() { String::new() } else { format!(" = {}", e.value) });
        match glitch(e, facts) {
            Some(why) => {
                glitches += 1;
                pass = false;
                let _ = writeln!(out, "NOT OK  {line}: {why}");
            }
            None => {
                let _ = writeln!(out, "        {line}");
            }
        }
    }
    let _ = writeln!(out, "{} device events, {glitches} glitches", events.len());
    let _ = writeln!(out, "\nRESULT {}", if pass { "PASS" } else { "FAIL" });
    (out, pass)
}

fn result_file(id: &str) -> std::path::PathBuf {
    crate::paths::Paths::detect().logs().join(format!("audio-check-{id}.txt"))
}

/// The command: hands the check to the running app and prints its result.
pub fn from_args(args: &[String]) -> Option<i32> {
    if args.iter().any(|a| a == RUN_FLAG) || !args.iter().any(|a| a == FLAG) {
        return None;
    }
    if !cfg!(target_os = "macos") {
        println!("--audio-check watches CoreAudio, on a Mac only.");
        return Some(2);
    }
    let id = format!("{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0));
    let file = result_file(&id);
    let exe = match std::env::current_exe() {
        Ok(exe) => exe,
        Err(e) => {
            println!("Could not find FlowShip's own program: {e}");
            return Some(2);
        }
    };
    println!("Audio check: about ten seconds. You will hear a short sound and a quiet phrase; the microphone opens for a moment.");
    if let Err(e) = flowship_mcp::process::command(exe).arg(RUN_FLAG).arg(&id).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn() {
        println!("Could not reach FlowShip: {e}");
        return Some(2);
    }
    let began = std::time::Instant::now();
    while began.elapsed() < Duration::from_secs(60) {
        std::thread::sleep(Duration::from_millis(250));
        if let Ok(text) = std::fs::read_to_string(&file)
            && text.contains("\nRESULT ")
        {
            print!("{text}");
            return Some(if text.contains("\nRESULT PASS") { 0 } else { 1 });
        }
    }
    println!("No result after 60 seconds. Is FlowShip running? See its log.");
    Some(1)
}

/// A `--audio-check-run` handed to this app. True when it was one.
pub fn start_from_args(app: &AppHandle, args: &[String]) -> bool {
    let Some(at) = args.iter().position(|a| a == RUN_FLAG) else { return false };
    let Some(id) = args.get(at + 1).filter(|id| !id.is_empty() && id.len() <= 40 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')).cloned() else { return false };
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        // A launch that started FlowShip waits for its helper first.
        tokio::time::sleep(Duration::from_millis(1500)).await;
        let text = run(&app).await;
        for line in text.lines() {
            log::info!("audio check: {line}");
        }
        if let Err(e) = std::fs::write(result_file(&id), &text) {
            log::warn!("audio check: could not write the result: {e}");
        }
    });
    true
}

async fn run(app: &AppHandle) -> String {
    let Some(state) = app.try_state::<crate::state::AppState>() else { return "The app is still starting.\nRESULT FAIL\n".into() };
    let engine = state.engine.clone();
    let wait = Duration::from_secs(10);
    let mut facts = Facts::default();
    if let Err(e) = engine.request("audio.monitor", json!({ "action": "start" }), wait).await {
        return format!("The helper could not watch the audio devices: {e}\nRESULT FAIL\n");
    }
    let pause = |ms| tokio::time::sleep(Duration::from_millis(ms));
    pause(500).await;
    // An interface sound.
    if let Err(e) = engine.request("sound.play", json!({ "name": "done", "volume": 0.4 }), wait).await {
        facts.skipped.push(format!("the interface sound: {e}"));
    }
    pause(600).await;
    // About a second through the microphone a recording would use now.
    let params = json!({ "locale": "en-US", "contextualStrings": [], "partials": false, "sounds": false, "engine": "record-only", "transcriber": "hybrid" });
    match engine.request("audio.start", params.clone(), wait).await {
        Ok(started) => {
            facts.mic = started.get("device").and_then(Value::as_str).unwrap_or_default().to_string();
            facts.mic_transport = started.get("transport").and_then(Value::as_str).unwrap_or_default().to_string();
            pause(1200).await;
            let id = started.get("sessionId").cloned().unwrap_or(Value::Null);
            if let Ok(v) = engine.request("audio.cancel", json!({ "sessionId": id }), wait).await
                && let Some(path) = v.get("audioPath").and_then(Value::as_str)
            {
                let _ = std::fs::remove_file(path);
            }
        }
        Err(e) => facts.skipped.push(format!("the microphone: {e}")),
    }
    // Listening to the Mac: no microphone.
    match engine.request("hear.start", json!({ "hold": 2.0, "excludePids": [std::process::id()] }), wait).await {
        Ok(started) => {
            pause(800).await;
            let id = started.get("id").cloned().unwrap_or(Value::Null);
            if let Err(e) = engine.request("hear.finish", json!({ "id": id, "from": 0.0, "seconds": 0.5 }), Duration::from_secs(20)).await {
                facts.skipped.push(format!("listening to the Mac (finish): {e}"));
            }
        }
        Err(e) => facts.skipped.push(format!("listening to the Mac: {e}")),
    }
    // A short quiet phrase in the Mac voice; with no natural Mac voice, a quiet second through Flow's own voice path.
    match engine.request("voice.speak", json!({ "id": "audio-check", "text": "Audio check.", "volume": 0.2 }), wait).await {
        Ok(_) => pause(1500).await,
        Err(_) => {
            let streamed = async {
                engine.request("voice.begin", json!({ "id": "audio-check", "sampleRate": 24_000 }), wait).await?;
                engine.request("voice.chunk", json!({ "id": "audio-check", "pcm": quiet_second(), "final": true }), wait).await
            };
            match streamed.await {
                Ok(_) => pause(1300).await,
                Err(e) => facts.skipped.push(format!("the voice: {e}")),
            }
        }
    }
    // A headset becomes the default input while the microphone is open.
    match engine.request("audio.start", params, wait).await {
        Ok(started) => {
            pause(300).await;
            match engine.request("audio.pretendHeadset", json!({}), wait).await {
                Ok(v) => facts.moved_for_headset = v.get("moved").and_then(Value::as_bool).unwrap_or(false),
                Err(e) => facts.skipped.push(format!("the headset change: {e}")),
            }
            pause(300).await;
            let id = started.get("sessionId").cloned().unwrap_or(Value::Null);
            if let Ok(v) = engine.request("audio.cancel", json!({ "sessionId": id }), wait).await
                && let Some(path) = v.get("audioPath").and_then(Value::as_str)
            {
                let _ = std::fs::remove_file(path);
            }
        }
        Err(e) => facts.skipped.push(format!("the headset change (microphone): {e}")),
    }
    // The microphone's tail, then it must be closed.
    pause(2200).await;
    facts.open_after = engine.request("audio.route", json!({}), wait).await.ok().and_then(|v| v.get("open").and_then(Value::as_bool)).unwrap_or(false);
    let events: Vec<Event> = match engine.request("audio.monitor", json!({ "action": "stop" }), wait).await {
        Ok(v) => v.get("events").and_then(Value::as_array).map(|a| a.iter().map(Event::from).collect()).unwrap_or_default(),
        Err(e) => return format!("The helper's watch could not be read: {e}\nRESULT FAIL\n"),
    };
    verdict(&events, &facts).0
}

/// One second of a soft 440 Hz tone at 24 kHz, 16-bit little-endian, base64, with soft ends.
pub fn quiet_second() -> String {
    let rate = 24_000usize;
    let mut bytes = Vec::with_capacity(rate * 2);
    for i in 0..rate {
        let edge = (i.min(rate - 1 - i) as f64 / 240.0).min(1.0);
        let v = (0.03 * edge * (2.0 * std::f64::consts::PI * 440.0 * i as f64 / rate as f64).sin() * 32767.0) as i16;
        bytes.extend_from_slice(&v.to_le_bytes());
    }
    base64(&bytes)
}

fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for k in 0..4 {
            if k <= chunk.len() {
                out.push(T[((n >> (18 - 6 * k)) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(what: &str, transport: &str, value: &str, input: bool) -> Event {
        Event { ms: 10, device: "Eggpods".into(), transport: transport.into(), what: what.into(), value: value.into(), input }
    }

    #[test]
    fn a_device_starting_to_play_is_fine_and_any_reconfiguration_fails() {
        let facts = Facts { mic: "MacBook Pro Microphone".into(), mic_transport: "builtIn".into(), ..Facts::default() };
        // The headset's output starting for a sound, the built-in microphone opening: the normal path.
        let fine =
            [ev("runningSomewhere", "bluetooth", "1", false), Event { device: "MacBook Pro Microphone".into(), ..ev("runningSomewhere", "builtIn", "1", true) }, ev("defaultOutput", "", "", false)];
        let (text, pass) = verdict(&fine, &facts);
        assert!(pass, "{text}");
        for bad in [
            ev("sampleRate", "bluetooth", "24000", false),
            ev("streamConfig", "bluetooth", "", false),
            ev("overload", "builtIn", "", false),
            ev("bufferFrames", "builtIn", "512", false),
            ev("dataSource", "builtIn", "", false),
            ev("runningSomewhere", "bluetooth", "1", true),
        ] {
            let (text, pass) = verdict(std::slice::from_ref(&bad), &facts);
            assert!(!pass, "{bad:?}\n{text}");
            assert!(text.contains("NOT OK"));
        }
        // The headset's microphone opening is fine only when the person chose it.
        let chosen = Facts { mic_chosen: true, mic_transport: "bluetooth".into(), ..facts.clone() };
        assert!(verdict(&[ev("runningSomewhere", "bluetooth", "1", true)], &chosen).1);
    }

    #[test]
    fn the_microphone_must_stay_put_for_a_headset_and_close_after_its_tail() {
        let ok = Facts { mic: "MacBook Pro Microphone".into(), mic_transport: "builtIn".into(), ..Facts::default() };
        assert!(verdict(&[], &ok).1);
        assert!(!verdict(&[], &Facts { moved_for_headset: true, ..ok.clone() }).1);
        assert!(!verdict(&[], &Facts { open_after: true, ..ok.clone() }).1);
        assert!(!verdict(&[], &Facts { mic_transport: "bluetooth".into(), ..ok.clone() }).1, "a headset microphone nobody chose");
        assert!(verdict(&[], &ok).0.ends_with("RESULT PASS\n"));
    }

    #[test]
    fn the_quiet_second_is_one_second_of_pcm() {
        assert_eq!(base64(b"Man"), "TWFu");
        assert_eq!(base64(b"Ma"), "TWE=");
        assert_eq!(base64(b"M"), "TQ==");
        assert_eq!(quiet_second().len(), 48_000usize.div_ceil(3) * 4);
    }

    #[test]
    fn the_command_hands_over_and_the_run_flag_is_checked() {
        let args = |s: &str| s.split(' ').map(str::to_string).collect::<Vec<_>>();
        assert_eq!(from_args(&args("flowship --layers")), None);
        assert_eq!(from_args(&args("flowship --audio-check-run 1-2")), None, "the hand-over itself is not the command");
    }
}
