//! Talking to Flow while it works, and taking the Mac back from it. The rules
//! are `flowship_core::converse`; this module runs them on the microphone,
//! the person's hands and the notch.
//!
//! Listening (on by default, `Settings::agent_listen_during_tasks`): from the
//! start of a screen task to its end the microphone stays open, on the same
//! record-only engine pieces and voice gate as the wake word listener
//! (`crate::listen`, which steps aside meanwhile), cut every `PIECE` so a
//! "stop" acts within a second. Each utterance is transcribed by the open
//! speech model already on this Mac; nothing leaves the computer for speech.
//! "Stop", "cancel" and "never mind" stop the task, "wait" and "hold on"
//! pause it, "go on" and "continue" resume it, all without a model
//! (`rules::command`); anything else is a note to the task, the same path as
//! Tell Flow (`agent::task::add_note`), shown on the notch as the person's
//! words. Only words addressed to Flow count (`rules::route`): they name it
//! ("Flow, use the blue one", the wake word), they come within
//! `rules::REPLY_WINDOW_MS` of Flow speaking or asking, or the person held the
//! Agent keys. Room talk, a television, a call or lyrics are ignored: never a
//! note, never a hold (the perception test of 2026-12-17 lost minutes to them
//! and took twelve stray notes). While Flow waits for a reply and the person
//! talks, Flow holds its next action at most `rules::TALK_HOLD_MS`, enough to
//! get the words. The notch's Stop, Esc twice and the Kill Switch always stop
//! Flow whatever the room says. Flow's own voice is never heard as the person: what
//! the microphone hears while Flow speaks is dropped (`rules::EchoGate`),
//! unless the person clearly talks over it, which cuts Flow's voice off. The
//! notch's mic toggle (`converse_mute`) closes the microphone for the rest
//! of this session of FlowShip, and nothing is heard while it is closed.
//!
//! Hands (Watch mode only, where Flow drives the app in front): while a Watch
//! task runs, `platform::watch_user_input` sees the person's own pointer
//! moves, keys, clicks and scrolls (Flow's tagged events never count). Only
//! input on what Flow drives pauses it (`rules::touches`): a key while Flow's
//! app is in front, a click, scroll or pointer move over Flow's window. Typing
//! in another app or moving the pointer elsewhere never does. Flow pauses
//! before its next action until `rules::QUIET_MS` pass with no such input, or
//! at once on the notch's Resume (`converse_resume`), and logs why. Nothing
//! watches the hands while Flow is idle or in Ghost mode, which keeps its own gate.
//!
//! Spoken progress (off by default, `Settings::agent_spoken_progress`): a
//! short word at a few moments of a task (`rules::Commentary`).
//!
//! What it keeps: nothing. The words of an utterance go to the task as a note
//! or act as a command, and the notch shows them for a moment; nothing is
//! logged but that a note or a command came.

use crate::agent::Mode;
use crate::agent::task::TaskEvent;
use crate::listen::{self, Mic, Who};
use crate::state::AppState;
use flowship_core::converse::{self as rules, Command, Commentary, EchoGate, FlowsPlace, Gate, Hands, Heard, Hold, Input, Moment, Source, Why};
use flowship_core::device::WakeListening;
use flowship_core::listen::{self as lrules, MAX_UTTERANCE_MS, RATE};
use serde::Serialize;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

/// One piece of listening: short, so a "stop" acts within about a second.
const PIECE: Duration = Duration::from_millis(600);
/// How often the loop looks again while it waits (a dictation, the screen locked, muted).
const POLL: Duration = Duration::from_millis(300);
const TICK: Duration = Duration::from_millis(50);
/// How much of the last quiet piece is heard again with the next, so a word cut in two is whole.
const OVERLAP_SAMPLES: usize = RATE / 2;
/// How long the person's words stay on the notch.
const HEARD_MS: u64 = 4_000;
/// How often Flow's app, its window and the app in front are looked at during a Watch task.
const PLACE_EVERY: Duration = Duration::from_millis(400);
/// The person counts as still talking this long after speech was last heard.
const TALK_LAST_MS: u64 = 2_000;
/// How often the notch's state is looked at while a task runs (the end of a pause, words going stale).
const VIEW_EVERY: Duration = Duration::from_millis(150);
/// How often the microphone's level goes to the notch, at most.
const LEVEL_EVERY_MS: u64 = 30;

/* ------------------------------------------------------------ the state */

struct Inner {
    /// Screen tasks running now, oldest first, with their mode.
    tasks: Vec<(String, Mode)>,
    muted: bool,
    hands: Hands,
    gate: EchoGate,
    commentary: Commentary,
    /// The person's last words to Flow, and when.
    heard: Option<(String, u64)>,
    /// The person started talking (an utterance not done yet), and was last heard.
    talking: Option<(u64, u64)>,
    /// The microphone is open for a task now.
    listening: bool,
    /// What the notch was last told.
    shown: Option<ConverseState>,
    last_level: u64,
    /// The app Flow acts in (from what it shows), and where it is.
    flow_app: Option<String>,
    place: FlowsPlace,
    /// Flow last spoke to the person or asked them something, or the person opened the notch's microphone.
    invited_at: Option<u64>,
    /// What the person last did on Flow's app, for the log.
    touched: &'static str,
}

impl Inner {
    const fn new() -> Inner {
        Inner {
            tasks: Vec::new(),
            muted: false,
            hands: Hands::new(),
            gate: EchoGate::new(),
            commentary: Commentary::new(),
            heard: None,
            talking: None,
            listening: false,
            shown: None,
            last_level: 0,
            flow_app: None,
            place: FlowsPlace { pid: None, window: None },
            invited_at: None,
            touched: "",
        }
    }

