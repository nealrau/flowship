//! The emergency stop: a few taps of one key (right Command, three times,
//! unless Settings says otherwise) stop everything Flow does, at once.
//! `flowship_core::emergency` has the rules for the taps and
//! `platform/macos/keys.rs` counts them on the key tap's own thread.
//!
//! It must work when something else does not, so it waits for nothing:
//! - The key tap only sends on a channel. A thread of its own,
//!   `flowship-emergency`, lives from launch to quit and does the stopping. It
//!   is not part of the async runtime, the main thread, or any window.
//! - Every cancel flag is set first (`Host::flags`), then what is on screen
//!   or held is let go (`Host::down`). Each step runs on a thread of its own
//!   with a limit, and a panic in one stays in it, so a lock that never opens
//!   or a part that hangs costs the others nothing.
//! - Then a watchdog looks for up to a second whether Flow is idle. What is
//!   not gets one harder stop (the helper that holds the microphone and the
//!   speaker is ended and starts again). If Flow still is not idle, the log says
//!   what is stuck and the notch offers the Kill Switch (`crate::kill`).
//!
//! It never quits FlowShip by itself and never touches another app. The same
//! stop is in the menu bar menu and the `emergency_stop` command, which work
//! without the keyboard permission.
//!
//! The practice area in Settings (`emergency_practice`) shows the taps as the
//! key tap counts them and stops nothing, unless Flow is working: then a real
//! stop is what the person means.
//!
//! `suspend` uses the same steps for a controlled session or a lost
//! permission (`crate::restricted`); it leaves the person's dictation alone.

use flowship_core::emergency::{Shortcut, Step as Tapped};
use serde::Serialize;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

use crate::lesson::Halt;
use crate::state::AppState;

/// How long all the cancel flags may take together before the stop goes on without a stuck one.
const FLAGS_LIMIT: Duration = Duration::from_millis(150);
/// How long letting go of the screen, the keyboard and the questions may take.
const DOWN_LIMIT: Duration = Duration::from_millis(400);
/// Flow must be idle this long after the last key.
const IDLE_WITHIN: Duration = Duration::from_secs(1);
/// And this long after the harder stop.
const HARDER_WITHIN: Duration = Duration::from_secs(2);
/// How often the watchdog looks.
const LOOK_EVERY: Duration = Duration::from_millis(50);
/// How long one look may take; longer counts as not idle.
const LOOK_LIMIT: Duration = Duration::from_millis(150);
/// The practice area renews itself while it is open; this long after the last time it is over.
const PRACTICE_MS: u64 = 12_000;

/// What the notch says.
pub const STOPPED: &str = "Stopped everything.";
pub const STUCK: &str = "Something is still running. The Kill Switch ends it.";

/* ------------------------------------------------------- stopping futures */

/// Counts every stop of Flow's work, the emergency stop and a suspension alike.
static WORK_STOPS: AtomicU64 = AtomicU64::new(0);
/// Counts the emergency stops alone: they end the person's dictation too.
static ALL_STOPS: AtomicU64 = AtomicU64::new(0);

/// What a piece of work belongs to, for `unless_stopped`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Flow's own work: a plan being made, a request being read.
    Work,
    /// The person's dictation, which a controlled session leaves alone.
    Dictation,
}

fn stops(kind: Kind) -> u64 {
    match kind {
        Kind::Work => WORK_STOPS.load(Ordering::SeqCst),
        Kind::Dictation => ALL_STOPS.load(Ordering::SeqCst),
    }
}

/// Runs `work` until it ends or a stop comes: then it is dropped where it is
/// (its connection closes) and None comes back.
pub async fn unless_stopped<F: Future>(kind: Kind, work: F) -> Option<F::Output> {
    let before = stops(kind);
    tokio::select! {
        biased;
        () = async { while stops(kind) == before { tokio::time::sleep(Duration::from_millis(40)).await; } } => None,
        out = work => Some(out),
    }
}

/* ------------------------------------------------------------- the steps */

/// One thing to stop or let go of.
pub struct Step {
    pub name: &'static str,
    run: Box<dyn FnOnce() + Send>,
}

