//! Obvious mode's writing (docs/obvious-mode.md): the on-device model writes
//! a short text and it goes in where the caret is, in one insertion, so one
//! Undo takes it out. Nothing is sent: no key is pressed after the text.
//!
//! Where nothing takes text, and wherever typing would not be certain, the
//! text is copied and shown instead: FlowShip itself in front, a terminal
//! (a line break can run a command there), a selection the text would
//! replace, and another app, window or selection in front than when the
//! writing began. The field is read on this computer, and only the
//! on-device model gets what it says.

use super::files::UndoAction;
use super::tools::StepOutcome;
use super::types::Args;
use crate::platform::{self, FieldContext, InsertMethod, PlatformError};
use flowship_core::known::Known;
use flowship_core::obvious::write::{Task, Writing, reader, without_new_emoji};
use flowship_core::smart::{AppKind, classify};
use futures_util::future::BoxFuture;
use serde_json::{Value, json};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Manager};

/// What a copied text's result starts with; the bubble shows the rest.
pub const COPIED: &str = "Copied. ";
/// The longest selection Obvious mode works on, in characters (about 250 words).
pub const MAX_SELECTION: usize = 1_500;
/// The first word has to come this soon.
const FIRST: Duration = Duration::from_secs(4);
/// And the whole text this soon.
const WHOLE: Duration = Duration::from_secs(15);
const STOP_TICK: Duration = Duration::from_millis(40);
/// Characters read around the caret: enough to see whether the field is empty and how it ends.
const AROUND: usize = 200;

/// A `text.write` step, as the runtime hands it over.
pub struct WriteRequest {
    pub args: Args,
    pub stop: Arc<AtomicBool>,
}

pub type WriteHook = Arc<dyn Fn(WriteRequest) -> BoxFuture<'static, StepOutcome> + Send + Sync>;

/// Who writes, and whom this computer knows.
#[derive(Clone, Debug, Default)]
pub struct Writer {
    /// The first name a sign-off uses.
    pub name: Option<String>,
    /// Every part of the person's own names.
    pub own: Vec<String>,
    pub people: Vec<Known>,
}

