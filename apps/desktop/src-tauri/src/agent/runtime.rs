//! Plans in memory and the run loop. Steps run in order; the first step that
//! needs the user's OK stops the run in `waiting-approval`. Approving runs that
//! step once and carries on; declining marks it skipped and ends the run (the
//! rest can still be run on purpose). Stopping ends the run after the current
//! step and skips what is left. Every plan change goes out through `emit`
//! ('agent-plan'), and Flow's overlay cursor through `visual` ('agent-visual').
//!
//! Visual sequence per step: `think` at a parked spot near the top of the main
//! screen, then in Watch mode `point` at the window the step brought forward
//! (when one is found), then `click` when the step completes. While a step
//! waits for approval the cursor keeps thinking; when the run ends, fails, is
//! declined, or is stopped the overlay goes inactive.

use super::actionlog::ActionLog;
use super::files::FileEnv;
use super::plan::BuiltPlan;
use super::tools::{self, ExecEnv, Host, StepOutcome, Vars};
use super::types::{ActionLogEntry, AgentPlan, AgentVisual, Args, Cursor, CursorAction, Mode, Outcome, PlanStep, Rect, StepStatus, VerdictKind};
use flowship_core::agent::ValidStep;
pub use flowship_core::listen::Origin;
use flowship_core::permissions::{CustomRules, PermissionMode, Verdict, decide};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

/// The app a step works in, when it names one: the app it opens, the
/// browser a page or tab opens in, or System Settings.
pub fn step_app(tool: &str, args: &Args, vars: &Vars) -> Option<String> {
    let arg = |k: &str| args.iter().find(|(key, _)| key == k).map(|(_, v)| v.clone()).filter(|v| !v.is_empty() && !v.contains("{{"));
    match tool {
        "open.app" => arg("name"),
        "browser.open_tab" => arg("browser").or_else(|| vars.get("default_browser").cloned()),
        "open.url" | "handoff.install" => vars.get("default_browser").cloned(),
        "open.settings" => Some(if cfg!(target_os = "windows") { "Settings" } else { "System Settings" }.to_string()),
        "music.play" | "music.control" => Some("Music".to_string()),
        "note.add" => Some("Notes".to_string()),
        "reminder.add" => Some("Reminders".to_string()),
        _ => arg("app"),
    }
}

/// The permission mode and custom rules a run follows (from settings).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Policy {
    pub mode: PermissionMode,
    pub rules: CustomRules,
}

impl Default for Policy {
    fn default() -> Policy {
        Policy { mode: PermissionMode::Auto, rules: CustomRules::default() }
    }
}

impl Policy {
    /// The policy a run of this origin follows (L13 a): the person's own for
    /// their own request, Auto at most for one the always-on listener heard.
    /// The runtime calls this once per run and hands the result down to
    /// every step, screen task and Buddy; nothing below reads Settings.
    pub fn for_origin(&self, origin: Origin) -> Policy {
        let (mode, rules) = origin.policy(self.mode, &self.rules);
        Policy { mode, rules }
    }
}

/// What a run follows: Watch or Ghost, and the permission policy.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RunPrefs {
    pub mode: Mode,
    pub policy: Policy,
}

impl RunPrefs {
    fn for_origin(&self, origin: Origin) -> RunPrefs {
        RunPrefs { mode: self.mode, policy: self.policy.for_origin(origin) }
    }
}

/// The permission decision for a step with these arguments. Risk always comes
/// from the catalog; hard limits block in every mode.
fn judge(step: &PlanStep, args: &Args, policy: &Policy) -> Verdict {
    match flowship_core::agent::tool(&step.tool) {
        Some(t) => {
            let valid = ValidStep { title: step.title.clone(), tool: t.name, args: args.clone(), risk: t.risk, needs_approval: t.risk.needs_approval() };
            decide(&valid, policy.mode, &policy.rules)
        }
        None => Verdict::Block(format!("{} does not know this tool.", crate::brand::app_name())),
    }
}

fn record_verdict(step: &mut PlanStep, verdict: &Verdict, args: &Args) {
    step.verdict = Some(match verdict {
        Verdict::Run(_) => VerdictKind::Run,
        Verdict::Pause(_) => VerdictKind::Pause,
        Verdict::Block(_) => VerdictKind::Block,
    });
    step.reason = Some(verdict.reason().to_string());
    step.needs_approval = verdict.pauses();
    step.args = Some(args.iter().cloned().collect());
}

/// Older plans are dropped from memory past this many.
const KEEP_PLANS: usize = 20;

pub type Emit = Arc<dyn Fn(&AgentPlan) + Send + Sync>;
pub type Visual = Arc<dyn Fn(&AgentVisual) + Send + Sync>;
/// The main screen's frame, for parking Flow's cursor.
pub type Screen = Arc<dyn Fn() -> Rect + Send + Sync>;
/// Builds the file tools' environment when a step runs, so a change to the
/// approved folders applies to the next step.
pub type FilesFactory = Arc<dyn Fn() -> FileEnv + Send + Sync>;

/// Called with a plan id and its new reply, to speak it when spoken replies are on.
pub type Say = Arc<dyn Fn(&str, &str) + Send + Sync>;

/// What a `screen.task` step hands to the screen-task runner (agent/task.rs).
pub struct TaskRequest {
    pub plan_id: String,
    pub goal: String,
    pub mode: Mode,
    /// Where the plan's request came from; the task and its Buddies carry it on.
    pub origin: Origin,
    /// The run's policy, already capped for its origin. The task follows
    /// this and never reads the permission mode from Settings.
    pub policy: Policy,
    /// Set by Stop and Esc; the task ends between actions.
    pub stop: Arc<AtomicBool>,
}

/// Whether the person is at the computer (`platform::user_present`).
pub type Present = Arc<dyn Fn() -> bool + Send + Sync>;

/// Runs a screen task to its end.
pub type TaskHook = Arc<dyn Fn(TaskRequest) -> futures_util::future::BoxFuture<'static, StepOutcome> + Send + Sync>;

/// Where the runtime reports to.
#[derive(Clone)]
pub struct Hooks {
    pub emit: Emit,
    pub visual: Visual,
    pub screen: Screen,
    pub say: Say,
    /// How long Watch mode lets an app come forward before looking for its window.
    pub front_wait: Duration,
    /// Runs `screen.task` steps; None in tests that do not need it.
    pub task: Option<TaskHook>,
    /// Runs `text.write` steps (Obvious mode's writing); None in tests that do not need it.
    pub write: Option<super::write::WriteHook>,
    /// A heard run does nothing while the person is away (L13 d).
    pub present: Present,
}

/// The tool of a step that opens a lesson.
pub const LESSON: &str = "lesson.start";

/// Why a heard request did not go on.
pub const AWAY: &str = "Not run: the screen was locked or nobody was at the computer.";

/// Replies are kept to about one breath.
const REPLY_CHARS: usize = 220;

struct Entry {
    /// Where the request came from. Set when the plan is stored, never changed.
    origin: Origin,
    plan: AgentPlan,
    args: Vec<Args>,
    /// Arguments with placeholders filled, set when a step is about to run or wait.
    resolved: Vec<Option<Args>>,
    vars: Vars,
}

struct Slot {
    id: String,
    /// The same as its entry's, readable while the plan runs.
    origin: Origin,
    /// Set by `stop`; checked between steps, so the current step finishes first.
    stop: Arc<AtomicBool>,
    entry: Arc<tokio::sync::Mutex<Entry>>,
}

pub struct Runtime {
    host: Arc<dyn Host>,
    log: ActionLog,
    files: FilesFactory,
    hooks: Hooks,
    windows: bool,
    /// Oldest first. Each plan has its own lock, held while its steps run.
    plans: Mutex<Vec<Arc<Slot>>>,
    /// The plan whose run is on screen (running or waiting for an OK), for Esc.
    active: Mutex<Option<String>>,
}

/// A step of the plan just played, paused or skipped music (Obvious mode's
/// recipes). What Flow would say is on screen; said aloud, it would be on
/// top of the song.
fn over_music(entry: &Entry) -> bool {
    entry.plan.steps.iter().any(|step| step.status == StepStatus::Done && step.tool.starts_with("music."))
}

/// Plain words for a placeholder that has no value yet.
fn needed(name: &str) -> String {
    match name {
        "default_browser" | "default_browser.id" => "your default browser".into(),
        "frontmost_app" | "frontmost_app.id" => "the app in front".into(),
        n if n.starts_with("recommendation.") => "the recommended extension".into(),
        other => format!("\"{other}\""),
    }
}

