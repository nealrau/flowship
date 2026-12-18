//! Planning: the context Flow plans with, the engine's `llm.plan` request,
//! reading its answer, and the built-in plans used when the on-device model
//! is unavailable, slow, or proposes something invalid. Every plan goes
//! through `flowship_core::agent::validate`, and each step's risk and approval
//! rule come from the tool catalog, never from the model.

use super::tools::describe;
use super::types::{AgentPlan, Args, PlanStep, StepStatus};
use crate::platform::AppInfo;
use flowship_core::agent::{StepDraft, fallback_plan, planner_tools, validate};
use flowship_core::known::{Known, KnownKind, squash};
use flowship_core::listen::Origin;
use serde_json::{Map, Value, json};

/// The engine's deadline for a plan; the Rust side waits a little longer.
pub const ENGINE_TIMEOUT_MS: u64 = 7500;
pub const ENGINE_WAIT_MS: u64 = 8000;
const MAX_STEPS: usize = 8;
const ON_DEVICE: &str = "Flow's on-device model";

#[derive(Clone, Debug, Default)]
pub struct Context {
    pub default_browser: Option<AppInfo>,
    pub frontmost_app: Option<AppInfo>,
    /// Approved folders as the user wrote them (for example `~/Downloads`).
    pub approved_folders: Vec<String>,
    pub windows: bool,
    /// What this Mac knows about the names in the request (D83), one line each.
    pub known: Vec<String>,
}

/// A plan ready to store: what the UI sees plus each step's arguments.
#[derive(Clone, Debug)]
pub struct BuiltPlan {
    pub plan: AgentPlan,
    pub args: Vec<Args>,
}

/// The catalog tools available on this system, in the engine's format.
pub fn engine_tools(windows: bool) -> Vec<Value> {
    planner_tools()
        .filter(|t| if windows { t.windows } else { t.macos })
        .filter_map(|t| {
            let parameters: Value = serde_json::from_str(t.parameters).ok()?;
            Some(json!({ "name": t.name, "description": t.description, "parameters": parameters }))
        })
        .collect()
}

pub fn engine_params(request: &str, ctx: &Context) -> Value {
    let mut context = Map::new();
    if let Some(b) = &ctx.default_browser {
        context.insert("defaultBrowser".into(), json!(b.name));
    }
    if let Some(a) = ctx.frontmost_app.as_ref().filter(|a| !a.name.is_empty()) {
        context.insert("frontmostApp".into(), json!(a.name));
    }
    context.insert("approvedFolders".into(), json!(ctx.approved_folders));
    if !ctx.known.is_empty() {
        context.insert("known".into(), json!(ctx.known));
    }
    let system = if ctx.windows { "Windows" } else { "macOS" };
    context.insert(
        "extra".into(),
        json!(format!(
            "The computer runs {system}. A later step can use an earlier step's result: write {{default_browser}} for the default browser's name, \
             and {{recommendation.url}} or {{recommendation.name}} for the extension that knowledge.extensions picked. \
             Never install anything directly: use handoff.install so the user clicks Install."
        )),
    );
    json!({
        "request": request,
        "tools": engine_tools(ctx.windows),
        "context": Value::Object(context),
        "maxSteps": MAX_STEPS,
        "timeoutMs": ENGINE_TIMEOUT_MS,
    })
}

/// The engine's answer, read loosely: unknown fields are ignored and values
/// that are not strings become text.
#[derive(Clone, Debug, PartialEq)]
pub struct EngineAnswer {
    pub summary: String,
    pub reasoning: Option<String>,
    pub steps: Vec<(StepDraft, Option<String>)>,
}

fn text(v: Option<&Value>) -> Option<String> {
    v.and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
}

pub fn read_engine_answer(result: &Value) -> Result<EngineAnswer, String> {
    let steps = result.get("steps").and_then(Value::as_array).ok_or("The plan had no steps list.")?;
    let mut drafts = Vec::new();
    for step in steps.iter().take(MAX_STEPS) {
        let tool = text(step.get("tool")).ok_or("A step had no tool.")?;
        let title = text(step.get("title")).unwrap_or_else(|| tool.clone());
        let args = match step.get("args") {
            Some(Value::Object(map)) => map
                .iter()
                .filter_map(|(k, v)| {
                    let value = match v {
                        Value::Null => return None,
                        Value::String(s) => s.clone(),
                        // Numbers, booleans, lists, and objects as JSON text.
                        other => other.to_string(),
                    };
                    Some((k.clone(), value))
                })
                .collect(),
            _ => Vec::new(),
        };
        drafts.push((StepDraft { title: clip_title(&title), tool, args }, text(step.get("detail"))));
    }
    Ok(EngineAnswer { summary: text(result.get("summary")).unwrap_or_default(), reasoning: text(result.get("reasoning")), steps: drafts })
}

fn clip_title(title: &str) -> String {
    super::tools::clip(title.lines().next().unwrap_or(title), 120)
}

/// Builds the plan from the engine's outcome, falling back to the built-in
/// plans when the engine failed, timed out, or proposed an invalid plan.
#[cfg(test)]
pub fn build_plan(request: &str, engine: Result<Value, String>, windows: bool, id: String, created_at: String) -> Result<BuiltPlan, String> {
    build_plan_from(Origin::Person, request, engine, windows, id, created_at)
}

/// What the log says about why a plan could not be used. A model wrote parts
/// of `reason`, and for a request the always-on listener heard those can
/// repeat the heard words (a blocked command, for example): then the log
/// keeps what happened and the reason's length, never its text.
pub fn reason_line(origin: Origin, what: &str, reason: &str) -> String {
    if origin.may_log_model_text() { format!("agent: {what} {reason}") } else { format!("agent: {what} [a heard request: the reason, {} characters, is not logged]", reason.chars().count()) }
}

