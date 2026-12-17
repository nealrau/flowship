//! Approval requests: the one shape every part of Flow uses to ask the user
//! for an OK (idea 4). Owner: builder-ghost.
//!
//! Pure data and queue rules. The app crate shows requests in the approval
//! queue (`apps/desktop/src-tauri/src/approvals.rs`), which never takes focus.
//!
//! The rules (`Queue`):
//! - Requests wait in the order they came; the oldest is first.
//! - Allow and Deny answer one request.
//! - Allow All answers the request and every request waiting in the same
//!   `scope`, and allows later requests in that scope for `ALLOW_ALL_FOR_MS`.
//!   Other scopes are untouched.
//! - A request that does not offer Allow All (spending money, installing
//!   software) always waits for its own answer, even in a scope the user
//!   allowed.
//! - A request nobody answers in time ends `TimedOut`, which every caller
//!   treats as a denial.
//! - A request's `scope` carries its origin. A request the always-on
//!   listener heard (`Scope::heard`) offers Allow and Deny only, whatever its
//!   asker listed; no standing answer ever answers it (not an Allow All for
//!   the same scope name, plan id or words, given before or while it waits);
//!   and no answer given to it is kept for anything later. Each heard
//!   question gets the person's own answer, once.

use crate::listen::Origin;

/// What groups the requests one "Allow All" answers (one task, one MCP
/// client), together with where those requests came from. The origin is
/// part of the scope: a request the always-on listener heard is never in the
/// same scope as the person's own, whatever its name, text or plan id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scope {
    pub name: String,
    pub origin: Origin,
}

impl Scope {
    /// The scope of the person's own request (or of an MCP client they allowed).
    pub fn person(name: impl Into<String>) -> Scope {
        Scope { name: name.into(), origin: Origin::Person }
    }

    /// The scope of a request the always-on listener heard.
    pub fn heard(name: impl Into<String>) -> Scope {
        Scope { name: name.into(), origin: Origin::Heard }
    }

    pub fn of(origin: Origin, name: impl Into<String>) -> Scope {
        Scope { name: name.into(), origin }
    }

    /// Whether an answer given earlier may stand in for the person's answer
    /// in this scope, and whether an answer given in it may be kept. Never
    /// for a heard scope (`Origin::may_use_standing_answers`).
    pub fn standing(&self) -> bool {
        self.origin.may_use_standing_answers()
    }
}

/// Who is asking.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// A step of a Flow task.
    Agent,
    /// Another agent working through Flow MCP, by the client's name.
    Mcp(String),
    /// Flow wants to start Buddies, which use the user's usage faster (idea 7).
    Buddies,
    /// A task would send personal data to a cloud model (idea 14).
    Disclosure,
    /// What was dictated reads like a request for Flow, and may be words to
    /// type: Allow asks Flow, Deny types it (smart parsing).
    Intent,
}

impl Source {
    /// The wire name: "agent", "mcp", "buddies", "disclosure", "intent".
    pub fn id(&self) -> &'static str {
        match self {
            Source::Agent => "agent",
            Source::Mcp(_) => "mcp",
            Source::Buddies => "buddies",
            Source::Disclosure => "disclosure",
            Source::Intent => "intent",
        }
    }
}

/// What the user can answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Allow,
    Deny,
    /// Allow this request and every later one with the same `scope`.
    AllowAll,
    /// Allow this request, and keep the answer: the asker saves it (a disclosure question:
    /// "Always for Anthropic"). The queue settles it as one Allow.
    AllowAlways,
}

impl Choice {
    /// The wire name: "allow", "deny", "allowAll".
    pub fn id(self) -> &'static str {
        match self {
            Choice::Allow => "allow",
            Choice::Deny => "deny",
            Choice::AllowAll => "allowAll",
            Choice::AllowAlways => "allowAlways",
        }
    }

    pub fn parse(s: &str) -> Option<Choice> {
        match s {
            "allow" => Some(Choice::Allow),
            "deny" => Some(Choice::Deny),
            "allowAll" | "allow_all" => Some(Choice::AllowAll),
            "allowAlways" => Some(Choice::AllowAlways),
            _ => None,
        }
    }
}

