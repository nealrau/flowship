//! Flow asks the person a question mid-task (owner: "let flow ask the user
//! questions in other tasks with A, B, C or type yourself style answers").
//! The rules are `flowship_core::ask`; this module runs them.
//!
//! `ask_person` is for a choice that is truly the person's: which of several
//! matching files, which account, a preference the request did not say. Flow
//! never asks what it can find out itself, never for permission to act (the
//! approval queue does that) and never to submit (that always asks there).
//!
//! Where it shows: the notch opens its panel on a question card (the
//! question, choices A to D in key caps, a "Type your own" field when
//! allowed) with a haptic tap when the notch's haptics are on, and the Agent
//! screen shows the same card under the task (`agent-ask` event, the front
//! question or null). Clicking a choice works any time.
//!
//! The keyboard, without taking typing from the person: the card says "Tab
//! to answer". Tab is taken only while a question waits, its card has been
//! drawn for `answer_keys::GUARD_MS`, no approval waits (approvals are
//! answered first, `answer_keys::pick`), and keyboard answers are on. It
//! reaches the key tap as `KeyEvent::OpenQuestion`; the notch page then gives
//! its card the keyboard the way its field does (`notch_typing`), so
//! FlowShip never comes forward. There A to D or 1 to 4 pick at once, typing
//! goes into the field and Return sends it, Esc skips. Answered, the
//! keyboard goes back to the person's app.
//!
//! Voice: while Flow listens during a task (`converse`), "A", "option two"
//! or a choice's own words answer it, matched on this Mac with no model.
//!
//! The wait is bounded: after `ask::WAIT_SECS` the question times out and
//! Flow is told to say what it waits for and stop. Stop ends the wait too.
//! The log says that Flow asked and how it ended, never the words.

use crate::code::tools::ToolSpec;
use flowship_core::answer_keys::{self, Front, FrontTracker, Keyboard};
use flowship_core::ask::{self as rules, Question, Reply};
use serde::Serialize;
use serde_json::{Value, json};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex, MutexGuard};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::oneshot;

/// The line in Flow's rules (task.rs `system_prompt_for`).
pub const PROMPT: &str = "Asking the person: use ask_person only for a choice that is truly theirs (which of several matching files, which account, a preference the request did not say), with 2 to 4 short options; decide everything else yourself, never ask what you can find out, never ask permission to act or to submit (Flow asks for those itself), never stop to ask whether to keep going (finish the task, or say plainly what you cannot do), and after a skip decide for yourself, or stop if it truly needs them.";

/// The step line on the Agent screen and the notch while Flow waits.
pub const STEP: &str = "Waiting for your answer";

fn spec(name: &'static str, description: &'static str, schema: Value) -> ToolSpec {
    ToolSpec { name, description, schema }
}

/// `ask_person`.
pub fn tool_specs() -> Vec<ToolSpec> {
    vec![spec(
        "ask_person",
        "Ask the person one short question with 2 to 4 short options (shown as A, B, C, D), and wait for the answer: their choice, their own typed words, or a skip. Only for a decision that is theirs; not for permission or submitting. Waits at most 5 minutes.",
        json!({ "type": "object", "properties": {
            "question": { "type": "string", "description": "The question, short and plain." },
            "options": { "type": "array", "items": { "type": "string" }, "minItems": 2, "maxItems": 4, "description": "2 to 4 short choices." },
            "allow_typed": { "type": "boolean", "description": "Offer a field to type another answer (default true)." },
            "why": { "type": "string", "description": "One line on why you need them to choose (optional)." }
        }, "required": ["question", "options"] }),
    )]
}

