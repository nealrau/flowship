//! Each Flow MCP tool on top of the `uia` layer, under the rules of
//! docs/mcp-protocol.md: `status` never waits; reading needs only the
//! client's first-use approval; presses, values, typing, keys, and menus go
//! through `ui_risk::decide_ui`; `open` through `permissions::decide` with
//! the Agent's open tools; `scroll` pauses only where look-ups ask; `point`
//! and `say` never pause. Arguments are checked again here, since any
//! process of the same user can open the socket.

// A failed call carries its reply body and verdict back to the socket as they are.
#![allow(clippy::result_large_err)]

use super::server::{Cancel, Events, Server, disabled};
use crate::agent::{Mode, Outcome};
use crate::uia::sight::{self, Line, SightOptions};
use crate::uia::{Act, Direction, FieldQuestion, Permit, RunCtx, Sight, UiTarget, UiaError};
use flowship_core::agent::{Risk, ValidStep};
use flowship_core::permissions::{self, PermissionMode, Rule, Verdict};
use flowship_core::ui_risk::{self, UiAction, UiKind};
use flowship_mcp::wire::{CallParams, ErrorBody, Verdict as WireVerdict, code};
use serde_json::{Value, json};
use std::sync::Arc;

pub type Reply = Result<(Value, Option<WireVerdict>), (ErrorBody, Option<WireVerdict>)>;

/// Each client's last reading (app, window title, lines), so an action can say what changed.
static LAST: std::sync::Mutex<Option<std::collections::HashMap<String, (String, String, Vec<Line>)>>> = std::sync::Mutex::new(None);

fn remember(client: &str, seen: &Sight) {
    let mut last = LAST.lock().unwrap_or_else(|p| p.into_inner());
    let title = seen.window.as_ref().map(|w| w.title.clone()).unwrap_or_default();
    last.get_or_insert_with(Default::default).insert(client.to_string(), (format!("pid:{}", seen.app.pid), title, seen.lines.clone()));
}

/// What changed since the client's last reading of the same window, or the new reading.
fn changes_since(client: &str, now: &Sight) -> String {
    let before = LAST.lock().unwrap_or_else(|p| p.into_inner()).as_ref().and_then(|m| m.get(client).cloned());
    let key = format!("pid:{}", now.app.pid);
    let title = now.window.as_ref().map(|w| w.title.clone()).unwrap_or_default();
    let out = match before {
        Some((k, t, lines)) if k == key && t == title => {
            let c = sight::changes(&lines, &now.lines);
            if c.is_big() { format!("The screen changed a lot. It now shows:\n{}", now.render()) } else { sight::describe(&c, 40) }
        }
        _ => format!("Now showing:\n{}", now.render()),
    };
    remember(client, now);
    out
}

fn error(code: &str, message: impl Into<String>) -> ErrorBody {
    ErrorBody { code: code.into(), message: message.into(), data: None }
}

fn invalid(message: impl Into<String>) -> (ErrorBody, Option<WireVerdict>) {
    (error(code::INVALID_PARAMS, message), None)
}

/// The Flow MCP error for a `uia` error.
pub fn uia_error(e: &UiaError) -> ErrorBody {
    let mut body = error(e.code(), e.to_string());
    match e {
        UiaError::NoAccessibility => body.data = Some(json!({ "permission": "accessibility" })),
        UiaError::NoScreenRecording => body.data = Some(json!({ "permission": "screen_recording" })),
        UiaError::NeedsApproval(_) => body.code = code::DENIED.into(),
        _ => {}
    }
    body
}

fn text<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
}

fn required<'a>(args: &'a Value, key: &str, max: usize) -> Result<&'a str, (ErrorBody, Option<WireVerdict>)> {
    let value = args.get(key).and_then(Value::as_str).ok_or_else(|| invalid(format!("{key} is required and must be text.")))?;
    if value.trim().is_empty() || value.chars().count() > max {
        return Err(invalid(format!("{key} must have 1 to {max} characters.")));
    }
    Ok(value)
}