impl Step {
    pub fn new(name: &'static str, run: impl FnOnce() + Send + 'static) -> Step {
        Step { name, run: Box::new(run) }
    }
}

/// How a step ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    Done,
    Panicked,
    /// Still going at the limit; its thread was left behind.
    Stuck,
}

/// Runs every step at once, each on a thread of its own, and waits up to `limit` for all of them.
pub fn run_steps(steps: Vec<Step>, limit: Duration) -> Vec<(&'static str, End)> {
    let until = Instant::now() + limit;
    let (tx, rx) = mpsc::channel::<(usize, End)>();
    let mut ends: Vec<(&'static str, End)> = steps.iter().map(|s| (s.name, End::Stuck)).collect();
    let mut waiting = 0usize;
    for (i, step) in steps.into_iter().enumerate() {
        let tx = tx.clone();
        let run = step.run;
        let spawned = std::thread::Builder::new().name(format!("stop-{}", step.name)).spawn(move || {
            let end = if catch_unwind(AssertUnwindSafe(run)).is_ok() { End::Done } else { End::Panicked };
            let _ = tx.send((i, end));
        });
        match spawned {
            Ok(_) => waiting += 1,
            Err(e) => log::error!("emergency: no thread for \"{}\": {e}", step.name),
        }
    }
    while waiting > 0 {
        let Ok((i, end)) = rx.recv_timeout(until.saturating_duration_since(Instant::now())) else { break };
        ends[i].1 = end;
        waiting -= 1;
    }
    ends
}

/// Runs `look` on a thread of its own; None when it did not answer within `limit` or panicked.
fn bounded<T: Send + 'static>(limit: Duration, look: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new()
        .name("stop-look".into())
        .spawn(move || {
            if let Ok(found) = catch_unwind(AssertUnwindSafe(look)) {
                let _ = tx.send(found);
            }
        })
        .ok()?;
    rx.recv_timeout(limit).ok()
}

/* -------------------------------------------------------------- the stop */

/// Where a stop came from, for the log.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    Keys,
    Menu,
    Window,
}

/// What the person is told.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Told {
    Stopped,
    /// Even the harder stop left something running: the notch offers the Kill Switch.
    Stuck,
}

/// The app, as the stop sees it; tests use one that hangs.
pub trait Host: Send + Sync + 'static {
    /// Every cancel flag. No step may wait for what it stops.
    fn flags(&self) -> Vec<Step>;
    /// The screen, the keyboard, the pointer and the questions let go.
    fn down(&self) -> Vec<Step>;
    /// What is not idle yet. Runs on a thread of its own, with a limit.
    fn busy(&self) -> Vec<&'static str>;
    /// One harder stop for what did not let go.
    fn harder(&self, stuck: &[&'static str]) -> Vec<Step>;
    fn tell(&self, told: Told);
}

/// How one stop went.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub flags_ms: u128,
    pub idle_ms: Option<u128>,
    /// What needed the harder stop.
    pub harder: Vec<&'static str>,
    /// What was still running at the end.
    pub stuck: Vec<&'static str>,
}

fn say_ends(what: &str, ends: &[(&'static str, End)]) {
    for (name, end) in ends.iter().filter(|(_, e)| *e != End::Done) {
        log::warn!("emergency: {what}: \"{name}\" {}", if *end == End::Stuck { "did not answer in time" } else { "failed" });
    }
}

/// What is not idle now, with "FlowShip" itself when the look hung.
fn look<H: Host>(host: &Arc<H>) -> Vec<&'static str> {
    let asked = host.clone();
    bounded(LOOK_LIMIT, move || asked.busy()).unwrap_or_else(|| vec!["a part of FlowShip that does not answer"])
}

/// Looks until Flow is idle or `until` comes. A new signal ends the wait early (`again`).
fn wait_idle<H: Host>(host: &Arc<H>, until: Instant, again: &dyn Fn(Duration) -> bool) -> Vec<&'static str> {
    loop {
        let busy = look(host);
        if busy.is_empty() || Instant::now() >= until || again(LOOK_EVERY) {
            return busy;
        }
    }
}