/// The model's input, checked (`rules::Question::new`).
pub fn parse(input: &Value) -> Result<Question, String> {
    let question = input.get("question").and_then(Value::as_str).unwrap_or_default();
    let options: Vec<String> = match input.get("options") {
        Some(Value::Array(items)) => items.iter().map(|v| v.as_str().map(str::to_string).ok_or("Each option must be text.")).collect::<Result<_, _>>()?,
        _ => return Err("ask_person needs options: a list of 2 to 4 choices.".into()),
    };
    let allow_typed = input.get("allow_typed").and_then(Value::as_bool).unwrap_or(true);
    let why = input.get("why").and_then(Value::as_str);
    Question::new(question, &options, allow_typed, why)
}

/// A question as the notch and the Agent screen show it (`agent-ask`).
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AskCard {
    pub id: String,
    pub plan_id: String,
    pub question: String,
    pub options: Vec<String>,
    pub allow_typed: bool,
    pub why: Option<String>,
    /// When it times out, in milliseconds since 1970.
    pub expires_at: u64,
    /// Tab opens it now (keyboard answers are on and no approval comes first).
    pub keys: bool,
}

struct Waiting {
    card: AskCard,
    question: Question,
    tx: Option<oneshot::Sender<Reply>>,
}

/// The questions that wait, oldest first, and the key tap's view of them.
#[derive(Default)]
pub struct Board {
    waiting: Vec<Waiting>,
    tracker: FrontTracker,
    approval_waiting: bool,
    approval: Option<Front>,
    keys_on: bool,
}

impl Board {
    fn add(&mut self, card: AskCard, question: Question) -> oneshot::Receiver<Reply> {
        let (tx, rx) = oneshot::channel();
        self.waiting.push(Waiting { card, question, tx: Some(tx) });
        rx
    }

    /// The person answered question `id`. Refused for a question that no
    /// longer waits, a choice it does not have, or typing it does not take.
    pub fn answer(&mut self, id: &str, reply: Reply) -> Result<(), String> {
        let at = self.waiting.iter().position(|w| w.card.id == id).ok_or("That question is no longer waiting.")?;
        let waiting = &self.waiting[at];
        match &reply {
            Reply::Chose(i) if *i >= waiting.question.options.len() => return Err("There is no such choice.".into()),
            Reply::Typed(_) if !waiting.question.allow_typed => return Err("This question takes one of its choices.".into()),
            _ => {}
        }
        let mut done = self.waiting.remove(at);
        if let Some(tx) = done.tx.take() {
            let _ = tx.send(reply);
        }
        Ok(())
    }

    fn remove(&mut self, id: &str) {
        self.waiting.retain(|w| w.card.id != id);
    }

    /// The front question, as shown, with whether Tab opens it.
    pub fn front_card(&self) -> Option<AskCard> {
        self.waiting.first().map(|w| AskCard { keys: self.keys_on && !self.approval_waiting, ..w.card.clone() })
    }

    /// The front question's choices, for a spoken answer.
    fn front_options(&self) -> Option<(String, Vec<String>)> {
        self.waiting.first().map(|w| (w.card.id.clone(), w.question.options.clone()))
    }

    /// What waits changed, or whether keys are on: the tracker follows the front question.
    fn update(&mut self, keys_on: bool) {
        self.keys_on = keys_on;
        let front = self.waiting.first().filter(|_| keys_on).map(|w| w.card.id.clone());
        self.tracker.update(front.as_deref().map(|id| (id, Keyboard::Question)));
    }

    /// The page drew question `id`'s card at `now_ms`: its guard starts.
    pub fn seen(&mut self, id: &str, now_ms: u64) {
        self.tracker.seen(id, now_ms);
    }

    /// What the key tap answers: an approval first, else the front question.
    pub fn keys_front(&self) -> Option<Front> {
        answer_keys::pick(self.approval_waiting, self.approval, self.tracker.front())
    }

    /// Tab with `ticket`: the question it opens, if that is still the front one and no approval came first.
    pub fn opens(&self, ticket: u64) -> Option<String> {
        if self.approval_waiting {
            return None;
        }
        self.tracker.id_for(ticket).filter(|(_, f)| f.keyboard == Keyboard::Question).map(|(id, _)| id.to_string())
    }
}

