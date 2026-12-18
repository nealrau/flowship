//! The wake word (D85): "Hey Flow" (or the user's own words) said while
//! dictating hands what follows to Flow. The dictation before it is typed as
//! usual. Agent work is planned and run at once, in the mode the request
//! said ("in ghost mode") or the one in Settings, and a screen task hears what
//! was just dictated and where, so "send this email" has a meaning. Coding
//! work opens Code with the task. Finding the wake word is
//! `flowship_core::wake`; every step still goes through the permission modes,
//! and when one needs the user's OK the Agent screen comes up.
//!
//! A request the always-on listener heard is different (L13): see
//! `hand_heard` and `heard_flow`.
//!
//! Obvious mode (docs/obvious-mode.md): a part of a request that is plain
//! and harmless ("play some Christmas music") runs at once from a fixed
//! recipe, and the rest goes to the full agent as before, in the order it
//! was said (`agent::obvious`). An obvious part is a plan like any other,
//! so every rule above and every rule for a heard request still holds.

use crate::agent::obvious::{self, Leg};
use crate::agent::{Mode, Origin};
use flowship_core::wake::{SaidMode, Wake};
use serde_json::json;
use std::future::Future;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

/// The main window may be opening; its pages hear events once they load.
const WINDOW_LOAD: Duration = Duration::from_millis(700);

/// What was dictated before the wake word, and where it went.
#[derive(Clone, Debug, Default)]
pub struct Dictated {
    pub app: String,
    pub title: String,
    pub text: String,
}

/// What a screen task hears about the dictation, so "this email" means the
/// text just typed and the window it is in.
pub fn context_for(d: &Dictated) -> Option<String> {
    let text = d.text.trim();
    if text.is_empty() {
        return None;
    }
    let place = match (d.app.trim(), d.title.trim()) {
        ("", _) => "the front app".to_string(),
        (app, "") => app.to_string(),
        (app, title) => format!("{app} (the window \"{title}\")"),
    };
    Some(format!("Context: just before asking, the user dictated this text into {place}, where it is now. \"This\" in the request means that text and the place it is in:\n\"\"\"\n{text}\n\"\"\""))
}

fn mode_of(said: Option<SaidMode>) -> Option<Mode> {
    said.map(|m| match m {
        SaidMode::Watch => Mode::Watch,
        SaidMode::Ghost => Mode::Ghost,
    })
}

/// Cleans the request and routes it again with what the Mac knows (D87):
/// "code hs" becomes "CodeHS" when CodeHS is a site the user visits, "in
/// safar" becomes "in Safari", and a request about a site or a browser stays
/// with Agent. The word list is the system's, so it is there even when the
/// user has not allowed Flow to learn from the Mac.
fn prepare(app: &AppHandle, mut wake: Wake) -> Wake {
    let known = app.state::<crate::state::AppState>().knowledge.known();
    let lexicon = crate::knowledge::lexicon();
    let (request, code) = flowship_core::wake::clean_request(&wake.request, &known, lexicon.as_deref());
    wake.request = request;
    wake.code = code;
    wake
}

/// An app holds this Mac in a controlled session (`crate::restricted`): the popup says so, and the request goes nowhere.
fn paused(app: &AppHandle) -> bool {
    let Some(line) = crate::restricted::refusal() else { return false };
    log::info!("wake: a request during a controlled session; not taken");
    if let Some(state) = app.try_state::<crate::state::AppState>() {
        state.bubble.error(line);
    }
    true
}

/// Hands a request to Flow: Agent work runs, coding work opens in Code.
pub fn hand_to_flow(app: &AppHandle, wake: Wake, dictated: Dictated) {
    if paused(app) {
        return;
    }
    let wake = prepare(app, wake);
    run(app, wake, dictated);
}

/// A request said with a chord bound to the assistant or to Code (idea 1).
/// `code` forces Code (`Some(true)`); None lets the request decide, as after
/// the wake word. What the always-on listener heard goes to `hand_heard`.
pub fn hand_request(app: &AppHandle, request: &str, code: Option<bool>, dictated: Dictated) {
    let request = request.trim();
    if request.is_empty() || paused(app) {
        return;
    }
    // Agent speed: the task measures its latency from here (agent/task.rs `request_sent`).
    crate::agent::task::request_sent();
    let mut wake = prepare(app, Wake { before: String::new(), request: request.to_string(), mode: None, code: false });
    if let Some(code) = code {
        wake.code = code;
    }
    run(app, wake, dictated);
}

/* ------------------------------------------------------------ smart parsing */

/// How long the question about a dictation waits. With no answer the words are typed: the talk key means "type this".
pub const INTENT_WAIT: Duration = Duration::from_secs(12);

/// On the bubble while the question waits at the edge of the screen.
pub fn intent_line(flow: &str) -> String {
    format!("For {flow}, or to type? Answer at the edge of the screen.")
}

/// The card for a dictation that reads like a request and may be words to
/// type (`flowship_core::intent`). Allow asks Flow and Deny types the words;
/// the queue page names the buttons that way. The answer is for these words
/// only: there is no Allow All.
pub fn intent_request(flow: &str, request: &str, id: &str) -> flowship_core::approvals::Request {
    use flowship_core::approvals::{Request, Scope, Source};
    Request {
        id: id.to_string(),
        source: Source::Intent,
        title: format!("Ask {flow} to do this?"),
        detail: format!("You said: \u{201c}{}\u{201d}. It sounds like a request for {flow}, and it could be words to type. With no answer it is typed.", short(request)),
        app: None,
        scope: Scope::person(format!("intent:{id}")),
        choices: Request::choices(false),
        click_only: false,
    }
}

/// Where the words would go, for smart parsing. A field that is not a text
/// field for certain is the only place with nowhere to type.
pub fn place_for(app_id: &str, title: &str, url: Option<&str>, editable: bool) -> flowship_core::intent::Place {
    use flowship_core::smart::AppKind;
    let prompt_box = matches!(flowship_core::smart::classify(app_id, title, url), AppKind::AiChat | AppKind::Code | AppKind::Terminal);
    flowship_core::intent::Place { editable, prompt_box }
}

/// Smart parsing for one dictation with no wake word in it: the request to
/// hand to Flow, or None for words to type. Certain requests come back at
/// once; a doubtful one is asked about in the approval queue, which takes no
/// focus, and only the person's own "Ask Flow" on that card makes it a request.
pub async fn smart_request(app: &AppHandle, transcript: &str, wake_word: &str, place: flowship_core::intent::Place) -> Option<Wake> {
    use flowship_core::intent::{Intent, classify};
    let state = app.state::<crate::state::AppState>();
    let known = state.knowledge.known();
    let lexicon = crate::knowledge::lexicon();
    match classify(transcript, wake_word, &known, lexicon.as_deref(), place) {
        Intent::Dictation => None,
        Intent::Request(wake) => {
            log::info!("wake: smart parsing took a dictation as a request");
            Some(wake)
        }
        Intent::Unsure(wake) => {
            let flow = crate::brand::assistant_name();
            state.bubble.set_message(intent_line(flow));
            let asked = intent_request(flow, &wake.request, &crate::db::new_id());
            let answer = crate::approvals::ask_person(app, asked, INTENT_WAIT).await;
            log::info!("wake: smart parsing asked; {}", if answer.allowed() { "a request" } else { "typed" });
            answer.allowed().then_some(wake)
        }
    }
}

/* ------------------------------------------- what the always-on listener heard */

/// How long a heard request waits on screen before anything happens with it.
const HEARD_PAUSE: Duration = Duration::from_secs(4);
/// How often a heard request looks for Stop, Esc, a dictation, and the person.
const HEARD_TICK: Duration = Duration::from_millis(100);

/// What the one heard request is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Its words are on screen with Stop; nothing else happens.
    Pause,
    /// The plan is being made (the first moment anything can leave the computer).
    Planning,
    /// It waits for the person's answer in the approval queue; nothing came forward.
    Asking,
    /// The plan runs, in Auto mode at most.
    Running,
}

struct Busy {
    id: u64,
    phase: Phase,
    stopped: bool,
    /// The line on the bubble that carries the Stop button, while there is one.
    shown: Option<String>,
}

/// One heard request at a time (L13), from the start of its pause to the end
/// of its run. A second one heard meanwhile finds the slot taken and is
/// dropped: never queued, never run later. Stop and Esc act on the request in
/// the slot whatever it is doing, and Esc stays captured for as long as the
/// slot is taken (`escape::acting`).
pub struct HeardSlot {
    inner: Mutex<(u64, Option<Busy>)>,
}

impl HeardSlot {
    pub const fn new() -> Self {
        HeardSlot { inner: Mutex::new((0, None)) }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, (u64, Option<Busy>)> {
        self.inner.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Takes the slot for a new request, or None when one is already in it.
    fn begin(&self) -> Option<Ticket<'_>> {
        let id = {
            let mut inner = self.lock();
            if inner.1.is_some() {
                return None;
            }
            inner.0 += 1;
            let id = inner.0;
            inner.1 = Some(Busy { id, phase: Phase::Pause, stopped: false, shown: None });
            id
        };
        crate::escape::refresh();
        Some(Ticket { slot: self, id })
    }

    /// A heard request is in its pause, being planned, or running.
    pub fn busy(&self) -> bool {
        self.lock().1.is_some()
    }

    /// What the request in the slot is doing.
    #[cfg(test)]
    pub fn phase(&self) -> Option<Phase> {
        self.lock().1.as_ref().map(|b| b.phase)
    }

    /// The bubble line that carries the Stop button now, if the bubble has one.
    pub fn shown(&self) -> Option<String> {
        self.lock().1.as_ref().and_then(|b| b.shown.clone())
    }

    /// Stop or Esc: stops the request in the slot, whatever it is doing.
    /// True when there was one.
    pub fn stop(&self) -> bool {
        match self.lock().1.as_mut() {
            Some(busy) => {
                busy.stopped = true;
                true
            }
            None => false,
        }
    }
}

impl Default for HeardSlot {
    fn default() -> Self {
        HeardSlot::new()
    }
}

/// The slot, held by the one request in it. Dropping it frees the slot.
struct Ticket<'a> {
    slot: &'a HeardSlot,
    id: u64,
}