/// Stops everything: the flags, then what is on screen, then the watchdog.
/// `began` is the last key (or the click). `again` waits its time and says
/// whether the person pressed again meanwhile.
pub fn stop_with<H: Host>(host: &Arc<H>, how: How, began: Instant, again: &dyn Fn(Duration) -> bool) -> Report {
    ALL_STOPS.fetch_add(1, Ordering::SeqCst);
    WORK_STOPS.fetch_add(1, Ordering::SeqCst);
    let mut report = Report::default();
    let ends = catch_unwind(AssertUnwindSafe(|| host.flags())).map(|steps| run_steps(steps, FLAGS_LIMIT)).unwrap_or_default();
    report.flags_ms = began.elapsed().as_millis();
    let ends_down = catch_unwind(AssertUnwindSafe(|| host.down())).map(|steps| run_steps(steps, DOWN_LIMIT)).unwrap_or_default();
    let _ = catch_unwind(AssertUnwindSafe(|| host.tell(Told::Stopped)));
    log::warn!("emergency: stop everything ({how:?}); all flags set {} ms after the last key", report.flags_ms);
    say_ends("flags", &ends);
    say_ends("letting go", &ends_down);

    let mut busy = wait_idle(host, began + IDLE_WITHIN, again);
    if !busy.is_empty() {
        log::warn!("emergency: still going after {} ms: {}; stopping it harder", began.elapsed().as_millis(), busy.join(", "));
        report.harder = busy.clone();
        let steps = catch_unwind(AssertUnwindSafe(|| host.harder(&busy))).unwrap_or_default();
        say_ends("the harder stop", &run_steps(steps, DOWN_LIMIT));
        busy = wait_idle(host, Instant::now() + HARDER_WITHIN, again);
    }
    if busy.is_empty() {
        report.idle_ms = Some(began.elapsed().as_millis());
        log::info!("emergency: idle {} ms after the last key", began.elapsed().as_millis());
    } else {
        log::error!("emergency: could not come back to idle: {}; offering the Kill Switch", busy.join(", "));
        report.stuck = busy;
        let _ = catch_unwind(AssertUnwindSafe(|| host.tell(Told::Stuck)));
    }
    report
}

/* ------------------------------------------------------------ the thread */

enum Signal {
    /// The key tap counted a tap (or the last one), at this time on `platform::clock_ms`.
    Tap(Tapped, u64),
    Stop(How, Instant),
}

/// The way to the thread. Set once at launch; sending never waits.
static THREAD: OnceLock<Sender<Signal>> = OnceLock::new();
/// The practice area is open until this time (`platform::clock_ms`).
static PRACTICE_UNTIL: AtomicU64 = AtomicU64::new(0);

/// From the key tap, on its own thread: a clean tap, or the last one. Never waits.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn from_key(step: Tapped, at_ms: u64) {
    if let Some(thread) = THREAD.get() {
        let _ = thread.send(Signal::Tap(step, at_ms));
    }
}

/// Stops everything, from the menu or a window. Returns at once.
pub fn request(how: How) {
    if let Some(thread) = THREAD.get() {
        let _ = thread.send(Signal::Stop(how, Instant::now()));
    }
}

/// Runs the loop on its own thread and returns the way to it. The thread outlives any panic in a stop.
fn spawn_thread<H: Host>(host: Arc<H>, tapped: impl Fn(&Arc<H>, Tapped) -> bool + Send + 'static) -> Option<Sender<Signal>> {
    let (tx, rx) = mpsc::channel::<Signal>();
    let spawned = std::thread::Builder::new().name("flowship-emergency".into()).spawn(move || {
        while let Ok(signal) = rx.recv() {
            let _ = catch_unwind(AssertUnwindSafe(|| handle(&host, &rx, signal, &tapped)));
        }
    });
    match spawned {
        Ok(_) => Some(tx),
        Err(e) => {
            log::error!("emergency: the stop's thread could not start: {e}");
            None
        }
    }
}