static BOARD: LazyLock<Mutex<Board>> = LazyLock::new(|| Mutex::new(Board::default()));
static SEQ: AtomicU64 = AtomicU64::new(0);

fn board() -> MutexGuard<'static, Board> {
    BOARD.lock().unwrap_or_else(|p| p.into_inner())
}

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// Keyboard answers are on (Settings, Agent: the same switch as Tab to allow).
fn keys_on(app: &AppHandle) -> bool {
    app.try_state::<crate::state::AppState>().is_none_or(|s| s.settings.get().ghost.answer_keys)
}

/// The front question to the pages, and what the keys answer to the key tap.
fn publish(app: &AppHandle) {
    let on = keys_on(app);
    let (card, front) = {
        let mut b = board();
        b.update(on);
        (b.front_card(), b.keys_front())
    };
    crate::platform::set_answer_front(front);
    if let Err(e) = app.emit("agent-ask", &card) {
        log::warn!("ask: could not send the question: {e}");
    }
}

/// The approval queue's front changed (approvals.rs): approvals are answered first.
pub fn approval_front(waiting: bool, front: Option<Front>) {
    let keys = {
        let mut b = board();
        b.approval_waiting = waiting;
        b.approval = front;
        b.keys_front()
    };
    crate::platform::set_answer_front(keys);
}

/// Waits for the answer, the timeout or Stop, whichever comes first.
pub async fn wait_for(rx: oneshot::Receiver<Reply>, stop: &AtomicBool, wait: Duration) -> Reply {
    tokio::select! {
        reply = rx => reply.unwrap_or(Reply::Skipped),
        () = tokio::time::sleep(wait) => Reply::TimedOut,
        () = async { while !stop.load(Ordering::SeqCst) { tokio::time::sleep(Duration::from_millis(100)).await; } } => Reply::Stopped,
    }
}

/// Runs `ask_person` for task `plan_id`: what the model hears, and whether the call failed.
pub async fn call(app: &AppHandle, plan_id: &str, input: &Value, stop: &AtomicBool) -> (String, bool) {
    let question = match parse(input) {
        Ok(q) => q,
        Err(e) => return (e, true),
    };
    if crate::course_test::question(&question.question) {
        // The interaction course answers for the person: a skip, so Flow decides for itself.
        return (rules::reply_text(&question, &Reply::Skipped), false);
    }
    let id = format!("ask-{}", SEQ.fetch_add(1, Ordering::SeqCst) + 1);
    let wait = Duration::from_secs(rules::WAIT_SECS);
    let card = AskCard {
        id: id.clone(),
        plan_id: plan_id.to_string(),
        question: question.question.clone(),
        options: question.options.clone(),
        allow_typed: question.allow_typed,
        why: question.why.clone(),
        expires_at: now_ms() + wait.as_millis() as u64,
        keys: false,
    };
    let rx = board().add(card, question.clone());
    log::info!("ask: Flow asked the person ({} choices{})", question.options.len(), if question.allow_typed { ", typing allowed" } else { "" });
    publish(app);
    crate::notch::feel_question(app);
    let reply = wait_for(rx, stop, wait).await;
    board().remove(&id);
    publish(app);
    let how = match &reply {
        Reply::Chose(_) => "chose",
        Reply::Typed(_) => "typed",
        Reply::Skipped => "skipped",
        Reply::TimedOut => "timed out",
        Reply::Stopped => "stopped",
    };
    log::info!("ask: the question ended ({how})");
    (rules::reply_text(&question, &reply), reply == Reply::Stopped)
}

/// Tab opened the front question (`KeyEvent::OpenQuestion`): the notch's card takes the keyboard.
pub fn open_from_key(app: &AppHandle, ticket: u64) {
    // A key answer never pairs with an Esc before or after it for the double-Esc stop.
    crate::escape::question_answered();
    let Some(id) = board().opens(ticket) else {
        log::info!("ask: a Tab press opened nothing (the question changed)");
        return;
    };
    log::info!("ask: Tab opened the question");
    let _ = app.emit("agent-ask-keys", id);
}