/// What writing needs from the app; tests use a fake one.
trait Desk: Send + Sync {
    fn field(&self) -> FieldContext;
    fn ask(&self, method: &'static str, params: Value) -> impl Future<Output = Result<String, String>> + Send;
    fn insert(&self, text: &str, ctx: &FieldContext, replace: bool) -> Result<InsertMethod, PlatformError>;
    fn copy(&self, text: &str) -> Result<(), PlatformError>;
    /// What Undo needs to take the text out again.
    fn undo(&self, text: &str, before: &str) -> Option<UndoAction>;
}

pub fn kind_of(ctx: &FieldContext) -> AppKind {
    classify(&ctx.app.id, &ctx.window_title, ctx.url.as_deref())
}

/// FlowShip's own window is in front: its Ask box is not a place to write to.
fn own_window(ctx: &FieldContext) -> bool {
    ctx.app.name == crate::brand::app_name()
}

/// Whether a request to write can be done with the field as it is now:
/// something is selected when it works on the selection, and an email or a
/// text has a message field to go into.
pub fn fits(writing: &Writing, ctx: &FieldContext) -> bool {
    let selected = ctx.selection.as_deref().map(str::trim).filter(|s| !s.is_empty() && s.chars().count() <= MAX_SELECTION);
    let in_message = ctx.editable && !own_window(ctx) && matches!(kind_of(ctx), AppKind::Email | AppKind::PersonalChat | AppKind::WorkChat);
    !(ctx.secure || (writing.selection && (selected.is_none() || own_window(ctx))) || (writing.message && !in_message))
}

/// What the model is asked: the method and its parameters.
fn request(writing: &Writing, ctx: &FieldContext, writer: &Writer) -> Result<(&'static str, Value), String> {
    let selection = ctx.selection.as_deref().map(str::trim).unwrap_or_default();
    if writing.selection && selection.is_empty() {
        return Err("Nothing is selected any more, so nothing was changed.".into());
    }
    Ok(match writing.task {
        Task::Rewrite => ("llm.edit", json!({ "instruction": writing.ask, "selection": selection, "appName": ctx.app.name })),
        Task::Write => {
            let kind = kind_of(ctx);
            let usable = ctx.editable && !own_window(ctx);
            // In an email that has begun, only the text: it has its greeting already.
            let place = match kind {
                AppKind::Email if usable && ctx.before_cursor.trim().is_empty() => Some("email"),
                AppKind::PersonalChat | AppKind::WorkChat if usable => Some("chat"),
                _ => None,
            };
            // A signature under the caret has the name already.
            let name = writer.name.as_deref().filter(|name| !ctx.after_cursor.contains(name));
            let recipient = if writing.open && usable { reader(kind, &ctx.window_title, &ctx.nearby_text, &writer.people, &writer.own) } else { None };
            (
                "llm.write",
                json!({ "task": "write", "request": writing.ask, "place": place, "sender": name, "recipient": recipient, "to": writing.to, "language": writing.language, "items": writing.items }),
            )
        }
        task => {
            let text = if writing.selection { selection } else { writing.ask.as_str() };
            ("llm.write", json!({ "task": task.id(), "request": text, "language": writing.language }))
        }
    })
}

/// The caret is still where it was when the writing began.
fn same_place(before: &FieldContext, now: &FieldContext) -> bool {
    now.editable && !now.secure && now.app.id == before.app.id && now.window_title == before.window_title && now.selection == before.selection
}

async fn write<D: Desk>(desk: &D, args: &Args, writer: &Writer, stop: &AtomicBool) -> StepOutcome {
    let Some(writing) = Writing::from_args(args) else { return StepOutcome::failed("The step is missing what to write.") };
    let ctx = desk.field();
    if ctx.secure {
        return StepOutcome::failed("That is a password field, so nothing was written there.");
    }
    let (method, params) = match request(&writing, &ctx, writer) {
        Ok(asked) => asked,
        Err(why) => return StepOutcome::failed(why),
    };
    let answer = desk.ask(method, params);
    tokio::pin!(answer);
    let answer = loop {
        tokio::select! {
            answer = &mut answer => break answer,
            () = tokio::time::sleep(STOP_TICK) => if stop.load(Ordering::SeqCst) { return StepOutcome::failed("Stopped.") },
        }
    };
    let text = match answer {
        Ok(text) => flowship_core::gate::final_text(&text),
        Err(why) if crate::llm::timed_out(&why) => return StepOutcome::failed("The on-device model took too long, so nothing was written. Ask again."),
        Err(_) => return StepOutcome::failed("The on-device model could not write that well enough, so nothing was written."),
    };
    let text = without_new_emoji(text.trim(), &format!("{} {}", writing.ask, ctx.selection.as_deref().unwrap_or_default()));
    if text.is_empty() {
        return StepOutcome::failed("The on-device model wrote nothing.");
    }
    if stop.load(Ordering::SeqCst) {
        return StepOutcome::failed("Stopped.");
    }
    if writing.show {
        return StepOutcome::done(format!("\u{201c}{}\u{201d} in {} is \u{201c}{text}\u{201d}.", writing.ask, writing.language.as_deref().unwrap_or("that language")));
    }
    let replaces = writing.selection && matches!(writing.task, Task::Rewrite | Task::Translate);
    let has_selection = ctx.selection.as_deref().is_some_and(|s| !s.is_empty());
    let types = ctx.editable && !own_window(&ctx) && kind_of(&ctx) != AppKind::Terminal && has_selection == replaces;
    if types && same_place(&ctx, &desk.field()) {
        // After a word, the text starts with a space.
        let glued = !replaces && ctx.before_cursor.chars().last().is_some_and(|c| !c.is_whitespace() && !matches!(c, '(' | '"' | '\u{201c}'));
        let typed = if glued { format!(" {text}") } else { text.clone() };
        match desk.insert(&typed, &ctx, replaces) {
            Ok(InsertMethod::Clipboard) => {}
            Ok(_) => {
                let before = if replaces { ctx.selection.as_deref().unwrap_or_default() } else { "" };
                let place = if ctx.app.name.is_empty() { String::new() } else { format!(" in {}", ctx.app.name) };
                return StepOutcome { undo: desk.undo(&typed, before), ..StepOutcome::done(format!("{}{place}.", writing.line())) };
            }
            Err(PlatformError::SecureField) => return StepOutcome::failed("That is a password field, so nothing was written there."),
            Err(e) => log::warn!("agent: the text could not be typed ({e}); copied instead"),
        }
    }
    match desk.copy(&text) {
        Ok(()) => StepOutcome::done(format!("{COPIED}{text}")),
        Err(_) => StepOutcome::failed("The text could not be typed or copied."),
    }
}

/* ------------------------------------------------------------------- undo */

/// Texts Flow typed, for Undo: kept in memory only, so what was written is
/// never in the action log's storage.
struct Typed {
    key: String,
    pid: i32,
    text: String,
    before: String,
}

static TYPED: Mutex<Vec<Typed>> = Mutex::new(Vec::new());
const KEEP_TYPED: usize = 20;

fn remember(text: &str, before: &str) -> Option<UndoAction> {
    let (_, pid) = platform::front_app()?;
    let key = crate::db::new_id();
    let mut typed = TYPED.lock().unwrap_or_else(|p| p.into_inner());
    typed.push(Typed { key: key.clone(), pid, text: text.to_string(), before: before.to_string() });
    let extra = typed.len().saturating_sub(KEEP_TYPED);
    typed.drain(..extra);
    Some(UndoAction::TakeOut { key })
}

/// Undo: takes the text out of the field it went into, when the field still has it.
pub fn take_out(key: &str) -> Result<String, String> {
    const BY_HAND: &str = "That text is not in the field the way it was written any more. Press Command and Z in the app, or delete it there.";
    let found = {
        let typed = TYPED.lock().unwrap_or_else(|p| p.into_inner());
        typed.iter().find(|t| t.key == key).map(|t| (t.pid, t.text.clone(), t.before.clone()))
    };
    let (pid, text, before) = found.ok_or(BY_HAND)?;
    if platform::take_out_text(pid, &text, &before) { Ok("Took the text out again.".into()) } else { Err(BY_HAND.into()) }
}

/* ---------------------------------------------------------------- the app */

struct AppDesk(AppHandle);

impl Desk for AppDesk {
    fn field(&self) -> FieldContext {
        tokio::task::block_in_place(|| platform::capture_context(AROUND))
    }

