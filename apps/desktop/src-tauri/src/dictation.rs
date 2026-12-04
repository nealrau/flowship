//! The dictation runtime: key events in, text at the cursor out.
//!
//! Threads and tasks:
//! * The platform key listener (its own thread) sends raw `KeyEvent`s.
//! * A forwarder thread stamps them with the time they happened and passes
//!   them to the dictation thread.
//! * The dictation thread owns `flowship_core::dictation::Dictation`. It feeds
//!   it keys, bubble clicks, "the mic is live", and a 100 ms tick, and performs
//!   the quick actions itself (bubble state, sounds, Esc capture).
//! * Slow work (reading the field, recording, recognition, cleanup, insertion)
//!   runs in one async worker that takes operations in order, so a cancel can
//!   never overtake the start it cancels. The worker reports back with
//!   `finished` or `reset`.

use crate::bubble::{ActionKind, BubbleAction, BubbleState};
use crate::db::{AppRef, HistoryEntry};
use crate::platform::{self, FieldContext, InsertMethod, KeyEvent, PlatformError};
use crate::scribe;
use crate::settings::CommandModifier;
use crate::speech::{Backend, Recording, SpeechError, StartOptions, Transcript};
use crate::state::AppState;
use flowship_core::dictation::{Action, DEFAULT_MAX_MS, Dictation, Event, Mode, UNDO_WINDOW_MS};
use flowship_core::{DictEntry, Snippet};
use serde_json::json;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

/// Characters read before and after the cursor.
pub const CONTEXT_CHARS: usize = 800;
pub const PASSWORD_MESSAGE: &str = "That is a password field, so FlowShip did not type there.";
const NOTHING_HEARD: &str = "FlowShip did not hear any words.";
const TICK: Duration = Duration::from_millis(100);
/// Undo keeps only recordings at least this long (shorter ones were taps).
const MIN_KEPT: Duration = Duration::from_millis(500);
/// When FlowShip looks back at the field to learn a corrected spelling.
const LEARN_AFTER: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiCommand {
    Start { hands_free: bool, command: bool },
    Stop,
    Cancel,
    Undo,
    /// The error bubble's Retry: load the speech model again, then finish the
    /// recording that was waiting for it, if there is one.
    Retry,
}

enum Input {
    Key(KeyEvent, Instant),
    MicLive(Instant),
    Ui(UiCommand),
    Finished,
    Reset,
    SettingsChanged,
}

/// Sends work to the dictation thread. Cheap to clone.
#[derive(Clone)]
pub struct DictationHandle {
    tx: Sender<Input>,
}

pub struct DictationReceiver(Receiver<Input>);

pub fn channel() -> (DictationHandle, DictationReceiver) {
    let (tx, rx) = mpsc::channel();
    (DictationHandle { tx }, DictationReceiver(rx))
}

impl DictationHandle {
    pub fn ui(&self, command: UiCommand) {
        let _ = self.tx.send(Input::Ui(command));
    }

    pub fn settings_changed(&self) {
        let _ = self.tx.send(Input::SettingsChanged);
    }

    pub fn mic_live(&self) {
        let _ = self.tx.send(Input::MicLive(Instant::now()));
    }

    fn finished(&self) {
        let _ = self.tx.send(Input::Finished);
    }

    fn reset(&self) {
        let _ = self.tx.send(Input::Reset);
    }
}

/// Starts the key listener, the dictation thread, and the worker.
pub fn spawn(app: AppHandle, rx: DictationReceiver, handle: DictationHandle) {
    let (ops_tx, ops_rx) = unbounded_channel::<Op>();
    let worker_app = app.clone();
    tauri::async_runtime::spawn(async move { worker(worker_app, ops_rx).await });

    start_key_listener(app.clone(), handle);

    let thread_app = app.clone();
    let spawned = std::thread::Builder::new().name("flowship-dictation".into()).spawn(move || {
        let mut runtime = Runtime::new(thread_app, ops_tx);
        runtime.run(rx.0);
    });
    if let Err(e) = spawned {
        log::error!("could not start the dictation thread: {e}");
    }
}