/// How a request ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Allowed,
    Denied,
    /// Nobody answered in time. Treated as a denial by every caller.
    TimedOut,
}

impl Outcome {
    pub fn allowed(self) -> bool {
        self == Outcome::Allowed
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    /// Unique per request.
    pub id: String,
    pub source: Source,
    /// One line: what Flow wants to do.
    pub title: String,
    /// One sentence: why, or exactly what will be sent or changed.
    pub detail: String,
    /// The app the action touches, when there is one.
    pub app: Option<String>,
    /// Groups the requests that one "Allow All" answers (one task, or one MCP
    /// client), and says where the request came from.
    pub scope: Scope,
    /// Offered in this order. Allow and Deny are always offered.
    pub choices: Vec<Choice>,
    /// Allowing it must stay a deliberate click on its card: it spends money
    /// or installs software (`permissions::always_waits`,
    /// `ui_risk::always_asks`). Tab never allows it; Esc may still deny it
    /// (`answer_keys`). Set by the asker from the step's own risk.
    pub click_only: bool,
}

impl Request {
    /// The choices to offer: Allow, Deny, and Allow All unless this kind of
    /// request must always wait for its own answer.
    pub fn choices(allow_all: bool) -> Vec<Choice> {
        if allow_all { vec![Choice::Allow, Choice::Deny, Choice::AllowAll] } else { vec![Choice::Allow, Choice::Deny] }
    }

    /// Allow All is offered for this request.
    pub fn offers_allow_all(&self) -> bool {
        self.choices.contains(&Choice::AllowAll)
    }
}

/// How long an Allow All lasts for its scope: an hour, then Flow asks again.
pub const ALLOW_ALL_FOR_MS: u64 = 60 * 60 * 1000;
/// At most this many requests wait at once; the oldest is denied to make room.
pub const MAX_WAITING: usize = 50;

/// The approval queue's rules, without any clock or window: callers pass the
/// time in milliseconds.
#[derive(Clone, Debug, Default)]
pub struct Queue {
    waiting: Vec<Request>,
    /// Scopes the user answered with Allow All, by name, and until when. Only
    /// scopes of the person's own requests are ever kept here.
    allowed: Vec<(String, u64)>,
}

impl Queue {
    pub fn new() -> Queue {
        Queue::default()
    }

    /// Adds a request at the end. Returns an outcome at once instead when
    /// the request's scope was allowed with Allow All (and the request offers
    /// it), and lists any request pushed out to make room (denied).
    pub fn push(&mut self, mut request: Request, now_ms: u64) -> Pushed {
        if !request.scope.standing() {
            // A heard request offers Allow and Deny only, whatever its asker listed.
            request.choices.retain(|c| *c != Choice::AllowAll);
        }
        if request.offers_allow_all() && self.scope_allowed(&request.scope, now_ms) {
            return Pushed { outcome: Some(Outcome::Allowed), dropped: Vec::new() };
        }
        self.waiting.retain(|r| r.id != request.id);
        self.waiting.push(request);
        let mut dropped = Vec::new();
        while self.waiting.len() > MAX_WAITING {
            dropped.push(self.waiting.remove(0).id);
        }
        Pushed { outcome: None, dropped }
    }

    /// What waits, oldest first.
    pub fn waiting(&self) -> &[Request] {
        &self.waiting
    }

    pub fn get(&self, id: &str) -> Option<&Request> {
        self.waiting.iter().find(|r| r.id == id)
    }