fn number(args: &Value, key: &str, default: u64, min: u64, max: u64) -> Result<u64, (ErrorBody, Option<WireVerdict>)> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(v) => v.as_u64().filter(|n| (min..=max).contains(n)).ok_or_else(|| invalid(format!("{key} must be a whole number from {min} to {max}."))),
    }
}

/// Runs blocking `uia` work on a blocking thread.
pub(super) async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T, (ErrorBody, Option<WireVerdict>)> {
    tokio::task::spawn_blocking(f).await.map_err(|_| (error(code::INTERNAL_ERROR, "FlowShip hit an internal error."), None))
}

pub async fn run(server: &Arc<Server>, call: &CallParams, cancel: &Cancel, events: &Events) -> Reply {
    let side = server.side().clone();
    if !side.enabled() {
        return Err((disabled(), None));
    }
    let args = &call.arguments;
    let client = &call.client;
    let display = client.display_name.clone();
    if call.tool == "status" {
        return Ok((status(server, &call.client).await, None));
    }
    // First-time setup (idea 13): the state flag never waits; the questions and answers need the client's OK.
    match call.tool.as_str() {
        "setup_status" => return Ok((super::setup::status(server, &call.client), None)),
        "setup_next" => return super::setup::next(server, call, cancel, events).await,
        "setup_answer" | "setup_skip" => return super::setup::step(server, call, cancel, events).await,
        _ => {}
    }
    server.client_ok(client, cancel, events).await.map_err(|e| (e, None))?;
    let uia = side.uia();
    match call.tool.as_str() {
        "screen" if text(args, "format").unwrap_or("text") == "text" => {
            let app = text(args, "app").map(str::to_string);
            let more = args.get("more").and_then(Value::as_bool).unwrap_or(false);
            let options = SightOptions { max_chars: if more { 30_000 } else { SightOptions::default().max_chars } };
            let reader = uia.clone();
            let shown = display.clone();
            let seen = blocking(move || {
                reader.reading(Some(&shown), "Reading the screen");
                reader.sight(app.as_deref(), options)
            })
            .await?
            .map_err(|e| (uia_error(&e), None))?;
            remember(&display, &seen);
            let window = seen.window.as_ref().map(|w| format!(" (window \"{}\")", w.title)).unwrap_or_default();
            side.log(Some(&display), "ui.screen", &format!("Read {}{window} as text: {} lines.", seen.app.name, seen.lines.len()), Outcome::Done);
            server.used(client, false);
            Ok((json!({ "app": seen.app, "window": seen.window, "focused": seen.focused, "elements": [], "truncated": seen.note.is_some(), "text": seen.render() }), None))
        }
        "tabs" => tabs(server, call, cancel, events).await,
        "screen" => {
            let app = text(args, "app").map(str::to_string);
            let max = number(args, "max_elements", 200, 1, 1000)? as usize;
            let reader = uia.clone();
            let shown = display.clone();
            let outline = blocking(move || {
                reader.reading(Some(&shown), "Reading the screen");
                reader.outline(app.as_deref(), max)
            })
            .await?
            .map_err(|e| (uia_error(&e), None))?;
            let window = outline.window.as_ref().map(|w| format!(" (window \"{}\")", w.title)).unwrap_or_default();
            side.log(Some(&display), "ui.screen", &format!("Read {}{window}: {} elements.", outline.app.name, outline.elements.len()), Outcome::Done);
            server.used(client, false);
            Ok((serde_json::to_value(&outline).unwrap_or_default(), None))
        }
        "find" => {
            let needle = text(args, "text").map(str::to_string);
            let role = text(args, "role").map(str::to_string);
            if needle.is_none() && role.is_none() {
                return Err(invalid("find needs text, role, or both."));
            }
            let app = text(args, "app").map(str::to_string);
            let max = number(args, "max_results", 20, 1, 100)? as usize;
            let reader = uia.clone();
            let shown = display.clone();
            let found = blocking(move || {
                reader.reading(Some(&shown), "Looking for something on screen");
                reader.find(needle.as_deref(), role.as_deref(), app.as_deref(), max)
            })
            .await?
            .map_err(|e| (uia_error(&e), None))?;
            side.log(Some(&display), "ui.find", &format!("Searched {}: {} found.", found.app.name, found.matches.len()), Outcome::Done);
            server.used(client, false);
            Ok((serde_json::to_value(&found).unwrap_or_default(), None))
        }
        "look" => {
            let app = text(args, "app").map(str::to_string);
            let element = text(args, "element").map(str::to_string);
            let ocr = args.get("ocr").and_then(Value::as_bool).unwrap_or(true);
            let shown = display.clone();
            let reader = uia.clone();
            blocking(move || reader.reading(Some(&shown), "Looking at the screen")).await?;
            let result = side.look(app, element, ocr).await.map_err(|e| (uia_error(&e), None))?;
            side.log(Some(&display), "ui.look", "Captured the screen and read its text.", Outcome::Done);
            server.used(client, false);
            Ok((result, None))
        }
        "log" => {
            let limit = number(args, "limit", 20, 1, 100)? as usize;
            let entries: Vec<Value> = side
                .log_entries()
                .into_iter()
                .filter(|e| e.client.as_deref() == Some(display.as_str()))
                .take(limit)
                .map(|e| {
                    let outcome = match e.outcome {
                        Outcome::Done | Outcome::Undone => "done",
                        Outcome::Failed => "failed",
                        Outcome::Denied if e.description.starts_with("Blocked:") => "blocked",
                        Outcome::Denied if e.description.starts_with("Stopped") => "cancelled",
                        Outcome::Denied => "denied",
                    };
                    json!({ "time": e.at, "client": e.client, "tool": e.step_id.trim_start_matches("ui."), "summary": e.description, "outcome": outcome })
                })
                .collect();
            Ok((json!({ "entries": entries }), None))
        }
        "point" => {
            let element = text(args, "element").map(str::to_string);
            let at = match (args.get("x").and_then(Value::as_f64), args.get("y").and_then(Value::as_f64)) {
                (Some(x), Some(y)) => Some((x, y)),
                _ => None,
            };
            if element.is_some() == at.is_some() {
                return Err(invalid("point needs an element id, or both x and y."));
            }
            let caption = args.get("caption").and_then(Value::as_str).unwrap_or("").to_string();
            if caption.chars().count() > 200 {
                return Err(invalid("caption must have at most 200 characters."));
            }
            let pointer = uia.clone();
            let shown = display.clone();
            let (acted, spoken) = blocking(move || pointer.point(element.as_deref(), at, &caption, Some(&shown))).await?.map_err(|e| (uia_error(&e), None))?;
            server.used(client, false);
            Ok((json!({ "message": acted.message, "screen_changed": false, "spoken": spoken }), None))
        }
        "say" => {
            let said = required(args, "text", 1000)?;
            let spoken = side.say(&display, said);
            side.log(Some(&display), "ui.say", "Showed a message.", Outcome::Done);
            Ok((json!({ "message": if spoken { "Flow showed and said the message." } else { "Flow showed the message." }, "screen_changed": false, "spoken": spoken }), None))
        }
        "press" | "set_value" | "type" | "key" | "menu" => {
            let act = action(&call.tool, args)?;
            let describer = uia.clone();
            let described = act.clone();
            // Judged as this client's session: in Ghost mode keys and text go to its own element.
            let caller = RunCtx::caller(&events.session(&call.client));
            let target = blocking(move || describer.in_run(caller, || describer.describe(&described))).await?.map_err(|e| (uia_error(&e), None))?;
            // Decision L37: the field this would write to holds text Flow did not write. Only the person can
            // allow that, whatever the permission mode and whatever Allow All this client has. The question and
            // the refusal do not quote the field's text to the client: it is told that they were asked and what
            // they answered. (A client that read the screen has the text from that reading.)
            if let Some(question) = target.person.clone() {
                let tool = format!("ui.{}", act.kind());
                let allowed = server.ask_person_only(&display, &question.title(), &tool, FieldQuestion::REASON, &question.detail_for(&display), cancel, events).await.map_err(|e| (e, None))?;
                if !allowed {
                    side.log(Some(&display), &tool, &question.not_allowed_logged(), Outcome::Denied);
                    return Err((error(code::DENIED, question.not_allowed()), None));
                }
                let (recorder, allowed_act) = (uia.clone(), act.clone());
                let caller = RunCtx::caller(&events.session(&call.client));
                blocking(move || recorder.in_run(caller, || recorder.person_allowed(&allowed_act))).await?.map_err(|e| (uia_error(&e), None))?;
            }
            let verdict = judge(&target, server);
            let title = title_of(&act, &target);
            perform(server, call, act, verdict, &title, cancel, events).await
        }
        "scroll" => {
            let direction = text(args, "direction").and_then(Direction::parse).ok_or_else(|| invalid("direction must be up, down, left, or right."))?;
            let element = text(args, "element").map(str::to_string);
            let amount = number(args, "amount", 5, 1, 100)? as u32;
            let (mode, rules) = side.permission();
            let verdict = match mode {
                PermissionMode::Manual => Verdict::Pause("Manual mode asks before every step.".into()),
                PermissionMode::Custom if rules.read == Rule::Ask => Verdict::Pause("Your custom rules ask before look-up steps.".into()),
                _ => Verdict::Run("Scrolling only moves the view.".into()),
            };
            perform(server, call, Act::Scroll { direction, element, amount }, verdict, "Scroll", cancel, events).await
        }
        "open" => open(server, call, cancel, events).await,
        other => Err(invalid(format!("Unknown tool \"{other}\"."))),
    }
}