/// Starts the platform listener, retrying every 2 s until the needed
/// permission is granted (onboarding grants it while the app runs), and again
/// after the listener is lost, so turning Accessibility back on is enough
/// (D96). While it waits, the log says what each Accessibility check reports
/// every 30 s, so a Mac where the keys stay silent can be read from its log.
fn start_key_listener(app: AppHandle, handle: DictationHandle) {
    let spawned = std::thread::Builder::new().name("flowship-keys".into()).spawn(move || {
        let (ktx, krx) = mpsc::channel::<KeyEvent>();
        'listen: loop {
            let mut tries = 0u32;
            loop {
                let trigger = match app.try_state::<AppState>() {
                    Some(state) => state.settings.get().push_key.trigger(),
                    None => crate::settings::Settings::default().push_key.trigger(),
                };
                match platform::start_key_listener(trigger, ktx.clone()) {
                    Ok(()) => {
                        log::info!("key listener started{}", if tries > 0 { format!(" after {} s", tries * 2) } else { String::new() });
                        break;
                    }
                    Err(e) => {
                        if tries.is_multiple_of(15) {
                            let checks = platform::accessibility_checks()
                                .map(|(trusted, tap)| format!(" (Accessibility reports {trusted}, a key tap can be made: {tap})"))
                                .unwrap_or_default();
                            log::warn!("key listener not started yet: {e}{checks}");
                        }
                        tries = tries.saturating_add(1);
                        std::thread::sleep(Duration::from_secs(2));
                    }
                }
            }
            for event in krx.iter() {
                let lost = matches!(event, KeyEvent::ListenerLost);
                if handle.tx.send(Input::Key(event, Instant::now())).is_err() {
                    return;
                }
                if lost {
                    // Listen again as soon as the grant is back.
                    continue 'listen;
                }
            }
            return;
        }
    });
    if let Err(e) = spawned {
        log::error!("could not start the key listener thread: {e}");
    }
}

/* ------------------------------------------------------- dictation thread */

struct Runtime {
    app: AppHandle,
    machine: Dictation,
    epoch: Instant,
    ops: UnboundedSender<Op>,
    last_tick: Instant,
    recording: bool,
    start_sound_played: bool,
    /// The UI started a recording that the key does not hold (practice box, tray).
    ui_hold: bool,
    double_tap: bool,
}

impl Runtime {
    fn new(app: AppHandle, ops: UnboundedSender<Op>) -> Runtime {
        let double_tap = app.try_state::<AppState>().map(|s| s.settings.get().hands_free.double_tap).unwrap_or(true);
        Runtime {
            app,
            machine: Dictation::new(DEFAULT_MAX_MS, double_tap),
            epoch: Instant::now(),
            ops,
            last_tick: Instant::now(),
            recording: false,
            start_sound_played: false,
            ui_hold: false,
            double_tap,
        }
    }

