//! The provider-neutral tool loop (D32). A `Conversation` (Anthropic or an
//! OpenAI-compatible service) sends the transcript and returns the model's
//! turn; the loop runs reads on its own, asks the user before each write,
//! edit, and command, and reports everything as 'code-event's. The window
//! answers later requests itself once the user chose "Allow all edits this
//! session" or "Always allow this command"; the model is told when that
//! happens (`rules::allowance_line`). Only the task, the files the model
//! reads through tools, and tool results are ever sent to the provider.

use super::events::{CodeEvent, Usage};
use super::tools::{self, Prepared, WriteOp};
use futures_util::future::BoxFuture;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tokio::sync::{oneshot, watch};

pub const MAX_TOOL_CALLS: usize = 25;
pub const COMMAND_TIMEOUT: Duration = Duration::from_secs(120);
/// A safety net for models that keep going without tools or results.
const MAX_TURNS: usize = 40;

#[derive(Clone, Debug)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    /// The arguments, or the raw text when it was not a valid JSON object.
    pub input: Result<Value, String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stop {
    EndTurn,
    ToolUse,
    /// The reply hit its length limit (a tool call may be cut off).
    MaxTokens,
    /// The conversation no longer fits the model's context window.
    ContextFull,
    /// The model or a safety classifier declined; the category when known.
    Refusal(Option<String>),
    /// The provider paused a long turn; sending the transcript again resumes it.
    Pause,
}

pub struct ModelTurn {
    pub tool_calls: Vec<ToolCall>,
    pub stop: Stop,
    pub usage: Usage,
    /// The model that produced this turn, as the provider's reply names it
    /// (None when the reply does not say). Read every turn, so a later decline
    /// names the model that actually answered it.
    pub model: Option<String>,
    /// The reply itself says the provider's fallback model answered
    /// (Anthropic: a `fallback` block, or a `fallback_message` entry in
    /// `usage.iterations`, which sticky turns carry too). A model name that
    /// differs from the one asked is not enough: an alias is answered under
    /// its full id.
    pub fell_back: bool,
    /// How long the turn took (Agent speed).
    pub timing: super::timing::TurnTiming,
}

impl ModelTurn {
    /// A turn whose reply named no model and no fallback (scripted turns in tests).
    #[cfg(test)]
    pub fn plain(tool_calls: Vec<ToolCall>, stop: Stop, usage: Usage) -> ModelTurn {
        ModelTurn { tool_calls, stop, usage, model: None, fell_back: false, timing: Default::default() }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolResult {
    pub id: String,
    pub content: String,
    pub is_error: bool,
}

impl ToolResult {
    pub fn error(id: &str, content: impl Into<String>) -> ToolResult {
        ToolResult { id: id.to_string(), content: content.into(), is_error: true }
    }
}

/// Where assistant text goes as it becomes ready.
pub type TextSink<'a> = dyn Fn(&str) + Send + Sync + 'a;

/// A tool call that is whole while the reply may still stream (Agent speed):
/// its block closed with a valid input and a later block started, or the reply
/// stopped and said why. `stop` and `last` are what the turn's gate needs.
#[derive(Clone, Debug)]
pub struct Early {
    pub call: ToolCall,
    /// The turn's stop when it is known (the last call), else `Stop::ToolUse`.
    pub stop: Stop,
    /// The last call of the reply.
    pub last: bool,
}

/// Where whole tool calls go as the reply streams, in the reply's order.
pub type CallSink<'a> = dyn Fn(Early) + Send + Sync + 'a;

/// The calls of a finished turn that did not go out while it streamed, in
/// order, each with the turn's stop and whether it is the last. Together with
/// the ones already sent, every call of the turn goes out once, in order.
pub fn rest_of(calls: &[ToolCall], stop: &Stop, sent: &[String]) -> Vec<Early> {
    let count = calls.len();
    calls
        .iter()
        .enumerate()
        .filter(|(_, c)| !sent.contains(&c.id))
        .map(|(i, c)| Early { call: c.clone(), stop: stop.clone(), last: i + 1 == count })
        .collect()
}

pub trait Conversation: Send {
    /// Sends the transcript so far and returns the model's next turn. Text
    /// is passed to `on_text` paragraph by paragraph as it arrives.
    fn next<'a>(&'a mut self, on_text: &'a TextSink<'a>) -> BoxFuture<'a, Result<ModelTurn, String>>;
    /// Adds the results of the last turn's tool calls, in the same order.
    fn add_results(&mut self, results: Vec<ToolResult>);
}

/// Splits streamed text into paragraphs for the terminal. Each event is shown
/// as its own line, so paragraphs after the first in a block start with a
/// newline to keep the blank line between them.
#[derive(Default)]
pub struct Paragraphs {
    buf: String,
    block: Option<usize>,
    said: bool,
}

impl Paragraphs {
    pub fn push(&mut self, block: usize, text: &str, sink: &TextSink<'_>) {
        if self.block != Some(block) {
            self.flush(sink);
            self.block = Some(block);
            self.said = false;
        }
        self.buf.push_str(text);
        while let Some(at) = self.buf.find("\n\n") {
            let paragraph = self.buf[..at].to_string();
            self.buf.drain(..at + 2);
            self.say(&paragraph, sink);
        }
    }

