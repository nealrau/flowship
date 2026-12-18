//! Flow's voice (D68, D70): Agent replies spoken aloud, always shown on screen
//! too. Two backends sit behind one trait:
//!
//! - Phonon 31M English (`phonon`): five voices on one local model, made
//!   by the `flowship-voice` worker process (D73), which closes when Flow has
//!   been quiet for a while so its memory goes back to the system. Ready once
//!   the files are downloaded (pinned in `models.rs`) and this build ships the
//!   worker (the `phonon-tts` feature). Audio plays through the Swift helper.
//! - The Mac's own voice (AVSpeechSynthesizer in the Swift helper), used
//!   whenever the chosen voice is not ready, and for a reply Phonon could not
//!   start.
//!
//! Each voice has its own tuning (pace, pitch, expressiveness, volume;
//! `settings::voices`), turned into what the model, the worker and the player
//! are asked for in `delivery` (docs/voices.md).
//!
//! Progress goes out as 'speech' events (`SpeechState`); word ranges are
//! UTF-16 offsets, the same as JavaScript string indices. Speech stops on
//! Esc, on Stop, when the user starts dictating, and when a new reply starts.
//! Each utterance gets its own token for the helper, so a late event from a
//! reply that was cut off never ends the one that replaced it, even when both
//! carry the same id (a plan's replies, the preview).

mod delivery;
mod phonon;
mod stream;

pub use stream::{BUDGET as STREAM_BUDGET, open as stream_open, sentence as stream_sentence};

use crate::settings::voices::VoiceTuning;
use crate::state::AppState;
use delivery::MacDelivery;
use futures_util::future::BoxFuture;
use serde::Serialize;
use serde_json::{Value, json};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

pub const VOICE_MODEL_ID: &str = "phonon-31m-en";
pub const APPLE_VOICE: &str = "apple-system";
/// True when this build ships the Phonon voice worker.
pub const PHONON_RUNTIME: bool = cfg!(feature = "phonon-tts");
/// Why the five voices are not ready in a build without the runtime, for the models list.
pub fn phonon_note() -> String {
    let voices = crate::brand::shown(VOICE_MODEL_ID, "Phonon 31M voices");
    format!("This build of {} does not include {voices}, {}'s voices, so {} speaks with the Mac voice.", crate::brand::app_name(), crate::brand::assistant_name(), crate::brand::assistant_name())
}
pub const SAMPLE_LINE: &str = "Hi, I'm Flow. I'll tell you what I'm doing as I go, and you can stop me any time with Escape.";

/// `VoiceInfo` in bridge/types.ts.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceInfo {
    pub id: String,
    pub name: String,
    pub description: String,
    pub locale: String,
    /// "phonon" | "apple"
    pub engine: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model_id: Option<&'static str>,
    pub ready: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SpeechStatus {
    Speaking,
    Done,
    Stopped,
}

/// `SpeechState` in bridge/types.ts: the 'speech' event.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpeechState {
    pub id: String,
    pub text: String,
    pub state: SpeechStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub range: Option<[usize; 2]>,
    pub voice_id: String,
}

/// The five voices (decision D70), calm to playful: id, name, locale, a line on
/// its character, and its middle pitch in Hz (measured on this model, docs/voices.md),
/// which the worker centres the melody on. Descriptions match lib/voices.ts.
const PHONON_VOICES: &[(&str, &str, &str, &str, f64)] = &[
    ("phonon-hadley", "Hadley", "en-US", "Settled and kind, bright and clear.", 180.0),
    ("phonon-preston", "Preston", "en-US", "Low and steady, calm and focused.", 126.0),
    ("phonon-hugh", "Hugh", "en-GB", "Soft and close, with a lively lilt.", 150.0),
    ("phonon-bryony", "Bryony", "en-GB", "Warm and brisk, with a light lift.", 187.0),
    ("phonon-zoey", "Zoey", "en-US", "Playful and upbeat, quick and high.", 197.0),
];

/// Every voice id, the Mac voice last.
pub fn voice_ids() -> Vec<&'static str> {
    PHONON_VOICES.iter().map(|(id, ..)| *id).chain([APPLE_VOICE]).collect()
}

