//! Lessons (docs/lessons.md): "teach me what polyatomic ions are" opens a
//! window where Flow teaches on one board, talking while it draws.
//!
//! The window is made ahead of time and kept hidden, so it opens at once. The
//! model writes the lesson as lines of JSON (`prompt`); `script` gives each one
//! out the moment it is whole and it goes to the page as a `lesson` event. The
//! page is the clock: it asks for each line to be said (`lesson_say`) and draws
//! while it is. One conversation runs through the whole lesson, so a question
//! in the middle goes on from what is on the board.
//!
//! Stopping is one function, `halt`: it raises the turn's cancel flag, which
//! drops the request within `POLL`, stops the voice and tells the page. A turn
//! belongs to a generation number; nothing of an older one reaches the page.

pub mod check;
mod prompt;
mod script;

use crate::agent::task::unless_stopped;
use crate::code::anthropic::AnthropicConversation;
use crate::code::openai::OpenAiConversation;
use crate::code::session::{Conversation, ModelTurn, Stop};
use crate::state::AppState;
use flowship_core::spoken::Tone;
use script::{Out, Script};
use serde::Serialize;
use serde_json::{Value, json};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

/// The lesson window's label.
pub const LABEL: &str = "lesson";
const EVENT: &str = "lesson";
/// Output one turn may use: about fifteen beats with their drawings.
const TURN_TOKENS: u64 = 12_000;
/// Turns kept on the board for a page that loads again.
const MAX_EVENTS: usize = 2_000;
/// The longest thing a learner may ask at once, in characters.
const MAX_ASK: usize = 2_000;
/// How often the words of the line being written go to the page.
const PARTIAL_EVERY: Duration = Duration::from_millis(40);

/// No word of a turn by now: its connection is taken for dead, and it is asked once more on a new one.
const FIRST_WORDS: Duration = Duration::from_secs(12);
/// A turn that has begun and then says nothing for this long has lost its connection.
const SILENT: Duration = Duration::from_secs(20);

/// Why a lesson stops where it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Halt {
    /// Stop in the window, or Esc.
    Stop,
    /// The emergency stop (emergency.rs).
    Emergency,
    /// The window closed.
    Closed,
    /// macOS took away what Flow needs (restricted.rs).
    Suspended,
}

impl Halt {
    fn word(self) -> &'static str {
        match self {
            Halt::Stop => "stop",
            Halt::Emergency => "emergency",
            Halt::Closed => "closed",
            Halt::Suspended => "suspended",
        }
    }
}

/// What goes to the page (`LessonEvent` in src/lesson/ops.ts).
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
enum Event {
    Open { lesson_id: String, topic: String, title: String },
    Turn { lesson_id: String, turn: u32, request: Option<String> },
    Partial { lesson_id: String, turn: u32, text: String },
    Op { lesson_id: String, turn: u32, n: usize, op: Value },
    TurnEnd { lesson_id: String, turn: u32, ok: bool, error: Option<String> },
    Halt { lesson_id: String, reason: &'static str },
}

/// `LessonSnapshot` in src/lesson/ops.ts.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    lesson_id: String,
    topic: String,
    title: String,
    events: Vec<Event>,
    voice: bool,
}

/// The model of one lesson, on whichever provider the person uses.
enum Teacher {
    Claude(Box<AnthropicConversation>),
    Other(Box<OpenAiConversation>),
}

impl Teacher {
    fn open(http: reqwest::Client, key: String, choice: &crate::code::Choice, first: &str, raw: crate::code::anthropic::PartialSink) -> Teacher {
        let system = prompt::SYSTEM.to_string();
        // The strong model writes lessons, at low effort: it teaches better than the fast one, and its lines still
        // come several times faster than they are said (docs/lessons.md has the comparison).
        let model = choice.model.as_str();
        if choice.provider == "anthropic" {
            let mut c = AnthropicConversation::new(http, key, &choice.base_url, model, system, Vec::new(), first);
            c.set_turn(model, Some("low"), Some(TURN_TOKENS));
            c.set_raw(raw);
            Teacher::Claude(Box::new(c))
        } else {
            let mut c = OpenAiConversation::new(http, key, &choice.base_url, model, &choice.name, &choice.provider, system, &[], first);
            c.set_turn(model, choice.effort.map(|_| "low"), TURN_TOKENS);
            c.set_raw(raw);
            Teacher::Other(Box::new(c))
        }
    }

