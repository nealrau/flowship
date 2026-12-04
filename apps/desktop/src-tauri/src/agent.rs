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
//! Ninja setting (D66). Flow acts through the system and never moves the
//! user's real cursor or types keystrokes.

mod actionlog;
mod files;
mod overlay;
mod plan;
mod runtime;
mod screen;
pub mod task;
mod tools;
mod types;

use crate::db::{Db, new_id, now_iso};
use crate::settings::SettingsStore;
use crate::state::AppState;
use runtime::{FilesFactory, Hooks, Policy, RunPrefs, Runtime, TaskHook, TaskRequest};
pub use task::{TaskAnswers, TaskNotes};
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, State};
use tools::{SystemHost, Vars};
use types::{AgentPlan, PlanStep};
// For the `uia` layer, which shows the same cursor and writes to the same log.
pub use actionlog::ActionLog;
pub use types::{ActionLogEntry, AgentVisual, Cursor, CursorAction, Mode, Outcome, Rect};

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
        let overlay = Arc::new(overlay::Overlay::new(app.clone()));
        let run_overlay = overlay.clone();
        let screen_app = app.clone();
        let say_app = app.clone();
        let hooks = Hooks {
            emit: Arc::new(move |plan: &AgentPlan| {
                if let Err(e) = plan_app.emit("agent-plan", plan) {
                    log::warn!("agent: could not send the plan to the window: {e}");
                }
            }),
            visual: Arc::new(move |visual: &AgentVisual| {
                // While a run is on screen, Esc belongs to Agent (escape.rs); in
                // Watch mode for the whole task, not only during each action.
                crate::escape::set_agent(visual.active || run_overlay.working_in_watch());
                run_overlay.apply(visual);
            }),
            screen: Arc::new(move || overlay::main_screen(&screen_app)),
            say: Arc::new(move |plan_id: &str, reply: &str| crate::voice::say_reply(&say_app, plan_id, reply)),
            front_wait: FRONT_WAIT,
            task: Some(task_hook(app.clone(), settings.clone())),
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

    /// The action log, shared with the `uia` layer.
    pub fn action_log(&self) -> ActionLog {
        self.runtime.action_log()
    }

    pub fn log_entries(&self) -> Vec<ActionLogEntry> {
        self.runtime.log_entries()
    }

    /// Stops the run on screen, if there is one (Esc).
    pub fn stop_active(&self) -> bool {
        self.runtime.stop_active(self.settings.get().agent_execution)
    }
}

/// Runs screen tasks under the permission mode and rules set when each one starts.
fn task_hook(app: AppHandle, settings: Arc<SettingsStore>) -> TaskHook {
    Arc::new(move |request: TaskRequest| {
        let app = app.clone();
        let s = settings.get();
        Box::pin(async move {
            let plan_id = request.plan_id.clone();
            let start = task::TaskStart {
                plan_id: request.plan_id,
                goal: request.goal,
                mode: request.mode,
                permission: s.agent_permission.core(),
                rules: s.agent_custom_rules.core(),
                stop: request.stop,
            };
            let (ok, text) = match task::run(app.clone(), start).await {
                Ok(text) => (true, text),
                Err(text) => (false, text),
            };
            if let Err(e) = app.emit("agent-task", &task::TaskEvent::Done { plan_id, ok, text: text.clone() }) {
                log::warn!("agent task: could not send the end: {e}");
            }
            if ok { tools::StepOutcome::done(text) } else { tools::StepOutcome::failed(text) }
        })
    })
}

fn mode(state: &AppState) -> Mode {
    state.settings.get().agent_execution
}

/// Watch or Ninja, and the permission mode with its custom rules, as set now.
fn prefs(state: &AppState) -> RunPrefs {
    let s = state.settings.get();
    RunPrefs { mode: s.agent_execution, policy: Policy { mode: s.agent_permission.core(), rules: s.agent_custom_rules.core() } }
}

#[tauri::command]
pub async fn agent_plan(app: AppHandle, request: String) -> Result<AgentPlan, String> {
    plan_request(&app, request, None).await
}