/// The middle pitch of a Phonon voice, in Hz.
fn center_hz(voice_id: &str) -> Option<f64> {
    PHONON_VOICES.iter().find(|(id, ..)| *id == voice_id).map(|(.., hz)| *hz)
}

/// The longest line the preview says, in characters.
const MAX_PREVIEW: usize = 600;

/// One spoken reply, already rewritten for listening.
pub struct SpeakRequest {
    /// This utterance's id for the helper and its events.
    pub token: String,
    pub text: String,
    /// Which Phonon voice; the Mac voice is picked by the helper.
    pub voice_id: String,
    /// How the voice is set: pace, pitch, expressiveness and volume.
    pub tuning: VoiceTuning,
}

/// A way to speak. Progress comes back as events the module turns into 'speech'.
pub trait Backend: Send + Sync {
    fn ready(&self, app: &AppHandle, voice_id: &str) -> bool;
    fn speak<'a>(&'a self, app: &'a AppHandle, request: &'a SpeakRequest) -> BoxFuture<'a, Result<(), String>>;
    fn stop(&self, app: &AppHandle);
}

/// The Mac's voice through the Swift helper (`voice.speak` and friends).
pub struct AppleBackend;

/// Whether a natural (Enhanced or Premium) Mac voice is installed, as the helper last
/// reported. Flow never speaks with a compact voice (D75), so without one the Mac voice
/// is not ready and replies show as text only. Optimistic until the helper answers;
/// the helper itself refuses a compact voice either way.
static NATURAL_MAC_VOICE: AtomicBool = AtomicBool::new(true);

/// Asks the helper whether a natural Mac voice is installed and remembers the answer.
async fn refresh_natural_mac_voice(app: &AppHandle) {
    let Some(state) = app.try_state::<AppState>() else { return };
    if let Ok(reply) = state.engine.request("voice.list", json!({}), Duration::from_secs(3)).await
        && let Some(natural) = reply.get("naturalVoice").and_then(Value::as_bool)
    {
        NATURAL_MAC_VOICE.store(natural, Ordering::SeqCst);
    }
}

impl Backend for AppleBackend {
    fn ready(&self, app: &AppHandle, _voice_id: &str) -> bool {
        cfg!(target_os = "macos") && NATURAL_MAC_VOICE.load(Ordering::SeqCst) && app.try_state::<AppState>().is_some_and(|s| s.engine.is_available())
    }

    fn speak<'a>(&'a self, app: &'a AppHandle, request: &'a SpeakRequest) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            let state = app.try_state::<AppState>().ok_or("The app is still starting.")?;
            // An older helper ignores `pitch` and `volume` and speaks at its own.
            let mac = MacDelivery::of(&request.tuning);
            let params = json!({ "id": request.token, "text": request.text, "rate": mac.rate, "pitch": mac.pitch, "volume": mac.volume });
            state.engine.request("voice.speak", params, Duration::from_secs(5)).await.map(|_| ()).map_err(|e| format!("The Mac voice could not speak: {e}"))
        })
    }

    /// One `voice.stop` stops the helper's Mac voice and streamed audio alike.
    fn stop(&self, app: &AppHandle) {
        if let Some(state) = app.try_state::<AppState>() {
            state.engine.fire("voice.stop", json!({}), Duration::from_secs(2));
        }
    }
}

/// Phonon 31M: ready when this build ships the worker, the files are
/// downloaded, the worker has not failed to start, and the helper can play audio.
pub struct PhononBackend;

impl Backend for PhononBackend {
    fn ready(&self, app: &AppHandle, voice_id: &str) -> bool {
        PHONON_RUNTIME
            && phonon::available()
            && !phonon::load_failed()
            && PHONON_VOICES.iter().any(|(id, ..)| *id == voice_id)
            && app.try_state::<AppState>().is_some_and(|s| s.engine.is_available() && crate::models::ready_path(&s.paths.models(), VOICE_MODEL_ID).is_some())
    }