    fn ask(&mut self, text: &str) {
        match self {
            Teacher::Claude(c) => c.add_user_text(text),
            Teacher::Other(c) => c.add_user_text(text),
        }
    }

    /// The part of a reply that came before it was cut off stays in the conversation.
    fn unfinished(&mut self, text: &str) {
        match self {
            Teacher::Claude(c) => c.add_unfinished(text),
            Teacher::Other(c) => c.add_unfinished(text),
        }
    }

    async fn next(&mut self) -> Result<ModelTurn, String> {
        match self {
            Teacher::Claude(c) => c.next(&|_| {}).await,
            Teacher::Other(c) => c.next(&|_| {}).await,
        }
    }
}

/// The turn being written.
struct Writing {
    turn: u32,
    script: Script,
    /// Everything the model wrote so far, for the conversation if it is cut off.
    raw: String,
    partial_at: Option<Instant>,
    first_op: Option<Duration>,
}

struct Lesson {
    id: String,
    topic: String,
    title: String,
    events: Vec<Event>,
    /// Ops sent so far, over all turns.
    ops: usize,
    turn: u32,
    began: Instant,
    writing: Option<Writing>,
    /// Raised to end the turn that is running.
    cancel: Arc<AtomicBool>,
    teacher: Arc<tokio::sync::Mutex<Option<Teacher>>>,
}

#[derive(Default)]
struct Inner {
    lesson: Option<Lesson>,
    /// The page loaded and listens.
    page_up: bool,
}

static INNER: Mutex<Inner> = Mutex::new(Inner { lesson: None, page_up: false });
/// A turn is being written, or the page is still playing one.
static WRITING: AtomicBool = AtomicBool::new(false);
static PLAYING: AtomicBool = AtomicBool::new(false);
/// Counts turns and halts: what belongs to an older number is dropped.
static GENERATION: AtomicU64 = AtomicU64::new(0);
/// When the model last wrote something (`platform::clock_ms`); 0 before a turn's first word.
static WROTE: AtomicU64 = AtomicU64::new(0);
/// The generation whose reply is streaming. It changes only once the reply before it is gone, so the last words of
/// a reply that was cut off never land in the next one.
static STREAMING: AtomicU64 = AtomicU64::new(0);

fn lock() -> MutexGuard<'static, Inner> {
    INNER.lock().unwrap_or_else(|p| p.into_inner())
}

fn send(app: &AppHandle, event: &Event) {
    if let Err(e) = app.emit_to(LABEL, EVENT, event) {
        log::warn!("lesson: could not reach the lesson window: {e}");
    }
}

/// Keeps the event for a page that loads again, and sends it.
fn tell(app: &AppHandle, lesson: &mut Lesson, event: Event) {
    if !matches!(event, Event::Partial { .. }) && lesson.events.len() < MAX_EVENTS {
        lesson.events.push(event.clone());
    }
    send(app, &event);
}

/// Flow is writing or playing a lesson right now.
pub fn active() -> bool {
    WRITING.load(Ordering::SeqCst) || PLAYING.load(Ordering::SeqCst)
}

/// The lesson window has the keyboard, so what the person says to Flow is for the lesson.
pub fn in_front(app: &AppHandle) -> bool {
    app.get_webview_window(LABEL).is_some_and(|w| w.is_visible().unwrap_or(false) && w.is_focused().unwrap_or(false)) && lock().lesson.is_some()
}