    /// Flow spoke to the person or asked them something within `REPLY_WINDOW_MS`: their words count without its name.
    fn invited(&self, now: u64) -> bool {
        self.invited_at.is_some_and(|t| now.saturating_sub(t) < rules::REPLY_WINDOW_MS)
    }

    /// One piece of the person's input: it counts only on what Flow drives. True when it pauses Flow.
    fn input(&mut self, input: Input, at: Option<(f64, f64)>, front_pid: Option<i32>, now: u64) -> bool {
        if !rules::touches(input, at, front_pid, &self.place) {
            self.hands.elsewhere();
            return false;
        }
        let counts = self.hands.input(input, now);
        if counts {
            self.touched = match input {
                Input::Key => "a key in Flow's app",
                Input::Click => "a click on Flow's window",
                Input::Scroll => "a scroll over Flow's window",
                Input::Pointer { .. } => "the pointer moving over Flow's window",
            };
        }
        counts
    }

    /// What an utterance does now (`rules::route`), with the words kept for the notch when it is for Flow.
    fn utterance(&mut self, text: &str, source: Source, wake_word: &str, name: &str, now: u64) -> Heard {
        let routed = rules::route(text, source, self.invited(now), wake_word, name);
        self.talking = None;
        if routed != Heard::Ignored {
            let words: String = text.trim().chars().take(200).collect();
            self.heard = Some((words, now));
            // A reply invites the next one: the person and Flow are talking.
            self.invited_at = Some(now);
        }
        routed
    }

    fn mode_of(&self, plan_id: &str) -> Option<Mode> {
        self.tasks.iter().find(|(id, _)| id == plan_id).map(|(_, m)| *m)
    }

    /// The person is talking while Flow waits for their reply: Flow holds a moment for the words. Talking nobody
    /// invited (the room) never holds Flow.
    fn talking(&self, now: u64) -> bool {
        self.invited(now) && self.talking.is_some_and(|(since, last)| now.saturating_sub(last) < TALK_LAST_MS && now.saturating_sub(since) < rules::TALK_HOLD_MS)
    }

    /// Why the task `plan_id` must wait now, if it must.
    fn held(&self, plan_id: &str, now: u64) -> Option<Held> {
        held_for(self.hands.hold(now), self.mode_of(plan_id), self.talking(now))
    }

    /// The pause the notch shows: any task held by the person's hands or voice.
    fn paused(&self, now: u64) -> Option<Why> {
        match self.hands.hold(now) {
            Hold::Paused(Why::Voice) => Some(Why::Voice),
            Hold::Paused(Why::Input) if self.tasks.iter().any(|(_, m)| *m == Mode::Watch) => Some(Why::Input),
            _ => None,
        }
    }
}

/// Why a task waits before its next action.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Held {
    Paused(Why),
    /// The person is talking: their words come first.
    Talking,
}

/// Whether a task in `mode` waits: a spoken "wait" holds every task, the
/// person's hands only a Watch task (Ghost mode keeps its own gate), and the
/// person talking holds every task until their words are in.
pub fn held_for(hold: Hold, mode: Option<Mode>, talking: bool) -> Option<Held> {
    match hold {
        Hold::Paused(Why::Voice) => return Some(Held::Paused(Why::Voice)),
        Hold::Paused(Why::Input) if mode == Some(Mode::Watch) => return Some(Held::Paused(Why::Input)),
        _ => {}
    }
    talking.then_some(Held::Talking)
}

static STATE: Mutex<Inner> = Mutex::new(Inner::new());
/// Bumped when the last task ends, so the loops of that stretch of work stop.
static GENERATION: AtomicU64 = AtomicU64::new(0);
/// Listening loops holding the microphone (the wake word listener steps aside). Counted, so the
/// end of one stretch of work never lets go of the microphone a new one holds.
static MIC: AtomicU64 = AtomicU64::new(0);
static EPOCH: OnceLock<Instant> = OnceLock::new();

fn lock() -> MutexGuard<'static, Inner> {
    STATE.lock().unwrap_or_else(|p| p.into_inner())
}

fn now_ms() -> u64 {
    EPOCH.get_or_init(Instant::now).elapsed().as_millis() as u64
}

/// Flow is listening to the person during a task: the wake word listener leaves it the microphone.
pub fn has_mic() -> bool {
    MIC.load(Ordering::SeqCst) > 0
}

/* ------------------------------------------------------------ the notch */

/// The `converse` event (`ConverseState` in bridge/areas/converse.ts).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConverseState {
    /// Flow is working on a task and listens to the person (the setting is on).
    pub on: bool,
    /// The microphone is open for it right now.
    pub listening: bool,
    pub muted: bool,
    /// "input": the person is using the Mac (Watch mode); "voice": they said wait.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paused: Option<&'static str>,
    /// The person's last words to Flow, while they show.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub heard: Option<String>,
}

fn listen_wanted(app: &AppHandle) -> bool {
    // The interaction course hears nothing: words spoken in the room are not the course's request.
    !crate::agent::task::course_running() && app.try_state::<AppState>().is_some_and(|s| s.settings.get().agent_listen_during_tasks)
}

