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
mod tools;
mod types;

use crate::db::{Db, new_id, now_iso};
use crate::settings::SettingsStore;
use crate::state::AppState;
use runtime::{FilesFactory, Hooks, Policy, RunPrefs, Runtime};
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Emitter, State};
use tools::{SystemHost, Vars};
use types::{ActionLogEntry, AgentPlan, AgentVisual, Mode, PlanStep};

/// How long Watch mode lets an app come forward before looking for its window.
const FRONT_WAIT: Duration = Duration::from_millis(600);

/// Managed state for Agent mode.
pub struct AgentState {
    runtime: Runtime,
    settings: Arc<SettingsStore>,
}

impl AgentState {
    pub fn new(app: AppHandle, db: Arc<Db>, settings: Arc<SettingsStore>) -> AgentState {
        if files::migrate_folders(&db, &settings) {
            log::info!("agent: moved the approved folders into settings");
        }
        crate::escape::install(app.clone());
        let plan_app = app.clone();
        let overlay = Arc::new(overlay::Overlay::new(app.clone()));
        let screen_app = app.clone();
        let say_app = app.clone();
        let hooks = Hooks {
            emit: Arc::new(move |plan: &AgentPlan| {
                if let Err(e) = plan_app.emit("agent-plan", plan) {
                    log::warn!("agent: could not send the plan to the window: {e}");
                }
            }),
            visual: Arc::new(move |visual: &AgentVisual| {
                // While a run is on screen, Esc belongs to Agent (escape.rs).
                crate::escape::set_agent(visual.active);
                overlay.apply(visual);
            }),
            screen: Arc::new(move || overlay::main_screen(&screen_app)),
            say: Arc::new(move |plan_id: &str, reply: &str| crate::voice::say_reply(&say_app, plan_id, reply)),
            front_wait: FRONT_WAIT,
        };
        let folders = settings.clone();
        let files: FilesFactory = Arc::new(move || files::system_env(&folders.get().agent_folders));
        let runtime = Runtime::new(Arc::new(SystemHost), actionlog::ActionLog::new(db), files, hooks, cfg!(target_os = "windows"));
        AgentState { runtime, settings }
    }

    /// Stops the run on screen, if there is one (Esc).
    pub fn stop_active(&self) -> bool {
        self.runtime.stop_active(self.settings.get().agent_execution)
    }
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
pub async fn agent_plan(state: State<'_, AppState>, agent: State<'_, AgentState>, request: String) -> Result<AgentPlan, String> {
    let request = request.trim().to_string();
    if request.is_empty() {
        return Err("Type or say what you want done first.".into());
    }
    if request.chars().count() > 2000 {
        return Err("That request is very long.".into());
    }
    let windows = cfg!(target_os = "windows");
    let approved_folders = state.settings.get().agent_folders;
    let ctx = tauri::async_runtime::spawn_blocking(move || {
        // FlowShip itself is usually in front while the user types; that is not useful context.
        let front = Some(crate::platform::frontmost_app()).filter(|a| !a.name.is_empty() && a.name != crate::brand::app_name());
        plan::Context { default_browser: crate::platform::default_browser(), frontmost_app: front, approved_folders, windows }
    })
    .await
    .unwrap_or_else(|_| plan::Context { windows, ..plan::Context::default() });

    let params = plan::engine_params(&request, &ctx);
    let engine = state.engine.request("llm.plan", params, Duration::from_millis(plan::ENGINE_WAIT_MS)).await.map_err(|e| e.code().to_string());
    if let Err(code) = &engine {
        log::info!("agent: the on-device model did not plan ({code})");
    }
    let built = plan::build_plan(&request, engine, windows, new_id(), now_iso())?;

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

/// Runs one waiting step, once; the next step that pauses asks again.
#[tauri::command(rename_all = "camelCase")]
pub async fn agent_approve(state: State<'_, AppState>, agent: State<'_, AgentState>, plan_id: String, step_id: String) -> Result<PlanStep, String> {
    agent.runtime.approve(&plan_id, &step_id, &prefs(&state)).await
}

#[tauri::command(rename_all = "camelCase")]
pub async fn agent_deny(state: State<'_, AppState>, agent: State<'_, AgentState>, plan_id: String, step_id: String) -> Result<PlanStep, String> {
    agent.runtime.deny(&plan_id, &step_id, mode(&state)).await
}

#[tauri::command(rename_all = "camelCase")]
pub async fn agent_run(state: State<'_, AppState>, agent: State<'_, AgentState>, plan_id: String) -> Result<AgentPlan, String> {
    agent.runtime.run(&plan_id, &prefs(&state)).await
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
