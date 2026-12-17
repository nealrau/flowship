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
//! words. While the person is talking Flow holds its next action, so what
//! they say comes first. Flow's own voice is never heard as the person: what
//! the microphone hears while Flow speaks is dropped (`rules::EchoGate`),
//! unless the person clearly talks over it, which cuts Flow's voice off. The
//! notch's mic toggle (`converse_mute`) closes the microphone for the rest
//! of this session of FlowShip, and nothing is heard while it is closed.
//!
//! Hands (Watch mode only, where Flow drives the app in front): while a Watch
//! task runs, `platform::watch_user_input` sees the person's own pointer
//! moves, keys, clicks and scrolls (Flow's tagged events never count), and
//! Flow pauses before its next action until `rules::QUIET_MS` pass with no
//! input, or at once on the notch's Resume (`converse_resume`). Nothing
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
use flowship_core::converse::{self as rules, Command, Commentary, EchoGate, Gate, Hands, Hold, Input, Moment, Why};
use flowship_core::device::WakeListening;
use flowship_core::listen::{self as lrules, MAX_UTTERANCE_MS, RATE};
use serde::Serialize;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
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
/// Flow holds its next action while the person talks, for at most this long in one go.
const TALK_HOLD_MS: u64 = 20_000;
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
}

impl Inner {
    const fn new() -> Inner {
        Inner { tasks: Vec::new(), muted: false, hands: Hands::new(), gate: EchoGate::new(), commentary: Commentary::new(), heard: None, talking: None, listening: false, shown: None, last_level: 0 }
    }

    fn mode_of(&self, plan_id: &str) -> Option<Mode> {
        self.tasks.iter().find(|(id, _)| id == plan_id).map(|(_, m)| *m)
    }

    fn talking(&self, now: u64) -> bool {
        self.talking.is_some_and(|(since, last)| now.saturating_sub(last) < TALK_LAST_MS && now.saturating_sub(since) < TALK_HOLD_MS)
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
    app.try_state::<AppState>().is_some_and(|s| s.settings.get().agent_listen_during_tasks)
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
    lock().muted = muted;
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

impl Drop for TaskGuard {
    fn drop(&mut self) {
        let (last, watch_left) = {
            let mut inner = lock();
            if let Some(at) = inner.tasks.iter().position(|(id, _)| *id == self.plan_id) {
                inner.tasks.remove(at);
            }
            (inner.tasks.is_empty(), inner.tasks.iter().any(|(_, m)| *m == Mode::Watch))
        };
        if !watch_left {
            watch_hands(false);
        }
        if last {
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
    let runs = crate::platform::watch_user_input(Some(Box::new(|input: Input| {
        lock().hands.input(input, now_ms());
    })));
    if !runs {
        log::info!("converse: the person's input cannot be watched here; Flow does not pause for it");
    }
}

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
                    log::info!("converse: {plan_id} waits ({h:?})");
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
    heard(app, text);
    true
}

/* ------------------------------------------------------------ what was heard */

/// An utterance from the person while Flow works: a command, or a note.
fn heard(app: &AppHandle, text: &str) {
    let text = text.trim();
    // The speech model's word for a cough or a click ("." or "Hmm") is not a note.
    if !text.chars().any(char::is_alphanumeric) {
        return;
    }
    let words: String = text.chars().take(200).collect();
    {
        let mut inner = lock();
        inner.heard = Some((words, now_ms()));
        inner.talking = None;
    }
    match rules::command(text) {
        Some(Command::Stop) => {
            log::info!("converse: the person said to stop");
            let ids: Vec<String> = lock().tasks.iter().map(|(id, _)| id.clone()).collect();
            for id in ids {
                crate::agent::stop_plan(app, &id);
            }
        }
        Some(Command::Pause) => {
            log::info!("converse: the person said to wait");
            lock().hands.pause_by_voice();
        }
        Some(Command::Resume) => resume(app),
        None => {
            if let Err(e) = crate::agent::task::add_note(app, None, text) {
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
    if let TaskEvent::Say { text, .. } = event {
        say_progress(app, Moment::Said(text.clone()));
    }
}

/// What Flow shows changed: a new app is a moment for spoken progress.
pub fn visual(app: &AppHandle, visual: &crate::agent::AgentVisual) {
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
            heard(&app, &words);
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
    fn talking_holds_for_a_while_not_forever() {
        let mut inner = Inner::new();
        inner.tasks.push(("p1".into(), Mode::Ghost));
        assert_eq!(inner.held("p1", 1_000), None);
        inner.talking = Some((1_000, 1_000));
        assert_eq!(inner.held("p1", 1_500), Some(Held::Talking));
        assert_eq!(inner.held("p1", 1_000 + TALK_LAST_MS), None, "nothing heard for a while: Flow goes on");
        // Someone talking on and on (a television) holds Flow at most TALK_HOLD_MS.
        inner.talking = Some((0, TALK_HOLD_MS + 10));
        assert_eq!(inner.held("p1", TALK_HOLD_MS + 20), None);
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