/// How far the person's own pointer has travelled, in points, while a Watch task's hands watch ran. Flow's own pointer events carry FlowShip's tag and never count; a brief real-pointer
/// action warps without events. The interaction course reads it to tell the person's hand from Flow's.
/// With it, where the person's pointer was last seen by the watch: None until the first move after it starts.
static PERSON_POINTER: Mutex<(f64, Option<(f64, f64)>)> = Mutex::new((0.0, None));
/// A hands watch has run since FlowShip started (the system lets FlowShip see the person's input).
static HANDS_WATCHED: AtomicBool = AtomicBool::new(false);

/// The distance from the last place the person's pointer was seen to `now` (0 for the first sighting).
fn travel_step(last: Option<(f64, f64)>, now: (f64, f64)) -> f64 {
    last.map_or(0.0, |(x, y)| ((now.0 - x).powi(2) + (now.1 - y).powi(2)).sqrt())
}

fn person_moved_to(at: (f64, f64)) {
    let mut person = PERSON_POINTER.lock().unwrap_or_else(|p| p.into_inner());
    person.0 += travel_step(person.1, at);
    person.1 = Some(at);
}

/// The person's own pointer travel so far, in points, when a hands watch has run; None when the
/// system never let FlowShip watch (then only the pointer's place can tell).
pub fn person_pointer_travel() -> Option<f64> {
    HANDS_WATCHED.load(Ordering::SeqCst).then(|| PERSON_POINTER.lock().unwrap_or_else(|p| p.into_inner()).0)
}

fn view(inner: &Inner, on: bool, now: u64) -> ConverseState {
    ConverseState {
        on: on && !inner.tasks.is_empty(),
        listening: inner.listening,
        muted: inner.muted,
        paused: inner.paused(now).map(|w| match w {
            Why::Input => "input",
            Why::Voice => "voice",
        }),
        heard: inner.heard.as_ref().filter(|(_, at)| now.saturating_sub(*at) < HEARD_MS).map(|(w, _)| w.clone()),
    }
}

/// Tells the notch when what it shows changed; says the few moments worth saying when spoken progress is on.
fn refresh(app: &AppHandle) {
    let now = now_ms();
    let on = listen_wanted(app);
    let (next, changed, moment) = {
        let mut inner = lock();
        let next = view(&inner, on, now);
        let before = inner.shown.clone();
        let changed = before.as_ref() != Some(&next);
        // Paused while the person uses the Mac, and going on after: said out loud when spoken progress is on.
        let moment = match (before.as_ref().and_then(|b| b.paused), next.paused) {
            (None, Some("input")) => Some(Moment::Paused),
            (Some("input"), None) => Some(Moment::Resumed),
            _ => None,
        };
        inner.shown = Some(next.clone());
        (next, changed, moment)
    };
    if changed {
        let _ = app.emit("converse", &next);
    }
    if let Some(moment) = moment {
        say_progress(app, moment);
    }
}

/// "Press Esc again to stop", on the notch for as long as a second press stops Flow.
pub fn esc_hint(app: &AppHandle) {
    let _ = app.emit("notch-hint", serde_json::json!({ "text": "Press Esc again to stop", "ms": rules::DOUBLE_ESC_MS }));
}

#[tauri::command]
pub fn converse_state(app: AppHandle) -> ConverseState {
    view(&lock(), listen_wanted(&app), now_ms())
}

/// The notch's mic toggle: closes the microphone while Flow works (true), or opens it again.
#[tauri::command]
pub fn converse_mute(app: AppHandle, muted: bool) {
    {
        let mut inner = lock();
        inner.muted = muted;
        // Opening the microphone on the notch is talking to Flow: what comes next is for it.
        if !muted {
            inner.invited_at = Some(now_ms());
        }
    }
    log::info!("converse: the microphone is {} for tasks", if muted { "muted" } else { "on" });
    refresh(&app);
}

/// The notch's Resume: Flow takes over again at once, after a pause for the person's hands or their "wait".
#[tauri::command]
pub fn converse_resume(app: AppHandle) {
    resume(&app);
}

fn resume(app: &AppHandle) {
    {
        let mut inner = lock();
        inner.hands.resume(now_ms());
        inner.talking = None;
    }
    log::info!("converse: Flow goes on");
    refresh(app);
}

/* ------------------------------------------------------------ tasks */

/// Flow works on a screen task while this lives (`agent::task::run_task`).
pub struct TaskGuard {
    app: AppHandle,
    plan_id: String,
}

/// A screen task starts: Flow listens for the whole task when the setting is
/// on, and in Watch mode watches for the person using the Mac.
pub fn during_task(app: &AppHandle, plan_id: &str, mode: Mode) -> TaskGuard {
    let (first, watch_now) = {
        let mut inner = lock();
        let first = inner.tasks.is_empty();
        if first {
            inner.hands = Hands::default();
            inner.gate = EchoGate::default();
            inner.commentary = Commentary::default();
            inner.heard = None;
            inner.talking = None;
            inner.shown = None;
            inner.flow_app = None;
            inner.place = FlowsPlace::default();
            inner.invited_at = None;
        }
        let watch_before = inner.tasks.iter().any(|(_, m)| *m == Mode::Watch);
        inner.tasks.push((plan_id.to_string(), mode));
        (first, mode == Mode::Watch && !watch_before)
    };
    if first {
        let generation = GENERATION.load(Ordering::SeqCst);
        let ticker = app.clone();
        tauri::async_runtime::spawn(async move {
            while GENERATION.load(Ordering::SeqCst) == generation {
                // Flow speaking to the person invites their reply.
                if crate::escape::speaking() {
                    lock().invited_at = Some(now_ms());
                }
                refresh(&ticker);
                tokio::time::sleep(VIEW_EVERY).await;
            }
        });
        if listen_wanted(app) {
            let looped = app.clone();
            tauri::async_runtime::spawn(async move { listen_loop(looped, generation).await });
        }
    }
    if watch_now {
        watch_hands(true);
    }
    refresh(app);
    TaskGuard { app: app.clone(), plan_id: plan_id.to_string() }
}

