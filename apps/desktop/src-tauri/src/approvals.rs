//! The approval queue's app side (idea 4). Owner: builder-ghost.
//!
//! Contract (docs/flow-upgrade/contracts.md): `ask` shows one request in the
//! queue at the right edge of the screen, without taking focus from the app
//! the user is in, and resolves when the user answers or the wait runs out.
//! Every part of Flow that needs the user's OK calls it: task steps, actions
//! from Flow MCP clients, starting Buddies, and sending personal data to a
//! cloud model.
//!
//! The rules live in `flowship_core::approvals::Queue`; this module keeps the
//! askers' waiters, and the window: a non-activating panel (`#/approvals`)
//! that never becomes key, sized to its cards, at the top right of the main
//! display under the menu bar. It shows while something waits and hides when
//! nothing does. Nothing here brings a FlowShip window forward
//! (`scripts/check-no-focus-steal.mjs`).
//!
//! Keyboard answers (`flowship_core::answer_keys`): the front request, the
//! top card, is answered by Tab (Allow) and Esc (Deny) once its card has
//! been on screen for the guard, unless Settings turns this off. The key tap
//! takes the key from the app in front without activating FlowShip or the
//! panel, which stays non-activating. A payment or an install stays a click
//! to allow (`Request::click_only`); Esc still denies it.

use crate::agent::Rect;
use flowship_core::answer_keys::{Front, FrontTracker, Keyboard};
use flowship_core::approvals::{Choice, Outcome, Queue, Request, Scope, Source};
use flowship_core::listen::Origin;
use serde::Serialize;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Duration;
use tauri::{AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use tokio::sync::oneshot;

/// How long a request waits for an answer before it counts as a denial.
#[allow(dead_code)]
pub const DEFAULT_WAIT: Duration = Duration::from_secs(120);
/// A step of Flow's own task waits longer: the user may be busy for a moment.
pub const TASK_WAIT: Duration = Duration::from_secs(300);

pub const LABEL: &str = "approval-queue";
/// The queue's width, and its gap from the screen's right edge, in points.
pub const WIDTH: f64 = 360.0;
pub const MARGIN: f64 = 12.0;
/// The menu bar's height on a display without a notch.
const MENU_BAR: f64 = 25.0;
/// A card's height before the page reports its exact size.
const CARD_GUESS: f64 = 150.0;
/// At most this many cards show at once; the page says how many more wait.
pub const VISIBLE_CARDS: usize = 4;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// One request as the queue page shows it ('approvals' event, `ApprovalCard`
/// in bridge/areas/ghost.ts).
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Card {
    pub id: String,
    /// "agent", "mcp", "buddies", "disclosure".
    pub source: &'static str,
    /// The MCP client's name, for "mcp".
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client: Option<String>,
    pub title: String,
    pub detail: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app: Option<String>,
    pub scope: String,
    /// The always-on listener heard this request: it did not come from the
    /// person's keyboard, and the card says so before its buttons.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub heard: bool,
    /// "allow", "deny", "allowAll", in the order offered.
    pub choices: Vec<&'static str>,
    /// When the wait runs out, in milliseconds since 1970.
    pub expires_at: u64,
    /// On the front card while keyboard answers are on: "tab" (Tab allows,
    /// Esc denies) or "click" (allowing takes a click, Esc denies).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keys: Option<&'static str>,
}

fn card(request: &Request, expires_at: u64) -> Card {
    Card {
        id: request.id.clone(),
        source: request.source.id(),
        client: match &request.source {
            Source::Mcp(name) => Some(name.clone()),
            _ => None,
        },
        title: request.title.clone(),
        detail: request.detail.clone(),
        app: request.app.clone(),
        scope: request.scope.name.clone(),
        heard: request.scope.origin.heard(),
        choices: request.choices.iter().map(|c| c.id()).collect(),
        expires_at,
        keys: None,
    }
}

/// Where the queue shows: the window in the app, a recorder in tests.
pub trait Shell: Send + Sync + 'static {
    /// What waits changed; an empty list hides the queue.
    fn changed(&self, cards: &[Card]);
    /// Tab and Esc answer the front request (Settings, on by default).
    fn answer_keys(&self) -> bool {
        true
    }
    /// The front request the key tap may answer now, or None.
    fn front(&self, _front: Option<Front>) {}
    /// The person answered a request (`title`), by a click or a key.
    fn answered(&self, _title: &str, _allowed: bool) {}
}

/// How a request ended for one asker, and whether the user gave that answer.
/// Only `by_user` answers may be saved or acted on as the user's choice; a
/// withdrawn, replaced or pushed-out request is a "no" that nobody said.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Answer {
    pub outcome: Outcome,
    pub by_user: bool,
}

impl Answer {
    const NOBODY: Answer = Answer { outcome: Outcome::Denied, by_user: false };
}

/// One asker waiting on a request.
struct Waiter {
    token: u64,
    tx: oneshot::Sender<Answer>,
}

struct Waiting {
    askers: Vec<Waiter>,
    expires: u64,
}

#[derive(Default)]
struct Inner {
    queue: Queue,
    waiters: HashMap<String, Waiting>,
    next_token: u64,
    /// The front request for Tab and Esc, and whether its card was seen.
    front: FrontTracker,
}

impl Inner {
    /// Sends `answer` to every asker of `id`.
    fn settle(&mut self, id: &str, answer: Answer) {
        if let Some(waiting) = self.waiters.remove(id) {
            for w in waiting.askers {
                let _ = w.tx.send(answer);
            }
        }
    }
}

/// The queue with its askers.
pub struct Approvals {
    inner: Mutex<Inner>,
    shell: Arc<dyn Shell>,
}

/// Takes an asker off its request when it stops waiting early (answered
/// elsewhere, cancelled, stopped); the request leaves the queue with its last asker.
struct Pending<'a> {
    approvals: &'a Approvals,
    id: String,
    token: u64,
    settled: bool,
}

impl Drop for Pending<'_> {
    fn drop(&mut self) {
        if !self.settled {
            self.approvals.leave(&self.id, self.token);
        }
    }
}

impl Approvals {
    pub fn new(shell: Arc<dyn Shell>) -> Approvals {
        Approvals { inner: Mutex::default(), shell }
    }

    /// Asks and waits (the contract): `TimedOut` when nobody answers within
    /// `wait`; a withdrawn request is `Denied`.
    pub async fn ask(&self, request: Request, wait: Duration) -> Outcome {
        self.ask_answer(request, wait).await.outcome
    }

    /// The request is allowed already (Allow All for its scope), so asking
    /// would not show it. Never for a heard request: its scope keeps no answer.
    pub fn allowed_at_once(&self, request: &Request) -> bool {
        request.offers_allow_all() && lock(&self.inner).queue.scope_allowed(&request.scope, now_ms())
    }

    /// Asks and waits, and says whether the user gave the answer. A request
    /// with the id of one that waits joins it: one card, one answer for both.
    pub async fn ask_answer(&self, request: Request, wait: Duration) -> Answer {
        // Nobody can be asked over an app that holds this Mac in a controlled session: a "no" nobody said.
        if !crate::restricted::may_show() {
            return Answer::NOBODY;
        }
        let id = request.id.clone();
        let (rx, token) = {
            let mut inner = lock(&self.inner);
            let joining = inner.queue.get(&id).is_some() && inner.waiters.contains_key(&id);
            if !joining {
                let pushed = inner.queue.push(request, now_ms());
                for dropped in pushed.dropped {
                    inner.settle(&dropped, Answer::NOBODY);
                }
                if let Some(outcome) = pushed.outcome {
                    log::info!("approvals: allowed at once (Allow All for its scope)");
                    return Answer { outcome, by_user: true };
                }
            }
            let (tx, rx) = oneshot::channel();
            inner.next_token += 1;
            let token = inner.next_token;
            let expires = now_ms().saturating_add(wait.as_millis() as u64);
            let waiting = inner.waiters.entry(id.clone()).or_insert(Waiting { askers: Vec::new(), expires });
            waiting.expires = waiting.expires.max(expires);
            waiting.askers.push(Waiter { token, tx });
            (rx, token)
        };
        self.refresh();
        let mut pending = Pending { approvals: self, id: id.clone(), token, settled: false };
        let answer = tokio::select! {
            answer = rx => answer.unwrap_or(Answer::NOBODY),
            () = tokio::time::sleep(wait) => self.expire(&id, token),
        };
        pending.settled = true;
        answer
    }