    /// The user's answer to one request. Returns every request it settles,
    /// the answered one first. Unknown ids settle nothing. Allow All on a
    /// request that does not offer it counts as Allow.
    pub fn answer(&mut self, id: &str, choice: Choice, now_ms: u64) -> Vec<(String, Outcome)> {
        let Some(at) = self.waiting.iter().position(|r| r.id == id) else { return Vec::new() };
        let request = self.waiting.remove(at);
        match choice {
            Choice::Deny => vec![(request.id, Outcome::Denied)],
            // The asker keeps "always" itself, and only when it offered it; here it is one Allow.
            Choice::Allow | Choice::AllowAlways => vec![(request.id, Outcome::Allowed)],
            // A request that does not offer Allow All, and every heard request
            // (it never offers it): one Allow, and nothing is kept.
            Choice::AllowAll if !request.offers_allow_all() || !request.scope.standing() => vec![(request.id, Outcome::Allowed)],
            Choice::AllowAll => {
                let scope = request.scope.clone();
                self.allowed.retain(|(s, until)| *s != scope.name && *until > now_ms);
                self.allowed.push((scope.name.clone(), now_ms.saturating_add(ALLOW_ALL_FOR_MS)));
                let mut settled = vec![(request.id, Outcome::Allowed)];
                let (same, rest): (Vec<Request>, Vec<Request>) = std::mem::take(&mut self.waiting).into_iter().partition(|r| r.scope == scope && r.offers_allow_all());
                self.waiting = rest;
                settled.extend(same.into_iter().map(|r| (r.id, Outcome::Allowed)));
                settled
            }
        }
    }

    /// The wait ran out: the request leaves the queue as `TimedOut`.
    pub fn expire(&mut self, id: &str) -> Option<Outcome> {
        let at = self.waiting.iter().position(|r| r.id == id)?;
        self.waiting.remove(at);
        Some(Outcome::TimedOut)
    }

    /// The asker no longer waits (answered elsewhere, cancelled, stopped):
    /// the request leaves the queue without an outcome. True when it was there.
    pub fn withdraw(&mut self, id: &str) -> bool {
        let before = self.waiting.len();
        self.waiting.retain(|r| r.id != id);
        self.waiting.len() != before
    }

    /// The task or client is done: its Allow All ends, and nothing of it
    /// waits, heard or not. Returns the ids withdrawn.
    pub fn forget_scope(&mut self, scope: &str) -> Vec<String> {
        self.allowed.retain(|(s, _)| s != scope);
        let (gone, rest): (Vec<Request>, Vec<Request>) = std::mem::take(&mut self.waiting).into_iter().partition(|r| r.scope.name == scope);
        self.waiting = rest;
        gone.into_iter().map(|r| r.id).collect()
    }

    /// Every Allow All ends (Esc, Stop): the next request asks again.
    pub fn forget_all_scopes(&mut self) {
        self.allowed.clear();
    }

    /// The scopes with an Allow All (expired ones too, until they are forgotten).
    pub fn allowed_scopes(&self) -> Vec<String> {
        self.allowed.iter().map(|(s, _)| s.clone()).collect()
    }

    /// The user answered this scope with Allow All, and it has not run out.
    /// Never true for a heard scope: only the person's own scopes are kept.
    pub fn scope_allowed(&self, scope: &Scope, now_ms: u64) -> bool {
        scope.standing() && self.allowed.iter().any(|(s, until)| *s == scope.name && *until > now_ms)
    }
}

/// What `Queue::push` did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pushed {
    /// Set when the request needs no answer (its scope is allowed).
    pub outcome: Option<Outcome>,
    /// Requests pushed out to make room; their askers get a denial.
    pub dropped: Vec<String>,
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// "Always for <provider>" settles one request, as Allow; the asker keeps the answer itself.
    #[test]
    fn notch_speed_allow_always_settles_only_its_own_request() {
        assert_eq!(Choice::parse("allowAlways"), Some(Choice::AllowAlways));
        assert_eq!(Choice::AllowAlways.id(), "allowAlways");
        let mut q = Queue::default();
        let mut a = req("a", "task-1");
        a.choices = vec![Choice::Allow, Choice::Deny, Choice::AllowAlways];
        q.push(a, 0);
        q.push(req("b", "task-1"), 0);
        assert_eq!(q.answer("a", Choice::AllowAlways, 1), vec![("a".to_string(), Outcome::Allowed)]);
        assert_eq!(q.push(req("c", "task-1"), 2).outcome, None, "nothing else in the task is allowed by it");
    }