    fn run(&mut self, rx: Receiver<Input>) {
        loop {
            let wait = TICK.saturating_sub(self.last_tick.elapsed());
            match rx.recv_timeout(wait) {
                Ok(input) => self.on_input(input),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            if self.last_tick.elapsed() >= TICK {
                self.last_tick = Instant::now();
                self.feed(Event::Tick, Instant::now());
                if let Some(state) = self.app.try_state::<AppState>() {
                    state.bubble.tick();
                }
            }
        }
    }

    fn ms(&self, at: Instant) -> u64 {
        at.saturating_duration_since(self.epoch).as_millis() as u64
    }

    fn on_input(&mut self, input: Input) {
        match input {
            Input::Key(key, at) => self.on_key(key, at),
            Input::MicLive(at) => {
                if self.recording && !self.start_sound_played {
                    self.start_sound_played = true;
                    self.sound("start");
                }
                self.feed(Event::MicLive, at);
            }
            Input::Ui(command) => self.on_ui(command),
            Input::Finished => self.feed(Event::Finished, Instant::now()),
            Input::Reset => self.reset(),
            Input::SettingsChanged => self.apply_settings(),
        }
    }

    fn on_key(&mut self, key: KeyEvent, at: Instant) {
        let Some((with_space, modifier)) =
            self.app.try_state::<AppState>().map(|s| s.settings.get()).map(|s| (s.hands_free.with_space, s.command_modifier))
        else {
            return;
        };
        let event = match key {
            KeyEvent::TriggerDown => Event::TriggerDown,
            KeyEvent::TriggerUp => {
                self.ui_hold = false;
                Event::TriggerUp
            }
            KeyEvent::SpaceWithTrigger if with_space => Event::SpaceWithTrigger,
            KeyEvent::CommandWithTrigger if modifier != CommandModifier::Off => Event::CommandWithTrigger,
            KeyEvent::SpaceWithTrigger | KeyEvent::CommandWithTrigger | KeyEvent::OtherWithTrigger => Event::OtherWithTrigger,
            // One Esc, routed: dictation while it records, else Agent and speech (escape.rs).
            KeyEvent::Escape => match crate::escape::route() {
                crate::escape::Route::Dictation => Event::Escape,
                crate::escape::Route::StopAgent => {
                    crate::escape::stop_agent_and_speech();
                    return;
                }
                crate::escape::Route::Ignore => return,
            },
            KeyEvent::ListenerLost => {
                log::warn!("the key listener stopped");
                if let Some(state) = self.app.try_state::<AppState>() {
                    state.bubble.error("FlowShip lost access to the keyboard. Turn FlowShip on in System Settings, Privacy & Security, Accessibility, and it listens again.");
                }
                crate::commands::emit_permissions(self.app.clone());
                return;
            }
        };
        self.feed(event, at);
    }

    fn on_ui(&mut self, command: UiCommand) {
        let now = Instant::now();
        match command {
            UiCommand::Start { hands_free, command } => {
                if !self.machine.is_idle() {
                    return;
                }
                self.feed(Event::TriggerDown, now);
                if command {
                    self.ui_hold = true;
                    self.feed(Event::CommandWithTrigger, now);
                } else if hands_free {
                    self.feed(Event::SpaceWithTrigger, now);
                    self.feed(Event::TriggerUp, now);
                } else {
                    self.ui_hold = true;
                }
            }
            UiCommand::Stop => {
                if self.ui_hold {
                    self.ui_hold = false;
                    self.feed(Event::TriggerUp, now);
                } else {
                    self.feed(Event::StopClicked, now);
                }
            }
            UiCommand::Cancel => {
                self.ui_hold = false;
                self.feed(Event::CancelClicked, now);
            }
            UiCommand::Undo => self.feed(Event::UndoClicked, now),
            UiCommand::Retry => {
                if !self.machine.is_idle() {
                    return;
                }
                if let Some(state) = self.app.try_state::<AppState>() {
                    state.bubble.set_state(BubbleState::Processing);
                }
                let _ = self.ops.send(Op::Retry);
            }
        }
    }

    fn feed(&mut self, event: Event, at: Instant) {
        let actions = self.machine.handle(event, self.ms(at));
        for action in actions {
            self.perform(action);
        }
    }

    fn perform(&mut self, action: Action) {
        let app = self.app.clone();
        let Some(state) = app.try_state::<AppState>() else { return };
        match action {
            Action::StartRecording => {
                // The user started talking: Flow stops speaking at once.
                crate::escape::barge_in();
                self.recording = true;
                self.start_sound_played = false;
                crate::tray::set_listening(&app, true);
                state.bubble.begin(None, None);
                let _ = self.ops.send(Op::Start);
            }
            Action::SetMode(mode) => {
                let bubble_state = match mode {
                    Mode::Hold => BubbleState::Listening,
                    Mode::HandsFree => BubbleState::Handsfree,
                    Mode::Command => BubbleState::Command,
                };
                state.bubble.set_state(bubble_state);
                if mode != Mode::Hold {
                    play(&state, "lock");
                }
            }
            Action::StopAndProcess(mode) => {
                self.recording = false;
                self.ui_hold = false;
                crate::tray::set_listening(&app, false);
                let _ = app.emit("level", 0.0f32);
                state.bubble.set_state(BubbleState::Processing);
                if self.start_sound_played {
                    play(&state, "stop");
                }
                let _ = self.ops.send(Op::Stop(mode));
            }
            Action::Cancel { undoable } => {
                self.recording = false;
                self.ui_hold = false;
                crate::tray::set_listening(&app, false);
                let _ = app.emit("level", 0.0f32);
                if undoable {
                    state.bubble.finish(BubbleState::Cancelled, None, Duration::from_millis(UNDO_WINDOW_MS));
                    play(&state, "cancel");
                } else {
                    // A tap, a stray chord, or a hold that ended before the microphone started.
                    state.bubble.hide();
                }
                let _ = self.ops.send(Op::Cancel { undoable });
            }
            Action::Undo => {
                state.bubble.set_state(BubbleState::Processing);
                let _ = self.ops.send(Op::Undo);
            }
            Action::CaptureEscape(on) => crate::escape::set_dictation(on),
            Action::WarnTimeLimit { remaining_ms } => {
                let minutes = remaining_ms.div_ceil(60_000).max(1);
                let unit = if minutes == 1 { "minute" } else { "minutes" };
                state.bubble.set_message(format!("{minutes} {unit} left in this recording."));
                play(&state, "lock");
            }
            Action::HideBubble => state.bubble.hide(),
        }
    }

    fn sound(&self, name: &'static str) {
        if let Some(state) = self.app.try_state::<AppState>() {
            play(&state, name);
        }
    }

    /// Back to idle after a failed start; the bubble already shows why.
    fn reset(&mut self) {
        self.machine = Dictation::new(DEFAULT_MAX_MS, self.double_tap);
        self.recording = false;
        self.ui_hold = false;
        crate::escape::set_dictation(false);
        crate::tray::set_listening(&self.app, false);
    }

    fn apply_settings(&mut self) {
        let Some(settings) = self.app.try_state::<AppState>().map(|s| s.settings.get()) else { return };
        platform::set_trigger(settings.push_key.trigger());
        if settings.hands_free.double_tap != self.double_tap {
            self.double_tap = settings.hands_free.double_tap;
            if self.machine.is_idle() {
                self.machine = Dictation::new(DEFAULT_MAX_MS, self.double_tap);
            }
        }
    }
}

/// Plays an interface sound through the engine when sounds are on (macOS).
pub fn play(state: &AppState, name: &'static str) {
    let settings = state.settings.get();
    if !settings.sounds || !state.engine.is_available() {
        return;
    }
    state.engine.fire("sound.play", json!({ "name": name, "volume": settings.sound_volume }), Duration::from_secs(2));
}

/* ----------------------------------------------------------------- worker */

enum Op {
    Start,
    Stop(Mode),
    Cancel { undoable: bool },
    Undo,
    Retry,
}

struct Active {
    rec: Recording,
    ctx: FieldContext,
    names: Vec<String>,
}

/// A recording kept for later: a cancel's undo window, or a recording whose
/// speech model did not load (Retry finishes it).
struct Kept {
    path: PathBuf,
    backend: Backend,
    locale: String,
    strings: Vec<String>,
    ctx: FieldContext,
    names: Vec<String>,
    mode: Mode,
}

/// Shows a speech error, with the button that fixes it when there is one:
/// Download for a speech model that is not here, Retry for one that did not
/// load. Dictation never switches to another engine instead (D74).
fn report(state: &AppState, e: &SpeechError) {
    match e {
        SpeechError::ModelMissing { id, name } => match state.models.progress(id) {
            Some(p) => state.bubble.error(format!("{name} is still downloading ({:.0}%). Dictation works when it is done.", p * 100.0)),
            None => state.bubble.error_with_action(
                e.to_string(),
                BubbleAction { kind: ActionKind::Download, label: "Download".into(), model_id: Some(id.to_string()) },
            ),
        },
        SpeechError::ModelFailed { id, .. } => {
            state.bubble.error_with_action(e.to_string(), BubbleAction { kind: ActionKind::Retry, label: "Retry".into(), model_id: Some(id.to_string()) })
        }
        _ => state.bubble.error(e.to_string()),
    }
    play(state, "error");
}

async fn worker(app: AppHandle, mut ops: UnboundedReceiver<Op>) {
    let mut active: Option<Active> = None;
    let mut kept: Option<Kept> = None;
    // A recording that ended while its speech model would not load, for Retry.
    let mut waiting: Option<Kept> = None;
    while let Some(op) = ops.recv().await {
        let Some(state) = app.try_state::<AppState>() else { continue };
        match op {
            Op::Start => {
                if let Some(stale) = active.take() {
                    let _ = state.speech.cancel(&stale.rec).await;
                }
                // A new recording ends the undo window of the last cancel, and any wait for Retry.
                for old in [kept.take(), waiting.take()].into_iter().flatten() {
                    let _ = std::fs::remove_file(&old.path);
                }
                match begin(&state).await {
                    Ok(a) => active = Some(a),
                    Err(e) => {
                        report(&state, &e);
                        state.dictation.reset();
                    }
                }
            }
            Op::Stop(mode) => {
                if let Some(a) = active.take() {
                    match state.speech.stop(&a.rec).await {
                        Ok(t) => deliver(&app, &state, mode, t, &a.ctx, a.names).await,
                        Err(e) => {
                            log::warn!("dictation failed during recognition");
                            if let SpeechError::ModelFailed { audio_path: Some(path), .. } = &e {
                                waiting = Some(Kept {
                                    path: path.clone(),
                                    backend: a.rec.backend,
                                    locale: a.rec.locale.clone(),
                                    strings: a.rec.contextual_strings.clone(),
                                    ctx: a.ctx,
                                    names: a.names,
                                    mode,
                                });
                            }
                            report(&state, &e);
                        }
                    }
                }
                state.dictation.finished();
            }
            Op::Cancel { undoable } => {
                if let Some(a) = active.take() {
                    let long_enough = a.rec.started.elapsed() >= MIN_KEPT;
                    if let Some(path) = state.speech.cancel(&a.rec).await {
                        if undoable && long_enough {
                            if let Some(old) = kept.take() {
                                let _ = std::fs::remove_file(&old.path);
                            }
                            kept = Some(Kept {
                                path,
                                backend: a.rec.backend,
                                locale: a.rec.locale.clone(),
                                strings: a.rec.contextual_strings.clone(),
                                ctx: a.ctx,
                                names: a.names,
                                mode: Mode::Hold,
                            });
                        } else {
                            // Taps and accidental chords are never kept.
                            let _ = std::fs::remove_file(&path);
                        }
                    }
                }
            }
            Op::Undo => {
                match kept.take() {
                    Some(k) => match state.speech.transcribe_file(k.backend, &k.path, &k.locale, &k.strings).await {
                        Ok(t) => deliver(&app, &state, k.mode, t, &k.ctx, k.names).await,
                        Err(e) => report(&state, &e),
                    },
                    None => state.bubble.hide(),
                }
                state.dictation.finished();
            }
            Op::Retry => {
                // The model of the waiting recording, else the one chosen in Settings.
                let model = waiting
                    .as_ref()
                    .and_then(|w| match w.backend {
                        Backend::Open(id) => Some(id),
                        Backend::Apple => None,
                    })
                    .or_else(|| crate::models::speech_model(&state.settings.get().speech_engine).map(|m| m.id));
                match model {
                    None => state.bubble.hide(),
                    Some(id) => match state.speech.reload(id).await {
                        Err(e) => report(&state, &e),
                        Ok(()) => match waiting.take() {
                            Some(w) => match state.speech.transcribe_file(w.backend, &w.path, &w.locale, &w.strings).await {
                                Ok(t) => deliver(&app, &state, w.mode, t, &w.ctx, w.names).await,
                                Err(e) => report(&state, &e),
                            },
                            // Nothing was waiting: the model is ready for the next dictation.
                            None => state.bubble.hide(),
                        },
                    },
                }
            }
        }
    }
}

async fn capture(max_chars: usize) -> FieldContext {
    tauri::async_runtime::spawn_blocking(move || platform::capture_context(max_chars)).await.unwrap_or_default()
}

fn app_ref(ctx: &FieldContext) -> Option<AppRef> {
    if ctx.app.id.is_empty() && ctx.app.name.is_empty() {
        return None;
    }
    let name = if ctx.app.name.is_empty() { ctx.app.id.clone() } else { ctx.app.name.clone() };
    Some(AppRef { name, bundle_id: ctx.app.id.clone() })
}

pub fn dictionary_entries(state: &AppState) -> Vec<DictEntry> {
    state.db.dictionary_list().unwrap_or_default().into_iter().map(|d| DictEntry { term: d.term, heard_as: d.heard_as }).collect()
}

pub fn snippet_entries(state: &AppState) -> Vec<Snippet> {
    state.db.snippets_list().unwrap_or_default().into_iter().map(|s| Snippet { trigger: s.trigger, expansion: s.expansion }).collect()
}

/// Reads the field, picks the recognizer, and starts recording.
async fn begin(state: &AppState) -> Result<Active, SpeechError> {
    let settings = state.settings.get();
    let ctx = capture(CONTEXT_CHARS).await;
    let names = if settings.smart_mode { crate::context::extract_names(&ctx.nearby_text, &ctx.window_title) } else { Vec::new() };
    // The user's own name is always in play: as a word to listen for, and for corrections.
    let names = crate::context::with_own_names(names, &settings.display_name);
    let mut strings = crate::context::contextual_strings(&dictionary_entries(state), &names, crate::context::MAX_CONTEXTUAL_STRINGS);
    // Then the names used most from what Flow knows (D83).
    for hint in state.knowledge.hints() {
        if strings.len() >= crate::context::MAX_CONTEXTUAL_STRINGS {
            break;
        }
        if !strings.iter().any(|s| s.eq_ignore_ascii_case(&hint)) {
            strings.push(hint);
        }
    }
    let kind = scribe::app_kind(&settings, &ctx.app.id, &ctx.window_title, ctx.url.as_deref());
    state.bubble.set_target(app_ref(&ctx), scribe::smart_label(&settings, kind));
    let backend = state.speech.backend_for(&settings.speech_engine)?;
    let options = StartOptions { locale: settings.language.clone(), contextual_strings: strings, partials: true, sounds: settings.sounds };
    let rec = state.speech.start(backend, options).await?;
    Ok(Active { rec, ctx, names })
}

/// Processes a transcript and puts the result where the user is typing.
async fn deliver(app: &AppHandle, state: &AppState, mode: Mode, transcript: Transcript, start_ctx: &FieldContext, names: Vec<String>) {
    let discard_audio = || {
        if let Some(path) = &transcript.audio_path {
            let _ = std::fs::remove_file(path);
        }
    };
    if transcript.text.trim().is_empty() {
        discard_audio();
        state.bubble.error(NOTHING_HEARD);
        return;
    }
    let settings = state.settings.get();
    // The text goes where the cursor is now; fall back to what was read at the start.
    let now_ctx = capture(CONTEXT_CHARS).await;
    let ctx = if now_ctx.app.id.is_empty() && !start_ctx.app.id.is_empty() { start_ctx.clone() } else { now_ctx };
    if ctx.secure {
        // Speech meant for a password field is not kept anywhere.
        discard_audio();
        state.bubble.error(PASSWORD_MESSAGE);
        play(state, "error");
        return;
    }

    // The wake word (D85): what follows "Hey Flow" goes to Flow; what came before is typed as usual.
    let wake = if mode != Mode::Command && settings.wake_enabled { flowship_core::wake::find_wake(&transcript.text, &settings.wake_word) } else { None };
    if let Some(w) = &wake
        && w.before.trim().is_empty()
    {
        state.bubble.finish(BubbleState::Inserted, Some(format!("{} is on it", crate::brand::assistant_name())), Duration::from_millis(1600));
        play(state, "done");
        crate::wake::hand_to_flow(app, w.clone(), crate::wake::Dictated { app: ctx.app.name.clone(), title: ctx.window_title.clone(), text: String::new() });
        return;
    }
    let heard = wake.as_ref().map_or_else(|| transcript.text.clone(), |w| w.before.clone());

    let mut on_screen: Vec<String> = Vec::new();
    let (text, edits, kind, replace, history_mode) = if mode == Mode::Command {
        let selection = ctx
            .selection
            .clone()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| start_ctx.selection.clone().filter(|s| !s.trim().is_empty()));
        if !crate::llm::ready(&state.paths.models()) {
            state.bubble.error("Voice edits need Flow's on-device model. Download it in Settings, Speech.");
            play(state, "error");
            return;
        }
        let params = json!({ "instruction": transcript.text, "selection": selection.clone().unwrap_or_default(), "appName": ctx.app.name });
        let edited = crate::llm::request(&state.paths.models(), "llm.edit", params, Duration::from_secs(20)).await;
        let text = match edited.ok().and_then(|v| v.get("text").and_then(|t| t.as_str()).map(str::to_string)) {
            Some(t) if !t.trim().is_empty() => t,
            _ => {
                state.bubble.error("The voice edit did not work this time.");
                play(state, "error");
                return;
            }
        };
        (text, vec!["voice edit".to_string()], None, selection.is_some(), "command")
    } else {
        let names = if names.is_empty() && settings.smart_mode { crate::context::extract_names(&ctx.nearby_text, &ctx.window_title) } else { names };
        let names = crate::context::with_own_names(names, &settings.display_name);
        on_screen = names.clone();
        // What Flow knows from this Mac (D83): empty unless the user allowed it.
        let known = state.knowledge.known();
        let lexicon = if known.is_empty() { None } else { crate::knowledge::lexicon() };
        let target = scribe::Target {
            app_id: &ctx.app.id,
            app_name: &ctx.app.name,
            window_title: &ctx.window_title,
            url: ctx.url.as_deref(),
            names,
            before_cursor: ctx.before_cursor.clone(),
            after_cursor: ctx.after_cursor.clone(),
            known,
            lexicon,
        };
        let plan = scribe::plan(&settings, dictionary_entries(state), snippet_entries(state), target, crate::llm::ready(&state.paths.models()));
        let out = scribe::run(&state.paths.models(), &heard, &plan).await;
        (out.text, out.edits, plan.kind, false, "dictation")
    };
    if text.trim().is_empty() {
        state.bubble.error(NOTHING_HEARD);
        return;
    }

