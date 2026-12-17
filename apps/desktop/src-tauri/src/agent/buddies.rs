//! Flow Buddies at run time (idea 7). The rules (when, how many, the usage
//! estimate) are in `flowship_core::buddies`.
//!
//! Flow calls Buddies with the `call_buddies` tool, naming the parts. Before
//! any Buddy starts, the user is asked through the approval queue
//! (`crate::approvals::ask`, `Source::Buddies`) in plain words: the task will
//! use their usage about N times faster, with an estimate computed from the
//! task so far and the ceiling at which Buddies stop. No, or no answer, and
//! Flow does the task alone, and that no stands for the rest of the task.
//! Stop ends the wait for the answer at once.
//!
//! Once allowed, each Buddy has its own conversation on the same model, with
//! the same rules and tools as Flow (one cached prefix), and does one part.
//! Buddies think at the same time, up to `crate::device::buddy_limit`, and
//! share one screen through a lease: a Buddy holds the screen from its first
//! action in a turn through the end of that turn, and keeps holding it into
//! its next turn when the turn ended with a reading, so a reading and the
//! actions that follow it are never split. That hold into the next turn lasts
//! at most `HOLD_LIMIT` while the model thinks (or waits on Premium's pacing):
//! then the screen goes to the others, and the Buddy reads again before an
//! action that depends on what it saw. When another Buddy used the
//! screen since a Buddy's last step, its next action that depends on what
//! it saw (element ids, focus) is refused with a request to read again:
//! element ids are good only within one Buddy's hold. Every action goes
//! through the same permission checks as Flow's. A note from the user, Stop,
//! or the usage ceiling ends every Buddy at once. What each did comes back
//! to Flow as one tool result, and the total usage is shown to the user.

use crate::code::events::Usage;
use crate::code::session::{ModelTurn, Stop, TextSink, ToolCall};
use flowship_core::approvals::{Choice, Outcome, Request, Scope, Source};
use flowship_core::buddies::{Split, Verdict};
use flowship_core::listen::Origin;
use futures_util::future::{BoxFuture, join_all};
use serde::Serialize;
use serde_json::{Value, json};
use std::future::Future;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;
use tokio::sync::{Mutex as AsyncMutex, MutexGuard as AsyncGuard, Semaphore};

/// Turns one Buddy may take before it stops and reports.
const MAX_TURNS: usize = 80;
/// Actions one Buddy may take.
const MAX_ACTIONS: usize = 150;
/// How often a waiting Buddy looks at Stop and for a note.
const POLL: Duration = Duration::from_millis(25);
/// How long a Buddy keeps the screen after a reading while its model thinks
/// about the next turn; then the others may use it (item 4 of the second review).
pub const HOLD_LIMIT: Duration = Duration::from_secs(20);

/// Tools that only look, so the screen lease carries over to the next turn after them.
pub fn is_reading(name: &str) -> bool {
    matches!(name, "read_screen" | "find" | "look")
}

/// Tools whose meaning depends on the last reading (element ids or the focus).
pub fn depends_on_screen(name: &str) -> bool {
    matches!(name, "click" | "type" | "set_value" | "press_keys" | "scroll" | "choose_menu")
}

/// A Buddy's conversation: the screen-task model, or a scripted one in tests.
pub trait Model: Send {
    fn next<'a>(&'a mut self, on_text: &'a TextSink<'a>) -> BoxFuture<'a, Result<ModelTurn, String>>;
    /// Adds tool results (Anthropic `tool_result` blocks).
    fn add(&mut self, blocks: Vec<Value>);
}

/// Where a Buddy's actions run. The real host runs them like Flow's own
/// actions, through the user's permission mode.
pub trait Host: Send + Sync {
    fn act<'a>(&'a self, buddy: usize, call: &'a ToolCall) -> BoxFuture<'a, (Vec<Value>, bool)>;
}

/// What the Agent screen shows, as `flow-buddies` events (`BuddyEvent` in bridge/areas/buddies.ts).
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum BuddyEvent {
    /// Flow asks the user; the usage estimate as the request states it.
    #[serde(rename_all = "camelCase")]
    Asking { plan_id: String, count: usize, faster: usize, total: f64, ceiling: u64, measured: bool },
    /// The user said no, or did not answer, or pressed Stop: Flow works alone.
    #[serde(rename_all = "camelCase")]
    Declined { plan_id: String },
    #[serde(rename_all = "camelCase")]
    Started { plan_id: String, count: usize, at_once: usize, faster: usize, total: f64, ceiling: u64, measured: bool },
    /// One Buddy's state: "waiting", "working", "done", "failed", or "stopped".
    #[serde(rename_all = "camelCase")]
    Buddy {
        plan_id: String,
        index: usize,
        part: String,
        status: &'static str,
        #[serde(skip_serializing_if = "Option::is_none")]
        text: Option<String>,
    },
    /// The task's total usage so far: Flow and every Buddy.
    #[serde(rename_all = "camelCase")]
    Usage { plan_id: String, usage: Usage },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    Done,
    Failed,
    Stopped,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuddyResult {
    pub part: String,
    pub status: Status,
    /// What the Buddy said it did, or why it could not.
    pub text: String,
}

pub struct Finished {
    pub results: Vec<BuddyResult>,
    pub usage: Usage,
}

/// Where each Buddy's state goes: its index, its part, its status word, and its text.
pub type BuddySink<'a> = dyn Fn(usize, &str, &'static str, Option<String>) + Send + Sync + 'a;

