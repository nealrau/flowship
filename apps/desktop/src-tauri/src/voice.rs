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
//! The caption shows a reply without its markdown (`spoken::for_speech`); the
//! voice gets the words a person would say for it (`spoken::say`), sentence by
//! sentence, each in the tone its words ask for. A reply of the same speaker
//! can follow the one playing with no gap: it is made meanwhile and becomes the
//! current one when it is heard.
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

pub use flowship_core::spoken::Tone;
pub use stream::{BUDGET as STREAM_BUDGET, open as stream_open, sentence as stream_sentence};

use crate::settings::voices::VoiceTuning;
use crate::state::AppState;
use delivery::{Line, MacDelivery};
use flowship_core::spoken::Span;
use futures_util::future::BoxFuture;
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::oneshot;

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
    /// Its sentences in the words to say, each with its tone.
    pub lines: Vec<Line>,
    /// It follows the reply playing instead of cutting it off.
    pub after: bool,
    /// Which Phonon voice; the Mac voice is picked by the helper.
    pub voice_id: String,
    /// How the voice is set: pace, pitch, expressiveness and volume.
    pub tuning: VoiceTuning,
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

impl AppleBackend {
    fn ready(&self, app: &AppHandle, _voice_id: &str) -> bool {
        cfg!(target_os = "macos") && NATURAL_MAC_VOICE.load(Ordering::SeqCst) && app.try_state::<AppState>().is_some_and(|s| s.engine.is_available())
    }

    fn speak<'a>(&'a self, app: &'a AppHandle, request: &'a SpeakRequest) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            let state = app.try_state::<AppState>().ok_or("The app is still starting.")?;
            // An older helper ignores `pitch` and `volume` and speaks at its own.
            let (text, _) = joined(&request.lines);
            let tone = request.lines.first().map(|l| l.tone).filter(|t| request.lines.iter().all(|l| l.tone == *t)).unwrap_or_default();
            let mac = MacDelivery::of(&request.tuning, tone);
            let params = json!({ "id": request.token, "text": text, "rate": mac.rate, "pitch": mac.pitch, "volume": mac.volume });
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

impl PhononBackend {
    fn ready(&self, app: &AppHandle, voice_id: &str) -> bool {
        PHONON_RUNTIME
            && phonon::available()
            && !phonon::load_failed()
            && PHONON_VOICES.iter().any(|(id, ..)| *id == voice_id)
            && app.try_state::<AppState>().is_some_and(|s| s.engine.is_available() && crate::models::ready_path(&s.paths.models(), VOICE_MODEL_ID).is_some())
    }

    /// Stops the reply being made; the helper stops playing on `voice.stop` or the next reply.
    fn stop(&self) {
        phonon::cancel();
    }
}