/// Stops the lesson: the model's reply, the voice, the drawing. Safe from any thread; returns at once. True when one was going.
pub fn halt(app: &AppHandle, why: Halt) -> bool {
    // The flags first: they need no lock, and everything else checks them.
    GENERATION.fetch_add(1, Ordering::SeqCst);
    let was = WRITING.swap(false, Ordering::SeqCst) | PLAYING.swap(false, Ordering::SeqCst);
    // The emergency stop must not wait on a stuck thread: what holds this lock holds it for microseconds.
    let until = Instant::now() + Duration::from_millis(50);
    let mut inner = loop {
        match INNER.try_lock() {
            Ok(inner) => break inner,
            Err(std::sync::TryLockError::Poisoned(p)) => break p.into_inner(),
            Err(std::sync::TryLockError::WouldBlock) if Instant::now() < until => std::thread::yield_now(),
            Err(_) => {
                log::warn!("lesson: stopped without its lock; the turn ends by its generation");
                return was;
            }
        }
    };
    if let Some(lesson) = inner.lesson.as_mut() {
        lesson.cancel.store(true, Ordering::SeqCst);
        if was || why == Halt::Closed {
            let event = Event::Halt { lesson_id: lesson.id.clone(), reason: why.word() };
            tell(app, lesson, event);
        }
    }
    drop(inner);
    if was {
        crate::voice::stop(app);
        log::info!("lesson: stopped ({})", why.word());
    }
    was
}

/* ------------------------------------------------------------- the window */

/// Makes the lesson window, hidden, with its page loaded. Shown by `show`.
fn create(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    if let Some(window) = app.get_webview_window(LABEL) {
        return Ok(window);
    }
    let window = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("index.html#/lesson".into()))
        .title("Lesson")
        .inner_size(1120.0, 760.0)
        .min_inner_size(560.0, 480.0)
        .resizable(true)
        .maximizable(true)
        .center()
        .visible(false)
        .focused(false)
        .build()?;
    let (app, hidden) = (app.clone(), window.clone());
    window.on_window_event(move |event| {
        // Closing hides it, so the next lesson opens at once; the lesson itself ends.
        if let tauri::WindowEvent::CloseRequested { api, .. } = event {
            api.prevent_close();
            halt(&app, Halt::Closed);
            let _ = hidden.hide();
        }
    });
    Ok(window)
}

/// Makes the window ahead of the first lesson, once everything else is up (ready.rs).
pub fn prewarm(app: &AppHandle) {
    let t = Instant::now();
    match create(app) {
        Ok(_) => log::info!("lesson: the window is made ({} ms)", t.elapsed().as_millis()),
        Err(e) => log::warn!("lesson: could not make the window ahead of time: {e}"),
    }
}

fn show(app: &AppHandle) -> Result<(), String> {
    let window = create(app).map_err(|e| format!("The lesson window could not open: {e}"))?;
    crate::ui::focus(&window);
    Ok(())
}

/* ---------------------------------------------------------------- lessons */

/// Opens a lesson on `topic`. The window shows its title at once; the lesson follows as it is written.
pub fn start(app: &AppHandle, topic: &str) -> Result<(), String> {
    let topic: String = topic.trim().chars().take(MAX_ASK).collect();
    if topic.is_empty() {
        return Err("Say what you want to learn.".into());
    }
    halt(app, Halt::Stop);
    let lesson = Lesson {
        id: crate::db::new_id(),
        title: flowship_core::lesson::title(&topic),
        topic: topic.clone(),
        events: Vec::new(),
        ops: 0,
        turn: 0,
        began: Instant::now(),
        writing: None,
        cancel: Arc::default(),
        teacher: Arc::default(),
    };
    {
        let mut inner = lock();
        let lesson = inner.lesson.insert(lesson);
        let event = Event::Open { lesson_id: lesson.id.clone(), topic: lesson.topic.clone(), title: lesson.title.clone() };
        tell(app, lesson, event);
    }
    log::info!("lesson: a new lesson ({} characters asked)", topic.chars().count());
    // The request goes out before the window is even up: neither waits for the other, nor for the voice.
    crate::voice::warm_up(app);
    turn(app, None, None);
    show(app)
}