    fn speak<'a>(&'a self, app: &'a AppHandle, request: &'a SpeakRequest) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(phonon::speak(app, request))
    }

    /// Stops the reply being made; the helper stops playing on `voice.stop` or the next reply.
    fn stop(&self, _app: &AppHandle) {
        phonon::cancel();
    }
}

/// Called when the voice model's files were downloaded again or removed: the
/// worker (which loaded the old files) closes and a failed start is forgotten.
pub fn model_changed() {
    phonon::forget();
}

/// How long the voice worker stays open after the last reply (the device setup, idea 10).
pub fn set_worker_idle(idle: Duration) {
    phonon::set_idle(idle);
}

/// Starts the voice worker with its voices loaded, ahead of the first reply (`crate::ready`). None when Flow's
/// voices are not downloaded or cannot run here.
pub async fn warm_worker(models_dir: &std::path::Path) -> Option<Result<(), String>> {
    let dir = phonon::model_dir(models_dir)?;
    if !phonon::available() {
        return None;
    }
    Some(phonon::warm(&dir).await)
}

/// Gets the Mac voice ready ahead of the first reply when it is the one that will speak (Flow's own voices
/// are not downloaded or cannot run here): the helper makes its speech synthesizer and reads the voices.
/// Some(ms) when it was warmed.
pub async fn warm_mac_voice(app: &AppHandle) -> Option<u128> {
    let state = app.try_state::<AppState>()?;
    let chosen = state.settings.get().agent_voice;
    if PhononBackend.ready(app, &chosen) || !cfg!(target_os = "macos") {
        return None;
    }
    let t = std::time::Instant::now();
    refresh_natural_mac_voice(app).await;
    AppleBackend.ready(app, APPLE_VOICE).then(|| t.elapsed().as_millis())
}

/// FlowShip is quitting: the voice worker goes with it.
pub fn shutdown() {
    phonon::shutdown();
}

/// What is being said now, with the helper's token for it.
struct Current {
    token: String,
    state: SpeechState,
}

/// Managed state: what is being said now.
#[derive(Default)]
pub struct VoiceState {
    current: Mutex<Option<Current>>,
    listening: AtomicBool,
}

impl VoiceState {
    fn current(&self) -> MutexGuard<'_, Option<Current>> {
        self.current.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// Every voice with whether it can speak now.
pub fn list(app: &AppHandle) -> Vec<VoiceInfo> {
    let mut out: Vec<VoiceInfo> = PHONON_VOICES
        .iter()
        .map(|(id, name, locale, description, _)| VoiceInfo {
            id: id.to_string(),
            name: name.to_string(),
            description: description.to_string(),
            locale: locale.to_string(),
            engine: "phonon",
            model_id: Some(VOICE_MODEL_ID),
            ready: PhononBackend.ready(app, id),
        })
        .collect();
    out.push(VoiceInfo {
        id: APPLE_VOICE.into(),
        name: "Mac voice".into(),
        description: "The stand-in, from System Settings.".into(),
        locale: "system".into(),
        engine: "apple",
        model_id: None,
        ready: AppleBackend.ready(app, APPLE_VOICE),
    });
    out
}

/// The voice that will actually speak: the chosen one when it is ready,
/// otherwise the Mac voice. None when nothing can speak here.
pub fn effective_voice(chosen: &str, phonon_ready: bool, apple_ready: bool) -> Option<&'static str> {
    if phonon_ready && let Some((id, ..)) = PHONON_VOICES.iter().find(|(id, ..)| *id == chosen) {
        return Some(id);
    }
    apple_ready.then_some(APPLE_VOICE)
}

fn emit(app: &AppHandle, state: &SpeechState) {
    if let Err(e) = app.emit("speech", state) {
        log::warn!("voice: could not send the speech state: {e}");
    }
}

/// Ends the current reply locally (no engine call) with `status`, if it is
/// the utterance `token` (or any reply, when `token` is None).
fn finish(app: &AppHandle, token: Option<&str>, status: SpeechStatus) {
    let Some(voice) = app.try_state::<VoiceState>() else { return };
    let ended = {
        let mut current = voice.current();
        match current.as_ref() {
            Some(c) if token.is_none_or(|t| c.token == t) => current.take(),
            _ => None,
        }
    };
    if let Some(Current { mut state, .. }) = ended {
        state.state = status;
        state.range = None;
        emit(app, &state);
        crate::escape::set_speaking(false);
    }
}