    pub(crate) fn req(id: &str, scope: &str) -> Request {
        Request {
            id: id.into(),
            source: Source::Agent,
            title: format!("Press Send ({id})"),
            detail: "It sends the email.".into(),
            app: Some("Mail".into()),
            scope: Scope::person(scope),
            choices: Request::choices(true),
            click_only: false,
        }
    }

    fn ids(q: &Queue) -> Vec<&str> {
        q.waiting().iter().map(|r| r.id.as_str()).collect()
    }

    #[test]
    fn approvals_wait_in_order_and_allow_or_deny_answers_one() {
        let mut q = Queue::new();
        for (id, scope) in [("a", "task-1"), ("b", "task-1"), ("c", "mcp:Codex")] {
            assert_eq!(q.push(req(id, scope), 0).outcome, None);
        }
        assert_eq!(ids(&q), ["a", "b", "c"], "oldest first");
        assert_eq!(q.answer("b", Choice::Allow, 1), vec![("b".to_string(), Outcome::Allowed)]);
        assert_eq!(q.answer("a", Choice::Deny, 1), vec![("a".to_string(), Outcome::Denied)]);
        assert_eq!(ids(&q), ["c"]);
        assert!(q.answer("a", Choice::Allow, 1).is_empty(), "an answered request is gone");
        // An Allow is one-time: the next request in the scope waits.
        assert_eq!(q.push(req("d", "task-1"), 2).outcome, None);
        assert_eq!(ids(&q), ["c", "d"]);
    }

    #[test]
    fn approvals_allow_all_answers_its_scope_and_later_requests_only() {
        let mut q = Queue::new();
        q.push(req("a", "task-1"), 0);
        q.push(req("x", "mcp:Codex"), 0);
        q.push(req("b", "task-1"), 0);
        let settled = q.answer("a", Choice::AllowAll, 10);
        assert_eq!(settled, vec![("a".to_string(), Outcome::Allowed), ("b".to_string(), Outcome::Allowed)]);
        assert_eq!(ids(&q), ["x"], "another scope still waits");
        // Later requests in the scope are allowed at once; other scopes still ask.
        assert_eq!(q.push(req("c", "task-1"), 20).outcome, Some(Outcome::Allowed));
        assert_eq!(q.push(req("y", "mcp:Codex"), 20).outcome, None);
        assert_eq!(ids(&q), ["x", "y"]);
        // It lasts an hour.
        assert!(q.scope_allowed(&Scope::person("task-1"), 10 + ALLOW_ALL_FOR_MS - 1));
        assert_eq!(q.push(req("d", "task-1"), 10 + ALLOW_ALL_FOR_MS).outcome, None, "after an hour Flow asks again");
    }

    #[test]
    fn approvals_payments_and_installs_always_wait() {
        let mut q = Queue::new();
        let mut pay = req("pay", "task-1");
        pay.choices = Request::choices(false);
        q.push(req("a", "task-1"), 0);
        q.push(pay.clone(), 0);
        let settled = q.answer("a", Choice::AllowAll, 0);
        assert_eq!(settled.len(), 1, "Allow All does not answer a payment");
        assert_eq!(ids(&q), ["pay"]);
        let mut later = pay.clone();
        later.id = "pay2".into();
        assert_eq!(q.push(later, 1).outcome, None, "a later payment in an allowed scope still waits");
        assert_eq!(q.answer("pay", Choice::AllowAll, 1), vec![("pay".to_string(), Outcome::Allowed)], "Allow All without the choice counts as Allow");
        assert_eq!(ids(&q), ["pay2"]);
    }