    let method = insert(&ctx, &text, replace).await;
    let method = match method {
        Ok(m) => m,
        Err(PlatformError::SecureField) => {
            discard_audio();
            state.bubble.error(PASSWORD_MESSAGE);
            play(state, "error");
            return;
        }
        Err(e) => {
            log::warn!("insertion failed ({e}); copying instead");
            match platform::copy_to_clipboard(&text) {
                Ok(()) => InsertMethod::Clipboard,
                Err(_) => {
                    state.bubble.error("FlowShip could not type or copy the text.");
                    play(state, "error");
                    return;
                }
            }
        }
    };
    match method {
        InsertMethod::Clipboard => state.bubble.finish(BubbleState::Copied, Some(text.trim().to_string()), Duration::from_secs(6)),
        _ if wake.is_some() => state.bubble.finish(BubbleState::Inserted, Some(format!("Inserted. {} is on it", crate::brand::assistant_name())), Duration::from_millis(1800)),
        _ => state.bubble.finish(BubbleState::Inserted, None, Duration::from_millis(1200)),
    }
    play(state, "done");
    state.set_last_text(text.clone());

    let entry = HistoryEntry {
        id: crate::db::new_id(),
        created_at: crate::db::now_iso(),
        app: app_ref(&ctx),
        mode: history_mode.to_string(),
        raw: heard.clone(),
        text: text.clone(),
        duration_ms: transcript.duration_ms,
        words: text.split_whitespace().count() as u32,
        language: transcript.locale.clone(),
        inserted_via: method_id(method).to_string(),
        edits,
        app_kind: kind.map(|k| k.id().to_string()),
    };
    let audio = transcript.audio_path.as_ref().map(|p| p.to_string_lossy().to_string());
    match state.db.history_insert(&entry, audio.as_deref()) {
        Ok(()) => {
            let _ = app.emit("history", &entry);
            crate::stats::record(app, &entry.text, entry.duration_ms);
            if let Err(e) = state.db.history_purge(settings.history_retention_days) {
                log::warn!("history cleanup failed: {e}");
            }
        }
        Err(e) => log::warn!("could not save history: {e}"),
    }