    /// One asker's wait ran out: it gets `TimedOut`; the card goes with its last asker.
    fn expire(&self, id: &str, token: u64) -> Answer {
        if self.leave(id, token) {
            log::info!("approvals: nobody answered in time");
        }
        Answer { outcome: Outcome::TimedOut, by_user: false }
    }

    /// Takes one asker off a request; true when that took the request out of the queue.
    fn leave(&self, id: &str, token: u64) -> bool {
        let gone = {
            let mut inner = lock(&self.inner);
            let last = match inner.waiters.get_mut(id) {
                Some(waiting) => {
                    waiting.askers.retain(|w| w.token != token);
                    waiting.askers.is_empty()
                }
                None => false,
            };
            if last {
                inner.waiters.remove(id);
                inner.queue.withdraw(id)
            } else {
                false
            }
        };
        if gone {
            self.refresh();
        }
        gone
    }

    /// The user's answer from the queue. Returns how many requests it settled.
    pub fn answer(&self, id: &str, choice: Choice) -> Result<usize, String> {
        if choice == Choice::AllowAlways {
            let mut always = lock(&ALWAYS);
            always.retain(|known| known != id);
            always.push(id.to_string());
            let extra = always.len().saturating_sub(32);
            always.drain(..extra);
        }
        let title = lock(&self.inner).queue.get(id).map(|r| r.title.clone());
        let settled = {
            let mut inner = lock(&self.inner);
            let settled = inner.queue.answer(id, choice, now_ms());
            for (id, outcome) in &settled {
                inner.settle(id, Answer { outcome: *outcome, by_user: true });
            }
            settled
        };
        if settled.is_empty() {
            return Err("That request is no longer waiting.".into());
        }
        log::info!("approvals: answered {} ({} settled)", choice.id(), settled.len());
        self.refresh();
        self.shell.answered(title.as_deref().unwrap_or_default(), choice != Choice::Deny);
        Ok(settled.len())
    }

    /// Tab (`allow`) or Esc answered the request the key tap knew as
    /// `ticket`. Refused when that request is no longer the front one, when
    /// keyboard answers were turned off, and for Tab on a request that must
    /// stay a click (the tap never sends that; this holds the line anyway).
    pub fn answer_key(&self, ticket: u64, allow: bool) -> Result<usize, String> {
        if !self.shell.answer_keys() {
            return Err("Keyboard answers are off.".into());
        }
        let (id, front) = {
            let inner = lock(&self.inner);
            let (id, front) = inner.front.id_for(ticket).ok_or("That request is no longer the one on top.")?;
            (id.to_string(), front)
        };
        if allow && front.keyboard == Keyboard::ClickOnly {
            return Err("This request needs a click to allow.".into());
        }
        log::info!("approvals: {} from the keyboard", if allow { "Tab" } else { "Esc" });
        self.answer(&id, if allow { Choice::Allow } else { Choice::Deny })
    }

    /// The queue page drew `id` as its top card: its guard starts now.
    pub fn seen(&self, id: &str) {
        let front = {
            let mut inner = lock(&self.inner);
            if !self.shell.answer_keys() {
                return;
            }
            inner.front.seen(id, crate::platform::clock_ms())
        };
        self.shell.front(front);
    }

    /// Takes a request out without an answer; its askers get a "no" nobody said.
    pub fn withdraw(&self, id: &str) {
        let changed = {
            let mut inner = lock(&self.inner);
            inner.settle(id, Answer::NOBODY);
            inner.queue.withdraw(id)
        };
        if changed {
            self.refresh();
        }
    }

    /// A task or client is done: its Allow All ends and nothing of it waits.
    pub fn forget_scope(&self, scope: &str) {
        self.forget_scopes(|s| s == scope);
    }

    /// Every scope `matches` accepts: its Allow All ends and nothing of it waits.
    pub fn forget_scopes(&self, matches: impl Fn(&str) -> bool) {
        let gone = {
            let mut inner = lock(&self.inner);
            let scopes: Vec<String> = inner.queue.allowed_scopes().into_iter().chain(inner.queue.waiting().iter().map(|r| r.scope.name.clone())).filter(|s| matches(s)).collect();
            let mut gone = Vec::new();
            for scope in scopes {
                gone.extend(inner.queue.forget_scope(&scope));
            }
            for id in &gone {
                inner.settle(id, Answer::NOBODY);
            }
            gone
        };
        if !gone.is_empty() {
            self.refresh();
        }
    }

    /// Esc or Stop: every Allow All ends.
    pub fn forget_all_scopes(&self) {
        lock(&self.inner).queue.forget_all_scopes();
    }

    /// Something waits for the user's answer.
    pub fn is_waiting(&self) -> bool {
        !lock(&self.inner).queue.waiting().is_empty()
    }

    pub fn cards(&self) -> Vec<Card> {
        let keys = self.shell.answer_keys();
        let inner = lock(&self.inner);
        let mut cards: Vec<Card> = inner.queue.waiting().iter().map(|r| card(r, inner.waiters.get(&r.id).map(|w| w.expires).unwrap_or(0))).collect();
        // Only the front card answers to the keyboard, and says how.
        if keys && let (Some(first), Some(request)) = (cards.first_mut(), inner.queue.waiting().first()) {
            first.keys = Some(Keyboard::of(request).id());
        }
        cards
    }

    /// The cards to the page and the front request to the key tap.
    pub(crate) fn refresh(&self) {
        let cards = self.cards();
        let keys = self.shell.answer_keys();
        let front = {
            let mut inner = lock(&self.inner);
            let first = inner.queue.waiting().first().filter(|_| keys).map(|r| (r.id.clone(), Keyboard::of(r)));
            inner.front.update(first.as_ref().map(|(id, k)| (id.as_str(), *k)))
        };
        self.shell.front(front);
        self.shell.changed(&cards);
    }
}

/* ------------------------------------------------------- the requests */

/// An action of a screen task that waits for the user's OK. `origin` is the
/// task's: a heard task's question is in a heard scope, so it offers Allow
/// and Deny only and no standing answer touches it (the queue's rule).
pub fn task_request(plan_id: &str, origin: Origin, request_id: &str, title: &str, reason: &str, app: Option<String>, allow_all: bool) -> Request {
    Request {
        id: request_id.to_string(),
        source: Source::Agent,
        title: title.to_string(),
        detail: reason.to_string(),
        app: app.filter(|a| !a.is_empty()),
        scope: Scope::of(origin, format!("task:{plan_id}")),
        choices: Request::choices(allow_all),
        // The asker's verdict said it spends money or installs software: only a click allows it.
        click_only: !allow_all && flowship_core::ui_risk::always_asks_reason(reason),
    }
}

/// A step of a plan that waits in `waiting-approval`. `origin` is the plan's.
pub fn plan_step_request(plan_id: &str, origin: Origin, step: &crate::agent::PlanStep) -> Request {
    let detail = [step.detail.as_deref(), step.reason.as_deref()].into_iter().flatten().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ");
    let always = matches!(step.risk.as_str(), "install" | "spend");
    Request {
        id: plan_step_id(plan_id, &step.id),
        source: Source::Agent,
        title: step.title.clone(),
        detail: if detail.is_empty() { "This step changes something, so Flow checks with you first.".into() } else { detail },
        app: None,
        scope: Scope::of(origin, format!("task:{plan_id}")),
        choices: Request::choices(!always),
        click_only: always,
    }
}

pub fn plan_step_id(plan_id: &str, step_id: &str) -> String {
    format!("{plan_id}:{step_id}")
}

/// The Allow All scope of one MCP client, by the id its handshake gives
/// (not its display name, which any client can choose).
pub fn mcp_scope(client_id: &str) -> String {
    format!("mcp:{client_id}")
}

/// What the queue shows as the asker: the display name, and the client's own
/// id when the name does not plainly say it, so a client cannot pass for another.
pub fn mcp_asker(client_id: &str, client_name: &str) -> String {
    let plain = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
    if client_name.trim().is_empty() {
        client_id.to_string()
    } else if plain(client_name) == plain(client_id) {
        client_name.to_string()
    } else {
        format!("{client_name} ({client_id})")
    }
}