/// One signal, and every stop asked for while the watchdog was looking.
fn handle<H: Host>(host: &Arc<H>, rx: &Receiver<Signal>, first: Signal, tapped: &dyn Fn(&Arc<H>, Tapped) -> bool) {
    let next = std::cell::RefCell::new(Some(first));
    while let Some(signal) = next.take() {
        let (how, began) = match signal {
            Signal::Stop(how, at) => (how, at),
            Signal::Tap(step, at_ms) => {
                // `tapped` shows the practice area its taps; true: that is all this tap was for.
                if tapped(host, step) || step != Tapped::Fire {
                    continue;
                }
                let ago = crate::platform::clock_ms().saturating_sub(at_ms);
                (How::Keys, Instant::now().checked_sub(Duration::from_millis(ago)).unwrap_or_else(Instant::now))
            }
        };
        stop_with(host, how, began, &|wait| match rx.recv_timeout(wait) {
            // Pressed again before Flow was idle: the harder stop comes now, then all of it once more.
            Ok(s @ (Signal::Stop(..) | Signal::Tap(Tapped::Fire, _))) => {
                *next.borrow_mut() = Some(s);
                true
            }
            Ok(Signal::Tap(step, _)) => {
                tapped(host, step);
                false
            }
            Err(RecvTimeoutError::Timeout) => false,
            Err(RecvTimeoutError::Disconnected) => {
                std::thread::sleep(wait);
                false
            }
        });
    }
}

/* --------------------------------------------------------------- the app */

/// FlowShip itself.
struct App {
    app: AppHandle,
    /// The stop this belongs to, and the last one the async runtime and the speech helper answered.
    asked: AtomicU64,
    runtime: Arc<AtomicU64>,
    engine: Arc<AtomicU64>,
}

impl App {
    fn step<T: Send + Sync + 'static>(&self, name: &'static str, run: impl FnOnce(&AppHandle, &T) + Send + 'static) -> Step {
        let app = self.app.clone();
        Step::new(name, move || {
            if let Some(state) = app.try_state::<T>() {
                run(&app, &state);
            }
        })
    }

    fn plain(&self, name: &'static str, run: impl FnOnce(&AppHandle) + Send + 'static) -> Step {
        let app = self.app.clone();
        Step::new(name, move || run(&app))
    }

    /// Asks the async runtime and the speech helper to answer, for the watchdog.
    fn knock(&self) {
        let n = self.asked.fetch_add(1, Ordering::SeqCst) + 1;
        let (app, runtime, engine) = (self.app.clone(), self.runtime.clone(), self.engine.clone());
        tauri::async_runtime::spawn(async move {
            runtime.store(n, Ordering::SeqCst);
            let Some(state) = app.try_state::<AppState>() else { return };
            if !state.engine.is_available() || state.engine.request("hello", serde_json::json!({}), Duration::from_secs(3)).await.is_ok() {
                engine.store(n, Ordering::SeqCst);
            }
        });
    }

    /// The cancel flags of Flow's own work, for a stop and for a suspension.
    fn work_flags(&self, halt: Halt) -> Vec<Step> {
        vec![
            self.step::<crate::agent::AgentState>("runs", |_, agent| agent.flag_active()),
            self.plain("heard request", |_| {
                crate::wake::cancel_heard();
            }),
            self.step::<crate::uia::UiaState>("actions in apps", |_, uia| uia.stop(None)),
            self.step::<crate::mcp::McpState>("other agents", |_, mcp| mcp.stop(None)),
            self.step::<crate::code::CodeState>("Code", |_, code| code.stop_all()),
            self.plain("voice", crate::voice::stop),
            self.plain("lesson", move |app| {
                crate::lesson::halt(app, halt);
            }),
            self.plain("listening", crate::converse::let_go),
        ]
    }

    /// What Flow's own work had on screen or held.
    fn work_down(&self) -> Vec<Step> {
        vec![
            self.plain("held keys and buttons", |_| crate::uia::let_go_of_input()),
            self.step::<crate::agent::AgentState>("runs", |_, agent| {
                agent.stop_active();
            }),
            self.plain("approvals", |_| {
                if let Some(queue) = crate::approvals::existing() {
                    queue.forget_scopes(|_| true);
                }
            }),
            self.plain("questions", crate::agent::ask::clear),
            self.plain("note box", |app| {
                if crate::escape::note_open() {
                    crate::agent::close_note_why(app, "everything stopped");
                }
            }),
            self.plain("drawings", |app| crate::agent::draw::clear(app, "everything stopped")),
            self.step::<crate::agent::AgentState>("overlay", |_, agent| agent.take_down()),
            self.plain("companion", crate::companion::hide),
        ]
    }
}