    // Flow learns the app, the site, and names on screen the user said (D83).
    if mode != Mode::Command {
        let knowledge = state.knowledge.clone();
        let (app_name, bundle, url, title, said) = (ctx.app.name.clone(), ctx.app.id.clone(), ctx.url.clone(), ctx.window_title.clone(), text.clone());
        tauri::async_runtime::spawn_blocking(move || knowledge.learn_dictation(&app_name, &bundle, url.as_deref(), &title, &on_screen, &said));
    }

    if let Some(w) = wake {
        crate::wake::hand_to_flow(app, w, crate::wake::Dictated { app: ctx.app.name.clone(), title: ctx.window_title.clone(), text: text.clone() });
    }

    let typed = matches!(method, InsertMethod::Paste | InsertMethod::Accessibility | InsertMethod::Typing);
    if typed && mode != Mode::Command && settings.learn_corrections {
        schedule_learning(app.clone(), text, ctx.before_cursor.clone(), ctx.after_cursor.clone());
    }
}

async fn insert(ctx: &FieldContext, text: &str, replace: bool) -> Result<InsertMethod, PlatformError> {
    let ctx = ctx.clone();
    let text = text.to_string();
    tauri::async_runtime::spawn_blocking(move || if replace { platform::replace_selection(&text, &ctx) } else { platform::insert_text(&text, &ctx) })
        .await
        .unwrap_or_else(|e| Err(PlatformError::Other(format!("insertion stopped unexpectedly: {e}"))))
}

