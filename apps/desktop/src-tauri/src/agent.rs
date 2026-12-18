//! Agent mode (experimental): Flow turns a request into a plan of tool calls,
//! runs the steps that only look things up, and waits for the user's OK before
//! any step that installs, deletes, sends, spends, or changes something.
//!
//! | Module | What it does |
//! |---|---|
//! | `plan` | context, the engine's `llm.plan`, built-in plans, validation |
//! | `runtime` | plans in memory, run, approve, deny, stop, undo, the cursor sequence |
//! | `tools` | what each tool does, behind a `Host` for tests |
//! | `files` | approved folders, file tools, Trash, undo actions |
//! | `actionlog` | the action log, stored in the key-value table |
//! | `overlay` | the click-through window that draws Flow's cursor |
//! | `screen` | the frontmost window's frame, for Watch mode's pointer |
//!
//! Whether a step runs, pauses, or is blocked comes from
//! `flowship_core::permissions::decide` under the user's permission mode
//! (Manual, Auto, Rogue, Custom): judged when the plan is made, again for
//! pending steps when a run starts, and finally on the step's exact arguments
//! right before it runs. Blocked steps never run in any mode. Every approval
//! is one-time: approving a step runs that step only. Runs follow the Watch or
//! Ghost setting (D66). Flow acts through the system and never moves the
//! user's real cursor or types keystrokes.

mod actionlog;
pub mod ask;
pub mod buddies;
mod files;
pub mod hear;
mod live;
mod music;
pub mod obvious;
mod overlay;
mod plan;
mod quick;
mod runtime;
mod screen;
mod settle;
pub mod task;
mod tools;
mod types;
pub mod visual;
pub mod web;
mod write;

use crate::db::{Db, new_id, now_iso};
use crate::settings::SettingsStore;
use crate::state::AppState;
pub use runtime::Origin;
#[cfg_attr(not(test), allow(unused_imports))]
pub use runtime::step_app;
use runtime::{FilesFactory, Hooks, Policy, RunPrefs, Runtime, TaskHook, TaskRequest};
use std::sync::Arc;
use std::time::Duration;
pub use task::{TaskAnswers, TaskNotes};
use tauri::{AppHandle, Emitter, Manager, State};
use tools::SystemHost;
pub use tools::Vars;
use types::AgentPlan;
// For the `uia` layer, which shows the same cursor and writes to the same log.
pub use actionlog::ActionLog;
pub use overlay::LABEL as OVERLAY_LABEL;
pub use overlay::main_screen;
#[cfg_attr(not(test), allow(unused_imports))]
pub use types::{ActionKind, ActionLogEntry, AgentVisual, Cursor, CursorAction, Glide, Mode, Outcome, PlanStep, Rect, StepStatus};

/// How long Watch mode lets an app come forward before looking for its window.
const FRONT_WAIT: Duration = Duration::from_millis(600);

/// Managed state for Agent mode.
pub struct AgentState {
    runtime: Runtime,
    settings: Arc<SettingsStore>,
    overlay: Arc<overlay::Overlay>,
}

impl AgentState {
    pub fn new(app: AppHandle, db: Arc<Db>, settings: Arc<SettingsStore>) -> AgentState {
        if files::migrate_folders(&db, &settings) {
            log::info!("agent: moved the approved folders into settings");
        }
        crate::escape::install(app.clone());
        let plan_app = app.clone();
        let queue_app = app.clone();
        let overlay = Arc::new(overlay::Overlay::new(app.clone()));
        let run_overlay = overlay.clone();
        let screen_app = app.clone();
        let say_app = app.clone();
        let visual_app = app.clone();
        let hooks = Hooks {
            emit: Arc::new(move |plan: &AgentPlan| {
                if let Err(e) = plan_app.emit("agent-plan", plan) {
                    log::warn!("agent: could not send the plan to the window: {e}");
                }
                // A step that waits for the user's OK goes to the approval queue (idea 4).
                queue_waiting_steps(&queue_app, plan);
            }),
            visual: Arc::new(move |visual: &AgentVisual| {
                // While a run is on screen, Esc belongs to Agent (escape.rs); in
                // Watch mode for the whole task, not only during each action.
                crate::escape::set_agent(visual.active || run_overlay.working_in_watch());
                run_overlay.apply(visual);
                // A new app is a moment for spoken progress, when it is on.
                crate::converse::visual(&visual_app, visual);
            }),
            screen: Arc::new(move || overlay::main_screen(&screen_app)),
            say: Arc::new(move |plan_id: &str, reply: &str| crate::voice::say_reply(&say_app, plan_id, reply)),
            front_wait: FRONT_WAIT,
            task: Some(task_hook(app.clone())),
            write: Some(write::hook(app.clone())),
            present: Arc::new(crate::platform::user_present),
        };
        let folders = settings.clone();
        let files: FilesFactory = Arc::new(move || files::system_env(&folders.get().agent_folders));
        let runtime = Runtime::new(Arc::new(SystemHost), actionlog::ActionLog::new(db), files, hooks, cfg!(target_os = "windows"));
        AgentState { runtime, settings, overlay }
    }

    /// Shows Flow's cursor for an action that is not part of a plan (the `uia`
    /// layer). Esc capture for those is set by `uia` itself.
    pub fn show_visual(&self, visual: &AgentVisual) {
        self.overlay.apply(visual);
    }

    /// Flow's pointer companion is on screen (companion.rs): the overlay stays up for it between tasks.
    pub fn set_companion(&self, on: bool) {
        self.overlay.set_companion(on);
    }

    /// Makes the overlay and draws its page once, so Agent mode orders in a warm window (Step 4).
    pub fn prewarm_overlay(&self) {
        self.overlay.prewarm();
    }

    /// A pending order-out of the overlay comes due (`Overlay::order_out`).
    pub fn overlay_order_out(&self, generation: u64) {
        self.overlay.order_out(generation);
    }

    /// The overlay window is on screen now (`flowship --transition-test`).
    pub fn overlay_on_screen(&self) -> bool {
        self.overlay.on_screen()
    }

    /// Flow is working on a task, as the overlay and Esc see it (`flowship --transition-test`).
    pub fn overlay_working(&self) -> bool {
        self.overlay.is_working()
    }

    /// `flowship --transition-test`: Flow starts (true) or ends working on a pretend Watch task, the same way a
    /// real task's start and end reach the overlay (`Working`).
    pub fn test_work(&self, plan_id: &str, on: bool) {
        if on {
            self.overlay.begin_work(plan_id, Mode::Watch, false);
        } else {
            self.overlay.end_work(plan_id);
        }
    }

    /// A test draws on the overlay: it stays on screen until the test lets go.
    pub fn hold_overlay_for_test(&self, on: bool) {
        self.overlay.hold_for_test(on);
    }

    /// The overlay's page was loaded again: it gets the picture and the task it shows again.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn overlay_page_loaded(&self) {
        self.overlay.page_loaded();
    }

    /// The action log, shared with the `uia` layer.
    pub fn action_log(&self) -> ActionLog {
        self.runtime.action_log()
    }

    pub fn log_entries(&self) -> Vec<ActionLogEntry> {
        self.runtime.log_entries()
    }

    /// Only the stop flags of what `stop_active` stops, at once (`crate::emergency`).
    pub fn flag_active(&self) {
        self.runtime.flag(&going_ids());
    }

    /// Everything Flow shows on the overlay goes: the ring, its cursor, the banner (`crate::emergency`).
    pub fn take_down(&self) {
        self.overlay.take_down();
    }

    /// Stops the run on screen, if there is one, and every other run that is
    /// still going (Esc). Two runs can be going at once (a heard request and
    /// the person's own): Esc stops them all.
    pub fn stop_active(&self) -> bool {
        // Esc ends every Allow All in the approval queue too.
        if let Some(queue) = crate::approvals::existing() {
            queue.forget_all_scopes();
        }
        let mode = self.settings.get().agent_execution;
        let mut stopped = self.runtime.stop_active(mode);
        for id in going_ids() {
            stopped |= self.runtime.stop(&id, mode).is_ok();
        }
        stopped
    }
}

/// The runs going right now, by plan id: from Run or Approve to the moment
/// the run returns (done, failed, stopped, or waiting for an OK).
static GOING: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// One run in progress. Esc stays captured while any is held
/// (`escape::acting`), so the end of one run, or of a heard request's pause,
/// never turns Esc off for a run that is still going.
pub struct Going(String);

impl Going {
    pub fn start(plan_id: &str) -> Going {
        GOING.lock().unwrap_or_else(|p| p.into_inner()).push(plan_id.to_string());
        crate::escape::refresh();
        Going(plan_id.to_string())
    }
}