impl Ticket<'_> {
    fn stopped(&self) -> bool {
        self.slot.lock().1.as_ref().is_some_and(|b| b.id == self.id && b.stopped)
    }

    fn set(&self, phase: Phase, shown: Option<String>) {
        if let Some(busy) = self.slot.lock().1.as_mut().filter(|b| b.id == self.id) {
            busy.phase = phase;
            busy.shown = shown;
        }
    }
}

impl Drop for Ticket<'_> {
    fn drop(&mut self) {
        {
            let mut inner = self.slot.lock();
            if inner.1.as_ref().is_some_and(|b| b.id == self.id) {
                inner.1 = None;
            }
        }
        crate::escape::refresh();
    }
}

static HEARD: HeardSlot = HeardSlot::new();

/// Stops the heard request Flow is busy with, if there is one (Esc, the bubble's Stop).
pub fn cancel_heard() -> bool {
    HEARD.stop()
}

/// A heard request is in its pause, being planned, or running: Esc belongs to it.
pub fn heard_busy() -> bool {
    HEARD.busy()
}

/// The bubble shows a heard request with its Stop button: nothing else may replace it.
pub fn heard_on_bubble() -> bool {
    HEARD.shown().is_some()
}

/// What became of a heard request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeardEnd {
    /// Stop or Esc: in the pause or while the plan was made, nothing ran; during the run, the run was stopped.
    Stopped,
    /// The person was not at the computer when it would have gone on: dropped, or its run stopped.
    Away,
    /// Another heard request was still in its pause or running, or a run of
    /// the person's own was going: this one was dropped, not queued.
    Busy,
    /// The person started a dictation before it ran: dropped (the bubble and Esc are the dictation's).
    Dictating,
    /// A coding task the person allowed in the queue: it is offered in Code, for the person to start.
    Drafted,
    /// The person was asked in the approval queue (a coding task, a plan they
    /// chose to see first, a request Flow cannot do) and did not allow it, or
    /// did not answer: nothing ran and no window came forward.
    Held,
    /// A request Flow cannot do, which the person allowed in the queue: the Agent screen shows it.
    Shown,
    /// The plan ran, in Auto mode at most.
    Ran,
    /// No plan came back.
    NoPlan,
}

/// A plan for a heard request, as the pause needs it.
pub struct HeardPlan {
    pub id: String,
    /// The plan as the Agent screen shows it.
    pub view: serde_json::Value,
    /// No steps: Flow cannot do it, or a key is missing.
    pub empty: bool,
    /// The plans of a request Obvious mode cut into parts, in the order the
    /// parts were said. Empty for a request that is one plan (`id`).
    pub legs: Vec<HeardLeg>,
}

/// One part of a heard request that Obvious mode cut into parts.
pub struct HeardLeg {
    pub id: String,
    /// The recipes, for a part that runs from them; None for the full agent's part.
    pub quicks: Option<Vec<flowship_core::obvious::Quick>>,
    /// No steps: Flow cannot do this part.
    pub empty: bool,
}

/// The plan of a heard request in parts: the first part's id, every part's
/// steps in order (so a card that asks first counts and names them all), and
/// empty only when no part has a step.
pub fn heard_plan_of(parts: Vec<(serde_json::Value, Option<Vec<flowship_core::obvious::Quick>>)>) -> HeardPlan {
    let text = |plan: &serde_json::Value, key: &str| plan.get(key).and_then(|v| v.as_str()).unwrap_or_default().to_string();
    let steps = |plan: &serde_json::Value| plan.get("steps").and_then(|s| s.as_array()).cloned().unwrap_or_default();
    let all: Vec<serde_json::Value> = parts.iter().flat_map(|(plan, _)| steps(plan)).collect();
    let mut view = parts.first().map(|(plan, _)| plan.clone()).unwrap_or_default();
    if let Some(map) = view.as_object_mut() {
        map.insert("steps".into(), serde_json::Value::Array(all.clone()));
    }
    let legs: Vec<HeardLeg> = parts.into_iter().map(|(plan, quicks)| HeardLeg { id: text(&plan, "id"), empty: steps(&plan).is_empty(), quicks }).collect();
    HeardPlan { id: legs.first().map(|leg| leg.id.clone()).unwrap_or_default(), view, empty: all.is_empty(), legs }
}

/// Why a heard request waits for the person in the approval queue.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Held {
    /// A coding task: Code would open with it as a draft.
    Code,
    /// The person chose to see heard requests before they run.
    Confirm,
    /// Flow cannot do it (no steps, or a key is missing): the Agent screen would say why.
    Cannot,
}

/// The card for a heard request that waits for the person. It is a heard
/// request's own question: Allow and Deny only, no standing answer, and the
/// card says that Flow heard it.
pub fn held_request(flow: &str, about: Held, request: &str, plan: Option<&HeardPlan>, id: &str) -> flowship_core::approvals::Request {
    use flowship_core::approvals::{Request, Scope, Source};
    let heard = format!("{flow} heard: \u{201c}{}\u{201d}.", short(request));
    let (title, detail) = match about {
        Held::Code => ("Open this task in Code?".to_string(), format!("{heard} It is a coding task. {flow} does not start it: Code opens with the task ready for you to start.")),
        Held::Confirm => {
            let titles: Vec<&str> =
                plan.and_then(|p| p.view.get("steps")).and_then(|s| s.as_array()).map(|steps| steps.iter().filter_map(|s| s.get("title").and_then(|t| t.as_str())).collect()).unwrap_or_default();
            let steps = match titles.as_slice() {
                [] => String::new(),
                [only] => format!(" It would take one step: \u{201c}{}\u{201d}.", short(only)),
                [first, ..] => format!(" It would take {} steps, starting with \u{201c}{}\u{201d}.", titles.len(), short(first)),
            };
            (format!("Run what {flow} heard?"), format!("{heard}{steps} You chose to see what {flow} hears before it runs."))
        }
        Held::Cannot => ("Open this request on the Agent screen?".to_string(), format!("{heard} {flow} cannot do it by itself. The Agent screen says why.")),
    };
    Request { id: id.to_string(), source: Source::Agent, title, detail, app: None, scope: Scope::heard(format!("heard:{id}")), choices: Request::choices(false), click_only: false }
}

/// What a heard request needs from the app. The app's is `AppHeard`; tests use a fake.
pub trait HeardHost: Send + Sync {
    /// The person is at the computer (`platform::user_present`).
    fn present(&self) -> bool;
    /// A dictation is recording: the bubble and Esc belong to it.
    fn dictating(&self) -> bool;
    /// Another run is going right now (`agent::run_going`): one of the person's own.
    fn working(&self) -> bool;
    /// Shows the words that were heard, with Stop. Nothing leaves the computer. Returns the line shown.
    fn show_pause(&self, request: &str, code: bool) -> String;
    /// Says the plan is being made, with Stop. Returns the line shown.
    fn show_planning(&self) -> String;
    /// Stop or Esc ended the request before anything ran.
    fn stopped(&self);
    /// The person was away: the request is dropped, with one line for when they are back.
    fn away(&self);
    /// Another heard request has the slot, or another run is going: this one
    /// is dropped, with one plain line. `shown` is the line on the bubble
    /// that carries the first one's Stop button, which must stay.
    fn busy(&self, shown: Option<&str>);
    /// Asks the person about a heard request that does not go on by itself,
    /// in the approval queue, which never takes the focus. True only for the
    /// person's own Allow on that card; Deny, no answer in time, and a card
    /// that was taken away are a no. Dropping the future takes the card away.
    /// Nothing of FlowShip comes forward here.
    fn ask(&self, about: Held, request: &str, plan: Option<&HeardPlan>) -> impl Future<Output = bool> + Send;
    /// The person allowed it in the queue: offers the task in Code and shows it. Never starts a session.
    fn code_draft(&self, request: &str);
    /// The user asked to be asked before anything heard runs.
    fn confirm(&self) -> bool;
    /// Plans the request as a heard one. This may reach a cloud planner, so it comes only after the pause.
    fn plan(&self, request: &str) -> impl Future<Output = Result<HeardPlan, String>> + Send;
    /// The person allowed it in the queue: shows a plan Flow cannot run on the Agent screen.
    fn show(&self, plan: &HeardPlan);
    /// Runs the plan. The plan carries its origin, so the runtime caps it at Auto.
    fn run(&self, plan: &HeardPlan) -> impl Future<Output = ()> + Send;
    /// Stops the run after its current step (Stop, Esc, or the person left).
    fn stop_run(&self, plan: &HeardPlan);
}

/// Why a heard request that has not run yet must not go on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Halt {
    Stopped,
    Dictating,
    Away,
}

fn halt<H: HeardHost>(host: &H, ticket: &Ticket<'_>) -> Option<Halt> {
    if ticket.stopped() {
        Some(Halt::Stopped)
    } else if host.dictating() {
        Some(Halt::Dictating)
    } else if !host.present() {
        Some(Halt::Away)
    } else {
        None
    }
}

fn halted<H: HeardHost>(host: &H, why: Halt) -> HeardEnd {
    match why {
        Halt::Stopped => {
            host.stopped();
            HeardEnd::Stopped
        }
        // The dictation has the bubble: nothing is shown over it.
        Halt::Dictating => HeardEnd::Dictating,
        Halt::Away => {
            host.away();
            HeardEnd::Away
        }
    }
}

/// The question about a heard request that does not go on by itself. Stop,
/// Esc and a locked screen end the wait and take the card away. A dictation
/// does not: the queue is not the bubble.
async fn asked<H: HeardHost>(host: &H, ticket: &Ticket<'_>, about: Held, request: &str, plan: Option<&HeardPlan>, tick: Duration) -> Result<bool, Halt> {
    ticket.set(Phase::Asking, None);
    let interrupted = async {
        loop {
            if ticket.stopped() {
                return Halt::Stopped;
            }
            if !host.present() {
                return Halt::Away;
            }
            tokio::time::sleep(tick).await;
        }
    };
    tokio::select! {
        allowed = host.ask(about, request, plan) => Ok(allowed),
        why = interrupted => Err(why),
    }
}