/// What can end every Buddy at once.
pub struct Signals<'a> {
    /// Stop and Esc.
    pub stop: &'a AtomicBool,
    /// The user sent Flow a note: Buddies stop so Flow reads it first.
    pub note: &'a (dyn Fn() -> bool + Send + Sync),
    /// Tokens (in and out) all Buddies together may use.
    pub ceiling: u64,
    /// The clock the hold limit (`HOLD_LIMIT`) is measured on: the real one, or one a test controls.
    pub clock: &'a dyn Clock,
}

/// The clock a Buddy's hold on the screen is timed by.
pub trait Clock: Send + Sync {
    /// Resolves once `wait` has passed on this clock.
    fn sleep(&self, wait: Duration) -> BoxFuture<'static, ()>;
}

/// The real clock.
pub struct RealClock;

/// A sleep waiting on the manual clock: its deadline, and how to wake it.
#[cfg(test)]
type Sleeper = (Duration, tokio::sync::oneshot::Sender<()>);

/// A clock a test moves by hand: a sleep ends only when `advance` reaches it.
#[cfg(test)]
#[derive(Default)]
pub(crate) struct ManualClock {
    /// The time on this clock, and the sleeps waiting with their deadlines.
    state: Mutex<(Duration, Vec<Sleeper>)>,
    asked: Mutex<Vec<Duration>>,
}

#[cfg(test)]
impl ManualClock {
    /// Moves the clock on and ends every sleep that is due.
    pub(crate) fn advance(&self, by: Duration) {
        let mut state = self.state.lock().unwrap();
        state.0 += by;
        let now = state.0;
        let (due, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut state.1).into_iter().partition(|(at, _)| *at <= now);
        state.1 = rest;
        for (_, done) in due {
            let _ = done.send(());
        }
    }

    /// Every wait asked of this clock so far.
    pub(crate) fn asked(&self) -> Vec<Duration> {
        self.asked.lock().unwrap().clone()
    }
}

#[cfg(test)]
impl Clock for ManualClock {
    fn sleep(&self, wait: Duration) -> BoxFuture<'static, ()> {
        self.asked.lock().unwrap().push(wait);
        let (done, rx) = tokio::sync::oneshot::channel();
        let mut state = self.state.lock().unwrap();
        let at = state.0 + wait;
        state.1.push((at, done));
        Box::pin(async move {
            let _ = rx.await;
        })
    }
}

impl Clock for RealClock {
    fn sleep(&self, wait: Duration) -> BoxFuture<'static, ()> {
        Box::pin(tokio::time::sleep(wait))
    }
}

/// Why the Buddies are stopping, or None to go on.
fn halted(signals: &Signals<'_>, spent: &AtomicU64) -> Option<String> {
    if signals.stop.load(Ordering::SeqCst) {
        return Some("Stopped.".into());
    }
    if (signals.note)() {
        return Some(format!("The person sent {} a note, so the Buddies stopped for it to be read first.", crate::brand::assistant_name()));
    }
    let used = spent.load(Ordering::SeqCst);
    if used > signals.ceiling {
        return Some(format!("Buddies reached their usage limit for this task (about {} tokens), so they stopped.", flowship_core::buddies::thousands(signals.ceiling)));
    }
    None
}

/// Resolves with the reason once something ends the Buddies.
async fn until_halted(signals: &Signals<'_>, spent: &AtomicU64) -> String {
    loop {
        if let Some(why) = halted(signals, spent) {
            return why;
        }
        tokio::time::sleep(POLL).await;
    }
}

/// The screen: which Buddy used it last.
type Screen = AsyncMutex<Option<usize>>;

/// Runs the Buddies to their ends: at most `at_once` think at the same time,
/// they take turns on the screen, and Stop, a note, or the ceiling ends them
/// all. `on_event` gets each Buddy's state; `who` is the provider and model.
pub async fn run<M: Model, H: Host>(work: Vec<(String, M)>, host: &H, at_once: usize, signals: &Signals<'_>, on_event: &BuddySink<'_>, who: (&str, &str)) -> Finished {
    let gate = Semaphore::new(at_once.max(1));
    let screen: Screen = AsyncMutex::new(None);
    let spent = AtomicU64::new(0);
    let runs = work.into_iter().enumerate().map(|(i, (part, model))| one(i, part, model, host, &gate, &screen, signals, &spent, on_event, who));
    let finished = join_all(runs).await;
    let mut usage = Usage::default();
    let results = finished
        .into_iter()
        .map(|(result, used)| {
            usage += used;
            result
        })
        .collect();
    Finished { results, usage }
}