impl Runtime {
    pub fn new(host: Arc<dyn Host>, log: ActionLog, files: FilesFactory, hooks: Hooks, windows: bool) -> Runtime {
        Runtime { host, log, files, hooks, windows, plans: Mutex::new(Vec::new()), active: Mutex::new(None) }
    }

    fn set_active(&self, plan_id: Option<&str>) {
        let mut active = self.active.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        *active = plan_id.map(str::to_string);
    }

    /// Stops the run on screen, if there is one (Esc). True when one was stopped.
    pub fn stop_active(&self, mode: Mode) -> bool {
        let id = self.active.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clone();
        match id {
            Some(id) => self.stop(&id, mode).is_ok(),
            None => false,
        }
    }

    /// Sets the stop flag of the run on screen and of every plan in `also`, and does nothing else: for the
    /// emergency stop, which sets every flag before anything that could wait. `stop` does the rest after.
    pub fn flag(&self, also: &[String]) {
        let active = self.active.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clone();
        for slot in self.plans().iter().filter(|s| active.as_deref() == Some(s.id.as_str()) || also.contains(&s.id)) {
            slot.stop.store(true, Ordering::SeqCst);
        }
    }

    /// Sets what Flow says about the plan, announces it, and hands it to be
    /// spoken. An unchanged reply is not said again.
    fn set_reply(&self, entry: &mut Entry, text: &str) {
        let reply = flowship_core::spoken::one_breath(text, REPLY_CHARS);
        if reply.is_empty() || entry.plan.reply.as_deref() == Some(reply.as_str()) {
            return;
        }
        entry.plan.reply = Some(reply.clone());
        (self.hooks.emit)(&entry.plan);
        // Flow does not speak to an empty room for a request it heard (L13 d),
        // and does not talk over music it just started or changed: the line is on screen.
        if entry.origin.may_act((self.hooks.present)()) && !over_music(entry) {
            (self.hooks.say)(&entry.plan.id, &reply);
        }
    }

    /// The run is over: the overlay goes away and Flow says how it went.
    /// `failed` is the step that stopped the run, if one did.
    fn finish_run(&self, entry: &mut Entry, mode: Mode, failed: Option<usize>) {
        self.hide(mode);
        let steps = &entry.plan.steps;
        let reply = match failed {
            Some(i) => format!("I could not {}. {}", flowship_core::spoken::lower_first(&steps[i].title), steps[i].result.as_deref().unwrap_or("")),
            None => {
                const NOTE: &str = "I skipped a step I'm never allowed to do.";
                let blocked = steps.iter().any(|s| s.verdict == Some(VerdictKind::Block));
                let room = if blocked { REPLY_CHARS - NOTE.len() - 1 } else { REPLY_CHARS };
                let at = steps.iter().rposition(|s| s.status == StepStatus::Done);
                // An answer worked out before the last step is said too: it is what was asked for.
                let answers = steps.iter().take(at.unwrap_or(0)).filter(|s| s.status == StepStatus::Done && s.tool == "answer.compute").filter_map(|s| s.result.clone());
                let last: Vec<String> = answers.chain(at.and_then(|at| steps[at].result.clone())).collect();
                let last = (!last.is_empty()).then(|| last.join(" "));
                let outcome = last.as_deref().map(|r| flowship_core::spoken::one_breath(r, room)).unwrap_or_else(|| "All done.".into());
                if blocked { format!("{outcome} {NOTE}") } else { outcome }
            }
        };
        self.set_reply(entry, reply.trim());
    }

    fn plans(&self) -> MutexGuard<'_, Vec<Arc<Slot>>> {
        self.plans.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Stores a new plan, decides each step under the policy, and announces
    /// it. `vars` are values already known from the planning context, such as
    /// the default browser.
    #[cfg(test)]
    pub fn insert(&self, built: BuiltPlan, vars: Vars, policy: &Policy) -> AgentPlan {
        self.insert_from(built, vars, policy, Origin::Person)
    }

    /// `insert` for a request of this origin. The plan keeps the origin for
    /// its whole life: every later run and approval is capped by it.
    pub fn insert_from(&self, built: BuiltPlan, vars: Vars, policy: &Policy, origin: Origin) -> AgentPlan {
        let mut entry = Entry { origin, resolved: vec![None; built.plan.steps.len()], plan: built.plan, args: built.args, vars };
        self.redecide(&mut entry, &policy.for_origin(origin));
        // The plan in one breath: its own reply when it has one, else its summary.
        let said = entry.plan.reply.take().unwrap_or_else(|| entry.plan.summary.clone());
        let reply = flowship_core::spoken::one_breath(&said, REPLY_CHARS);
        entry.plan.reply = (!reply.is_empty()).then_some(reply);
        let plan = entry.plan.clone();
        {
            let mut plans = self.plans();
            plans.push(Arc::new(Slot { id: plan.id.clone(), origin, stop: Arc::default(), entry: Arc::new(tokio::sync::Mutex::new(entry)) }));
            let extra = plans.len().saturating_sub(KEEP_PLANS);
            plans.drain(..extra);
        }
        (self.hooks.emit)(&plan);
        if let Some(reply) = &plan.reply
            && origin.may_act((self.hooks.present)())
        {
            (self.hooks.say)(&plan.id, reply);
        }
        plan
    }

    /// The plan as it stands, when no step of it is running right now (None
    /// while one is, or when the plan is gone).
    pub fn peek(&self, plan_id: &str) -> Option<AgentPlan> {
        let slot = self.slot(plan_id).ok()?;
        slot.entry.try_lock().ok().map(|entry| entry.plan.clone())
    }

    /// Stop or Esc ended this plan.
    pub fn was_stopped(&self, plan_id: &str) -> bool {
        self.slot(plan_id).is_ok_and(|slot| slot.stop.load(Ordering::SeqCst))
    }

    /// Where a stored plan's request came from.
    pub fn origin(&self, plan_id: &str) -> Option<Origin> {
        self.slot(plan_id).ok().map(|slot| slot.origin)
    }

    /// Decides every step that has not run yet under the current policy, so a
    /// mode change between planning and running applies. Values an earlier
    /// step will produce are judged with stand-ins here; each step is judged
    /// again on its exact arguments right before it runs.
    fn redecide(&self, entry: &mut Entry, policy: &Policy) {
        for i in 0..entry.plan.steps.len() {
            if entry.plan.steps[i].status != StepStatus::Pending {
                continue;
            }
            let preview = tools::preview_args(&entry.args[i], &entry.vars);
            let verdict = judge(&entry.plan.steps[i], &preview, policy);
            record_verdict(&mut entry.plan.steps[i], &verdict, &entry.args[i]);
            if let Verdict::Block(reason) = &verdict {
                self.block(entry, i, reason);
            }
        }
    }

    /// A blocked step never runs: it is skipped with the reason and logged as declined.
    fn block(&self, entry: &mut Entry, i: usize, reason: &str) {
        let step = &mut entry.plan.steps[i];
        step.status = StepStatus::Skipped;
        step.result = Some(reason.to_string());
        log::info!("agent: step {} ({}) blocked", step.id, step.tool);
        let description = format!("{}: blocked. {reason}", step.title);
        self.log.record(&entry.plan.id, &step.id, &description, Outcome::Denied, None);
    }

    fn slot(&self, plan_id: &str) -> Result<Arc<Slot>, String> {
        self.plans().iter().find(|s| s.id == plan_id).cloned().ok_or_else(|| "That plan is no longer available. Ask again to make a new one.".to_string())
    }

    fn index(entry: &Entry, step_id: &str) -> Result<usize, String> {
        entry.plan.steps.iter().position(|s| s.id == step_id).ok_or_else(|| "That step is not part of this plan.".to_string())
    }

    /// Runs a plan. `prefs` are the person's settings; the plan's origin
    /// caps them here, once, for everything the run leads to.
    pub async fn run(&self, plan_id: &str, prefs: &RunPrefs) -> Result<AgentPlan, String> {
        let slot = self.slot(plan_id)?;
        let mut entry = slot.entry.lock().await;
        let prefs = &prefs.for_origin(entry.origin);
        if !slot.stop.load(Ordering::SeqCst) {
            self.redecide(&mut entry, &prefs.policy);
            (self.hooks.emit)(&entry.plan);
            self.set_active(Some(plan_id));
        }
        self.advance(&slot, &mut entry, prefs).await;
        Ok(entry.plan.clone())
    }