    /// The paragraph being written now, so far (Agent speed: shown as it streams).
    pub fn current(&self) -> &str {
        &self.buf
    }

    /// The block is complete: show what is left of it.
    pub fn end(&mut self, block: usize, sink: &TextSink<'_>) {
        if self.block == Some(block) {
            self.flush(sink);
            self.block = None;
        }
    }

    pub fn flush(&mut self, sink: &TextSink<'_>) {
        let rest = std::mem::take(&mut self.buf);
        self.say(&rest, sink);
    }

    fn say(&mut self, paragraph: &str, sink: &TextSink<'_>) {
        if paragraph.trim().is_empty() {
            return;
        }
        if self.said {
            sink(&format!("\n{paragraph}"));
        } else {
            sink(paragraph);
        }
        self.said = true;
    }
}

/// The user's answer to one request. `always`: they chose to allow this kind
/// of request for the rest of the session, so the window answers later ones
/// itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Answer {
    pub allow: bool,
    pub always: bool,
}

/// Permission answers for one session, and its stop switch. Each answer
/// applies to one request; the window keeps any "always" choice and answers
/// later requests itself, and the broker remembers which kinds of request the
/// model was already told about.
pub struct Broker {
    pending: Mutex<HashMap<String, oneshot::Sender<Answer>>>,
    stop: watch::Sender<bool>,
    /// Kinds of request the model was told run without asking ("edit_file", "run_command:pnpm test").
    told: Mutex<std::collections::HashSet<String>>,
}

impl Default for Broker {
    fn default() -> Broker {
        Broker { pending: Mutex::default(), stop: watch::channel(false).0, told: Mutex::default() }
    }
}

impl Broker {
    fn pending(&self) -> MutexGuard<'_, HashMap<String, oneshot::Sender<Answer>>> {
        self.pending.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// True the first time an allowance of this kind is seen, so the model is told once.
    fn first_allowance(&self, kind: &str) -> bool {
        self.told.lock().unwrap_or_else(|p| p.into_inner()).insert(kind.to_string())
    }

    pub fn is_stopped(&self) -> bool {
        *self.stop.borrow()
    }

    /// Resolves once the session is stopped.
    pub async fn stopped(&self) {
        let mut rx = self.stop.subscribe();
        let _ = rx.wait_for(|stopped| *stopped).await;
    }

    /// Stops the session; questions still open are answered "no".
    pub fn stop(&self) {
        self.stop.send_replace(true);
        self.pending().clear();
    }

    /// Opens a question. Register before announcing it, so a quick answer is not lost.
    fn register(&self, request_id: &str) -> oneshot::Receiver<Answer> {
        let (tx, rx) = oneshot::channel();
        self.pending().insert(request_id.to_string(), tx);
        rx
    }

    /// A one-time answer (tests answer this way; the window sends `answer`).
    #[cfg(test)]
    pub fn respond(&self, request_id: &str, allow: bool) -> Result<(), String> {
        self.answer(request_id, Answer { allow, always: false })
    }

    /// The answer, with whether the user chose to allow this kind of request for the session.
    pub fn answer(&self, request_id: &str, answer: Answer) -> Result<(), String> {
        let gone = || "That request is no longer waiting for an answer.".to_string();
        let tx = self.pending().remove(request_id).ok_or_else(gone)?;
        tx.send(answer).map_err(|_| gone())
    }

    /// The user's answer, or None when the session stops first.
    async fn wait(&self, answer: oneshot::Receiver<Answer>) -> Option<Answer> {
        tokio::select! {
            allowed = answer => allowed.ok(),
            _ = self.stopped() => None,
        }
    }
}

pub struct Session {
    /// The project folder, resolved.
    pub root: PathBuf,
    pub windows: bool,
    pub broker: Arc<Broker>,
    pub emit: Arc<dyn Fn(CodeEvent) + Send + Sync>,
    pub max_tool_calls: usize,
    pub command_timeout: Duration,
    /// The provider's name and the model, for a plain message if the model declines.
    pub provider: String,
    pub model: String,
}

#[derive(Debug, PartialEq, Eq)]
pub enum End {
    Done(Usage),
    Failed(String),
    Stopped,
}