/// Plans a request, from the Ask box or from the wake word (D85). `context`
/// goes to a screen task with the request (what the user had just dictated,
/// for "send this email"), never into the plan the user sees.
pub async fn plan_request(app: &AppHandle, request: String, context: Option<String>) -> Result<AgentPlan, String> {
    let state = app.state::<AppState>();
    let agent = app.state::<AgentState>();
    let code = app.state::<crate::code::CodeState>();
    let request = request.trim().to_string();
    if request.is_empty() {
        return Err("Type or say what you want done first.".into());
    }
    if request.chars().count() > 2000 {
        return Err("That request is very long.".into());
    }
    let windows = cfg!(target_os = "windows");
    // What this Mac knows about the names in the request (D83): "DeltaMath" is
    // a site the user visits in Safari, "Ashlee" one of their contacts.
    let mentioned = state.knowledge.learn_request(&request);
    if !mentioned.is_empty() {
        log::info!("agent: the request names {} thing(s) this Mac knows", mentioned.len());
    }
    if let Some(built) = plan::known_plan(&request, &mentioned, windows, new_id(), now_iso()) {
        log::info!("agent: opening something this Mac knows, with a built-in plan");
        return Ok(agent.runtime.insert(built, Vars::new(), &prefs(&state).policy));
    }
    let approved_folders = state.settings.get().agent_folders;
    let known_lines: Vec<String> = mentioned.iter().map(crate::knowledge::describe).collect();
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
    let screen = if windows { Err("Screen tasks are not on Windows yet.".to_string()) } else { crate::code::choose(&keys) };
    let policy = prefs(&state).policy;
    let goal = match &context {
        Some(context) => format!("{request}\n\n{context}"),
        None => request.clone(),
    };
    let screen_plan = |choice: &crate::code::Choice| plan::screen_task_plan(&request, &goal, &plan::screen_model_label(&choice.provider, &choice.name, &choice.model), new_id(), now_iso());
    let fit = if windows { plan::Fit::Local } else { plan::fit(&request, &mentioned) };
    if fit == plan::Fit::Screen || (fit == plan::Fit::ScreenIfKey && screen.is_ok()) {
        let built = match &screen {
            Ok(choice) => screen_plan(choice),
            Err(why) => plan::needs_key_plan(&request, &too_big(keys.is_empty(), why), new_id(), now_iso()),
        };
        log::info!("agent: smart detection: work on screen ({})", if screen.is_ok() { "a saved key" } else { "no usable key; told the user" });
        return Ok(agent.runtime.insert(built, Vars::new(), &policy));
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
    if !planned_here && !keys.is_empty() {
        match crate::code::plan_remotely(&code, &keys, &params).await {
            Ok(Some((answer, model))) => match plan::build_remote(&request, &answer, &model, windows, new_id(), now_iso()) {
                Ok(built) if !built.plan.steps.is_empty() => remote = Some(built),
                Ok(_) => log::info!("agent: the remote model found no steps for Flow's tools"),
                Err(e) => log::info!("agent: {e}"),
            },
            Ok(None) => {}
            Err(e) => log::info!("agent: the remote model did not plan ({e})"),
        }
    }
    let built = match remote {
        Some(built) => Ok(built),
        None => plan::build_plan(&request, engine, windows, new_id(), now_iso()),
    };
    // Flow's tools cannot do it: a screen task on a saved key can, or Flow says what would let it.
    let built = match built {
        Ok(built) if !built.plan.steps.is_empty() => built,
        other => {
            if let Ok(choice) = &screen {
                log::info!("agent: smart detection: Flow's tools cannot do this; working on screen instead");
                return Ok(agent.runtime.insert(screen_plan(choice), Vars::new(), &policy));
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
                Err(e) => return Err(if hint.is_empty() { e } else { hint }),
            }
        }
    };

    let mut vars = Vars::new();
    if let Some(b) = &ctx.default_browser {
        vars.insert("default_browser".into(), b.name.clone());
        vars.insert("default_browser.id".into(), b.id.clone());
    }
    if let Some(a) = &ctx.frontmost_app {
        vars.insert("frontmost_app".into(), a.name.clone());
        vars.insert("frontmost_app.id".into(), a.id.clone());
    }
    Ok(agent.runtime.insert(built, vars, &prefs(&state).policy))
}

/// What Flow says when a request is more than its on-device model can do and
/// no saved key can take it (Smart Detection, D81).
fn too_big(no_keys: bool, why: &str) -> String {
    let lead = "This one means working inside your apps, which is more than Flow's on-device model can do well.";
    if no_keys {
        format!("{lead} Add an API key in Code, Key and folder (Anthropic works best), and Flow will use it for tasks like this on its own.")
    } else {
        format!("{lead} {why}")
    }
}

/// Runs one waiting step, once; the next step that pauses asks again.
#[tauri::command(rename_all = "camelCase")]
pub async fn agent_approve(app: AppHandle, state: State<'_, AppState>, agent: State<'_, AgentState>, plan_id: String, step_id: String) -> Result<PlanStep, String> {
    if crate::mcp::is_approval(&plan_id) {
        return answer_mcp(&app, &plan_id, &step_id, true);
    }
    let prefs = prefs(&state);
    agent.overlay.begin_work(&plan_id, prefs.mode);
    let step = agent.runtime.approve(&plan_id, &step_id, &prefs).await;
    agent.overlay.end_work(&plan_id);
    step
}

#[tauri::command(rename_all = "camelCase")]
pub async fn agent_deny(app: AppHandle, state: State<'_, AppState>, agent: State<'_, AgentState>, plan_id: String, step_id: String) -> Result<PlanStep, String> {
    if crate::mcp::is_approval(&plan_id) {
        return answer_mcp(&app, &plan_id, &step_id, false);
    }
    agent.runtime.deny(&plan_id, &step_id, mode(&state)).await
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
/// tools do (`open -g` in the background for Ninja). For Flow MCP.
pub fn open_for_mcp(target: OpenTarget, background: bool) -> Result<String, String> {
    use tools::Host;
    let host = SystemHost;
    match target {
        OpenTarget::App(name) => host.open_app(name, background).map(|()| format!("Opened {name}.")),
        OpenTarget::Url(raw) => {
            let url = tools::checked_url(raw)?;
            host.open_url(&url, None, background).map(|()| format!("Opened {url}."))
        }
        OpenTarget::Settings(page) => {
            let target = tools::settings_target(page, cfg!(target_os = "windows"));
            host.open_settings(&target, background).map(|()| format!("Opened the {page} settings."))
        }
    }
}

#[tauri::command(rename_all = "camelCase")]
pub async fn agent_run(app: AppHandle, plan_id: String) -> Result<AgentPlan, String> {
    run_plan(&app, &plan_id, None).await
}

/// Runs a plan in the mode set in Settings, or in the mode the request said
/// ("in ninja mode", D85).
pub async fn run_plan(app: &AppHandle, plan_id: &str, mode: Option<Mode>) -> Result<AgentPlan, String> {
    let state = app.state::<AppState>();
    let agent = app.state::<AgentState>();
    let mut prefs = prefs(&state);
    if let Some(mode) = mode {
        prefs.mode = mode;
    }
    // The screen ring stays up from the first step to the last (overlay.rs).
    agent.overlay.begin_work(plan_id, prefs.mode);
    let plan = agent.runtime.run(plan_id, &prefs).await;
    agent.overlay.end_work(plan_id);
    plan
}

/// Plans started by the wake word (D85): when one needs the user's OK, the
/// main window comes up, since the user is in another app.
static WAKE_PLANS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

pub fn mark_wake(plan_id: &str) {
    if let Ok(mut plans) = WAKE_PLANS.lock() {
        plans.push(plan_id.to_string());
        let extra = plans.len().saturating_sub(20);
        plans.drain(..extra);
    }
}

pub fn is_wake(plan_id: &str) -> bool {
    WAKE_PLANS.lock().is_ok_and(|plans| plans.iter().any(|p| p == plan_id))
}

/// A plan stopped at a step that waits for the user's OK.
pub fn waiting_for_ok(plan: &AgentPlan) -> bool {
    plan.steps.iter().any(|s| s.status == types::StepStatus::WaitingApproval)
}

/// Brings up the Agent screen for a plan the wake word started.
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

/// Stops a plan after its current step; the rest are skipped and logged.
#[tauri::command(rename_all = "camelCase")]
pub async fn agent_stop(app: AppHandle, state: State<'_, AppState>, agent: State<'_, AgentState>, plan_id: String) -> Result<(), String> {
    // Flow stops talking at once, too.
    crate::voice::stop(&app);
    agent.runtime.stop(&plan_id, mode(&state))
}

#[tauri::command]
pub async fn agent_log(agent: State<'_, AgentState>) -> Result<Vec<ActionLogEntry>, String> {
    Ok(agent.runtime.log_entries())
}

#[tauri::command(rename_all = "camelCase")]
pub async fn agent_undo(agent: State<'_, AgentState>, entry_id: String) -> Result<ActionLogEntry, String> {
    agent.runtime.undo(&entry_id).await
}