/// Lets go of the microphone, the hands watch and every task this module follows, at once (`crate::emergency`).
/// The tasks' own guards find nothing left to do when they end.
pub fn let_go(app: &AppHandle) {
    {
        let mut inner = lock();
        if inner.tasks.is_empty() {
            return;
        }
        inner.tasks.clear();
        inner.talking = None;
        inner.heard = None;
        inner.invited_at = None;
        inner.hands = Hands::default();
    }
    GENERATION.fetch_add(1, Ordering::SeqCst);
    watch_hands(false);
    refresh(app);
}

impl Drop for TaskGuard {
    fn drop(&mut self) {
        let (followed, last, watch_left) = {
            let mut inner = lock();
            let at = inner.tasks.iter().position(|(id, _)| *id == self.plan_id);
            if let Some(at) = at {
                inner.tasks.remove(at);
            }
            (at.is_some(), inner.tasks.is_empty(), inner.tasks.iter().any(|(_, m)| *m == Mode::Watch))
        };
        if !watch_left {
            watch_hands(false);
        }
        if last && followed {
            GENERATION.fetch_add(1, Ordering::SeqCst);
        }
        refresh(&self.app);
    }
}

/// Starts or stops watching the person's hands (Watch tasks only).
fn watch_hands(on: bool) {
    if !on {
        crate::platform::watch_user_input(None);
        return;
    }
    PERSON_POINTER.lock().unwrap_or_else(|p| p.into_inner()).1 = None;
    let runs = crate::platform::watch_user_input(Some(Box::new(|input: Input, at: Option<(f64, f64)>| {
        if let Input::Pointer { x, y } = input {
            person_moved_to((x, y));
        }
        let front = FRONT_PID.load(Ordering::SeqCst);
        lock().input(input, at, (front != 0).then_some(front as i32), now_ms());
    })));
    if runs {
        HANDS_WATCHED.store(true, Ordering::SeqCst);
    }
    if !runs {
        log::info!("converse: the person's input cannot be watched here; Flow does not pause for it");
        return;
    }
    // Where Flow drives: its app's pid and front window, and the app in front, looked at while the watch runs.
    let generation = GENERATION.load(Ordering::SeqCst);
    tauri::async_runtime::spawn(async move {
        while GENERATION.load(Ordering::SeqCst) == generation && lock().tasks.iter().any(|(_, m)| *m == Mode::Watch) {
            let looked = tauri::async_runtime::spawn_blocking(|| {
                let front = crate::platform::front_app();
                let windows = crate::platform::window_list(true);
                (front, windows)
            })
            .await;
            if let Ok((front, windows)) = looked {
                FRONT_PID.store(front.as_ref().map_or(0, |(_, pid)| i64::from(*pid)), Ordering::SeqCst);
                let mut inner = lock();
                if let (Some((name, pid)), Some(flow)) = (front, inner.flow_app.clone())
                    && name == flow
                {
                    let window = windows.iter().find(|w| w.pid == pid && w.layer == 0 && w.width >= 50.0 && w.height >= 50.0).map(|w| [w.x, w.y, w.width, w.height]);
                    inner.place = FlowsPlace { pid: Some(pid), window: window.or(inner.place.window.filter(|_| inner.place.pid == Some(pid))) };
                }
            }
            tokio::time::sleep(PLACE_EVERY).await;
        }
    });
}

/// The app in front, as last looked at during a Watch task (0: not known).
static FRONT_PID: AtomicI64 = AtomicI64::new(0);

/// Before each action of a screen task: waits while the person uses the Mac
/// (Watch mode), said "wait", or is talking to Flow. Returns at once
/// otherwise, and as soon as the task is stopped.
pub async fn hold(app: &AppHandle, plan_id: &str, stop: &AtomicBool) {
    let mut waited: Option<Held> = None;
    loop {
        if stop.load(Ordering::SeqCst) {
            return;
        }
        let held = lock().held(plan_id, now_ms());
        match held {
            None => {
                if waited.is_some() {
                    log::info!("converse: {plan_id} goes on");
                    refresh(app);
                }
                return;
            }
            Some(h) => {
                if waited != Some(h) {
                    let why = match h {
                        Held::Paused(Why::Input) => lock().touched,
                        Held::Paused(Why::Voice) => "the person said wait",
                        Held::Talking => "the person is answering Flow",
                    };
                    log::info!("converse: {plan_id} waits ({h:?}: {why})");
                    waited = Some(h);
                    refresh(app);
                }
            }
        }
        tokio::time::sleep(Duration::from_millis(80)).await;
    }
}

/// fn + Control while a task runs: what the person said is for that task, a
/// command or a note, never a second plan. False when no task is running.
pub fn spoken_note(app: &AppHandle, text: &str) -> bool {
    if app.try_state::<crate::agent::TaskNotes>().and_then(|n| n.current()).is_none() {
        return false;
    }
    heard(app, text, Source::Keys);
    true
}

/* ------------------------------------------------------------ what was heard */