#[allow(clippy::too_many_arguments)]
async fn one<M: Model, H: Host>(
    i: usize,
    part: String,
    mut model: M,
    host: &H,
    gate: &Semaphore,
    screen: &Screen,
    signals: &Signals<'_>,
    spent: &AtomicU64,
    on_event: &BuddySink<'_>,
    who: (&str, &str),
) -> (BuddyResult, Usage) {
    let mut usage = Usage::default();
    let end = |status: Status, text: String, usage: Usage| {
        let word = match status {
            Status::Done => "done",
            Status::Failed => "failed",
            Status::Stopped => "stopped",
        };
        on_event(i, &part, word, Some(text.clone()));
        (BuddyResult { part: part.clone(), status, text }, usage)
    };
    on_event(i, &part, "waiting", None);
    let _seat = tokio::select! {
        seat = gate.acquire() => match seat {
            Ok(seat) => seat,
            Err(_) => return end(Status::Failed, "Buddies were closed.".into(), usage),
        },
        why = until_halted(signals, spent) => return end(Status::Stopped, why, usage),
    };
    on_event(i, &part, "working", None);
    let said = Mutex::new((String::new(), String::new()));
    let sink = |text: &str| {
        let mut s = said.lock().unwrap_or_else(|p| p.into_inner());
        s.0 = text.to_string();
        s.1.push_str(text);
        s.1.push('\n');
    };
    let mut acted = 0usize;
    // The model that answered this Buddy's latest turn, as its reply says.
    let mut answering = crate::code::declines::Answering::new(who.1);
    // The screen lease, held across turns after a reading.
    let mut lease: Option<AsyncGuard<'_, Option<usize>>> = None;
    // Another Buddy used the screen since this one's last step.
    let mut stale = false;
    for _ in 0..MAX_TURNS {
        if let Some(why) = halted(signals, spent) {
            return end(Status::Stopped, why, usage);
        }
        said.lock().unwrap_or_else(|p| p.into_inner()).1.clear();
        let turn = {
            let next = model.next(&sink);
            tokio::pin!(next);
            // A hold from a reading lasts `HOLD_LIMIT` into this turn; then the others get the screen.
            let mut hold: BoxFuture<'static, ()> = if lease.is_some() { signals.clock.sleep(HOLD_LIMIT) } else { Box::pin(std::future::pending()) };
            loop {
                tokio::select! {
                    turn = &mut next => break turn,
                    why = until_halted(signals, spent) => return end(Status::Stopped, why, usage),
                    () = &mut hold, if lease.is_some() => lease = None,
                }
            }
        };
        let turn = match turn {
            Ok(turn) => turn,
            Err(e) => return end(Status::Failed, e, usage),
        };
        usage += turn.usage;
        spent.fetch_add(turn.usage.input_tokens + turn.usage.output_tokens, Ordering::SeqCst);
        if let Some(line) = answering.update(who.0, turn.model.as_deref(), turn.fell_back) {
            on_event(i, &part, "working", Some(line));
        }
        if turn.stop == Stop::ContextFull {
            return end(Status::Failed, "This part grew past what the model can hold.".into(), usage);
        }
        if turn.stop == Stop::Pause && turn.tool_calls.is_empty() {
            continue;
        }
        let (last, whole) = said.lock().unwrap_or_else(|p| p.into_inner()).clone();
        match crate::code::declines::judge(&turn.stop, &turn.tool_calls, &whole, acted > 0, who.0, answering.model()) {
            crate::code::declines::Judgement::Declined(message) | crate::code::declines::Judgement::Nothing(message) => return end(Status::Failed, message, usage),
            crate::code::declines::Judgement::Partial(message) => on_event(i, &part, "working", Some(message)),
            crate::code::declines::Judgement::Fine => {}
        }
        if turn.tool_calls.is_empty() {
            return end(Status::Done, if last.trim().is_empty() { "Done.".into() } else { last }, usage);
        }
        // Take the screen for this turn's calls (it may still be held from a reading).
        if lease.is_none() {
            let held = tokio::select! {
                held = screen.lock() => held,
                why = until_halted(signals, spent) => return end(Status::Stopped, why, usage),
            };
            lease = Some(held);
        }
        if let Some(held) = lease.as_mut() {
            stale |= held.is_some_and(|before| before != i);
            **held = Some(i);
        }
        let mut blocks = Vec::with_capacity(turn.tool_calls.len());
        let mut last_was_reading = false;
        for call in &turn.tool_calls {
            if let Some(why) = halted(signals, spent) {
                return end(Status::Stopped, why, usage);
            }
            let (content, is_error) = if turn.stop == Stop::MaxTokens {
                (vec![json!({ "type": "text", "text": "This call was cut off at the length limit, so it did not run. Try a smaller step." })], true)
            } else if acted >= MAX_ACTIONS {
                (vec![json!({ "type": "text", "text": format!("Not run: this part reached its limit of {MAX_ACTIONS} actions. Say how far you got.") })], true)
            } else if stale && depends_on_screen(&call.name) {
                (
                    vec![
                        json!({ "type": "text", "text": "Not run: another Buddy used the screen since your last step, so your element ids and the focus may have changed. Read the screen again, then act." }),
                    ],
                    true,
                )
            } else {
                acted += 1;
                let done = host.act(i, call).await;
                if is_reading(&call.name) {
                    stale = false;
                }
                done
            };
            last_was_reading = is_reading(&call.name) && !is_error;
            let mut block = json!({ "type": "tool_result", "tool_use_id": call.id, "content": content });
            if is_error {
                block["is_error"] = json!(true);
            }
            blocks.push(block);
        }
        // After a reading, keep the screen into the next turn so its actions see what was read.
        if !last_was_reading {
            lease = None;
        }
        model.add(blocks);
    }
    end(Status::Failed, "This part went on for a very long time without finishing.".into(), usage)
}

/// What the Buddies did, as one tool result for Flow.
pub fn merge(results: &[BuddyResult]) -> String {
    let mut lines = Vec::with_capacity(results.len() + 1);
    let done = results.iter().filter(|r| r.status == Status::Done).count();
    lines.push(format!("Buddies finished {done} of {} parts.", results.len()));
    for (i, r) in results.iter().enumerate() {
        let how = match r.status {
            Status::Done => "done",
            Status::Failed => "could not finish",
            Status::Stopped => "stopped",
        };
        lines.push(format!("Buddy {} ({}): {how}. {}", i + 1, r.part, r.text.trim()));
    }
    if done < results.len() {
        lines.push("Do the parts that are not done yourself, or say why they could not be done.".into());
    }
    lines.join("\n")
}

/// The approval request for a split, in the user's words. Allow and Deny
/// only, for every task; `origin` is the task's, so a heard task's question
/// is in a heard scope, which no standing answer touches.
pub fn request(plan_id: &str, origin: Origin, split: &Split) -> Request {
    let (title, detail) = flowship_core::buddies::notice(crate::brand::assistant_name(), split);
    Request {
        id: format!("{plan_id}-buddies-{}", split.parts.len()),
        source: Source::Buddies,
        title,
        detail,
        app: None,
        scope: Scope::of(origin, plan_id),
        choices: vec![Choice::Allow, Choice::Deny],
        click_only: false,
    }
}