/// The `uia` action a tool call asks for.
fn action(tool: &str, args: &Value) -> Result<Act, (ErrorBody, Option<WireVerdict>)> {
    Ok(match tool {
        "press" => {
            let action = text(args, "action").unwrap_or("press");
            if !["press", "show_menu", "increment", "decrement", "confirm", "cancel", "pick", "raise", "focus"].contains(&action) {
                return Err(invalid(format!("\"{action}\" is not an action press takes.")));
            }
            Act::Press { element: required(args, "element", 100)?.trim().to_string(), action: action.to_string() }
        }
        "set_value" => {
            let value = args.get("value").and_then(Value::as_str).ok_or_else(|| invalid("value is required and must be text."))?;
            if value.chars().count() > 20_000 {
                return Err(invalid("value must have at most 20000 characters."));
            }
            Act::SetValue { element: required(args, "element", 100)?.trim().to_string(), value: value.to_string() }
        }
        "type" => Act::Type { text: required(args, "text", 20_000)?.to_string(), element: text(args, "element").map(str::to_string) },
        "key" => {
            let keys = required(args, "keys", 100)?;
            if keys.chars().any(char::is_control) {
                return Err(invalid("keys must name a key or shortcut, such as return or cmd+s."));
            }
            Act::Key { keys: keys.trim().to_string(), repeat: number(args, "repeat", 1, 1, 50)? as u32, app: text(args, "app").map(str::to_string) }
        }
        "menu" => {
            let path: Vec<String> = args
                .get("path")
                .and_then(Value::as_array)
                .ok_or_else(|| invalid("path is required: menu titles from the menu bar down."))?
                .iter()
                .map(|t| t.as_str().map(str::trim).filter(|t| !t.is_empty() && t.chars().count() <= 200).map(str::to_string))
                .collect::<Option<_>>()
                .ok_or_else(|| invalid("Each menu title in path must have text."))?;
            if path.is_empty() || path.len() > 8 {
                return Err(invalid("path must have 1 to 8 menu titles."));
            }
            Act::Menu { path, app: text(args, "app").map(str::to_string) }
        }
        other => return Err(invalid(format!("\"{other}\" is not an action."))),
    })
}