/// An action another agent asked for through Flow MCP.
pub fn mcp_action_request(plan_id: &str, client_id: &str, client_name: &str, title: &str, reason: &str) -> Request {
    Request {
        id: plan_id.to_string(),
        source: Source::Mcp(mcp_asker(client_id, client_name)),
        title: title.to_string(),
        detail: reason.to_string(),
        app: None,
        scope: Scope::person(mcp_scope(client_id)),
        choices: Request::choices(!flowship_core::ui_risk::always_asks_reason(reason)),
        click_only: flowship_core::ui_risk::always_asks_reason(reason),
    }
}

/// Another agent's action would write to a field that holds text Flow did
/// not write (decision L37). `detail` is for the person's card only: it may
/// show what the field holds. Allow and Deny only, so no standing answer
/// (the client's Allow All) covers it and none is kept.
pub fn mcp_field_request(plan_id: &str, client_id: &str, client_name: &str, title: &str, detail: &str) -> Request {
    Request {
        id: plan_id.to_string(),
        source: Source::Mcp(mcp_asker(client_id, client_name)),
        title: title.to_string(),
        detail: detail.to_string(),
        app: None,
        scope: Scope::person(mcp_scope(client_id)),
        choices: Request::choices(false),
        click_only: false,
    }
}

/// A new MCP client asks to use Flow at all. Allowing it lasts (Settings,
/// Other agents), so Allow All adds nothing.
pub fn mcp_client_request(client_id: &str, client_name: &str) -> Request {
    let who = mcp_asker(client_id, client_name);
    Request {
        id: mcp_client_id(client_id),
        source: Source::Mcp(who.clone()),
        title: format!("Let {who} use Flow?"),
        detail: format!("{who} wants to read your screen and use your apps through Flow. You can change this later in Settings, Other agents."),
        app: None,
        scope: Scope::person(format!("mcp-client:{client_id}")),
        choices: Request::choices(false),
        click_only: false,
    }
}

pub fn mcp_client_id(client_id: &str) -> String {
    format!("mcp-client:{client_id}")
}

/* --------------------------------------------- the ask paths (real ones) */

/// A screen task's action that paused: the path `agent/task.rs` takes. Asks
/// in the queue and, through `show`, on the Agent screen; whichever answers
/// first wins, and Stop ends the wait as a "no". A request that Allow All
/// already covers is allowed without showing a question anywhere.
pub async fn task_question(queue: &Approvals, request: Request, agent_screen: oneshot::Receiver<bool>, stop: Arc<AtomicBool>, show: impl FnOnce()) -> bool {
    if queue.allowed_at_once(&request) {
        return true;
    }
    show();
    let asked = queue.ask(request, TASK_WAIT);
    tokio::select! {
        a = agent_screen => a.unwrap_or(false),
        outcome = asked => outcome.allowed(),
        () = async move { while !stop.load(Ordering::SeqCst) { tokio::time::sleep(Duration::from_millis(100)).await; } } => false,
    }
}

/// An MCP client's action that paused: the path `mcp/mod.rs` takes. `Some`
/// only for the user's own answer; anything else leaves the call to its own
/// timeout or cancel.
pub async fn mcp_action(queue: &Approvals, request: Request) -> Option<bool> {
    let answer = queue.ask_answer(request, MCP_WAIT).await;
    answer.by_user.then_some(answer.outcome.allowed())
}

/// A new MCP client asks to use Flow: the path `mcp/mod.rs` takes. `Some`
/// only for the user's own answer, so nothing but the user can save a denial.
/// A second call from the same client joins the card that waits.
pub async fn mcp_client(queue: &Approvals, client_id: &str, client_name: &str) -> Option<bool> {
    let answer = queue.ask_answer(mcp_client_request(client_id, client_name), MCP_WAIT).await;
    (answer.by_user && answer.outcome != Outcome::TimedOut).then_some(answer.outcome.allowed())
}

/// A question only the person may answer, and only for this once: a change
/// an MCP client asked for in the setup interview, a heard run's Buddies.
/// `Allowed` only when the person themselves pressed Allow on this very
/// request. Anything else is a no nobody has to have said: a timeout, a
/// request withdrawn or pushed out, a queue that closed.
pub async fn person_answer(queue: &Approvals, request: Request, wait: Duration) -> Outcome {
    let answer = queue.ask_answer(request, wait).await;
    match (answer.by_user, answer.outcome) {
        (true, outcome) => outcome,
        (false, Outcome::TimedOut) => Outcome::TimedOut,
        (false, _) => Outcome::Denied,
    }
}

/// MCP calls wait 2 minutes at the socket; the queue a little longer, so the
/// call's own timeout answers the other agent first.
pub const MCP_WAIT: Duration = Duration::from_secs(125);

/* ------------------------------------------------------------ the app */

static QUEUE: OnceLock<Approvals> = OnceLock::new();

/// The app's one queue, made on first use.
pub fn queue(app: &AppHandle) -> &'static Approvals {
    QUEUE.get_or_init(|| Approvals::new(Arc::new(TauriShell { app: app.clone() })))
}

/// The queue, once something has used it.
pub fn existing() -> Option<&'static Approvals> {
    QUEUE.get()
}

/// Asks the user and waits for the answer (the contract).
#[allow(dead_code)]
/// `person_answer` on the app's queue.
pub async fn ask_person(app: &AppHandle, request: Request, wait: Duration) -> Outcome {
    person_answer(queue(app), request, wait).await
}

pub async fn ask(app: &AppHandle, request: Request, wait: Duration) -> Outcome {
    queue(app).ask(request, wait).await
}

pub fn withdraw(app: &AppHandle, id: &str) {
    queue(app).withdraw(id);
}

pub fn forget_scope(app: &AppHandle, scope: &str) {
    queue(app).forget_scope(scope);
}

/// Where and how the queue window is made. The window is a panel that
/// never takes focus: not focused, not focusable, accepts the first click.
#[derive(Clone, Debug, PartialEq)]
pub struct WindowSpec {
    pub frame: Rect,
    pub focusable: bool,
    pub focused: bool,
    pub accept_first_mouse: bool,
    pub always_on_top: bool,
    pub skip_taskbar: bool,
    pub decorations: bool,
    pub transparent: bool,
    /// `platform::make_overlay`: a non-activating panel; true takes clicks.
    pub interactive: bool,
}

/// The queue window at the right edge of the main display, under the menu
/// bar (and the notch), `height` points tall but never past the screen.
pub fn queue_window_spec(screen: Rect, notch_height: Option<f64>, height: f64) -> WindowSpec {
    let top = screen.y + notch_height.filter(|h| *h > 0.0).unwrap_or(MENU_BAR) + 8.0;
    let room = (screen.y + screen.height - top - 80.0).max(120.0);
    WindowSpec {
        frame: Rect { x: screen.x + screen.width - WIDTH - MARGIN, y: top, width: WIDTH, height: height.clamp(80.0, room) },
        focusable: false,
        focused: false,
        accept_first_mouse: true,
        always_on_top: true,
        skip_taskbar: true,
        decorations: false,
        transparent: true,
        interactive: true,
    }
}

/// The window options the queue window is built from (`create`).
pub fn queue_window_config(spec: &WindowSpec, title: &str) -> tauri::utils::config::WindowConfig {
    tauri::utils::config::WindowConfig {
        label: LABEL.into(),
        create: false,
        url: WebviewUrl::App("index.html#/approvals".into()),
        title: title.into(),
        x: Some(spec.frame.x),
        y: Some(spec.frame.y),
        width: spec.frame.width,
        height: spec.frame.height,
        transparent: spec.transparent,
        decorations: spec.decorations,
        shadow: false,
        always_on_top: spec.always_on_top,
        visible_on_all_workspaces: true,
        skip_taskbar: spec.skip_taskbar,
        resizable: false,
        maximizable: false,
        minimizable: false,
        focus: spec.focused,
        focusable: spec.focusable,
        accept_first_mouse: spec.accept_first_mouse,
        visible: false,
        background_throttling: Some(crate::ui::OVERLAY_THROTTLING),
        ..Default::default()
    }
}

fn guess_height(cards: usize) -> f64 {
    let shown = cards.min(VISIBLE_CARDS) as f64;
    shown * CARD_GUESS + if cards > VISIBLE_CARDS { 32.0 } else { 0.0 }
}

struct TauriShell {
    app: AppHandle,
}