/// `build_plan` for a request of this origin (it decides what the log may hold).
pub fn build_plan_from(origin: Origin, request: &str, engine: Result<Value, String>, windows: bool, id: String, created_at: String) -> Result<BuiltPlan, String> {
    let answered = engine.is_ok();
    let answer = engine.and_then(|v| read_engine_answer(&v));
    let engine_reason = match answer {
        Ok(answer) if !answer.steps.is_empty() => {
            let drafts: Vec<StepDraft> = answer.steps.iter().map(|(d, _)| d.clone()).collect();
            match validate(&drafts, windows) {
                Ok(_) => {
                    let details = answer.steps.iter().map(|(_, detail)| detail.clone()).collect();
                    let summary = if answer.summary.is_empty() { request.to_string() } else { answer.summary };
                    return Ok(assemble(request, &drafts, details, summary, answer.reasoning, ON_DEVICE.into(), windows, id, created_at));
                }
                Err(e) => format!("the on-device plan was not valid ({e:?})"),
            }
        }
        Ok(answer) => {
            // The model says its tools cannot do this. A built-in plan may still fit.
            if fallback_plan(request).is_none() {
                let summary = if answer.summary.is_empty() { "Flow's tools cannot do that yet.".to_string() } else { answer.summary };
                return Ok(BuiltPlan {
                    plan: AgentPlan { id, request: request.into(), summary, reasoning: answer.reasoning, reply: None, steps: Vec::new(), model: ON_DEVICE.into(), created_at },
                    args: Vec::new(),
                });
            }
            "the on-device model found no steps".to_string()
        }
        Err(e) => e,
    };
    log::info!("{}", reason_line(origin, "using a built-in plan because", &engine_reason));
    let drafts = fallback_plan(request).ok_or_else(|| {
        if answered {
            "Flow could not make a safe plan for that with its tools.".to_string()
        } else {
            format!("Flow could not make a plan for that. The on-device model is not available right now, and {} has no built-in plan for this request.", crate::brand::app_name())
        }
    })?;
    validate(&drafts, windows).map_err(|e| format!("Flow could not make a safe plan for that ({e:?})."))?;
    let (summary, reasoning, reply) = builtin_summary(&drafts);
    let details = vec![None; drafts.len()];
    let model = format!("{} built-in plan", crate::brand::app_name());
    let mut built = assemble(request, &drafts, details, summary, reasoning, model, windows, id, created_at);
    built.plan.reply = Some(reply);
    Ok(built)
}

/// A plan from the remote model (`model` names it), through the same
/// validation as an on-device plan. An error means the caller should ask the
/// on-device model instead: the answer was unusable, or it found no steps for
/// a request a built-in plan covers.
pub fn build_remote(request: &str, answer: &Value, model: &str, windows: bool, id: String, created_at: String) -> Result<BuiltPlan, String> {
    let answer = read_engine_answer(answer)?;
    if answer.steps.is_empty() {
        if fallback_plan(request).is_some() {
            return Err("the remote model found no steps".into());
        }
        let summary = if answer.summary.is_empty() { "Flow's tools cannot do that yet.".to_string() } else { answer.summary };
        return Ok(BuiltPlan {
            plan: AgentPlan { id, request: request.into(), summary, reasoning: answer.reasoning, reply: None, steps: Vec::new(), model: model.into(), created_at },
            args: Vec::new(),
        });
    }
    let drafts: Vec<StepDraft> = answer.steps.iter().map(|(d, _)| d.clone()).collect();
    validate(&drafts, windows).map_err(|e| format!("the remote plan was not valid ({e:?})"))?;
    let details = answer.steps.iter().map(|(_, detail)| detail.clone()).collect();
    let summary = if answer.summary.is_empty() { request.to_string() } else { answer.summary };
    Ok(assemble(request, &drafts, details, summary, answer.reasoning, model.into(), windows, id, created_at))
}

/// Smart Detection (D81): what a request needs, so the user never has to say
/// which model or key to use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    /// Flow's own tools on this Mac can do it (open an app, a folder, a page or
    /// a setting; tidy files), so Flow's on-device model plans it.
    Local,
    /// Work inside apps and pages (answering, filling in, writing, replying,
    /// clicking through): a screen task on the user's own key.
    Screen,
    /// Work inside an app the user named (D83): a screen task when a key is
    /// saved; without one, Flow's own tools try (AppleScript may do it).
    ScreenIfKey,
}

/// Verbs for reaching a person.
const PEOPLE_VERBS: &[&str] =
    &["text", "message", "msg", "email", "mail", "call", "facetime", "tell", "ask", "remind", "invite", "dm", "ping", "send", "reply", "write", "thank", "congratulate", "wish"];
/// File chores Flow's own file tools do.
const FILE_VERBS: &[&str] = &["move", "rename", "tidy", "clean", "sort", "organize", "organise", "zip", "trash", "delete", "list", "copy"];
const FILE_WORDS: &[&str] = &["file", "files", "folder", "folders", "screenshot", "screenshots", "download", "downloads", "desktop", "documents", "pdf", "pdfs"];
/// Verbs that only open, show, or close something, which Flow's own tools do.
const OPEN_VERBS: &[&str] = &["open", "launch", "start", "show", "go", "visit", "pull", "bring", "switch", "quit", "close", "hide", "take"];
/// Words that start a request politely and say nothing about it.
const POLITE: &[&str] = &["hey flow,", "hey flow", "flow,", "please", "can you", "could you", "would you", "will you", "go ahead and", "just", "and"];
/// How "open X" is said.
const OPEN_PHRASES: &[&str] = &["open up", "open", "launch", "go to", "take me to", "pull up", "bring up", "show me", "switch to", "start", "visit"];