pub fn method_id(method: InsertMethod) -> &'static str {
    match method {
        InsertMethod::Paste => "paste",
        InsertMethod::Accessibility => "accessibility",
        InsertMethod::Typing => "typing",
        InsertMethod::Clipboard => "clipboard",
    }
}

/// About 10 s after inserting, compares the field with what FlowShip typed. A
/// single corrected spelling becomes a learned dictionary word. The field text
/// is held in memory only for the comparison.
fn schedule_learning(app: AppHandle, inserted: String, before: String, after: String) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(LEARN_AFTER).await;
        let Some(state) = app.try_state::<AppState>() else { return };
        if !state.settings.get().learn_corrections {
            return;
        }
        let now = tauri::async_runtime::spawn_blocking(platform::read_focused_text).await.ok().flatten();
        let Some(now) = now else { return };
        let Some(region) = scribe::inserted_region(&now, &before, &after) else { return };
        let Some(correction) = flowship_core::learn::detect_correction(inserted.trim(), region.trim()) else { return };
        match state.db.dictionary_learn(&correction.corrected) {
            Ok(Some(entry)) => {
                log::info!("learned a word from a correction");
                let _ = app.emit("learned-word", &entry);
            }
            Ok(None) => {}
            Err(e) => log::warn!("could not save a learned word: {e}"),
        }
    });
}