/// The sentences as one text, with where its words came from, for the Mac voice.
fn joined(lines: &[Line]) -> (String, Vec<Span>) {
    let mut text = String::new();
    let mut spans = Vec::new();
    let mut units = 0;
    for line in lines {
        if !text.is_empty() {
            text.push(' ');
            units += 1;
        }
        spans.extend(line.spans.iter().map(|s| Span { shown: s.shown, said: [s.said[0] + units, s.said[1] + units] }));
        text.push_str(&line.text);
        units += line.text.encode_utf16().count();
    }
    (text, spans)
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

/// What is being said now or next, with the helper's token for it.
struct Current {
    token: String,
    state: SpeechState,
    /// Where the Mac voice's words came from in the shown text.
    spans: Vec<Span>,
    /// Told true when it was spoken to its end, false when it was cut off.
    ended: Option<oneshot::Sender<bool>>,
}

#[derive(Default)]
struct Replies {
    /// The reply being heard.
    now: Option<Current>,
    /// Replies made and queued behind it in the player, in order.
    next: VecDeque<Current>,
}

/// Managed state: what is being said now, and what follows it.
#[derive(Default)]
pub struct VoiceState {
    replies: Mutex<Replies>,
    listening: AtomicBool,
}

impl VoiceState {
    fn replies(&self) -> MutexGuard<'_, Replies> {
        self.replies.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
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

/// Ends reply `token` locally (no engine call) with `status`, or, when `token` is None, the current one
/// and every one behind it.
fn finish(app: &AppHandle, token: Option<&str>, status: SpeechStatus) {
    let Some(voice) = app.try_state::<VoiceState>() else { return };
    let (heard, unheard, quiet) = {
        let mut replies = voice.replies();
        let heard = replies.now.take_if(|c| token.is_none_or(|t| c.token == t));
        let unheard: Vec<Current> = match token {
            None => replies.next.drain(..).collect(),
            Some(t) => replies.next.iter().position(|c| c.token == t).and_then(|i| replies.next.remove(i)).into_iter().collect(),
        };
        (heard, unheard, replies.now.is_none() && replies.next.is_empty())
    };
    if let Some(Current { mut state, ended, .. }) = heard {
        state.state = status;
        state.range = None;
        emit(app, &state);
        // Flow goes on talking when another reply follows.
        if quiet {
            crate::escape::set_speaking(false);
        }
        if let Some(ended) = ended {
            let _ = ended.send(status == SpeechStatus::Done);
        }
    }
    for reply in unheard {
        if let Some(ended) = reply.ended {
            let _ = ended.send(false);
        }
    }
}

/// A reply that waited behind another is heard now: it becomes the current one.
fn heard(app: &AppHandle, token: &str) {
    let Some(voice) = app.try_state::<VoiceState>() else { return };
    let (before, state) = {
        let mut replies = voice.replies();
        let Some(i) = replies.next.iter().position(|c| c.token == token) else { return };
        let Some(reply) = replies.next.remove(i) else { return };
        let state = reply.state.clone();
        (replies.now.replace(reply), state)
    };
    // The helper reports the end of the one before first; this is for a report that got lost.
    if let Some(Current { mut state, ended, .. }) = before {
        state.state = SpeechStatus::Done;
        state.range = None;
        emit(app, &state);
        if let Some(ended) = ended {
            let _ = ended.send(true);
        }
    }
    emit(app, &state);
    crate::escape::set_speaking(true);
}

/// True while utterance `token` is being spoken or waits for its turn.
fn is_speaking(app: &AppHandle, token: &str) -> bool {
    app.try_state::<VoiceState>().is_some_and(|v| {
        let replies = v.replies();
        replies.now.iter().chain(&replies.next).any(|c| c.token == token)
    })
}

/// True while utterance `token` is the one being heard.
fn is_heard(app: &AppHandle, token: &str) -> bool {
    app.try_state::<VoiceState>().is_some_and(|v| v.replies().now.as_ref().is_some_and(|c| c.token == token))
}

/// How many replies wait behind the one being heard.
fn waiting(app: &AppHandle) -> usize {
    app.try_state::<VoiceState>().map_or(0, |v| v.replies().next.len())
}

/// True when a reply in `voice_id` may follow what is being said for `id` with no gap.
fn can_follow(app: &AppHandle, id: &str, voice_id: &str) -> bool {
    voice_id != APPLE_VOICE
        && app.try_state::<VoiceState>().is_some_and(|v| {
            let replies = v.replies();
            replies.next.back().or(replies.now.as_ref()).is_some_and(|c| c.state.id == id && c.state.voice_id == voice_id)
        })
}

/// Moves the caption highlight of utterance `token` to `range`.
fn set_range(app: &AppHandle, token: &str, range: [usize; 2]) {
    let Some(voice) = app.try_state::<VoiceState>() else { return };
    let update = {
        let mut replies = voice.replies();
        match replies.now.as_mut() {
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
    let speaking = app.try_state::<VoiceState>().is_some_and(|v| v.replies().now.is_some() || !v.replies().next.is_empty());
    finish(app, None, SpeechStatus::Stopped);
    PhononBackend.stop();
    if speaking {
        AppleBackend.stop(app);
    }
}

/// One thing to say.
pub(crate) struct Ask<'a> {
    pub id: String,
    /// As Flow wrote it, markdown included.
    pub raw: &'a str,
    pub voice: Option<String>,
    pub tuning: Option<VoiceTuning>,
    /// How to say it; None reads each sentence's tone from its words.
    pub tone: Option<Tone>,
    /// Follow what is being said for the same id instead of cutting it off.
    pub follow: bool,
    /// Told how it ended.
    pub ended: Option<oneshot::Sender<bool>>,
}

/// A reply as it will be said: what is shown, its sentences, the voice and its tuning.
struct Plan {
    text: String,
    lines: Vec<Line>,
    voice_id: &'static str,
    tuning: VoiceTuning,
}

impl Plan {
    /// None when there is nothing to say.
    fn of(app: &AppHandle, raw: &str, voice: Option<String>, tuning: Option<VoiceTuning>, tone: Option<Tone>) -> Result<Option<Plan>, String> {
        let text = flowship_core::spoken::for_speech(raw);
        if text.is_empty() {
            return Ok(None);
        }
        let settings = app.try_state::<AppState>().ok_or("The app is still starting.")?.settings.get();
        let chosen = voice.unwrap_or(settings.agent_voice);
        let tuning = tuning.map_or_else(|| settings.voices.tuning(&chosen), VoiceTuning::normalized);
        let voice_id = effective_voice(&chosen, PhononBackend.ready(app, &chosen), AppleBackend.ready(app, APPLE_VOICE)).ok_or("No voice can speak on this computer yet.")?;
        let lines = Line::of(&text, tone, &tuning, voice_id != APPLE_VOICE);
        Ok((!lines.is_empty()).then_some(Plan { text, lines, voice_id, tuning }))
    }

    /// What a prepared line is found by: the same words in the same voice, tone and tuning.
    fn key(&self) -> String {
        let tones: Vec<Tone> = self.lines.iter().map(|l| l.tone).collect();
        format!("{}|{}|{tones:?}|{:?}", self.voice_id, self.text, self.tuning)
    }

    /// The same reply for the Mac voice, with no respellings.
    fn for_mac(&self) -> Plan {
        let lines = Line::of(&self.text, self.lines.first().map(|l| l.tone).filter(|t| self.lines.iter().all(|l| l.tone == *t)), &self.tuning, false);
        Plan { text: self.text.clone(), lines, voice_id: APPLE_VOICE, tuning: self.tuning }
    }
}

/// Makes `plan` the reply being spoken, as a new utterance, and says so; or, with `after`, the one that
/// follows what is being said, announced when it is heard.
fn start(app: &AppHandle, id: &str, plan: &Plan, after: bool, ended: Option<oneshot::Sender<bool>>) -> SpeakRequest {
    let token = crate::db::new_id();
    let state = SpeechState { id: id.to_string(), text: plan.text.clone(), state: SpeechStatus::Speaking, range: None, voice_id: plan.voice_id.to_string() };
    if let Some(voice) = app.try_state::<VoiceState>() {
        let reply = Current { token: token.clone(), state: state.clone(), spans: joined(&plan.lines).1, ended };
        let mut replies = voice.replies();
        if after {
            replies.next.push_back(reply);
        } else {
            replies.now = Some(reply);
        }
        drop(replies);
        listen(app, &voice);
    }
    if !after {
        emit(app, &state);
        crate::escape::set_speaking(true);
    }
    SpeakRequest { token, lines: plan.lines.clone(), after, voice_id: plan.voice_id.to_string(), tuning: plan.tuning }
}

/// Says `raw` (rewritten for listening) with the chosen voice or the given one,
/// tuned as that voice is saved or as `tuning` says. A new reply interrupts the
/// last. When the Mac voice stands in for a voice that is not ready, it follows
/// that voice's pace, pitch and volume.
pub async fn speak(app: &AppHandle, id: String, raw: &str, voice: Option<String>, tuning: Option<VoiceTuning>) -> Result<(), String> {
    say(app, Ask { id, raw, voice, tuning, tone: None, follow: false, ended: None }).await.map(|_| ())
}

/// Says one thing and returns once all of it is on its way to the player: the token of the utterance and
/// whether another can follow it with no gap. None when there was nothing to say.
async fn say(app: &AppHandle, ask: Ask<'_>) -> Result<Option<(String, bool)>, String> {
    let plan = Plan::of(app, ask.raw, ask.voice, ask.tuning, ask.tone);
    let after = ask.follow && matches!(&plan, Ok(Some(p)) if can_follow(app, &ask.id, p.voice_id));
    // A line made ahead of its time is taken out before the stop that would drop it.
    let ready = match &plan {
        Ok(Some(p)) if p.voice_id != APPLE_VOICE => phonon::take_prepared(&p.key()),
        _ => None,
    };
    if !after {
        // The helper cuts off its own last utterance when the next one starts; here
        // the old reply just ends, and any Phonon generation stops.
        finish(app, None, SpeechStatus::Stopped);
        PhononBackend.stop();
    }
    let Some(plan) = plan? else { return Ok(None) };
    let request = start(app, &ask.id, &plan, after, ask.ended);
    let spoken = if plan.voice_id == APPLE_VOICE { AppleBackend.speak(app, &request).await } else { phonon::speak(app, &request, ready).await };
    match spoken {
        Ok(()) => Ok(Some((request.token, plan.voice_id != APPLE_VOICE))),
        // Phonon could not start this reply (it played nothing): the Mac voice says it.
        Err(e) if plan.voice_id != APPLE_VOICE && AppleBackend.ready(app, APPLE_VOICE) && is_speaking(app, &request.token) => {
            log::info!("voice: {} did not speak ({e}); using the Mac voice", crate::brand::with_real(VOICE_MODEL_ID, "Phonon"));
            let ended = take_ended(app, &request.token);
            finish(app, Some(&request.token), SpeechStatus::Stopped);
            let retry = start(app, &ask.id, &plan.for_mac(), false, ended);
            AppleBackend.speak(app, &retry).await.inspect_err(|_| finish(app, Some(&retry.token), SpeechStatus::Stopped)).map(|()| Some((retry.token, false)))
        }
        Err(e) => {
            finish(app, Some(&request.token), SpeechStatus::Stopped);
            Err(e)
        }
    }
}

/// Takes over who is told how `token` ends, for the utterance that replaces it.
fn take_ended(app: &AppHandle, token: &str) -> Option<oneshot::Sender<bool>> {
    let voice = app.try_state::<VoiceState>()?;
    let mut replies = voice.replies();
    let Replies { now, next } = &mut *replies;
    now.iter_mut().chain(next).find(|c| c.token == token)?.ended.take()
}

/// No one line is waited for longer than this.
const LONGEST_LINE: Duration = Duration::from_secs(180);
/// The id of lines said with `say_and_wait`, in the 'speech' events.
const LINE_ID: &str = "line";

/// Says one line in `tone` and waits for it. True when it was spoken to its end; false when spoken replies
/// are off, it was cut off (Esc, Stop, barge-in, another reply), or nothing could speak. A line asked for
/// while the one before is still being said follows it with no gap.
#[allow(dead_code, reason = "Lessons says its lines with it")]
pub async fn say_and_wait(app: &AppHandle, text: &str, tone: Tone) -> bool {
    if !replies_on(app) {
        return false;
    }
    let (tx, ended) = oneshot::channel();
    let ask = Ask { id: LINE_ID.into(), raw: text, voice: None, tuning: None, tone: Some(tone), follow: true, ended: Some(tx) };
    match say(app, ask).await {
        Ok(Some(_)) => tokio::time::timeout(LONGEST_LINE, ended).await.is_ok_and(|r| r.unwrap_or(false)),
        // Nothing to say is said.
        Ok(None) => true,
        Err(e) => {
            log::info!("voice: a line was not spoken: {e}");
            false
        }
    }
}

/// Makes the line that comes next while the one before is being said, so `say_and_wait` with the same
/// text and tone starts at once. Any stop drops it.
#[allow(dead_code, reason = "Lessons makes its next line with it")]
pub fn prepare_line(app: &AppHandle, text: &str, tone: Tone) {
    if !replies_on(app) {
        return;
    }
    let Ok(Some(plan)) = Plan::of(app, text, None, None, Some(tone)) else { return };
    let Some(dir) = app.try_state::<AppState>().and_then(|s| phonon::model_dir(&s.paths.models())) else { return };
    if plan.voice_id != APPLE_VOICE {
        phonon::prepare(dir, plan.key(), plan.voice_id, &plan.lines);
    }
}

/// Starts the voice worker when Flow may speak soon and it is not running.
pub fn warm_up(app: &AppHandle) {
    if !replies_on(app) {
        return;
    }
    let Some(state) = app.try_state::<AppState>() else { return };
    if !PhononBackend.ready(app, &state.settings.get().agent_voice) {
        return;
    }
    let Some(dir) = phonon::model_dir(&state.paths.models()) else { return };
    tauri::async_runtime::spawn(async move {
        if let Err(e) = phonon::warm(&dir).await {
            log::info!("voice: the voice worker did not start ahead of time: {e}");
        }
    });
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
                "voiceStart" => heard(&app, event.data.get("id").and_then(Value::as_str).unwrap_or("")),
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
    let Some(said) = word_range(data) else { return };
    let token = data.get("id").and_then(Value::as_str).unwrap_or("");
    // The voice counts in the spoken words; the caption shows the written ones.
    let shown = app.try_state::<VoiceState>().and_then(|v| v.replies().now.as_ref().and_then(|c| c.spans.iter().find(|s| said[0] < s.said[1]).map(|s| s.shown)));
    set_range(app, token, shown.unwrap_or(said));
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