/// True while utterance `token` is the one being spoken.
fn is_speaking(app: &AppHandle, token: &str) -> bool {
    app.try_state::<VoiceState>().is_some_and(|v| v.current().as_ref().is_some_and(|c| c.token == token))
}

/// Moves the caption highlight of utterance `token` to `range`.
fn set_range(app: &AppHandle, token: &str, range: [usize; 2]) {
    let Some(voice) = app.try_state::<VoiceState>() else { return };
    let update = {
        let mut current = voice.current();
        match current.as_mut() {
            Some(c) if c.token == token && c.state.state == SpeechStatus::Speaking => {
                c.state.range = Some(range);
                Some(c.state.clone())
            }
            _ => None,
        }
    };
    if let Some(state) = update {
        emit(app, &state);
    }
}

/// Stops whatever Flow is saying, at once, and any reply being said as it is written.
pub fn stop(app: &AppHandle) {
    stream::stopped();
    let speaking = app.try_state::<VoiceState>().is_some_and(|v| v.current().is_some());
    finish(app, None, SpeechStatus::Stopped);
    PhononBackend.stop(app);
    if speaking {
        AppleBackend.stop(app);
    }
}

/// Makes `text` the reply being spoken, as a new utterance, and says so.
fn start(app: &AppHandle, id: &str, text: &str, voice_id: &str, tuning: VoiceTuning) -> SpeakRequest {
    let token = crate::db::new_id();
    let state = SpeechState { id: id.to_string(), text: text.to_string(), state: SpeechStatus::Speaking, range: None, voice_id: voice_id.to_string() };
    if let Some(voice) = app.try_state::<VoiceState>() {
        *voice.current() = Some(Current { token: token.clone(), state: state.clone() });
        listen(app, &voice);
    }
    emit(app, &state);
    crate::escape::set_speaking(true);
    SpeakRequest { token, text: text.to_string(), voice_id: voice_id.to_string(), tuning }
}

/// Says `raw` (rewritten for listening) with the chosen voice or the given one,
/// tuned as that voice is saved or as `tuning` says. A new reply interrupts the
/// last. When the Mac voice stands in for a voice that is not ready, it follows
/// that voice's pace, pitch and volume.
pub async fn speak(app: &AppHandle, id: String, raw: &str, voice: Option<String>, tuning: Option<VoiceTuning>) -> Result<(), String> {
    speak_token(app, id, raw, voice, tuning).await.map(|_| ())
}

/// `speak`, returning the token of the utterance that was started (None when there was nothing to say).
async fn speak_token(app: &AppHandle, id: String, raw: &str, voice: Option<String>, tuning: Option<VoiceTuning>) -> Result<Option<String>, String> {
    let text = flowship_core::spoken::for_speech(raw);
    // The helper cuts off its own last utterance when the next one starts; here
    // the old reply just ends, and any Phonon generation stops.
    finish(app, None, SpeechStatus::Stopped);
    PhononBackend.stop(app);
    if text.is_empty() {
        return Ok(None);
    }
    let settings = app.try_state::<AppState>().ok_or("The app is still starting.")?.settings.get();
    let chosen = voice.unwrap_or(settings.agent_voice);
    let tuning = tuning.map_or_else(|| settings.voices.tuning(&chosen), VoiceTuning::normalized);
    let apple_ready = AppleBackend.ready(app, APPLE_VOICE);
    let voice_id = effective_voice(&chosen, PhononBackend.ready(app, &chosen), apple_ready).ok_or("No voice can speak on this computer yet.")?;
    let backend: &dyn Backend = if voice_id == APPLE_VOICE { &AppleBackend } else { &PhononBackend };
    let request = start(app, &id, &text, voice_id, tuning);
    match backend.speak(app, &request).await {
        Ok(()) => Ok(Some(request.token)),
        // Phonon could not start this reply (it played nothing): the Mac voice says it.
        Err(e) if voice_id != APPLE_VOICE && apple_ready && is_speaking(app, &request.token) => {
            log::info!("voice: {} did not speak ({e}); using the Mac voice", crate::brand::with_real(VOICE_MODEL_ID, "Phonon"));
            let retry = start(app, &id, &text, APPLE_VOICE, tuning);
            AppleBackend.speak(app, &retry).await.inspect_err(|_| finish(app, Some(&retry.token), SpeechStatus::Stopped)).map(|()| Some(retry.token))
        }
        Err(e) => {
            finish(app, Some(&request.token), SpeechStatus::Stopped);
            Err(e)
        }
    }
}