impl Host for App {
    fn flags(&self) -> Vec<Step> {
        self.knock();
        let mut steps = self.work_flags(Halt::Emergency);
        steps.push(self.step::<AppState>("dictation", |_, state| state.dictation.emergency_stop()));
        steps
    }

    fn down(&self) -> Vec<Step> {
        let mut steps = self.work_down();
        steps.push(self.step::<AppState>("popup", |_, state| state.bubble.hide()));
        // What the listener had half heard goes; it listens afresh when the person has it on.
        steps.push(self.plain("wake word", crate::listen::start_over));
        steps
    }

    fn busy(&self) -> Vec<&'static str> {
        let mut busy = Vec::new();
        let asked = self.asked.load(Ordering::SeqCst);
        if self.runtime.load(Ordering::SeqCst) != asked {
            busy.push(RUNTIME);
        }
        if self.engine.load(Ordering::SeqCst) != asked {
            busy.push(ENGINE);
        }
        if crate::agent::busy(&self.app) {
            busy.push("a task");
        }
        if crate::escape::speaking() {
            busy.push(VOICE);
        }
        let mic = crate::listen::mic();
        if mic.dictation || mic.task {
            busy.push(MICROPHONE);
        }
        if crate::lesson::active() {
            busy.push("a lesson");
        }
        if self.app.try_state::<crate::agent::AgentState>().is_some_and(|a| a.overlay_working()) {
            busy.push("the overlay");
        }
        busy
    }

    fn harder(&self, stuck: &[&'static str]) -> Vec<Step> {
        let mut steps = self.work_flags(Halt::Emergency);
        steps.extend(self.work_down());
        if stuck.iter().any(|s| [RUNTIME, ENGINE, VOICE, MICROPHONE].contains(s)) {
            // The helper holds the microphone and plays Flow's voice: both end with it, whatever else hangs. It starts again by itself.
            steps.push(self.step::<AppState>("speech helper", |_, state| state.engine.end_now()));
            steps.push(self.plain("voice helper", |_| crate::voice::shutdown()));
        }
        // Whatever answers after this counts again.
        self.knock();
        steps
    }

    fn tell(&self, told: Told) {
        let app = self.app.clone();
        // Never on this thread: telling goes through the windows, and a window may be what hangs.
        let _ = bounded(LOOK_LIMIT, move || match told {
            Told::Stopped => crate::notch::notice(&app, STOPPED, 3_000, None),
            Told::Stuck => crate::notch::notice(&app, STUCK, 20_000, Some(crate::notch::NoticeAction::Kill)),
        });
    }
}

const RUNTIME: &str = "the app's background work";
const ENGINE: &str = "the speech helper";
const VOICE: &str = "Flow's voice";
const MICROPHONE: &str = "the microphone";

static HOST: OnceLock<Arc<App>> = OnceLock::new();

/// Starts the stop's thread. Once, early at launch, before anything that could hang.
pub fn start(app: &AppHandle) {
    let host = Arc::new(App { app: app.clone(), asked: AtomicU64::new(0), runtime: Arc::default(), engine: Arc::default() });
    if HOST.set(host.clone()).is_err() {
        return;
    }
    if let Some(tx) = spawn_thread(host, practice_tap) {
        let _ = THREAD.set(tx);
    }
    if let Some(state) = app.try_state::<AppState>() {
        crate::platform::set_emergency(state.settings.get().emergency.shortcut());
    }
}

/// The setting changed: the key tap reads the new one from the next key on.
pub fn settings_changed(shortcut: Shortcut) {
    crate::platform::set_emergency(shortcut);
}