/// The height the queue page last reported.
static FITTED: Mutex<Option<f64>> = Mutex::new(None);

impl TauriShell {
    fn place(app: &AppHandle, height: f64) -> Option<WebviewWindow> {
        let screen = crate::agent::main_screen(app);
        let notch = crate::platform::main_screen_notch().map(|n| n.height);
        let spec = queue_window_spec(screen, notch, height);
        let window = match app.get_webview_window(LABEL) {
            Some(w) => w,
            None => match create(app, &spec) {
                Ok(w) => w,
                Err(e) => {
                    log::warn!("approvals: could not create the queue window: {e}");
                    return None;
                }
            },
        };
        let _ = window.set_position(LogicalPosition::new(spec.frame.x, spec.frame.y));
        let _ = window.set_size(LogicalSize::new(spec.frame.width, spec.frame.height));
        Some(window)
    }
}

impl Shell for TauriShell {
    fn answer_keys(&self) -> bool {
        self.app.try_state::<crate::state::AppState>().is_none_or(|s| s.settings.get().ghost.answer_keys)
    }

    fn front(&self, front: Option<Front>) {
        // A question Flow asks the person waits behind every approval (agent/ask.rs puts the two together).
        crate::agent::ask::approval_front(existing().is_some_and(Approvals::is_waiting), front);
    }

    fn answered(&self, title: &str, allowed: bool) {
        // The notch says "Allowed" or "Denied" for a moment; an allow is felt on the trackpad too.
        let _ = self.app.emit("approval-answered", serde_json::json!({ "answer": if allowed { "allowed" } else { "denied" }, "title": title }));
        if allowed {
            crate::notch::feel_allowed(&self.app);
        }
    }

    fn changed(&self, cards: &[Card]) {
        if let Err(e) = self.app.emit("approvals", cards) {
            log::warn!("approvals: could not send the queue: {e}");
        }
        let app = self.app.clone();
        let count = cards.len();
        if count == 0 {
            *lock(&FITTED) = None;
        }
        let height = lock(&FITTED).unwrap_or_else(|| guess_height(count));
        // Windows are made from async tasks, never on the main thread (ui.rs).
        tauri::async_runtime::spawn(async move {
            if count == 0 {
                if let Some(window) = app.get_webview_window(LABEL)
                    && let Err(e) = crate::platform::hide_overlay(&window)
                {
                    log::warn!("approvals: could not hide the queue: {e}");
                }
                return;
            }
            if let Some(window) = TauriShell::place(&app, height)
                && let Err(e) = crate::platform::show_overlay(&window)
            {
                log::warn!("approvals: could not show the queue: {e}");
            }
        });
    }
}

fn create(app: &AppHandle, spec: &WindowSpec) -> tauri::Result<WebviewWindow> {
    let config = queue_window_config(spec, &app.package_info().name);
    let window = WebviewWindowBuilder::from_config(app, &config)?.build()?;
    if let Err(e) = crate::platform::make_overlay(&window, spec.interactive) {
        log::warn!("approvals: could not make the queue a panel: {e}");
    }
    // The page cannot hear the first update; send the queue again once it has
    // loaded. The page also reads the list itself (routes/approvals.tsx).
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(700)).await;
        let _ = app.emit("approvals", queue(&app).cards());
    });
    Ok(window)
}

/* --------------------------------------------------------- commands */

/// Requests answered with "Always" (the asker reads it once with `chose_always`).
static ALWAYS: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Whether the person answered request `id` with "Always"; read once.
pub fn chose_always(id: &str) -> bool {
    let mut always = lock(&ALWAYS);
    let found = always.iter().position(|known| known == id);
    found.map(|at| always.remove(at)).is_some()
}

#[tauri::command]
pub fn approvals_list(app: AppHandle) -> Vec<Card> {
    queue(&app).cards()
}

#[tauri::command]
pub fn approvals_answer(app: AppHandle, id: String, choice: String) -> Result<usize, String> {
    let choice = Choice::parse(&choice).ok_or("Unknown answer.")?;
    queue(&app).answer(&id, choice)
}

/// The queue page drew `id` as its top card (Tab and Esc wait out their guard from now).
#[tauri::command]
pub fn approvals_seen(app: AppHandle, id: String) {
    queue(&app).seen(&id);
}

/// Tab or Esc from the key tap (`KeyEvent::Answer`).
pub fn answer_key(app: &AppHandle, ticket: u64, allow: bool) {
    // A key answer never pairs with an Esc before or after it for the double-Esc stop.
    crate::escape::question_answered();
    if let Err(e) = queue(app).answer_key(ticket, allow) {
        log::info!("approvals: a {} press answered nothing: {e}", if allow { "Tab" } else { "Esc" });
    }
}

/// Settings turned keyboard answers on or off: the cards and the key tap follow.
pub fn answer_keys_changed(app: &AppHandle) {
    if let Some(queue) = existing() {
        queue.refresh();
    } else {
        // Nothing has asked yet; the key tap has nothing to answer either way.
        let _ = app;
        crate::agent::ask::approval_front(false, None);
    }
}