/// An utterance from the person while Flow works: a command, a note, or (not addressed to Flow) nothing.
fn heard(app: &AppHandle, text: &str, source: Source) {
    // A question Flow asked waits: "B", "option two" or a choice's words answer it (agent/ask.rs, matched here, no model).
    if crate::agent::ask::spoken(app, text) {
        refresh(app);
        return;
    }
    let wake_word = app.try_state::<AppState>().map(|s| s.settings.get().wake_word).unwrap_or_default();
    let name = crate::brand::assistant_name();
    let routed = lock().utterance(text, source, &wake_word, name, now_ms());
    match routed {
        Heard::Ignored => {
            log::info!("converse: heard talk not addressed to Flow; ignored");
            return;
        }
        Heard::Command(Command::Stop) => {
            log::info!("converse: the person said to stop");
            let ids: Vec<String> = lock().tasks.iter().map(|(id, _)| id.clone()).collect();
            for id in ids {
                crate::agent::stop_plan(app, &id);
            }
        }
        Heard::Command(Command::Pause) => {
            log::info!("converse: the person said to wait");
            lock().hands.pause_by_voice();
        }
        Heard::Command(Command::Resume) => resume(app),
        Heard::Note(words) => {
            if let Err(e) = crate::agent::task::add_note(app, None, &words) {
                log::info!("converse: a note was not taken ({e})");
            }
        }
    }
    refresh(app);
}

/* ------------------------------------------------------------ spoken progress */

fn progress_wanted(app: &AppHandle) -> bool {
    app.try_state::<AppState>().is_some_and(|s| s.settings.get().agent_spoken_progress)
}

/// A task event, for spoken progress.
pub fn task_event(app: &AppHandle, event: &TaskEvent) {
    match event {
        TaskEvent::Say { text, .. } => say_progress(app, Moment::Said(text.clone())),
        // Flow asked the person something: their words count as the answer for a while, without its name.
        TaskEvent::Ask { .. } => lock().invited_at = Some(now_ms()),
        _ => {}
    }
}

/// What Flow shows changed: a new app is a moment for spoken progress.
pub fn visual(app: &AppHandle, visual: &crate::agent::AgentVisual) {
    if visual.active
        && visual.client.is_none()
        && let Some(name) = &visual.app
    {
        lock().flow_app = Some(name.clone());
    }
    if visual.active
        && visual.client.is_none()
        && let Some(name) = &visual.app
    {
        say_progress(app, Moment::App(name.clone()));
    }
}

fn say_progress(app: &AppHandle, moment: Moment) {
    if !progress_wanted(app) {
        return;
    }
    let line = {
        let mut inner = lock();
        let Some(plan) = inner.tasks.last().map(|(id, _)| id.clone()) else { return };
        // Never over the person, or over a reply Flow is saying.
        if inner.talking(now_ms()) || crate::escape::speaking() {
            return;
        }
        inner.commentary.next(moment, now_ms()).map(|line| (plan, line))
    };
    let Some((plan, line)) = line else { return };
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(e) = crate::voice::speak(&app, plan, &line, None, None).await {
            log::info!("converse: spoken progress not said: {e}");
        }
    });
}

/* ------------------------------------------------------------ listening */

enum Gather {
    Waiting { tail: Vec<f32> },
    Speaking { audio: Vec<f32> },
}

/// Turns pieces of audio into utterances, the way the wake word listener does, with no wake word.
pub struct Utterances {
    gather: Gather,
    how: WakeListening,
}

impl Utterances {
    pub fn new(how: WakeListening) -> Utterances {
        // A device too small for the always-on listener still hears the person during a task, through the gate.
        let how = if how == WakeListening::Off { WakeListening::Gated } else { how };
        Utterances { gather: Gather::Waiting { tail: Vec::new() }, how }
    }

    /// The person is in the middle of an utterance.
    pub fn speaking(&self) -> bool {
        matches!(self.gather, Gather::Speaking { .. })
    }

    /// Drops what was gathered (Flow spoke over it, a dictation took the microphone).
    pub fn reset(&mut self) {
        self.gather = Gather::Waiting { tail: Vec::new() };
    }

    /// One piece more. The words of an utterance once the speaker stopped.
    pub async fn feed<M: Mic>(&mut self, mic: &M, samples: Vec<f32>) -> Option<String> {
        let audio = match std::mem::replace(&mut self.gather, Gather::Waiting { tail: Vec::new() }) {
            Gather::Waiting { mut tail } => {
                tail.extend_from_slice(&samples);
                tail
            }
            Gather::Speaking { mut audio } => {
                audio.extend_from_slice(&samples);
                audio
            }
        };
        // Without the voice gate model, the plain loudness gate decides: the recognizer never runs on every piece.
        let segments = match mic.segments(audio.clone()).await {
            Some(s) => s,
            None => lrules::loud_ranges(&audio),
        };
        if !lrules::recognizer_may_start(Some(&segments), self.how) {
            let keep = audio.len().min(OVERLAP_SAMPLES);
            self.gather = Gather::Waiting { tail: audio[audio.len() - keep..].to_vec() };
            return None;
        }
        if lrules::still_talking(&segments, audio.len()) && audio.len() < MAX_UTTERANCE_MS * RATE / 1000 {
            self.gather = Gather::Speaking { audio };
            return None;
        }
        let words = mic.transcribe(audio).await.unwrap_or_default();
        let words = words.trim();
        (!words.is_empty()).then(|| words.to_string())
    }
}