/// What the person said while Flow listens: true when it answered the front question (`rules::spoken_choice`).
pub fn spoken(app: &AppHandle, text: &str) -> bool {
    let Some((id, options)) = board().front_options() else { return false };
    let wake_word = app.try_state::<crate::state::AppState>().map(|s| s.settings.get().wake_word).unwrap_or_default();
    let Some(choice) = rules::spoken_choice(text, &options, crate::brand::assistant_name(), &wake_word) else { return false };
    log::info!("ask: answered by voice");
    let answered = board().answer(&id, Reply::Chose(choice)).is_ok();
    if answered {
        publish(app);
    }
    answered
}

/// Every waiting question goes unanswered (`crate::emergency`): its task is stopping.
pub fn clear(app: &AppHandle) {
    {
        let mut b = board();
        if b.waiting.is_empty() {
            return;
        }
        for mut w in std::mem::take(&mut b.waiting) {
            if let Some(tx) = w.tx.take() {
                let _ = tx.send(Reply::Stopped);
            }
        }
    }
    publish(app);
}

/// The person answered from the notch or the Agent screen: a choice, typed words, or a skip.
#[tauri::command]
pub fn agent_ask_answer(app: AppHandle, id: String, choice: Option<usize>, text: Option<String>, skip: Option<bool>) -> Result<(), String> {
    let reply = match (choice, text, skip.unwrap_or(false)) {
        (_, _, true) => Reply::Skipped,
        (Some(i), _, false) => Reply::Chose(i),
        (None, Some(t), false) => Reply::Typed(rules::typed(&t).ok_or("Type an answer first.")?),
        (None, None, false) => return Err("Choose an answer.".into()),
    };
    board().answer(&id, reply)?;
    publish(&app);
    Ok(())
}

/// The notch drew question `id`'s card: Tab waits out its guard from now.
#[tauri::command]
pub fn agent_ask_seen(id: String) {
    let front = {
        let mut b = board();
        b.seen(&id, crate::platform::clock_ms());
        b.keys_front()
    };
    crate::platform::set_answer_front(front);
}

/// The front question now, for a page that opens while one waits.
#[tauri::command]
pub fn agent_ask_now() -> Option<AskCard> {
    board().front_card()
}

#[cfg(test)]
mod tests {
    use super::*;
    use flowship_core::answer_keys::{GUARD_MS, Key, decide};

    fn card(id: &str, typed: bool) -> (AskCard, Question) {
        let q = Question::new("Which file?", &["a.pdf".to_string(), "b.pdf".to_string(), "c.pdf".to_string()], typed, None).unwrap();
        (AskCard { id: id.into(), plan_id: "p".into(), question: q.question.clone(), options: q.options.clone(), allow_typed: typed, why: None, expires_at: 0, keys: false }, q)
    }

    fn run<F: std::future::Future<Output = ()>>(body: F) {
        let rt = tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap();
        rt.block_on(async { tokio::time::timeout(Duration::from_secs(10), body).await.expect("the test finished in time") });
    }

    #[test]
    fn ask_person_parses_the_models_input() {
        let q = parse(&json!({ "question": "Which account?", "options": ["Work", "Personal"], "why": "Both are signed in." })).unwrap();
        assert_eq!((q.question.as_str(), q.options.len(), q.allow_typed, q.why.as_deref()), ("Which account?", 2, true, Some("Both are signed in.")));
        assert!(!parse(&json!({ "question": "Which?", "options": ["A", "B"], "allow_typed": false })).unwrap().allow_typed);
        assert!(parse(&json!({ "question": "Which?" })).is_err(), "no options");
        assert!(parse(&json!({ "question": "Which?", "options": "A or B" })).is_err());
        assert!(parse(&json!({ "question": "Which?", "options": ["A", 2] })).is_err());
        assert!(parse(&json!({ "question": "Which?", "options": ["A", "B", "C", "D", "E"] })).is_err());
        assert!(parse(&json!({ "options": ["A", "B"] })).is_err(), "no question");
        let specs = tool_specs();
        assert_eq!(specs.len(), 1);
        assert_eq!(specs[0].name, "ask_person");
        assert_eq!(specs[0].schema["required"], json!(["question", "options"]));
    }