/// Stops Flow's own work the same way, for a controlled session or a lost
/// permission. The person's dictation goes on, and nothing is said here.
/// Returns once the flags are set and the screen is clear, at most about half a second.
pub fn suspend() {
    let Some(host) = HOST.get() else { return };
    WORK_STOPS.fetch_add(1, Ordering::SeqCst);
    say_ends("suspending", &run_steps(host.work_flags(Halt::Suspended), FLAGS_LIMIT));
    say_ends("suspending", &run_steps(host.work_down(), DOWN_LIMIT));
}

/* ----------------------------------------------------------- the practice */

/// The `emergency-press` event (bridge/areas/emergency.ts).
#[derive(Clone, Copy, Debug, Serialize)]
struct Press {
    /// Clean taps so far; the whole count when `done`.
    count: u8,
    done: bool,
}

fn practicing() -> bool {
    crate::platform::clock_ms() < PRACTICE_UNTIL.load(Ordering::SeqCst)
}

/// Shows a tap to the practice area. True when the tap was only practice; a
/// full count while Flow works (or might) is a real stop even there.
fn practice_tap(host: &Arc<App>, step: Tapped) -> bool {
    if !practicing() {
        return false;
    }
    let app = host.app.clone();
    let working = step == Tapped::Fire && bounded(LOOK_LIMIT, move || crate::agent::busy(&app) || crate::escape::speaking() || crate::lesson::active()).unwrap_or(true);
    let count = match step {
        Tapped::Tap(n) => n,
        Tapped::Fire => host.app.try_state::<AppState>().map_or(0, |s| s.settings.get().emergency.presses),
    };
    let app = host.app.clone();
    let _ = bounded(LOOK_LIMIT, move || app.emit("emergency-press", Press { count, done: step == Tapped::Fire }));
    !working
}

/* ----------------------------------------------------------- the commands */

/// Stop everything, from a window.
#[tauri::command]
pub async fn emergency_stop() {
    request(How::Window);
}

/// The practice area opened, or is still open (true), or closed.
#[tauri::command]
pub async fn emergency_practice(on: bool) {
    PRACTICE_UNTIL.store(if on { crate::platform::clock_ms() + PRACTICE_MS } else { 0 }, Ordering::SeqCst);
}

/// Whether the shortcut can work now (`EmergencyState` in bridge/areas/emergency.ts).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct State {
    /// The key listener sees the keyboard.
    pub listening: bool,
    /// Why not, in a line.
    pub reason: Option<String>,
    /// Turning on Accessibility fixes it.
    pub needs_accessibility: bool,
}

fn state_for(built: bool, listening: bool) -> State {
    let menu = "Stop everything in the menu bar menu still works.";
    if !built {
        return State { listening: false, reason: Some(format!("The shortcut is not on this system yet. {menu}")), needs_accessibility: false };
    }
    if !listening {
        return State {
            listening: false,
            reason: Some(format!("The shortcut is off: FlowShip cannot see your keys until it is on in System Settings, Privacy & Security, Accessibility. {menu}")),
            needs_accessibility: true,
        };
    }
    State { listening: true, reason: None, needs_accessibility: false }
}