/// The one place every heard request passes through (L13), in order. It
/// takes the slot, or is dropped when another heard request has it. Its
/// words are shown with Stop, and for the pause nothing else happens. Then,
/// only if the person is still there and did not stop it or start a
/// dictation, a coding task is asked about in the approval queue and, on the
/// person's Allow, offered in Code as a draft, and Agent work is planned (the
/// first moment anything can leave the computer), then run, or asked about
/// in the queue first when the person chose that or Flow cannot do it.
/// Nothing a heard request does brings a FlowShip window forward: a window
/// comes up only after the person's own Allow on its card. Stop, Esc and a
/// locked screen end it at every point, the run included, and the slot is
/// free again only when the run has ended.
pub async fn heard_flow<H: HeardHost>(host: &H, request: &str, code: bool, slot: &HeardSlot, pause: Duration, tick: Duration) -> HeardEnd {
    if !host.present() {
        host.away();
        return HeardEnd::Away;
    }
    let Some(ticket) = slot.begin() else {
        host.busy(slot.shown().as_deref());
        return HeardEnd::Busy;
    };
    if host.dictating() {
        return HeardEnd::Dictating;
    }
    // One run at a time when a heard request is involved: while the person's
    // own run is going, what Flow hears is dropped, never run beside it.
    if host.working() {
        host.busy(None);
        return HeardEnd::Busy;
    }
    ticket.set(Phase::Pause, Some(host.show_pause(request, code)));
    let started = Instant::now();
    while started.elapsed() < pause && halt(host, &ticket).is_none() {
        tokio::time::sleep(tick).await;
    }
    if let Some(why) = halt(host, &ticket) {
        return halted(host, why);
    }
    if code {
        return match asked(host, &ticket, Held::Code, request, None, tick).await {
            Ok(true) => {
                host.code_draft(request);
                HeardEnd::Drafted
            }
            Ok(false) => HeardEnd::Held,
            Err(why) => halted(host, why),
        };
    }
    ticket.set(Phase::Planning, Some(host.show_planning()));
    let interrupted = async {
        loop {
            if let Some(why) = halt(host, &ticket) {
                return why;
            }
            tokio::time::sleep(tick).await;
        }
    };
    // Stop while the plan is made drops the planner call, so nothing more is sent.
    let plan = tokio::select! {
        plan = host.plan(request) => plan,
        why = interrupted => return halted(host, why),
    };
    let Ok(plan) = plan else { return HeardEnd::NoPlan };
    // The screen may have locked, or Stop may have come, as the plan arrived.
    if let Some(why) = halt(host, &ticket) {
        return halted(host, why);
    }
    if plan.empty || host.confirm() {
        let about = if plan.empty { Held::Cannot } else { Held::Confirm };
        match asked(host, &ticket, about, request, Some(&plan), tick).await {
            Ok(true) if plan.empty => {
                host.show(&plan);
                return HeardEnd::Shown;
            }
            // The person allowed the run: it goes on as any heard run does, in Auto mode at most.
            Ok(true) => {}
            Ok(false) => return HeardEnd::Held,
            Err(why) => return halted(host, why),
        }
    }
    // The person started a run of their own while this one waited: theirs goes on alone.
    if host.working() {
        ticket.set(Phase::Planning, None);
        host.busy(None);
        return HeardEnd::Busy;
    }
    ticket.set(Phase::Running, None);
    let run = host.run(&plan);
    tokio::pin!(run);
    let mut end = HeardEnd::Ran;
    loop {
        tokio::select! {
            () = &mut run => return end,
            () = tokio::time::sleep(tick) => {
                if end != HeardEnd::Ran {
                    continue;
                }
                if ticket.stopped() {
                    host.stop_run(&plan);
                    end = HeardEnd::Stopped;
                } else if !host.present() {
                    host.stop_run(&plan);
                    host.away();
                    end = HeardEnd::Away;
                }
            }
        }
    }
}

/// The bubble during the pause.
pub fn pause_line(flow: &str, request: &str, code: bool) -> String {
    let next = if code { "It goes to Code in a few seconds." } else { "It starts in a few seconds." };
    format!("{flow} heard: \u{201c}{}\u{201d}. {next}", short(request))
}

/// The bubble while the plan for a heard request is made.
pub fn planning_line(flow: &str) -> String {
    format!("{flow} is working out the steps.")
}

/// The line for a heard request that was dropped because another request is not done.
pub fn busy_line(flow: &str) -> String {
    format!("{flow} is busy with another request, so it did not take this one.")
}

/// What the bubble shows when a second heard request is dropped: the first
/// one's line with its Stop button kept, or the plain line alone when the
/// first one is already running (its Stop is on the Agent screen and Esc).
pub fn busy_bubble(flow: &str, shown: Option<&str>) -> (String, bool) {
    match shown {
        Some(line) => (format!("{line} {}", busy_line(flow)), true),
        None => (busy_line(flow), false),
    }
}

/// The line left for the person when a heard request was dropped while they were away.
pub fn away_line(flow: &str) -> String {
    format!("While you were away, {flow} heard a request and did not run it.")
}

/// A request the always-on listener heard (idea 1). Anyone audible near the
/// computer could have said it, so it enters here and nowhere else, as
/// `Origin::Heard`, and goes through `heard_flow`: one at a time, shown
/// first with a few seconds to stop it, nothing planned or sent before that
/// pause ends, never a mode from the spoken words, Auto at most in every
/// step it leads to, a coding task only offered in Code, and nothing while
/// the person is away.
pub fn hand_heard(app: &AppHandle, request: String, code: bool) {
    let request = request.trim().to_string();
    if request.is_empty() || paused(app) {
        return;
    }
    // On the device only: the words are matched against names this computer knows.
    let wake = prepare(app, Wake { before: String::new(), request, mode: None, code: false });
    let code = code || wake.code;
    let host = AppHeard { app: app.clone() };
    tauri::async_runtime::spawn(async move {
        let end = heard_flow(&host, &wake.request, code, &HEARD, HEARD_PAUSE, HEARD_TICK).await;
        log::info!("wake: a heard request ended ({end:?})");
    });
}

/// The app's side of a heard request.
struct AppHeard {
    app: AppHandle,
}

/// One "while you were away" line waits at a time.
pub struct AwayNote(AtomicBool);

impl AwayNote {
    pub const fn new() -> Self {
        AwayNote(AtomicBool::new(false))
    }

    /// True for the first request dropped while the person is away; false
    /// while that one's line still waits to be shown.
    fn claim(&self) -> bool {
        !self.0.swap(true, Ordering::SeqCst)
    }

    /// Waits until the person is back, at most `limit` (a line about a
    /// request older than that says nothing useful). True when they came back.
    async fn wait(&self, present: impl Fn() -> bool, limit: Duration, tick: Duration) -> bool {
        let since = Instant::now();
        while !present() && since.elapsed() < limit {
            tokio::time::sleep(tick).await;
        }
        self.0.store(false, Ordering::SeqCst);
        present()
    }
}

impl Default for AwayNote {
    fn default() -> Self {
        AwayNote::new()
    }
}

static AWAY_NOTE: AwayNote = AwayNote::new();

/// Numbers the queue cards of heard coding tasks, which have no plan to take an id from.
static HELD_CODE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// The Stop button on the bubble of a heard request.
fn stop_action() -> crate::bubble::BubbleAction {
    crate::bubble::BubbleAction { kind: crate::bubble::ActionKind::StopHeard, label: "Stop".into(), model_id: None }
}

impl AppHeard {
    fn state(&self) -> Option<tauri::State<'_, crate::state::AppState>> {
        self.app.try_state::<crate::state::AppState>()
    }

    fn show_with_stop(&self, line: &str) {
        if let Some(state) = self.state() {
            state.bubble.error_with_action(line, stop_action());
        }
    }
}

impl HeardHost for AppHeard {
    fn present(&self) -> bool {
        crate::platform::user_present()
    }

    fn dictating(&self) -> bool {
        crate::listen::mic().dictation
    }

    fn working(&self) -> bool {
        crate::agent::run_going()
    }

    fn show_pause(&self, request: &str, code: bool) -> String {
        let line = pause_line(crate::brand::assistant_name(), request, code);
        self.show_with_stop(&line);
        line
    }

    fn show_planning(&self) -> String {
        let line = planning_line(crate::brand::assistant_name());
        self.show_with_stop(&line);
        line
    }

    fn stopped(&self) {
        if let Some(state) = self.state() {
            state.bubble.finish(crate::bubble::BubbleState::Cancelled, Some("Stopped. Nothing ran.".into()), Duration::from_millis(1600));
        }
    }

    fn away(&self) {
        if let Some(state) = self.state() {
            state.bubble.hide();
        }
        if !AWAY_NOTE.claim() {
            return;
        }
        let app = self.app.clone();
        tauri::async_runtime::spawn(async move {
            if AWAY_NOTE.wait(crate::platform::user_present, Duration::from_secs(24 * 3600), Duration::from_secs(1)).await
                && let Some(state) = app.try_state::<crate::state::AppState>()
            {
                state.bubble.finish(crate::bubble::BubbleState::Cancelled, Some(away_line(crate::brand::assistant_name())), Duration::from_secs(8));
            }
        });
    }

    fn busy(&self, shown: Option<&str>) {
        let (line, with_stop) = busy_bubble(crate::brand::assistant_name(), shown);
        if with_stop {
            // The first request's words and its Stop button stay on the bubble.
            self.show_with_stop(&line);
        } else if let Some(state) = self.state() {
            state.bubble.finish(crate::bubble::BubbleState::Cancelled, Some(line), Duration::from_millis(3200));
        }
    }

    async fn ask(&self, about: Held, request: &str, plan: Option<&HeardPlan>) -> bool {
        // The card is in the queue at the edge of the screen; the bubble's line and its Stop go.
        if let Some(state) = self.state() {
            state.bubble.hide();
        }
        let id = match plan {
            Some(plan) => format!("heard-{}", plan.id),
            None => format!("heard-code-{}", HELD_CODE.fetch_add(1, Ordering::SeqCst)),
        };
        let card = held_request(crate::brand::assistant_name(), about, request, plan, &id);
        crate::approvals::ask_person(&self.app, card, crate::approvals::DEFAULT_WAIT).await == flowship_core::approvals::Outcome::Allowed
    }

    fn code_draft(&self, request: &str) {
        open_code(&self.app, request.to_string(), Origin::Heard);
    }