    #[test]
    fn approvals_time_out_as_a_denial_and_withdraw_quietly() {
        let mut q = Queue::new();
        q.push(req("a", "s"), 0);
        q.push(req("b", "s"), 0);
        assert_eq!(q.expire("a"), Some(Outcome::TimedOut));
        assert_eq!(q.expire("a"), None);
        assert!(!Outcome::TimedOut.allowed(), "callers treat a timeout as a denial");
        assert!(q.withdraw("b"));
        assert!(!q.withdraw("b"));
        assert!(q.waiting().is_empty());
    }

    #[test]
    fn approvals_forget_a_scope_and_make_room() {
        let mut q = Queue::new();
        q.push(req("a", "task-1"), 0);
        q.answer("a", Choice::AllowAll, 0);
        q.push(req("x", "mcp:Codex"), 0);
        q.push(req("b", "task-1"), 0);
        q.forget_scope("task-1");
        assert!(!q.scope_allowed(&Scope::person("task-1"), 1));
        q.push(req("b", "task-1"), 1);
        assert_eq!(q.forget_scope("task-1"), vec!["b".to_string()]);
        assert_eq!(ids(&q), ["x"]);
        q.answer("x", Choice::AllowAll, 1);
        q.forget_all_scopes();
        assert!(!q.scope_allowed(&Scope::person("mcp:Codex"), 2));
        for i in 0..MAX_WAITING {
            q.push(req(&format!("r{i}"), "s"), 0);
        }
        let pushed = q.push(req("last", "s"), 0);
        assert_eq!(pushed.dropped, vec!["r0".to_string()]);
        assert_eq!(q.waiting().len(), MAX_WAITING);
        // The same id again replaces the old one instead of waiting twice.
        q.push(req("last", "s"), 0);
        assert_eq!(q.waiting().iter().filter(|r| r.id == "last").count(), 1);
    }

    #[test]
    fn approvals_know_which_steps_always_wait() {
        use crate::agent::{Risk, ValidStep};
        use crate::permissions::{CustomRules, PermissionMode, Verdict, always_waits, decide};
        use crate::ui_risk::{INSTALL_REASON, SPEND_REASON, always_asks_reason};
        assert!(always_asks_reason(SPEND_REASON) && always_asks_reason(INSTALL_REASON));
        assert!(!always_asks_reason("Sending reaches other people and cannot be unsent."));
        for risk in [Risk::Install, Risk::Spend] {
            assert!(always_waits(risk));
            let step = ValidStep { title: "x".into(), tool: "handoff.install", args: vec![], risk, needs_approval: true };
            let Verdict::Pause(reason) = decide(&step, PermissionMode::Auto, &CustomRules::default()) else { panic!("pauses") };
            assert!(always_asks_reason(&reason), "{reason}");
        }
        assert!(!always_waits(Risk::Send));
    }

    #[test]
    fn approvals_wire_names() {
        for c in [Choice::Allow, Choice::Deny, Choice::AllowAll] {
            assert_eq!(Choice::parse(c.id()), Some(c));
        }
        assert_eq!(Choice::parse("maybe"), None);
        assert_eq!(Source::Mcp("Codex".into()).id(), "mcp");
        assert_eq!(Request::choices(true), [Choice::Allow, Choice::Deny, Choice::AllowAll]);
    }

    fn heard(id: &str, scope: &str) -> Request {
        Request { scope: Scope::heard(scope), ..req(id, scope) }
    }