    #[test]
    fn ask_person_takes_only_real_answers_and_tells_the_model() {
        run(async {
            let mut b = Board::default();
            let (c, q) = card("q1", false);
            let rx = b.add(c, q.clone());
            assert!(b.answer("q1", Reply::Chose(3)).is_err(), "there is no D");
            assert!(b.answer("q1", Reply::Typed("x".into())).is_err(), "this one takes a choice");
            assert!(b.answer("nope", Reply::Chose(0)).is_err());
            b.answer("q1", Reply::Chose(1)).unwrap();
            assert!(b.front_card().is_none());
            let reply = wait_for(rx, &AtomicBool::new(false), Duration::from_secs(5)).await;
            assert_eq!(rules::reply_text(&q, &reply), "The person chose B: b.pdf");
            assert!(b.answer("q1", Reply::Chose(1)).is_err(), "answered once");
        });
    }

    #[test]
    fn ask_person_times_out_and_stops() {
        run(async {
            let (_tx, rx) = oneshot::channel::<Reply>();
            assert_eq!(wait_for(rx, &AtomicBool::new(false), Duration::from_millis(30)).await, Reply::TimedOut);
            let (_tx, rx) = oneshot::channel::<Reply>();
            assert_eq!(wait_for(rx, &AtomicBool::new(true), Duration::from_secs(5)).await, Reply::Stopped);
            let (tx, rx) = oneshot::channel::<Reply>();
            drop(tx);
            assert_eq!(wait_for(rx, &AtomicBool::new(false), Duration::from_secs(5)).await, Reply::Skipped, "a question taken away is a skip");
        });
        assert_eq!(rules::WAIT_SECS, 300);
    }

    #[test]
    fn ask_person_tab_waits_for_the_drawn_card_its_guard_and_any_approval() {
        let mut b = Board::default();
        let (c, q) = card("q1", true);
        let _rx = b.add(c, q);
        b.update(true);
        assert_eq!(b.keys_front(), None, "the card is not drawn yet");
        b.seen("q1", 1_000);
        let front = b.keys_front().unwrap();
        assert_eq!(front.keyboard, Keyboard::Question);
        assert_eq!(decide(Some(front), false, Key::Tab, false, 1_000 + GUARD_MS - 1), answer_keys::Decision::Pass);
        assert_eq!(decide(Some(front), false, Key::Tab, false, 1_000 + GUARD_MS), answer_keys::Decision::Answer { ticket: front.ticket, answer: answer_keys::Answer::Open });
        assert_eq!(b.opens(front.ticket).as_deref(), Some("q1"));
        assert!(b.front_card().unwrap().keys, "the card says Tab to answer");
        // An approval arrives: it takes the keys, and the question's ticket opens nothing until it is answered.
        let approval = Front { ticket: 50, since_ms: 2_000, keyboard: Keyboard::Tab };
        b.approval_waiting = true;
        b.approval = Some(approval);
        assert_eq!(b.keys_front(), Some(approval));
        assert_eq!(b.opens(front.ticket), None);
        assert!(!b.front_card().unwrap().keys);
        b.approval_waiting = false;
        b.approval = None;
        assert_eq!(b.keys_front(), Some(front), "the question is back, with the guard it already served");
        // Keyboard answers off: no key opens it.
        b.update(false);
        assert_eq!(b.keys_front(), None);
        assert!(!b.front_card().unwrap().keys);
    }
}