impl Drop for Going {
    fn drop(&mut self) {
        {
            let mut going = GOING.lock().unwrap_or_else(|p| p.into_inner());
            if let Some(at) = going.iter().position(|id| *id == self.0) {
                going.remove(at);
            }
        }
        crate::escape::refresh();
    }
}

/// A run is going right now.
pub fn run_going() -> bool {
    !GOING.lock().unwrap_or_else(|p| p.into_inner()).is_empty()
}

fn going_ids() -> Vec<String> {
    GOING.lock().unwrap_or_else(|p| p.into_inner()).clone()
}

/// What a screen task starts with: the run's own origin and policy, as the
/// runtime handed them down. Nothing here reads Settings, so a task that
/// comes from a heard request cannot pick up the person's own mode (L13 a).
fn task_start(request: TaskRequest) -> task::TaskStart {
    task::TaskStart { plan_id: request.plan_id, goal: request.goal, mode: request.mode, origin: request.origin, permission: request.policy.mode, rules: request.policy.rules, stop: request.stop }
}

/// Requests whose point is to put something in front of the person: the app Flow ends in stays in front.
const SHOW_WORDS: [&str; 10] = ["open", "show", "launch", "go to", "switch to", "bring up", "pull up", "take me", "navigate to", "start"];

/// After a Watch task: the pid of the app the person was in, to bring back to the front, or None. Flow moved focus
/// to act (another app is in front now, not FlowShip, and the person's app was not FlowShip either), and the
/// request was not to show the person something (then what Flow opened stays in front). Pure, so it is tested.
pub fn give_back_front(mode: Mode, before: Option<i32>, after: Option<i32>, goal: &str, own: i32) -> Option<i32> {
    let before = before?;
    if mode != Mode::Watch || before == own || after == Some(before) {
        return None;
    }
    let goal = goal.trim().to_lowercase();
    if SHOW_WORDS.iter().any(|w| goal.starts_with(w) || goal.contains(&format!(" and {w} "))) {
        return None;
    }
    Some(before)
}

/// Runs screen tasks under the policy of the run they belong to.
fn task_hook(app: AppHandle) -> TaskHook {
    Arc::new(move |request: TaskRequest| {
        let app = app.clone();
        Box::pin(async move {
            let plan_id = request.plan_id.clone();
            let start = task_start(request);
            // Which mode a task ran in, so a report can be diagnosed.
            log::info!("agent: screen task {} in {} mode", start.plan_id, mode_word(start.mode));
            // The app the person was in, so Flow can give it back when a Watch task ends.
            let (mode, goal) = (start.mode, start.goal.clone());
            let before = if mode == Mode::Watch { tauri::async_runtime::spawn_blocking(crate::platform::front_app).await.ok().flatten() } else { None };
            let (ok, text) = match task::run(app.clone(), start).await {
                Ok(text) => (true, text),
                Err(text) => (false, text),
            };
            if mode == Mode::Watch {
                let after = tauri::async_runtime::spawn_blocking(crate::platform::front_app).await.ok().flatten();
                if let Some(pid) = give_back_front(mode, before.as_ref().map(|b| b.1), after.as_ref().map(|a| a.1), &goal, std::process::id() as i32) {
                    let back = tauri::async_runtime::spawn_blocking(move || crate::platform::bring_back(pid)).await.unwrap_or(false);
                    log::info!("agent: the app you were in is in front again{}", if back { "" } else { " (it could not be brought back)" });
                }
            }
            // The screen task is over: Ghost mode keeps none of its fields (and the updater sees Flow free).
            if let Some(uia) = app.try_state::<crate::uia::UiaState>() {
                uia.uia().forget_run(&plan_id);
            }
            if let Err(e) = app.emit("agent-task", &task::TaskEvent::Done { plan_id, ok, text: text.clone() }) {
                log::warn!("agent task: could not send the end: {e}");
            }
            if ok { tools::StepOutcome::done(text) } else { tools::StepOutcome::failed(text) }
        })
    })
}

fn mode_word(mode: Mode) -> &'static str {
    match mode {
        Mode::Watch => "watch",
        Mode::Ghost => "ghost",
    }
}

/// The mode each run started in (a request may ask for Ghost or Watch), by plan id.
static RUN_MODES: std::sync::Mutex<Vec<(String, Mode)>> = std::sync::Mutex::new(Vec::new());

fn remember_run_mode(plan_id: &str, mode: Mode) {
    let mut modes = RUN_MODES.lock().unwrap_or_else(|p| p.into_inner());
    modes.retain(|(id, _)| id != plan_id);
    modes.push((plan_id.to_string(), mode));
    let extra = modes.len().saturating_sub(50);
    modes.drain(..extra);
}

/// The mode a run started in, if it started.
pub fn started_mode(plan_id: &str) -> Option<Mode> {
    RUN_MODES.lock().unwrap_or_else(|p| p.into_inner()).iter().rev().find(|(id, _)| id == plan_id).map(|(_, m)| *m)
}

/// The settings for continuing a run: its own mode, the permission rules as set now.
fn run_prefs(state: &AppState, plan_id: &str) -> RunPrefs {
    continue_prefs(prefs(state), plan_id)
}

/// `saved` (the settings now) with the mode the run started in, when it started.
fn continue_prefs(mut saved: RunPrefs, plan_id: &str) -> RunPrefs {
    if let Some(mode) = started_mode(plan_id) {
        saved.mode = mode;
    }
    saved
}

/// A run starts: the settings now, in the mode the request asked for
/// ("in ghost mode", the wake word), remembered for every later step.
fn begin_run(saved: RunPrefs, plan_id: &str, asked: Option<Mode>) -> RunPrefs {
    let mut prefs = saved;
    if let Some(mode) = asked {
        prefs.mode = mode;
    }
    remember_run_mode(plan_id, prefs.mode);
    prefs
}

/// The run never pauses for the user (Rogue): with Ghost, the indicator warns.
fn never_pauses(prefs: &RunPrefs) -> bool {
    prefs.policy.mode == flowship_core::permissions::PermissionMode::Rogue
}

/// Plans Flow is working on right now (a run, or a step the user allowed), for `busy`.
static WORKING: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// Flow works on a plan while this lives: the overlay shows it, and `busy` says so.
struct Working<'a> {
    plan_id: String,
    overlay: Option<&'a overlay::Overlay>,
}

impl<'a> Working<'a> {
    fn begin(plan_id: &str, prefs: &RunPrefs, overlay: Option<&'a overlay::Overlay>) -> Working<'a> {
        WORKING.lock().unwrap_or_else(|p| p.into_inner()).push(plan_id.to_string());
        if let Some(overlay) = overlay {
            overlay.begin_work(plan_id, prefs.mode, never_pauses(prefs));
        }
        Working { plan_id: plan_id.to_string(), overlay }
    }
}

impl Drop for Working<'_> {
    fn drop(&mut self) {
        let mut working = WORKING.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(i) = working.iter().position(|p| *p == self.plan_id) {
            working.remove(i);
        }
        drop(working);
        if let Some(overlay) = self.overlay {
            overlay.end_work(&self.plan_id);
        }
    }
}

/// What Flow is in the middle of, for the updater: an install it starts by
/// itself must not cut any of these off.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Work {
    /// A run is going: from Run or an allowed step to the moment it returns.
    pub run_going: bool,
    /// A request the always-on listener heard is in its pause, being planned, or running.
    pub heard: bool,
    /// A Ghost run holds an element of its own in some app (it types or presses keys there).
    pub ghost_holds: bool,
    /// Ghost mode waits for the person to leave an app.
    pub ghost_waits: bool,
    /// A question waits for the person in the approval queue.
    pub approval_waits: bool,
    /// Another agent's call through Flow MCP is in flight or its action is
    /// running. In Watch mode this is the only sign of it: no run is going
    /// and no element is held.
    pub mcp_works: bool,
}

impl Work {
    pub fn busy(self) -> bool {
        self.run_going || self.heard || self.ghost_holds || self.ghost_waits || self.approval_waits || self.mcp_works
    }
}

fn working() -> bool {
    !WORKING.lock().unwrap_or_else(|p| p.into_inner()).is_empty()
}

/// What Flow is in the middle of right now, read where each thing is kept.
fn work_now(app: &AppHandle) -> Work {
    let uia = app.try_state::<crate::uia::UiaState>().map(|u| u.uia());
    Work {
        run_going: run_going() || working(),
        heard: crate::wake::heard_busy(),
        ghost_holds: uia.as_ref().is_some_and(|u| u.holds_elements()),
        ghost_waits: uia.as_ref().is_some_and(|u| u.is_waiting()),
        approval_waits: crate::approvals::existing().is_some_and(crate::approvals::Approvals::is_waiting),
        mcp_works: app.try_state::<crate::mcp::McpState>().is_some_and(|m| m.working()),
    }
}