    /// (a) The person said Allow All for a scope. A request the always-on
    /// listener heard asks again, with the same scope name, the same plan id
    /// and the same words: a standing answer never answers it.
    #[test]
    fn approvals_a_heard_request_is_never_answered_by_a_standing_answer() {
        let mut q = Queue::new();
        q.push(req("own-1", "task:plan-7"), 0);
        q.answer("own-1", Choice::AllowAll, 0);
        assert_eq!(q.push(req("own-2", "task:plan-7"), 1).outcome, Some(Outcome::Allowed), "the person's own next request is covered");
        // The same scope name and the same text, heard.
        let again = heard("heard-1", "task:plan-7");
        assert_eq!(again.title.replace("heard-1", ""), req("own-1", "task:plan-7").title.replace("own-1", ""));
        assert_eq!(q.push(again, 2).outcome, None, "a heard request waits for its own answer");
        assert_eq!(ids(&q), ["heard-1"]);
        assert!(!q.scope_allowed(&Scope::heard("task:plan-7"), 2));
        assert!(q.scope_allowed(&Scope::person("task:plan-7"), 2));
        // An Allow All the person gives now, for their own request, does not settle the heard one that waits.
        q.forget_scope("task:plan-7");
        q.push(heard("heard-2", "task:plan-7"), 3);
        q.push(req("own-3", "task:plan-7"), 3);
        assert_eq!(q.answer("own-3", Choice::AllowAll, 3), vec![("own-3".to_string(), Outcome::Allowed)]);
        assert_eq!(ids(&q), ["heard-2"], "the heard request still waits");
        // A remembered answer of any age: the same an hour less a millisecond later.
        assert_eq!(q.push(heard("heard-3", "task:plan-7"), 3 + ALLOW_ALL_FOR_MS - 1).outcome, None);
    }

    /// (b) An answer given to a heard request is never kept: it answers that
    /// one question and nothing later, heard or not.
    #[test]
    fn approvals_an_answer_to_a_heard_request_is_never_kept() {
        for choice in [Choice::Allow, Choice::AllowAll] {
            let mut q = Queue::new();
            q.push(heard("h1", "task:plan-9"), 0);
            q.push(heard("h2", "task:plan-9"), 0);
            q.push(req("own", "task:plan-9"), 0);
            // Allow All can still arrive (an old page, a command sent by hand): it counts as one Allow.
            assert_eq!(q.answer("h1", choice, 1), vec![("h1".to_string(), Outcome::Allowed)], "{choice:?} settles the one request");
            assert_eq!(ids(&q), ["h2", "own"], "{choice:?}: the next heard question and the person's own still wait");
            assert!(q.allowed_scopes().is_empty(), "{choice:?}: nothing is kept");
            assert_eq!(q.push(heard("h3", "task:plan-9"), 2).outcome, None, "{choice:?}: a later heard question asks");
            assert_eq!(q.push(req("own-2", "task:plan-9"), 2).outcome, None, "{choice:?}: a later question of the person's own asks");
        }
    }

    /// (c) A heard request offers Allow and Deny only, whatever its asker
    /// put in its choices.
    #[test]
    fn approvals_a_heard_request_offers_allow_and_deny_only() {
        let mut q = Queue::new();
        let asked = heard("h1", "task:plan-3");
        assert!(asked.offers_allow_all(), "the asker offered Allow All by mistake");
        q.push(asked, 0);
        assert_eq!(q.get("h1").unwrap().choices, vec![Choice::Allow, Choice::Deny]);
        assert!(!q.get("h1").unwrap().offers_allow_all());
        // The person's own request keeps all three.
        q.push(req("own", "task:plan-3"), 0);
        assert_eq!(q.get("own").unwrap().choices, vec![Choice::Allow, Choice::Deny, Choice::AllowAll]);
        assert!(Scope::person("x").standing() && !Scope::heard("x").standing());
        assert_ne!(Scope::person("x"), Scope::heard("x"), "the origin is part of the scope");
        assert_eq!(Scope::of(Origin::Heard, "x"), Scope::heard("x"));
    }
}