    fn confirm(&self) -> bool {
        self.state().is_some_and(|s| s.settings.get().triggers.confirm_heard)
    }

    async fn plan(&self, request: &str) -> Result<HeardPlan, String> {
        // Obvious mode: the parts are read on this computer. An obvious part's plan is its recipe; only what is
        // left for the full agent is planned by a model. Every part is planned before any runs, so a card that
        // asks first can say all of it, and a heard request never starts half of itself.
        if let Some(legs) = obvious::read_parts(&self.app, request).await.map(obvious::legs) {
            let mut plans = Vec::new();
            for leg in legs {
                let planned = match leg {
                    Leg::Quick { text, quicks } => crate::agent::quick_plan(&self.app, &text, &quicks, Origin::Heard).map(|plan| (plan, Some(quicks))),
                    Leg::Rest { text } => crate::agent::plan_request(&self.app, text, None, Origin::Heard).await.map(|plan| (plan, None)),
                };
                match planned {
                    Ok((plan, quicks)) => {
                        crate::agent::mark_wake(&plan.id);
                        plans.push((serde_json::to_value(&plan).unwrap_or_default(), quicks));
                    }
                    Err(e) => {
                        if let Some(state) = self.state() {
                            state.bubble.error(e.clone());
                        }
                        return Err(e);
                    }
                }
            }
            log::info!("wake: a heard request in {} part(s), with Obvious mode", plans.len());
            return Ok(heard_plan_of(plans));
        }
        match crate::agent::plan_request(&self.app, request.to_string(), None, Origin::Heard).await {
            Ok(plan) => {
                crate::agent::mark_wake(&plan.id);
                Ok(HeardPlan { id: plan.id.clone(), empty: plan.steps.is_empty(), view: serde_json::to_value(&plan).unwrap_or_default(), legs: Vec::new() })
            }
            Err(e) => {
                if let Some(state) = self.state() {
                    state.bubble.error(e.clone());
                }
                Err(e)
            }
        }
    }

    fn show(&self, plan: &HeardPlan) {
        let _ = self.app.emit("agent-wake", json!({ "plan": plan.view, "running": false }));
        crate::agent::show_wake_plan(&self.app);
    }

    async fn run(&self, plan: &HeardPlan) {
        if !plan.legs.is_empty() {
            return self.run_legs(plan).await;
        }
        if let Some(state) = self.state() {
            state.bubble.finish(crate::bubble::BubbleState::Inserted, Some(format!("{} is on it", crate::brand::assistant_name())), Duration::from_millis(1600));
        }
        let _ = self.app.emit("agent-wake", json!({ "plan": plan.view, "running": true }));
        // No mode from the words, and the plan's origin caps the rest (`agent::run_plan`).
        match crate::agent::run_plan(&self.app, &plan.id, None).await {
            // A step that waits for the person's OK is in the approval queue (idea 4): the queue shows it
            // without taking the focus, with Allow and Deny only for a heard request, so no window comes up here.
            Ok(_) => {}
            // The reason can repeat what a model wrote from the heard words: its length only.
            Err(e) => log::info!("wake: the heard request stopped (a reason of {} characters)", e.chars().count()),
        }
    }

    fn stop_run(&self, plan: &HeardPlan) {
        crate::agent::stop_plan(&self.app, &plan.id);
        // Every part of it: the one that runs, and the ones that have not started.
        for leg in plan.legs.iter().filter(|leg| leg.id != plan.id) {
            crate::agent::stop_plan(&self.app, &leg.id);
        }
    }
}

impl AppHeard {
    /// Runs the parts of a heard request in the order they were said. Each
    /// is a heard plan of its own: no mode from the words, Auto at most, and
    /// a step that needs the person's OK waits in the queue with Allow and
    /// Deny only. Stop, Esc and a locked screen end all of it (`stop_run`).
    async fn run_legs(&self, plan: &HeardPlan) {
        let legs: Vec<&HeardLeg> = plan.legs.iter().filter(|leg| !leg.empty).collect();
        // An obvious part shows its own line when it is done, a moment from now.
        if legs.first().is_some_and(|leg| leg.quicks.is_none())
            && let Some(state) = self.state()
        {
            state.bubble.finish(crate::bubble::BubbleState::Inserted, Some(format!("{} is on it", crate::brand::assistant_name())), Duration::from_millis(1600));
        }
        let mut ends = Vec::new();
        for (i, leg) in legs.iter().enumerate() {
            let end = obvious::run_leg(&self.app, &leg.id, None, i + 1 < legs.len()).await;
            if let Some(quicks) = &leg.quicks {
                obvious::show_quick_end(&self.app, quicks, &end);
            }
            let stopped = end == obvious::LegEnd::Stopped;
            ends.push(end);
            if stopped {
                break;
            }
        }
        // How each part ended, never its words or a reason a model wrote from them.
        log::info!("wake: the heard request's parts ended ({})", obvious::ends_line(&ends));
    }
}

/// The request on screen, cut to a line.
fn short(request: &str) -> String {
    let words: Vec<&str> = request.split_whitespace().collect();
    if words.len() <= 14 { words.join(" ") } else { format!("{} ...", words[..14].join(" ")) }
}

/// The `flow-wake` event for the Code screen. `heard` is true for every
/// request that may not start a Code session by itself (L13 e): the Code
/// screen then only offers the task, beside what the person typed, and never starts it.
pub fn code_wake(request: &str, origin: Origin) -> serde_json::Value {
    json!({ "target": "code", "request": request, "heard": !origin.may_start_code() })
}

/// Brings up Code with the task.
fn open_code(app: &AppHandle, request: String, origin: Origin) {
    log::info!("wake: a coding request, opening Code{}", if origin.heard() { " with a draft" } else { "" });
    crate::ui::show_main(app);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(WINDOW_LOAD).await;
        let _ = app.emit("navigate", json!({ "route": "/code" }));
        let _ = app.emit("flow-wake", code_wake(&request, origin));
    });
}