/// "open DeltaMath in Safari" gives ("deltamath", Some("safari")): what a
/// request only opens, and the app it names to open it in.
fn open_target(request: &str) -> Option<(String, Option<String>)> {
    let lower = request.trim().to_lowercase().replace('\u{2019}', "'");
    let mut rest = lower.trim_end_matches(['.', '!', '?']).trim();
    loop {
        let before = rest;
        for lead in POLITE {
            if let Some(r) = rest.strip_prefix(lead) {
                rest = r.trim_start_matches(',').trim();
            }
        }
        if rest == before {
            break;
        }
    }
    let verb = OPEN_PHRASES.iter().find(|v| rest.starts_with(&format!("{v} ")))?;
    let mut target = rest[verb.len()..].trim();
    for lead in ["up ", "my ", "the "] {
        target = target.strip_prefix(lead).unwrap_or(target).trim();
    }
    for tail in [" please", " for me", " now"] {
        target = target.strip_suffix(tail).unwrap_or(target).trim();
    }
    let (target, within) = match target.rsplit_once(" in ") {
        Some((t, app)) if !t.is_empty() && app.split_whitespace().count() <= 3 => (t.trim(), Some(app.trim().to_string())),
        _ => (target, None),
    };
    let mut target = target;
    for tail in [" website", " site", " page", " app", " folder"] {
        target = target.strip_suffix(tail).unwrap_or(target).trim();
    }
    (!target.is_empty() && target.split_whitespace().count() <= 5).then(|| (target.to_string(), within))
}

/// "open DeltaMath" when DeltaMath is a site this Mac knows (D83): its
/// address, in the browser it is used in, without asking any model. Also
/// apps by their exact name. None when the request is anything else.
pub fn known_plan(request: &str, known: &[Known], windows: bool, id: String, created_at: String) -> Option<BuiltPlan> {
    let (target, within) = open_target(request)?;
    let key = squash(&target);
    let k = known.iter().find(|k| matches!(k.kind, KnownKind::Site | KnownKind::App) && squash(&k.name) == key)?;
    let draft = match k.kind {
        KnownKind::Site => {
            let url = k.detail.clone().filter(|d| d.starts_with("https://") || d.starts_with("http://"))?;
            let named = within.as_deref().and_then(|w| known.iter().find(|a| a.kind == KnownKind::App && a.name.eq_ignore_ascii_case(w)).map(|a| a.name.clone()));
            let browser = named.or_else(|| within.as_ref().map(|w| title_case(w))).or_else(|| k.app.clone());
            match browser {
                Some(browser) => StepDraft { title: format!("Open {} in {browser}", k.name), tool: "browser.open_tab".into(), args: vec![("browser".into(), browser), ("url".into(), url)] },
                None => StepDraft { title: format!("Open {}", k.name), tool: "open.url".into(), args: vec![("url".into(), url)] },
            }
        }
        _ => StepDraft { title: format!("Open {}", k.name), tool: "open.app".into(), args: vec![("name".into(), k.name.clone())] },
    };
    let drafts = vec![draft];
    validate(&drafts, windows).ok()?;
    let (summary, reasoning, reply) = builtin_summary(&drafts);
    let mut built = assemble(request, &drafts, vec![None], summary, reasoning, format!("{} built-in plan", crate::brand::app_name()), windows, id, created_at);
    built.plan.reply = Some(reply);
    Some(built)
}

/// What the plan of an obvious request says made it: no model did.
pub fn obvious_model() -> String {
    format!("{} Obvious mode", crate::brand::app_name())
}

/// Obvious mode (docs/obvious-mode.md): the plan for parts of a request that
/// are plain and harmless, one step per recipe, in the order they were said.
/// No model is asked. Each step's risk comes from the catalog and whether it
/// waits comes from the permission mode, as for any plan. None when a recipe
/// is not on this system.
pub fn obvious_plan(request: &str, quicks: &[flowship_core::obvious::Quick], windows: bool, id: String, created_at: String) -> Option<BuiltPlan> {
    let drafts: Vec<StepDraft> = quicks.iter().map(flowship_core::obvious::Quick::step).collect();
    validate(&drafts, windows).ok()?;
    let titles: Vec<&str> = drafts.iter().map(|d| d.title.as_str()).collect();
    let summary = format!("{}.", titles.join(", then "));
    let reasoning = format!("Obvious mode: this request is plain, so {} did it from a fixed recipe on this computer. No model planned it.", crate::brand::assistant_name());
    let mut built = assemble(request, &drafts, vec![None; drafts.len()], summary, Some(reasoning), obvious_model(), windows, id, created_at);
    // Nothing is said before it is done: the result is the line, said once.
    built.plan.reply = Some(String::new());
    Some(built)
}

fn title_case(s: &str) -> String {
    s.split_whitespace().map(flowship_core::token::capitalize).collect::<Vec<_>>().join(" ")
}

/// Verbs for work inside apps and pages.
const SCREEN_VERBS: &[&str] = &[
    "complete",
    "finish",
    "solve",
    "answer",
    "fill",
    "write",
    "draft",
    "reply",
    "respond",
    "summarize",
    "summarise",
    "review",
    "edit",
    "proofread",
    "translate",
    "research",
    "compare",
    "book",
    "schedule",
    "practice",
    "practise",
    "study",
    "grade",
    "submit",
    "type",
    "click",
    // One clear action on screen goes straight to the screen task, which plans and acts in one turn (Agent speed).
    "press",
    "tap",
    "tick",
    "untick",
    "toggle",
    "scroll",
    "watch",
    "listen",
    "transcribe",
    "comment",
    "post",
    "rsvp",
    "unsubscribe",
    "checkout",
];
/// Things that live inside apps and pages.
const SCREEN_THINGS: &[&str] = &[
    "homework",
    "assignment",
    "assignments",
    "worksheet",
    "quiz",
    "quizzes",
    "test",
    "exam",
    "lesson",
    "problems",
    "questions",
    "essay",
    "form",
    "email",
    "emails",
    "inbox",
    "message",
    "messages",
    "document",
    "doc",
    "spreadsheet",
    "slides",
    "presentation",
    "article",
    "cart",
    "flight",
    "flights",
    "hotel",
    "reservation",
    "meeting",
    "deltamath",
    "canvas",
    "classroom",
    "khan",
    "quizlet",
    "schoology",
    "ixl",
];
/// Ways of pointing at what is on screen now.
const ON_SCREEN: &[&str] = &["this page", "this tab", "the tab", "my tabs", "on screen", "on my screen", "what's on", "what is on", "this window", "this site", "this video", "this email"];
/// A request this long is several things at once.
const LONG_REQUEST_WORDS: usize = 18;