/// What the model is told about its job. Fixed for the whole session, so the
/// prompt cache and earlier thinking stay valid.
pub fn system_prompt(project: &str, windows: bool) -> String {
    let system = if windows { "Windows" } else { "macOS" };
    let app = crate::brand::app_name();
    format!(
        "You are the coding agent in {app}'s Code mode, working in the user's project folder \"{project}\" on {system}. \
The user spoke the task aloud, so it may be loosely worded; work out what they mean from the project itself.

How to work:
- Look before you change anything: use list_dir, glob, grep, and read_file to understand the code involved. Reading never needs the user's OK.
- Make the smallest change that does the job, in the project's existing style. Do not add features the task did not ask for.
- Use edit_file for changes to existing files: old_string must match the file's current text exactly and appear exactly once. Use write_file for new files.
- Each write_file, edit_file, and run_command needs the user's OK, unless the user chose to allow that kind of request for the rest of this session; a result tells you when they did. If the user denies one, do not ask for the same thing again; take another approach or say what you need.
- Use run_command to run tests, builds, or linters when they help confirm the work. Commands run in the project folder with no input and stop after 120 seconds.
- Paths are relative to the project folder. Files outside it, the .git folder, and secret files such as .env are not available.

How to talk to the user:
- Before your first tool call, say in one short sentence what you are going to do.
- When you finish, say what you changed and how you checked it, in a few short sentences, and mention anything the user should check themselves.
- Use plain words and no emojis.

{}",
        super::rules::flow_rules(super::rules::Sender::Code)
    )
}

fn fail(s: &Session, message: String) -> End {
    (s.emit)(CodeEvent::Error { message: message.clone() });
    End::Failed(message)
}

/// Runs the session to its end. Every outcome is also reported as an event,
/// except a stop, which the user asked for.
pub async fn run(conversation: &mut dyn Conversation, s: &Session) -> End {
    use super::declines::Judgement;
    let mut usage = Usage::default();
    let mut calls = 0usize;
    // The model that answered the latest turn, as its reply says.
    let mut answering = super::declines::Answering::new(&s.model);
    // What the model said this turn, to tell a decline written as text from an answer.
    let said = Mutex::new(String::new());
    let say = |text: &str| {
        let mut turn_text = said.lock().unwrap_or_else(|p| p.into_inner());
        turn_text.push_str(text);
        turn_text.push('\n');
        (s.emit)(CodeEvent::AssistantText { text: text.to_string() })
    };
    for _ in 0..MAX_TURNS {
        if s.broker.is_stopped() {
            return End::Stopped;
        }
        said.lock().unwrap_or_else(|p| p.into_inner()).clear();
        let turn = tokio::select! {
            turn = conversation.next(&say) => turn,
            _ = s.broker.stopped() => return End::Stopped,
        };
        let turn = match turn {
            Ok(turn) => turn,
            Err(message) => return fail(s, message),
        };
        usage += turn.usage;
        // Name the model that answered this turn; say so when the provider says its fallback answered.
        if let Some(line) = answering.update(&s.provider, turn.model.as_deref(), turn.fell_back) {
            say(&line);
        }
        match &turn.stop {
            Stop::ContextFull => return fail(s, "The conversation grew past what the model can hold. Start a new session with a smaller task.".into()),
            Stop::Pause if turn.tool_calls.is_empty() => continue,
            _ => {}
        }
        // A decline ends the session plainly; nothing is asked again in other words (idea 5).
        let words = said.lock().unwrap_or_else(|p| p.into_inner()).clone();
        match super::declines::judge(&turn.stop, &turn.tool_calls, &words, calls > 0, &s.provider, answering.model()) {
            Judgement::Declined(message) | Judgement::Nothing(message) => return fail(s, message),
            Judgement::Partial(message) => say(&message),
            Judgement::Fine => {}
        }
        if turn.tool_calls.is_empty() {
            if turn.stop == Stop::MaxTokens {
                say("(The reply reached its length limit.)");
            }
            (s.emit)(CodeEvent::Done { usage: Some(usage) });
            return End::Done(usage);
        }
        let mut results = Vec::with_capacity(turn.tool_calls.len());
        for call in &turn.tool_calls {
            if turn.stop == Stop::MaxTokens {
                results.push(ToolResult::error(&call.id, "This tool call was cut off at the length limit before it was complete, so it did not run. Try a smaller step."));
                continue;
            }
            if calls >= s.max_tool_calls {
                results.push(ToolResult::error(&call.id, format!("Not run: this session reached its limit of {} tool calls.", s.max_tool_calls)));
                continue;
            }
            calls += 1;
            match handle(call, s, format!("r{calls}")).await {
                Some(result) => results.push(ToolResult { content: super::rules::cap_result(result.content), ..result }),
                None => return End::Stopped,
            }
        }
        conversation.add_results(results);
        if calls >= s.max_tool_calls {
            say(&format!("{} stopped this session after {} tool calls. Start a new session to keep going.", crate::brand::app_name(), s.max_tool_calls));
            (s.emit)(CodeEvent::Done { usage: Some(usage) });
            return End::Done(usage);
        }
    }
    fail(s, "The session went on for many turns without finishing, so it was stopped.".into())
}