/// The learner asks something: Flow stops where it is and answers on the same board. With no lesson open it starts one.
pub fn ask(app: &AppHandle, text: &str, played: Option<usize>) -> Result<(), String> {
    let text: String = text.trim().chars().take(MAX_ASK).collect();
    if text.is_empty() {
        return Ok(());
    }
    if lock().lesson.is_none() {
        return start(app, &flowship_core::lesson::topic(&text).unwrap_or(text));
    }
    turn(app, Some(text), played);
    Ok(())
}

/// The last words the learner saw, when the lesson was cut off before its end.
fn cut_at(events: &[Event], played: usize, ended: bool) -> Option<String> {
    let last = events.iter().filter_map(|e| if let Event::Op { n, .. } = e { Some(*n) } else { None }).max()?;
    if ended && played >= last {
        return None;
    }
    let said = events.iter().rev().find_map(|e| match e {
        Event::Op { n, op, .. } if *n <= played && op["op"] == "say" => op["text"].as_str().map(str::to_string),
        _ => None,
    });
    Some(said.unwrap_or_default())
}

/// Runs one turn: the first of a lesson (`request` None), or an answer.
fn turn(app: &AppHandle, request: Option<String>, played: Option<usize>) {
    let generation = GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
    let (number, message, unfinished, cancel, teacher, topic, began) = {
        let mut inner = lock();
        let Some(lesson) = inner.lesson.as_mut() else { return };
        lesson.cancel.store(true, Ordering::SeqCst);
        lesson.cancel = Arc::default();
        let cut = request.as_ref().and_then(|_| cut_at(&lesson.events, played.unwrap_or(usize::MAX), lesson.writing.is_none()));
        // What the model had written when it was cut off: whole lines only.
        let unfinished = lesson.writing.take().map(|w| w.raw[..w.raw.rfind('}').map_or(0, |i| i + 1)].to_string()).filter(|r| !r.is_empty());
        if request.is_some() {
            lesson.turn += 1;
            lesson.began = Instant::now();
        }
        let number = lesson.turn;
        lesson.writing = Some(Writing { turn: number, script: Script::default(), raw: String::new(), partial_at: None, first_op: None });
        let message = request.as_ref().map(|text| prompt::follow_up(text, cut.as_deref()));
        let event = Event::Turn { lesson_id: lesson.id.clone(), turn: number, request: request.clone() };
        tell(app, lesson, event);
        (number, message, unfinished, lesson.cancel.clone(), lesson.teacher.clone(), lesson.topic.clone(), lesson.began)
    };
    WRITING.store(true, Ordering::SeqCst);
    PLAYING.store(true, Ordering::SeqCst);
    // The page quiets the voice when the learner breaks in, and lets "Not quite" be finished after a wrong answer.
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let result = match unless_stopped(&cancel, teach(&app, generation, &teacher, &topic, message, unfinished)).await {
            Some(result) => result,
            None => return,
        };
        if GENERATION.load(Ordering::SeqCst) != generation {
            return;
        }
        WRITING.store(false, Ordering::SeqCst);
        let mut inner = lock();
        let Some(lesson) = inner.lesson.as_mut() else { return };
        let Some(mut writing) = lesson.writing.take() else { return };
        for out in writing.script.finish() {
            put(&app, lesson, &mut writing, out);
        }
        let error = result.err().or_else(|| (writing.first_op.is_none()).then(|| "Flow could not write this lesson. Try again, or ask for it in other words.".to_string()));
        log::info!(
            "lesson: turn {number} {}; first line {} ms, whole {} ms, {} ops, {} lines dropped",
            if error.is_none() { "written" } else { "failed" },
            writing.first_op.map_or_else(|| "none".into(), |d| d.as_millis().to_string()),
            began.elapsed().as_millis(),
            lesson.ops,
            writing.script.dropped
        );
        if error.is_some() {
            PLAYING.store(false, Ordering::SeqCst);
        }
        let event = Event::TurnEnd { lesson_id: lesson.id.clone(), turn: number, ok: error.is_none(), error };
        tell(&app, lesson, event);
        drop(inner);
    });
}