#[tauri::command]
pub async fn emergency_state() -> State {
    state_for(crate::platform::EMERGENCY_KEYS, crate::platform::key_listener_running())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use std::sync::atomic::AtomicBool;

    /// A FlowShip in memory: flags to set, parts that hang, and a record of what was said.
    #[derive(Default)]
    struct Fake {
        /// Cancel flags the steps set.
        flags: Arc<[AtomicBool; 3]>,
        /// Steps that wait here forever.
        hang: Option<Arc<Mutex<()>>>,
        panics: bool,
        /// Busy until this is set (by a flag's work, or the harder stop).
        idle: Arc<AtomicBool>,
        harder_helps: bool,
        harder: AtomicU64,
        told: Mutex<Vec<Told>>,
    }

    impl Host for Fake {
        fn flags(&self) -> Vec<Step> {
            let mut steps = Vec::new();
            for i in 0..3 {
                if i == 1
                    && let Some(lock) = self.hang.clone()
                {
                    steps.push(Step::new("a lock nobody opens", move || drop(lock.lock())));
                }
                if i == 1 && self.panics {
                    steps.push(Step::new("a panic", || panic!("in a step, on purpose")));
                }
                let flags = self.flags.clone();
                steps.push(Step::new("a flag", move || flags[i].store(true, Ordering::SeqCst)));
            }
            steps
        }
        fn down(&self) -> Vec<Step> {
            Vec::new()
        }
        fn busy(&self) -> Vec<&'static str> {
            if self.idle.load(Ordering::SeqCst) { vec![] } else { vec!["a task"] }
        }
        fn harder(&self, _stuck: &[&'static str]) -> Vec<Step> {
            self.harder.fetch_add(1, Ordering::SeqCst);
            let (idle, helps) = (self.idle.clone(), self.harder_helps);
            vec![Step::new("harder", move || idle.store(helps, Ordering::SeqCst))]
        }
        fn tell(&self, told: Told) {
            self.told.lock().unwrap().push(told);
        }
    }

    fn set(host: &Fake) -> bool {
        host.flags.iter().all(|f| f.load(Ordering::SeqCst))
    }

    fn until(limit: Duration, done: impl Fn() -> bool) -> bool {
        let began = Instant::now();
        while began.elapsed() < limit {
            if done() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        done()
    }

    const NO_MORE: &dyn Fn(Duration) -> bool = &|wait| {
        std::thread::sleep(wait);
        false
    };

    #[test]
    fn a_stuck_lock_and_a_panic_hold_up_nothing_else() {
        let lock = Arc::new(Mutex::new(()));
        let held = lock.lock().unwrap();
        let host = Arc::new(Fake { hang: Some(lock.clone()), panics: true, idle: Arc::new(AtomicBool::new(true)), ..Fake::default() });
        let began = Instant::now();
        let report = stop_with(&host, How::Keys, began, NO_MORE);
        assert!(set(&host), "every other flag is set");
        assert!(report.idle_ms.is_some() && report.harder.is_empty());
        assert!(began.elapsed() < IDLE_WITHIN, "the stuck step cost its limit and no more");
        assert_eq!(*host.told.lock().unwrap(), vec![Told::Stopped]);
        drop(held);
    }

    #[test]
    fn a_hung_async_runtime_cannot_block_the_stop() {
        // A runtime of one thread, and that thread is gone for good (until the test ends).
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
        let (release, blocked) = mpsc::channel::<()>();
        let (entered_tx, entered) = mpsc::channel();
        rt.spawn(async move {
            let _ = entered_tx.send(());
            let _ = blocked.recv();
        });
        entered.recv_timeout(Duration::from_secs(2)).expect("the runtime's only thread is taken");
        let beat = Arc::new(AtomicBool::new(false));
        let seen = beat.clone();
        rt.spawn(async move { seen.store(true, Ordering::SeqCst) });

        let host = Arc::new(Fake { harder_helps: true, ..Fake::default() });
        let thread = spawn_thread(host.clone(), |_, _| false).expect("the thread");
        thread.send(Signal::Tap(Tapped::Fire, crate::platform::clock_ms())).unwrap();
        assert!(until(Duration::from_secs(1), || set(&host)), "the flags are set while the runtime hangs");
        assert!(!beat.load(Ordering::SeqCst), "the runtime really hung the whole time");
        // What the runtime should have ended does not end: the harder stop comes by itself.
        assert!(until(IDLE_WITHIN + HARDER_WITHIN, || host.harder.load(Ordering::SeqCst) == 1));
        drop(release);
    }

    #[test]
    fn what_does_not_stop_gets_one_harder_stop_then_the_kill_switch() {
        let host = Arc::new(Fake::default());
        let report = stop_with(&host, How::Menu, Instant::now(), NO_MORE);
        assert_eq!(host.harder.load(Ordering::SeqCst), 1, "once, never over and over");
        assert_eq!((report.harder.as_slice(), report.stuck.as_slice(), report.idle_ms), (["a task"].as_slice(), ["a task"].as_slice(), None));
        assert_eq!(*host.told.lock().unwrap(), vec![Told::Stopped, Told::Stuck]);

        let helped = Arc::new(Fake { harder_helps: true, ..Fake::default() });
        let report = stop_with(&helped, How::Menu, Instant::now(), NO_MORE);
        assert!(report.idle_ms.is_some() && report.stuck.is_empty());
        assert_eq!(*helped.told.lock().unwrap(), vec![Told::Stopped]);
    }

    #[test]
    fn the_thread_outlives_a_stop_that_panics() {
        struct Bad(AtomicU64);
        impl Host for Bad {
            fn flags(&self) -> Vec<Step> {
                self.0.fetch_add(1, Ordering::SeqCst);
                panic!("on purpose")
            }
            fn down(&self) -> Vec<Step> {
                panic!("on purpose")
            }
            fn busy(&self) -> Vec<&'static str> {
                vec![]
            }
            fn harder(&self, _: &[&'static str]) -> Vec<Step> {
                vec![]
            }
            fn tell(&self, _: Told) {
                panic!("on purpose")
            }
        }
        let host = Arc::new(Bad(AtomicU64::new(0)));
        let thread = spawn_thread(host.clone(), |_, _| panic!("on purpose")).unwrap();
        thread.send(Signal::Tap(Tapped::Fire, 0)).unwrap();
        thread.send(Signal::Stop(How::Menu, Instant::now())).unwrap();
        assert!(until(Duration::from_secs(2), || host.0.load(Ordering::SeqCst) == 1));
        thread.send(Signal::Stop(How::Menu, Instant::now())).unwrap();
        assert!(until(Duration::from_secs(2), || host.0.load(Ordering::SeqCst) == 2));
    }

    #[test]
    fn practice_stops_nothing_and_single_taps_never_do() {
        let host = Arc::new(Fake { idle: Arc::new(AtomicBool::new(true)), ..Fake::default() });
        let shown = Arc::new(Mutex::new(Vec::new()));
        let seen = shown.clone();
        let practice = spawn_thread(host.clone(), move |_, step| {
            seen.lock().unwrap().push(step);
            true
        })
        .unwrap();
        for step in [Tapped::Tap(1), Tapped::Tap(2), Tapped::Fire] {
            practice.send(Signal::Tap(step, 0)).unwrap();
        }
        assert!(until(Duration::from_secs(1), || shown.lock().unwrap().len() == 3));
        assert!(host.told.lock().unwrap().is_empty() && !set(&host));

        let live = spawn_thread(host.clone(), |_, _| false).unwrap();
        live.send(Signal::Tap(Tapped::Tap(2), 0)).unwrap();
        live.send(Signal::Tap(Tapped::Fire, crate::platform::clock_ms())).unwrap();
        assert!(until(Duration::from_secs(1), || set(&host)));
        assert!(until(Duration::from_secs(1), || *host.told.lock().unwrap() == vec![Told::Stopped]));
    }

    #[test]
    fn work_is_dropped_by_a_stop_and_dictation_outlives_a_suspension() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        rt.block_on(async {
            assert_eq!(unless_stopped(Kind::Work, async { 7 }).await, Some(7));
            let never = std::future::pending::<()>;
            let (work, dictation, ()) = tokio::join!(unless_stopped(Kind::Work, never()), tokio::time::timeout(Duration::from_millis(400), unless_stopped(Kind::Dictation, never())), async {
                tokio::time::sleep(Duration::from_millis(60)).await;
                // A suspension.
                WORK_STOPS.fetch_add(1, Ordering::SeqCst);
            });
            assert_eq!(work, None);
            // Another test's emergency stop may land here too; a suspension alone never ends a dictation.
            assert!(dictation.is_err() || dictation == Ok(None));
        });
    }

    #[test]
    fn settings_says_why_the_shortcut_is_off() {
        assert_eq!(state_for(true, true), State { listening: true, reason: None, needs_accessibility: false });
        let no_keys = state_for(true, false);
        assert!(no_keys.needs_accessibility && no_keys.reason.unwrap().contains("Accessibility"));
        let windows = state_for(false, true);
        assert!(!windows.listening && !windows.needs_accessibility && windows.reason.unwrap().contains("menu bar"));
    }
}
