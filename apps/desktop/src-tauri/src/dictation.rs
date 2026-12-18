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

use crate::bubble::{ActionKind, BubbleAction, BubbleState, TranscriptStage};
use crate::db::{AppRef, HistoryEntry};
use crate::platform::{self, FieldContext, InsertMethod, KeyEvent, PlatformError};
use crate::scribe;
use crate::speech::{Backend, LiveOptions, Recording, SpeechError, StartOptions, Transcript};
use crate::state::AppState;
use flowship_core::bindings::{self, Function, Modifier};
use flowship_core::dictation::{Action, DEFAULT_MAX_MS, Dictation, Event, Mode, UNDO_WINDOW_MS};
use flowship_core::{DictEntry, Snippet, Stage};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

/// The recording in Assistant mode is a coding task for Code (a chord bound to Code), not a request for Agent.
static CODE_TASK: AtomicBool = AtomicBool::new(false);
/// The recording switched to Agent mode on the wake word heard in its live
/// words: at the end, what came before the wake word is typed and the rest
/// goes to Flow (`flowship_core::wake::after_switch`).
static WOKE: AtomicBool = AtomicBool::new(false);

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
    Start {
        hands_free: bool,
        command: bool,
    },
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
    /// The emergency stop: whatever the dictation does ends, with no undo.
    Emergency,
    /// The live words of the recording under way (the same words the popup shows).
    LiveWords(String),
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

    /// Ends a recording, its recognition and its typing (`crate::emergency`). Never waits.
    pub fn emergency_stop(&self) {
        let _ = self.tx.send(Input::Emergency);
    }

    pub fn mic_live(&self) {
        let _ = self.tx.send(Input::MicLive(Instant::now()));
    }

    /// New live words of the recording under way, checked for the wake word.
    pub fn live_words(&self, text: String) {
        let _ = self.tx.send(Input::LiveWords(text));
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
    // The always-on wake word listener, when the user turned it on (idea 1).
    crate::listen::start_at_launch(&app);
    // Saved keys are read now, not in the middle of the first task (idea 2).
    crate::vault::open_at_launch(&app);

    let thread_app = app.clone();
    let spawned = std::thread::Builder::new().name("flowship-dictation".into()).spawn(move || {
        let mut runtime = Runtime::new(thread_app, ops_tx);
        runtime.run(rx.0);
    });
    if let Err(e) = spawned {
        log::error!("could not start the dictation thread: {e}");
    }
}