/// One line for the board.
fn put(app: &AppHandle, lesson: &mut Lesson, writing: &mut Writing, out: Out) {
    match out {
        Out::Op(op) => {
            if writing.first_op.is_none() {
                writing.first_op = Some(lesson.began.elapsed());
                // Flow's first words are made while the page gets ready for them.
                if op["op"] == "say"
                    && let Some(text) = op["text"].as_str()
                {
                    crate::voice::prepare_line(app, text, Tone::Teaching);
                }
            }
            if op["op"] == "title"
                && let Some(text) = op["text"].as_str()
            {
                lesson.title = text.to_string();
            }
            writing.partial_at = None;
            let event = Event::Op { lesson_id: lesson.id.clone(), turn: writing.turn, n: lesson.ops, op };
            lesson.ops += 1;
            tell(app, lesson, event);
        }
        Out::Partial(text) => {
            if writing.partial_at.is_none_or(|at| at.elapsed() >= PARTIAL_EVERY) {
                writing.partial_at = Some(Instant::now());
                let event = Event::Partial { lesson_id: lesson.id.clone(), turn: writing.turn, text };
                tell(app, lesson, event);
            }
        }
    }
}

async fn teach(app: &AppHandle, generation: u64, teacher: &tokio::sync::Mutex<Option<Teacher>>, topic: &str, message: Option<String>, unfinished: Option<String>) -> Result<(), String> {
    // Held for the whole turn; a turn that was cancelled lets go as its future is dropped.
    let mut slot = teacher.lock().await;
    match (slot.as_mut(), message) {
        (Some(teacher), Some(message)) => {
            if let Some(text) = unfinished {
                teacher.unfinished(&text);
            }
            teacher.ask(&message);
        }
        (_, message) => {
            let state = app.state::<AppState>();
            let keys = state.db.keys_list().unwrap_or_default();
            let premium = crate::account::premium_access(app);
            let choice = crate::code::choose_for_flow(&keys, premium.as_ref()).map_err(|e| format!("Lessons run on a saved API key or Premium. {e}"))?;
            let http = app.state::<crate::code::CodeState>().http()?;
            let (choice, key) = crate::code::picks::credentials(app, choice).await?;
            let sink = app.clone();
            let raw: crate::code::anthropic::PartialSink = Arc::new(move |text: &str| wrote(&sink, text));
            let first = match message {
                // A first turn that never reached the model, then a question.
                Some(text) => format!("{}\n{text}", prompt::first(topic)),
                None => prompt::first(topic),
            };
            log::info!("lesson: writing with {} on {}", choice.model, choice.name);
            *slot = Some(Teacher::open(http, key, &choice, &first, raw));
        }
    }
    let teacher = slot.as_mut().ok_or("The lesson ended.")?;
    STREAMING.store(generation, Ordering::SeqCst);
    WROTE.store(0, Ordering::SeqCst);
    let first = tokio::select! {
        turn = teacher.next() => Some(turn?),
        () = went_silent() => None,
    };
    let turn = match first {
        Some(turn) => turn,
        // Nothing had come yet: the same request again, on a connection of its own.
        None if WROTE.load(Ordering::SeqCst) == 0 => {
            log::warn!("lesson: no word in {} s; asking again", FIRST_WORDS.as_secs());
            tokio::select! {
                turn = teacher.next() => turn?,
                () = went_silent() => return Err(STALLED.into()),
            }
        }
        None => return Err(STALLED.into()),
    };
    if GENERATION.load(Ordering::SeqCst) != generation {
        return Ok(());
    }
    match turn.stop {
        Stop::Refusal(_) => Err("The model declined to teach this.".into()),
        Stop::ContextFull => Err("This lesson has grown very long. Start a new one to go on.".into()),
        _ => Ok(()),
    }
}