/// Runs one tool call. None when the session is stopped meanwhile.
async fn handle(call: &ToolCall, s: &Session, request_id: String) -> Option<ToolResult> {
    let input = match &call.input {
        Ok(input) => input.clone(),
        // Eagerly streamed input can arrive broken; the model gets it back to retry.
        Err(raw) => return Some(ToolResult::error(&call.id, json!({ "INVALID_JSON": raw }).to_string())),
    };
    match tools::prepare(&s.root, &call.name, &input) {
        Prepared::Answer { message, is_error } => {
            if is_error {
                (s.emit)(CodeEvent::ToolResult { id: request_id, ok: false, output: format!("{}: {message}", call.name) });
            }
            Some(ToolResult { id: call.id.clone(), content: message, is_error })
        }
        Prepared::Read { summary, path, op } => {
            (s.emit)(CodeEvent::ToolRequest { id: request_id.clone(), tool: call.name.clone(), summary, command: None, path, diff: None, risk: "read".into() });
            let root = s.root.clone();
            let result = tauri::async_runtime::spawn_blocking(move || tools::run_read(&root, &op)).await.unwrap_or_else(|_| Err("The read stopped unexpectedly.".into()));
            let (ok, output) = match result {
                Ok(text) => (true, text),
                Err(text) => (false, text),
            };
            (s.emit)(CodeEvent::ToolResult { id: request_id, ok, output: output.clone() });
            Some(ToolResult { id: call.id.clone(), content: output, is_error: !ok })
        }
        Prepared::Ask { summary, path, command, diff, op } => {
            let answer = s.broker.register(&request_id);
            // What an "always" choice covers, as the window keeps it: the tool for writes and edits, the exact command for commands.
            let kind = match &command {
                Some(c) => format!("{}:{c}", call.name),
                None => call.name.clone(),
            };
            let allowance = super::rules::allowance_line(&call.name, command.as_deref());
            (s.emit)(CodeEvent::ToolRequest { id: request_id.clone(), tool: call.name.clone(), summary, command, path, diff, risk: "change".into() });
            let answer = s.broker.wait(answer).await?;
            if !answer.allow {
                (s.emit)(CodeEvent::ToolResult { id: request_id, ok: false, output: "Denied by you.".into() });
                return Some(ToolResult::error(&call.id, "Denied by the user."));
            }
            // From here on the window answers this kind of request itself: the model is told, once.
            let told = answer.always && s.broker.first_allowance(&kind);
            let (ok, output, is_error) = match op {
                WriteOp::Command { command } => {
                    let outcome = tokio::select! {
                        outcome = tools::run_command(&s.root, &command, s.windows, s.command_timeout) => outcome,
                        _ = s.broker.stopped() => return None,
                    };
                    // A command that fails still ran; its output is the result.
                    (outcome.ok, outcome.output, false)
                }
                write => {
                    let root = s.root.clone();
                    match tauri::async_runtime::spawn_blocking(move || tools::apply_write(&root, &write)).await {
                        Ok(Ok(message)) => (true, message, false),
                        Ok(Err(message)) => (false, message, true),
                        Err(_) => (false, "The change stopped unexpectedly.".to_string(), true),
                    }
                }
            };
            (s.emit)(CodeEvent::ToolResult { id: request_id, ok, output: output.clone() });
            let content = if told { format!("{output}\n\n({allowance})") } else { output };
            Some(ToolResult { id: call.id.clone(), content, is_error })
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::collections::VecDeque;

    /// One scripted turn: the text said, the calls made (id, tool, input), and why it stopped.
    type Turn = (Vec<String>, Vec<(String, String, Value)>, Stop);
    type TurnSpec<'a> = (Vec<&'a str>, Vec<(&'a str, &'a str, Value)>, Stop);

    /// A scripted model: each turn says some text and makes some tool calls.
    /// `answered` gives, turn by turn, the model the reply names and whether
    /// it says a fallback ran (none: the reply names no model).
    pub struct Scripted {
        pub turns: VecDeque<Turn>,
        pub results: Arc<Mutex<Vec<Vec<ToolResult>>>>,
        pub answered: VecDeque<(Option<String>, bool)>,
    }

    impl Scripted {
        pub fn new(turns: Vec<TurnSpec<'_>>) -> Scripted {
            let turns = turns
                .into_iter()
                .map(|(text, calls, stop)| {
                    let text = text.into_iter().map(str::to_string).collect();
                    let calls = calls.into_iter().map(|(id, name, input)| (id.to_string(), name.to_string(), input)).collect();
                    (text, calls, stop)
                })
                .collect();
            Scripted { turns, results: Arc::default(), answered: VecDeque::new() }
        }
    }

    impl Conversation for Scripted {
        fn next<'a>(&'a mut self, on_text: &'a TextSink<'a>) -> BoxFuture<'a, Result<ModelTurn, String>> {
            Box::pin(async move {
                let (text, calls, stop) = self.turns.pop_front().ok_or("The script ran out.")?;
                for t in text {
                    on_text(&t);
                }
                let tool_calls = calls.into_iter().map(|(id, name, input)| ToolCall { id, name, input: Ok(input) }).collect();
                let (model, fell_back) = self.answered.pop_front().unwrap_or((None, false));
                Ok(ModelTurn { tool_calls, stop, usage: Usage::new(100, 10), model, fell_back, timing: Default::default() })
            })
        }
        fn add_results(&mut self, results: Vec<ToolResult>) {
            self.results.lock().unwrap().push(results);
        }
    }

    pub struct Fixture {
        pub root: PathBuf,
        pub events: Arc<Mutex<Vec<CodeEvent>>>,
        pub broker: Arc<Broker>,
    }

    impl Fixture {
        pub fn new() -> Fixture {
            let root = std::env::temp_dir().join(format!("flowship-code-session-{}", crate::db::new_id()));
            std::fs::create_dir_all(root.join("src")).unwrap();
            let root = std::fs::canonicalize(&root).unwrap();
            std::fs::write(root.join("src/lib.rs"), "pub fn answer() -> u32 {\n    41\n}\n").unwrap();
            Fixture { root, events: Arc::default(), broker: Arc::new(Broker::default()) }
        }

        pub fn session(&self, max_tool_calls: usize) -> Session {
            let events = self.events.clone();
            Session {
                root: self.root.clone(),
                windows: false,
                broker: self.broker.clone(),
                emit: Arc::new(move |e| events.lock().unwrap().push(e)),
                max_tool_calls,
                command_timeout: Duration::from_secs(10),
                provider: "Groq".into(),
                model: "qwen/qwen3.8-27b".into(),
            }
        }

        pub fn events(&self) -> Vec<CodeEvent> {
            self.events.lock().unwrap().clone()
        }

        /// Waits until the session asks something, and returns the request id.
        fn wait_for_request(&self) -> String {
            let started = std::time::Instant::now();
            loop {
                let found = self.events().into_iter().find_map(|e| match e {
                    CodeEvent::ToolRequest { id, risk, .. } if risk == "change" => Some(id),
                    _ => None,
                });
                if let Some(id) = found {
                    return id;
                }
                assert!(started.elapsed() < Duration::from_secs(5), "the session never asked");
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    fn edit_script() -> Scripted {
        Scripted::new(vec![
            (vec!["I will fix the answer."], vec![("toolu_1", "read_file", json!({"path": "src/lib.rs"}))], Stop::ToolUse),
            (vec![], vec![("toolu_2", "edit_file", json!({"path": "src/lib.rs", "old_string": "41", "new_string": "42"}))], Stop::ToolUse),
            (vec!["Done. answer() now returns 42."], vec![], Stop::EndTurn),
        ])
    }

    fn spawn(f: &Fixture, mut script: Scripted) -> tauri::async_runtime::JoinHandle<End> {
        let session = f.session(MAX_TOOL_CALLS);
        tauri::async_runtime::spawn(async move { run(&mut script, &session).await })
    }

    #[test]
    fn reads_run_alone_and_an_allowed_edit_is_written() {
        let f = Fixture::new();
        let script = edit_script();
        let results = script.results.clone();
        let handle = spawn(&f, script);
        let id = f.wait_for_request();
        assert_eq!(std::fs::read_to_string(f.root.join("src/lib.rs")).unwrap(), "pub fn answer() -> u32 {\n    41\n}\n", "nothing is written before the OK");
        f.broker.respond(&id, true).unwrap();
        let end = tauri::async_runtime::block_on(handle).unwrap();
        assert_eq!(end, End::Done(Usage::new(300, 30)));
        assert_eq!(std::fs::read_to_string(f.root.join("src/lib.rs")).unwrap(), "pub fn answer() -> u32 {\n    42\n}\n");

        let events = f.events();
        assert_eq!(events[0], CodeEvent::AssistantText { text: "I will fix the answer.".into() });
        assert!(matches!(&events[1], CodeEvent::ToolRequest { id, risk, path, .. } if id == "r1" && risk == "read" && path.as_deref() == Some("src/lib.rs")));
        assert!(matches!(&events[2], CodeEvent::ToolResult { id, ok: true, output } if id == "r1" && output.contains("41")));
        match &events[3] {
            CodeEvent::ToolRequest { id, tool, risk, diff, .. } => {
                assert_eq!((id.as_str(), tool.as_str(), risk.as_str()), ("r2", "edit_file", "change"));
                assert!(diff.as_deref().unwrap().contains("-    41\n+    42\n"));
            }
            other => panic!("expected the edit request, got {other:?}"),
        }
        assert!(matches!(&events[4], CodeEvent::ToolResult { ok: true, output, .. } if output.starts_with("Edited src/lib.rs")));
        assert_eq!(events[5], CodeEvent::AssistantText { text: "Done. answer() now returns 42.".into() });
        assert_eq!(events[6], CodeEvent::Done { usage: Some(Usage::new(300, 30)) });

        let results = results.lock().unwrap();
        assert_eq!(results[0][0].id, "toolu_1");
        assert!(results[0][0].content.contains("41") && !results[0][0].is_error);
        assert_eq!(results[1][0], ToolResult { id: "toolu_2".into(), content: "Edited src/lib.rs (+1 -1).".into(), is_error: false });
    }

    #[test]
    fn a_denied_edit_tells_the_model_and_changes_nothing() {
        let f = Fixture::new();
        let script = edit_script();
        let results = script.results.clone();
        let handle = spawn(&f, script);
        let id = f.wait_for_request();
        f.broker.respond(&id, false).unwrap();
        assert!(f.broker.respond(&id, true).is_err(), "each answer counts once");
        tauri::async_runtime::block_on(handle).unwrap();
        assert_eq!(std::fs::read_to_string(f.root.join("src/lib.rs")).unwrap(), "pub fn answer() -> u32 {\n    41\n}\n");
        let results = results.lock().unwrap();
        assert_eq!(results[1][0], ToolResult { id: "toolu_2".into(), content: "Denied by the user.".into(), is_error: true });
        assert!(f.events().contains(&CodeEvent::ToolResult { id: "r2".into(), ok: false, output: "Denied by you.".into() }));
    }

    #[test]
    fn stopping_while_waiting_ends_quietly() {
        let f = Fixture::new();
        let handle = spawn(&f, edit_script());
        let id = f.wait_for_request();
        f.broker.stop();
        assert_eq!(tauri::async_runtime::block_on(handle).unwrap(), End::Stopped);
        assert!(f.broker.respond(&id, true).is_err());
        assert!(!f.events().iter().any(|e| matches!(e, CodeEvent::Done { .. } | CodeEvent::Error { .. })));
        assert_eq!(std::fs::read_to_string(f.root.join("src/lib.rs")).unwrap(), "pub fn answer() -> u32 {\n    41\n}\n");
    }

    #[test]
    fn the_tool_call_limit_ends_the_session() {
        let f = Fixture::new();
        let read = || ("toolu", "list_dir", json!({}));
        let mut script = Scripted::new(vec![(vec![], vec![read(), read()], Stop::ToolUse), (vec![], vec![read(), read()], Stop::ToolUse), (vec!["never reached"], vec![], Stop::EndTurn)]);
        let results = script.results.clone();
        let session = f.session(3);
        let end = tauri::async_runtime::block_on(run(&mut script, &session));
        assert!(matches!(end, End::Done(_)));
        let results = results.lock().unwrap();
        assert!(results[1][1].is_error && results[1][1].content.contains("limit of 3"));
        assert!(f.events().iter().any(|e| matches!(e, CodeEvent::AssistantText { text } if text.contains("after 3 tool calls"))));
    }

    #[test]
    fn refusals_errors_and_broken_input_are_reported() {
        let f = Fixture::new();
        let session = f.session(MAX_TOOL_CALLS);
        let mut refused = Scripted::new(vec![(vec![], vec![], Stop::Refusal(Some("cyber".into())))]);
        let end = tauri::async_runtime::block_on(run(&mut refused, &session));
        assert!(matches!(end, End::Failed(ref m) if m.contains("safety check stopped") && m.contains("cyber") && m.contains("qwen/qwen3.8-27b")));
        let mut broken = Scripted::new(vec![]);
        assert!(matches!(tauri::async_runtime::block_on(run(&mut broken, &session)), End::Failed(_)));

        // Input that was not valid JSON goes back to the model without running anything.
        struct Broken(bool, Arc<Mutex<Vec<ToolResult>>>);
        impl Conversation for Broken {
            fn next<'a>(&'a mut self, _on_text: &'a TextSink<'a>) -> BoxFuture<'a, Result<ModelTurn, String>> {
                Box::pin(async move {
                    let first = !self.0;
                    self.0 = true;
                    let tool_calls = if first { vec![ToolCall { id: "toolu_9".into(), name: "write_file".into(), input: Err("{\"path\": \"a".into()) }] } else { vec![] };
                    Ok(ModelTurn::plain(tool_calls, if first { Stop::ToolUse } else { Stop::EndTurn }, Usage::default()))
                })
            }
            fn add_results(&mut self, results: Vec<ToolResult>) {
                self.1.lock().unwrap().extend(results);
            }
        }
        let seen: Arc<Mutex<Vec<ToolResult>>> = Arc::default();
        let mut conversation = Broken(false, seen.clone());
        tauri::async_runtime::block_on(run(&mut conversation, &session));
        let seen = seen.lock().unwrap();
        assert!(seen[0].is_error && seen[0].content.contains("INVALID_JSON"));
        assert!(!f.root.join("a").exists());
    }

    /// Idea 5: a model that declines, by its provider's signal or with the
    /// marker, ends the session with a message that says only what happened;
    /// the task is never sent again in other words.
    #[test]
    fn declined_tasks_end_plainly_and_are_not_retried() {
        let f = Fixture::new();
        let session = f.session(MAX_TOOL_CALLS);
        for (first, says) in [
            (
                (vec!["I won't do this task because it is a graded quiz.", "It would not be fair."], vec![], Stop::EndTurn),
                "Groq (qwen/qwen3.8-27b) said it will not do this task: \"because it is a graded quiz.\"",
            ),
            ((vec![], vec![], Stop::Refusal(None)), "Groq's safety check stopped this task. Model: qwen/qwen3.8-27b."),
            ((vec!["I'm sorry, but I can't help with that."], vec![], Stop::EndTurn), "Groq (qwen/qwen3.8-27b) said it will not do this task: \"I'm sorry, but I can't help with that.\""),
        ] {
            // A second turn is scripted: it must never be asked for.
            let mut script = Scripted::new(vec![first, (vec!["Here is the work."], vec![], Stop::EndTurn)]);
            let results = script.results.clone();
            let end = tauri::async_runtime::block_on(run(&mut script, &session));
            let End::Failed(message) = end else { panic!("a decline must not count as done") };
            assert!(message.starts_with(says), "{message}");
            assert!(!message.contains("rules allow"), "Flow never claims a task is within its rules");
            assert_eq!(script.turns.len(), 1, "nothing was sent again");
            assert!(results.lock().unwrap().is_empty(), "nothing was added to the conversation");
        }
        // A normal answer that mentions a problem is still an answer.
        let mut fine = Scripted::new(vec![(vec!["I cannot find a test folder, so I checked the build instead. It passes."], vec![], Stop::EndTurn)]);
        assert!(matches!(tauri::async_runtime::block_on(run(&mut fine, &session)), End::Done(_)));
    }

    /// Item 2: a session that already worked and then names an obstacle ends
    /// as done, with the model's words, not as a failure.
    #[test]
    fn declined_is_not_a_report_of_an_obstacle_after_work() {
        let f = Fixture::new();
        let session = f.session(MAX_TOOL_CALLS);
        let mut script = Scripted::new(vec![
            (vec![], vec![("toolu_1", "read_file", json!({"path": "src/lib.rs"}))], Stop::ToolUse),
            (vec!["I cannot complete this task because cargo is not installed."], vec![], Stop::EndTurn),
        ]);
        assert!(matches!(tauri::async_runtime::block_on(run(&mut script, &session)), End::Done(_)));
        assert!(f.events().iter().any(|e| matches!(e, CodeEvent::AssistantText { text } if text.contains("cargo is not installed"))));
    }

    /// Blocker 1: once the person chose "Allow all edits this session", the
    /// window answers later edits itself, so the model is told, once, in the
    /// result of the edit the person answered (after the cached prefix).
    #[test]
    fn provider_parity_an_allowance_for_the_session_is_told_to_the_model() {
        let f = Fixture::new();
        let edit = |id: &'static str, from: &'static str, to: &'static str| (id, "edit_file", json!({"path": "src/lib.rs", "old_string": from, "new_string": to}));
        let script =
            Scripted::new(vec![(vec![], vec![edit("toolu_1", "41", "42")], Stop::ToolUse), (vec![], vec![edit("toolu_2", "42", "43")], Stop::ToolUse), (vec!["Done."], vec![], Stop::EndTurn)]);
        let results = script.results.clone();
        let handle = spawn(&f, script);
        // The person answers the first edit with "Allow all edits this session".
        let first = f.wait_for_request();
        f.broker.answer(&first, Answer { allow: true, always: true }).unwrap();
        // The window answers the second edit itself, with the same choice.
        let started = std::time::Instant::now();
        let second = loop {
            let found = f.events().into_iter().find_map(|e| match e {
                CodeEvent::ToolRequest { id, risk, .. } if risk == "change" && id != first => Some(id),
                _ => None,
            });
            if let Some(id) = found {
                break id;
            }
            assert!(started.elapsed() < Duration::from_secs(5), "the second edit was never asked");
            std::thread::sleep(Duration::from_millis(5));
        };
        f.broker.answer(&second, Answer { allow: true, always: true }).unwrap();
        assert!(matches!(tauri::async_runtime::block_on(handle).unwrap(), End::Done(_)));
        let results = results.lock().unwrap();
        assert!(results[0][0].content.starts_with("Edited src/lib.rs"));
        assert!(results[0][0].content.contains("The person chose to allow all edits for the rest of this session"), "{}", results[0][0].content);
        assert!(!results[1][0].content.contains("chose to allow"), "said once: {}", results[1][0].content);
        // An answer that counts once says nothing about later requests.
        assert!(!crate::code::rules::allowance_line("edit_file", None).is_empty());
    }

    /// Blocker 2: each turn's reply names the model that answered it. A
    /// fallback is said only when the reply says one ran; the model that
    /// answers again later is the one a decline names; an alias answered
    /// under its full id is no fallback.
    #[test]
    fn declined_names_the_model_that_answered_each_turn() {
        let f = Fixture::new();
        let session = Session { provider: "Anthropic".into(), model: "claude-opus-5-5".into(), ..f.session(MAX_TOOL_CALLS) };
        let read = || ("toolu", "list_dir", json!({}));
        let said = |f: &Fixture| f.events().into_iter().filter_map(|e| if let CodeEvent::AssistantText { text } = e { Some(text) } else { None }).collect::<Vec<_>>();
        // Turn 1 the model asked; turn 2 the provider's fallback (said once); turn 3 a sticky turn on the
        // fallback (not said again); turn 4 the model asked again; turn 5 it declines.
        let mut script = Scripted::new(vec![
            (vec![], vec![read()], Stop::ToolUse),
            (vec![], vec![read()], Stop::ToolUse),
            (vec![], vec![read()], Stop::ToolUse),
            (vec![], vec![read()], Stop::ToolUse),
            (vec![], vec![], Stop::Refusal(Some("cyber".into()))),
        ]);
        script.answered = [(Some("claude-opus-5-5"), false), (Some("claude-opus-5"), true), (Some("claude-opus-5"), true), (Some("claude-opus-5-5"), false), (Some("claude-opus-5-5"), false)]
            .into_iter()
            .map(|(m, fell)| (m.map(str::to_string), fell))
            .collect();
        let End::Failed(message) = tauri::async_runtime::block_on(run(&mut script, &session)) else { panic!("a refusal ends the session") };
        assert_eq!(message, "Anthropic's safety check stopped this task (its reason: \"cyber\"). Model: claude-opus-5-5.", "the model that answered turn 5, not the earlier fallback");
        let lines: Vec<String> = said(&f).into_iter().filter(|t| t.contains("fallback model")).collect();
        assert_eq!(lines, vec!["Anthropic answered with claude-opus-5, its fallback model, because claude-opus-5-5 declined part of this task.".to_string()], "said once, for the turn that fell back");

        // An alias the API answers under its full id: no fallback line, and the full id is named.
        let g = Fixture::new();
        let alias = Session { provider: "Anthropic".into(), model: "claude-sonnet-4-5".into(), ..g.session(MAX_TOOL_CALLS) };
        let mut script = Scripted::new(vec![(vec![], vec![read()], Stop::ToolUse), (vec!["I won't do this task. It is a graded exam."], vec![], Stop::EndTurn)]);
        script.answered = [(Some("claude-sonnet-4-5-20250929".to_string()), false), (Some("claude-sonnet-4-5-20250929".to_string()), false)].into();
        let End::Failed(message) = tauri::async_runtime::block_on(run(&mut script, &alias)) else { panic!("the decline ends the session") };
        assert!(message.starts_with("Anthropic (claude-sonnet-4-5-20250929) said it will not do this task"), "{message}");
        assert!(!said(&g).iter().any(|t| t.contains("fallback")), "an alias is not a fallback: {:?}", said(&g));
    }

    #[test]
    fn paragraphs_keep_blank_lines() {
        let said: Arc<Mutex<Vec<String>>> = Arc::default();
        let sink = said.clone();
        let sink = move |t: &str| sink.lock().unwrap().push(t.to_string());
        let mut p = Paragraphs::default();
        for piece in ["First para", "graph.\n", "\nSecond ", "one.\n\n```rs\nfn a() {}\n", "\nfn b() {}\n```"] {
            p.push(0, piece, &sink);
        }
        p.end(0, &sink);
        p.push(1, "Next block.", &sink);
        p.flush(&sink);
        let said = said.lock().unwrap().clone();
        assert_eq!(said, vec!["First paragraph.", "\nSecond one.", "\n```rs\nfn a() {}", "\nfn b() {}\n```", "Next block."]);
        // What the terminal shows: each event plus a newline, trailing newlines trimmed first.
        let shown: String = said.iter().map(|t| format!("{}\n", t.trim_end_matches('\n'))).collect();
        assert!(shown.starts_with("First paragraph.\n\nSecond one.\n\n```rs\nfn a() {}\n\nfn b() {}\n```\n"));
    }
}