/// Says one line and waits until it was said to its end: true then, false when nothing was said or it was cut off.
pub async fn say_and_wait(app: &AppHandle, text: &str) -> bool {
    let Ok(Some(token)) = speak_token(app, "lesson".into(), text, None, None).await else { return false };
    let stops = stream::stops();
    while is_speaking(app, &token) {
        tokio::time::sleep(Duration::from_millis(15)).await;
    }
    stream::stops() == stops
}

/// Whether Agent replies are spoken (Settings).
fn replies_on(app: &AppHandle) -> bool {
    app.try_state::<AppState>().is_some_and(|s| s.settings.get().speak_replies)
}

/// Speaks an Agent reply when spoken replies are on. Never blocks the caller. A reply the task
/// already said as it was written is not said again, and one that was not waits for what is being said.
pub fn say_reply(app: &AppHandle, plan_id: &str, reply: &str) {
    if !replies_on(app) || stream::closing(app, plan_id, reply) {
        return;
    }
    let (app, id, reply) = (app.clone(), plan_id.to_string(), reply.to_string());
    tauri::async_runtime::spawn(async move {
        if let Err(e) = speak(&app, id, &reply, None, None).await {
            log::info!("voice: a reply was not spoken: {e}");
        }
    });
}

/// Turns the helper's voice events into 'speech' events. Started once.
fn listen(app: &AppHandle, voice: &VoiceState) {
    if voice.listening.swap(true, Ordering::SeqCst) {
        return;
    }
    let Some(state) = app.try_state::<AppState>() else {
        voice.listening.store(false, Ordering::SeqCst);
        return;
    };
    let mut events = state.engine.subscribe();
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            let event = match events.recv().await {
                Ok(event) => event,
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            };
            match event.name.as_str() {
                "voiceWord" => word(&app, &event.data),
                "voiceDone" => finish(&app, event.data.get("id").and_then(Value::as_str), SpeechStatus::Done),
                "voiceStopped" => finish(&app, event.data.get("id").and_then(Value::as_str), SpeechStatus::Stopped),
                // The helper restarted mid-sentence: that reply is over.
                "engine-exited" => finish(&app, None, SpeechStatus::Stopped),
                _ => {}
            }
        }
    });
}

/// The word the Mac voice is saying now, for the caption highlight.
fn word(app: &AppHandle, data: &Value) {
    let Some(range) = word_range(data) else { return };
    set_range(app, data.get("id").and_then(Value::as_str).unwrap_or(""), range);
}

/// `{location, length}` (UTF-16, from NSRange) as `[start, end]`.
pub fn word_range(data: &Value) -> Option<[usize; 2]> {
    let location = usize::try_from(data.get("location")?.as_u64()?).ok()?;
    let length = usize::try_from(data.get("length")?.as_u64()?).ok()?;
    Some([location, location + length])
}

#[tauri::command]
pub async fn voice_list(app: AppHandle) -> Result<Vec<VoiceInfo>, String> {
    refresh_natural_mac_voice(&app).await;
    Ok(list(&app))
}

/// What the preview says: the line the person typed, or the sample line when there is none.
pub fn preview_line(text: Option<&str>) -> String {
    match text.map(str::trim).filter(|t| !t.is_empty()) {
        Some(typed) => typed.chars().take(MAX_PREVIEW).collect(),
        None => SAMPLE_LINE.into(),
    }
}