    /// The request and topic of a plan that opens a lesson.
    pub async fn lesson(&self, plan_id: &str) -> Option<(String, String)> {
        let slot = self.slot(plan_id).ok()?;
        let entry = slot.entry.lock().await;
        let [step] = entry.plan.steps.as_slice() else { return None };
        (step.tool == LESSON).then(|| (entry.plan.request.clone(), entry.args[0].first().map(|(_, v)| v.clone()).unwrap_or_default()))
    }

    /// The lesson opened, or why it did not: the step is over, with nothing spoken over the lesson.
    pub async fn settle_lesson(&self, plan_id: &str, opened: Result<(), String>) -> Result<AgentPlan, String> {
        let slot = self.slot(plan_id)?;
        let mut entry = slot.entry.lock().await;
        let step = &mut entry.plan.steps[0];
        step.status = if opened.is_ok() { StepStatus::Done } else { StepStatus::Failed };
        step.result = Some(opened.as_ref().err().cloned().unwrap_or_else(|| "The lesson is open.".into()));
        (self.hooks.emit)(&entry.plan);
        opened.map(|()| entry.plan.clone())
    }

    /// Runs one waiting step (a one-time OK), then carries on with the plan.
    pub async fn approve(&self, plan_id: &str, step_id: &str, prefs: &RunPrefs) -> Result<PlanStep, String> {
        let slot = self.slot(plan_id)?;
        let mut entry = slot.entry.lock().await;
        let i = Self::index(&entry, step_id)?;
        if entry.plan.steps[i].status != StepStatus::WaitingApproval {
            return Err("That step is not waiting for your OK.".into());
        }
        log::info!("agent: step {step_id} ({}) approved", entry.plan.steps[i].tool);
        // One OK runs one step; what follows it keeps the cap of the plan's origin.
        let prefs = &prefs.for_origin(entry.origin);
        let mode = prefs.mode;
        if !entry.origin.may_act((self.hooks.present)()) {
            self.apply_away(&mut entry, mode);
            return Ok(entry.plan.steps[i].clone());
        }
        self.set_active(Some(plan_id));
        let ok = self.execute(&slot, &mut entry, i, prefs).await;
        let step = entry.plan.steps[i].clone();
        if slot.stop.load(Ordering::SeqCst) {
            self.apply_stop(&mut entry, mode);
        } else if ok {
            self.advance(&slot, &mut entry, prefs).await;
        } else {
            self.finish_run(&mut entry, mode, Some(i));
        }
        Ok(step)
    }

    pub async fn deny(&self, plan_id: &str, step_id: &str, mode: Mode) -> Result<PlanStep, String> {
        let slot = self.slot(plan_id)?;
        let mut entry = slot.entry.lock().await;
        let i = Self::index(&entry, step_id)?;
        if entry.plan.steps[i].status != StepStatus::WaitingApproval {
            return Err("That step is not waiting for your OK.".into());
        }
        let step = &mut entry.plan.steps[i];
        step.status = StepStatus::Skipped;
        step.result = Some("Skipped. You said no.".into());
        let description = format!("{}: you said no, so it did not run.", step.title);
        let step = step.clone();
        self.log.record(&entry.plan.id, step_id, &description, Outcome::Denied, None);
        (self.hooks.emit)(&entry.plan);
        self.hide(mode);
        Ok(step)
    }

    /// Stops a plan after its current step. When nothing is running the
    /// remaining steps are skipped right away; otherwise the run does it as
    /// soon as the current step finishes.
    pub fn stop(&self, plan_id: &str, mode: Mode) -> Result<(), String> {
        let slot = self.slot(plan_id)?;
        slot.stop.store(true, Ordering::SeqCst);
        log::info!("agent: stop requested");
        // The overlay goes away at once; the current step still finishes.
        self.hide(mode);
        if let Ok(mut entry) = slot.entry.try_lock() {
            self.apply_stop(&mut entry, mode);
        }
        Ok(())
    }

    /// The shared action log, for actions that do not come from a plan (Flow MCP).
    pub fn action_log(&self) -> ActionLog {
        self.log.clone()
    }

    pub fn log_entries(&self) -> Vec<ActionLogEntry> {
        self.log.list()
    }

    pub async fn undo(&self, entry_id: &str) -> Result<ActionLogEntry, String> {
        let log = self.log.clone();
        let id = entry_id.to_string();
        tauri::async_runtime::spawn_blocking(move || log.undo(&id)).await.map_err(|_| "The undo stopped unexpectedly.".to_string())?
    }

    /* ------------------------------------------------------------ visuals */

    fn park(&self) -> (f64, f64) {
        let s = (self.hooks.screen)();
        (s.x + s.width / 2.0, s.y + (s.height * 0.12).max(48.0))
    }

    fn show(&self, mode: Mode, label: &str, at: (f64, f64), action: CursorAction, target: Option<Rect>) {
        self.show_in(mode, label, at, action, target, None);
    }

    /// The same, naming the app the step works in (Ghost mode's indicator shows it).
    fn show_in(&self, mode: Mode, label: &str, at: (f64, f64), action: CursorAction, target: Option<Rect>, app: Option<String>) {
        (self.hooks.visual)(&AgentVisual {
            active: true,
            mode,
            label: Some(label.to_string()),
            cursor: Some(Cursor { x: at.0, y: at.1, action, kind: None, glide: None }),
            target,
            app,
            ..AgentVisual::off(mode)
        });
    }

    fn hide(&self, mode: Mode) {
        self.set_active(None);
        (self.hooks.visual)(&AgentVisual::off(mode));
    }

    /* ----------------------------------------------------------- the loop */

    /// Runs pending steps in order until one needs approval, fails, or the
    /// plan is stopped. Each step is decided on its exact arguments first.
    async fn advance(&self, slot: &Slot, entry: &mut Entry, prefs: &RunPrefs) {
        let mode = prefs.mode;
        for i in 0..entry.plan.steps.len() {
            if slot.stop.load(Ordering::SeqCst) {
                self.apply_stop(entry, mode);
                return;
            }
            let title = entry.plan.steps[i].title.clone();
            match entry.plan.steps[i].status {
                StepStatus::Done | StepStatus::Skipped | StepStatus::Failed => continue,
                StepStatus::WaitingApproval => {
                    self.show(mode, &title, self.park(), CursorAction::Think, None);
                    return;
                }
                StepStatus::Running => return,
                StepStatus::Pending => {}
            }
            if !entry.origin.may_act((self.hooks.present)()) {
                self.apply_away(entry, mode);
                return;
            }
            let resolved = match tools::fill_args(&entry.args[i], &entry.vars) {
                Ok(resolved) => resolved,
                Err(missing) => {
                    let message = format!("This step needed {} from an earlier step, which did not finish.", needed(&missing));
                    self.finish(entry, i, StepOutcome::failed(message));
                    self.finish_run(entry, mode, Some(i));
                    return;
                }
            };
            let verdict = judge(&entry.plan.steps[i], &resolved, &prefs.policy);
            record_verdict(&mut entry.plan.steps[i], &verdict, &resolved);
            if let Some(detail) = tools::describe(&entry.plan.steps[i].tool, &resolved, self.windows) {
                entry.plan.steps[i].detail = Some(detail);
            }
            entry.resolved[i] = Some(resolved);
            match verdict {
                Verdict::Block(reason) => {
                    // Never runs, in any mode; the rest of the plan carries on.
                    self.block(entry, i, &reason);
                    (self.hooks.emit)(&entry.plan);
                    continue;
                }
                Verdict::Pause(reason) => {
                    entry.plan.steps[i].status = StepStatus::WaitingApproval;
                    (self.hooks.emit)(&entry.plan);
                    let ask = format!("I need your OK to {}. {reason}", flowship_core::spoken::lower_first(&title));
                    self.set_reply(entry, ask.trim());
                    // Flow keeps thinking on screen while it waits for the user.
                    self.show(mode, &title, self.park(), CursorAction::Think, None);
                    return;
                }
                Verdict::Run(_) => {}
            }
            if !self.execute(slot, entry, i, prefs).await {
                if slot.stop.load(Ordering::SeqCst) {
                    self.apply_stop(entry, mode);
                } else {
                    self.finish_run(entry, mode, Some(i));
                }
                return;
            }
        }
        if slot.stop.load(Ordering::SeqCst) {
            self.apply_stop(entry, mode);
        } else {
            self.finish_run(entry, mode, None);
        }
    }