/// Smart Detection: whether a request fits Flow's own tools or needs work on
/// screen. `known` is what this Mac knows about the names in it (D83):
/// "DeltaMath" is a site, so "check my grades on deltamath" is work inside a
/// site; "Ashlee" is a person, so "text Ashlee" means reaching someone.
pub fn fit(request: &str, known: &[Known]) -> Fit {
    let lower = request.to_lowercase().replace('\u{2019}', "'");
    let words: Vec<&str> = lower.split(|c: char| !c.is_alphanumeric() && c != '\'').filter(|w| !w.is_empty()).collect();
    let has = |list: &[&str]| words.iter().any(|w| list.contains(w));
    let doing = words.contains(&"do") || lower.contains("for me");
    // Work inside apps wins even when a built-in plan matches part of it ("open DeltaMath and do the assignment").
    if has(SCREEN_VERBS) || (doing && has(SCREEN_THINGS)) || ON_SCREEN.iter().any(|p| lower.contains(p)) {
        return Fit::Screen;
    }
    let only_opens = open_target(request).is_some();
    let named = |kind: KnownKind| known.iter().any(|k| k.kind == kind);
    // Tidying files stays with Flow's file tools, whatever the files are about.
    let file_chore = is_file_chore(request, known);
    if named(KnownKind::Person) && has(PEOPLE_VERBS) && !file_chore {
        return Fit::Screen;
    }
    if file_chore {
        return Fit::Local;
    }
    if !only_opens && named(KnownKind::Site) {
        return Fit::Screen;
    }
    if !only_opens && named(KnownKind::App) && words.iter().any(|w| w.len() > 2 && !OPEN_VERBS.contains(w) && is_verb_like(w)) {
        return Fit::ScreenIfKey;
    }
    if fallback_plan(request).is_some() {
        return Fit::Local;
    }
    // A plain question ("what's the weather in Paris", "where is the export button?") is answered by
    // the model on a saved key, which can search the web and point at the screen (web.rs, draw.rs).
    if !only_opens && is_question(&lower, &words) {
        return Fit::ScreenIfKey;
    }
    if words.len() > LONG_REQUEST_WORDS { Fit::Screen } else { Fit::Local }
}

/// Words a question starts with.
const QUESTION_WORDS: &[&str] = &[
    "what", "what's", "whats", "who", "who's", "whose", "whom", "where", "where's", "when", "when's", "which", "why", "how", "how's", "is", "are", "was", "were", "does", "did", "will", "should",
    "can", "could",
];

/// A question: it ends with a question mark or starts with a question word.
fn is_question(lower: &str, words: &[&str]) -> bool {
    lower.trim_end().ends_with('?') || words.first().is_some_and(|w| QUESTION_WORDS.contains(w))
}

/// Tidying files ("move my screenshots into Archive"): Flow's own file tools do it in the approved
/// folders, with no window to read, so it is planned for them rather than worked on screen.
pub fn is_file_chore(request: &str, known: &[Known]) -> bool {
    let lower = request.to_lowercase().replace('\u{2019}', "'");
    let words: Vec<&str> = lower.split(|c: char| !c.is_alphanumeric() && c != '\'').filter(|w| !w.is_empty()).collect();
    let has = |list: &[&str]| words.iter().any(|w| list.contains(w));
    has(FILE_VERBS) && (known.iter().any(|k| k.kind == KnownKind::Place) || has(FILE_WORDS))
}

/// Agent speed: whether a request goes straight to a screen task on the saved key, with no
/// separate planning call first. Only a file chore (Flow's file tools) and a request one of Flow's
/// built-in plans covers (no model at all) keep a plan of their own; everything else the screen
/// loop plans inline in its first turn, which saves a whole model call and its disclosure question.
pub fn straight_to_screen(fit: Fit, request: &str, known: &[Known], have_key: bool) -> bool {
    have_key && (fit != Fit::Local || (!is_file_chore(request, known) && fallback_plan(request).is_none()))
}

/// Verbs that ask for work inside an app: "play", "make", "add", "find".
fn is_verb_like(word: &str) -> bool {
    const WORK: &[&str] = &[
        "play", "pause", "skip", "make", "create", "add", "new", "find", "search", "look", "change", "set", "turn", "move", "copy", "paste", "save", "export", "share", "rename", "delete", "remove",
        "start", "record", "join", "mute", "unmute", "sort", "filter", "print", "download", "upload", "sign", "log", "check", "update", "install", "buy", "order", "pay", "cancel",
    ];
    WORK.contains(&word)
}

/// What a screen task runs on, for the plan's model line.
pub fn screen_model_label(provider: &str, provider_name: &str, model: &str) -> String {
    match provider {
        "anthropic" => "Claude, with your Anthropic key".into(),
        // Premium picks its model on the service and needs no key of the user's.
        crate::code::PREMIUM => provider_name.to_string(),
        _ => format!("{model}, with your {provider_name} key"),
    }
}