/// Starts the platform listener, retrying until the needed permission is
/// granted (onboarding grants it while the app runs), and again after the
/// listener is lost, so turning Accessibility back on is enough (D96). It tries
/// every 2 s at first, then rarely, then only when the permission may have come
/// back (`restricted::wait_for_permission`: System Settings came forward). While it waits, the log says what each Accessibility check reports
/// every 30 s, so a Mac where the keys stay silent can be read from its log.
fn start_key_listener(app: AppHandle, handle: DictationHandle) {
    let spawned = std::thread::Builder::new().name("flowship-keys".into()).spawn(move || {
        let (ktx, krx) = mpsc::channel::<KeyEvent>();
        'listen: loop {
            let mut tries = 0u32;
            let since = Instant::now();
            let mut backoff = flowship_core::restricted::Backoff::new();
            loop {
                let settings = app.try_state::<AppState>().map(|state| state.settings.get()).unwrap_or_default();
                let trigger = settings.push_key.trigger();
                platform::set_bound_keys(&settings.triggers.bound_keys(settings.push_key));
                match platform::start_key_listener(trigger, ktx.clone()) {
                    Ok(()) => {
                        log::info!("key listener started{}", if tries > 0 { format!(" after {} s", since.elapsed().as_secs()) } else { String::new() });
                        break;
                    }
                    Err(e) => {
                        if tries.is_multiple_of(15) {
                            let checks = platform::accessibility_checks().map(|(trusted, tap)| format!(" (Accessibility reports {trusted}, a key tap can be made: {tap})")).unwrap_or_default();
                            log::warn!("key listener not started yet: {e}{checks}");
                        }
                        tries = tries.saturating_add(1);
                        if crate::restricted::wait_for_permission(backoff.next_ms()) {
                            backoff.reset();
                            // The system takes a moment to apply a grant.
                            std::thread::sleep(Duration::from_millis(300));
                        }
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
            Input::Emergency => {
                if !self.machine.is_idle() || self.recording {
                    WOKE.store(false, Ordering::SeqCst);
                    let _ = self.ops.send(Op::Cancel { undoable: false });
                    let _ = self.app.emit("level", 0.0f32);
                    if let Some(state) = self.app.try_state::<AppState>() {
                        state.bubble.hide();
                    }
                }
                self.reset();
            }
            Input::LiveWords(text) => self.on_live_words(&text),
        }
    }

    /// "Hey Flow" said during a dictation switches it to Agent mode as soon as
    /// the live words hold the wake word and a request (Step 1, c). Only with
    /// the wake word on, and never for a voice edit. Without live words (they
    /// are off, or this Mac shows words at the end), the final words do the
    /// same split when the key is let go.
    fn on_live_words(&mut self, text: &str) {
        if WOKE.load(Ordering::SeqCst) || !matches!(self.machine.mode(), Some(Mode::Hold | Mode::HandsFree)) {
            return;
        }
        let Some(settings) = self.app.try_state::<AppState>().map(|s| s.settings.get()) else { return };
        if !settings.wake_enabled || !flowship_core::wake::heard_live(text, &settings.wake_word) {
            return;
        }
        WOKE.store(true, Ordering::SeqCst);
        CODE_TASK.store(false, Ordering::SeqCst);
        log::info!("the wake word switched the dictation to Agent mode");
        let hands_free = self.machine.mode() == Some(Mode::HandsFree);
        self.feed(Event::WakeWord, Instant::now());
        // The popup and the notch turn from Dictating to Flow.
        if let Some(state) = self.app.try_state::<AppState>() {
            state.bubble.set_kind(crate::bubble::VoiceKind::Flow);
        }
        if hands_free {
            // Hands-free stays hands-free (a tap ends it); the popup says Flow is listening.
            if let Some(state) = self.app.try_state::<AppState>() {
                state.bubble.set_message(format!("{} is listening", crate::brand::assistant_name()));
            }
        }
    }

    fn on_key(&mut self, key: KeyEvent, at: Instant) {
        let Some(settings) = self.app.try_state::<AppState>().map(|s| s.settings.get()) else {
            return;
        };
        let (with_space, modifier) = (settings.hands_free.with_space, settings.command_modifier);
        let event = match key {
            KeyEvent::TriggerDown => {
                // The trigger alone starts the function bound to it (idea 1); dictation by default.
                let idle = self.machine.is_idle();
                // Keys are read on the user's layout; a layout switch shows up by the next chord.
                platform::refresh_key_layout();
                self.feed(Event::TriggerDown, at);
                if idle {
                    self.start_function(settings.triggers.alone(settings.push_key), at);
                }
                return;
            }
            KeyEvent::BoundWithTrigger(key) => {
                match settings.triggers.with_key(settings.push_key, key) {
                    Some(function) => self.chord(function, at),
                    None => self.feed(Event::OtherWithTrigger, at),
                }
                return;
            }
            KeyEvent::TriggerUp => {
                self.ui_hold = false;
                Event::TriggerUp
            }
            // fn + Control is Agent mode, fn + Option a voice edit, unless the user moved voice edits (Step 1).
            KeyEvent::CommandWithTrigger | KeyEvent::OptionWithTrigger => {
                let held = if key == KeyEvent::CommandWithTrigger { Modifier::Primary } else { Modifier::Secondary };
                if let Some(function) = bindings::modifier_function(held, modifier.voice_edit_key()) {
                    self.chord(function, at);
                }
                return;
            }
            KeyEvent::SpaceWithTrigger if with_space => Event::SpaceWithTrigger,
            KeyEvent::SpaceWithTrigger | KeyEvent::OtherWithTrigger => Event::OtherWithTrigger,
            // One Esc, routed: dictation while it records, else Agent and speech (escape.rs).
            KeyEvent::Escape => match crate::escape::route() {
                crate::escape::Route::Dictation => Event::Escape,
                crate::escape::Route::StopAgent => {
                    // Twice within a second while Flow acts; once while it only speaks.
                    crate::escape::pressed();
                    return;
                }
                crate::escape::Route::CloseNote => {
                    crate::escape::close_note();
                    return;
                }
                crate::escape::Route::Ignore => return,
            },
            // Tab or Esc answered the approval queue's front request (the key was taken at the tap; escape.rs has the order).
            KeyEvent::Answer { ticket, allow } => {
                crate::approvals::answer_key(&self.app, ticket, allow);
                return;
            }
            // Tab opened the question Flow asks the person (agent/ask.rs): its notch card takes the keyboard.
            KeyEvent::OpenQuestion { ticket } => {
                crate::agent::ask::open_from_key(&self.app, ticket);
                return;
            }
            KeyEvent::ListenerLost => {
                log::warn!("the key listener stopped");
                // A task that needs Accessibility stops cleanly and can be continued (restricted.rs).
                crate::restricted::look_now();
                if let Some(state) = self.app.try_state::<AppState>() {
                    state.bubble.error("FlowShip lost access to the keyboard. Turn FlowShip on in System Settings, Privacy & Security, Accessibility, and it listens again.");
                }
                crate::commands::emit_permissions(self.app.clone());
                return;
            }
        };
        self.feed(event, at);
    }

    /// A function bound to the trigger alone, right after the trigger went down.
    fn start_function(&mut self, function: Function, at: Instant) {
        CODE_TASK.store(function == Function::Code, Ordering::SeqCst);
        match function {
            Function::VoiceEdit => self.feed(Event::CommandWithTrigger, at),
            Function::Assistant | Function::Code => self.feed(Event::AssistantWithTrigger, at),
            Function::Dictation | Function::HandsFree | Function::PasteLast => {}
        }
    }

    /// A bound second key, or a modifier, pressed while the trigger is held.
    fn chord(&mut self, function: Function, at: Instant) {
        if matches!(function, Function::Assistant | Function::Code) && !matches!(self.machine.mode(), Some(Mode::Assistant)) {
            CODE_TASK.store(function == Function::Code, Ordering::SeqCst);
        }
        if let Some(event) = flowship_core::dictation::chord_event(function) {
            self.feed(event, at);
        }
        if function == Function::PasteLast {
            // The recording the trigger started is not speech: it was dropped; now paste.
            paste_last(self.app.clone());
        }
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
                // A new recording: no wake word heard in it yet.
                WOKE.store(false, Ordering::SeqCst);
                // The user started talking: Flow stops speaking at once.
                crate::escape::barge_in();
                self.recording = true;
                self.start_sound_played = false;
                crate::listen::set_dictation_mic(&app, true);
                state.bubble.begin(None, None);
                let _ = self.ops.send(Op::Start);
            }
            Action::SetMode(mode) => {
                let bubble_state = match mode {
                    Mode::Hold | Mode::Assistant => BubbleState::Listening,
                    Mode::HandsFree => BubbleState::Handsfree,
                    Mode::Command => BubbleState::Command,
                };
                state.bubble.set_state(bubble_state);
                if mode == Mode::Assistant {
                    state.bubble.set_kind(crate::bubble::VoiceKind::Flow);
                    state.bubble.set_message(format!("{} is listening", crate::brand::assistant_name()));
                }
                if mode != Mode::Hold {
                    play(&state, "lock");
                }
            }
            Action::StopAndProcess(mode) => {
                self.recording = false;
                self.ui_hold = false;
                crate::listen::set_dictation_mic(&app, false);
                let _ = app.emit("level", 0.0f32);
                state.bubble.set_state(BubbleState::Processing);
                if self.start_sound_played {
                    play(&state, "stop");
                }
                let _ = self.ops.send(Op::Stop(mode));
            }
            Action::Cancel { undoable } => {
                // An undo runs the recording again as a plain dictation (the final words still find the wake word).
                WOKE.store(false, Ordering::SeqCst);
                self.recording = false;
                self.ui_hold = false;
                crate::listen::set_dictation_mic(&app, false);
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
        crate::listen::set_dictation_mic(&self.app, false);
    }

    fn apply_settings(&mut self) {
        let Some(settings) = self.app.try_state::<AppState>().map(|s| s.settings.get()) else { return };
        platform::set_trigger(settings.push_key.trigger());
        platform::set_bound_keys(&settings.triggers.bound_keys(settings.push_key));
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

/// The bubble's words when a voice edit needs Flow's model `id` and it is not on the disk (its button runs the setup's pass).
pub(crate) fn voice_edit_missing(id: &str) -> String {
    format!("Voice edits need {}, Flow's on-device model, and it is not on this computer yet.", crate::brand::shown(id, "Flow's model"))
}

/// The bubble's words while a speech model's file is checked again ("Sounder is being checked ...").
pub(crate) fn being_checked(name: &str) -> String {
    format!("{name} is being checked on this computer. Try again in a moment.")
}

/// Shows a speech error, with the button that fixes it when there is one:
/// Download for a speech model that is not here, Retry for one that did not
/// load. Dictation never switches to another engine instead (D74).
fn report(state: &AppState, e: &SpeechError) {
    match e {
        SpeechError::ModelMissing { id, name } => match state.models.progress(id) {
            Some(p) => state.bubble.error(format!("{name} is still downloading ({:.0}%). Dictation works when it is done.", p * 100.0)),
            // On the disk but changed since its hash matched (or from an older version): it is being checked, not missing.
            None if crate::models::checking(&state.paths.models(), id) => state.bubble.error(being_checked(name)),
            None => state.bubble.error_with_action(e.to_string(), BubbleAction { kind: ActionKind::Download, label: "Download".into(), model_id: Some(id.to_string()) }),
        },
        SpeechError::ModelFailed { id, .. } => state.bubble.error_with_action(e.to_string(), BubbleAction { kind: ActionKind::Retry, label: "Retry".into(), model_id: Some(id.to_string()) }),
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
                match begin(&app, &state).await {
                    Ok(a) => active = Some(a),
                    Err(e) => {
                        report(&state, &e);
                        state.dictation.reset();
                    }
                }
            }
            Op::Stop(mode) => {
                if let Some(a) = active.take() {
                    // The person stopped speaking now: "text in the app N ms after the stop" counts from here.
                    let stopped = Instant::now();
                    let typed = crate::emergency::unless_stopped(crate::emergency::Kind::Dictation, async {
                        match state.speech.stop(&a.rec).await {
                            Ok(t) => {
                                deliver(&app, &state, mode, t, &a.ctx, a.names.clone(), stopped).await;
                                Ok(())
                            }
                            Err(e) => Err(e),
                        }
                    })
                    .await;
                    match typed {
                        // The emergency stop: nothing is typed, and the recording is let go.
                        None => {
                            let _ = state.speech.cancel(&a.rec).await;
                            let _ = std::fs::remove_file(state.speech.audio_dir().join(format!("{}.wav", a.rec.id)));
                        }
                        Some(Ok(())) => {}
                        Some(Err(e)) => {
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
                            kept = Some(Kept { path, backend: a.rec.backend, locale: a.rec.locale.clone(), strings: a.rec.contextual_strings.clone(), ctx: a.ctx, names: a.names, mode: Mode::Hold });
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
                        Ok(t) => {
                            crate::emergency::unless_stopped(crate::emergency::Kind::Dictation, deliver(&app, &state, k.mode, t, &k.ctx, k.names, Instant::now())).await;
                        }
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
                                Ok(t) => {
                                    crate::emergency::unless_stopped(crate::emergency::Kind::Dictation, deliver(&app, &state, w.mode, t, &w.ctx, w.names, Instant::now())).await;
                                }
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

/// How long a voice edit may take: 20 seconds, and a second more for every hundred characters selected (the model
/// writes the whole answer), up to two minutes. A page of text takes about half a minute on a small Mac.
fn edit_wait(selection_chars: usize) -> Duration {
    Duration::from_secs((20 + selection_chars as u64 / 100).min(120))
}

/// The bubble's words when a voice edit ran out of time. Requests to the model run one at a time, so the edit may have
/// been long, or may only have waited behind a long dictation: the words are true in both cases.
const EDIT_TOO_SLOW: &str = "That edit did not finish in time, so your text was not changed. Try again, or select less text.";

/// What the bubble says when a voice edit did not come back: the reason when the person can do something about it.
fn edit_failed(failure: Option<&str>) -> String {
    match failure {
        Some(e) if crate::llm::too_long_message(e).is_some() => crate::llm::too_long_message(e).unwrap_or_default().to_string(),
        Some(e) if crate::llm::cut_off(e) => EDIT_CUT_OFF.to_string(),
        Some(e) if crate::llm::timed_out(e) => EDIT_TOO_SLOW.to_string(),
        _ => "The voice edit did not work this time.".to_string(),
    }
}

/// The bubble's words when the model ran out of room before it finished the edited text: the part it wrote is never used.
const EDIT_CUT_OFF: &str = "That edit was too long to finish, so your text was not changed. Select less text or ask for a shorter result.";

/// What a voice edit does with the model's answer: put the text in place of the selection, or leave the selection
/// exactly as it was and say why in the bubble.
#[derive(Clone, Debug, PartialEq, Eq)]
enum EditOutcome {
    Use(String),
    Leave(String),
}

fn edit_outcome(answer: Result<Value, String>) -> EditOutcome {
    match answer {
        Ok(v) => match v.get("text").and_then(Value::as_str) {
            Some(t) if !t.trim().is_empty() => EditOutcome::Use(t.to_string()),
            _ => EditOutcome::Leave(edit_failed(None)),
        },
        Err(e) => {
            log::info!("voice edit failed ({e})");
            EditOutcome::Leave(edit_failed(Some(&e)))
        }
    }
}

/// The field under the cursor. In a controlled session (`crate::restricted`) only which app it is and whether it is
/// a password field: none of the text around it is kept.
async fn capture(max_chars: usize) -> FieldContext {
    let look = crate::restricted::may_look();
    let ctx = tauri::async_runtime::spawn_blocking(move || platform::capture_context(if look { max_chars } else { 0 })).await.unwrap_or_default();
    if look { ctx } else { FieldContext { app: ctx.app, editable: ctx.editable, secure: ctx.secure, ..FieldContext::default() } }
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
async fn begin(app: &AppHandle, state: &AppState) -> Result<Active, SpeechError> {
    // The always-on listener gives the microphone up first (idea 1).
    crate::listen::yield_mic(state).await;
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
    get_ready_for(app, state, &settings, kind);
    // A password field: no word of it may reach the screen, live or at the end, and the popup says so at once.
    if ctx.secure {
        state.bubble.set_secure(PASSWORD_MESSAGE);
    }
    let backend = state.speech.backend_for(&settings.speech_engine)?;
    let live_transcript = settings.triggers.live_transcript;
    let secure = Arc::new(AtomicBool::new(ctx.secure));
    let every = flowship_core::live::pace_for(crate::device::live_words_every(&settings), live_transcript, ctx.secure);
    let live = match backend {
        Backend::Open(_) => every.map(|ms| LiveOptions { every: Duration::from_millis(ms), secure: secure.clone() }),
        Backend::Apple => None,
    };
    // Apple's recognizer streams its words itself; the open model streams through live passes.
    let words_live = live_transcript && !ctx.secure && (backend == Backend::Apple || live.is_some());
    state.bubble.set_live_words(words_live);
    let options = StartOptions { locale: settings.language.clone(), contextual_strings: strings, partials: live_transcript && !ctx.secure, sounds: settings.sounds, live };
    let rec = state.speech.start(backend, options).await?;
    if words_live {
        watch_for_password_field(app.clone(), secure);
    }
    Ok(Active { rec, ctx, names })
}

/// While the person speaks, what the end of this dictation will need gets ready, so the stop waits for nothing:
/// in an AI chat app with Prompt Mode on Cloud, the provider's model, key and connection (nothing of theirs is
/// sent); elsewhere with Medium cleanup, Flow's model loaded with the polish instructions read.
fn get_ready_for(app: &AppHandle, state: &AppState, settings: &crate::settings::Settings, kind: Option<flowship_core::AppKind>) {
    let prompt_mode = settings.smart_mode && settings.prompt_mode && kind == Some(flowship_core::AppKind::AiChat);
    if prompt_mode {
        if crate::restricted::may_look() && settings.prompt_refinement.cloud(crate::refine::provider_ready(app)) {
            crate::refine::prepare(app);
        }
        return;
    }
    let models = state.paths.models();
    if settings.cleanup == crate::settings::CleanupLevel::Medium && settings.polish_enabled() && crate::llm::ready(&models) {
        tauri::async_runtime::spawn(async move {
            crate::llm::warm(&models).await;
            // Another request (a voice edit, a plan) may have taken the kept context: the polish instructions go
            // back in now, not after the stop. Costs nothing when they are already there.
            let _ = crate::llm::request(&models, "prime", json!({ "task": "llm.polish" }), Duration::from_secs(5)).await;
        });
    }
}

/// How often the focused field is read again while live words show (the same reading `begin` does).
const SECURE_CHECK: Duration = Duration::from_millis(500);

/// While live words show, the focused field is read again every `SECURE_CHECK`: if the focus moved
/// into a password field, no live word goes out after that (the live passes stop, and the bubble
/// sends no word). Ends with the recording.
fn watch_for_password_field(app: AppHandle, secure: Arc<AtomicBool>) {
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(SECURE_CHECK).await;
            let Some(state) = app.try_state::<AppState>() else { return };
            if !state.bubble.snapshot().state.is_recording() || secure.load(Ordering::SeqCst) {
                return;
            }
            if capture(0).await.secure {
                secure.store(true, Ordering::SeqCst);
                state.bubble.set_secure(PASSWORD_MESSAGE);
                return;
            }
        }
    });
}

/// Processes a transcript and puts the result where the user is typing.
async fn deliver(app: &AppHandle, state: &AppState, mode: Mode, transcript: Transcript, start_ctx: &FieldContext, names: Vec<String>, stopped: Instant) {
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

    // Switched to Agent mode by the wake word in the live words (Step 1, c): the words before
    // it are typed, the wake word is not, and the rest goes to Flow, as with the wake word below.
    let woke = WOKE.swap(false, Ordering::SeqCst) && mode != Mode::Command;
    let mode = if woke && mode == Mode::Assistant { Mode::Hold } else { mode };

    // A chord bound to the assistant (idea 1): everything said is the request.
    if mode == Mode::Assistant {
        discard_audio();
        let code = CODE_TASK.swap(false, Ordering::SeqCst);
        // While Flow works on a task, what was said is for that task (a note, or stop, wait, go on), never a second plan.
        if !code && crate::converse::spoken_note(app, transcript.text.trim()) {
            let words = vec![TranscriptStage::new("heard", transcript.text.trim())];
            state.bubble.finish_with_transcript(BubbleState::Inserted, Some(format!("Told {}", crate::brand::assistant_name())), Duration::from_millis(1600), words);
            play(state, "done");
            return;
        }
        // The live transcript shows the request as heard.
        let words = vec![TranscriptStage::new("heard", transcript.text.trim())];
        state.bubble.finish_with_transcript(BubbleState::Inserted, Some(format!("{} is on it", crate::brand::assistant_name())), Duration::from_millis(1600), words);
        play(state, "done");
        crate::wake::hand_request(app, transcript.text.trim(), code.then_some(true), crate::wake::Dictated { app: ctx.app.name.clone(), title: ctx.window_title.clone(), text: String::new() });
        return;
    }

    // The wake word (D85): what follows "Hey Flow" goes to Flow; what came before is typed as usual.
    let wake = if woke {
        Some(flowship_core::wake::after_switch(&transcript.text, &settings.wake_word)).filter(|w| !w.request.trim().is_empty())
    } else if mode != Mode::Command && settings.wake_enabled {
        flowship_core::wake::find_wake(&transcript.text, &settings.wake_word)
    } else {
        None
    };
    if let Some(w) = &wake
        && w.before.trim().is_empty()
    {
        // The wake word struck, the request kept.
        let words = transcript_stages(&transcript.text, Some(("", &w.request)), &[]);
        state.bubble.finish_with_transcript(BubbleState::Inserted, Some(format!("{} is on it", crate::brand::assistant_name())), Duration::from_millis(1600), words);
        play(state, "done");
        crate::wake::hand_to_flow(app, w.clone(), crate::wake::Dictated { app: ctx.app.name.clone(), title: ctx.window_title.clone(), text: String::new() });
        return;
    }
    // Smart parsing: a request said with no wake word ("open Safari") goes to Flow when it is certain,
    // and Flow asks when it could as well be words to type. Voice edits and chords for Flow are not read this way.
    if wake.is_none()
        && matches!(mode, Mode::Hold | Mode::HandsFree)
        && settings.smart_requests
        && crate::restricted::refusal().is_none()
        && let Some(w) = crate::wake::smart_request(app, &transcript.text, &settings.wake_word, crate::wake::place_for(&ctx.app.id, &ctx.window_title, ctx.url.as_deref(), ctx.editable)).await
    {
        discard_audio();
        let words = transcript_stages(&transcript.text, Some(("", &w.request)), &[]);
        state.bubble.finish_with_transcript(BubbleState::Inserted, Some(format!("{} is on it", crate::brand::assistant_name())), Duration::from_millis(1600), words);
        play(state, "done");
        crate::wake::hand_to_flow(app, w, crate::wake::Dictated { app: ctx.app.name.clone(), title: ctx.window_title.clone(), text: String::new() });
        return;
    }
    let heard = wake.as_ref().map_or_else(|| transcript.text.clone(), |w| w.before.clone());

    let mut on_screen: Vec<String> = Vec::new();
    // Said in the bubble after the text is in: Medium cleanup was chosen and could not run, so Light was used.
    let mut notice: Option<&'static str> = None;
    let mut how = "voice edit";
    let (text, edits, kind, replace, history_mode, steps) = if mode == Mode::Command {
        let selection = ctx.selection.clone().filter(|s| !s.trim().is_empty()).or_else(|| start_ctx.selection.clone().filter(|s| !s.trim().is_empty()));
        if !crate::llm::ready(&state.paths.models()) {
            // Nothing is fetched by itself: the bubble says what is missing and offers the one button (the setup's pass).
            if crate::llm::available() {
                let id = crate::llm::active_model();
                state.bubble.error_with_action(voice_edit_missing(id), BubbleAction { kind: ActionKind::Download, label: "Download".into(), model_id: Some(id.to_string()) });
            } else {
                state.bubble.error("Voice edits need Flow's on-device model, which this build of FlowShip cannot run.");
            }
            play(state, "error");
            return;
        }
        let params = json!({ "instruction": transcript.text, "selection": selection.clone().unwrap_or_default(), "appName": ctx.app.name });
        let wait = edit_wait(selection.as_deref().map_or(0, |s| s.chars().count()));
        let text = match edit_outcome(crate::llm::request(&state.paths.models(), "llm.edit", params, wait).await) {
            EditOutcome::Use(text) => text,
            EditOutcome::Leave(words) => {
                state.bubble.error(words);
                play(state, "error");
                return;
            }
        };
        // A voice edit's words are an instruction, not the text: no transcript.
        (text, vec!["voice edit".to_string()], None, selection.is_some(), "command", Vec::new())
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
        let provider_ready = settings.prompt_mode && crate::restricted::may_look() && crate::refine::provider_ready(app);
        let plan = scribe::plan(&settings, dictionary_entries(state), snippet_entries(state), target, crate::llm::ready(&state.paths.models()), provider_ready);
        let out = scribe::run(app, &state.paths.models(), &heard, &plan, stopped).await;
        notice = out.notice;
        how = out.how;
        (out.text, out.edits, plan.kind, false, "dictation", out.stages)
    };
    // The output gate, whatever made the text: no prompt delimiter or template token reaches the app.
    let text = flowship_core::gate::final_text(&text);
    if text.trim().is_empty() {
        state.bubble.error(NOTHING_HEARD);
        return;
    }

    let method = insert(&ctx, &text, replace).await;
    // Numbers only, never the words.
    log::info!("dictation: text in the app {} ms after the stop ({how}, {} words)", stopped.elapsed().as_millis(), text.split_whitespace().count());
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
    let (end, message, hold) = match method {
        InsertMethod::Clipboard => (BubbleState::Copied, Some(text.trim().to_string()), Duration::from_secs(6)),
        _ if wake.is_some() => (BubbleState::Inserted, Some(format!("Inserted. {} is on it", crate::brand::assistant_name())), Duration::from_millis(1800)),
        _ if notice.is_some() => (BubbleState::Inserted, notice.map(str::to_string), Duration::from_millis(3500)),
        _ => (BubbleState::Inserted, None, Duration::from_millis(1200)),
    };
    // The text is in. The live transcript then shows how it got there; the bubble only sends it.
    if steps.is_empty() {
        state.bubble.finish(end, message, hold);
    } else {
        state.bubble.finish_with_transcript(end, message, hold, transcript_stages(&transcript.text, wake.as_ref().map(|w| (w.before.as_str(), w.request.as_str())), &steps));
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

/// What the live transcript shows for one dictation: what was heard; then,
/// when a wake word split it, the part that is typed (`typed`); then each step
/// of the pipeline that changed the text (`steps`, from `scribe::run`), so the
/// last stage is exactly the text inserted. The steps say which edit removed
/// which words; the page only finds the words between two stages.
pub fn transcript_stages(heard: &str, wake: Option<(&str, &str)>, steps: &[Stage]) -> Vec<TranscriptStage> {
    let mut out = vec![TranscriptStage::new("heard", heard.trim())];
    // The request handed to Flow after the wake word is kept (it was sent, not discarded); only the wake word goes.
    let request = wake.map_or("", |(_, request)| request.trim());
    let with_request = |text: &str| [text.trim(), request].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(" ");
    let mut push = |kind: &str, text: String| {
        if out.last().is_none_or(|s| s.text != text) {
            out.push(TranscriptStage::new(kind, text));
        }
    };
    if let Some((typed, _)) = wake {
        push("wake word", with_request(typed));
    }
    for step in steps {
        let kind = if step.kind == "heard" { if wake.is_some() { "wake word" } else { "heard" } } else { step.kind };
        push(kind, with_request(&step.text));
    }
    out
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
/// single corrected spelling becomes a learned dictionary word (with how it was
/// heard, `learn_from`), and, while What Flow knows learns from dictation, a
/// name Flow weighs more (`Knowledge::learn_correction`). The field text is
/// held in memory only for the comparison.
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
        let knowledge = state.knowledge.clone();
        let db = state.db.clone();
        let _ = tauri::async_runtime::spawn_blocking(move || {
            if let Some(entry) = learn_from(&db, &correction) {
                log::info!("learned a word from a correction");
                let _ = app.emit("learned-word", &entry);
            }
            // What Flow knows learns it too: the name counts for more, and a
            // word that sounds like it is spelled its way next time (D83).
            knowledge.learn_correction(&correction.corrected);
        })
        .await;
    });
}

/// What the dictionary learns from one spelling fix. When what was heard is
/// not an ordinary word, the entry says it was heard that way, so "Crillion"
/// is written "Krillion" from then on; an ordinary word that was heard
/// ("trillion") is never turned into the name everywhere, so then only the
/// word itself is learned. One entry, so one notice with one Undo.
fn learn_from(db: &crate::db::Db, correction: &flowship_core::learn::Correction) -> Option<crate::db::DictionaryEntry> {
    let misheard = crate::knowledge::lexicon().is_some_and(|l| !l.is_word(&correction.heard));
    let learned = if misheard { db.dictionary_learn_heard(&correction.corrected, &correction.heard) } else { db.dictionary_learn(&correction.corrected) };
    learned.unwrap_or_else(|e| {
        log::warn!("could not save a learned word: {e}");
        None
    })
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
    fn live_transcript_stages_end_on_the_text_inserted() {
        let out = flowship_core::process("um so let's meet at three, actually four", &flowship_core::Options::light(), &flowship_core::Context::default());
        let words = transcript_stages("um so let's meet at three, actually four", None, &out.stages);
        assert_eq!(words.first(), Some(&TranscriptStage::new("heard", "um so let's meet at three, actually four")));
        assert_eq!(words.last().map(|s| s.text.as_str()), Some(out.text.as_str()));
        let kinds: Vec<&str> = words.iter().map(|s| s.kind.as_str()).collect();
        assert!(kinds.contains(&"filler words") && kinds.contains(&"backtrack"), "{kinds:?}");
        assert_eq!(kinds.iter().filter(|k| **k == "heard").count(), 1);
    }

    #[test]
    fn live_transcript_stages_strike_only_the_wake_word() {
        let heard = "Send the notes. Hey Flow, book the usual table";
        let out = flowship_core::process("Send the notes.", &flowship_core::Options::light(), &flowship_core::Context::default());
        let words = transcript_stages(heard, Some(("Send the notes.", "book the usual table")), &out.stages);
        assert_eq!(words[0], TranscriptStage::new("heard", heard));
        // Only "Hey Flow," goes; the request was sent to Flow, so it stays.
        assert_eq!(words[1], TranscriptStage::new("wake word", "Send the notes. book the usual table"));
        assert_eq!(words.last().map(|s| s.text.as_str()), Some(format!("{} book the usual table", out.text).as_str()));
        // A request to Flow alone: the request is what stays.
        let request = transcript_stages("Hey Flow, book the usual table", Some(("", "book the usual table")), &[]);
        assert_eq!(request.last(), Some(&TranscriptStage::new("wake word", "book the usual table")));
    }

    #[test]
    fn live_transcript_the_insert_never_waits_for_the_page() {
        let source = include_str!("dictation.rs");
        let deliver = source.split("async fn deliver(").nth(1).and_then(|s| s.split("\npub fn transcript_stages(").next()).expect("deliver is in this file");
        // No bubble call is awaited: they only send to the page.
        for line in deliver.lines().filter(|l| l.contains("bubble.")) {
            assert!(!line.contains(".await"), "{line}");
        }
        // The dictation's words go to the page only after the text is in.
        let insert_at = deliver.find("let method = insert(").expect("the insert");
        assert!(deliver[insert_at..].contains("finish_with_transcript("));
        assert!(!deliver[..insert_at].contains("transcript_stages(&transcript.text, wake.as_ref()"), "the dictation's words go after the insert");
        // And the bubble has nothing to wait on.
        let bubble = include_str!("bubble.rs");
        assert!(!bubble.contains("pub async fn") && !bubble.contains("pub(crate) async fn"));
    }

    #[test]
    fn live_transcript_stages_are_never_logged() {
        let _ = crate::code::premium::tests::captured_logs();
        let out = flowship_core::process("um dictation-canary-6a0 my pin is 9911", &flowship_core::Options::light(), &flowship_core::Context::default());
        let words = transcript_stages("um dictation-canary-6a0 my pin is 9911", None, &out.stages);
        assert!(!words.is_empty());
        log::info!("dictation-test-canary-2e7: the stages were built");
        let logged = crate::code::premium::tests::captured_logs().join("\n");
        assert!(logged.contains("dictation-test-canary-2e7"), "the capture did not record a line logged just now");
        assert!(!logged.contains("dictation-canary-6a0") && !logged.contains("9911"), "the words are never logged");
    }

    #[test]
    fn method_ids_match_the_bridge() {
        assert_eq!(method_id(InsertMethod::Paste), "paste");
        assert_eq!(method_id(InsertMethod::Clipboard), "clipboard");
        assert_eq!(serde_json::to_value(InsertMethod::Accessibility).unwrap(), json!("accessibility"));
    }

    #[test]
    fn low_power_a_voice_edit_that_failed_says_why_when_the_person_can_fix_it() {
        // Too long for the model: the worker's own words, which say to select less text.
        let too_long = "too_long: That selection is too long for Flow's on-device model. Select less text and try again.";
        assert_eq!(edit_failed(Some(too_long)), "That selection is too long for Flow's on-device model. Select less text and try again.");
        // Out of time: the edit may have been long, or it may only have waited behind a long dictation. The words are
        // true in both cases: the text was not changed, and trying again (or with less text) is what to do.
        let late = edit_failed(Some("the on-device model did not answer llm.edit in time"));
        assert_eq!(late, "That edit did not finish in time, so your text was not changed. Try again, or select less text.");
        assert!(!late.contains("took too long"), "an edit that only waited is not too long: {late}");
        // Anything else keeps the old words.
        assert_eq!(edit_failed(Some("the model worker stopped")), "The voice edit did not work this time.");
        assert_eq!(edit_failed(None), "The voice edit did not work this time.", "the model answered with no text");
        for words in [edit_failed(Some(too_long)), late] {
            assert!(words.contains("select less text") || words.contains("Select less text"), "{words}");
            assert!(!words.contains('\u{2014}'), "{words}");
        }
    }

    /// The selection the person made, and what is in its place after the voice edit.
    #[cfg(unix)]
    fn field_after(reply: &Value) -> (String, EditOutcome) {
        let selection = "def total(items):\n    return sum(i.price for i in items)\n".to_string();
        let mut field = selection.clone();
        let outcome = edit_outcome(crate::llm::stand_in_call(reply, "llm.edit", json!({ "instruction": "add docstrings", "selection": selection })));
        if let EditOutcome::Use(text) = &outcome {
            field = text.clone();
        }
        (field, outcome)
    }

    #[cfg(unix)]
    #[test]
    fn low_power_a_voice_edit_cut_off_leaves_the_selection_as_it_was_and_says_why() {
        // The model ran out of room before it finished the answer: the worker says so (`cut_off`) instead of sending the part.
        let cut = json!({ "id": 1, "error": { "code": "cut_off", "message": "The answer ran out of room before it was finished." } });
        let (field, outcome) = field_after(&cut);
        assert_eq!(field, "def total(items):\n    return sum(i.price for i in items)\n", "the selection is exactly as it was");
        assert_eq!(outcome, EditOutcome::Leave(EDIT_CUT_OFF.to_string()));
        assert_eq!(EDIT_CUT_OFF, "That edit was too long to finish, so your text was not changed. Select less text or ask for a shorter result.");
        assert!(!EDIT_CUT_OFF.contains('\u{2014}'));
    }

    #[cfg(unix)]
    #[test]
    fn low_power_a_voice_edit_that_finished_replaces_the_selection() {
        let done = json!({ "id": 1, "result": { "text": "def total(items):\n    \"\"\"The price of every item.\"\"\"\n    return sum(i.price for i in items)\n", "latencyMs": 900 } });
        let (field, outcome) = field_after(&done);
        assert!(field.contains("\"\"\"The price of every item.\"\"\""), "{field}");
        assert!(matches!(outcome, EditOutcome::Use(_)));
    }

    #[test]
    fn low_power_a_voice_edit_waits_longer_for_a_longer_selection() {
        assert_eq!(edit_wait(0), Duration::from_secs(20), "as long as before for a sentence");
        assert_eq!(edit_wait(2_000), Duration::from_secs(40));
        assert_eq!(edit_wait(9_000), Duration::from_secs(110), "three pages");
        assert_eq!(edit_wait(200_000), Duration::from_secs(120), "never more than two minutes");
    }

    #[test]
    fn app_refs_fall_back_to_the_id() {
        let mut ctx = FieldContext::default();
        assert!(app_ref(&ctx).is_none());
        ctx.app.id = "com.apple.mail".into();
        assert_eq!(app_ref(&ctx), Some(AppRef { name: "com.apple.mail".into(), bundle_id: "com.apple.mail".into() }));
    }
}