/// `ui_risk::decide_ui` under mcpPermission (and the custom rules for Custom).
fn judge(target: &UiTarget, server: &Server) -> Verdict {
    let action = UiAction {
        kind: UiKind::parse(target.kind).unwrap_or_default(),
        role: &target.role,
        subrole: &target.subrole,
        label: &target.label,
        context: &target.context,
        app: &target.app,
        bundle_id: &target.bundle_id,
        keys: &target.keys,
        text: &target.text,
        action: &target.action,
        secure: target.secure,
        in_sidebar: target.in_sidebar,
    };
    let (mode, rules) = server.side().permission();
    ui_risk::decide_ui(&action, mode, &rules)
}

/// "Press "Send" in Mail", for the approval card.
pub(super) fn title_of(act: &Act, target: &UiTarget) -> String {
    let label = if target.label.is_empty() { "the control".to_string() } else { format!("\"{}\"", target.label) };
    let app = if target.app.is_empty() { String::new() } else { format!(" in {}", target.app) };
    match act {
        Act::Press { action, .. } if action == "press" => format!("Press {label}{app}"),
        Act::Press { action, .. } if action == "focus" => format!("Focus {label}{app}"),
        Act::Press { action, .. } => format!("Do {} on {label}{app}", action.replace('_', " ")),
        Act::SetValue { .. } => format!("Set the value of {label}{app}"),
        Act::Type { text, .. } => format!("Type {} characters into {label}{app}", text.chars().count()),
        Act::Key { keys, .. } => format!("Press {keys}{app}"),
        // A command that acts on a window names the window (decision L36).
        Act::Menu { path, .. } => format!("Choose {}{app}{}", path.join(" > "), crate::uia::in_window(target)),
        Act::Scroll { .. } => format!("Scroll{app}"),
        Act::Focus { .. } => format!("Focus {label}{app}"),
    }
}