/// A request too big for Flow's on-device model when no saved key can take
/// it: no steps, and a plain line on what would let Flow do it.
pub fn needs_key_plan(request: &str, why: &str, id: String, created_at: String) -> BuiltPlan {
    BuiltPlan {
        plan: AgentPlan { id, request: request.into(), summary: why.into(), reasoning: None, reply: Some(why.into()), steps: Vec::new(), model: ON_DEVICE.into(), created_at },
        args: Vec::new(),
    }
}

/// A screen task (D79): one step that works on screen with the model on the
/// user's key (`model`, from `screen_model_label`) until the request is done.
/// `goal` is what the task is told: the request, and any context with it.
pub fn screen_task_plan(request: &str, goal: &str, model: &str, id: String, created_at: String) -> BuiltPlan {
    let step = PlanStep {
        id: "s1".into(),
        title: "Work on it on screen".into(),
        detail: Some(request.to_string()),
        tool: "screen.task".into(),
        risk: "read".into(),
        needs_approval: false,
        status: StepStatus::Pending,
        result: None,
        verdict: None,
        reason: None,
        args: None,
    };
    BuiltPlan {
        plan: AgentPlan {
            id,
            request: request.into(),
            summary: request.into(),
            reasoning: Some("Flow reads your open apps and tabs as text, acts one step at a time, and checks each result. Each action asks for your OK where your permission mode says so.".into()),
            // Nothing said before the work starts (owner, 2026-12-17: no "Got it, I'll work in
            // your open app"): Flow's first words are what it does. Empty, not None, so the
            // runtime does not fall back to reading the request back either.
            reply: Some(String::new()),
            steps: vec![step],
            model: model.into(),
            created_at,
        },
        args: vec![vec![("goal".to_string(), goal.to_string())]],
    }
}

/// What "made" a plan that only says what was settled as the request was read.
const SAID: &str = "Scheduled";

/// A request that was settled as it was read (a session saved for later): no steps, one line.
pub fn said_plan(request: &str, line: &str, id: String, created_at: String) -> BuiltPlan {
    let mut built = needs_key_plan(request, line, id, created_at);
    built.plan.model = SAID.into();
    built
}

/// Nothing is left to do or to show a window for.
pub fn is_said(plan: &AgentPlan) -> bool {
    plan.steps.is_empty() && plan.model == SAID
}

/// A lesson (docs/lessons.md): one step that opens the lesson window. `topic` is empty for a question about the
/// lesson that is open.
pub fn lesson_plan(request: &str, topic: &str, id: String, created_at: String) -> BuiltPlan {
    let mut built = screen_task_plan(request, topic, "Lesson", id, created_at);
    let step = &mut built.plan.steps[0];
    step.tool = super::runtime::LESSON.into();
    step.title = if topic.is_empty() { "Ask about the lesson".into() } else { format!("Teach: {}", flowship_core::lesson::title(topic)) };
    step.detail = None;
    built.plan.reasoning = None;
    built.args = vec![vec![("topic".to_string(), topic.to_string())]];
    built
}

/// Planning with the user's key failed (the provider rejected the request,
/// or declined): the user reads why in one plain line before what Flow does
/// instead, rather than the fallback happening silently.
pub fn note_remote_failure(built: &mut BuiltPlan, why: &str) {
    let line = format!("{} I went on another way.", failure_line(why));
    built.plan.reply = Some(match built.plan.reply.take().filter(|r| !r.trim().is_empty()) {
        Some(reply) => format!("{line} {reply}"),
        None => line,
    });
}

fn failure_line(why: &str) -> String {
    // Every Premium error names the service; any other is about the user's own key.
    let premium = crate::code::premium::name();
    let with = if why.contains(&premium) { premium } else { "your key".to_string() };
    format!("Planning with {with} did not work: {}.", why.trim().trim_end_matches('.'))
}

/// An error that ends planning, with the reason the key could not plan in front of it.
pub fn with_remote_failure(error: &str, why: Option<&str>) -> String {
    match why {
        Some(why) => format!("{} {error}", failure_line(why)),
        None => error.to_string(),
    }
}

/// The summary, the reasoning, and what Flow says about a built-in plan.
fn builtin_summary(drafts: &[StepDraft]) -> (String, Option<String>, String) {
    if drafts.iter().any(|d| d.tool == "handoff.install") {
        return (
            "Install a well-regarded ad blocker in your default browser.".into(),
            Some("Your default browser decides which store to use. Installing software changes your computer, so the last step waits for your OK.".into()),
            "Here's my plan: find your default browser, pick a trusted ad blocker for it, and open its store page. You'll click Install yourself.".into(),
        );
    }
    let titles: Vec<&str> = drafts.iter().map(|d| d.title.as_str()).collect();
    let reply = format!("I'll {}.", flowship_core::spoken::lower_first(&titles.join(", then ")));
    (format!("{}.", titles.join(", then ")), None, reply)
}

#[allow(clippy::too_many_arguments)]
fn assemble(request: &str, drafts: &[StepDraft], details: Vec<Option<String>>, summary: String, reasoning: Option<String>, model: String, windows: bool, id: String, created_at: String) -> BuiltPlan {
    let valid = validate(drafts, windows).unwrap_or_default();
    let steps = valid
        .iter()
        .zip(details)
        .enumerate()
        .map(|(i, (v, detail))| PlanStep {
            id: format!("s{}", i + 1),
            title: v.title.clone(),
            // The exact address, script, or paths when they are already known.
            detail: describe(v.tool, &v.args, windows).or(detail).or_else(|| (v.tool == "handoff.install").then(handoff_preview)),
            tool: v.tool.to_string(),
            risk: v.risk.id().to_string(),
            // The catalog's default until the permission mode decides (Runtime::insert).
            needs_approval: v.needs_approval,
            status: StepStatus::Pending,
            result: None,
            verdict: None,
            reason: None,
            args: Some(v.args.iter().cloned().collect()),
        })
        .collect();
    BuiltPlan { plan: AgentPlan { id, request: request.into(), summary, reasoning, reply: None, steps, model, created_at }, args: valid.into_iter().map(|v| v.args).collect() }
}