    /// Runs one step off the async workers, records the outcome, and shows it.
    async fn execute(&self, slot: &Slot, entry: &mut Entry, i: usize, prefs: &RunPrefs) -> bool {
        let mode = prefs.mode;
        let title = entry.plan.steps[i].title.clone();
        let parked = self.park();
        let app = step_app(&entry.plan.steps[i].tool, entry.resolved[i].as_ref().unwrap_or(&entry.args[i]), &entry.vars);
        self.show_in(mode, &title, parked, CursorAction::Think, None, app.clone());
        entry.plan.steps[i].status = StepStatus::Running;
        entry.plan.steps[i].result = None;
        (self.hooks.emit)(&entry.plan);

        let tool = entry.plan.steps[i].tool.clone();
        let args = entry.resolved[i].clone().unwrap_or_else(|| entry.args[i].clone());
        if tool == "screen.task"
            && let Some(task) = self.hooks.task.clone()
        {
            let goal = args.iter().find(|(k, _)| k == "goal").map(|(_, v)| v.clone()).unwrap_or_else(|| entry.plan.request.clone());
            let outcome = task(TaskRequest { plan_id: entry.plan.id.clone(), goal, mode, origin: entry.origin, policy: prefs.policy.clone(), stop: slot.stop.clone() }).await;
            let ok = outcome.ok;
            self.finish(entry, i, outcome);
            return ok;
        }
        if tool == "text.write"
            && let Some(write) = self.hooks.write.clone()
        {
            let outcome = write(super::write::WriteRequest { args, stop: slot.stop.clone() }).await;
            let ok = outcome.ok;
            self.finish(entry, i, outcome);
            return ok;
        }
        let vars = entry.vars.clone();
        let host = self.host.clone();
        let files = self.files.clone();
        let windows = self.windows;
        let watch = mode == Mode::Watch;
        let wait = self.hooks.front_wait;
        let (outcome, frame) = tauri::async_runtime::spawn_blocking(move || {
            let env = ExecEnv { windows, background: !watch, files: files() };
            let outcome = tools::execute(&tool, &args, &vars, host.as_ref(), &env);
            // Watch: point at what the step brought forward, once it has had a moment to appear.
            let frame = if watch && outcome.ok && tools::OPENS.contains(&tool.as_str()) {
                std::thread::sleep(wait);
                host.front_window()
            } else {
                None
            };
            (outcome, frame)
        })
        .await
        .unwrap_or_else(|_| (StepOutcome::failed("The step stopped unexpectedly."), None));
        let ok = outcome.ok;
        self.finish(entry, i, outcome);
        if !slot.stop.load(Ordering::SeqCst) {
            let at = match frame {
                Some(f) => {
                    self.show_in(mode, &title, f.center(), CursorAction::Point, Some(f), app.clone());
                    f.center()
                }
                None => parked,
            };
            self.show_in(mode, &title, at, CursorAction::Click, frame, app);
        }
        ok
    }

    fn finish(&self, entry: &mut Entry, i: usize, outcome: StepOutcome) {
        entry.vars.extend(outcome.vars.iter().cloned());
        let step = &mut entry.plan.steps[i];
        step.status = if outcome.ok { StepStatus::Done } else { StepStatus::Failed };
        step.result = Some(outcome.result.clone());
        log::info!("agent: step {} ({}) {}", step.id, step.tool, if outcome.ok { "done" } else { "failed" });
        let description = format!("{}: {}", step.title, outcome.result);
        let kind = if outcome.ok { Outcome::Done } else { Outcome::Failed };
        self.log.record(&entry.plan.id, &step.id, &description, kind, outcome.undo);
        (self.hooks.emit)(&entry.plan);
    }

    /// A heard request and nobody at the computer (L13 d): every step that
    /// has not run is skipped, with the reason, and the overlay goes away.
    fn apply_away(&self, entry: &mut Entry, mode: Mode) {
        let mut skipped: Vec<String> = Vec::new();
        for step in entry.plan.steps.iter_mut().filter(|s| matches!(s.status, StepStatus::Pending | StepStatus::WaitingApproval)) {
            step.status = StepStatus::Skipped;
            step.result = Some(AWAY.into());
            skipped.push(step.id.clone());
        }
        if let Some(first) = skipped.first() {
            let n = skipped.len();
            let description = format!("{AWAY} {n} step{} did not run.", if n == 1 { "" } else { "s" });
            self.log.record(&entry.plan.id, first, &description, Outcome::Denied, None);
            (self.hooks.emit)(&entry.plan);
        }
        log::info!("agent: a heard request stopped; nobody was at the computer");
        self.hide(mode);
    }

    /// Skips every step that has not run, records the stop, and hides the overlay.
    fn apply_stop(&self, entry: &mut Entry, mode: Mode) {
        let mut skipped: Vec<String> = Vec::new();
        for step in entry.plan.steps.iter_mut().filter(|s| matches!(s.status, StepStatus::Pending | StepStatus::WaitingApproval)) {
            step.status = StepStatus::Skipped;
            step.result = Some("Stopped before this step ran.".into());
            skipped.push(step.id.clone());
        }
        if let Some(first) = skipped.first() {
            let n = skipped.len();
            let description = format!("You stopped the plan. {n} step{} did not run.", if n == 1 { "" } else { "s" });
            self.log.record(&entry.plan.id, first, &description, Outcome::Denied, None);
            (self.hooks.emit)(&entry.plan);
        }
        self.hide(mode);
    }
}

#[cfg(test)]
pub mod tests {
    use super::super::files::tests::Sandbox;
    use super::super::plan::build_plan;
    use super::super::tools::tests::FakeHost;
    use super::*;
    use crate::db::Db;
    use serde_json::json;

    const SCREEN: Rect = Rect { x: 0.0, y: 0.0, width: 1000.0, height: 800.0 };

    pub struct Harness {
        pub rt: Arc<Runtime>,
        pub host: Arc<FakeHost>,
        events: Arc<Mutex<Vec<AgentPlan>>>,
        pub visuals: Arc<Mutex<Vec<AgentVisual>>>,
        said: Arc<Mutex<Vec<String>>>,
        sandbox: Sandbox,
    }

    fn harness_with(host: FakeHost) -> Harness {
        harness_full(host, None, Arc::new(|| true))
    }

    /// A harness with a screen-task runner and with the person there or not.
    fn harness_full(host: FakeHost, task: Option<TaskHook>, present: Present) -> Harness {
        let host = Arc::new(host);
        let events: Arc<Mutex<Vec<AgentPlan>>> = Arc::default();
        let visuals: Arc<Mutex<Vec<AgentVisual>>> = Arc::default();
        let said: Arc<Mutex<Vec<String>>> = Arc::default();
        let (plans_sink, visual_sink, said_sink) = (events.clone(), visuals.clone(), said.clone());
        let hooks = Hooks {
            emit: Arc::new(move |plan: &AgentPlan| plans_sink.lock().unwrap().push(plan.clone())),
            visual: Arc::new(move |v: &AgentVisual| visual_sink.lock().unwrap().push(v.clone())),
            screen: Arc::new(|| SCREEN),
            say: Arc::new(move |_plan: &str, text: &str| said_sink.lock().unwrap().push(text.to_string())),
            front_wait: Duration::ZERO,
            task,
            write: None,
            present,
        };
        let sandbox = Sandbox::new();
        let env = sandbox.env.clone();
        let files: FilesFactory = Arc::new(move || env.clone());
        let log = ActionLog::new(Arc::new(Db::open_in_memory().unwrap()));
        let rt = Arc::new(Runtime::new(host.clone(), log, files, hooks, false));
        Harness { rt, host, events, visuals, said, sandbox }
    }

    pub fn said(h: &Harness) -> Vec<String> {
        h.said.lock().unwrap().clone()
    }

    pub fn harness() -> Harness {
        harness_with(FakeHost::with_browser("Safari", "com.apple.Safari"))
    }

    pub fn plan_with(h: &Harness, request: &str, engine: Result<serde_json::Value, String>, policy: &Policy) -> AgentPlan {
        let built = build_plan(request, engine, false, crate::db::new_id(), crate::db::now_iso()).unwrap();
        h.rt.insert(built, Vars::new(), policy)
    }

    /// Plans under the default policy (Auto).
    fn plan(h: &Harness, request: &str, engine: Result<serde_json::Value, String>) -> AgentPlan {
        plan_with(h, request, engine, &Policy::default())
    }

    fn prefs(mode: Mode, permission: PermissionMode) -> RunPrefs {
        RunPrefs { mode, policy: Policy { mode: permission, rules: CustomRules::default() } }
    }

    fn watch() -> RunPrefs {
        prefs(Mode::Watch, PermissionMode::Auto)
    }