/// A Flow task runs, a heard request is in its pause, planning or run, a
/// Ghost run holds an element, something waits for the person, or another
/// agent's call is in flight.
pub fn busy(app: &AppHandle) -> bool {
    work_now(app).busy()
}

/// The updater's probe (`updater::set_flow_task_probe`, connected in
/// `lib.rs`): always an answer, so an install the updater starts by itself
/// goes ahead when Flow is free and waits while it is not.
pub fn flow_task(app: &AppHandle) -> Option<bool> {
    Some(busy(app))
}

#[cfg(test)]
fn busy_now(ghost_waits: bool, queue: Option<&crate::approvals::Approvals>) -> bool {
    Work { run_going: working(), ghost_waits, approval_waits: queue.is_some_and(crate::approvals::Approvals::is_waiting), ..Work::default() }.busy()
}

/// Watch or Ghost, and the permission mode with its custom rules, as set now.
/// This is the only place Agent reads the permission mode from Settings. It
/// is the person's own choice: the runtime caps it for a plan that came from
/// a heard request (`Policy::for_origin`) before anything runs.
fn prefs(state: &AppState) -> RunPrefs {
    let s = state.settings.get();
    RunPrefs { mode: s.agent_execution, policy: Policy { mode: s.agent_permission.core(), rules: s.agent_custom_rules.core() } }
}

#[tauri::command]
pub async fn agent_plan(app: AppHandle, request: String) -> Result<AgentPlan, String> {
    plan_request(&app, request, None, Origin::Person).await
}

/// What a request is a lesson about: "teach me ..." opens one, and while the lesson window has the keyboard
/// anything else the person says to Flow is a question about it. Never for a request the listener heard: that one
/// may not bring a window forward (L13).
fn lesson_topic(app: &AppHandle, request: &str, origin: Origin) -> Option<String> {
    if origin.heard() {
        return None;
    }
    flowship_core::lesson::topic(request).or_else(|| crate::lesson::in_front(app).then(String::new))
}

/// Plans a request, from the Ask box or from the wake word (D85). `context`
/// goes to a screen task with the request (what the user had just dictated,
/// for "send this email"), never into the plan the user sees. `origin` says
/// where the request came from; the plan keeps it, and with it the limits of
/// a request the always-on listener heard (L13).
pub async fn plan_request(app: &AppHandle, request: String, context: Option<String>, origin: Origin) -> Result<AgentPlan, String> {
    crate::restricted::check()?;
    // The emergency stop drops the planning where it is, its connection included.
    crate::emergency::unless_stopped(crate::emergency::Kind::Work, make_plan(app, request, context, origin)).await.unwrap_or_else(|| Err("Stopped.".into()))
}

async fn make_plan(app: &AppHandle, request: String, context: Option<String>, origin: Origin) -> Result<AgentPlan, String> {
    let state = app.state::<AppState>();
    let agent = app.state::<AgentState>();
    let request = request.trim().to_string();
    if request.is_empty() {
        return Err("Type or say what you want done first.".into());
    }
    if request.chars().count() > 2000 {
        return Err("That request is very long.".into());
    }
    let windows = cfg!(target_os = "windows");
    // "Every weekday at 9 ...": saved for later, never done now (docs/schedule.md). Only the person's own words schedule.
    if !origin.heard()
        && context.is_none()
        && let Some(scheduled) = crate::schedule::from_words(app, &request).await
    {
        let built = plan::said_plan(&request, &scheduled?, new_id(), now_iso());
        return Ok(agent.runtime.insert_from(built, Vars::new(), &prefs(&state).policy, origin));
    }
    // A lesson: decided from the words alone, so its window opens at once (docs/lessons.md).
    if state.settings.get().abilities.lessons
        && let Some(topic) = lesson_topic(app, &request, origin)
    {
        log::info!("agent: a lesson");
        return Ok(agent.runtime.insert_from(plan::lesson_plan(&request, &topic, new_id(), now_iso()), Vars::new(), &prefs(&state).policy, origin));
    }
    // What this Mac knows about the names in the request (D83): "DeltaMath" is
    // a site the user visits in Safari, "Ashlee" one of their contacts. The
    // person's own requests also teach Flow which names they use; a request
    // the listener heard is only looked up, never learned from.
    let mentioned = if origin.heard() { state.knowledge.mentions(&request) } else { state.knowledge.learn_request(&request) };
    if !mentioned.is_empty() {
        log::info!("agent: the request names {} thing(s) this Mac knows", mentioned.len());
    }
    // Obvious mode: every part of the request is plain and harmless, so its recipes are the plan and no model is asked.
    if let Some(quicks) = obvious::whole(app, &request).await
        && let Some(built) = plan::obvious_plan(&request, &quicks, windows, new_id(), now_iso())
    {
        log::info!("agent: an obvious request ({} step(s)), planned from its recipe with no model", quicks.len());
        return Ok(agent.runtime.insert_from(built, Vars::new(), &prefs(&state).policy, origin));
    }
    if let Some(built) = plan::known_plan(&request, &mentioned, windows, new_id(), now_iso()) {
        log::info!("agent: opening something this Mac knows, with a built-in plan");
        return Ok(agent.runtime.insert_from(built, Vars::new(), &prefs(&state).policy, origin));
    }
    let approved_folders = state.settings.get().agent_folders;
    // For Flow's on-device planner: these lines never leave this device (idea 14).
    let known_lines: Vec<String> = crate::disclosure::local_lines(&mentioned);
    let ctx = tauri::async_runtime::spawn_blocking(move || {
        // FlowShip itself is usually in front while the user types; that is not useful context.
        let front = Some(crate::platform::frontmost_app()).filter(|a| !a.name.is_empty() && a.name != crate::brand::app_name());
        plan::Context { default_browser: crate::platform::default_browser(), frontmost_app: front, approved_folders, windows, known: known_lines }
    })
    .await
    .unwrap_or_else(|_| plan::Context { windows, ..plan::Context::default() });

    // Smart Detection (D81): Flow decides what a request needs, so the user never
    // has to say which model or key to use. Agent may always use the keys saved
    // in FlowShip (user instruction): work inside apps and pages goes to a screen
    // task on a saved key (Anthropic first, D79); what Flow's own tools can do
    // stays on this Mac (D80); when neither can, Flow says what would let it.
    let keys = state.db.keys_list().unwrap_or_default();
    let premium = crate::account::premium_access(app);
    let screen = if windows { Err("Screen tasks are not on Windows yet.".to_string()) } else { crate::code::choose_for_flow(&keys, premium.as_ref()) };
    let policy = prefs(&state).policy;
    // What the user dictated before the wake word, and where, goes to a cloud
    // screen task only after they say yes (idea 14).
    let context = match (&context, &screen) {
        (Some(c), Ok(choice)) => {
            let model = format!("{} on {}", choice.model, choice.name);
            crate::disclosure::context_for(app, c, &crate::disclosure::Target { base_url: &choice.base_url, model: &model, scope: &request, origin }).await
        }
        _ => context,
    };
    let goal = match &context {
        Some(context) => format!("{request}\n\n{context}"),
        None => request.clone(),
    };
    let screen_plan = |choice: &crate::code::Choice| plan::screen_task_plan(&request, &goal, &plan::screen_model_label(&choice.provider, &choice.name, &choice.model), new_id(), now_iso());
    let fit = if windows { plan::Fit::Local } else { plan::fit(&request, &mentioned) };
    // Agent speed: with a saved key, a request goes straight into the screen loop, which plans in its
    // own first turn; no separate planning call (and its disclosure question) comes first.
    if let Ok(choice) = &screen
        && !windows
        && fit == plan::Fit::Local
        && plan::straight_to_screen(fit, &request, &mentioned, true)
    {
        log::info!("agent: smart detection: straight to a screen task, planned inline (no separate planning call)");
        return Ok(agent.runtime.insert_from(screen_plan(choice), Vars::new(), &policy, origin));
    }
    if fit == plan::Fit::Screen || (fit == plan::Fit::ScreenIfKey && screen.is_ok()) {
        let built = match &screen {
            Ok(choice) => screen_plan(choice),
            Err(why) => plan::needs_key_plan(&request, &too_big(keys.is_empty(), why), new_id(), now_iso()),
        };
        log::info!("agent: smart detection: work on screen ({})", if screen.is_ok() { "a saved key" } else { "no usable key; told the user" });
        return Ok(agent.runtime.insert_from(built, Vars::new(), &policy, origin));
    }

    let params = plan::engine_params(&request, &ctx);
    // Flow's own on-device model plans first, so what its tools can do stays on this Mac (D80).
    let models = state.paths.models();
    let engine = if crate::llm::ready(&models) {
        crate::llm::request(&models, "llm.plan", params.clone(), Duration::from_secs(25)).await.map_err(|e| e.split(':').next().unwrap_or("failed").to_string())
    } else {
        Err("unavailable".to_string())
    };
    if let Err(code) = &engine {
        log::info!("agent: the on-device model did not plan ({code})");
    }
    let planned_here = engine.as_ref().ok().and_then(|v| plan::read_engine_answer(v).ok()).is_some_and(|a| !a.steps.is_empty());
    // A saved key plans with Flow's tools what the on-device model could not.
    let mut remote = None;
    // Why planning with the key failed, shown to the user, not only logged (idea 5).
    let mut remote_failed: Option<String> = None;
    if !planned_here && (!keys.is_empty() || premium.is_some()) {
        // What Flow knows goes to a cloud planner only if the user says yes (idea 14).
        let (base_url, model) =
            crate::code::choose_for_flow(&keys, premium.as_ref()).map(|c| (c.base_url, format!("{} on {}", c.model, c.name))).unwrap_or_else(|_| (String::new(), "your AI provider".into()));
        let folders = state.settings.get().agent_folders;
        let target = crate::disclosure::Target { base_url: &base_url, model: &model, scope: &request, origin };
        let remote_params = crate::disclosure::for_remote(app, &params, &mentioned, &folders, &target).await;
        match crate::code::plan_remotely(app, &keys, &remote_params).await {
            Ok(Some((answer, model))) => match plan::build_remote(&request, &answer, &model, windows, new_id(), now_iso()) {
                Ok(built) if !built.plan.steps.is_empty() => remote = Some(built),
                Ok(_) => log::info!("agent: the remote model found no steps for Flow's tools"),
                Err(e) => {
                    log::info!("{}", plan::reason_line(origin, "the remote plan could not be used:", &e));
                    remote_failed = Some(e);
                }
            },
            Ok(None) => {}
            Err(e) => {
                log::info!("{}", plan::reason_line(origin, "the remote model did not plan:", &e));
                remote_failed = Some(e);
            }
        }
    }
    let noted = |mut built: plan::BuiltPlan| {
        if let Some(why) = &remote_failed {
            plan::note_remote_failure(&mut built, why);
        }
        built
    };
    let built = match remote {
        Some(built) => Ok(built),
        None => plan::build_plan_from(origin, &request, engine, windows, new_id(), now_iso()),
    };
    // Flow's tools cannot do it: a screen task on a saved key can, or Flow says what would let it.
    let built = match built {
        Ok(built) if !built.plan.steps.is_empty() => built,
        other => {
            if let Ok(choice) = &screen {
                log::info!("agent: smart detection: Flow's tools cannot do this; working on screen instead");
                return Ok(agent.runtime.insert_from(noted(screen_plan(choice)), Vars::new(), &policy, origin));
            }
            let hint = if windows { String::new() } else { too_big(keys.is_empty(), screen.as_ref().err().map(String::as_str).unwrap_or_default()) };
            match other {
                Ok(mut built) => {
                    if !hint.is_empty() {
                        built.plan.summary = hint.clone();
                        built.plan.reply = Some(hint);
                    }
                    built
                }
                Err(e) => return Err(plan::with_remote_failure(&if hint.is_empty() { e } else { hint }, remote_failed.as_deref())),
            }
        }
    };
    let built = noted(built);

    let mut vars = Vars::new();
    if let Some(b) = &ctx.default_browser {
        vars.insert("default_browser".into(), b.name.clone());
        vars.insert("default_browser.id".into(), b.id.clone());
    }
    if let Some(a) = &ctx.frontmost_app {
        vars.insert("frontmost_app".into(), a.name.clone());
        vars.insert("frontmost_app.id".into(), a.id.clone());
    }
    Ok(agent.runtime.insert_from(built, vars, &prefs(&state).policy, origin))
}