/// Before the store page is known: what the install step will ask of the user.
fn handoff_preview() -> String {
    format!("You click Install in the store. {} never installs on its own.", crate::brand::app_name())
}

#[cfg(test)]
mod tests {
    /// A reason a model wrote can repeat heard words: for a heard request the log keeps its length only.
    #[test]
    fn heard_plan_reasons_are_logged_as_lengths_only() {
        let reason = "the remote plan was not valid (ShellNotAllowed(\"rm -rf ~/Documents heard-words-canary\"))";
        let heard = reason_line(Origin::Heard, "the remote plan could not be used:", reason);
        assert!(!heard.contains("heard-words-canary") && !heard.contains("rm -rf"), "{heard}");
        assert!(heard.starts_with("agent: the remote plan could not be used:") && heard.contains(&format!("{} characters", reason.chars().count())), "{heard}");
        let own = reason_line(Origin::Person, "the remote plan could not be used:", reason);
        assert!(own.contains("heard-words-canary"), "the person's own request logs the reason as before");
    }

    use super::*;

    fn build(request: &str, engine: Result<Value, String>) -> Result<BuiltPlan, String> {
        build_plan(request, engine, false, "p1".into(), "2026-12-02T10:00:00.000Z".into())
    }

    #[test]
    fn a_screen_task_starts_without_an_opener() {
        let built = screen_task_plan("Do my homework", "Do my homework", "Claude", "p1".into(), "2026-12-17T10:00:00.000Z".into());
        assert_eq!(built.plan.reply.as_deref(), Some(""), "no \"On it\" or \"Got it\" before the work");
    }

    #[test]
    fn plan_schema_rejected_or_declined_planning_is_said_plainly() {
        // The body Anthropic sends with a 400 for a schema too complex to compile, read as the app reads it.
        let recorded = r#"{"type":"error","error":{"type":"invalid_request_error","message":"Schema is too complex for compilation."},"request_id":"req_1"}"#;
        let why = crate::code::net::http_error("Anthropic", 400, recorded);
        let mut built = screen_task_plan("Do my math homework", "Do my math homework", "Groq", "p1".into(), "2026-12-04T10:00:00.000Z".into());
        note_remote_failure(&mut built, &why);
        let reply = built.plan.reply.unwrap();
        assert!(reply.starts_with("Planning with your key did not work: Anthropic did not accept the request (Schema is too complex for compilation.). I went on another way."), "{reply}");
        assert!(reply.ends_with("I went on another way."), "{reply}");
        // With no other way to go on, the error the user sees still starts with that line.
        let ended = with_remote_failure("Add an API key in Code, Key and folder.", Some(&why));
        assert!(ended.starts_with("Planning with your key did not work: Anthropic did not accept the request") && ended.ends_with("Add an API key in Code, Key and folder."));
        assert_eq!(with_remote_failure("x", None), "x");
        // Premium is not the user's key, and the line says so.
        let paced = with_remote_failure("Add an API key.", Some("FlowShip Premium is pacing itself after heavy use and could plan again in about 4 minutes"));
        assert!(paced.starts_with("Planning with FlowShip Premium did not work: FlowShip Premium is pacing itself"), "{paced}");
    }

    #[test]
    fn engine_params_follow_the_protocol() {
        let ctx = Context {
            default_browser: Some(AppInfo { id: "com.apple.Safari".into(), name: "Safari".into() }),
            frontmost_app: None,
            approved_folders: vec!["~/Downloads".into()],
            windows: false,
            known: Vec::new(),
        };
        let p = engine_params("install an ad blocker", &ctx);
        assert_eq!(p["request"], "install an ad blocker");
        assert_eq!(p["context"]["defaultBrowser"], "Safari");
        assert!(p["context"].get("frontmostApp").is_none(), "unknown values are left out, not null");
        assert_eq!(p["context"]["approvedFolders"][0], "~/Downloads");
        let tools = p["tools"].as_array().unwrap();
        assert!(tools.iter().all(|t| t["parameters"]["type"] == "object"), "schemas are JSON objects, not strings");
        assert!(tools.iter().any(|t| t["name"] == "script.applescript"));
        let windows = engine_tools(true);
        assert!(!windows.iter().any(|t| t["name"] == "script.applescript" || t["name"] == "shortcuts.run"));
    }

    #[test]
    fn a_valid_engine_plan_keeps_catalog_risk() {
        let answer = json!({
            "summary": "Tidy your downloads.",
            "reasoning": "List first, then trash the installer.",
            "steps": [
                {"title": "Look in Downloads", "tool": "files.list", "args": {"folder": "~/Downloads"}},
                {"title": "Remove the old installer", "tool": "files.trash", "args": {"path": "~/Downloads/setup.dmg"}, "detail": "It is 2 GB."},
                {"title": "Open the docs", "tool": "open.url", "args": {"url": "https://example.com", "ignored": null, "count": 3}}
            ],
            "latencyMs": 900
        });
        let built = build("tidy my downloads", Ok(answer)).unwrap();
        let plan = &built.plan;
        assert_eq!(plan.model, ON_DEVICE);
        assert_eq!(plan.summary, "Tidy your downloads.");
        assert_eq!(plan.steps.len(), 3);
        assert_eq!((plan.steps[0].risk.as_str(), plan.steps[0].needs_approval), ("read", false));
        assert_eq!((plan.steps[1].risk.as_str(), plan.steps[1].needs_approval), ("delete", true));
        assert_eq!(plan.steps[1].detail.as_deref(), Some("Moves ~/Downloads/setup.dmg to the Trash."));
        let mut args = built.args[2].clone();
        args.sort();
        assert_eq!(args, vec![("count".to_string(), "3".to_string()), ("url".to_string(), "https://example.com".to_string())]);
        assert!(plan.steps.iter().all(|s| s.status == StepStatus::Pending));
    }