const STALLED: &str = "The connection went quiet. Check the internet, then try again.";

/// Returns when the turn's reply has gone silent: no first word in `FIRST_WORDS`, or none after it for `SILENT`.
async fn went_silent() {
    let began = crate::platform::clock_ms();
    loop {
        tokio::time::sleep(Duration::from_millis(250)).await;
        let (now, wrote) = (crate::platform::clock_ms(), WROTE.load(Ordering::SeqCst));
        if silent(now, began, wrote) {
            return;
        }
    }
}

fn silent(now: u64, began: u64, wrote: u64) -> bool {
    if wrote == 0 { now.saturating_sub(began) >= FIRST_WORDS.as_millis() as u64 } else { now.saturating_sub(wrote) >= SILENT.as_millis() as u64 }
}

/// The model wrote this much more.
fn wrote(app: &AppHandle, text: &str) {
    if !WRITING.load(Ordering::SeqCst) || STREAMING.load(Ordering::SeqCst) != GENERATION.load(Ordering::SeqCst) {
        return;
    }
    WROTE.store(crate::platform::clock_ms().max(1), Ordering::SeqCst);
    let mut inner = lock();
    let Some(lesson) = inner.lesson.as_mut() else { return };
    let Some(mut writing) = lesson.writing.take() else { return };
    writing.raw.push_str(text);
    for out in writing.script.push(text) {
        put(app, lesson, &mut writing, out);
    }
    lesson.writing = Some(writing);
}

/* --------------------------------------------------------------- commands */

/// The page is up. Returns the lesson it should show.
#[tauri::command]
pub fn lesson_ready(app: AppHandle) -> Option<Snapshot> {
    let mut inner = lock();
    inner.page_up = true;
    let voice = app.state::<AppState>().settings.get().speak_replies;
    inner.lesson.as_ref().map(|l| Snapshot { lesson_id: l.id.clone(), topic: l.topic.clone(), title: l.title.clone(), events: l.events.clone(), voice })
}

#[tauri::command]
pub fn lesson_start(app: AppHandle, topic: String) -> Result<(), String> {
    start(&app, &flowship_core::lesson::topic(&topic).unwrap_or(topic))
}

#[tauri::command]
pub fn lesson_ask(app: AppHandle, text: String, played: Option<usize>) -> Result<(), String> {
    ask(&app, &text, played)
}

#[tauri::command]
pub fn lesson_stop(app: AppHandle) {
    halt(&app, Halt::Stop);
}

/// Says one line. Resolves when it was said to its end; false when voice is off or it was cut off.
#[tauri::command]
pub async fn lesson_say(app: AppHandle, text: String) -> bool {
    if !app.state::<AppState>().settings.get().speak_replies || !PLAYING.load(Ordering::SeqCst) {
        return false;
    }
    // The line after this one is made while this one is said, so it follows with no gap.
    if let Some(next) = lock().lesson.as_ref().and_then(|l| line_after(&l.events, &text)) {
        crate::voice::prepare_line(&app, &next, Tone::Teaching);
    }
    crate::voice::say_and_wait(&app, &text, Tone::Teaching).await
}

/// The next line to say after `text` (the last time it came).
fn line_after(events: &[Event], text: &str) -> Option<String> {
    let mut said = events.iter().rev().filter_map(|e| if let Event::Op { op, .. } = e { (op["op"] == "say").then(|| op["text"].as_str()).flatten() } else { None });
    let mut later = None;
    loop {
        match said.next()? {
            line if line == text => return later,
            line => later = Some(line.to_string()),
        }
    }
}

/// Pause: only the voice stops.
#[tauri::command]
pub fn lesson_quiet(app: AppHandle) {
    crate::voice::stop(&app);
}

/// The window's voice switch is Settings' "Speak replies".
#[tauri::command]
pub fn lesson_set_voice(app: AppHandle, on: bool) -> Result<(), String> {
    if !on {
        crate::voice::stop(&app);
    }
    let state = app.state::<AppState>();
    let (previous, next) = state.settings.apply_patch(&json!({ "speakReplies": on }))?;
    crate::commands::apply_side_effects(&app, &state, &previous, &next);
    Ok(())
}