    async fn ask(&self, method: &'static str, params: Value) -> Result<String, String> {
        let models = self.0.state::<crate::state::AppState>().paths.models();
        let answer = crate::llm::request_soon(&models, method, params, FIRST, WHOLE).await?;
        answer.get("text").and_then(Value::as_str).map(str::to_string).ok_or_else(|| "no text".to_string())
    }

    fn insert(&self, text: &str, ctx: &FieldContext, replace: bool) -> Result<InsertMethod, PlatformError> {
        let typed = tokio::task::block_in_place(|| if replace { platform::replace_selection(text, ctx) } else { platform::insert_text(text, ctx) })?;
        self.0.state::<crate::state::AppState>().set_last_text(text.trim().to_string());
        Ok(typed)
    }

    fn copy(&self, text: &str) -> Result<(), PlatformError> {
        platform::copy_to_clipboard(text)
    }

    fn undo(&self, text: &str, before: &str) -> Option<UndoAction> {
        remember(text, before)
    }
}

fn writer(app: &AppHandle) -> Writer {
    let state = app.state::<crate::state::AppState>();
    let display = state.settings.get().display_name;
    let full = crate::context::own_name().unwrap_or_default();
    let first = |name: &str| name.split_whitespace().next().map(str::to_string);
    Writer { name: first(&display).or_else(|| first(&full)), own: display.split_whitespace().chain(full.split_whitespace()).map(str::to_string).collect(), people: state.knowledge.known().to_vec() }
}

/// What the runtime runs a `text.write` step with.
pub fn hook(app: AppHandle) -> WriteHook {
    Arc::new(move |request: WriteRequest| {
        let app = app.clone();
        Box::pin(async move {
            let started = std::time::Instant::now();
            let writer = writer(&app);
            let outcome = write(&AppDesk(app), &request.args, &writer, &request.stop).await;
            // Numbers only, never the words.
            log::info!("agent: Obvious mode wrote a text in {} ms ({})", started.elapsed().as_millis(), if outcome.ok { "done" } else { "not written" });
            outcome
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::AppInfo;
    use flowship_core::known::KnownKind;

    struct Fake {
        fields: Mutex<Vec<FieldContext>>,
        says: Result<&'static str, &'static str>,
        asked: Mutex<Vec<(&'static str, Value)>>,
        done: Mutex<Vec<String>>,
        takes: Duration,
    }

    impl Fake {
        /// The field now; a second one is what is there when the text is ready.
        fn new(fields: &[FieldContext], says: Result<&'static str, &'static str>) -> Fake {
            Fake { fields: Mutex::new(fields.to_vec()), says, asked: Mutex::default(), done: Mutex::default(), takes: Duration::ZERO }
        }
        fn done(&self) -> Vec<String> {
            self.done.lock().unwrap().clone()
        }
        fn params(&self) -> Value {
            self.asked.lock().unwrap()[0].1.clone()
        }
    }

    impl Desk for Fake {
        fn field(&self) -> FieldContext {
            let mut fields = self.fields.lock().unwrap();
            if fields.len() > 1 { fields.remove(0) } else { fields[0].clone() }
        }
        async fn ask(&self, method: &'static str, params: Value) -> Result<String, String> {
            self.asked.lock().unwrap().push((method, params));
            tokio::time::sleep(self.takes).await;
            self.says.map(str::to_string).map_err(str::to_string)
        }
        fn insert(&self, text: &str, _: &FieldContext, replace: bool) -> Result<InsertMethod, PlatformError> {
            self.done.lock().unwrap().push(format!("{} {text:?}", if replace { "replaced with" } else { "typed" }));
            Ok(InsertMethod::Paste)
        }
        fn copy(&self, text: &str) -> Result<(), PlatformError> {
            self.done.lock().unwrap().push(format!("copied {text:?}"));
            Ok(())
        }
        fn undo(&self, _: &str, before: &str) -> Option<UndoAction> {
            Some(UndoAction::TakeOut { key: before.to_string() })
        }
    }

    fn field(app: &str, id: &str, title: &str) -> FieldContext {
        FieldContext { app: AppInfo { id: id.into(), name: app.into() }, window_title: title.into(), editable: true, ..FieldContext::default() }
    }

    fn mail() -> FieldContext {
        FieldContext { nearby_text: "To: Ashlee Kim\nSubject:".into(), ..field("Mail", "com.apple.mail", "New Message") }
    }

    fn notes() -> FieldContext {
        field("Notes", "com.apple.Notes", "Ideas")
    }

    fn args(said: &str) -> Args {
        match flowship_core::obvious::recognize(said, &flowship_core::obvious::Lookup::default()) {
            Some(quick) => quick.step().args,
            None => panic!("{said} is not obvious"),
        }
    }

    fn run(desk: &Fake, said: &str) -> StepOutcome {
        let writer = Writer { name: Some("Neal".into()), own: vec!["Neal".into(), "Rau".into()], people: vec![Known::new(KnownKind::Person, "Ashlee Kim")] };
        let args = args(said);
        tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap().block_on(write(desk, &args, &writer, &AtomicBool::new(false)))
    }

    #[test]
    fn obvious_writing_goes_in_where_the_caret_is() {
        let desk = Fake::new(&[mail()], Ok("Hi Ashlee,\n\nHope you're well.\n\nBest,\nNeal"));
        let out = run(&desk, "write a warm greeting to");
        assert!(out.ok && out.undo.is_some(), "{out:?}");
        assert_eq!(out.result, "Wrote a warm greeting in Mail.");
        assert_eq!(desk.done(), vec!["typed \"Hi Ashlee,\\n\\nHope you're well.\\n\\nBest,\\nNeal\""], "once, with nothing pressed after it");
        let asked = desk.params();
        // The To line named the reader, and only the on-device model hears it.
        assert_eq!((asked["recipient"].as_str(), asked["place"].as_str(), asked["sender"].as_str()), (Some("Ashlee"), Some("email"), Some("Neal")));
        // The request named someone: the field's reader is not asked for.
        let desk = Fake::new(&[mail()], Ok("Hi Sam!"));
        run(&desk, "write a warm greeting to Sam");
        assert!(desk.params()["recipient"].is_null() && desk.params()["to"] == "Sam");
        // An email that has begun gets only the text, after a space.
        let begun = FieldContext { before_cursor: "Hi Ashlee,".into(), ..mail() };
        let desk = Fake::new(&[begun], Ok("Thank you so much."));
        run(&desk, "write a short thank you note");
        assert!(desk.params()["place"].is_null());
        assert_eq!(desk.done(), vec!["typed \" Thank you so much.\""]);
    }

    #[test]
    fn obvious_writing_is_copied_when_typing_is_not_certain() {
        let no_field = FieldContext { editable: false, ..notes() };
        let own = field(crate::brand::app_name(), "com.flowship.app", "FlowShip");
        let terminal = field("Terminal", "com.apple.Terminal", "zsh");
        let selected = FieldContext { selection: Some("my draft".into()), ..notes() };
        for (why, fields) in
            [("no field", vec![no_field]), ("FlowShip in front", vec![own]), ("a terminal", vec![terminal]), ("a selection to lose", vec![selected]), ("another app now", vec![notes(), mail()])]
        {
            let desk = Fake::new(&fields, Ok("Hi there!"));
            let out = run(&desk, "write a warm greeting");
            assert_eq!(out.result, "Copied. Hi there!", "{why}");
            assert_eq!(desk.done(), vec!["copied \"Hi there!\""], "{why}");
        }
        // A password field gets nothing, not even a question to the model.
        let desk = Fake::new(&[FieldContext { secure: true, ..notes() }], Ok("Hi"));
        assert!(!run(&desk, "write a warm greeting").ok && desk.done().is_empty() && desk.asked.lock().unwrap().is_empty());
    }

    #[test]
    fn obvious_work_on_the_selection_replaces_it_or_is_copied() {
        let selected = FieldContext { selection: Some("send me the numbers".into()), ..notes() };
        let desk = Fake::new(std::slice::from_ref(&selected), Ok("Could you send me the numbers? \u{1F60A}"));
        let out = run(&desk, "rewrite this to be friendlier");
        assert_eq!(desk.done(), vec!["replaced with \"Could you send me the numbers?\""], "without the emoji the model added");
        assert_eq!(out.undo, Some(UndoAction::TakeOut { key: "send me the numbers".into() }), "Undo puts the old words back");
        assert_eq!(desk.asked.lock().unwrap()[0].0, "llm.edit");
        // A title is not the text: the selection stays.
        let desk = Fake::new(&[selected], Ok("Numbers Request"));
        assert_eq!(run(&desk, "give me a title for this").result, "Copied. Numbers Request");
        // An answer to a question is only shown.
        let desk = Fake::new(&[notes()], Ok("grazie"));
        assert_eq!(run(&desk, "how do you say thank you in Italian").result, "\u{201c}thank you\u{201d} in Italian is \u{201c}grazie\u{201d}.");
        assert!(desk.done().is_empty());
    }

    #[test]
    fn obvious_writing_that_fails_or_is_stopped_types_nothing() {
        for why in ["the on-device model did not answer llm.write in time", "invalid_output: The model left a blank to fill in."] {
            let desk = Fake::new(&[notes()], Err(why));
            let out = run(&desk, "write a warm greeting");
            assert!(!out.ok && out.result.contains("nothing was written") && desk.done().is_empty(), "{out:?}");
        }
        let desk = Fake { takes: Duration::from_secs(30), ..Fake::new(&[notes()], Ok("Hi")) };
        let started = std::time::Instant::now();
        let out = tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap().block_on(write(&desk, &args("write a warm greeting"), &Writer::default(), &AtomicBool::new(true)));
        assert!(!out.ok && desk.done().is_empty() && started.elapsed() < Duration::from_secs(5), "{out:?}");
    }

    #[test]
    fn obvious_writing_needs_its_selection_or_message_field() {
        let writing = |said: &str| Writing::from_args(&args(said)).unwrap();
        let selected = FieldContext { selection: Some("some words".into()), ..notes() };
        assert!(fits(&writing("write a warm greeting"), &notes()));
        assert!(fits(&writing("rewrite this to be friendlier"), &selected) && !fits(&writing("rewrite this to be friendlier"), &notes()));
        assert!(!fits(&writing("summarize this"), &FieldContext { selection: Some("word ".repeat(400)), ..notes() }), "too long");
        assert!(fits(&writing("write a thank you email to my teacher"), &mail()) && !fits(&writing("write a thank you email to my teacher"), &notes()));
    }
}