/* -------------------------------------------------------- last transcript */

/// Pastes the last transcript at the cursor (tray menu).
pub fn paste_last(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let Some(state) = app.try_state::<AppState>() else { return };
        let Some(text) = state.last_text() else {
            state.bubble.error("Nothing to paste yet.");
            return;
        };
        let ctx = capture(CONTEXT_CHARS).await;
        if ctx.secure {
            state.bubble.error(PASSWORD_MESSAGE);
            return;
        }
        match insert(&ctx, &text, false).await {
            Ok(InsertMethod::Clipboard) => state.bubble.finish(BubbleState::Copied, Some(text), Duration::from_secs(6)),
            Ok(_) => state.bubble.finish(BubbleState::Inserted, None, Duration::from_millis(1200)),
            Err(PlatformError::SecureField) => state.bubble.error(PASSWORD_MESSAGE),
            Err(e) => {
                log::warn!("paste last failed: {e}");
                state.bubble.error("FlowShip could not paste there.");
            }
        }
    });
}

/// Copies the last transcript to the clipboard.
pub fn copy_last(state: &AppState) -> Result<(), String> {
    let text = state.last_text().ok_or_else(|| "Nothing to copy yet.".to_string())?;
    platform::copy_to_clipboard(&text).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn method_ids_match_the_bridge() {
        assert_eq!(method_id(InsertMethod::Paste), "paste");
        assert_eq!(method_id(InsertMethod::Clipboard), "clipboard");
        assert_eq!(serde_json::to_value(InsertMethod::Accessibility).unwrap(), json!("accessibility"));
    }

    #[test]
    fn app_refs_fall_back_to_the_id() {
        let mut ctx = FieldContext::default();
        assert!(app_ref(&ctx).is_none());
        ctx.app.id = "com.apple.mail".into();
        assert_eq!(app_ref(&ctx), Some(AppRef { name: "com.apple.mail".into(), bundle_id: "com.apple.mail".into() }));
    }
}