/// What Flow gets back for `call_buddies`: why not, the user's no, or what
/// the Buddies did. `ask` shows the request and waits for the answer;
/// `start` runs the Buddies. Nothing starts before `ask` says Allowed. Stop
/// ends the wait at once. A no (or no answer) stands for the rest of the
/// task: `refused` remembers it.
#[allow(clippy::too_many_arguments)]
pub async fn call<A, AF, S, SF>(verdict: Verdict, plan_id: &str, origin: Origin, stop: &AtomicBool, refused: &AtomicBool, on_event: &(dyn Fn(BuddyEvent) + Send + Sync), ask: A, start: S) -> String
where
    A: FnOnce(Request) -> AF,
    AF: Future<Output = Outcome>,
    S: FnOnce(Split) -> SF,
    SF: Future<Output = String>,
{
    if refused.load(Ordering::SeqCst) {
        return "The person already said no to Buddies for this task. Do it yourself, one part at a time.".into();
    }
    let split = match verdict {
        Verdict::Alone(why) => return why,
        Verdict::Split(split) => split,
    };
    let e = split.estimate;
    on_event(BuddyEvent::Asking { plan_id: plan_id.into(), count: split.parts.len(), faster: e.faster, total: e.total, ceiling: e.ceiling, measured: e.measured });
    let stopped = async {
        while !stop.load(Ordering::SeqCst) {
            tokio::time::sleep(POLL).await;
        }
    };
    let answer = tokio::select! {
        answer = ask(request(plan_id, origin, &split)) => answer,
        () = stopped => {
            on_event(BuddyEvent::Declined { plan_id: plan_id.into() });
            return "Stopped.".into();
        }
    };
    match answer {
        Outcome::Allowed => {
            on_event(BuddyEvent::Started { plan_id: plan_id.into(), count: split.parts.len(), at_once: split.at_once, faster: e.faster, total: e.total, ceiling: e.ceiling, measured: e.measured });
            start(split).await
        }
        Outcome::Denied | Outcome::TimedOut => {
            refused.store(true, Ordering::SeqCst);
            on_event(BuddyEvent::Declined { plan_id: plan_id.into() });
            "The person said no to Buddies, so do the task yourself, one part at a time.".into()
        }
    }
}