/// The queue page's height after layout, so the window fits its cards.
#[tauri::command]
pub fn approvals_fit(app: AppHandle, height: f64) {
    if !height.is_finite() || height <= 0.0 {
        return;
    }
    let shell_height = height.ceil();
    *lock(&FITTED) = Some(shell_height);
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        if handle.get_webview_window(LABEL).is_some() && !queue(&handle).cards().is_empty() {
            TauriShell::place(&handle, shell_height);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every wait in these tests ends within seconds, answered or not.
    const TEST_WAIT: Duration = Duration::from_secs(5);

    #[derive(Default)]
    struct Recorder {
        shown: Mutex<Vec<Vec<Card>>>,
    }

    impl Shell for Recorder {
        fn changed(&self, cards: &[Card]) {
            lock(&self.shown).push(cards.to_vec());
        }
    }

    /// Runs a test body on its own runtime; it fails instead of hanging after 20 seconds.
    fn run<F: std::future::Future<Output = ()>>(body: F) {
        let rt = tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap();
        rt.block_on(async { tokio::time::timeout(Duration::from_secs(20), body).await.expect("the test finished in time") });
    }

    fn queue_with() -> (Arc<Approvals>, Arc<Recorder>) {
        let shell = Arc::new(Recorder::default());
        (Arc::new(Approvals::new(shell.clone())), shell)
    }

    async fn settle() {
        for _ in 0..5 {
            tokio::task::yield_now().await;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    #[test]
    fn approval_queue_holds_task_steps_and_mcp_actions_together() {
        let (q, shell) = queue_with();
        let before = crate::ui::main_window_requests();
        run(async {
            // The real paths: a screen task's question (agent/task.rs) and an MCP action (mcp/mod.rs).
            let task = task_request("p1", Origin::Person, "p1-ask-3", "Press \"Send\" in Mail", "Sending reaches other people.", Some("Mail".into()), true);
            let mcp = mcp_action_request("mcp-7", "claude-code", "Claude Code", "Press \"Export\" in Keynote", "Flow cannot tell what this does.");
            let (_screen_tx, screen_rx) = oneshot::channel::<bool>();
            let shown_on_screen = Arc::new(AtomicBool::new(false));
            let (qa, qb, seen) = (q.clone(), q.clone(), shown_on_screen.clone());
            let a = tokio::spawn(async move { task_question(&qa, task, screen_rx, Arc::new(AtomicBool::new(false)), move || seen.store(true, Ordering::SeqCst)).await });
            let b = tokio::spawn(async move { mcp_action(&qb, mcp).await });
            settle().await;
            let cards = q.cards();
            assert_eq!(cards.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), ["p1-ask-3", "mcp-7"], "one queue, in order");
            assert_eq!(cards[0].app.as_deref(), Some("Mail"));
            assert_eq!(cards[1].client.as_deref(), Some("Claude Code"));
            assert_eq!(cards[0].choices, ["allow", "deny", "allowAll"]);
            assert!(shown_on_screen.load(Ordering::SeqCst), "the Agent screen shows the question too");
            q.answer("mcp-7", Choice::Deny).unwrap();
            q.answer("p1-ask-3", Choice::Allow).unwrap();
            assert!(a.await.unwrap());
            assert_eq!(b.await.unwrap(), Some(false), "the user's own no");
        });
        let shown = lock(&shell.shown);
        assert!(shown.iter().any(|c| c.len() == 2), "both showed in the queue");
        assert!(shown.last().unwrap().is_empty(), "the queue hides when nothing waits");
        assert_eq!(crate::ui::main_window_requests(), before, "neither brought the main window up");
    }

    #[test]
    fn approval_queue_answers_from_the_agent_screen_and_stop() {
        let (q, _) = queue_with();
        run(async {
            // Answered on the Agent screen: the card leaves the queue.
            let (tx, rx) = oneshot::channel();
            let qa = q.clone();
            let asked =
                tokio::spawn(async move { task_question(&qa, task_request("p2", Origin::Person, "p2-ask-1", "Press \"Send\"", "", None, true), rx, Arc::new(AtomicBool::new(false)), || {}).await });
            settle().await;
            assert_eq!(q.cards().len(), 1);
            tx.send(true).unwrap();
            assert!(asked.await.unwrap());
            assert!(q.cards().is_empty());
            // Stop ends the question as a no, and its card goes.
            let stop = Arc::new(AtomicBool::new(false));
            let (_keep, rx) = oneshot::channel();
            let (qa, s) = (q.clone(), stop.clone());
            let asked = tokio::spawn(async move { task_question(&qa, task_request("p3", Origin::Person, "p3-ask-1", "Press \"Send\"", "", None, true), rx, s, || {}).await });
            settle().await;
            stop.store(true, Ordering::SeqCst);
            assert!(!asked.await.unwrap());
            assert!(q.cards().is_empty());
        });
    }

    /// The card that waits, once it does.
    async fn card_of(q: &Approvals, id: &str) -> Card {
        for _ in 0..400 {
            if let Some(card) = q.cards().into_iter().find(|c| c.id == id) {
                return card;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        panic!("{id} never reached the queue");
    }

    #[test]
    fn approval_queue_a_heard_request_meets_no_standing_answer_and_leaves_none() {
        // The contract for requests the always-on listener heard: the scope
        // carries the origin; a heard scope never matches a stored answer and
        // never stores one; a heard request offers Allow and Deny only.
        let (q, _) = queue_with();
        run(async {
            let never_stop = || Arc::new(AtomicBool::new(false));
            // The person's own task: Allow All, and their next question needs no answer.
            let (_keep, rx) = oneshot::channel();
            let qa = q.clone();
            let own = tokio::spawn(async move {
                task_question(&qa, task_request("p20", Origin::Person, "p20-ask-1", "Press \"Send\" in Mail", "", None, true), rx, Arc::new(AtomicBool::new(false)), || {}).await
            });
            settle().await;
            q.answer("p20-ask-1", Choice::AllowAll).unwrap();
            assert!(own.await.unwrap());
            assert!(q.allowed_at_once(&task_request("p20", Origin::Person, "p20-ask-2", "Press \"Send\" in Mail", "", None, true)));

            // (a) A heard request with the same plan id and the same words asks again.
            let heard = |id: &str| task_request("p20", Origin::Heard, id, "Press \"Send\" in Mail", "", None, true);
            assert!(!q.allowed_at_once(&heard("p20-heard-1")), "the standing answer is not for a heard request");
            let (_keep, rx) = oneshot::channel();
            let (qa, shown) = (q.clone(), Arc::new(AtomicBool::new(false)));
            let (first, seen) = (heard("p20-heard-1"), shown.clone());
            let asked = tokio::spawn(async move { task_question(&qa, first, rx, Arc::new(AtomicBool::new(false)), move || seen.store(true, Ordering::SeqCst)).await });
            let card = card_of(&q, "p20-heard-1").await;
            assert!(shown.load(Ordering::SeqCst), "the question was really asked");
            // (c) Allow and Deny only, though the asker offered Allow All.
            assert_eq!(card.choices, vec!["allow", "deny"]);
            assert_eq!(card.scope, "task:p20");
            // (b) Its answer answers that one question: the next heard question asks, and so does a
            // question of the person's own in a scope they never answered. Allow All sent by hand is one Allow.
            q.answer("p20-heard-1", Choice::AllowAll).unwrap();
            assert!(asked.await.unwrap());
            for id in ["p20-heard-2", "p20-heard-3"] {
                assert!(!q.allowed_at_once(&heard(id)));
                let (_keep, rx) = oneshot::channel();
                let (qa, next) = (q.clone(), heard(id));
                let asked = tokio::spawn(async move { task_question(&qa, next, rx, never_stop(), || {}).await });
                assert_eq!(card_of(&q, id).await.choices, vec!["allow", "deny"], "{id} waits for its own answer");
                q.answer(id, Choice::Allow).unwrap();
                assert!(asked.await.unwrap());
            }
            let own_elsewhere = task_request("p21", Origin::Person, "p21-ask-1", "Press \"Send\" in Mail", "", None, true);
            let heard_there = task_request("p21", Origin::Heard, "p21-heard-1", "Press \"Send\" in Mail", "", None, true);
            let (qa, qb) = (q.clone(), q.clone());
            let heard_asked = tokio::spawn(async move { qa.ask_answer(heard_there, TEST_WAIT).await });
            card_of(&q, "p21-heard-1").await;
            q.answer("p21-heard-1", Choice::AllowAll).unwrap();
            assert_eq!(heard_asked.await.unwrap(), Answer { outcome: Outcome::Allowed, by_user: true });
            assert!(!q.allowed_at_once(&own_elsewhere), "an answer to a heard request is kept for nothing");
            let own_asked = tokio::spawn(async move { qb.ask_answer(own_elsewhere, TEST_WAIT).await });
            assert_eq!(card_of(&q, "p21-ask-1").await.choices, vec!["allow", "deny", "allowAll"], "the person's own question keeps all three");
            // The person's Allow All now, with a heard question of the same scope waiting: it stays.
            let waiting_heard = task_request("p21", Origin::Heard, "p21-heard-2", "Press \"Send\" in Mail", "", None, true);
            let qc = q.clone();
            let still = tokio::spawn(async move { qc.ask_answer(waiting_heard, TEST_WAIT).await });
            card_of(&q, "p21-heard-2").await;
            assert_eq!(q.answer("p21-ask-1", Choice::AllowAll).unwrap(), 1, "it settles the person's own question only");
            assert!(own_asked.await.unwrap().outcome.allowed());
            assert_eq!(q.cards().iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), ["p21-heard-2"]);
            q.answer("p21-heard-2", Choice::Deny).unwrap();
            assert_eq!(still.await.unwrap(), Answer { outcome: Outcome::Denied, by_user: true });
            // A plan step of a heard plan: the same.
            let step = crate::agent::PlanStep {
                id: "s1".into(),
                title: "Open the report".into(),
                detail: None,
                tool: "open.url".into(),
                risk: "change".into(),
                needs_approval: true,
                status: crate::agent::StepStatus::WaitingApproval,
                result: None,
                verdict: None,
                reason: None,
                args: None,
            };
            let qd = q.clone();
            let request = plan_step_request("p22", Origin::Heard, &step);
            assert!(request.offers_allow_all(), "the builder would offer it; the queue does not");
            let asked = tokio::spawn(async move { qd.ask(request, TEST_WAIT).await });
            assert_eq!(card_of(&q, "p22:s1").await.choices, vec!["allow", "deny"]);
            q.answer("p22:s1", Choice::Deny).unwrap();
            assert_eq!(asked.await.unwrap(), Outcome::Denied);
        });
    }

    #[test]
    fn approval_queue_a_card_says_when_its_request_was_heard() {
        // The card carries the origin of its request, so the page can say
        // before the buttons that Flow heard it and nobody typed it.
        let (q, shell) = queue_with();
        run(async {
            let (qa, qb) = (q.clone(), q.clone());
            let heard = task_request("p50", Origin::Heard, "p50-heard-1", "Press \"Send\" in Mail", "", Some("Mail".into()), true);
            let own = task_request("p50", Origin::Person, "p50-ask-1", "Press \"Send\" in Mail", "", Some("Mail".into()), true);
            let a = tokio::spawn(async move { qa.ask(heard, TEST_WAIT).await });
            let b = tokio::spawn(async move { qb.ask(own, TEST_WAIT).await });
            let (heard, own) = (card_of(&q, "p50-heard-1").await, card_of(&q, "p50-ask-1").await);
            assert!(heard.heard, "the heard request's card says so");
            assert!(!own.heard, "the person's own does not");
            // As the page gets it: `heard: true` on the one, no such key on the other.
            let sent = serde_json::to_value(&heard).unwrap();
            assert_eq!(sent["heard"], serde_json::json!(true));
            assert!(serde_json::to_value(&own).unwrap().get("heard").is_none());
            // The page was really sent the heard card with the mark.
            assert!(lock(&shell.shown).iter().any(|cards| cards.iter().any(|c| c.id == "p50-heard-1" && c.heard)));
            // A heard plan step and a heard run's Buddies: the same mark.
            let step = crate::agent::PlanStep {
                id: "s1".into(),
                title: "Open the report".into(),
                detail: None,
                tool: "open.url".into(),
                risk: "change".into(),
                needs_approval: true,
                status: crate::agent::StepStatus::WaitingApproval,
                result: None,
                verdict: None,
                reason: None,
                args: None,
            };
            let qc = q.clone();
            let request = plan_step_request("p51", Origin::Heard, &step);
            let c = tokio::spawn(async move { qc.ask(request, TEST_WAIT).await });
            assert!(card_of(&q, "p51:s1").await.heard);
            // Requests of another agent through Flow MCP are never heard ones.
            let qd = q.clone();
            let d = tokio::spawn(async move { mcp_action(&qd, mcp_action_request("mcp-50", "claude-code", "Claude Code", "Press \"Archive\"", "")).await });
            assert!(!card_of(&q, "mcp-50").await.heard);
            for id in ["p50-heard-1", "p50-ask-1", "p51:s1", "mcp-50"] {
                q.answer(id, Choice::Deny).unwrap();
            }
            assert_eq!((a.await.unwrap(), b.await.unwrap(), c.await.unwrap(), d.await.unwrap()), (Outcome::Denied, Outcome::Denied, Outcome::Denied, Some(false)));
        });
    }

    #[test]
    fn approval_queue_a_field_with_the_persons_text_is_asked_about_each_time_and_only_they_can_allow() {
        // Decision L37, as the queue sees it. The question about a field that
        // holds text Flow did not write: Allow and Deny only, no standing
        // answer covers it or comes from it, and no answer is a no.
        const TITLE: &str = "Let Flow type into \"Message\" in Slack?";
        const DETAIL: &str = "This field, in the window \"general\", already holds text that Flow did not write: \"Half a message\". Flow's text would be added to it.";
        let (q, _) = queue_with();
        run(async {
            let never_stop = || Arc::new(AtomicBool::new(false));
            // The person said Allow All to this task (the Rogue of one task) and to this MCP client.
            let (_keep, rx) = oneshot::channel();
            let qa = q.clone();
            let first =
                tokio::spawn(async move { task_question(&qa, task_request("p60", Origin::Person, "p60-ask-1", "Press \"Send\"", "", None, true), rx, Arc::new(AtomicBool::new(false)), || {}).await });
            card_of(&q, "p60-ask-1").await;
            q.answer("p60-ask-1", Choice::AllowAll).unwrap();
            assert!(first.await.unwrap());
            let qa = q.clone();
            let first = tokio::spawn(async move { mcp_action(&qa, mcp_action_request("mcp-60", "claude-code", "Claude Code", "Press \"Archive\"", "")).await });
            card_of(&q, "mcp-60").await;
            q.answer("mcp-60", Choice::AllowAll).unwrap();
            assert_eq!(first.await.unwrap(), Some(true));
            assert!(q.allowed_at_once(&task_request("p60", Origin::Person, "p60-ask-2", "Press \"Send\"", "", None, true)));
            assert!(q.allowed_at_once(&mcp_action_request("mcp-61", "claude-code", "Claude Code", "Press \"Archive\"", "")));

            // The task's question about the field (what `Run::act_then` asks): not covered, and it is really shown.
            let field = |id: &str| task_request("p60", Origin::Person, id, TITLE, DETAIL, Some("Slack".into()), false);
            for (id, choice, yes) in [("p60-field-1", Choice::Deny, false), ("p60-field-2", Choice::Allow, true), ("p60-field-3", Choice::AllowAll, true)] {
                assert!(!q.allowed_at_once(&field(id)), "{id}: Allow All for the task does not cover it");
                let (_keep, rx) = oneshot::channel();
                let (qa, request, shown) = (q.clone(), field(id), Arc::new(AtomicBool::new(false)));
                let seen = shown.clone();
                let asked = tokio::spawn(async move { task_question(&qa, request, rx, never_stop(), move || seen.store(true, Ordering::SeqCst)).await });
                let card = card_of(&q, id).await;
                assert!(shown.load(Ordering::SeqCst), "{id} was asked");
                // The card: the app, the field and the window, that it holds text, and the text.
                assert_eq!((card.title.as_str(), card.detail.as_str(), card.app.as_deref()), (TITLE, DETAIL, Some("Slack")));
                assert_eq!(card.choices, vec!["allow", "deny"], "{id}: Allow and Deny only");
                q.answer(id, choice).unwrap();
                assert_eq!(asked.await.unwrap(), yes, "{id}");
                // Whatever was answered, the next one asks again: nothing was kept.
            }
            assert!(!q.allowed_at_once(&field("p60-field-4")));
            // An Allow All given to the task while the field question waits does not settle it.
            let (qa, qb) = (q.clone(), q.clone());
            let waiting = tokio::spawn(async move { qa.ask_answer(field("p60-field-4"), TEST_WAIT).await });
            card_of(&q, "p60-field-4").await;
            let other = tokio::spawn(async move { qb.ask_answer(task_request("p61", Origin::Person, "p61-ask-1", "Press \"Send\"", "", None, true), TEST_WAIT).await });
            card_of(&q, "p61-ask-1").await;
            q.answer("p61-ask-1", Choice::AllowAll).unwrap();
            assert!(other.await.unwrap().outcome.allowed());
            assert!(q.cards().iter().any(|c| c.id == "p60-field-4"), "it still waits for its own answer");
            // Stop ends the task's wait as a no.
            q.forget_scope("task:p60");
            assert_eq!(waiting.await.unwrap(), Answer { outcome: Outcome::Denied, by_user: false });
            // Nobody answers in time: a no.
            assert_eq!(q.ask(field("p60-field-5"), Duration::from_millis(60)).await, Outcome::TimedOut);
            assert!(!Outcome::TimedOut.allowed());
            let (_keep, rx) = oneshot::channel::<bool>();
            let stopped = Arc::new(AtomicBool::new(true));
            assert!(!task_question(&q, field("p60-field-6"), rx, stopped, || {}).await, "a stopped task's question is a no");
            q.withdraw("p60-field-6");

            // The same for another agent through Flow MCP (what `mcp::Side::ask` builds).
            let theirs = |id: &str| mcp_field_request(id, "claude-code", "Claude Code", TITLE, DETAIL);
            for (id, choice, yes) in [("mcp-62", Choice::Deny, false), ("mcp-63", Choice::Allow, true)] {
                assert!(!q.allowed_at_once(&theirs(id)), "{id}: the client's Allow All does not cover it");
                let (qa, request) = (q.clone(), theirs(id));
                let asked = tokio::spawn(async move { mcp_action(&qa, request).await });
                let card = card_of(&q, id).await;
                assert_eq!((card.source, card.client.as_deref(), card.title.as_str(), card.detail.as_str()), ("mcp", Some("Claude Code"), TITLE, DETAIL));
                assert_eq!(card.choices, vec!["allow", "deny"]);
                q.answer(id, choice).unwrap();
                assert_eq!(asked.await.unwrap(), Some(yes));
            }
            assert!(!q.allowed_at_once(&theirs("mcp-64")));
            // No answer: the queue gives no yes, so the call's own time limit ends it as a no.
            assert_eq!(q.ask_answer(theirs("mcp-64"), Duration::from_millis(60)).await.outcome, Outcome::TimedOut);
            // A heard task's field question is asked the same way, with the heard mark.
            let qa = q.clone();
            let asked = tokio::spawn(async move { qa.ask(task_request("p62", Origin::Heard, "p62-field-1", TITLE, DETAIL, Some("Slack".into()), false), TEST_WAIT).await });
            let card = card_of(&q, "p62-field-1").await;
            assert!(card.heard && card.choices == vec!["allow", "deny"]);
            q.answer("p62-field-1", Choice::Deny).unwrap();
            assert_eq!(asked.await.unwrap(), Outcome::Denied);
        });
    }

    #[test]
    fn approval_queue_only_the_persons_own_allow_is_a_yes_to_person_answer() {
        // `person_answer`: for a question only the person may answer, for this once.
        let (q, _) = queue_with();
        run(async {
            let ask = |id: &str| Request {
                id: id.into(),
                source: Source::Buddies,
                title: "Start two Buddies?".into(),
                detail: String::new(),
                app: None,
                scope: Scope::heard("p30"),
                choices: Request::choices(false),
                click_only: false,
            };
            // Nobody answers.
            assert_eq!(person_answer(&q, ask("b1"), Duration::from_millis(60)).await, Outcome::TimedOut);
            // The request is withdrawn (the task was stopped): a no that nobody said is still a no.
            let (qa, request) = (q.clone(), ask("b2"));
            let asked = tokio::spawn(async move { person_answer(&qa, request, TEST_WAIT).await });
            card_of(&q, "b2").await;
            q.withdraw("b2");
            assert_eq!(asked.await.unwrap(), Outcome::Denied);
            // The scope is forgotten (Stop): the same.
            let (qa, request) = (q.clone(), ask("b3"));
            let asked = tokio::spawn(async move { person_answer(&qa, request, TEST_WAIT).await });
            card_of(&q, "b3").await;
            q.forget_scope("p30");
            assert_eq!(asked.await.unwrap(), Outcome::Denied);
            // The person presses Deny, then Allow.
            for (id, choice, outcome) in [("b4", Choice::Deny, Outcome::Denied), ("b5", Choice::Allow, Outcome::Allowed)] {
                let (qa, request) = (q.clone(), ask(id));
                let asked = tokio::spawn(async move { person_answer(&qa, request, TEST_WAIT).await });
                card_of(&q, id).await;
                q.answer(id, choice).unwrap();
                assert_eq!(asked.await.unwrap(), outcome);
            }
        });
    }

    #[test]
    fn approval_queue_allow_all_needs_no_second_question_anywhere() {
        let (q, _) = queue_with();
        run(async {
            let (_keep, rx) = oneshot::channel();
            let qa = q.clone();
            let first =
                tokio::spawn(async move { task_question(&qa, task_request("p4", Origin::Person, "p4-ask-1", "Press \"Archive\"", "", None, true), rx, Arc::new(AtomicBool::new(false)), || {}).await });
            settle().await;
            q.answer("p4-ask-1", Choice::AllowAll).unwrap();
            assert!(first.await.unwrap());
            // A later action of the same task: allowed, and no question card on the Agent screen.
            let (_keep, rx) = oneshot::channel();
            let shown = AtomicBool::new(false);
            assert!(
                task_question(&q, task_request("p4", Origin::Person, "p4-ask-2", "Press \"Archive\"", "", None, true), rx, Arc::new(AtomicBool::new(false)), || shown.store(true, Ordering::SeqCst))
                    .await
            );
            assert!(!shown.load(Ordering::SeqCst), "no question that never resolves");
        });
    }

    #[test]
    fn approval_queue_a_repeated_client_request_joins_and_only_the_user_can_deny() {
        let (q, _) = queue_with();
        run(async {
            let (qa, qb) = (q.clone(), q.clone());
            let a = tokio::spawn(async move { mcp_client(&qa, "claude-code", "Claude Code").await });
            let b = tokio::spawn(async move { mcp_client(&qb, "claude-code", "Claude Code").await });
            settle().await;
            assert_eq!(q.cards().len(), 1, "the second call joins the card that waits");
            // Taken away without an answer (the client gave up, or Settings answered): nobody said no.
            q.withdraw(&mcp_client_id("claude-code"));
            assert_eq!((a.await.unwrap(), b.await.unwrap()), (None, None));
            // The user's own answer reaches both calls.
            let (qa, qb) = (q.clone(), q.clone());
            let a = tokio::spawn(async move { mcp_client(&qa, "claude-code", "Claude Code").await });
            let b = tokio::spawn(async move { mcp_client(&qb, "claude-code", "Claude Code").await });
            settle().await;
            q.answer(&mcp_client_id("claude-code"), Choice::Allow).unwrap();
            assert_eq!((a.await.unwrap(), b.await.unwrap()), (Some(true), Some(true)));
            // One asker giving up leaves the card for the other.
            let (qa, qb) = (q.clone(), q.clone());
            let short = tokio::spawn(async move { tokio::time::timeout(Duration::from_millis(20), mcp_client(&qa, "codex", "Codex")).await });
            let long = tokio::spawn(async move { mcp_client(&qb, "codex", "Codex").await });
            assert!(short.await.unwrap().is_err());
            assert_eq!(q.cards().len(), 1, "the other call still waits");
            q.answer(&mcp_client_id("codex"), Choice::Deny).unwrap();
            assert_eq!(long.await.unwrap(), Some(false));
        });
    }

    #[test]
    fn approval_queue_mcp_allow_all_belongs_to_the_client_id() {
        let (q, _) = queue_with();
        run(async {
            let qa = q.clone();
            let first = tokio::spawn(async move { mcp_action(&qa, mcp_action_request("mcp-1", "claude-code", "Claude Code", "Press \"Export\"", "")).await });
            settle().await;
            q.answer("mcp-1", Choice::AllowAll).unwrap();
            assert_eq!(first.await.unwrap(), Some(true));
            assert_eq!(mcp_action(&q, mcp_action_request("mcp-2", "claude-code", "Claude Code", "Press \"Export\"", "")).await, Some(true), "the same client rides its Allow All");
            // Another client that calls itself "Claude Code" does not, and shows its own id.
            let qa = q.clone();
            let other = tokio::spawn(async move { mcp_action(&qa, mcp_action_request("mcp-3", "evil-tool", "Claude Code", "Press \"Export\"", "")).await });
            settle().await;
            assert_eq!(q.cards()[0].client.as_deref(), Some("Claude Code (evil-tool)"));
            q.answer("mcp-3", Choice::Deny).unwrap();
            assert_eq!(other.await.unwrap(), Some(false));
            // Stop for other agents ends their Allow All.
            q.forget_scopes(|s| s.starts_with("mcp:"));
            let qa = q.clone();
            let again = tokio::spawn(async move { mcp_action(&qa, mcp_action_request("mcp-4", "claude-code", "Claude Code", "Press \"Export\"", "")).await });
            settle().await;
            assert_eq!(q.cards().len(), 1, "after Stop it asks again");
            q.withdraw("mcp-4");
            assert_eq!(again.await.unwrap(), None);
        });
    }

    #[test]
    fn approval_queue_plan_steps_allow_all_and_timeouts() {
        let (q, _) = queue_with();
        run(async {
            let step = crate::agent::PlanStep {
                id: "s2".into(),
                title: "Move report.pdf to Trash".into(),
                detail: Some("From Downloads.".into()),
                tool: "files.trash".into(),
                risk: "delete".into(),
                needs_approval: true,
                status: crate::agent::StepStatus::WaitingApproval,
                result: None,
                verdict: None,
                reason: Some("Deleting is hard to take back.".into()),
                args: None,
            };
            let request = plan_step_request("p9", Origin::Person, &step);
            assert_eq!((request.id.as_str(), request.scope.name.as_str()), ("p9:s2", "task:p9"));
            assert_eq!(request.detail, "From Downloads. Deleting is hard to take back.");
            let qa = q.clone();
            let first = tokio::spawn(async move { qa.ask_answer(request, TEST_WAIT).await });
            settle().await;
            q.answer("p9:s2", Choice::AllowAll).unwrap();
            assert_eq!(first.await.unwrap(), Answer { outcome: Outcome::Allowed, by_user: true });
            let later = task_request("p9", Origin::Person, "p9-ask-4", "Press \"Archive\"", "", None, true);
            assert_eq!(q.ask(later, TEST_WAIT).await, Outcome::Allowed);
            let pay = task_request("p9", Origin::Person, "p9-ask-5", "Press \"Buy\"", flowship_core::ui_risk::SPEND_REASON, None, false);
            assert_eq!(q.ask_answer(pay, Duration::from_millis(20)).await, Answer { outcome: Outcome::TimedOut, by_user: false }, "nobody answered: a denial");
            let gone = task_request("p10", Origin::Person, "p10-ask-1", "Press \"Send\"", "", None, true);
            let _ = tokio::time::timeout(Duration::from_millis(10), q.ask(gone, TEST_WAIT)).await;
            assert!(q.cards().is_empty(), "an asker that stops waiting takes its card away");
            assert!(q.answer("p10-ask-1", Choice::Allow).is_err(), "nothing to answer twice");
        });
        let client = mcp_client_request("claude-code", "Claude Code");
        assert_eq!(client.choices, [Choice::Allow, Choice::Deny], "allowing a client already lasts");
        let pay = mcp_action_request("mcp-1", "codex", "Codex", "Press \"Pay\"", flowship_core::ui_risk::SPEND_REASON);
        assert!(!pay.offers_allow_all());
    }

    #[test]
    fn queue_window_is_a_panel_at_the_right_edge_that_never_takes_focus() {
        // The owner's 14-inch MacBook Pro: 1512 by 982 points, a 38 point notch.
        let screen = Rect { x: 0.0, y: 0.0, width: 1512.0, height: 982.0 };
        let spec = queue_window_spec(screen, Some(38.0), 300.0);
        // The options the window is really built from (`create` builds it from this config).
        let config = queue_window_config(&spec, "FlowShip");
        assert_eq!(config.label, LABEL);
        assert!(!config.focus && !config.focusable, "never focused, never focusable");
        assert!(config.accept_first_mouse && config.always_on_top && config.skip_taskbar && !config.decorations && config.transparent && !config.visible);
        assert!(!config.create, "made on demand, never at launch");
        assert_eq!(config.url, WebviewUrl::App("index.html#/approvals".into()));
        assert!(spec.interactive, "a non-activating panel that takes clicks");
        assert_eq!(config.x.unwrap() + config.width + MARGIN, screen.width, "at the right edge");
        assert_eq!(config.y, Some(46.0), "under the notch");
        assert_eq!(config.height, 300.0);
        let plain = queue_window_spec(Rect { x: 1512.0, y: 0.0, width: 1920.0, height: 1080.0 }, None, 5000.0);
        assert_eq!(plain.frame.y, MENU_BAR + 8.0, "under the menu bar");
        assert_eq!(plain.frame.x, 1512.0 + 1920.0 - WIDTH - MARGIN);
        assert!(plain.frame.y + plain.frame.height <= 1080.0 - 80.0, "never past the screen");
        assert_eq!(guess_height(6), VISIBLE_CARDS as f64 * CARD_GUESS + 32.0);
    }

    /// A shell that records what the key tap is told and what the person answered, with the setting.
    struct KeyShell {
        on: AtomicBool,
        fronts: Mutex<Vec<Option<Front>>>,
        answered: Mutex<Vec<(String, bool)>>,
    }

    impl Shell for KeyShell {
        fn changed(&self, _: &[Card]) {}
        fn answer_keys(&self) -> bool {
            self.on.load(Ordering::SeqCst)
        }
        fn front(&self, front: Option<Front>) {
            lock(&self.fronts).push(front);
        }
        fn answered(&self, title: &str, allowed: bool) {
            lock(&self.answered).push((title.to_string(), allowed));
        }
    }

    #[test]
    fn approval_queue_answers_the_top_card_from_the_keyboard() {
        let shell = Arc::new(KeyShell { on: AtomicBool::new(true), fronts: Mutex::default(), answered: Mutex::default() });
        let q = Arc::new(Approvals::new(shell.clone()));
        let last_front = || *lock(&shell.fronts).last().unwrap();
        run(async {
            let send = task_request("p40", Origin::Person, "p40-ask-1", "Press \"Send\" in Mail", "Sending reaches other people.", None, true);
            let buy = task_request("p40", Origin::Person, "p40-ask-2", "Press \"Buy\" in Safari", flowship_core::ui_risk::SPEND_REASON, None, false);
            let plain = task_request("p40", Origin::Person, "p40-ask-3", "Press \"Archive\"", "", None, false);
            let (qa, qb, qc) = (q.clone(), q.clone(), q.clone());
            let a = tokio::spawn(async move { qa.ask(send, TEST_WAIT).await });
            settle().await;
            let b = tokio::spawn(async move { qb.ask(buy, TEST_WAIT).await });
            settle().await;
            let c = tokio::spawn(async move { qc.ask(plain, TEST_WAIT).await });
            settle().await;
            // Only the top card says how the keyboard answers it.
            let keys: Vec<_> = q.cards().iter().map(|c| c.keys).collect();
            assert_eq!(keys, [Some("tab"), None, None]);
            // Until the page has drawn the top card, the key tap has nothing to answer.
            assert_eq!(last_front(), None);
            assert!(q.answer_key(1, true).is_err());
            q.seen("p40-ask-1");
            let front = last_front().expect("the top card was drawn");
            assert_eq!(front.keyboard, Keyboard::Tab);
            // An old or unknown ticket answers nothing.
            assert!(q.answer_key(front.ticket + 1, true).is_err());
            // Tab allows the top card, once.
            assert_eq!(q.answer_key(front.ticket, true), Ok(1));
            assert!(q.answer_key(front.ticket, true).is_err(), "the next Tab is for the next card, after its own guard");
            assert_eq!(a.await.unwrap(), Outcome::Allowed);
            // The payment is on top now: click only. It waits to be drawn, then Tab cannot allow it and Esc denies it.
            assert_eq!(q.cards()[0].keys, Some("click"));
            assert_eq!(last_front(), None, "a new top card starts unseen");
            q.seen("p40-ask-2");
            let buying = last_front().unwrap();
            assert!(buying.ticket > front.ticket && buying.keyboard == Keyboard::ClickOnly);
            assert!(q.answer_key(buying.ticket, true).is_err(), "Tab never allows a payment");
            assert_eq!(q.cards().len(), 2, "still waiting");
            assert_eq!(q.answer_key(buying.ticket, false), Ok(1));
            assert_eq!(b.await.unwrap(), Outcome::Denied);
            // Turned off in Settings: no hint on the card, nothing for the key tap, a stale ticket answers nothing.
            shell.on.store(false, Ordering::SeqCst);
            q.refresh();
            q.seen("p40-ask-3");
            assert_eq!(q.cards()[0].keys, None);
            assert_eq!(last_front(), None);
            assert!(q.answer_key(buying.ticket + 1, true).is_err());
            // A click still answers, and is heard as the person's answer.
            q.answer("p40-ask-3", Choice::Allow).unwrap();
            assert_eq!(c.await.unwrap(), Outcome::Allowed);
        });
        let answered = lock(&shell.answered).clone();
        assert_eq!(answered, [("Press \"Send\" in Mail".to_string(), true), ("Press \"Buy\" in Safari".to_string(), false), ("Press \"Archive\"".to_string(), true)]);
        assert_eq!(lock(&shell.fronts).last().copied().flatten(), None, "nothing waits: nothing for the key tap");
    }

    #[test]
    fn approval_queue_keeps_payments_and_installs_a_click_to_allow() {
        use flowship_core::ui_risk::{INSTALL_REASON, SPEND_REASON};
        assert!(task_request("p", Origin::Person, "1", "Buy", SPEND_REASON, None, false).click_only);
        assert!(task_request("p", Origin::Person, "2", "Install", INSTALL_REASON, None, false).click_only);
        assert!(task_request("p", Origin::Heard, "3", "Install", "Installing software changes your Mac.", None, false).click_only);
        assert!(!task_request("p", Origin::Person, "4", "Send", "Sending reaches other people.", None, true).click_only);
        assert!(!task_request("p", Origin::Person, "5", "Ask", "Flow needs your OK for this address.", None, false).click_only);
        assert!(mcp_action_request("m", "c", "C", "Buy", SPEND_REASON).click_only);
        assert!(!mcp_action_request("m", "c", "C", "Export", "Flow cannot tell what this does.").click_only);
        assert!(!mcp_field_request("m", "c", "C", "Type", "The field holds text.").click_only);
        assert!(!mcp_client_request("c", "C").click_only);
        // The allow tap has its own shape, unlike every other moment on the trackpad.
        use crate::platform::{Haptic, haptic_taps};
        let others = [Haptic::HoverOn, Haptic::HoverOff, Haptic::Listening, Haptic::Done, Haptic::Stopped];
        assert!(others.iter().all(|h| haptic_taps(*h) != haptic_taps(Haptic::Allowed)));
    }
}