    #[test]
    fn invalid_engine_plans_fall_back() {
        let invented = json!({"summary": "x", "steps": [{"title": "Install", "tool": "brew.install", "args": {"name": "ublock"}}]});
        let built = build("install the best ad blocker extension", Ok(invented)).unwrap();
        assert!(built.plan.model.contains("built-in"));
        assert_eq!(built.plan.steps.len(), 4);

        let unsafe_shell = json!({"steps": [{"title": "Clean", "tool": "shell.run", "args": {"command": "rm -rf ~/Downloads"}}]});
        let err = build("clean my downloads", Ok(unsafe_shell)).unwrap_err();
        assert!(err.contains("could not make a safe plan"), "{err}");
        let err = build("clean my downloads", Err("unavailable".into())).unwrap_err();
        assert!(err.contains("not available"), "{err}");

        let garbage = json!({"oops": true});
        assert!(build("open github.com", Ok(garbage)).unwrap().plan.steps[0].tool == "open.url");
        assert!(build("open github.com", Err("timeout".into())).unwrap().plan.model.contains("built-in"));
    }

    #[test]
    fn an_empty_engine_plan_explains_why() {
        let none = json!({"summary": "There is no tool for ordering food.", "steps": []});
        let built = build("order me a pizza", Ok(none)).unwrap();
        assert!(built.plan.steps.is_empty());
        assert_eq!(built.plan.summary, "There is no tool for ordering food.");
    }

    #[test]
    fn the_ad_blocker_plan_shows_its_handoff() {
        let built = build("Use my settings and install an extension that is the best ad blocker", Err("unavailable".into())).unwrap();
        let steps = &built.plan.steps;
        assert_eq!(steps.iter().map(|s| s.tool.as_str()).collect::<Vec<_>>(), ["system.default_browser", "knowledge.extensions", "open.url", "handoff.install"]);
        assert_eq!(steps[3].risk, "install");
        assert!(steps[3].needs_approval);
        assert_eq!(steps[2].detail, None, "the store address is not known until the recommendation runs");
        assert_eq!(steps[3].detail.as_deref(), Some("You click Install in the store. FlowShip never installs on its own.".replace("FlowShip", crate::brand::app_name()).as_str()));
        assert!(built.plan.reasoning.is_some());
    }

    #[test]
    fn remote_plans_pass_the_same_checks_and_name_their_model() {
        let model = "claude-opus-5-5 on Anthropic (remote)";
        let remote = |answer: Value, request: &str| build_remote(request, &answer, model, false, "p2".into(), "2026-12-02T10:00:00.000Z".into());
        let good = json!({ "summary": "Open the page.", "reasoning": "It is a link.", "steps": [{ "tool": "open.url", "title": "Open the page", "args": { "url": "https://example.com" } }] });
        let built = remote(good, "open example.com").unwrap();
        assert_eq!(built.plan.model, model);
        assert_eq!(built.plan.steps[0].tool, "open.url");
        assert_eq!(built.plan.steps[0].risk, "read", "the catalog sets the risk, never the model");
        // A tool the catalog does not have, or a shell command off the read-only list, is not used.
        // (Addresses and arguments are checked when the step runs, as for on-device plans.)
        assert!(remote(json!({ "summary": "", "reasoning": "", "steps": [{ "tool": "shell.rm", "title": "x", "args": {} }] }), "x").is_err());
        assert!(remote(json!({ "summary": "", "reasoning": "", "steps": [{ "tool": "shell.run", "title": "x", "args": { "command": "rm -rf ~" } }] }), "x").is_err());
        // No steps: the built-in plan gets its turn when one exists...
        assert!(remote(json!({ "summary": "Can't.", "reasoning": "", "steps": [] }), "install an ad blocker").is_err());
        // ...and otherwise the remote model's answer stands.
        let none = remote(json!({ "summary": "Flow cannot order food.", "reasoning": "", "steps": [] }), "order me a pizza").unwrap();
        assert!(none.plan.steps.is_empty());
        assert_eq!(none.plan.summary, "Flow cannot order food.");
        assert!(remote(json!({ "summary": "no list" }), "x").is_err());
    }

    /// Notch speed: with a key, nothing waits for a separate planning call except a file chore
    /// (Flow's file tools) and a request a built-in plan covers (no model at all).
    #[test]
    fn notch_speed_requests_go_straight_to_the_screen_loop() {
        for request in ["what's on my screen?", "summarize this page", "find the cheapest flight to Denver", "reply to the last message"] {
            assert!(straight_to_screen(fit(request, &[]), request, &[], true), "{request}");
        }
        assert!(!straight_to_screen(fit("tidy my screenshots", &[]), "tidy my screenshots", &[], true), "a file chore keeps Flow's file tools");
        let built_in = "turn on do not disturb";
        if fallback_plan(built_in).is_some() {
            assert!(!straight_to_screen(Fit::Local, built_in, &[], true), "a built-in plan needs no model");
        }
        assert!(!straight_to_screen(Fit::Local, "what's on my screen?", &[], false), "no key, no screen task");
        // Plain questions go straight into the loop too, where the model can search the web.
        for question in ["what's the weather in Paris?", "who won the game last night", "where is the export button?"] {
            assert!(straight_to_screen(fit(question, &[]), question, &[], true), "{question}");
        }
    }