/// Stores the plan for obvious parts of a request that were said in a row
/// (Obvious mode). No model is asked and nothing leaves the computer here.
/// The plan keeps its origin like any other, so a heard one runs in Auto
/// mode at most and its questions offer Allow and Deny only.
pub fn quick_plan(app: &AppHandle, text: &str, quicks: &[flowship_core::obvious::Quick], origin: Origin) -> Result<AgentPlan, String> {
    crate::restricted::check()?;
    let state = app.state::<AppState>();
    let agent = app.state::<AgentState>();
    let built = plan::obvious_plan(text, quicks, cfg!(target_os = "windows"), new_id(), now_iso()).ok_or_else(|| format!("{} cannot do that here.", crate::brand::assistant_name()))?;
    Ok(agent.runtime.insert_from(built, Vars::new(), &prefs(&state).policy, origin))
}

/// What Flow says when a request is more than its on-device model can do and
/// no saved key can take it (Smart Detection, D81).
fn too_big(no_keys: bool, why: &str) -> String {
    let lead = "This one means working inside your apps, which is more than Flow's on-device model can do well.";
    if no_keys { format!("{lead} Add an API key in Code, Key and folder (Anthropic works best), and Flow will use it for tasks like this on its own.") } else { format!("{lead} {why}") }
}

/// Runs one waiting step, once; the next step that pauses asks again.
#[tauri::command(rename_all = "camelCase")]
pub async fn agent_approve(app: AppHandle, state: State<'_, AppState>, agent: State<'_, AgentState>, plan_id: String, step_id: String) -> Result<PlanStep, String> {
    crate::restricted::check()?;
    if crate::mcp::is_approval(&plan_id) {
        return answer_mcp(&app, &plan_id, &step_id, true);
    }
    unqueue_step(&app, &plan_id, &step_id);
    // The run's own mode ("in ghost mode"), not the setting at this moment.
    approve_in_run(&agent.runtime, Some(&agent.overlay), prefs(&state), &plan_id, &step_id).await
}

/// Runs a step the user allowed (on the Agent screen or in the queue) once,
/// in the mode its run started in. The runtime caps the policy of a heard
/// plan at Auto here too.
async fn approve_in_run(runtime: &Runtime, overlay: Option<&overlay::Overlay>, saved: RunPrefs, plan_id: &str, step_id: &str) -> Result<PlanStep, String> {
    let prefs = continue_prefs(saved, plan_id);
    let _going = Going::start(plan_id);
    let _working = Working::begin(plan_id, &prefs, overlay);
    runtime.approve(plan_id, step_id, &prefs).await
}

/// Skips a step the user said no to, in the mode its run started in.
async fn deny_in_run(runtime: &Runtime, saved: RunPrefs, plan_id: &str, step_id: &str) -> Result<PlanStep, String> {
    runtime.deny(plan_id, step_id, continue_prefs(saved, plan_id).mode).await
}

#[tauri::command(rename_all = "camelCase")]
pub async fn agent_deny(app: AppHandle, state: State<'_, AppState>, agent: State<'_, AgentState>, plan_id: String, step_id: String) -> Result<PlanStep, String> {
    if crate::mcp::is_approval(&plan_id) {
        return answer_mcp(&app, &plan_id, &step_id, false);
    }
    unqueue_step(&app, &plan_id, &step_id);
    deny_in_run(&agent.runtime, prefs(&state), &plan_id, &step_id).await
}

/// Another agent's action waiting for the user's OK is shown as a one-step
/// plan; the answer goes back to the Flow MCP call that asked.
fn answer_mcp(app: &AppHandle, plan_id: &str, step_id: &str, allow: bool) -> Result<PlanStep, String> {
    let (title, tool) = crate::mcp::answer(app, plan_id, allow)?;
    Ok(PlanStep {
        id: step_id.to_string(),
        title,
        detail: None,
        tool,
        risk: "change".into(),
        needs_approval: true,
        status: if allow { types::StepStatus::Running } else { types::StepStatus::Skipped },
        result: (!allow).then(|| "You said no.".to_string()),
        verdict: Some(types::VerdictKind::Pause),
        reason: None,
        args: None,
    })
}