    fn actions(h: &Harness) -> Vec<(bool, Option<CursorAction>)> {
        h.visuals.lock().unwrap().iter().map(|v| (v.active, v.cursor.map(|c| c.action))).collect()
    }

    /// An open step, a look-up step, and a delete that Auto pauses for.
    fn three_steps() -> serde_json::Value {
        json!({"summary": "Docs, browser, old file", "steps": [
            {"title": "Open the docs", "tool": "open.url", "args": {"url": "https://example.com/docs"}},
            {"title": "Find the browser", "tool": "system.default_browser", "args": {}},
            {"title": "Trash the old zip", "tool": "files.trash", "args": {"path": "~/Downloads/old.zip"}}
        ]})
    }

    #[test]
    fn ad_blocker_acceptance_flow_without_the_engine() {
        let h = harness();
        tauri::async_runtime::block_on(async {
            let p = plan(&h, "Use my settings and install an extension that is the best ad blocker", Err("unavailable".into()));
            assert!(p.model.contains("built-in"));
            // Auto: look-ups and the curated store page run; installing pauses.
            let verdicts: Vec<Option<VerdictKind>> = p.steps.iter().map(|s| s.verdict).collect();
            assert_eq!(verdicts, vec![Some(VerdictKind::Run), Some(VerdictKind::Run), Some(VerdictKind::Run), Some(VerdictKind::Pause)]);
            assert_eq!(p.steps[3].reason.as_deref(), Some("Installing software changes your Mac."));
            let ran = h.rt.run(&p.id, &watch()).await.unwrap();
            let s = &ran.steps;
            assert_eq!(s[0].status, StepStatus::Done);
            assert_eq!(s[0].result.as_deref(), Some("Safari"), "the default browser step names the browser");
            assert_eq!(s[1].status, StepStatus::Done);
            let rec = s[1].result.as_deref().unwrap();
            assert!(rec.starts_with("uBlock Origin Lite for Safari."), "{rec}");
            assert!(rec.contains("open source"), "the recommendation states why: {rec}");
            assert_eq!(s[2].status, StepStatus::Done);
            assert_eq!(s[2].detail.as_deref(), Some("Opens https://apps.apple.com/app/id6745342698 in your default browser."));
            assert_eq!(h.host.opened(), vec!["https://apps.apple.com/app/id6745342698".to_string()]);
            assert_eq!(s[3].status, StepStatus::WaitingApproval, "installing waits for the user");
            assert!(s[3].detail.as_deref().unwrap().contains("https://apps.apple.com/app/id6745342698"));
            assert!(s[3].result.is_none());

            // Running again does not get past the step that waits.
            let again = h.rt.run(&p.id, &watch()).await.unwrap();
            assert_eq!(again.steps[3].status, StepStatus::WaitingApproval);
            assert_eq!(h.host.opened().len(), 1);

            let step = h.rt.approve(&p.id, "s4", &watch()).await.unwrap();
            assert_eq!(step.status, StepStatus::Done);
            assert_eq!(step.result.unwrap(), tools::handoff_text());
            assert_eq!(h.host.opened().len(), 2, "approval opens the store page; nothing installs");
            assert!(h.rt.approve(&p.id, "s4", &watch()).await.is_err());

            let log = h.rt.log_entries();
            assert_eq!(log.len(), 4);
            assert!(log.iter().all(|e| e.outcome == Outcome::Done && !e.undoable));
            assert!(log[3].description.starts_with("Find your default browser: Safari"));
        });
        let events = h.events.lock().unwrap();
        assert!(events.len() >= 9, "every change is announced ({})", events.len());
        assert!(events.iter().any(|p| p.steps[0].status == StepStatus::Running));
        assert!(events.iter().any(|p| p.steps[3].status == StepStatus::WaitingApproval));
        assert_eq!(h.visuals.lock().unwrap().last().map(|v| v.active), Some(false), "the overlay goes away at the end");
    }

    #[test]
    fn watch_mode_points_at_what_opened_and_thinks_while_waiting() {
        let frame = Rect { x: 100.0, y: 50.0, width: 800.0, height: 600.0 };
        let h = harness_with(FakeHost { frame: Some(frame), ..FakeHost::with_browser("Safari", "com.apple.Safari") });
        tauri::async_runtime::block_on(async {
            let p = plan(&h, "docs and a folder", Ok(three_steps()));
            let ran = h.rt.run(&p.id, &watch()).await.unwrap();
            assert_eq!(ran.steps[2].status, StepStatus::WaitingApproval);
            use CursorAction::*;
            assert_eq!(actions(&h), vec![(true, Some(Think)), (true, Some(Point)), (true, Some(Click)), (true, Some(Think)), (true, Some(Click)), (true, Some(Think))]);
            let visuals = h.visuals.lock().unwrap().clone();
            assert!(visuals.iter().all(|v| v.mode == Mode::Watch));
            assert_eq!(visuals[0].label.as_deref(), Some("Open the docs"));
            assert_eq!(visuals[0].cursor.map(|c| (c.x, c.y)), Some((500.0, 96.0)), "parked near the top centre");
            assert_eq!(visuals[1].target, Some(frame));
            assert_eq!(visuals[1].cursor.map(|c| (c.x, c.y)), Some((500.0, 350.0)), "pointing at the window's centre");
            assert_eq!(visuals[3].target, None, "a look-up step has no window to point at");
            assert_eq!(visuals[5].label.as_deref(), Some("Trash the old zip"));
            assert_eq!(h.host.opened(), vec!["https://example.com/docs".to_string()], "Watch brings the page forward");

            h.rt.deny(&p.id, "s3", Mode::Watch).await.unwrap();
            assert_eq!(actions(&h).last(), Some(&(false, None)), "declining ends the run");
        });
    }

    #[test]
    fn ghost_mode_opens_in_the_background_and_never_points() {
        let frame = Rect { x: 100.0, y: 50.0, width: 800.0, height: 600.0 };
        let h = harness_with(FakeHost { frame: Some(frame), ..FakeHost::with_browser("Safari", "com.apple.Safari") });
        tauri::async_runtime::block_on(async {
            let answer = json!({"summary": "Docs", "steps": [
                {"title": "Open the docs", "tool": "open.url", "args": {"url": "https://example.com/docs"}},
                {"title": "Open Notes", "tool": "open.app", "args": {"name": "Notes"}}
            ]});
            let p = plan(&h, "open the docs and notes", Ok(answer));
            let ran = h.rt.run(&p.id, &prefs(Mode::Ghost, PermissionMode::Auto)).await.unwrap();
            assert!(ran.steps.iter().all(|s| s.status == StepStatus::Done));
            assert_eq!(h.host.opened(), vec!["https://example.com/docs [background]".to_string(), "app Notes [background]".to_string()]);
            use CursorAction::*;
            assert_eq!(actions(&h), vec![(true, Some(Think)), (true, Some(Click)), (true, Some(Think)), (true, Some(Click)), (false, None)]);
            assert!(h.visuals.lock().unwrap().iter().all(|v| v.mode == Mode::Ghost && v.target.is_none()));
        });
    }

    #[test]
    fn stopping_a_waiting_plan_skips_the_rest() {
        let h = harness();
        std::fs::write(h.sandbox.path("Downloads/old.zip"), "zip").unwrap();
        tauri::async_runtime::block_on(async {
            let p = plan(&h, "docs and a folder", Ok(three_steps()));
            h.rt.run(&p.id, &watch()).await.unwrap();
            h.rt.stop(&p.id, Mode::Watch).unwrap();
            let events = h.events.lock().unwrap().clone();
            let last = events.last().unwrap();
            assert_eq!(last.steps[2].status, StepStatus::Skipped);
            assert_eq!(last.steps[2].result.as_deref(), Some("Stopped before this step ran."));
            assert_eq!(actions(&h).last(), Some(&(false, None)));
            let log = h.rt.log_entries();
            assert_eq!(log[0].outcome, Outcome::Denied);
            assert!(log[0].description.starts_with("You stopped the plan. 1 step"), "{}", log[0].description);
            assert!(h.rt.approve(&p.id, "s3", &watch()).await.is_err(), "a stopped step cannot be approved");
            assert!(h.sandbox.path("Downloads/old.zip").exists(), "the stopped step never ran");
            assert!(h.rt.stop("no-such-plan", Mode::Watch).is_err());
        });
    }