    #[test]
    fn smart_detection_sends_work_inside_apps_to_the_screen() {
        for big in [
            "use my computer and complete the deltamath assignment in safari",
            "Do the AP Music Theory assignment for me in safari. Find the tab and work in ghost mode while I do something else",
            "reply to Ashlee's email and say Tuesday works",
            "summarize this page",
            "fill out the field trip form",
            "what's on my screen right now",
            "Open DeltaMath in Safari and do the assignment",
        ] {
            assert_eq!(fit(big, &[]), Fit::Screen, "{big}");
        }
        // Plain questions go to the model on a key, which can search the web and point at things.
        for question in ["what's the weather in Paris tomorrow", "Who won the Super Bowl?", "where is the export button?", "how tall is the Eiffel Tower"] {
            assert_eq!(fit(question, &[]), Fit::ScreenIfKey, "{question}");
        }
        assert_eq!(fit("can you open Safari", &[]), Fit::Local, "a polite open is still only an open");
        for small in [
            "Open my Downloads folder",
            "Open Display settings",
            "open Safari",
            "turn on do not disturb",
            "tidy my screenshots",
            "Use my settings and install an extension that is the best ad blocker",
        ] {
            assert_eq!(fit(small, &[]), Fit::Local, "{small}");
        }
        assert_eq!(screen_model_label("anthropic", "Anthropic", "claude-opus-5-5"), "Claude, with your Anthropic key");
        assert_eq!(screen_model_label("openai", "OpenAI", "gpt-6"), "gpt-6, with your OpenAI key");
        assert_eq!(screen_model_label("premium", "FlowShip Premium", ""), "FlowShip Premium");
        let asked = needs_key_plan("do my homework", "Add a key.", "p".into(), "t".into());
        assert!(asked.plan.steps.is_empty() && asked.plan.summary == "Add a key.");
    }

    fn mac() -> Vec<Known> {
        vec![
            Known::new(KnownKind::Site, "DeltaMath").detail("https://www.deltamath.com").app("Safari").uses(40),
            Known::new(KnownKind::Site, "GitHub").detail("https://github.com"),
            Known::new(KnownKind::Person, "Ashlee Smith"),
            Known::new(KnownKind::App, "Spotify"),
            Known::new(KnownKind::App, "Safari"),
            Known::new(KnownKind::Place, "Flowship").detail("~/Desktop/Projects/Flowship"),
        ]
    }

    #[test]
    fn what_the_mac_knows_makes_detection_sharper() {
        let k = mac();
        let pick = |names: &[&str]| k.iter().filter(|x| names.contains(&x.name.as_str())).cloned().collect::<Vec<_>>();
        // Before (D81) these looked like small requests; the names say what they are.
        assert_eq!(fit("check my grades on deltamath", &[]), Fit::Local);
        assert_eq!(fit("check my grades on deltamath", &pick(&["DeltaMath"])), Fit::Screen);
        assert_eq!(fit("text Ashlee that I'm running late", &pick(&["Ashlee Smith"])), Fit::Screen);
        assert_eq!(fit("play my liked songs in spotify", &pick(&["Spotify"])), Fit::ScreenIfKey);
        // Opening stays on this Mac, and so do folders and quitting apps.
        assert_eq!(fit("open DeltaMath", &pick(&["DeltaMath"])), Fit::Local);
        assert_eq!(fit("please go to github", &pick(&["GitHub"])), Fit::Local);
        assert_eq!(fit("quit Spotify", &pick(&["Spotify"])), Fit::Local);
        assert_eq!(fit("open the Flowship folder", &pick(&["Flowship"])), Fit::Local);
        // A person named without a way of reaching them is not a screen task by itself.
        assert_eq!(fit("open the Ashlee folder", &pick(&["Ashlee Smith"])), Fit::Local);
        // File chores stay with Flow's file tools, even when a site or app is named.
        assert_eq!(fit("move my deltamath screenshots to the Flowship folder", &pick(&["DeltaMath", "Flowship"])), Fit::Local);
    }

    #[test]
    fn known_sites_and_apps_open_without_a_model() {
        let k = mac();
        let plan = |request: &str| known_plan(request, &k, false, "p".into(), "t".into());
        let built = plan("open DeltaMath").unwrap();
        let step = &built.plan.steps[0];
        assert_eq!(step.tool, "browser.open_tab");
        assert_eq!(step.title, "Open DeltaMath in Safari");
        let mut args = built.args[0].clone();
        args.sort();
        assert_eq!(args, vec![("browser".to_string(), "Safari".to_string()), ("url".to_string(), "https://www.deltamath.com".to_string())]);
        assert!(built.plan.model.contains("built-in"));
        assert_eq!(built.plan.reply.as_deref(), Some("I'll open DeltaMath in Safari."));
        // Said with "delta math", politely, or naming the browser.
        assert_eq!(plan("Can you open delta math please?").unwrap().args[0].iter().find(|(k, _)| k == "url").unwrap().1, "https://www.deltamath.com");
        let in_chrome = plan("go to deltamath in google chrome").unwrap();
        assert!(in_chrome.args[0].contains(&("browser".to_string(), "Google Chrome".to_string())), "{:?}", in_chrome.args);
        // A site with no browser of its own opens in the default browser.
        assert_eq!(plan("open github").unwrap().plan.steps[0].tool, "open.url");
        assert_eq!(plan("launch spotify").unwrap().args[0], vec![("name".to_string(), "Spotify".to_string())]);
        // Anything else is for the planner.
        assert!(plan("open DeltaMath and do the assignment").is_none());
        assert!(plan("open the Flowship folder").is_none(), "folders are planned with their path");
        assert!(plan("open zoom").is_none());
        assert!(plan("check deltamath").is_none());
    }

    #[test]
    fn plans_hear_what_the_mac_knows() {
        let ctx = Context { known: vec!["DeltaMath is a website the user visits at https://www.deltamath.com, usually in Safari.".into()], ..Context::default() };
        let p = engine_params("open deltamath", &ctx);
        assert_eq!(p["context"]["known"][0], "DeltaMath is a website the user visits at https://www.deltamath.com, usually in Safari.");
        assert!(engine_params("x", &Context::default())["context"].get("known").is_none());
    }
}