/// The parts a `call_buddies` call names.
pub fn parts_of(input: &Value) -> Vec<String> {
    input.get("parts").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use flowship_core::buddies::plan;
    use flowship_core::permissions::{CustomRules, PermissionMode, Verdict as Permit};
    use flowship_core::ui_risk::{UiAction, UiKind, decide_ui};
    use std::sync::Arc;
    use std::sync::atomic::AtomicUsize;

    /// A scripted Buddy: its turns, a pause before each (so Buddies overlap), and a shared count of who is thinking.
    struct Fake {
        turns: std::collections::VecDeque<Result<ModelTurn, String>>,
        delay: Duration,
        thinking: Arc<AtomicUsize>,
        most: Arc<AtomicUsize>,
        added: Arc<Mutex<Vec<Value>>>,
        say: &'static str,
    }

    /// A Fake whose turns each take their own time to think.
    struct Slow(Fake, std::collections::VecDeque<Duration>);

    impl Model for Slow {
        fn next<'a>(&'a mut self, on_text: &'a TextSink<'a>) -> BoxFuture<'a, Result<ModelTurn, String>> {
            if let Some(delay) = self.1.pop_front() {
                self.0.delay = delay;
            }
            self.0.next(on_text)
        }
        fn add(&mut self, blocks: Vec<Value>) {
            self.0.add(blocks);
        }
    }

    impl Model for Fake {
        fn next<'a>(&'a mut self, on_text: &'a TextSink<'a>) -> BoxFuture<'a, Result<ModelTurn, String>> {
            Box::pin(async move {
                let now = self.thinking.fetch_add(1, Ordering::SeqCst) + 1;
                self.most.fetch_max(now, Ordering::SeqCst);
                tokio::time::sleep(self.delay).await;
                self.thinking.fetch_sub(1, Ordering::SeqCst);
                let turn = self.turns.pop_front().unwrap_or_else(|| Err("The script ran out.".into()));
                if matches!(&turn, Ok(t) if t.tool_calls.is_empty()) {
                    on_text(self.say);
                }
                turn
            })
        }
        fn add(&mut self, blocks: Vec<Value>) {
            self.added.lock().unwrap().extend(blocks);
        }
    }

    fn turn_of(calls: &[(&str, &str)]) -> ModelTurn {
        ModelTurn {
            tool_calls: calls.iter().map(|(id, name)| ToolCall { id: id.to_string(), name: name.to_string(), input: Ok(json!({})) }).collect(),
            stop: Stop::ToolUse,
            usage: Usage { input_tokens: 1000, output_tokens: 50, cache_read_tokens: 900, cache_write_tokens: 0 },
            model: None,
            fell_back: false,
            timing: Default::default(),
        }
    }

    fn act(id: &str, name: &str) -> ModelTurn {
        turn_of(&[(id, name)])
    }

    fn finish() -> ModelTurn {
        ModelTurn::plain(vec![], Stop::EndTurn, Usage { input_tokens: 1200, output_tokens: 40, cache_read_tokens: 1000, cache_write_tokens: 0 })
    }

    /// Runs actions like the real host: the permission mode decides (with
    /// `ui_risk::decide_ui`, as Flow's own actions do), and it counts how many run at once.
    struct FakeHost {
        mode: PermissionMode,
        running: AtomicUsize,
        most: AtomicUsize,
        checked: AtomicUsize,
        log: Mutex<Vec<(usize, String, &'static str)>>,
    }

    impl FakeHost {
        fn new(mode: PermissionMode) -> FakeHost {
            FakeHost { mode, running: AtomicUsize::new(0), most: AtomicUsize::new(0), checked: AtomicUsize::new(0), log: Mutex::default() }
        }
    }

    impl Host for FakeHost {
        fn act<'a>(&'a self, buddy: usize, call: &'a ToolCall) -> BoxFuture<'a, (Vec<Value>, bool)> {
            Box::pin(async move {
                let now = self.running.fetch_add(1, Ordering::SeqCst) + 1;
                self.most.fetch_max(now, Ordering::SeqCst);
                self.checked.fetch_add(1, Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(5)).await;
                self.running.fetch_sub(1, Ordering::SeqCst);
                // "send" presses a Share button (a send-type step Rogue runs; Send itself always asks); reading only looks.
                let verdict = if call.name == "send" {
                    let action = UiAction { kind: UiKind::parse("press").unwrap_or_default(), role: "AXButton", label: "Share", ..UiAction::default() };
                    decide_ui(&action, self.mode, &CustomRules::default())
                } else {
                    Permit::Run(String::new())
                };
                let outcome = match verdict {
                    Permit::Run(_) => "ran",
                    Permit::Pause(_) => "asked",
                    Permit::Block(_) => "blocked",
                };
                self.log.lock().unwrap().push((buddy, call.name.clone(), outcome));
                match outcome {
                    "ran" => (vec![json!({ "type": "text", "text": "done" })], false),
                    other => (vec![json!({ "type": "text", "text": format!("Not run: {other}.") })], true),
                }
            })
        }
    }

    fn fake(turns: Vec<Result<ModelTurn, String>>, thinking: &Arc<AtomicUsize>, most: &Arc<AtomicUsize>, say: &'static str) -> Fake {
        Fake { turns: turns.into(), delay: Duration::from_millis(40), thinking: thinking.clone(), most: most.clone(), added: Arc::default(), say }
    }

    fn block<T>(f: impl Future<Output = T>) -> T {
        // Every test has a deadline: a hang is a failure, not a stuck build.
        tauri::async_runtime::block_on(async move { tokio::time::timeout(Duration::from_secs(10), f).await.expect("the test took too long") })
    }

    fn no_note() -> bool {
        false
    }

    fn quiet(_: usize, _: &str, _: &'static str, _: Option<String>) {}

    /// Check 7.3: Buddies think at the same time, their results are merged,
    /// one failing Buddy does not lose the others, actions run one at a time,
    /// and the usage adds up.
    #[test]
    fn buddies_run_together_and_merge() {
        let thinking = Arc::new(AtomicUsize::new(0));
        let most = Arc::new(AtomicUsize::new(0));
        let work = vec![
            ("Do problems 1 to 4".to_string(), fake(vec![Ok(act("a1", "read_screen")), Ok(act("a2", "type")), Ok(finish())], &thinking, &most, "Problems 1 to 4 done.")),
            ("Do problems 5 to 8".to_string(), fake(vec![Ok(act("b1", "read_screen")), Err("Groq is busy right now.".into())], &thinking, &most, "")),
            ("Do problems 9 to 12".to_string(), fake(vec![Ok(act("c1", "read_screen")), Ok(finish())], &thinking, &most, "Problems 9 to 12 done.")),
        ];
        let host = FakeHost::new(PermissionMode::Auto);
        let stop = AtomicBool::new(false);
        let signals = Signals { stop: &stop, note: &no_note, ceiling: 1_000_000, clock: &RealClock };
        let events: Mutex<Vec<(usize, &'static str)>> = Mutex::default();
        let on_event = |i: usize, _: &str, status: &'static str, _: Option<String>| events.lock().unwrap().push((i, status));
        let out = block(run(work, &host, 3, &signals, &on_event, ("Groq", "qwen/qwen3.8-27b")));
        assert_eq!(most.load(Ordering::SeqCst), 3, "all three thought at the same time");
        assert_eq!(host.most.load(Ordering::SeqCst), 1, "actions ran one at a time");
        let status: Vec<&Status> = out.results.iter().map(|r| &r.status).collect();
        assert_eq!(status, vec![&Status::Done, &Status::Failed, &Status::Done], "one failing Buddy does not lose the others");
        assert_eq!(out.results[0].text, "Problems 1 to 4 done.");
        assert!(out.results[1].text.contains("busy"));
        assert_eq!(out.usage.cache_read_tokens, 900 * 4 + 1000 * 2, "cached tokens are counted too");
        let merged = merge(&out.results);
        assert!(merged.starts_with("Buddies finished 2 of 3 parts."));
        assert!(merged.contains("Buddy 2 (Do problems 5 to 8): could not finish."));
        let seen = events.lock().unwrap();
        assert!(seen.contains(&(1, "failed")) && seen.contains(&(0, "done")) && seen.contains(&(2, "working")));
    }

    /// Item 6: a reading and the actions after it are never split; an action
    /// after another Buddy used the screen is refused until the Buddy reads again.
    #[test]
    fn buddies_run_takes_turns_on_the_screen() {
        let thinking = Arc::new(AtomicUsize::new(0));
        let most = Arc::new(AtomicUsize::new(0));
        // Buddy 1 reads, then types in its next turn: the lease holds the screen between them.
        let one = Fake {
            turns: vec![Ok(act("a1", "read_screen")), Ok(act("a2", "type")), Ok(act("a3", "press_keys")), Ok(finish())].into(),
            delay: Duration::from_millis(30),
            thinking: thinking.clone(),
            most: most.clone(),
            added: Arc::default(),
            say: "one",
        };
        // Buddy 2 acts without reading first: it is told to read again whenever Buddy 1 used the screen.
        let two_added: Arc<Mutex<Vec<Value>>> = Arc::default();
        let two = Fake {
            turns: vec![Ok(act("b1", "click")), Ok(act("b2", "read_screen")), Ok(act("b3", "click")), Ok(finish())].into(),
            delay: Duration::from_millis(10),
            thinking,
            most,
            added: two_added.clone(),
            say: "two",
        };
        let host = FakeHost::new(PermissionMode::Rogue);
        let stop = AtomicBool::new(false);
        let signals = Signals { stop: &stop, note: &no_note, ceiling: 1_000_000, clock: &RealClock };
        block(run(vec![("one".to_string(), one), ("two".to_string(), two)], &host, 2, &signals, &quiet, ("Groq", "m")));
        let log = host.log.lock().unwrap().clone();
        // Buddy 1's reading and its typing are next to each other: nothing of Buddy 2's ran between them.
        let read = log.iter().position(|(b, n, _)| *b == 0 && n == "read_screen").unwrap();
        assert_eq!(log[read + 1], (0, "type".to_string(), "ran"), "{log:?}");
        // Every click of Buddy 2 that ran came right after its own reading or its own earlier step.
        for (at, (b, name, _)) in log.iter().enumerate() {
            if *b == 1 && name == "click" && at > 0 {
                assert_eq!(log[at - 1].0, 1, "Buddy 2 clicked right after Buddy 1 used the screen: {log:?}");
            }
        }
        let added = two_added.lock().unwrap();
        let refused = added.iter().filter(|b| b["content"][0]["text"].as_str().is_some_and(|t| t.contains("Read the screen again"))).count();
        let ran_clicks = log.iter().filter(|(b, n, _)| *b == 1 && n == "click").count();
        assert_eq!(refused + ran_clicks, 2, "each click either ran on fresh ids or was refused");
    }

    /// Item 4 of the second review, through the real `HOLD_LIMIT` on a clock
    /// the test moves: a Buddy that read the screen and then thinks a long
    /// time about its next turn keeps the screen for 20 seconds, not longer;
    /// then the others go on, and it reads again before acting on ids.
    #[test]
    fn buddies_run_a_long_think_after_a_reading_does_not_hold_the_screen() {
        let thinking = Arc::new(AtomicUsize::new(0));
        let most = Arc::new(AtomicUsize::new(0));
        let one_added: Arc<Mutex<Vec<Value>>> = Arc::default();
        let one = Slow(
            Fake {
                turns: vec![Ok(act("a1", "read_screen")), Ok(act("a2", "type")), Ok(finish())].into(),
                delay: Duration::from_millis(5),
                thinking: thinking.clone(),
                most: most.clone(),
                added: one_added.clone(),
                say: "one",
            },
            // The turn after the reading thinks for 900 ms of real time.
            vec![Duration::from_millis(5), Duration::from_millis(900), Duration::from_millis(5)].into(),
        );
        let two = Slow(
            Fake { turns: vec![Ok(act("b1", "read_screen")), Ok(act("b2", "click")), Ok(finish())].into(), delay: Duration::from_millis(30), thinking, most, added: Arc::default(), say: "two" },
            vec![].into(),
        );
        let host = FakeHost::new(PermissionMode::Rogue);
        let stop = AtomicBool::new(false);
        let clock = ManualClock::default();
        let signals = Signals { stop: &stop, note: &no_note, ceiling: 1_000_000, clock: &clock };
        let log_now = || host.log.lock().unwrap().iter().map(|(b, n, _)| (*b, n.clone())).collect::<Vec<_>>();
        let out = block(async {
            let control = async {
                // Buddy 1 read and holds the screen into its long turn; Buddy 2 waits for it.
                let started = std::time::Instant::now();
                while clock.asked().is_empty() || started.elapsed() < Duration::from_millis(200) {
                    assert!(started.elapsed() < Duration::from_secs(5), "Buddy 1 never held the screen");
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
                assert_eq!(clock.asked()[0], Duration::from_secs(20), "the hold is asked for 20 seconds");
                // Just under the limit, the screen stays Buddy 1's.
                clock.advance(Duration::from_millis(19_900));
                tokio::time::sleep(Duration::from_millis(100)).await;
                assert_eq!(log_now(), vec![(0, "read_screen".to_string())], "Buddy 2 waits while the hold lasts");
                // At the limit, Buddy 2 gets the screen while Buddy 1 is still thinking.
                clock.advance(Duration::from_millis(100));
            };
            let (out, ()) = tokio::join!(run(vec![("one".to_string(), one), ("two".to_string(), two)], &host, 2, &signals, &quiet, ("Groq", "m")), control);
            out
        });
        assert_eq!(log_now(), vec![(0, "read_screen".to_string()), (1, "read_screen".to_string()), (1, "click".to_string())]);
        // Buddy 1's typing after the others used the screen was refused until it reads again.
        let refused = one_added.lock().unwrap().iter().any(|b| b["tool_use_id"] == "a2" && b["content"][0]["text"].as_str().is_some_and(|t| t.contains("Read the screen again")));
        assert!(refused, "the stale action was refused");
        assert!(out.results.iter().all(|r| r.status == Status::Done), "{:?}", out.results);
    }

    /// Item 13: each Buddy obeys the permission mode, and changing the mode changes what runs.
    #[test]
    fn buddies_run_obeys_the_permission_mode() {
        let mut outcomes = Vec::new();
        for mode in [PermissionMode::Manual, PermissionMode::Auto, PermissionMode::Rogue] {
            let thinking = Arc::new(AtomicUsize::new(0));
            let most = Arc::new(AtomicUsize::new(0));
            let work = vec![("send it".to_string(), fake(vec![Ok(act("s1", "send")), Ok(finish())], &thinking, &most, "Tried to send."))];
            let host = FakeHost::new(mode);
            let stop = AtomicBool::new(false);
            let signals = Signals { stop: &stop, note: &no_note, ceiling: 1_000_000, clock: &RealClock };
            block(run(work, &host, 1, &signals, &quiet, ("Groq", "m")));
            let log = host.log.lock().unwrap().clone();
            assert_eq!(host.checked.load(Ordering::SeqCst), 1, "the action went through the host's check");
            outcomes.push((mode, log[0].2));
        }
        assert_eq!(outcomes[0].1, "asked", "Manual asks before a send");
        assert_eq!(outcomes[1].1, "asked", "Auto asks before a send");
        assert_eq!(outcomes[2].1, "ran", "Rogue runs it");
    }

    #[test]
    fn buddies_run_within_the_device_limit_and_stop_ends_all() {
        let thinking = Arc::new(AtomicUsize::new(0));
        let most = Arc::new(AtomicUsize::new(0));
        let work: Vec<(String, Fake)> = (0..4).map(|i| (format!("part {i}"), fake(vec![Ok(act("r", "read_screen")), Ok(finish())], &thinking, &most, "ok"))).collect();
        let stop = AtomicBool::new(false);
        let signals = Signals { stop: &stop, note: &no_note, ceiling: 1_000_000, clock: &RealClock };
        let out = block(run(work, &FakeHost::new(PermissionMode::Auto), 2, &signals, &quiet, ("Groq", "m")));
        assert_eq!(most.load(Ordering::SeqCst), 2, "never more at once than the device allows");
        assert!(out.results.iter().all(|r| r.status == Status::Done));

        // Stop while they work: every Buddy ends, none keeps acting.
        let endless = |id: &'static str| Fake {
            turns: (0..1000).map(|_| Ok(act(id, "read_screen"))).collect(),
            delay: Duration::from_millis(10),
            thinking: thinking.clone(),
            most: most.clone(),
            added: Arc::default(),
            say: "",
        };
        let work = vec![("a".to_string(), endless("x")), ("b".to_string(), endless("y")), ("c".to_string(), endless("z"))];
        let stop = Arc::new(AtomicBool::new(false));
        let host = FakeHost::new(PermissionMode::Auto);
        let flag = stop.clone();
        let signals = Signals { stop: &stop, note: &no_note, ceiling: u64::MAX, clock: &RealClock };
        let out = block(async {
            let stopper = async move {
                tokio::time::sleep(Duration::from_millis(120)).await;
                flag.store(true, Ordering::SeqCst);
            };
            let (out, ()) = tokio::join!(run(work, &host, 3, &signals, &quiet, ("Groq", "m")), stopper);
            out
        });
        assert!(out.results.iter().all(|r| r.status == Status::Stopped && r.text == "Stopped."), "{:?}", out.results);
        let acted = host.checked.load(Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(60));
        assert_eq!(host.checked.load(Ordering::SeqCst), acted, "nothing runs after Stop");
    }

    /// Item 6: a note from the user and the usage ceiling end every Buddy at once.
    #[test]
    fn buddies_run_a_note_or_the_ceiling_ends_them() {
        let thinking = Arc::new(AtomicUsize::new(0));
        let most = Arc::new(AtomicUsize::new(0));
        let endless = |id: &'static str| Fake {
            turns: (0..1000).map(|_| Ok(act(id, "read_screen"))).collect(),
            delay: Duration::from_millis(10),
            thinking: thinking.clone(),
            most: most.clone(),
            added: Arc::default(),
            say: "",
        };
        let noted = Arc::new(AtomicBool::new(false));
        let flag = noted.clone();
        let note = move || flag.load(Ordering::SeqCst);
        let stop = AtomicBool::new(false);
        let signals = Signals { stop: &stop, note: &note, ceiling: u64::MAX, clock: &RealClock };
        let host = FakeHost::new(PermissionMode::Auto);
        let out = block(async {
            let sender = async {
                tokio::time::sleep(Duration::from_millis(80)).await;
                noted.store(true, Ordering::SeqCst);
            };
            let (out, ()) = tokio::join!(run(vec![("a".to_string(), endless("x")), ("b".to_string(), endless("y"))], &host, 2, &signals, &quiet, ("Groq", "m")), sender);
            out
        });
        assert!(out.results.iter().all(|r| r.status == Status::Stopped && r.text.contains("sent Flow a note")), "{:?}", out.results);

        // The ceiling: each turn uses 1,050 tokens; the Buddies stop past 5,000 together.
        let signals = Signals { stop: &stop, note: &no_note, ceiling: 5_000, clock: &RealClock };
        let out = block(run(vec![("a".to_string(), endless("x")), ("b".to_string(), endless("y"))], &FakeHost::new(PermissionMode::Auto), 2, &signals, &quiet, ("Groq", "m")));
        assert!(out.results.iter().all(|r| r.status == Status::Stopped && r.text.contains("usage limit")), "{:?}", out.results);
        assert!(out.usage.input_tokens + out.usage.output_tokens <= 5_000 + 2 * 1_050, "they stop within a turn of the ceiling");
    }

    #[test]
    fn buddies_run_a_declining_buddy_is_said_plainly() {
        let thinking = Arc::new(AtomicUsize::new(0));
        let most = Arc::new(AtomicUsize::new(0));
        let work = vec![("part".to_string(), fake(vec![Ok(finish())], &thinking, &most, "I won't do this task. It is a graded test."))];
        let stop = AtomicBool::new(false);
        let signals = Signals { stop: &stop, note: &no_note, ceiling: 1_000_000, clock: &RealClock };
        let out = block(run(work, &FakeHost::new(PermissionMode::Auto), 1, &signals, &quiet, ("Google Gemini", "gemini-3.8-flash")));
        assert_eq!(out.results[0].status, Status::Failed);
        assert_eq!(out.results[0].text, "Google Gemini (gemini-3.8-flash) said it will not do this task: \"It is a graded test.\" You can choose another model in Code, Key and folder.");
    }

    /// Check 7.2: no Buddy starts before the user's OK on a request that
    /// states the faster usage; no, or no answer, runs the task alone, and
    /// that no stands; Stop ends the wait at once.
    #[test]
    fn buddies_consent_comes_first() {
        let parts: Vec<String> = ["Do problems 1 to 4", "Do problems 5 to 8", "Do problems 9 to 12"].iter().map(|s| s.to_string()).collect();
        let order: Mutex<Vec<String>> = Mutex::default();
        let events: Mutex<Vec<BuddyEvent>> = Mutex::default();
        let on_event = |e: BuddyEvent| events.lock().unwrap().push(e);
        let stop = AtomicBool::new(false);
        for answer in [Outcome::Denied, Outcome::TimedOut] {
            let refused = AtomicBool::new(false);
            let started = AtomicUsize::new(0);
            let said = block(call(
                plan(&parts, 3, true, None),
                "p1",
                Origin::Person,
                &stop,
                &refused,
                &on_event,
                |request: Request| {
                    assert_eq!(request.source, Source::Buddies);
                    assert!(request.detail.contains("use your usage about 3 times faster"), "{}", request.detail);
                    assert!(request.detail.contains("estimate") && request.detail.contains("stop on their own"));
                    assert!(request.title.contains("3 Buddies"));
                    async move { answer }
                },
                |_split| {
                    started.fetch_add(1, Ordering::SeqCst);
                    async { "ran".to_string() }
                },
            ));
            assert_eq!(started.load(Ordering::SeqCst), 0, "no Buddy starts without an OK");
            assert!(said.contains("do the task yourself"));
            // Asking again with different parts: the no stands, and nobody is asked.
            let asked = AtomicUsize::new(0);
            let again = block(call(
                plan(&parts[..2], 3, true, None),
                "p1",
                Origin::Person,
                &stop,
                &refused,
                &on_event,
                |_r| {
                    asked.fetch_add(1, Ordering::SeqCst);
                    async { Outcome::Allowed }
                },
                |_s| async { "ran".to_string() },
            ));
            assert_eq!(asked.load(Ordering::SeqCst), 0);
            assert!(again.contains("already said no"));
        }
        assert!(events.lock().unwrap().iter().any(|e| matches!(e, BuddyEvent::Declined { .. })));

        let refused = AtomicBool::new(false);
        let said = block(call(
            plan(&parts, 3, true, None),
            "p2",
            Origin::Person,
            &stop,
            &refused,
            &on_event,
            |_request| {
                order.lock().unwrap().push("asked".into());
                async {
                    order.lock().unwrap().push("answered".into());
                    Outcome::Allowed
                }
            },
            |split| {
                order.lock().unwrap().push(format!("started {}", split.parts.len()));
                async { "Buddies finished 3 of 3 parts.".to_string() }
            },
        ));
        assert_eq!(said, "Buddies finished 3 of 3 parts.");
        assert_eq!(*order.lock().unwrap(), vec!["asked", "answered", "started 3"]);
        assert!(events.lock().unwrap().iter().any(|e| matches!(e, BuddyEvent::Started { at_once: 3, faster: 3, .. })));

        // Stop while the request waits: it ends at once, and nothing starts.
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let started = AtomicUsize::new(0);
        let begun = std::time::Instant::now();
        let fresh = AtomicBool::new(false);
        let said = block(async {
            let stopper = async move {
                tokio::time::sleep(Duration::from_millis(50)).await;
                flag.store(true, Ordering::SeqCst);
            };
            let waiting = call(
                plan(&parts, 3, true, None),
                "p4",
                Origin::Person,
                &stop,
                &fresh,
                &on_event,
                |_r| async {
                    tokio::time::sleep(Duration::from_secs(5)).await;
                    Outcome::Allowed
                },
                |_s| {
                    started.fetch_add(1, Ordering::SeqCst);
                    async { String::new() }
                },
            );
            let (said, ()) = tokio::join!(waiting, stopper);
            said
        });
        assert_eq!(said, "Stopped.");
        assert!(begun.elapsed() < Duration::from_secs(2));
        assert_eq!(started.load(Ordering::SeqCst), 0);

        // Not worth it: nobody is asked, and Flow hears why.
        let asked = AtomicUsize::new(0);
        let said = block(call(
            plan(&parts[..1], 3, true, None),
            "p3",
            Origin::Person,
            &AtomicBool::new(false),
            &AtomicBool::new(false),
            &on_event,
            |_r| {
                asked.fetch_add(1, Ordering::SeqCst);
                async { Outcome::Allowed }
            },
            |_s| async { String::new() },
        ));
        assert_eq!(asked.load(Ordering::SeqCst), 0);
        assert!(said.contains("not worth Buddies"));
        let v = serde_json::to_value(BuddyEvent::Asking { plan_id: "p1".into(), count: 3, faster: 3, total: 1.3, ceiling: 280_000, measured: true }).unwrap();
        assert_eq!(v, json!({ "kind": "asking", "planId": "p1", "count": 3, "faster": 3, "total": 1.3, "ceiling": 280000, "measured": true }));
    }
}