fn wire_verdict(verdict: &Verdict) -> WireVerdict {
    let reason = match verdict {
        Verdict::Run(r) | Verdict::Pause(r) | Verdict::Block(r) => r.clone(),
    };
    WireVerdict { decision: ui_risk::decision_id(verdict).into(), reason, answer: None }
}

/// Asks the user when the verdict pauses, then acts (one action at a time).
async fn perform(server: &Arc<Server>, call: &CallParams, act: Act, verdict: Verdict, title: &str, cancel: &Cancel, events: &Events) -> Reply {
    let side = server.side().clone();
    let display = call.client.display_name.clone();
    let mut wire = wire_verdict(&verdict);
    let tool = format!("ui.{}", act.kind());
    let mut approved = false;
    if let Verdict::Pause(reason) = &verdict {
        match server.ask_user(&display, title, &tool, reason, cancel, events).await {
            Ok(answer) => {
                approved = answer;
                wire.answer = Some(if answer { "approved" } else { "denied" }.into());
            }
            Err(e) => {
                side.log(Some(&display), &tool, &format!("Not done: {}", e.message), Outcome::Denied);
                return Err((e, Some(wire)));
            }
        }
    }
    let permit = Permit { verdict, approved };
    let _turn = server.acting.lock().await;
    if let Some(why) = cancel.fired() {
        return Err((why, Some(wire)));
    }
    let uia = side.uia();
    let actor = uia.clone();
    let client_name = display.clone();
    // Each client's session is its own caller in Ghost mode (decision L25).
    let caller = RunCtx::caller(&events.session(&call.client));
    let mut job = tokio::task::spawn_blocking(move || actor.in_run(caller, || actor.act(&act, &permit, Some(&client_name))));
    let done = tokio::select! {
        r = &mut job => r,
        why = cancel.wait() => {
            uia.stop();
            let _ = job.await;
            return Err((why, Some(wire)));
        }
    };
    match done {
        Ok(Ok(acted)) => {
            server.used(&call.client, true);
            let mut result = json!({ "message": acted.message, "screen_changed": acted.screen_changed });
            if let Some(method) = acted.method {
                result["method"] = json!(method);
            }
            // Read the app again once it holds still, and say what changed.
            if let Some(app) = uia.scope_app() {
                let reader = uia.clone();
                if let Ok(Ok(now)) = blocking(move || reader.settle(Some(&app), SightOptions::default(), std::time::Duration::from_secs(4), &|| false)).await {
                    result["changes"] = json!(changes_since(&display, &now));
                }
            }
            Ok((result, Some(wire)))
        }
        Ok(Err(UiaError::NeedsApproval(_))) => Err((error(code::DENIED, format!("The user declined: {}.", lower_first(title))), Some(wire))),
        Ok(Err(e)) => Err((uia_error(&e), Some(wire))),
        Err(_) => Err((error(code::INTERNAL_ERROR, "FlowShip hit an internal error."), Some(wire))),
    }
}

fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_lowercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// `tabs`: a browser's tabs, or one brought up by its title and read.
async fn tabs(server: &Arc<Server>, call: &CallParams, cancel: &Cancel, events: &Events) -> Reply {
    let side = server.side().clone();
    let args = &call.arguments;
    let display = call.client.display_name.clone();
    let browser = required(args, "app", 200)?.trim().to_string();
    let uia = side.uia();
    let Some(query) = text(args, "show").map(str::to_string) else {
        let reader = uia.clone();
        let (app, tabs) = blocking(move || reader.tabs(&browser)).await?.map_err(|e| (uia_error(&e), None))?;
        side.log(Some(&display), "ui.tabs", &format!("Listed {} tabs in {}.", tabs.len(), app.name), Outcome::Done);
        server.used(&call.client, false);
        return Ok((json!({ "app": app, "tabs": tabs }), None));
    };
    // Bringing up a tab only changes the view; it is judged like pressing the tab.
    let target = UiTarget { kind: "press", role: "AXRadioButton".into(), subrole: "AXTabButton".into(), label: query.clone(), app: browser.clone(), ..UiTarget::default() };
    let verdict = judge(&target, server);
    let title = format!("Show the \"{query}\" tab in {browser}");
    let mut wire = wire_verdict(&verdict);
    let mut approved = false;
    if let Verdict::Pause(reason) = &verdict {
        match server.ask_user(&display, &title, "ui.tabs", reason, cancel, events).await {
            Ok(answer) => {
                approved = answer;
                wire.answer = Some(if answer { "approved" } else { "denied" }.into());
            }
            Err(e) => return Err((e, Some(wire))),
        }
    }
    let permit = Permit { verdict, approved };
    let (actor, client_name, app_name) = (uia.clone(), display.clone(), browser.clone());
    let caller = RunCtx::caller(&events.session(&call.client));
    let acted = blocking(move || actor.in_run(caller, || actor.show_tab(&app_name, &query, &permit, Some(&client_name)))).await?.map_err(|e| (uia_error(&e), Some(wire.clone())))?;
    let reader = uia.clone();
    let seen = blocking(move || reader.settle(Some(&browser), SightOptions::default(), std::time::Duration::from_secs(4), &|| false)).await?.map_err(|e| (uia_error(&e), Some(wire.clone())))?;
    remember(&display, &seen);
    server.used(&call.client, true);
    Ok((json!({ "app": seen.app, "message": acted.message, "text": seen.render() }), Some(wire)))
}

