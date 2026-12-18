//! The Swift helper's jobs on Windows, behind the same request names (idea 9;
//! not verified on hardware). On macOS `crate::engine` talks to the
//! `flowship-engine` sidecar over stdio; on Windows it hands the same requests
//! to `request` here, in FlowShip's own process, so callers (interface
//! sounds, the Phonon voice, look, the microphone permission) need no
//! per-system code. docs/engine-protocol.md describes each method.
//!
//! | Method | Windows |
//! |---|---|
//! | `hello` | `{platform: "windows", sounds}` |
//! | `sound.play` | `sounds` through `playback` |
//! | `voice.begin`, `voice.chunk`, `voice.stop` | `playback`, with `voiceStart`, `voiceDone`, `voiceStopped` events |
//! | `voice.list` | no system voices are offered (Phonon voices are) |
//! | `permissions.microphone`, `permissions.requestMicrophone` | the privacy switches (`system`); a request opens the Microphone page when blocked |
//! | `screen.permission`, `screen.requestPermission` | the user's own yes (`consent`): Windows asks nothing, so `UiaState::look` asks first |
//! | `screen.look` | `look` (PrintWindow and Windows.Media.Ocr) |
//!
//! Anything else answers `unknown_method`, which callers already treat as
//! "not on this system" (Apple speech, Apple Foundation Models).

use serde_json::{Value, json};

use super::super::{PermissionKind, PermissionState, SettingsPane};
use super::base64::base64_decode;
use super::playback;
pub(crate) use super::playback::Emit;

/// An error as the engine protocol has it: code and message.
pub(crate) type EngineFailure = (String, String);

fn fail(code: &str, message: impl Into<String>) -> EngineFailure {
    (code.to_string(), message.into())
}

fn status_word(state: PermissionState) -> &'static str {
    match state {
        PermissionState::Granted => "granted",
        PermissionState::Denied => "denied",
        PermissionState::Restricted => "restricted",
        PermissionState::NotDetermined => "notDetermined",
    }
}

fn string<'a>(params: &'a Value, key: &str) -> Result<&'a str, EngineFailure> {
    params.get(key).and_then(Value::as_str).ok_or_else(|| fail("invalid_params", format!("{key} is required.")))
}

/// Answers one engine request. Blocking (look captures and reads a window):
/// call it off the async runtime.
pub(crate) fn request(method: &str, params: &Value, emit: Emit) -> Result<Value, EngineFailure> {
    match method {
        "hello" => Ok(json!({ "platform": "windows", "sounds": super::sounds::NAMES })),
        "sound.play" => {
            let name = string(params, "name")?;
            let volume = params.get("volume").and_then(Value::as_f64).unwrap_or(1.0);
            playback::play_named(name, volume).map(|()| json!({})).map_err(|e| if e.starts_with("Unknown sound") { fail("invalid_params", e) } else { fail("sound_error", e) })
        }
        "voice.begin" => {
            let id = string(params, "id")?;
            let rate = params.get("sampleRate").and_then(Value::as_f64).unwrap_or(24_000.0);
            let pace = params.get("rate").and_then(Value::as_f64).unwrap_or(1.0);
            playback::voice_begin(id, rate as u32, pace, params.get("after").and_then(Value::as_bool).unwrap_or(false), emit).map(|()| json!({})).map_err(|e| fail("voice_error", e))
        }
        "voice.chunk" => {
            let id = string(params, "id")?;
            let is_final = params.get("final").and_then(Value::as_bool).unwrap_or(false);
            let bytes = base64_decode(params.get("pcm").and_then(Value::as_str).unwrap_or(""));
            playback::voice_chunk(id, &playback::pcm16(&bytes), params.get("rate").and_then(Value::as_f64), is_final).map(|()| json!({})).map_err(|()| fail("voice_stopped", "That reply was stopped."))
        }
        "voice.stop" => {
            playback::voice_stop();
            Ok(json!({}))
        }
        "voice.list" => Ok(json!({ "voices": [] })),
        "permissions.microphone" => Ok(json!({ "status": status_word(super::system::permission_state(PermissionKind::Microphone)) })),
        "permissions.requestMicrophone" => {
            // Desktop apps get no prompt on Windows: when blocked, open the page that unblocks it.
            let state = super::system::permission_state(PermissionKind::Microphone);
            if matches!(state, PermissionState::Denied | PermissionState::NotDetermined) {
                let _ = super::system::open_settings_pane(SettingsPane::Microphone);
            }
            Ok(json!({ "status": status_word(state) }))
        }
        "screen.permission" | "screen.requestPermission" => Ok(json!({ "granted": super::consent::granted(super::consent::Consent::Screen) })),
        "screen.look" => super::look::look(params),
        other => Err(fail("unknown_method", format!("\"{other}\" is not available on Windows."))),
    }
}