/// A request the user typed, said while dictating, or started with a key.
fn run(app: &AppHandle, wake: Wake, dictated: Dictated) {
    if wake.code {
        open_code(app, wake.request, Origin::Person);
        return;
    }
    let app = app.clone();
    log::info!("wake: an Agent request{}", if wake.mode.is_some() { ", with its mode" } else { "" });
    tauri::async_runtime::spawn(async move {
        // Obvious mode: read on this computer, before anything is planned.
        if let Some(legs) = obvious::read_parts(&app, &wake.request).await.map(obvious::legs) {
            // The obvious parts run at once from their recipes; the rest goes to the full agent, in the order said.
            let host = obvious::PersonRelay { app: app.clone(), mode: mode_of(wake.mode), context: context_for(&dictated) };
            let ends = obvious::relay(&host, &legs).await;
            log::info!("wake: Obvious mode ran {} part(s) ({})", legs.len(), obvious::ends_line(&ends));
            return;
        }
        let plan = match crate::agent::plan_request(&app, wake.request.clone(), context_for(&dictated), Origin::Person).await {
            Ok(plan) => plan,
            Err(e) => {
                log::info!("wake: no plan ({e})");
                app.state::<crate::state::AppState>().bubble.error(e);
                return;
            }
        };
        crate::agent::mark_wake(&plan.id);
        let _ = app.emit("agent-wake", json!({ "plan": plan, "running": !plan.steps.is_empty() }));
        if crate::agent::is_said(&plan) {
            // Saved for later: one line where they spoke, and no window.
            app.state::<crate::state::AppState>().bubble.set_message(plan.reply.unwrap_or(plan.summary));
            return;
        }
        if plan.steps.is_empty() {
            // Flow cannot do it, or it needs a key: say so where the user can act on it.
            crate::agent::show_wake_plan(&app);
            return;
        }
        match crate::agent::run_plan(&app, &plan.id, mode_of(wake.mode)).await {
            // A step that waits for the user's OK is in the approval queue (idea 4).
            Ok(_) => {}
            Err(e) => log::info!("wake: the run stopped ({e})"),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_smart_parsing_card_asks_about_these_words_only() {
        use flowship_core::approvals::{Choice, Source};
        let card = intent_request("Flow", "Open Safari and do my DeltaMath homework", "abc");
        assert_eq!(card.source, Source::Intent);
        assert_eq!(card.title, "Ask Flow to do this?");
        assert!(card.detail.contains("\u{201c}Open Safari and do my DeltaMath homework\u{201d}"), "{}", card.detail);
        assert!(card.detail.ends_with("With no answer it is typed."), "{}", card.detail);
        assert_eq!(card.choices, vec![Choice::Allow, Choice::Deny], "no Allow All: each dictation is asked about by itself");
        assert_eq!(card.scope.name, "intent:abc");
        assert!(!card.scope.origin.heard(), "the person said it with their own key");
        assert_eq!(intent_line("Flow"), "For Flow, or to type? Answer at the edge of the screen.");
    }

    #[test]
    fn a_prompt_box_is_where_commands_are_typed() {
        // An AI chat, a code editor and a terminal take commands as text; other apps do not.
        assert!(place_for("com.apple.Terminal", "zsh", None, true).prompt_box);
        assert!(place_for("com.openai.chat", "ChatGPT", None, true).prompt_box);
        assert!(place_for("com.apple.Safari", "ChatGPT", Some("https://chatgpt.com/"), true).prompt_box);
        let mail = place_for("com.apple.mail", "Inbox", None, false);
        assert!(!mail.prompt_box && !mail.editable);
        assert!(!place_for("com.apple.Safari", "DeltaMath", Some("https://www.deltamath.com/app"), true).prompt_box);
    }
    use std::sync::Mutex;

    #[test]
    fn the_task_hears_what_was_dictated_and_where() {
        let d = Dictated { app: "Mail".into(), title: "New Message".into(), text: "Hey Ashlee, the deck is ready.".into() };
        let context = context_for(&d).unwrap();
        assert!(context.contains("into Mail (the window \"New Message\")"), "{context}");
        assert!(context.ends_with("\"\"\"\nHey Ashlee, the deck is ready.\n\"\"\""), "{context}");
        assert_eq!(context_for(&Dictated::default()), None);
        assert_eq!(mode_of(Some(SaidMode::Ghost)), Some(Mode::Ghost));
        assert_eq!(mode_of(None), None);
    }

    /// The app around a heard request, in memory: records what happened and when.
    /// `plan` is the only way out of the computer, so a request that was never
    /// planned sent nothing.
    struct Fake {
        present: AtomicBool,
        dictating: AtomicBool,
        /// A run of the person's own is going.
        working: AtomicBool,
        /// The person leaves while the plan is made.
        leave_while_planning: bool,
        confirm: bool,
        empty_plan: bool,
        /// The person's answer to the card in the queue; None: they never answer.
        answer: Option<bool>,
        /// What the card was about.
        asked: Mutex<Vec<Held>>,
        /// How long the plan and the run take.
        plan_takes: Duration,
        run_takes: Duration,
        /// Set by `stop_run`; the run ends when it sees it, as the runtime's does after its current step.
        run_stopped: AtomicBool,
        events: Mutex<Vec<(&'static str, Instant)>>,
        /// What `busy` was given: the first request's line with Stop, or None.
        busy_shown: Mutex<Vec<Option<String>>>,
    }

    impl Fake {
        fn new() -> Fake {
            Fake {
                present: AtomicBool::new(true),
                dictating: AtomicBool::new(false),
                working: AtomicBool::new(false),
                leave_while_planning: false,
                confirm: false,
                empty_plan: false,
                answer: Some(false),
                asked: Mutex::new(Vec::new()),
                plan_takes: Duration::ZERO,
                run_takes: Duration::ZERO,
                run_stopped: AtomicBool::new(false),
                events: Mutex::new(Vec::new()),
                busy_shown: Mutex::new(Vec::new()),
            }
        }
        fn note(&self, what: &'static str) {
            self.events.lock().unwrap().push((what, Instant::now()));
        }
        fn names(&self) -> Vec<&'static str> {
            self.events.lock().unwrap().iter().map(|(n, _)| *n).collect()
        }
        fn at(&self, what: &str) -> Option<Instant> {
            self.events.lock().unwrap().iter().find(|(n, _)| *n == what).map(|(_, t)| *t)
        }
    }

    impl HeardHost for Fake {
        fn present(&self) -> bool {
            self.present.load(Ordering::SeqCst)
        }
        fn dictating(&self) -> bool {
            self.dictating.load(Ordering::SeqCst)
        }
        fn working(&self) -> bool {
            self.working.load(Ordering::SeqCst)
        }
        fn show_pause(&self, request: &str, code: bool) -> String {
            self.note(if code { "pause-code" } else { "pause" });
            pause_line("Flow", request, code)
        }
        fn show_planning(&self) -> String {
            self.note("planning");
            planning_line("Flow")
        }
        fn stopped(&self) {
            self.note("stopped");
        }
        fn away(&self) {
            self.note("away");
        }
        fn busy(&self, shown: Option<&str>) {
            self.note("busy");
            self.busy_shown.lock().unwrap().push(shown.map(str::to_string));
        }
        async fn ask(&self, about: Held, _request: &str, _plan: Option<&HeardPlan>) -> bool {
            self.note("ask");
            self.asked.lock().unwrap().push(about);
            match self.answer {
                Some(answer) => {
                    tokio::time::sleep(Duration::from_millis(80)).await;
                    answer
                }
                // Nobody answers: the wait ends only when the flow drops it. The test's own deadline bounds it.
                None => std::future::pending().await,
            }
        }
        fn code_draft(&self, _request: &str) {
            self.note("draft");
        }
        fn confirm(&self) -> bool {
            self.confirm
        }
        async fn plan(&self, _request: &str) -> Result<HeardPlan, String> {
            self.note("plan");
            if self.leave_while_planning {
                self.present.store(false, Ordering::SeqCst);
            }
            tokio::time::sleep(self.plan_takes).await;
            self.note("planned");
            Ok(HeardPlan { id: "plan-1".into(), view: json!({}), empty: self.empty_plan, legs: Vec::new() })
        }
        fn show(&self, _plan: &HeardPlan) {
            self.note("show");
        }
        async fn run(&self, _plan: &HeardPlan) {
            self.note("run");
            let started = Instant::now();
            while started.elapsed() < self.run_takes && !self.run_stopped.load(Ordering::SeqCst) {
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
            self.note("ran");
        }
        fn stop_run(&self, _plan: &HeardPlan) {
            self.note("stop-run");
            self.run_stopped.store(true, Ordering::SeqCst);
        }
    }

    const PAUSE: Duration = Duration::from_millis(150);
    const TICK: Duration = Duration::from_millis(5);
    const REQUEST: &str = "fix the failing test in the code";

    /// The heard flow, with a deadline so a test can never hang. `during` runs
    /// alongside it, `after` into the pause.
    fn flow(host: &Fake, code: bool, slot: &HeardSlot, after: Duration, during: impl FnOnce()) -> HeardEnd {
        tauri::async_runtime::block_on(async {
            let side = async {
                tokio::time::sleep(after).await;
                during();
            };
            let both = async { tokio::join!(heard_flow(host, REQUEST, code, slot, PAUSE, TICK), side).0 };
            tokio::time::timeout(Duration::from_secs(10), both).await.expect("the heard flow ends")
        })
    }

    /// The heard flow, with `during` run a moment after the request reached
    /// `phase`: no test depends on how long a pause or a plan really took.
    fn flow_at(host: &Fake, slot: &HeardSlot, phase: Phase, during: impl FnOnce()) -> HeardEnd {
        tauri::async_runtime::block_on(async {
            let side = async {
                let started = Instant::now();
                while slot.phase() != Some(phase) && started.elapsed() < Duration::from_secs(5) {
                    tokio::time::sleep(Duration::from_millis(2)).await;
                }
                assert_eq!(slot.phase(), Some(phase), "the request reached this phase");
                tokio::time::sleep(Duration::from_millis(15)).await;
                during();
            };
            let both = async { tokio::join!(heard_flow(host, REQUEST, false, slot, PAUSE, TICK), side).0 };
            tokio::time::timeout(Duration::from_secs(10), both).await.expect("the heard flow ends")
        })
    }

    /// The tests that use the app's own slot (Esc reads it) run one at a time.
    static SERIAL: Mutex<()> = Mutex::new(());

    #[test]
    fn wake_heard_shows_the_words_first_and_plans_only_after_the_pause() {
        let host = Fake::new();
        let end = flow(&host, false, &HeardSlot::new(), Duration::ZERO, || {});
        assert_eq!(end, HeardEnd::Ran);
        assert_eq!(host.names(), vec!["pause", "planning", "plan", "planned", "run", "ran"], "shown first, then planned, then run");
        let waited = host.at("plan").unwrap() - host.at("pause").unwrap();
        assert!(waited >= PAUSE, "nothing is planned (nothing leaves the computer) before the pause ends: {waited:?}");
        // The user asked to be asked: planned after the pause, then asked about in the approval queue.
        // (Corrected in round 9: it used to be shown on the Agent screen, which came forward. Now the
        // card waits in the queue and nothing comes forward; without the person's Allow it never runs.)
        let asked = Fake { confirm: true, ..Fake::new() };
        assert_eq!(flow(&asked, false, &HeardSlot::new(), Duration::ZERO, || {}), HeardEnd::Held);
        assert_eq!(asked.names(), vec!["pause", "planning", "plan", "planned", "ask"]);
        assert_eq!(*asked.asked.lock().unwrap(), vec![Held::Confirm]);
        let cannot = Fake { empty_plan: true, ..Fake::new() };
        assert_eq!(flow(&cannot, false, &HeardSlot::new(), Duration::ZERO, || {}), HeardEnd::Held);
        assert_eq!(cannot.names(), vec!["pause", "planning", "plan", "planned", "ask"]);
        assert_eq!(*cannot.asked.lock().unwrap(), vec![Held::Cannot]);
    }

    /// Round 9: a heard request that is held (the person chose to see heard
    /// requests first, Flow cannot do it, or it is a coding task) goes to the
    /// approval queue. Nothing of FlowShip comes forward for it: a window
    /// comes up only after the person's own Allow on its card.
    #[test]
    fn wake_heard_a_held_request_waits_in_the_queue_and_brings_no_window_forward() {
        // The person allows the run they chose to see first: it runs like any heard run.
        let allowed = Fake { confirm: true, answer: Some(true), ..Fake::new() };
        assert_eq!(flow(&allowed, false, &HeardSlot::new(), Duration::ZERO, || {}), HeardEnd::Ran);
        assert_eq!(allowed.names(), vec!["pause", "planning", "plan", "planned", "ask", "run", "ran"]);
        // A request Flow cannot do: shown on the Agent screen only after Allow.
        let cannot = Fake { empty_plan: true, answer: Some(true), ..Fake::new() };
        assert_eq!(flow(&cannot, false, &HeardSlot::new(), Duration::ZERO, || {}), HeardEnd::Shown);
        assert_eq!(cannot.names(), vec!["pause", "planning", "plan", "planned", "ask", "show"]);
        // A coding task: Code opens only after Allow; Deny opens nothing.
        let code = Fake { answer: Some(true), ..Fake::new() };
        assert_eq!(flow(&code, true, &HeardSlot::new(), Duration::ZERO, || {}), HeardEnd::Drafted);
        assert_eq!(code.names(), vec!["pause-code", "ask", "draft"]);
        assert_eq!(*code.asked.lock().unwrap(), vec![Held::Code]);
        let denied = Fake::new();
        assert_eq!(flow(&denied, true, &HeardSlot::new(), Duration::ZERO, || {}), HeardEnd::Held);
        assert_eq!(denied.names(), vec!["pause-code", "ask"]);
        // The person allowed, but started a run of their own meanwhile: theirs goes on alone.
        let busy = Fake { confirm: true, answer: Some(true), ..Fake::new() };
        let end = flow_at(&busy, &HeardSlot::new(), Phase::Asking, || busy.working.store(true, Ordering::SeqCst));
        assert_eq!(end, HeardEnd::Busy);
        assert!(!busy.names().contains(&"run"));

        // Nobody answers. Stop takes the card away and nothing runs or shows; so does a locked screen.
        for (confirm, empty_plan) in [(true, false), (false, true)] {
            let slot = HeardSlot::new();
            let host = Fake { confirm, empty_plan, answer: None, ..Fake::new() };
            let end = flow_at(&host, &slot, Phase::Asking, || assert!(slot.stop(), "the question was waiting"));
            assert_eq!(end, HeardEnd::Stopped);
            let names = host.names();
            assert_eq!(names.last(), Some(&"stopped"));
            assert!(!names.contains(&"run") && !names.contains(&"show") && !names.contains(&"draft"), "{names:?}");
            assert!(!slot.busy(), "the slot is free again");
            let host = Fake { confirm, empty_plan, answer: None, ..Fake::new() };
            let end = flow_at(&host, &HeardSlot::new(), Phase::Asking, || host.present.store(false, Ordering::SeqCst));
            assert_eq!(end, HeardEnd::Away);
            let names = host.names();
            assert!(!names.contains(&"run") && !names.contains(&"show"), "{names:?}");
        }
        // A dictation started while the card waits does not answer it or take it away.
        let host = Fake { confirm: true, answer: Some(true), ..Fake::new() };
        let end = flow_at(&host, &HeardSlot::new(), Phase::Asking, || host.dictating.store(true, Ordering::SeqCst));
        assert_eq!(end, HeardEnd::Ran);
        // While the card waits, a second heard request is dropped: the slot is taken.
        let slot = HeardSlot::new();
        let first = Fake { confirm: true, answer: None, ..Fake::new() };
        let second = Fake::new();
        let (end, end_second) = tauri::async_runtime::block_on(async {
            let later = async {
                let started = Instant::now();
                while slot.phase() != Some(Phase::Asking) && started.elapsed() < Duration::from_secs(5) {
                    tokio::time::sleep(Duration::from_millis(2)).await;
                }
                let end = heard_flow(&second, "delete everything in Documents", false, &slot, PAUSE, TICK).await;
                assert!(slot.stop(), "the first one still waits for its answer");
                end
            };
            let both = async { tokio::join!(heard_flow(&first, REQUEST, false, &slot, PAUSE, TICK), later) };
            tokio::time::timeout(Duration::from_secs(10), both).await.expect("both flows end")
        });
        assert_eq!((end, end_second), (HeardEnd::Stopped, HeardEnd::Busy));
        assert_eq!(second.names(), vec!["busy"]);
        assert_eq!(second.busy_shown.lock().unwrap()[0], None, "the card has no bubble line to add to");

        // The cards, as the queue shows them: a heard request's own question (Allow and Deny only, the
        // heard mark, a scope no standing answer is kept for), with what was heard and what Allow does.
        let plan = HeardPlan { id: "p7".into(), view: json!({ "steps": [{ "title": "Open Mail" }, { "title": "Write to Sam" }, { "title": "Send it" }] }), empty: false, legs: Vec::new() };
        let card = held_request("Flow", Held::Confirm, "send Sam the report", Some(&plan), "heard-p7");
        assert_eq!(card.title, "Run what Flow heard?");
        assert_eq!(card.detail, "Flow heard: \u{201c}send Sam the report\u{201d}. It would take 3 steps, starting with \u{201c}Open Mail\u{201d}. You chose to see what Flow hears before it runs.");
        assert!(card.scope.origin.heard() && !card.offers_allow_all() && card.scope.name == "heard:heard-p7" && card.id == "heard-p7");
        let one = HeardPlan { id: "p8".into(), view: json!({ "steps": [{ "title": "Open Mail" }] }), empty: false, legs: Vec::new() };
        assert_eq!(
            held_request("Flow", Held::Confirm, "open Mail", Some(&one), "heard-p8").detail,
            "Flow heard: \u{201c}open Mail\u{201d}. It would take one step: \u{201c}Open Mail\u{201d}. You chose to see what Flow hears before it runs."
        );
        let cannot = held_request("Flow", Held::Cannot, "book a flight", Some(&HeardPlan { id: "p9".into(), view: json!({}), empty: true, legs: Vec::new() }), "heard-p9");
        assert_eq!(cannot.title, "Open this request on the Agent screen?");
        assert_eq!(cannot.detail, "Flow heard: \u{201c}book a flight\u{201d}. Flow cannot do it by itself. The Agent screen says why.");
        let code = held_request("Flow", Held::Code, "fix the failing test", None, "heard-code-1");
        assert_eq!(code.title, "Open this task in Code?");
        assert_eq!(code.detail, "Flow heard: \u{201c}fix the failing test\u{201d}. It is a coding task. Flow does not start it: Code opens with the task ready for you to start.");
        for card in [&card, &cannot, &code] {
            assert!(card.scope.origin.heard() && !card.offers_allow_all());
            assert!(!card.title.contains('\u{2014}') && !card.detail.contains('\u{2014}'));
        }

        // The app's own host: the question is the person's alone (`ask_person`), with the queue's usual
        // wait; the bubble goes; and no function of the question path brings a window forward. The two
        // that do (`code_draft`, `show`) are reached only after `Ok(true)`.
        let wake: String =
            include_str!("wake.rs").split("mod tests").next().unwrap_or_default().lines().filter(|l| !l.trim_start().starts_with("//")).flat_map(str::split_whitespace).collect::<Vec<_>>().join(" ");
        assert!(wake.contains("crate::approvals::ask_person(&self.app, card, crate::approvals::DEFAULT_WAIT).await == flowship_core::approvals::Outcome::Allowed"));
        let ask = wake.split("async fn ask(&self, about: Held, request: &str, plan: Option<&HeardPlan>) -> bool {").nth(1).unwrap_or_default().split("fn code_draft").next().unwrap_or_default();
        assert!(ask.contains("state.bubble.hide();"));
        for forward in ["show_main", "show_wake_plan", "open_code", "\"navigate\"", "set_focus"] {
            assert!(!ask.contains(forward), "the question brings nothing forward: {forward}");
        }
        assert!(wake.contains("Ok(true) => { host.code_draft(request); HeardEnd::Drafted }"));
        assert!(wake.contains("Ok(true) if plan.empty => { host.show(&plan); return HeardEnd::Shown; }"));
        assert_eq!(wake.matches("host.code_draft(").count() + wake.matches("host.show(").count(), 2, "no other way to a window");
        assert!(!wake.contains("fn hold("), "nothing shows a heard plan without the person's Allow");
    }

    /// The pause the app really uses is four seconds: with the app's own
    /// constants nothing is planned for that long.
    #[test]
    fn wake_heard_real_pause_is_four_seconds() {
        assert_eq!(HEARD_PAUSE, Duration::from_secs(4));
        assert!(HEARD_TICK <= Duration::from_millis(250), "Stop is seen quickly");
        let host = Fake::new();
        let slot = HeardSlot::new();
        let end = tauri::async_runtime::block_on(async {
            tokio::time::timeout(Duration::from_secs(8), heard_flow(&host, REQUEST, false, &slot, HEARD_PAUSE, HEARD_TICK)).await.expect("the heard flow ends")
        });
        assert_eq!(end, HeardEnd::Ran);
        let waited = host.at("plan").unwrap() - host.at("pause").unwrap();
        assert!(waited >= Duration::from_secs(4) && waited < Duration::from_secs(6), "the words stay up for four seconds before anything is planned: {waited:?}");
        // The app hands every heard request to the flow with these constants and its one slot.
        let source: String = include_str!("wake.rs").split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(source.contains("heard_flow(&host, &wake.request, code, &HEARD, HEARD_PAUSE, HEARD_TICK)"));
    }

    #[test]
    fn wake_heard_code_task_only_becomes_a_draft_after_the_pause() {
        // Corrected in round 9: the draft opens Code, which comes forward, so the person is asked in the
        // approval queue first ("ask") and Code opens only on their Allow.
        let host = Fake { answer: Some(true), ..Fake::new() };
        assert_eq!(flow(&host, true, &HeardSlot::new(), Duration::ZERO, || {}), HeardEnd::Drafted);
        assert_eq!(host.names(), vec!["pause-code", "ask", "draft"], "never planned, never run: the person starts it");
        assert!(host.at("ask").unwrap() - host.at("pause-code").unwrap() >= PAUSE);
    }

    #[test]
    fn wake_heard_stop_in_the_pause_means_nothing_runs_or_leaves() {
        for code in [false, true] {
            let slot = HeardSlot::new();
            let host = Fake::new();
            let end = flow(&host, code, &slot, Duration::from_millis(30), || assert!(slot.stop(), "a request was waiting"));
            assert_eq!(end, HeardEnd::Stopped);
            let names = host.names();
            assert_eq!(names.last(), Some(&"stopped"));
            for never in ["plan", "run", "draft", "ask", "show"] {
                assert!(!names.contains(&never), "{never} after Stop (code: {code}): {names:?}");
            }
            assert!(!slot.stop() && !slot.busy(), "nothing is waiting any more");
        }
    }

    /// Obvious mode and a heard request (L13): the request's parts are read
    /// where the plan is made, which `heard_flow` reaches only after the
    /// pause, so an obvious part gets the same pause and Stop as anything
    /// else, and nothing reads or runs it before.
    #[test]
    fn wake_heard_obvious_parts_are_read_only_after_the_pause() {
        let wake: String = include_str!("wake.rs").split("mod tests").next().unwrap_or_default().to_string();
        // Two places read the parts: the heard plan, and the person's own request.
        assert_eq!(wake.matches("obvious::read_parts(").count(), 2);
        let heard_plan = wake.split("async fn plan(&self, request: &str) -> Result<HeardPlan, String> {").nth(1).expect("AppHeard::plan");
        assert!(heard_plan.split("fn show(&self").next().unwrap_or_default().contains("obvious::read_parts(&self.app, request)"));
        let person = wake.split("fn run(app: &AppHandle, wake: Wake, dictated: Dictated) {").nth(1).expect("the person's own run");
        assert!(person.contains("obvious::read_parts(&app, &wake.request)"));
        // What the listener heard enters through `hand_heard`, which reads no parts and starts nothing but the flow.
        let hand_heard = wake.split("pub fn hand_heard(").nth(1).and_then(|rest| rest.split("\n}\n").next()).expect("hand_heard");
        assert!(!hand_heard.contains("obvious") && !hand_heard.contains("quick_plan") && hand_heard.contains("heard_flow(&host, &wake.request, code, &HEARD, HEARD_PAUSE, HEARD_TICK)"));
        // The flow itself: an obvious request stopped in its pause was never planned and never ran.
        let slot = HeardSlot::new();
        let host = Fake::new();
        let end = tauri::async_runtime::block_on(async {
            let stop = async {
                tokio::time::sleep(Duration::from_millis(30)).await;
                assert!(slot.stop(), "the request was waiting in its pause");
            };
            let both = async { tokio::join!(heard_flow(&host, "play some Christmas music", false, &slot, PAUSE, TICK), stop).0 };
            tokio::time::timeout(Duration::from_secs(10), both).await.expect("the heard flow ends")
        });
        assert_eq!(end, HeardEnd::Stopped);
        assert_eq!(host.names(), vec!["pause", "stopped"], "shown with Stop, and nothing else");
        // Left alone, it is planned only when the pause is over.
        let host = Fake::new();
        let started = Instant::now();
        let end = tauri::async_runtime::block_on(async {
            tokio::time::timeout(Duration::from_secs(10), heard_flow(&host, "play some Christmas music", false, &HeardSlot::new(), PAUSE, TICK)).await.expect("the heard flow ends")
        });
        assert_eq!(end, HeardEnd::Ran);
        assert!(host.at("plan").expect("planned").duration_since(started) >= PAUSE, "nothing before the pause ends");
    }

    /// A heard request in parts is one request to the flow: its card counts
    /// every part's steps, its id is the first part's, and it is empty only
    /// when no part can do anything.
    #[test]
    fn wake_heard_request_in_parts_is_one_plan_to_the_flow() {
        use flowship_core::obvious::{Control, Quick};
        let music = json!({ "id": "q1", "request": "pause the music", "steps": [{ "title": "Pause the music" }] });
        let rest = json!({ "id": "p2", "request": "tidy my Downloads folder", "steps": [{ "title": "List files in Downloads" }, { "title": "Make a folder" }] });
        let plan = heard_plan_of(vec![(music.clone(), Some(vec![Quick::Control(Control::Pause)])), (rest, None)]);
        assert_eq!((plan.id.as_str(), plan.empty, plan.legs.len()), ("q1", false, 2));
        assert_eq!(plan.legs.iter().map(|leg| (leg.id.as_str(), leg.quicks.is_some(), leg.empty)).collect::<Vec<_>>(), vec![("q1", true, false), ("p2", false, false)]);
        assert_eq!(plan.view["steps"].as_array().map(Vec::len), Some(3));
        let card = held_request("Flow", Held::Confirm, "pause the music and then tidy my Downloads folder", Some(&plan), "heard-q1");
        assert_eq!(
            card.detail,
            "Flow heard: \u{201c}pause the music and then tidy my Downloads folder\u{201d}. It would take 3 steps, starting with \u{201c}Pause the music\u{201d}. You chose to see what Flow hears before it runs."
        );
        assert!(card.scope.origin.heard() && !card.offers_allow_all(), "Allow and Deny only, as for every heard request");
        // The rest cannot be done: the part that can still runs, and the request is not empty.
        let cannot = json!({ "id": "p3", "steps": [] });
        let plan = heard_plan_of(vec![(music, Some(vec![Quick::Control(Control::Pause)])), (cannot.clone(), None)]);
        assert!(!plan.empty && plan.legs[1].empty);
        // Nothing can be done at all.
        assert!(heard_plan_of(vec![(cannot, None)]).empty);
    }

    #[test]
    fn wake_heard_escape_in_the_pause_means_nothing_runs_or_leaves() {
        let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        for code in [false, true] {
            let host = Fake::new();
            let acting = Mutex::new(None);
            // Esc, as the key listener routes it: the Agent route, which stops what was heard.
            let end = flow(&host, code, &HEARD, Duration::from_millis(30), || {
                *acting.lock().unwrap() = Some((crate::escape::acting(), crate::escape::route_for(false, crate::escape::acting(), false)));
                crate::escape::stop_agent_and_speech();
            });
            assert_eq!(*acting.lock().unwrap(), Some((true, crate::escape::Route::StopAgent)), "Esc belongs to the pause");
            assert_eq!(end, HeardEnd::Stopped, "code: {code}");
            let names = host.names();
            for never in ["plan", "run", "draft", "ask", "show"] {
                assert!(!names.contains(&never), "{never} after Esc (code: {code}): {names:?}");
            }
        }
        // The bubble's Stop button calls the same function.
        let host = Fake::new();
        assert_eq!(flow(&host, false, &HEARD, Duration::from_millis(30), || assert!(cancel_heard())), HeardEnd::Stopped);
        assert!(!host.names().contains(&"plan"));
        assert!(!heard_busy() && !cancel_heard(), "the slot is free again");
    }

    /// The second finding of the third review: a second "Hey Flow" during the
    /// first one's pause, plan or run is dropped. It is never shown as its
    /// own request, never planned, never run, and never queued; the first
    /// one's Stop button stays, and one plain line says what happened.
    #[test]
    fn wake_heard_second_request_is_dropped_not_queued() {
        for phase in [Phase::Pause, Phase::Planning, Phase::Running] {
            let slot = HeardSlot::new();
            let first = Fake { plan_takes: Duration::from_millis(150), run_takes: Duration::from_millis(250), ..Fake::new() };
            let second = Fake::new();
            let (end_first, end_second, seen) = tauri::async_runtime::block_on(async {
                let later = async {
                    let started = Instant::now();
                    while slot.phase() != Some(phase) && started.elapsed() < Duration::from_secs(5) {
                        tokio::time::sleep(Duration::from_millis(2)).await;
                    }
                    let seen = slot.phase();
                    (heard_flow(&second, "delete everything in Documents", false, &slot, PAUSE, TICK).await, seen)
                };
                let both = async { tokio::join!(heard_flow(&first, REQUEST, false, &slot, PAUSE, TICK), later) };
                let (a, (b, seen)) = tokio::time::timeout(Duration::from_secs(10), both).await.expect("both flows end");
                (a, b, seen)
            });
            assert_eq!(seen, Some(phase), "the second request came while the first was in this phase");
            assert_eq!(end_second, HeardEnd::Busy, "{phase:?}");
            assert_eq!(second.names(), vec!["busy"], "{phase:?}: not shown as a request, not planned, not run");
            assert_eq!(end_first, HeardEnd::Ran, "{phase:?}: the first one goes on as if nothing came");
            assert_eq!(first.names().iter().filter(|n| **n == "run").count(), 1);
            // While the bubble carries the first one's Stop, the line is added to it; during the run it stands alone.
            let shown = second.busy_shown.lock().unwrap()[0].clone();
            match phase {
                Phase::Pause => assert_eq!(shown, Some(pause_line("Flow", REQUEST, false))),
                Phase::Planning => assert_eq!(shown, Some(planning_line("Flow"))),
                Phase::Running | Phase::Asking => assert_eq!(shown, None),
            }
            // Nothing was queued: the slot is free, and nothing more happens.
            assert!(!slot.busy());
            std::thread::sleep(Duration::from_millis(30));
            assert_eq!(second.names(), vec!["busy"], "{phase:?}: never run later");
        }
        assert_eq!(
            busy_bubble("Flow", Some("Flow heard: \u{201c}open Safari\u{201d}. It starts in a few seconds.")),
            ("Flow heard: \u{201c}open Safari\u{201d}. It starts in a few seconds. Flow is busy with another request, so it did not take this one.".to_string(), true),
            "the first request's words and Stop stay"
        );
        assert_eq!(busy_bubble("Flow", None), ("Flow is busy with another request, so it did not take this one.".to_string(), false));
    }

    /// While a run of the person's own is going, what Flow hears is dropped:
    /// not shown as a request, not planned, never run beside it.
    #[test]
    fn wake_heard_is_dropped_while_the_persons_own_run_is_going() {
        let host = Fake::new();
        host.working.store(true, Ordering::SeqCst);
        let slot = HeardSlot::new();
        assert_eq!(flow(&host, false, &slot, Duration::ZERO, || {}), HeardEnd::Busy);
        assert_eq!(host.names(), vec!["busy"]);
        assert_eq!(host.busy_shown.lock().unwrap()[0], None, "the plain line, alone");
        assert!(!slot.busy());
        // The person starts their own run while the heard one is planned: theirs goes on alone.
        let host = Fake { plan_takes: Duration::from_millis(120), ..Fake::new() };
        let end = flow_at(&host, &HeardSlot::new(), Phase::Planning, || host.working.store(true, Ordering::SeqCst));
        assert_eq!(end, HeardEnd::Busy);
        let names = host.names();
        assert!(!names.contains(&"run") && !names.contains(&"ask") && !names.contains(&"show"), "{names:?}");
        assert_eq!(names.last(), Some(&"busy"));
    }

    /// Stop and Esc act on the heard request whatever it is doing: while the
    /// plan is made the planner call is dropped, and during the run the run is stopped.
    #[test]
    fn wake_heard_stop_works_while_planning_and_while_running() {
        // While the plan is made: the plan never arrives, nothing runs.
        let slot = HeardSlot::new();
        let host = Fake { plan_takes: Duration::from_millis(400), ..Fake::new() };
        let end = flow_at(&host, &slot, Phase::Planning, || assert!(slot.stop()));
        assert_eq!(end, HeardEnd::Stopped);
        let names = host.names();
        assert!(names.contains(&"plan") && !names.contains(&"planned") && !names.contains(&"run"), "the planner call was dropped: {names:?}");
        assert_eq!(names.last(), Some(&"stopped"));
        // During the run: the run is stopped, and the slot stays taken until the run has ended.
        let slot = HeardSlot::new();
        let host = Fake { run_takes: Duration::from_secs(5), ..Fake::new() };
        let end = flow_at(&host, &slot, Phase::Running, || assert!(slot.stop()));
        assert_eq!(end, HeardEnd::Stopped);
        let names = host.names();
        assert_eq!(names[names.len() - 2..], ["stop-run", "ran"], "{names:?}");
        assert!(host.at("ran").unwrap() - host.at("run").unwrap() < Duration::from_secs(2), "the run ended at Stop, not after its five seconds");
        assert!(!slot.busy());
    }

    /// Esc is the heard request's from the start of its pause to the end of
    /// its run, and the end of a pause never turns Esc off for an Agent run
    /// that is still going (the first half of the third review's second finding).
    #[test]
    fn wake_heard_escape_stays_on_until_the_run_ends_and_for_other_runs() {
        let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        assert!(!heard_busy());
        let host = Fake { plan_takes: Duration::from_millis(80), run_takes: Duration::from_millis(120), ..Fake::new() };
        let seen = Mutex::new(Vec::new());
        let end = tauri::async_runtime::block_on(async {
            let watch = async {
                for _ in 0..60 {
                    seen.lock().unwrap().push((HEARD.phase(), heard_busy() && crate::escape::acting()));
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            };
            let both = async { tokio::join!(heard_flow(&host, REQUEST, false, &HEARD, PAUSE, TICK), watch).0 };
            tokio::time::timeout(Duration::from_secs(10), both).await.expect("the heard flow ends")
        });
        assert_eq!(end, HeardEnd::Ran);
        let seen = seen.lock().unwrap().clone();
        for phase in [Phase::Pause, Phase::Planning, Phase::Running] {
            let during: Vec<bool> = seen.iter().filter(|(p, _)| *p == Some(phase)).map(|(_, acting)| *acting).collect();
            assert!(!during.is_empty() && during.iter().all(|a| *a), "Esc is captured during {phase:?}: {during:?}");
        }
        assert!(!heard_busy(), "free when the run has ended");
        // An Agent run on screen keeps Esc through a heard request's whole life.
        crate::escape::set_agent(true);
        let host = Fake::new();
        let end = flow(&host, false, &HEARD, Duration::from_millis(30), || assert!(cancel_heard()));
        assert_eq!(end, HeardEnd::Stopped);
        assert!(crate::escape::agent_flag() && crate::escape::acting(), "the Agent run still has Esc after the heard request ended");
        let end = flow(&Fake::new(), false, &HEARD, Duration::ZERO, || {});
        assert_eq!(end, HeardEnd::Ran);
        assert!(crate::escape::agent_flag() && crate::escape::acting(), "and after one that ran");
        crate::escape::set_agent(false);
        assert!(!crate::escape::agent_flag() && !heard_busy());
        // The flow itself never switches the Agent flag.
        let flow_source = include_str!("wake.rs").split("mod tests").next().unwrap_or_default().to_string();
        assert!(!flow_source.contains("set_agent("), "a heard request counts in escape::acting on its own");
    }

    /// A dictation takes the bubble and Esc: a heard request that has not
    /// run yet is dropped, so it can never run with nothing to stop it.
    #[test]
    fn wake_heard_is_dropped_when_a_dictation_starts_before_it_runs() {
        // In the pause.
        let host = Fake::new();
        let end = flow(&host, false, &HeardSlot::new(), Duration::from_millis(30), || host.dictating.store(true, Ordering::SeqCst));
        assert_eq!(end, HeardEnd::Dictating);
        assert_eq!(host.names(), vec!["pause"], "nothing planned, nothing run, and nothing shown over the dictation");
        // While the plan is made.
        let host = Fake { plan_takes: Duration::from_millis(300), ..Fake::new() };
        let end = flow_at(&host, &HeardSlot::new(), Phase::Planning, || host.dictating.store(true, Ordering::SeqCst));
        assert_eq!(end, HeardEnd::Dictating);
        assert!(!host.names().contains(&"run") && !host.names().contains(&"planned"));
        // Already recording when it was heard: not even shown.
        let host = Fake::new();
        host.dictating.store(true, Ordering::SeqCst);
        let slot = HeardSlot::new();
        assert_eq!(flow(&host, true, &slot, Duration::ZERO, || {}), HeardEnd::Dictating);
        assert!(host.names().is_empty() && !slot.busy());
    }

    #[test]
    fn wake_heard_while_the_screen_locks_is_dropped() {
        // Locked before the pause ends: dropped, nothing planned or drafted, one line for later.
        for code in [false, true] {
            let host = Fake::new();
            let end = flow(&host, code, &HeardSlot::new(), Duration::from_millis(30), || host.present.store(false, Ordering::SeqCst));
            assert_eq!(end, HeardEnd::Away, "code: {code}");
            let names = host.names();
            assert_eq!(names.iter().filter(|n| **n == "away").count(), 1, "one line for when the person is back");
            for never in ["plan", "run", "draft", "ask", "show"] {
                assert!(!names.contains(&never), "{never} while away: {names:?}");
            }
        }
        // Locked while the plan was made: the plan never runs.
        let host = Fake { leave_while_planning: true, plan_takes: Duration::from_millis(60), ..Fake::new() };
        assert_eq!(flow(&host, false, &HeardSlot::new(), Duration::ZERO, || {}), HeardEnd::Away);
        let names = host.names();
        assert!(names.contains(&"plan") && !names.contains(&"run") && !names.contains(&"ask") && !names.contains(&"show"), "{names:?}");
        assert_eq!(names.last(), Some(&"away"));
        // Locked as the plan arrived.
        let host = Fake { leave_while_planning: true, ..Fake::new() };
        assert_eq!(flow(&host, false, &HeardSlot::new(), Duration::ZERO, || {}), HeardEnd::Away);
        assert!(!host.names().contains(&"run"));
        // Already locked when it was heard: not even shown.
        let host = Fake::new();
        host.present.store(false, Ordering::SeqCst);
        assert_eq!(flow(&host, false, &HeardSlot::new(), Duration::ZERO, || {}), HeardEnd::Away);
        assert_eq!(host.names(), vec!["away"]);
        // Locked in the middle of the run: the run is stopped, with the same one line.
        let host = Fake { run_takes: Duration::from_secs(5), ..Fake::new() };
        let end = flow_at(&host, &HeardSlot::new(), Phase::Running, || host.present.store(false, Ordering::SeqCst));
        assert_eq!(end, HeardEnd::Away);
        let names = host.names();
        assert_eq!(names[names.len() - 3..], ["stop-run", "away", "ran"], "{names:?}");
    }

    /// One "while you were away" line waits at a time, and it is shown only when the person is back.
    #[test]
    fn wake_heard_away_note_waits_once() {
        let note = AwayNote::new();
        assert!(note.claim(), "the first dropped request leaves a line");
        assert!(!note.claim() && !note.claim(), "more requests dropped meanwhile add none");
        let back = AtomicBool::new(false);
        let came = tauri::async_runtime::block_on(async {
            let returns = async {
                tokio::time::sleep(Duration::from_millis(40)).await;
                back.store(true, Ordering::SeqCst);
            };
            let waits = note.wait(|| back.load(Ordering::SeqCst), Duration::from_secs(5), Duration::from_millis(5));
            tokio::time::timeout(Duration::from_secs(10), async { tokio::join!(waits, returns).0 }).await.expect("the wait ends")
        });
        assert!(came, "shown once the person is back");
        assert!(note.claim(), "after it was shown, the next dropped request leaves a line again");
        // Never back within the limit: nothing is shown, and the note is free again.
        let came = tauri::async_runtime::block_on(async {
            tokio::time::timeout(Duration::from_secs(10), note.wait(|| false, Duration::from_millis(30), Duration::from_millis(5))).await.expect("the wait ends")
        });
        assert!(!came && note.claim());
    }

    #[test]
    fn wake_heard_lines_are_plain() {
        assert_eq!(pause_line("Flow", "open Safari", false), "Flow heard: \u{201c}open Safari\u{201d}. It starts in a few seconds.");
        assert_eq!(pause_line("Flow", "fix the test", true), "Flow heard: \u{201c}fix the test\u{201d}. It goes to Code in a few seconds.");
        assert_eq!(planning_line("Flow"), "Flow is working out the steps.");
        assert_eq!(busy_line("Flow"), "Flow is busy with another request, so it did not take this one.");
        assert_eq!(away_line("Flow"), "While you were away, Flow heard a request and did not run it.");
        for line in [pause_line("Flow", "x", false), planning_line("Flow"), busy_line("Flow"), away_line("Flow")] {
            assert!(!line.contains('\u{2014}'));
        }
    }

    #[test]
    fn wake_heard_code_request_is_marked_heard() {
        // The Code screen starts a session only for a request the user typed or keyed; a heard one is only offered.
        let heard = code_wake("fix the failing test", Origin::Heard);
        assert_eq!(heard["target"], "code");
        assert_eq!(heard["request"], "fix the failing test");
        assert_eq!(heard["heard"], true, "a request the listener heard is marked heard: {heard}");
        assert_eq!(code_wake("fix the failing test", Origin::Person)["heard"], false, "a typed or keyed request is not");
    }

    /// The listener's requests enter in one place, as heard, and nothing else is.
    #[test]
    fn wake_heard_enters_in_one_place_with_its_origin() {
        // (Obvious mode's part of this is checked below and in `wake_heard_obvious_parts_are_read_only_after_the_pause`.)
        let wake: String =
            include_str!("wake.rs").split("mod tests").next().unwrap_or_default().lines().filter(|l| !l.trim_start().starts_with("//")).flat_map(str::split_whitespace).collect::<Vec<_>>().join(" ");
        assert_eq!(wake.matches("Origin::Heard").count(), 4, "the heard plan, the heard Code draft, and the two kinds of parts Obvious mode cuts a heard request into, all inside AppHeard");
        assert!(wake.contains("crate::agent::quick_plan(&self.app, &text, &quicks, Origin::Heard)"), "an obvious part of a heard request is a heard plan");
        assert!(wake.contains("crate::agent::plan_request(&self.app, text, None, Origin::Heard)"), "and so is the rest of it");
        assert!(wake.contains("obvious::run_leg(&self.app, &leg.id, None,"), "no mode from the words for a part either");
        assert!(wake.contains("plan_request(&self.app, request.to_string(), None, Origin::Heard)"));
        assert!(wake.contains("open_code(&self.app, request.to_string(), Origin::Heard)"));
        assert!(wake.contains("crate::agent::run_plan(&self.app, &plan.id, None)"), "no mode from the words");
        let listen: String = include_str!("listen.rs").split("mod tests").next().unwrap_or_default().to_string();
        assert!(
            listen.contains("crate::wake::hand_heard(app, request, code)") && !listen.contains("hand_request(") && !listen.contains("hand_to_flow("),
            "what the listener hears goes to hand_heard only"
        );
        // A dictation's own wake word and the chords are the person's own action.
        let dictation = include_str!("dictation.rs");
        assert!(!dictation.contains("hand_heard("));
    }
}