    #[test]
    fn stopping_mid_step_lets_the_step_finish_then_skips_the_rest() {
        let (release, gate) = std::sync::mpsc::channel();
        let host = FakeHost { gate: Mutex::new(Some(gate)), ..FakeHost::with_browser("Safari", "com.apple.Safari") };
        let h = harness_with(host);
        let p = plan(&h, "docs and a folder", Ok(three_steps()));
        let rt = h.rt.clone();
        let id = p.id.clone();
        let run = tauri::async_runtime::spawn(async move { rt.run(&id, &watch()).await });
        // Wait until the first step is running (its open_url is held at the gate).
        let started = std::time::Instant::now();
        while !h.events.lock().unwrap().iter().any(|e| e.steps[0].status == StepStatus::Running) {
            assert!(started.elapsed() < Duration::from_secs(5), "the first step never started");
            std::thread::sleep(Duration::from_millis(5));
        }
        h.rt.stop(&p.id, Mode::Watch).unwrap();
        assert!(h.host.opened().is_empty(), "stop returns without waiting for the step");
        release.send(()).unwrap();
        let ran = tauri::async_runtime::block_on(run).unwrap().unwrap();
        assert_eq!(ran.steps[0].status, StepStatus::Done, "the current step finishes");
        assert_eq!(ran.steps[1].status, StepStatus::Skipped);
        assert_eq!(ran.steps[2].status, StepStatus::Skipped);
        assert_eq!(h.host.opened(), vec!["https://example.com/docs".to_string()]);
        let acts = actions(&h);
        assert_eq!(acts.last(), Some(&(false, None)));
        assert!(!acts.contains(&(true, Some(CursorAction::Click))), "no click is shown after a stop");
        assert!(h.rt.log_entries().iter().any(|e| e.outcome == Outcome::Denied && e.description.contains("2 steps did not run")));
    }

    #[test]
    fn declining_skips_the_step_and_stops() {
        let h = harness();
        tauri::async_runtime::block_on(async {
            let p = plan(&h, "install an ad blocker extension", Err("timeout".into()));
            h.rt.run(&p.id, &watch()).await.unwrap();
            assert!(h.rt.deny(&p.id, "s1", Mode::Watch).await.is_err(), "only a waiting step can be declined");
            let step = h.rt.deny(&p.id, "s4", Mode::Watch).await.unwrap();
            assert_eq!(step.status, StepStatus::Skipped);
            assert_eq!(h.host.opened().len(), 1);
            let log = h.rt.log_entries();
            assert_eq!(log[0].outcome, Outcome::Denied);
            assert!(h.rt.run("no-such-plan", &watch()).await.is_err());
        });
    }

    #[test]
    fn a_step_without_its_input_fails_calmly() {
        let h = harness();
        tauri::async_runtime::block_on(async {
            let answer = json!({"summary": "Open the store", "steps": [
                {"title": "Open the store page", "tool": "open.url", "args": {"url": "{recommendation.url}"}},
                {"title": "Find the browser", "tool": "system.default_browser", "args": {}}
            ]});
            let p = plan(&h, "open the ad blocker store page", Ok(answer));
            let ran = h.rt.run(&p.id, &watch()).await.unwrap();
            assert_eq!(ran.steps[0].status, StepStatus::Failed);
            assert!(ran.steps[0].result.as_deref().unwrap().contains("the recommended extension"));
            assert_eq!(ran.steps[1].status, StepStatus::Pending, "a failure stops the run");
            assert!(h.host.opened().is_empty());
            assert_eq!(actions(&h).last(), Some(&(false, None)), "a failure hides the overlay");
        });
    }

    #[test]
    fn approved_file_moves_can_be_undone() {
        let h = harness();
        std::fs::write(h.sandbox.path("Downloads/invoice.pdf"), "pdf").unwrap();
        std::fs::write(h.sandbox.path("Secrets/key.txt"), "secret").unwrap();
        tauri::async_runtime::block_on(async {
            let answer = json!({"summary": "File the invoice", "steps": [
                {"title": "Make a folder", "tool": "files.make_folder", "args": {"path": "~/Downloads/Invoices"}},
                {"title": "Move the invoice", "tool": "files.move", "args": {"from": "~/Downloads/invoice.pdf", "to": "~/Downloads/Invoices"}},
                {"title": "Trash the key", "tool": "files.trash", "args": {"path": "~/Secrets/key.txt"}}
            ]});
            // Manual mode: every step waits for its own one-time OK.
            let manual = prefs(Mode::Watch, PermissionMode::Manual);
            let p = plan_with(&h, "file my invoice", Ok(answer), &manual.policy);
            let ran = h.rt.run(&p.id, &manual).await.unwrap();
            assert_eq!(ran.steps[0].status, StepStatus::WaitingApproval, "changes wait for the user");
            assert!(!h.sandbox.path("Downloads/Invoices").exists());
            h.rt.approve(&p.id, "s1", &manual).await.unwrap();
            let after = h.rt.run(&p.id, &manual).await.unwrap();
            assert_eq!(after.steps[1].status, StepStatus::WaitingApproval, "the first OK does not carry over");
            let moved = h.rt.approve(&p.id, "s2", &manual).await.unwrap();
            assert_eq!(moved.status, StepStatus::Done, "{:?}", moved.result);
            assert!(h.sandbox.path("Downloads/Invoices/invoice.pdf").exists());
            let trashed = h.rt.approve(&p.id, "s3", &manual).await.unwrap();
            assert_eq!(trashed.status, StepStatus::Failed, "outside the approved folders");
            assert!(h.sandbox.path("Secrets/key.txt").exists());

            let log = h.rt.log_entries();
            let move_entry = log.iter().find(|e| e.step_id == "s2").unwrap().clone();
            assert!(move_entry.undoable);
            let undone = h.rt.undo(&move_entry.id).await.unwrap();
            assert_eq!(undone.outcome, Outcome::Undone);
            assert!(!undone.undoable);
            assert!(h.sandbox.path("Downloads/invoice.pdf").exists());
            assert!(h.rt.undo(&move_entry.id).await.unwrap_err().contains("already undone"));
            let folder = log.iter().find(|e| e.step_id == "s1").unwrap().clone();
            h.rt.undo(&folder.id).await.unwrap();
            assert!(!h.sandbox.path("Downloads/Invoices").exists());
        });
    }

    #[test]
    fn manual_pauses_everything_and_a_later_rogue_run_decides_again() {
        let h = harness();
        tauri::async_runtime::block_on(async {
            let manual = prefs(Mode::Watch, PermissionMode::Manual);
            let p = plan_with(&h, "install the best ad blocker extension", Err("unavailable".into()), &manual.policy);
            assert!(p.steps.iter().all(|s| s.needs_approval && s.verdict == Some(VerdictKind::Pause)));
            assert_eq!(p.steps[0].reason.as_deref(), Some("Manual mode asks before every step."));
            assert_eq!(p.steps[2].args.as_ref().unwrap()["url"], "{recommendation.url}", "planned arguments are shown as planned");

            // The user switches to Rogue before pressing Run: pending steps are decided again.
            let rogue = prefs(Mode::Watch, PermissionMode::Rogue);
            let ran = h.rt.run(&p.id, &rogue).await.unwrap();
            assert!(ran.steps.iter().all(|s| s.status == StepStatus::Done), "{:?}", ran.steps);
            assert!(ran.steps.iter().all(|s| s.verdict == Some(VerdictKind::Run) && !s.needs_approval));
            assert_eq!(ran.steps[3].result.as_deref(), Some(tools::handoff_text().as_str()), "Rogue hands off without pausing; the user still clicks Install");
            assert_eq!(ran.steps[2].args.as_ref().unwrap()["url"], "https://apps.apple.com/app/id6745342698", "then exactly as they ran");
        });
    }

    #[test]
    fn blocked_steps_never_run_in_any_mode() {
        let h = harness();
        tauri::async_runtime::block_on(async {
            let answer = json!({"summary": "Keychain and docs", "steps": [
                {"title": "Look up a saved password", "tool": "script.applescript", "args": {"source": "tell application \"Keychain Access\" to activate"}},
                {"title": "Open the docs", "tool": "open.url", "args": {"url": "https://example.com/docs"}}
            ]});
            let rogue = prefs(Mode::Watch, PermissionMode::Rogue);
            let p = plan_with(&h, "keychain and the docs", Ok(answer), &rogue.policy);
            assert_eq!((p.steps[0].status, p.steps[0].verdict), (StepStatus::Skipped, Some(VerdictKind::Block)));
            assert!(p.steps[0].result.as_deref().unwrap().contains("passwords"));
            let log = h.rt.log_entries();
            assert_eq!(log[0].outcome, Outcome::Denied);
            assert!(log[0].description.contains("blocked"), "{}", log[0].description);
            let ran = h.rt.run(&p.id, &rogue).await.unwrap();
            assert_eq!(ran.steps[0].status, StepStatus::Skipped);
            assert_eq!(ran.steps[1].status, StepStatus::Done, "the rest of the plan carries on");
            assert!(h.host.ran.lock().unwrap().is_empty(), "the script never ran");
        });
    }