/// What Flow MCP's `open` opens.
pub enum OpenTarget<'a> {
    App(&'a str),
    Url(&'a str),
    Settings(&'a str),
}

/// Opens an app, a web address, or a settings page the way Agent's own open
/// tools do (`open -g` in the background for Ghost). For Flow MCP.
pub fn open_for_mcp(target: OpenTarget, background: bool) -> Result<String, String> {
    use tools::{Host, OpenKind, ghost_open_refusal};
    let host = SystemHost;
    let windows = cfg!(target_os = "windows");
    match target {
        OpenTarget::App(name) => {
            // Ghost on Windows: refused, since the app may come forward (builder-windows).
            ghost_open_refusal(windows, background, OpenKind::App).map_or(Ok(()), Err)?;
            host.open_app(name, background).map(|()| format!("Opened {name}."))
        }
        OpenTarget::Url(raw) => {
            let url = tools::checked_url(raw)?;
            // Ghost on Windows: a page would come over the person's work (builder-windows).
            ghost_open_refusal(windows, background, OpenKind::Page).map_or(Ok(()), Err)?;
            host.open_url(&url, None, background).map(|()| format!("Opened {url}."))
        }
        OpenTarget::Settings(page) => {
            let target = tools::settings_target(page, windows);
            ghost_open_refusal(windows, background, OpenKind::Settings).map_or(Ok(()), Err)?;
            host.open_settings(&target, background).map(|()| format!("Opened the {page} settings."))
        }
    }
}

#[tauri::command(rename_all = "camelCase")]
pub async fn agent_run(app: AppHandle, plan_id: String) -> Result<AgentPlan, String> {
    run_plan(&app, &plan_id, None).await
}

/// Watch or Ghost for a run: the mode the request said ("in ghost mode",
/// D85) when its origin lets words choose, else the one in Settings. Words
/// the always-on listener heard never choose (L13 b).
fn run_mode(origin: Origin, said: Option<Mode>, set: Mode) -> Mode {
    said.filter(|_| origin.takes_mode_from_words()).unwrap_or(set)
}

/// Runs a plan in the mode set in Settings, or in the mode the request said
/// ("in ghost mode", D85). The plan's origin decides the rest: the runtime
/// caps the permission policy of a heard plan at Auto, here and for every
/// step, screen task and Buddy the run leads to.
pub async fn run_plan(app: &AppHandle, plan_id: &str, mode: Option<Mode>) -> Result<AgentPlan, String> {
    crate::restricted::check()?;
    let state = app.state::<AppState>();
    let agent = app.state::<AgentState>();
    let saved = prefs(&state);
    // Words the always-on listener heard never choose the mode (L13 b); the
    // mode the run starts in is remembered for every later step of it.
    let mode_now = run_mode(agent.runtime.origin(plan_id).unwrap_or_default(), mode, saved.mode);
    let asked = mode.is_some() && mode_now != saved.mode;
    let prefs = begin_run(saved, plan_id, Some(mode_now));
    // A lesson opens in its own window: no overlay, no cursor, nothing said in the notch.
    if let Some((request, topic)) = agent.runtime.lesson(plan_id).await {
        let opened = if topic.is_empty() { crate::lesson::ask(app, &request, None) } else { crate::lesson::start(app, &topic) };
        return agent.runtime.settle_lesson(plan_id, opened).await;
    }
    // Which mode a run used, so a report can be diagnosed.
    log::info!("agent: running {plan_id} in {} mode{}", mode_word(prefs.mode), if asked { " (asked for in the request)" } else { "" });
    let _going = Going::start(plan_id);
    // The permissions are watched while a run goes (restricted.rs).
    crate::restricted::look_now();
    // The screen ring stays up from the first step to the last (overlay.rs);
    // with Ghost and Rogue the indicator shows the warning as the run starts.
    let _working = Working::begin(plan_id, &prefs, Some(&agent.overlay));
    agent.runtime.run(plan_id, &prefs).await
}

/// Continue after the Kill Switch (kill.rs): a new screen task with the same
/// request and what Flow had done as context, run the way a typed request
/// runs (it shows in the notch). It reads the screen fresh; nothing of the old
/// task is replayed. No planning call: the request went to a screen task before.
pub async fn continue_task(app: &AppHandle, request: String, context: String) -> Result<AgentPlan, String> {
    crate::restricted::check()?;
    let state = app.state::<AppState>();
    let agent = app.state::<AgentState>();
    let keys = state.db.keys_list().unwrap_or_default();
    let premium = crate::account::premium_access(app);
    let choice = crate::code::choose_for_flow(&keys, premium.as_ref()).map_err(|e| format!("Screen tasks run on a saved API key. {e}"))?;
    let goal = format!("{request}\n\n{context}");
    let built = plan::screen_task_plan(&request, &goal, &plan::screen_model_label(&choice.provider, &choice.name, &choice.model), new_id(), now_iso());
    let (origin, policy) = (Origin::Person, prefs(&state).policy);
    let plan = agent.runtime.insert_from(built, Vars::new(), &policy, origin);
    mark_wake(&plan.id);
    let _ = app.emit("agent-wake", serde_json::json!({ "plan": plan, "running": true }));
    run_plan(app, &plan.id, None).await
}

/// Plans started by the wake word (D85). A step that needs the user's OK
/// waits in the approval queue like any other (idea 4); the main window comes
/// up only when Flow cannot do the request at all.
static WAKE_PLANS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// Stops a plan the way Stop does: after its current step, and Flow stops
/// talking. For a heard request that is stopped or whose person left.
pub fn stop_plan(app: &AppHandle, plan_id: &str) {
    crate::voice::stop(app);
    let (Some(state), Some(agent)) = (app.try_state::<AppState>(), app.try_state::<AgentState>()) else { return };
    // In the mode the run started in, as Stop on the Agent screen does.
    let _ = agent.runtime.stop(plan_id, run_prefs(&state, plan_id).mode);
    // Nothing of a stopped request waits in the approval queue.
    crate::approvals::forget_scope(app, &format!("task:{plan_id}"));
}

/// The plan only says what was settled (a session saved for later).
pub fn is_said(plan: &AgentPlan) -> bool {
    plan::is_said(plan)
}

pub fn mark_wake(plan_id: &str) {
    if let Ok(mut plans) = WAKE_PLANS.lock() {
        plans.push(plan_id.to_string());
        let extra = plans.len().saturating_sub(20);
        plans.drain(..extra);
    }
}

#[allow(dead_code)]
pub fn is_wake(plan_id: &str) -> bool {
    WAKE_PLANS.lock().is_ok_and(|plans| plans.iter().any(|p| p == plan_id))
}

/// Brings up the Agent screen for a wake-word request Flow cannot do (no
/// steps, or a key is missing). Never for an approval: those wait in the queue.
pub fn show_wake_plan(app: &AppHandle) {
    crate::ui::show_main(app);
    let _ = app.emit("navigate", serde_json::json!({ "route": "/agent" }));
}

/// Where the overlay banner's buttons are on screen, so they take clicks.
#[tauri::command]
pub fn agent_overlay_hits(agent: State<'_, AgentState>, rects: Vec<Rect>) {
    agent.overlay.set_hits(rects);
}

/// The main display's notch, so the screen ring can go around it.
#[tauri::command]
pub async fn agent_overlay_notch() -> Option<crate::platform::Notch> {
    tauri::async_runtime::spawn_blocking(crate::platform::main_screen_notch).await.ok().flatten()
}

/// "Tell Flow" on the overlay: brings up the Agent screen with the note box
/// ready. Flow holds its next action until the note comes, or the user goes
/// back to their work without one (D89).
#[tauri::command]
pub fn agent_open_note(app: AppHandle) {
    if let Some(plan) = app.state::<TaskNotes>().start_writing() {
        log::info!("agent: Tell Flow; holding {plan} for a note");
    }
    crate::ui::show_main(&app);
    let _ = app.emit("navigate", serde_json::json!({ "route": "/agent" }));
    let _ = app.emit("agent-note-open", serde_json::json!({}));
}

/// Tell Flow on screen: opens a note box (in the notch's panel on a Mac,
/// `notch.rs`; in the overlay's banner elsewhere) and gives it the keyboard,
/// without bringing FlowShip forward, so the app Flow works in stays in front
/// and the task is not interrupted. Flow holds its next action until the note
/// comes or the box closes. Returns false where that window cannot take
/// typing; the page then uses `agent_open_note`.
#[tauri::command]
pub fn agent_note_begin(app: AppHandle) -> Result<bool, String> {
    let Some(window) = crate::notch::typing_window(&app) else { return Ok(false) };
    // The notch's panel closed before the click's request came (a click away): nothing to hold.
    if !crate::notch::may_type(&app, &window) {
        return Ok(false);
    }
    let notes = app.state::<TaskNotes>();
    let Some(plan) = notes.start_writing_inline() else { return Err("Flow is not working on a task right now.".into()) };
    match crate::platform::set_overlay_typing(&window, true) {
        Ok(true) => {
            crate::escape::set_note(true);
            if !crate::notch::typing_on(&app, &window, crate::notch::Field::Note) {
                // The panel closed while it took the keyboard: Flow goes on, nothing is held.
                close_note(&app);
                return Ok(false);
            }
            log::info!("agent: Tell Flow on the overlay; holding {plan} for a note");
            Ok(true)
        }
        Ok(false) => {
            notes.cancel_inline();
            Ok(false)
        }
        Err(e) => {
            notes.cancel_inline();
            log::warn!("agent: the overlay could not take typing: {e}");
            Ok(false)
        }
    }
}

/// The overlay's note box closed (sent, cancelled, or Esc): `why`, for the notch's log.
#[tauri::command]
pub fn agent_note_end(app: AppHandle, why: Option<String>) {
    close_note_why(&app, why.as_deref().unwrap_or("closed"));
}

/// Closes the overlay's note box: the keyboard goes back to the app in front
/// and Flow goes on. Also for Esc while the box is open, and when Flow stops
/// waiting for the note.
pub fn close_note(app: &AppHandle) {
    close_note_why(app, "closed");
}

/// `close_note`, saying why the note box let go of the keyboard (the notch logs it once).
pub fn close_note_why(app: &AppHandle, why: &str) {
    crate::escape::set_note(false);
    // Let go before the hand-back, so the panel resigning key is not taken for the person leaving.
    crate::notch::typing_off(app, why);
    app.state::<TaskNotes>().cancel_inline();
    if let Some(window) = crate::notch::typing_window(app)
        && let Err(e) = crate::platform::give_back_overlay_typing(&window)
    {
        log::warn!("agent: could not give the keyboard back: {e}");
    }
    let _ = app.emit("agent-note-close", serde_json::json!({}));
}

/// Stops a plan after its current step; the rest are skipped and logged.
#[tauri::command(rename_all = "camelCase")]
pub async fn agent_stop(app: AppHandle, state: State<'_, AppState>, agent: State<'_, AgentState>, plan_id: String) -> Result<(), String> {
    // Flow stops talking at once, too.
    crate::voice::stop(&app);
    let stopped = agent.runtime.stop(&plan_id, run_prefs(&state, &plan_id).mode);
    // Nothing of a stopped task waits in the approval queue, and its Allow All ends.
    crate::approvals::forget_scope(&app, &format!("task:{plan_id}"));
    stopped
}

#[tauri::command]
pub async fn agent_log(agent: State<'_, AgentState>) -> Result<Vec<ActionLogEntry>, String> {
    Ok(agent.runtime.log_entries())
}

#[tauri::command(rename_all = "camelCase")]
pub async fn agent_undo(agent: State<'_, AgentState>, entry_id: String) -> Result<ActionLogEntry, String> {
    agent.runtime.undo(&entry_id).await
}

/* ------------------------------------------------------ approval queue */

/// Plan steps already in the approval queue, as "plan:step".
static QUEUED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// Puts each step that waits for the user's OK in the approval queue once,
/// and takes a step out when it stopped waiting (answered on the Agent
/// screen, stopped, skipped).
fn queue_waiting_steps(app: &AppHandle, plan: &AgentPlan) {
    if crate::mcp::is_approval(&plan.id) {
        return;
    }
    let mut queued = QUEUED.lock().unwrap_or_else(|p| p.into_inner());
    for step in &plan.steps {
        let id = crate::approvals::plan_step_id(&plan.id, &step.id);
        let waiting = step.status == types::StepStatus::WaitingApproval;
        let known = queued.iter().any(|q| q == &id);
        if waiting && !known {
            queued.push(id);
            // The plan's origin goes with the question: a heard plan's step offers Allow and Deny only.
            let origin = app.try_state::<AgentState>().and_then(|agent| agent.runtime.origin(&plan.id)).unwrap_or_default();
            let request = crate::approvals::plan_step_request(&plan.id, origin, step);
            let (app, plan_id, step_id) = (app.clone(), plan.id.clone(), step.id.clone());
            tauri::async_runtime::spawn(async move {
                let outcome = crate::approvals::ask(&app, request, crate::approvals::TASK_WAIT).await;
                // Answered on the Agent screen, or stopped: that answer stands.
                if take_queued(&crate::approvals::plan_step_id(&plan_id, &step_id)) {
                    answer_step(&app, &plan_id, &step_id, outcome.allowed()).await;
                }
            });
        } else if !waiting && known {
            queued.retain(|q| q != &id);
            let app = app.clone();
            // Not under the lock: withdrawing wakes the asker, which takes it.
            tauri::async_runtime::spawn(async move { crate::approvals::withdraw(&app, &id) });
        }
    }
    let extra = queued.len().saturating_sub(200);
    queued.drain(..extra);
}

/// Takes a step off the queued list; true when it was there.
fn take_queued(id: &str) -> bool {
    let mut queued = QUEUED.lock().unwrap_or_else(|p| p.into_inner());
    let before = queued.len();
    queued.retain(|q| q != id);
    queued.len() != before
}

/// The user answered a step on the Agent screen: its card leaves the queue
/// and the queue does not answer it again.
fn unqueue_step(app: &AppHandle, plan_id: &str, step_id: &str) {
    let id = crate::approvals::plan_step_id(plan_id, step_id);
    if take_queued(&id) {
        crate::approvals::withdraw(app, &id);
    }
}

/// The queue's answer to a plan step: runs it once and carries on, or skips
/// it. A step answered on the Agent screen first is no longer waiting, and
/// this does nothing.
async fn answer_step(app: &AppHandle, plan_id: &str, step_id: &str, allow: bool) {
    let state = app.state::<AppState>();
    let agent = app.state::<AgentState>();
    // The run's own mode, as on every path that continues a run.
    let done = if allow { approve_in_run(&agent.runtime, Some(&agent.overlay), prefs(&state), plan_id, step_id).await } else { deny_in_run(&agent.runtime, prefs(&state), plan_id, step_id).await };
    if let Err(e) = done {
        log::debug!("agent: the queue's answer came after another ({e})");
    }
}

/// "Use it now" on the Ghost indicator: Flow may use the app it waits for,
/// although the user is in it (idea 3).
#[tauri::command(rename_all = "camelCase")]
pub fn ghost_use_app_now(uia: State<'_, crate::uia::UiaState>, plan_id: Option<String>) -> bool {
    // Only the run that waits: another run or another agent still waits for the user.
    let granted = uia.uia().use_app_now(plan_id.as_deref().unwrap_or_default());
    log::info!("agent: use the app now for {} ({})", plan_id.as_deref().unwrap_or("Flow"), if granted { "granted" } else { "nothing was waiting" });
    granted
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::approvals::{Approvals, Card, Shell};
    use flowship_core::approvals::Choice;
    use flowship_core::permissions::{CustomRules, PermissionMode};
    use runtime::tests::{harness, plan_with};
    use serde_json::json;
    use std::sync::Mutex;

    /// Tests that start work (and so change `busy`) take turns.
    static SERIAL: Mutex<()> = Mutex::new(());

    fn serial() -> std::sync::MutexGuard<'static, ()> {
        SERIAL.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn saved(mode: Mode, permission: PermissionMode) -> RunPrefs {
        RunPrefs { mode, policy: Policy { mode: permission, rules: CustomRules::default() } }
    }

    struct NoWindow;

    impl Shell for NoWindow {
        fn changed(&self, _cards: &[Card]) {}
    }

    /// Runs a test body on its own runtime; it fails instead of hanging after 20 seconds.
    fn run<F: std::future::Future<Output = ()>>(body: F) {
        let rt = tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap();
        rt.block_on(async { tokio::time::timeout(Duration::from_secs(20), body).await.expect("the test finished in time") });
    }

    #[test]
    fn ghost_run_approve_and_deny_keep_the_runs_own_mode() {
        let _serial = serial();
        let h = harness();
        run(async {
            let answer = json!({"summary": "Docs and Notes", "steps": [
                {"title": "Open the docs", "tool": "open.url", "args": {"url": "https://example.com/docs"}},
                {"title": "Open Notes", "tool": "open.app", "args": {"name": "Notes"}}
            ]});
            let p = plan_with(&h, "open the docs and notes", Ok(answer), &saved(Mode::Watch, PermissionMode::Manual).policy);
            // The request asked for Ghost; Watch is saved, and stays saved.
            let prefs = begin_run(saved(Mode::Watch, PermissionMode::Manual), &p.id, Some(Mode::Ghost));
            let ran = h.rt.run(&p.id, &prefs).await.unwrap();
            assert_eq!(ran.steps[0].status, StepStatus::WaitingApproval, "Manual asks first");
            // Allow (the Agent screen's agent_approve, or the queue's answer_step) while Watch is saved.
            let step = approve_in_run(&h.rt, None, saved(Mode::Watch, PermissionMode::Manual), &p.id, "s1").await.unwrap();
            assert_eq!(step.status, StepStatus::Done);
            assert_eq!(h.host.opened(), vec!["https://example.com/docs [background]".to_string()], "opened in the background, as Ghost does");
            // Deny the next step while Watch is saved: the run ends in Ghost too.
            let skipped = deny_in_run(&h.rt, saved(Mode::Watch, PermissionMode::Manual), &p.id, "s2").await.unwrap();
            assert_eq!(skipped.status, StepStatus::Skipped);
            assert_eq!(h.host.opened().len(), 1, "nothing else opened");
        });
        let visuals = h.visuals.lock().unwrap().clone();
        assert!(!visuals.is_empty());
        assert!(visuals.iter().all(|v| v.mode == Mode::Ghost), "every visual of the run is Ghost's, the deny's end included");
        assert!(!busy_now(false, None), "the work ended");
    }

    #[test]
    fn ghost_run_asked_by_voice_with_rogue_saved_shows_the_warning() {
        // The wake word asked for Ghost ("in ghost mode"); Watch and Rogue are saved.
        let prefs = begin_run(saved(Mode::Watch, PermissionMode::Rogue), "wake-rogue", Some(Mode::Ghost));
        assert_eq!(started_mode("wake-rogue"), Some(Mode::Ghost));
        // What run_plan sends the indicator (agent-working) as the run starts.
        let working = serde_json::to_value(overlay::AgentWorking::start("wake-rogue", prefs.mode, never_pauses(&prefs))).unwrap();
        assert_eq!((working["active"].clone(), working["mode"].clone(), working["rogue"].clone()), (json!(true), json!("ghost"), json!(true)));
        // Not Rogue: no warning.
        let prefs = begin_run(saved(Mode::Ghost, PermissionMode::Auto), "wake-auto", None);
        let working = serde_json::to_value(overlay::AgentWorking::start("wake-auto", prefs.mode, never_pauses(&prefs))).unwrap();
        assert_eq!(working["mode"], "ghost");
        assert!(working.get("rogue").is_none());
        // Rogue saved, Watch asked for: the run is Watch, so the page shows no Ghost warning.
        let prefs = begin_run(saved(Mode::Ghost, PermissionMode::Rogue), "wake-watch", Some(Mode::Watch));
        assert_eq!(serde_json::to_value(overlay::AgentWorking::start("wake-watch", prefs.mode, never_pauses(&prefs))).unwrap()["mode"], "watch");
    }

    #[test]
    fn ghost_run_update_probe_says_busy_in_each_state_and_free_otherwise() {
        let _serial = serial();
        // Free: nothing of Flow's is going.
        assert!(!Work::default().busy());
        // Busy in each state by itself.
        let states = [
            ("a run is going", Work { run_going: true, ..Work::default() }),
            ("a heard request is in its pause, planning or run", Work { heard: true, ..Work::default() }),
            ("a Ghost run holds an element", Work { ghost_holds: true, ..Work::default() }),
            ("Ghost mode waits for the person", Work { ghost_waits: true, ..Work::default() }),
            ("a question waits for the person", Work { approval_waits: true, ..Work::default() }),
            ("another agent's call is in flight or its action runs (Watch mode too)", Work { mcp_works: true, ..Work::default() }),
        ];
        for (state, work) in states {
            assert!(work.busy(), "{state}");
        }
        // Where each answer really comes from. A run: the guard both run paths hold.
        {
            let _going = Going::start("probe-test-run");
            assert!(run_going());
            let _working = Working::begin("probe-test-run", &saved(Mode::Ghost, PermissionMode::Auto), None);
            assert!(working());
        }
        assert!(!working(), "the run ended");
        assert!(!going_ids().iter().any(|id| id == "probe-test-run"));
        // A question in the approval queue.
        let queue = Arc::new(Approvals::new(Arc::new(NoWindow)));
        assert!(!queue.is_waiting());
        run(async {
            let asker = queue.clone();
            let request = crate::approvals::task_request("probe-2", Origin::Heard, "probe-2-ask", "Press \"Send\" in Mail", "Sending reaches other people.", None, false);
            let waiting = tokio::spawn(async move { asker.ask(request, Duration::from_secs(10)).await });
            for _ in 0..200 {
                if queue.is_waiting() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
            assert!(queue.is_waiting());
            queue.answer("probe-2-ask", Choice::Deny).unwrap();
            waiting.await.unwrap();
            assert!(!queue.is_waiting());
        });
        // A heard request (`wake::heard_busy`, tested with the slot in wake.rs) and a Ghost run's own
        // element (`uia: ghost_run_holds_an_element_until_its_task_ends`) are read in the one place
        // that builds the answer, and the app hands that answer to the updater.
        let agent: String = include_str!("agent.rs").split("#[cfg(test)]\nmod tests {").next().unwrap_or_default().split_whitespace().collect::<Vec<_>>().join(" ");
        for source in [
            "run_going: run_going() || working(),",
            "heard: crate::wake::heard_busy(),",
            "ghost_holds: uia.as_ref().is_some_and(|u| u.holds_elements()),",
            "ghost_waits: uia.as_ref().is_some_and(|u| u.is_waiting()),",
            "approval_waits: crate::approvals::existing().is_some_and(crate::approvals::Approvals::is_waiting),",
            "mcp_works: app.try_state::<crate::mcp::McpState>().is_some_and(|m| m.working()),",
        ] {
            assert!(agent.contains(source), "{source}");
        }
        assert!(agent.contains("pub fn flow_task(app: &AppHandle) -> Option<bool> { Some(busy(app)) }"), "always an answer, never unknown");
        assert!(agent.contains("uia.uia().forget_run(&plan_id);"), "a screen task that ended holds nothing");
        let lib: String = include_str!("lib.rs").split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(lib.contains("updater::set_flow_task_probe(agent::flow_task); updater::start_background(handle.clone());"), "connected before the updater starts");
    }

    #[test]
    fn ghost_run_busy_while_a_task_runs_or_an_approval_waits() {
        let _serial = serial();
        let queue = Arc::new(Approvals::new(Arc::new(NoWindow)));
        assert!(!busy_now(false, Some(&queue)), "nothing runs or waits");
        // A task runs (run_plan, and a step being allowed, hold this while they work).
        {
            let _working = Working::begin("busy-1", &saved(Mode::Ghost, PermissionMode::Auto), None);
            assert!(busy_now(false, Some(&queue)));
        }
        assert!(!busy_now(false, Some(&queue)), "the task ended");
        // Ghost mode waits for the user to leave an app.
        assert!(busy_now(true, None));
        // An approval waits in the queue.
        run(async {
            let asker = queue.clone();
            let request = crate::approvals::task_request("busy-2", Origin::Person, "busy-2-ask", "Press \"Send\" in Mail", "Sending reaches other people.", None, true);
            let waiting = tokio::spawn(async move { asker.ask(request, Duration::from_secs(10)).await });
            for _ in 0..100 {
                if queue.is_waiting() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
            assert!(busy_now(false, Some(&queue)), "an approval waits");
            queue.answer("busy-2-ask", Choice::Deny).unwrap();
            waiting.await.unwrap();
            assert!(!busy_now(false, Some(&queue)), "answered: nothing waits");
        });
    }
}

#[cfg(test)]
mod origin_tests {
    use super::*;
    use flowship_core::permissions::{CustomRules, PermissionMode};
    use std::sync::atomic::AtomicBool;

    /// The code of a source file, without its inline test module and without comment lines.
    fn code(source: &str) -> String {
        let end = ["#[cfg(test)]\nmod tests {", "#[cfg(test)]\nmod origin_tests {"].iter().filter_map(|m| source.find(m)).min().unwrap_or(source.len());
        source[..end].lines().filter(|l| !l.trim_start().starts_with("//")).collect::<Vec<_>>().join("\n")
    }

    /// A screen task starts with what the runtime handed down, nothing else.
    #[test]
    fn heard_task_start_takes_its_policy_from_the_run() {
        let request = TaskRequest {
            plan_id: "p1".into(),
            goal: "reply yes to Sam's email".into(),
            mode: Mode::Ghost,
            origin: Origin::Heard,
            policy: Policy { mode: PermissionMode::Rogue, rules: CustomRules::default() }.for_origin(Origin::Heard),
            stop: Arc::new(AtomicBool::new(false)),
        };
        let start = task_start(request);
        assert_eq!((start.origin, start.permission, start.mode), (Origin::Heard, PermissionMode::Auto, Mode::Ghost));
        assert_eq!(start.rules, CustomRules::default());
    }

    /// Esc belongs to Agent while a run is going, whatever the overlay last
    /// showed, and each run only takes itself off the list when it ends.
    #[test]
    fn heard_and_own_runs_keep_escape_until_each_has_ended() {
        let own = Going::start("going-test-own");
        let heard = Going::start("going-test-heard");
        assert!(run_going());
        assert!(going_ids().iter().any(|id| id == "going-test-own") && going_ids().iter().any(|id| id == "going-test-heard"));
        // The heard run ends first: the person's own run is still listed, so Esc is still Agent's and still stops it.
        drop(heard);
        assert!(going_ids().iter().any(|id| id == "going-test-own") && !going_ids().iter().any(|id| id == "going-test-heard"));
        assert!(run_going());
        assert!(crate::escape::acting_for(false, false, false, run_going()), "captured with the overlay quiet and no heard request waiting");
        drop(own);
        assert!(!going_ids().iter().any(|id| id.starts_with("going-test-")));
        // Both paths that run steps hold the guard, and Esc stops every run that is going.
        let agent = code(include_str!("agent.rs"));
        assert_eq!(agent.matches("let _going = Going::start(").count(), 2, "run_plan and agent_approve");
        assert!(agent.contains("for id in going_ids() {"));
    }

    /// Rule (b): a mode named in heard words never counts; one the person said does.
    #[test]
    fn heard_request_never_takes_its_mode_from_spoken_words() {
        assert_eq!(run_mode(Origin::Heard, Some(Mode::Ghost), Mode::Watch), Mode::Watch);
        assert_eq!(run_mode(Origin::Heard, Some(Mode::Watch), Mode::Ghost), Mode::Ghost);
        assert_eq!(run_mode(Origin::Person, Some(Mode::Ghost), Mode::Watch), Mode::Ghost);
        assert_eq!(run_mode(Origin::Person, None, Mode::Watch), Mode::Watch);
    }

    /// The permission mode a run starts with is read from Settings in one
    /// place, above the runtime that caps it. Below it, one function reads the
    /// mode set now (`running_modes` in agent/task.rs, lead decision L33), and
    /// what it reads fills only the "now" side of `RunningModes`, where it can
    /// make a step stricter and never looser. No other layer a heard run
    /// reaches reads a mode from Settings.
    #[test]
    fn heard_runs_never_read_the_permission_mode_from_settings() {
        let agent = code(include_str!("agent.rs"));
        assert_eq!(agent.matches("agent_permission").count(), 1, "one read, in prefs()");
        assert_eq!(agent.matches("agent_custom_rules").count(), 1);
        let prefs_at = agent.find("fn prefs(").expect("prefs");
        let read_at = agent.find("agent_permission").unwrap();
        assert!(read_at > prefs_at && read_at < prefs_at + 400, "the one read is inside prefs()");
        assert!(!agent.contains("fn run_plan_heard"), "there is no second way to run a heard plan");
        let below: [(&str, &str); 9] = [
            ("agent/runtime.rs", include_str!("agent/runtime.rs")),
            ("agent/task.rs", include_str!("agent/task.rs")),
            ("agent/buddies.rs", include_str!("agent/buddies.rs")),
            ("agent/plan.rs", include_str!("agent/plan.rs")),
            ("agent/tools.rs", include_str!("agent/tools.rs")),
            ("wake.rs", include_str!("wake.rs")),
            ("listen.rs", include_str!("listen.rs")),
            ("code/remote_plan.rs", include_str!("code/remote_plan.rs")),
            ("disclosure.rs", include_str!("disclosure.rs")),
        ];
        for (name, source) in below {
            let source = code(source);
            if name == "agent/task.rs" {
                // L33: the one reader below the runtime, and only for the "now" side of the two modes.
                let flat: String = source.split_whitespace().collect::<Vec<_>>().join(" ");
                assert_eq!(flat.matches("agent_permission").count(), 1, "{name}: one read of the mode set now");
                assert_eq!(flat.matches("agent_custom_rules").count(), 1, "{name}: one read of the rules set now");
                assert!(
                    flat.contains("Some(now) => RunningModes { started, started_rules: rules.clone(), now: now.agent_permission.core(), now_rules: now.agent_custom_rules.core() },"),
                    "{name}: Settings may fill only the now side; the start side is the run's own policy"
                );
                assert!(!flat.contains("mcp_permission"), "{name} reads another agent's permission mode");
                continue;
            }
            assert!(!source.contains("agent_permission") && !source.contains("agent_custom_rules") && !source.contains("mcp_permission"), "{name} reads a permission mode from Settings");
        }
        // The runtime hands the capped policy to the screen task, and the task hook takes no Settings.
        let runtime = code(include_str!("agent/runtime.rs"));
        assert!(runtime.contains("origin: entry.origin, policy: prefs.policy.clone()"));
        assert!(agent.contains("fn task_hook(app: AppHandle) -> TaskHook"));
        // A Buddy is given the run's origin, mode and rules, and the flag that ends a heard task when the person leaves.
        let task: String = code(include_str!("agent/task.rs")).split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(task.contains("origin: self.origin, permission: self.permission, rules: self.rules.clone(), stop: self.stop.clone(), away: self.away.clone(),"));
    }

    /// What a stranger's voice says is looked up, never learned from, and the
    /// origin goes with every plan the request can become and with both
    /// questions about personal items.
    #[test]
    fn heard_request_is_looked_up_not_learned_from_and_every_plan_keeps_its_origin() {
        let agent: String = code(include_str!("agent.rs")).split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(agent.contains("let mentioned = if origin.heard() { state.knowledge.mentions(&request) } else { state.knowledge.learn_request(&request) };"));
        assert_eq!(agent.matches("learn_request(").count(), 1);
        // Every plan `plan_request` stores carries the origin: an obvious one, a built-in plan, a screen task planned inline (no separate
        // planning call), a screen task or its needs-a-key note, a screen task as the fallback, and a planned one. So does the plan
        // `quick_plan` stores for an obvious part of a longer request.
        // And `continue_task` (a task continued after the Kill Switch, the person's own), a lesson, and a session saved for later.
        assert_eq!(agent.matches("agent.runtime.insert_from(").count(), 10);
        for call in agent.split("agent.runtime.insert_from(").skip(1) {
            let args = call.split([';', '}']).next().unwrap_or_default();
            assert!(args.trim_end().ends_with("origin))") || args.trim_end().ends_with("origin)"), "a plan stored without its origin: {args}");
        }
        assert_eq!(
            agent.matches("agent.runtime.insert_from(built, Vars::new(), &prefs(&state).policy, origin)").count(),
            4,
            "both of Obvious mode's plans, the built-in one and a session saved for later, each with its origin"
        );
        assert!(!agent.contains("agent.runtime.insert("), "no plan is stored without its origin");
        assert_eq!(agent.matches("origin }").count(), 2, "the dictated context and the remote planner both ask with the origin");
        assert!(agent.contains("plan::build_plan_from(origin,"));
    }

    /// The other readers of a permission mode in Settings, and why a heard run cannot reach them.
    #[test]
    fn heard_runs_cannot_reach_the_other_permission_readers() {
        // Flow MCP reads its own mode for actions another agent asks for. It has no tool that plans or runs an Agent task.
        let mcp = code(include_str!("mcp/mod.rs"));
        assert_eq!(mcp.matches("mcp_permission").count(), 1);
        for source in [mcp.as_str(), &code(include_str!("mcp/tools.rs")), &code(include_str!("mcp/server.rs")), &code(include_str!("mcp/setup.rs")), &code(include_str!("mcp/browser.rs"))] {
            for call in ["plan_request(", "run_plan(", "hand_heard(", "agent_task_answer", "TaskAnswers"] {
                assert!(!source.contains(call), "Flow MCP must not reach {call}");
            }
        }
        // A question of a task is answered only by the window's command.
        let task = code(include_str!("agent/task.rs"));
        assert_eq!(task.matches("answers.answer(").count(), 1, "one way to answer, inside agent_task_answer");
        assert!(task.contains("pub fn agent_task_answer(answers: tauri::State<'_, TaskAnswers>"));
        let tools: Vec<&str> = task::tool_specs().iter().map(|t| t.name).collect();
        for never in ["approve", "answer", "allow", "confirm_ask"] {
            assert!(!tools.iter().any(|t| t.contains(never)), "a task has no tool that answers a question: {tools:?}");
        }
    }
}

#[cfg(test)]
mod give_back_tests {
    use super::*;

    #[test]
    fn after_a_watch_task_the_persons_app_comes_back_unless_they_asked_to_be_shown_something() {
        let own = 1;
        // Flow worked in System Settings (pid 30) while the person was in Notes (pid 20): Notes comes back.
        assert_eq!(give_back_front(Mode::Watch, Some(20), Some(30), "turn on dark mode", own), Some(20));
        assert_eq!(give_back_front(Mode::Watch, Some(20), Some(30), "find the Wi-Fi pane and tell me the network", own), Some(20));
        // Nothing moved, or the person's app is FlowShip itself, or Ghost mode (which never moves focus): nothing to do.
        assert_eq!(give_back_front(Mode::Watch, Some(20), Some(20), "turn on dark mode", own), None);
        assert_eq!(give_back_front(Mode::Watch, Some(own), Some(30), "turn on dark mode", own), None);
        assert_eq!(give_back_front(Mode::Ghost, Some(20), Some(30), "turn on dark mode", own), None);
        assert_eq!(give_back_front(Mode::Watch, None, Some(30), "turn on dark mode", own), None);
        // A request to see something keeps what Flow opened in front.
        for goal in ["Open Safari", "show me my calendar", "go to the downloads folder", "switch to Mail", "find the report and open it in Preview"] {
            assert_eq!(give_back_front(Mode::Watch, Some(20), Some(30), goal, own), None, "{goal}");
        }
    }
}