/// `open`: an app, an address, or a settings page, decided like the Agent's open tools.
async fn open(server: &Arc<Server>, call: &CallParams, cancel: &Cancel, events: &Events) -> Reply {
    let side = server.side().clone();
    let args = &call.arguments;
    let given: Vec<(&'static str, &'static str, &'static str)> =
        [("app", "open.app", "name"), ("url", "open.url", "url"), ("settings", "open.settings", "page")].into_iter().filter(|(k, _, _)| text(args, k).is_some()).collect();
    if given.len() != 1 {
        return Err(invalid("open takes exactly one of app, url, or settings."));
    }
    let (kind, tool, arg) = given[0];
    let target = text(args, kind).unwrap_or_default().to_string();
    let title = format!("Open {target}");
    let step = ValidStep { title: title.clone(), tool, args: vec![(arg.to_string(), target.clone())], risk: Risk::Read, needs_approval: false };
    let (mode, rules) = side.permission();
    let verdict = permissions::decide(&step, mode, &rules);
    let mut wire = wire_verdict(&verdict);
    let display = call.client.display_name.clone();
    match &verdict {
        Verdict::Block(reason) => {
            side.log(Some(&display), tool, &format!("Blocked: {reason}"), Outcome::Denied);
            return Err((error(code::BLOCKED, reason.clone()), Some(wire)));
        }
        Verdict::Pause(reason) => match server.ask_user(&display, &title, tool, reason, cancel, events).await {
            Ok(true) => wire.answer = Some("approved".into()),
            Ok(false) => {
                wire.answer = Some("denied".into());
                side.log(Some(&display), tool, &format!("Not done without your OK: {title}."), Outcome::Denied);
                return Err((error(code::DENIED, format!("The user declined: {}.", lower_first(&title))), Some(wire)));
            }
            Err(e) => return Err((e, Some(wire))),
        },
        Verdict::Run(_) => {}
    }
    let background = side.execution() == Mode::Ghost;
    let (kind, opened) = (kind.to_string(), target.clone());
    let opener = side.clone();
    let result = blocking(move || opener.open(&kind, &opened, background)).await?;
    match result {
        Ok(message) => {
            side.log(Some(&display), tool, &message, Outcome::Done);
            server.used(&call.client, true);
            let mut out = json!({ "message": message, "screen_changed": true });
            if let Some(app) = side.front_app() {
                out["app"] = serde_json::to_value(app).unwrap_or_default();
            }
            Ok((out, Some(wire)))
        }
        Err(message) => {
            side.log(Some(&display), tool, &format!("Did not work: {message}"), Outcome::Failed);
            Err((error(code::NOT_FOUND, message), Some(wire)))
        }
    }
}

async fn status(server: &Arc<Server>, client: &flowship_mcp::wire::ClientInfo) -> Value {
    let side = server.side();
    let (mode, _) = side.permission();
    let accessibility = side.uia().platform_trusted();
    let screen = side.screen_recording().await;
    let approval = match server.client_status(&client.name) {
        Some(super::clients::Status::Allowed) => "approved",
        Some(super::clients::Status::Denied) => "denied",
        _ => "ask",
    };
    let mut out = json!({
        "version": side.version(),
        "enabled": side.enabled(),
        "client": { "name": client.display_name, "approval": approval },
        "permissions": { "accessibility": accessibility, "screen_recording": screen },
        "permission_mode": match mode {
            PermissionMode::Manual => "manual",
            PermissionMode::Auto => "auto",
            PermissionMode::Rogue => "rogue",
            PermissionMode::Custom => "custom",
        },
        "execution_mode": if side.execution() == Mode::Ghost { "ghost" } else { "watch" },
        "voice": side.voice_on(),
    });
    if let Some(app) = side.front_app() {
        out["front_app"] = serde_json::to_value(app).unwrap_or_default();
    }
    out
}