    #[test]
    fn custom_rules_trust_folders_and_ask_for_the_rest() {
        let h = harness();
        tauri::async_runtime::block_on(async {
            let rules = CustomRules { trusted_folders: vec!["~/Downloads".into()], ..CustomRules::default() };
            let custom = RunPrefs { mode: Mode::Watch, policy: Policy { mode: PermissionMode::Custom, rules } };
            let answer = json!({"summary": "Tidy", "steps": [
                {"title": "Make a folder", "tool": "files.make_folder", "args": {"path": "~/Downloads/Text"}},
                {"title": "Open Notes", "tool": "open.app", "args": {"name": "Notes"}},
                {"title": "Run a Shortcut", "tool": "shortcuts.run", "args": {"name": "Tidy"}}
            ]});
            let p = plan_with(&h, "tidy up", Ok(answer), &custom.policy);
            let ran = h.rt.run(&p.id, &custom).await.unwrap();
            assert_eq!(ran.steps[0].status, StepStatus::Done, "inside a trusted folder");
            assert_eq!(ran.steps[0].reason.as_deref(), Some("Inside a folder your custom rules trust."));
            assert_eq!(ran.steps[1].status, StepStatus::Done, "look-ups are allowed by default");
            assert_eq!(ran.steps[2].status, StepStatus::WaitingApproval, "changes ask by default");
            assert!(h.sandbox.path("Downloads/Text").is_dir());
            assert!(h.host.ran.lock().unwrap().is_empty());
        });
    }

    #[test]
    fn flow_says_the_plan_asks_for_its_ok_and_reports_the_outcome() {
        let h = harness();
        tauri::async_runtime::block_on(async {
            let p = plan(&h, "install the best ad blocker extension", Err("unavailable".into()));
            let opening = "Here's my plan: find your default browser, pick a trusted ad blocker for it, and open its store page. You'll click Install yourself.";
            assert_eq!(p.reply.as_deref(), Some(opening));
            assert_eq!(said(&h), vec![opening.to_string()]);
            let ran = h.rt.run(&p.id, &watch()).await.unwrap();
            let ask = "I need your OK to install it (you click Install in the store). Installing software changes your Mac.";
            assert_eq!(ran.reply.as_deref(), Some(ask));
            assert_eq!(said(&h).last().map(String::as_str), Some(ask));
            // Pressing Run again while it waits says nothing new.
            h.rt.run(&p.id, &watch()).await.unwrap();
            assert_eq!(said(&h).len(), 2);
            h.rt.approve(&p.id, "s4", &watch()).await.unwrap();
            assert_eq!(said(&h).last().cloned(), Some(tools::handoff_text()), "the outcome is the last result");
            // A finished plan run again does not repeat itself.
            h.rt.run(&p.id, &watch()).await.unwrap();
            assert_eq!(said(&h).len(), 3);
        });
    }

    #[test]
    fn failures_and_blocked_steps_are_explained() {
        let h = harness();
        tauri::async_runtime::block_on(async {
            let missing = json!({"summary": "Open the store", "steps": [{"title": "Open the store page", "tool": "open.url", "args": {"url": "{recommendation.url}"}}]});
            let p = plan(&h, "open the store page", Ok(missing));
            assert_eq!(p.reply.as_deref(), Some("Open the store"), "an on-device plan is said as its summary");
            h.rt.run(&p.id, &watch()).await.unwrap();
            let last = said(&h).last().cloned().unwrap();
            assert!(last.starts_with("I could not open the store page. This step needed the recommended extension"), "{last}");

            let blocked = json!({"summary": "Keychain and docs", "steps": [
                {"title": "Look up a saved password", "tool": "script.applescript", "args": {"source": "tell application \"Keychain Access\" to activate"}},
                {"title": "Open the docs", "tool": "open.url", "args": {"url": "https://example.com/docs"}}
            ]});
            let p = plan(&h, "keychain and docs", Ok(blocked));
            h.rt.run(&p.id, &watch()).await.unwrap();
            assert_eq!(said(&h).last().map(String::as_str), Some("Opened https://example.com/docs. I skipped a step I'm never allowed to do."));
        });
    }

    #[test]
    fn escape_stops_the_run_on_screen() {
        let h = harness();
        tauri::async_runtime::block_on(async {
            let p = plan(&h, "docs and an old file", Ok(three_steps()));
            assert!(!h.rt.stop_active(Mode::Watch), "nothing is running yet");
            h.rt.run(&p.id, &watch()).await.unwrap();
            assert!(h.rt.stop_active(Mode::Watch), "a plan waiting for its OK is still on screen");
            let last = h.events.lock().unwrap().last().cloned().unwrap();
            assert_eq!(last.steps[2].status, StepStatus::Skipped);
            assert!(!h.rt.stop_active(Mode::Watch));
        });
    }

    /* ------------------------------------------- a request the listener heard (L13) */

    fn rogue() -> RunPrefs {
        prefs(Mode::Watch, PermissionMode::Rogue)
    }

    /// A plan stored for a request of this origin, planned under the person's Rogue setting.
    fn plan_from(h: &Harness, origin: Origin, engine: serde_json::Value) -> AgentPlan {
        let built = build_plan("docs and files", Ok(engine), false, crate::db::new_id(), crate::db::now_iso()).unwrap();
        h.rt.insert_from(built, Vars::new(), &rogue().policy, origin)
    }

    /// An open step, a read-only command, a delete, and a second delete.
    fn heard_steps() -> serde_json::Value {
        json!({"summary": "Docs and files", "steps": [
            {"title": "Open the docs", "tool": "open.url", "args": {"url": "https://example.com/docs"}},
            {"title": "List the folder", "tool": "shell.run", "args": {"command": "ls"}},
            {"title": "Trash the old zip", "tool": "files.trash", "args": {"path": "~/Downloads/old.zip"}},
            {"title": "Trash the other zip", "tool": "files.trash", "args": {"path": "~/Downloads/other.zip"}}
        ]})
    }

    /// Rule (a) for a plan's own steps, and what `run_plan_heard` used to do
    /// by hand: with the person's mode on Rogue, a heard plan runs what Auto
    /// runs and pauses for the rest; the person's own plan runs everything.
    #[test]
    fn heard_plan_runs_in_auto_at_most_under_rogue_settings() {
        let h = harness();
        std::fs::write(h.sandbox.path("Downloads/old.zip"), "zip").unwrap();
        std::fs::write(h.sandbox.path("Downloads/other.zip"), "zip").unwrap();
        tauri::async_runtime::block_on(async {
            let p = plan_from(&h, Origin::Heard, heard_steps());
            assert_eq!(h.rt.origin(&p.id), Some(Origin::Heard));
            // Decided as Auto when it is stored, although the settings say Rogue.
            let verdicts: Vec<Option<VerdictKind>> = p.steps.iter().map(|s| s.verdict).collect();
            assert_eq!(verdicts, vec![Some(VerdictKind::Run), Some(VerdictKind::Run), Some(VerdictKind::Pause), Some(VerdictKind::Pause)]);
            assert!(!p.steps.iter().any(|s| s.reason.as_deref().is_some_and(|r| r.contains("Rogue"))), "no step of a heard plan is decided by Rogue");
            let ran = h.rt.run(&p.id, &rogue()).await.unwrap();
            assert_eq!(ran.steps[0].status, StepStatus::Done, "a look-up runs, as in Auto");
            assert_eq!(ran.steps[1].status, StepStatus::Done, "a read-only command runs, as in Auto");
            assert_eq!(ran.steps[2].status, StepStatus::WaitingApproval, "a delete waits for the person, although their own mode is Rogue");
            assert!(h.sandbox.path("Downloads/old.zip").exists() && h.sandbox.path("Downloads/other.zip").exists(), "nothing was deleted");

            // The same plan as the person's own request, in their Rogue mode, runs to the end.
            let own = plan_from(&h, Origin::Person, heard_steps());
            assert_eq!(h.rt.origin(&own.id), Some(Origin::Person));
            let ran = h.rt.run(&own.id, &rogue()).await.unwrap();
            assert!(ran.steps.iter().all(|s| s.verdict == Some(VerdictKind::Run) && s.status == StepStatus::Done), "Rogue runs every step of the person's own plan");
            assert!(!h.sandbox.path("Downloads/old.zip").exists() && !h.sandbox.path("Downloads/other.zip").exists());
        });
    }