/// Says a line in a voice: `text`, or the sample line when it is empty, with
/// `tuning` when given (the sliders as they stand, saved or not), otherwise
/// the voice's saved tuning. A voice that is not ready falls back to the Mac
/// voice, like a reply would.
#[tauri::command(rename_all = "camelCase")]
pub async fn voice_preview(app: AppHandle, voice_id: String, text: Option<String>, tuning: Option<VoiceTuning>) -> Result<(), String> {
    speak(&app, "preview".into(), &preview_line(text.as_deref()), Some(voice_id), tuning).await
}

#[tauri::command(rename_all = "camelCase")]
pub async fn voice_speak(app: AppHandle, text: String, id: Option<String>, voice_id: Option<String>) -> Result<(), String> {
    let id = id.filter(|i| !i.trim().is_empty()).unwrap_or_else(crate::db::new_id);
    speak(&app, id, &text, voice_id, None).await
}

#[tauri::command]
pub async fn voice_stop(app: AppHandle) -> Result<(), String> {
    stop(&app);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_preview_says_what_was_typed_or_the_sample_line() {
        assert_eq!(preview_line(None), SAMPLE_LINE);
        assert_eq!(preview_line(Some("  \n ")), SAMPLE_LINE);
        assert_eq!(preview_line(Some("  Good morning.  ")), "Good morning.");
        assert_eq!(preview_line(Some(&"a".repeat(5000))).chars().count(), MAX_PREVIEW);
    }

    #[test]
    fn the_chosen_voice_falls_back_to_the_mac_voice() {
        assert_eq!(effective_voice("phonon-zoey", true, true), Some("phonon-zoey"));
        assert_eq!(effective_voice("phonon-zoey", false, true), Some(APPLE_VOICE));
        assert_eq!(effective_voice("someone-else", true, true), Some(APPLE_VOICE));
        assert_eq!(effective_voice(APPLE_VOICE, false, true), Some(APPLE_VOICE));
        assert_eq!(effective_voice("phonon-hadley", false, false), None);
    }

    #[test]
    fn speech_states_match_the_bridge() {
        let state = SpeechState { id: "p1".into(), text: "Opened apps.apple.com.".into(), state: SpeechStatus::Speaking, range: Some([0, 6]), voice_id: APPLE_VOICE.into() };
        assert_eq!(serde_json::to_value(&state).unwrap(), json!({"id": "p1", "text": "Opened apps.apple.com.", "state": "speaking", "range": [0, 6], "voiceId": "apple-system"}));
        let done = SpeechState { state: SpeechStatus::Done, range: None, ..state };
        assert_eq!(serde_json::to_value(&done).unwrap()["state"], "done");
        assert!(serde_json::to_value(&done).unwrap().get("range").is_none());
        assert_eq!(word_range(&json!({"id": "p1", "location": 7, "length": 4})), Some([7, 11]));
        assert_eq!(word_range(&json!({"id": "p1"})), None);
    }

    #[test]
    fn the_catalogue_matches_the_ui() {
        let ids: Vec<&str> = PHONON_VOICES.iter().map(|(id, ..)| *id).collect();
        assert_eq!(ids, ["phonon-hadley", "phonon-preston", "phonon-hugh", "phonon-bryony", "phonon-zoey"]);
        assert!(ids.contains(&crate::settings::DEFAULT_VOICE));
        assert_eq!(voice_ids(), [ids.as_slice(), &[APPLE_VOICE]].concat());
        // Every voice has a name, a line on its character, and a middle pitch a voice can have.
        for (id, name, _, description, hz) in PHONON_VOICES {
            assert!(!name.is_empty() && description.ends_with('.') && description.len() > 30, "{id}");
            assert_eq!(center_hz(id), Some(*hz));
            assert!((70.0..=420.0).contains(hz), "{id}");
        }
        assert_eq!(center_hz(APPLE_VOICE), None);
        let info = VoiceInfo { id: "phonon-hugh".into(), name: "Hugh".into(), description: "d".into(), locale: "en-GB".into(), engine: "phonon", model_id: Some(VOICE_MODEL_ID), ready: false };
        assert_eq!(serde_json::to_value(&info).unwrap()["modelId"], VOICE_MODEL_ID);
    }
}