/// Why the loop keeps the microphone closed now.
fn quiet(app: &AppHandle) -> bool {
    lock().muted || listen::mic().dictation || !crate::platform::user_present() || !listen_wanted(app)
}

/// The listening loop for one stretch of work (until the last task ends).
async fn listen_loop(app: AppHandle, generation: u64) {
    let current = || GENERATION.load(Ordering::SeqCst) == generation;
    let Some(dir) = app.try_state::<AppState>().map(|s| s.speech.audio_dir().to_path_buf()) else { return };
    MIC.fetch_add(1, Ordering::SeqCst);
    // The wake word listener sees `has_mic` and closes its piece; give it a moment.
    tokio::time::sleep(Duration::from_millis(150)).await;
    let mut open: Option<(listen::EngineMic, String, u64)> = None;
    let mut utterances = Utterances::new(app.try_state::<AppState>().map(|s| crate::device::wake_listening(&s.settings.get())).unwrap_or(WakeListening::Gated));
    let mut told_missing = false;
    while current() {
        if quiet(&app) {
            if let Some((mic, id, _)) = open.take() {
                end_piece(&app, &mic, &dir, &id).await;
            }
            utterances.reset();
            tokio::time::sleep(POLL).await;
            continue;
        }
        if open.is_none() {
            let Some(mic) = listen::EngineMic::for_task(&app) else {
                if !told_missing {
                    told_missing = true;
                    log::info!("converse: no open speech model is ready, so Flow does not listen during this task");
                }
                tokio::time::sleep(POLL * 3).await;
                continue;
            };
            match listen::open_piece(&mic, &dir, Who::Task).await {
                Some(id) => {
                    meter(&app, Some(&id));
                    lock().listening = true;
                    refresh(&app);
                    open = Some((mic, id, now_ms()));
                }
                None => {
                    tokio::time::sleep(POLL).await;
                    continue;
                }
            }
        }
        let started = Instant::now();
        while started.elapsed() < PIECE && current() && !quiet(&app) {
            lock().gate.speaking(crate::escape::speaking(), now_ms());
            tokio::time::sleep(TICK).await;
        }
        let Some((mic, id, from)) = open.take() else { continue };
        if !current() || quiet(&app) {
            end_piece(&app, &mic, &dir, &id).await;
            utterances.reset();
            continue;
        }
        let to = now_ms();
        let (samples, still_open) = match mic.split(&id).await {
            Some(path) => (listen::take_piece(&path), true),
            // The engine could not cut the recording (an older engine, or a dictation ended it): the next round opens a new one.
            None => (end_piece(&app, &mic, &dir, &id).await, false),
        };
        if still_open {
            open = Some((mic, id, to));
        }
        let keep = {
            let mut inner = lock();
            inner.gate.speaking(crate::escape::speaking(), to);
            inner.gate.keep(from, to, samples.len())
        };
        if keep.start > 0 {
            // Flow's own voice (or its echo) was in this piece: what was gathered before it is not the person's next words.
            utterances.reset();
        }
        let samples = samples.get(keep).map(<[f32]>::to_vec).unwrap_or_default();
        if samples.is_empty() {
            continue;
        }
        // The gate and the model are the engine's, whether or not the piece is still open.
        let Some(mic) = listen::EngineMic::for_task(&app) else { continue };
        let words = utterances.feed(&mic, samples).await;
        {
            let mut inner = lock();
            if utterances.speaking() {
                let now = now_ms();
                let since = inner.talking.map_or(now, |(s, _)| s);
                inner.talking = Some((since, now));
            } else if words.is_none() {
                inner.talking = None;
            }
        }
        if let Some(words) = words {
            heard(&app, &words, Source::Room);
        }
    }
    if let Some((mic, id, _)) = open.take() {
        end_piece(&app, &mic, &dir, &id).await;
    }
    MIC.fetch_sub(1, Ordering::SeqCst);
}

/// Closes the loop's piece: the microphone closes and its audio is deleted.
async fn end_piece(app: &AppHandle, mic: &listen::EngineMic, dir: &Path, id: &str) -> Vec<f32> {
    meter(app, None);
    let samples = listen::close_piece(mic, dir, id, Who::Task).await;
    lock().listening = false;
    refresh(app);
    samples
}