/// What the learner saw, when (ms after the page heard of the turn), for the log. `turnPlayed` also ends the turn here.
#[tauri::command]
pub fn lesson_mark(name: String, ms: f64) {
    if !["window", "firstText", "firstStroke", "firstModel", "turnPlayed"].contains(&name.as_str()) || !ms.is_finite() {
        return;
    }
    if name == "turnPlayed" {
        PLAYING.store(false, Ordering::SeqCst);
    }
    log::info!("lesson: {name} {} ms", ms.round());
    if let Some(sink) = MARKS.lock().unwrap_or_else(|p| p.into_inner()).as_ref() {
        sink(&name, ms);
    }
}

type MarkSink = Box<dyn Fn(&str, f64) + Send>;
static MARKS: Mutex<Option<MarkSink>> = Mutex::new(None);

/// `flowship --latency-test` hears the marks.
pub fn watch_marks(sink: Option<MarkSink>) {
    *MARKS.lock().unwrap_or_else(|p| p.into_inner()) = sink;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn op(n: usize, op: Value) -> Event {
        Event::Op { lesson_id: "l".into(), turn: 0, n, op }
    }

    #[test]
    fn events_have_the_names_the_page_reads() {
        let v = serde_json::to_value(Event::TurnEnd { lesson_id: "l".into(), turn: 1, ok: false, error: Some("x".into()) }).unwrap();
        assert_eq!(v, json!({ "kind": "turnEnd", "lessonId": "l", "turn": 1, "ok": false, "error": "x" }));
        let v = serde_json::to_value(op(3, json!({ "op": "say", "text": "Hi" }))).unwrap();
        assert_eq!(v, json!({ "kind": "op", "lessonId": "l", "turn": 0, "n": 3, "op": { "op": "say", "text": "Hi" } }));
    }

    #[test]
    fn the_model_hears_where_it_was_cut_off() {
        let events =
            [op(0, json!({ "op": "title", "text": "T" })), op(1, json!({ "op": "say", "text": "One." })), op(2, json!({ "op": "write", "text": "w" })), op(3, json!({ "op": "say", "text": "Two." }))];
        assert_eq!(cut_at(&events, 2, true).as_deref(), Some("One."));
        assert_eq!(cut_at(&events, 3, false).as_deref(), Some("Two."), "it was still writing");
        assert_eq!(cut_at(&events, 3, true), None, "all of it was shown");
        assert_eq!(cut_at(&events, 0, false).as_deref(), Some(""));
        assert_eq!(cut_at(&[], 0, false), None);
        assert!(prompt::follow_up("Why?", Some("One.")).contains("everything up to: \"One.\""));
        assert_eq!(prompt::follow_up("Why?", None), "Why?");
        assert_eq!(line_after(&events, "One.").as_deref(), Some("Two."));
        assert_eq!(line_after(&events, "Two."), None);
        assert_eq!(line_after(&events, "Three."), None);
    }

    #[test]
    fn a_dead_connection_is_found_out_in_seconds() {
        assert!(!silent(11_999, 0, 0) && silent(12_000, 0, 0), "no first word");
        assert!(!silent(40_000, 0, 20_001) && silent(40_001, 0, 20_001), "silence after words");
    }

    #[test]
    fn every_op_the_model_is_told_about_is_one_the_reader_takes() {
        // Each example line of the prompt that is whole JSON must come through the reader.
        let mut seen = 0;
        for line in prompt::SYSTEM.lines().filter(|l| l.starts_with("{\"op\"") && !l.contains("{...}") && !l.contains("[x")) {
            let mut script = Script::default();
            let outs = script.push(line);
            assert!(matches!(outs.first(), Some(Out::Op(_))), "{line}");
            seen += 1;
        }
        assert!(seen >= 12, "{seen}");
    }
}