    /// A command that is not on the read-only list never becomes a step,
    /// heard or not; a script that sends waits for the person in a heard plan.
    #[test]
    fn heard_plan_commands_and_scripts_keep_their_limits() {
        let h = harness();
        tauri::async_runtime::block_on(async {
            let unsafe_command = json!({"summary": "Clean up", "steps": [
                {"title": "Remove everything", "tool": "shell.run", "args": {"command": "rm -rf ~/Documents"}}
            ]});
            let refused = super::super::plan::build_plan_from(Origin::Heard, "clean up", Ok(unsafe_command), false, crate::db::new_id(), crate::db::now_iso());
            assert!(refused.is_err(), "a plan with a command that changes things is not a plan");
            let steps = json!({"summary": "Mail", "steps": [
                {"title": "List the folder", "tool": "shell.run", "args": {"command": "ls"}},
                {"title": "Send the mail", "tool": "script.applescript", "args": {"source": "tell application \"Mail\" to send every outgoing message"}}
            ]});
            let p = plan_from(&h, Origin::Heard, steps.clone());
            let ran = h.rt.run(&p.id, &rogue()).await.unwrap();
            assert_eq!(ran.steps[0].status, StepStatus::Done, "a read-only command runs, as in Auto");
            assert_eq!(ran.steps[1].status, StepStatus::WaitingApproval, "a script that sends waits for the person");
            assert_eq!(ran.steps[1].verdict, Some(VerdictKind::Pause));
            // The person's own plan in Rogue would have run the script.
            let own = plan_from(&h, Origin::Person, steps);
            assert_eq!(own.steps[1].verdict, Some(VerdictKind::Run));
        });
    }

    /// The person's OK runs one step. What follows keeps the cap: the second
    /// delete waits again, although Approve was pressed with Rogue in Settings.
    #[test]
    fn heard_plan_approval_runs_one_step_and_keeps_the_cap() {
        let h = harness();
        std::fs::write(h.sandbox.path("Downloads/old.zip"), "zip").unwrap();
        std::fs::write(h.sandbox.path("Downloads/other.zip"), "zip").unwrap();
        tauri::async_runtime::block_on(async {
            let p = plan_from(&h, Origin::Heard, heard_steps());
            h.rt.run(&p.id, &rogue()).await.unwrap();
            let step = h.rt.approve(&p.id, "s3", &rogue()).await.unwrap();
            assert_eq!(step.status, StepStatus::Done, "the approved step ran: {:?}", step.result);
            assert!(h.sandbox.path("Downloads/other.zip").exists(), "the other delete did not");
            let after = h.events.lock().unwrap().last().cloned().unwrap();
            assert_eq!(after.steps[3].status, StepStatus::WaitingApproval, "the next delete asks again: one OK does not lift the cap");
            assert_eq!(after.steps[3].verdict, Some(VerdictKind::Pause));
            // Run pressed again by the person changes nothing about that.
            let again = h.rt.run(&p.id, &rogue()).await.unwrap();
            assert_eq!(again.steps[3].status, StepStatus::WaitingApproval);
        });
    }

    /// The first finding of the third review: a screen task that comes from a
    /// heard request gets the run's capped policy from the runtime, never the
    /// person's own mode, and a Send inside it waits for the person.
    #[test]
    fn heard_screen_task_gets_the_capped_policy_not_the_persons_mode() {
        use flowship_core::ui_risk::{UiAction, UiKind, decide_ui};
        let seen: Arc<Mutex<Vec<(Origin, Policy, String)>>> = Arc::default();
        let sink = seen.clone();
        let task: TaskHook = Arc::new(move |request: TaskRequest| {
            let sink = sink.clone();
            Box::pin(async move {
                // What the screen task starts with, exactly as the app builds it.
                let start = super::super::task_start(request);
                sink.lock().unwrap().push((start.origin, Policy { mode: start.permission, rules: start.rules }, start.goal));
                StepOutcome::done("Done.")
            })
        });
        let h = harness_full(FakeHost::with_browser("Safari", "com.apple.Safari"), Some(task), Arc::new(|| true));
        let loose = CustomRules { send: flowship_core::permissions::Rule::Allow, ..CustomRules::default() };
        tauri::async_runtime::block_on(async {
            for (settings, origin) in
                [(rogue(), Origin::Heard), (RunPrefs { mode: Mode::Ghost, policy: Policy { mode: PermissionMode::Custom, rules: loose.clone() } }, Origin::Heard), (rogue(), Origin::Person)]
            {
                let built = super::super::plan::screen_task_plan("reply yes to Sam's email", "reply yes to Sam's email", "Groq", crate::db::new_id(), crate::db::now_iso());
                let p = h.rt.insert_from(built, Vars::new(), &settings.policy, origin);
                let ran = h.rt.run(&p.id, &settings).await.unwrap();
                assert_eq!(ran.steps[0].status, StepStatus::Done);
            }
        });
        let seen = seen.lock().unwrap().clone();
        assert_eq!(seen.len(), 3);
        // Share: a send-type step that Rogue runs (Send itself always asks, in every mode).
        let send = UiAction { kind: UiKind::Press, role: "AXButton", label: "Share", app: "Mail", bundle_id: "com.apple.mail", ..UiAction::default() };
        // Heard, with Rogue in Settings: Auto, and Send waits.
        assert_eq!((seen[0].0, &seen[0].1), (Origin::Heard, &Policy { mode: PermissionMode::Auto, rules: CustomRules::default() }));
        assert!(decide_ui(&send, seen[0].1.mode, &seen[0].1.rules).pauses(), "every Send inside a heard screen task asks");
        // Heard, with Custom rules that allow sends: Auto, and the loose rules are not handed down.
        assert_eq!((seen[1].0, &seen[1].1), (Origin::Heard, &Policy { mode: PermissionMode::Auto, rules: CustomRules::default() }));
        assert!(decide_ui(&send, seen[1].1.mode, &seen[1].1.rules).pauses());
        // The person's own request keeps Rogue.
        assert_eq!((seen[2].0, seen[2].1.mode), (Origin::Person, PermissionMode::Rogue));
        assert!(!decide_ui(&send, seen[2].1.mode, &seen[2].1.rules).pauses());
        assert_eq!(seen[0].2, "reply yes to Sam's email");
    }

    /// Rule (d) inside the run: a heard plan does nothing while the screen is
    /// locked or the person is away, and Flow does not speak to an empty room.
    #[test]
    fn heard_plan_does_nothing_while_the_person_is_away() {
        let there = Arc::new(AtomicBool::new(false));
        let flag = there.clone();
        let h = harness_full(FakeHost::with_browser("Safari", "com.apple.Safari"), None, Arc::new(move || flag.load(Ordering::SeqCst)));
        tauri::async_runtime::block_on(async {
            let p = plan_from(&h, Origin::Heard, heard_steps());
            assert!(said(&h).is_empty(), "the plan is not spoken while nobody is there");
            let ran = h.rt.run(&p.id, &rogue()).await.unwrap();
            assert!(ran.steps.iter().all(|s| s.status == StepStatus::Skipped && s.result.as_deref() == Some(AWAY)), "{:?}", ran.steps.iter().map(|s| s.status).collect::<Vec<_>>());
            assert!(h.host.opened().is_empty() && h.host.ran.lock().unwrap().is_empty(), "nothing ran");
            assert!(said(&h).is_empty());
            assert!(h.rt.log_entries().iter().any(|e| e.description.starts_with(AWAY)));

            // The person comes back and approves a step, then leaves: the step does not run.
            there.store(true, Ordering::SeqCst);
            let p = plan_from(&h, Origin::Heard, heard_steps());
            h.rt.run(&p.id, &rogue()).await.unwrap();
            let opened = h.host.opened().len();
            there.store(false, Ordering::SeqCst);
            let step = h.rt.approve(&p.id, "s3", &rogue()).await.unwrap();
            assert_eq!(step.status, StepStatus::Skipped);
            assert_eq!(h.host.opened().len(), opened);

            // The person's own plan does not depend on this check.
            let own = plan_from(&h, Origin::Person, three_steps());
            let ran = h.rt.run(&own.id, &watch()).await.unwrap();
            assert_eq!(ran.steps[0].status, StepStatus::Done);
        });
    }
}