/// The open piece's level goes to the notch (its wings), and lets the person cut Flow's voice off.
fn meter(app: &AppHandle, piece: Option<&str>) {
    let Some(state) = app.try_state::<AppState>() else { return };
    let Some(id) = piece else {
        state.speech.meter_piece(None);
        return;
    };
    let app = app.clone();
    state.speech.meter_piece(Some((
        id.to_string(),
        std::sync::Arc::new(move |level: f32| {
            let now = now_ms();
            let (barge, send) = {
                let mut inner = lock();
                inner.gate.speaking(crate::escape::speaking(), now);
                let barge = inner.gate.level(level, now);
                let send = now.saturating_sub(inner.last_level) >= LEVEL_EVERY_MS;
                if send {
                    inner.last_level = now;
                }
                (barge, send)
            };
            if barge == Gate::BargeIn {
                log::info!("converse: the person talked over Flow; it stops speaking");
                crate::voice::stop(&app);
            }
            if send {
                let _ = app.emit("listen-level", level);
            }
        }),
    )));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The person's pointer travel adds each step from where it was last seen; the first sighting after
    /// the watch starts adds nothing (it may be far from where the last watch saw it).
    #[test]
    fn the_persons_pointer_travel_adds_steps_from_the_last_sighting() {
        assert_eq!(travel_step(None, (500.0, 500.0)), 0.0);
        assert_eq!(travel_step(Some((0.0, 0.0)), (3.0, 4.0)), 5.0);
        let before = PERSON_POINTER.lock().unwrap().0;
        person_moved_to((10.0, 10.0));
        person_moved_to((13.0, 14.0));
        assert!(PERSON_POINTER.lock().unwrap().0 - before >= 5.0);
    }
    use std::path::PathBuf;

    #[test]
    fn a_pause_for_the_hands_holds_only_watch_tasks() {
        let input = Hold::Paused(Why::Input);
        assert_eq!(held_for(input, Some(Mode::Watch), false), Some(Held::Paused(Why::Input)));
        assert_eq!(held_for(input, Some(Mode::Ghost), false), None, "Ghost mode keeps its own gate");
        assert_eq!(held_for(input, None, false), None);
        // A spoken wait holds every task.
        let voice = Hold::Paused(Why::Voice);
        assert_eq!(held_for(voice, Some(Mode::Ghost), false), Some(Held::Paused(Why::Voice)));
        assert_eq!(held_for(voice, Some(Mode::Watch), true), Some(Held::Paused(Why::Voice)));
        // The person talking holds every task until their words are in.
        assert_eq!(held_for(Hold::Go, Some(Mode::Ghost), true), Some(Held::Talking));
        assert_eq!(held_for(input, Some(Mode::Ghost), true), Some(Held::Talking));
        assert_eq!(held_for(Hold::Go, Some(Mode::Watch), false), None);
    }

    #[test]
    fn talking_holds_only_while_flow_waits_for_a_reply_and_only_a_moment() {
        let mut inner = Inner::new();
        inner.tasks.push(("p1".into(), Mode::Ghost));
        assert_eq!(inner.held("p1", 1_000), None);
        // Room talk nobody invited never holds Flow.
        inner.talking = Some((1_000, 1_000));
        assert_eq!(inner.held("p1", 1_500), None);
        // Flow just asked something: the person answering holds Flow a moment, for the words.
        inner.invited_at = Some(900);
        assert_eq!(inner.held("p1", 1_500), Some(Held::Talking));
        assert_eq!(inner.held("p1", 1_000 + TALK_LAST_MS), None, "nothing heard for a while: Flow goes on");
        // Someone talking on and on holds Flow at most TALK_HOLD_MS.
        inner.talking = Some((1_000, 1_000 + rules::TALK_HOLD_MS + 50));
        assert_eq!(inner.held("p1", 1_000 + rules::TALK_HOLD_MS + 60), None);
        // The invitation runs out.
        inner.talking = Some((9_000, 9_000));
        assert_eq!(inner.held("p1", 9_000), None, "more than REPLY_WINDOW_MS after Flow asked");
    }

    /// The perception test of 2026-12-17 (the "find the Wi-Fi pane" task, 180 s for 14 s of model time and two
    /// actions): twelve stretches of room talk and the person typing in another app the whole time. Now: no note,
    /// no hold, and the task takes its model and action time.
    #[test]
    fn room_talk_and_typing_in_another_app_never_slow_flow_or_reach_the_task() {
        let mut inner = Inner::new();
        inner.tasks.push(("wifi".into(), Mode::Watch));
        inner.flow_app = Some("System Settings".into());
        inner.place = FlowsPlace { pid: Some(42), window: Some([200.0, 100.0, 700.0, 600.0]) };
        let other_app = Some(7);
        let room = [
            "yeah I think we should go with the other one",
            "no wait that's not what she said",
            "stop it, come on",
            "hold on, let me find my keys",
            "and in sports tonight the home team won again",
            "okay okay go ahead",
            "can you send me the file later",
            "I'll be there in five minutes",
            "the forecast calls for rain",
            "never mind, forget it",
            "what time is the meeting",
            "turn that down please",
        ];
        // The task: 14 s of model time and two actions, spread over the run, one step each second.
        let model_and_actions_ms: u64 = 14_000 + 2 * 500;
        let mut now: u64 = 0;
        let mut waited: u64 = 0;
        let mut longest_hold: u64 = 0;
        let mut notes = 0;
        let mut commands = 0;
        let mut said = room.iter();
        let mut next_talk = 500;
        let mut worked: u64 = 0;
        while worked < model_and_actions_ms {
            // The person types in their own app the whole time, and moves the pointer over it.
            for k in 0..10 {
                let t = now + k * 100;
                inner.input(Input::Key, None, other_app, t);
                inner.input(Input::Pointer { x: 1_100.0 + k as f64 * 3.0, y: 500.0 }, None, other_app, t);
                inner.input(Input::Click, Some((1_200.0, 400.0)), other_app, t);
            }
            // Room talk now and then: the listener sees speech, then the words.
            if now >= next_talk
                && let Some(words) = said.next()
            {
                inner.talking = Some((now, now + 900));
                match inner.utterance(words, Source::Room, "Hey Flow", "flow", now + 1_000) {
                    Heard::Note(_) => notes += 1,
                    Heard::Command(_) => commands += 1,
                    Heard::Ignored => {}
                }
                inner.talking = Some((now + 1_000, now + 1_000));
                next_talk = now + 1_200;
            }
            // Flow's next action: it waits only while held, polling every 80 ms like `hold`.
            let mut hold = 0;
            while inner.held("wifi", now + hold).is_some() {
                hold += 80;
                assert!(hold < 60_000, "held forever");
            }
            longest_hold = longest_hold.max(hold);
            waited += hold;
            now += 1_000 + hold;
            worked += 1_000;
        }
        assert_eq!(notes, 0, "room talk never becomes a note");
        assert_eq!(commands, 0, "nor a command: stop words from the room are not for Flow");
        assert_eq!(longest_hold, 0, "never held for room talk or typing in another app");
        assert!(now <= model_and_actions_ms + 1_000, "the task takes its model and action time: {now} ms");
        assert_eq!(waited, 0);
        // The same person touching Flow's own window does pause it, for about a second.
        assert!(inner.input(Input::Click, Some((300.0, 300.0)), other_app, now));
        assert_eq!(inner.held("wifi", now + 10), Some(Held::Paused(Why::Input)));
        assert_eq!(inner.held("wifi", now + rules::QUIET_MS), None);
        assert_eq!(inner.touched, "a click on Flow's window");
        // And "Flow, stop" from the room still stops it.
        assert_eq!(inner.utterance("Flow, stop", Source::Room, "Hey Flow", "flow", now), Heard::Command(Command::Stop));
    }

    #[test]
    fn the_notch_shows_the_pause_and_the_persons_words_for_a_moment() {
        let mut inner = Inner::new();
        assert_eq!(view(&inner, true, 0), ConverseState::default(), "no task: nothing on");
        inner.tasks.push(("p1".into(), Mode::Watch));
        inner.listening = true;
        inner.heard = Some(("use the blue one".into(), 1_000));
        let shown = view(&inner, true, 1_500);
        assert!(shown.on && shown.listening && !shown.muted);
        assert_eq!(shown.heard.as_deref(), Some("use the blue one"));
        assert_eq!(view(&inner, true, 1_000 + HEARD_MS).heard, None);
        assert!(!view(&inner, false, 1_500).on, "the setting off: not on");
        inner.hands.input(Input::Key, 2_000);
        assert_eq!(view(&inner, true, 2_100).paused, Some("input"));
        // A Ghost task alone never shows a pause for the hands.
        inner.tasks = vec![("p2".into(), Mode::Ghost)];
        assert_eq!(view(&inner, true, 2_100).paused, None);
        inner.hands.pause_by_voice();
        assert_eq!(view(&inner, true, 2_100).paused, Some("voice"));
        let json = serde_json::to_value(view(&inner, true, 2_100)).unwrap();
        assert_eq!(json, serde_json::json!({ "on": true, "listening": true, "muted": false, "paused": "voice", "heard": "use the blue one" }));
        // Once the words are stale they leave the event.
        assert!(serde_json::to_value(view(&inner, true, 1_000 + HEARD_MS)).unwrap().get("heard").is_none());
    }

    /// A speech engine in memory: the voice gate says where the speech is, the model says the words.
    struct FakeMic {
        /// Speech ranges the gate finds in each call, in order; the last one repeats.
        segments: Mutex<Vec<Vec<(usize, usize)>>>,
        words: Mutex<Vec<String>>,
        transcribed: Mutex<Vec<usize>>,
    }

    impl Mic for FakeMic {
        async fn start(&self) -> Result<String, String> {
            Err("not used".into())
        }
        async fn cancel(&self, _id: &str) -> PathBuf {
            PathBuf::new()
        }
        async fn segments(&self, _samples: Vec<f32>) -> Option<Vec<(usize, usize)>> {
            let mut s = self.segments.lock().unwrap();
            if s.len() > 1 { Some(s.remove(0)) } else { s.first().cloned() }
        }
        async fn transcribe(&self, samples: Vec<f32>) -> Result<String, String> {
            self.transcribed.lock().unwrap().push(samples.len());
            Ok(self.words.lock().unwrap().pop().unwrap_or_default())
        }
    }

    #[test]
    fn every_utterance_is_heard_once_the_person_stops() {
        tauri::async_runtime::block_on(async {
            let piece = RATE * 600 / 1000;
            let mic = FakeMic {
                // Quiet; speech that runs to the end of the audio; speech that ended long before the end.
                segments: Mutex::new(vec![vec![], vec![(OVERLAP_SAMPLES + 100, OVERLAP_SAMPLES + piece)], vec![(OVERLAP_SAMPLES + 100, OVERLAP_SAMPLES + piece)]]),
                words: Mutex::new(vec!["Use the blue one.".into()]),
                transcribed: Mutex::new(Vec::new()),
            };
            let mut u = Utterances::new(WakeListening::Continuous);
            assert_eq!(u.feed(&mic, vec![0.0; piece]).await, None, "quiet");
            assert!(!u.speaking());
            assert_eq!(u.feed(&mic, vec![0.1; piece]).await, None, "still talking");
            assert!(u.speaking());
            // Not yet: the speech ended less than END_SILENCE_MS before the end.
            assert_eq!(u.feed(&mic, vec![0.0; 2]).await, None);
            assert_eq!(u.feed(&mic, vec![0.0; 2 * piece]).await.as_deref(), Some("Use the blue one."));
            assert!(!u.speaking());
            // The quiet tail before the speech is heard with it, so the first word is whole.
            assert_eq!(*mic.transcribed.lock().unwrap(), vec![OVERLAP_SAMPLES + 3 * piece + 2]);
        });
    }

    #[test]
    fn a_device_without_room_for_the_wake_word_still_hears_the_person_through_the_gate() {
        assert_eq!(Utterances::new(WakeListening::Off).how, WakeListening::Gated);
        assert_eq!(Utterances::new(WakeListening::Continuous).how, WakeListening::Continuous);
    }
}
