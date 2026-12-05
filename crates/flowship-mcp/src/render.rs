//! Turns FlowShip's replies into MCP tool results: a compact text block the
//! model reads, `structuredContent` checked against the tool's outputSchema,
//! and image content for look. Failures become results with `isError: true`
//! so the model sees them and can adjust (MCP 2025-11-25 and later).

use crate::brand::{app_name, assistant_name, fill};
use crate::relay::RelayError;
use crate::schema;
use crate::tools::ToolDef;
use crate::wire::{ClientInfo, ErrorBody, Reply, Verdict, code};
use serde_json::{Map, Value, json};
use std::fmt::Write as _;
use std::time::Duration;

/// A tool result that reports an error to the model.
pub fn tool_error(text: impl Into<String>) -> Value {
    json!({ "content": [{ "type": "text", "text": text.into() }], "isError": true })
}

/// What every tool returns when FlowShip cannot be reached.
pub fn not_running_text() -> String {
    fill(
        "{app} is not running, or \"Let other agents use {flow}\" is off. Ask the user to open \
         {app} and turn on \"Let other agents use {flow}\" in its settings (Other agents), then \
         try again. This tool cannot start {app}.",
    )
}

pub fn relay_error(e: &RelayError, client: &ClientInfo) -> Value {
    match e {
        RelayError::NotRunning => tool_error(not_running_text()),
        RelayError::Refused(body) => tool_error(error_text(body, None, client)),
        RelayError::Failed(msg) => tool_error(msg.clone()),
    }
}

/// The call ran out of time: waiting for the user's OK, or waiting for FlowShip.
pub fn timeout_error(waiting_for_user: bool, after: Duration) -> Value {
    if waiting_for_user {
        tool_error(format!("Nobody answered in {} within {}, so the action did not run.", app_name(), human(after)))
    } else {
        tool_error(format!(
            "{} did not answer within {}, so the request was cancelled. It may or may not have \
             finished; screen or log shows the current state.",
            app_name(),
            human(after)
        ))
    }
}

/// The connection closed before FlowShip answered.
pub fn lost_error(reason: &str) -> Value {
    tool_error(format!(
        "{reason} The request may or may not have finished; screen or log shows the current \
         state once {} is back.",
        app_name()
    ))
}

/// Builds the MCP result for a reply from FlowShip.
pub fn tool_result(tool: &ToolDef, reply: Reply, client: &ClientInfo) -> Value {
    let result = match reply.outcome {
        Err(body) => return tool_error(error_text(&body, reply.verdict.as_ref(), client)),
        Ok(v) => v,
    };
    let Value::Object(mut map) = result else {
        return unexpected(tool, "the result is not an object");
    };
    let image = if tool.name == "look" {
        match take_image(&mut map) {
            Ok(image) => Some(image),
            Err(problem) => return unexpected(tool, &problem),
        }
    } else {
        None
    };
    if let Some(v) = &reply.verdict {
        map.insert("verdict".into(), json!(v));
    }
    if tool.name == "status" {
        old_mode_names(&mut map);
    }
    let structured = Value::Object(map);
    if let Err(problem) = schema::validate(&tool.output_schema, &structured) {
        return unexpected(tool, &problem);
    }
    let mut content = vec![json!({ "type": "text", "text": text_for(tool.name, &structured) })];
    if let Some((data, mime)) = image {
        content.push(json!({ "type": "image", "data": data, "mimeType": mime }));
    }
    json!({ "content": content, "structuredContent": structured })
}

/// Ghost was called Ninja before. An older FlowShip still reports
/// `execution_mode: "ninja"` (alias); the bridge passes it on as "ghost", so
/// the advertised enum names only watch and ghost.
fn old_mode_names(map: &mut Map<String, Value>) {
    if map.get("execution_mode").and_then(Value::as_str) == Some("ninja") {
        map.insert("execution_mode".into(), json!("ghost"));
    }
}

fn unexpected(tool: &ToolDef, problem: &str) -> Value {
    log_warn!("{} result from {} did not match its schema: {problem}", tool.name, app_name());
    tool_error(format!(
        "{app} sent a {} result this bridge does not understand ({problem}). {app} and its MCP \
         bridge may be different versions.",
        tool.name,
        app = app_name()
    ))
}

/// Moves the base64 data out of a look result, leaving its size and type.
fn take_image(map: &mut Map<String, Value>) -> Result<(String, String), String> {
    let image = map.get_mut("image").and_then(Value::as_object_mut).ok_or("the result has no image")?;
    let mime = image.get("mime_type").and_then(Value::as_str).unwrap_or("").to_string();
    if !matches!(mime.as_str(), "image/png" | "image/jpeg" | "image/webp" | "image/gif") {
        return Err(format!("unsupported image type {mime:?}"));
    }
    let data = match image.remove("data") {
        Some(Value::String(s)) => s,
        _ => return Err("the image has no data".into()),
    };
    let base64 = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'=');
    if data.is_empty() || !data.bytes().all(base64) {
        return Err("the image data is not base64".into());
    }
    Ok((data, mime))
}

/// The error message for the model: FlowShip's message, the permission
/// verdict's reason, and a short note for codes the bridge knows.
pub fn error_text(body: &ErrorBody, verdict: Option<&Verdict>, client: &ClientInfo) -> String {
    let mut text = body.message.trim().to_string();
    if text.is_empty() {
        text = format!("{} could not do that ({}).", app_name(), body.code);
    }
    if let Some(reason) = verdict.map(|v| v.reason.trim()).filter(|r| !r.is_empty())
        && !text.contains(reason)
    {
        text.push(' ');
        text.push_str(reason);
    }
    if let Some(note) = note_for(&body.code, body.data.as_ref(), client) {
        // Skip the note when FlowShip's message already says its first sentence.
        let first = note.split(". ").next().unwrap_or(&note).trim_end_matches('.');
        if !text.contains(first) {
            text.push(' ');
            text.push_str(&note);
        }
    }
    text
}

fn note_for(error_code: &str, data: Option<&Value>, client: &ClientInfo) -> Option<String> {
    let note = match error_code {
        code::STALE_ELEMENT => "Element ids from an earlier screen have expired; screen returns the current ids.".to_string(),
        code::NOT_FOUND => "screen or find shows what is there now.".to_string(),
        code::DENIED => fill("The user declined this in {app}, so it did not run."),
        code::APPROVAL_TIMEOUT => fill("Nobody answered in {app} in time, so it did not run."),
        code::BLOCKED => fill("{app} refuses this in every permission mode."),
        code::CLIENT_DENIED => format!("The user has not allowed {} to use {}. They can allow it in {}'s settings (Other agents).", client.display_name, assistant_name(), app_name()),
        code::DISABLED => fill(
            "\"Let other agents use {flow}\" is off. Ask the user to turn it on in {app}'s \
             settings (Other agents), then try again.",
        ),
        code::PERMISSION_MISSING => {
            let (name, pane) = match data.and_then(|d| d.get("permission")).and_then(Value::as_str) {
                Some("screen_recording") => ("Screen Recording", "screen recording"),
                Some("accessibility") => ("Accessibility", "accessibility"),
                Some("automation") => ("Automation", "automation"),
                _ => ("a macOS permission", "privacy"),
            };
            format!(
                "{} needs {name} in System Settings, Privacy & Security; open with settings \
                 \"{pane}\" shows that pane.",
                app_name()
            )
        }
        code::STOPPED => fill("The user stopped {flow} with Esc or Stop."),
        code::BUSY => fill("{flow} is busy with another task."),
        _ => return None,
    };
    Some(note)
}

/* ------------------------------------------------------------------ text */

fn text_for(tool: &str, v: &Value) -> String {
    let mut out = match tool {
        "status" => status_text(v),
        "screen" => screen_text(v),
        "tabs" => tabs_text(v),
        "find" => find_text(v),
        "look" => look_text(v),
        "log" => log_text(v),
        "setup_next" => setup_next_text(v),
        "setup_answer" | "setup_skip" => setup_step_text(v),
        _ => action_text(v),
    };
    if let Some(verdict) = v.get("verdict") {
        let decision = verdict.get("decision").and_then(Value::as_str);
        let answer = verdict.get("answer").and_then(Value::as_str);
        if decision == Some("pause") && answer == Some("approved") {
            let _ = write!(out, "\nThe user approved this in {}.", app_name());
        }
    }
    out
}

/// A setup question as the model should present it.
fn question_text(q: &Value) -> String {
    let get = |k: &str| q.get(k).and_then(Value::as_str).unwrap_or("");
    let mut out = format!("Question {}: {}", get("id"), get("prompt"));
    if !get("hint").is_empty() {
        let _ = write!(out, "\nWhat it is for: {}", get("hint"));
    }
    match get("kind") {
        "choice" => {
            let choices: Vec<&str> = q.get("choices").and_then(Value::as_array).map(|c| c.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
            let _ = write!(out, "\nThe user picks one of: {}. Send their pick with setup_answer.", choices.join(", "));
        }
        "permission" => {
            let _ = write!(out, "\nThis is a macOS permission. setup_answer opens the System Settings pane; the user grants it themselves.");
        }
        _ => out.push_str("\nSend the user's answer with setup_answer, or setup_skip to skip it."),
    }
    out
}

fn setup_next_text(v: &Value) -> String {
    if v.get("complete").and_then(Value::as_bool) == Some(true) {
        return format!("{}'s first-time setup is complete. There are no more questions.", app_name());
    }
    let count = |k: &str| v.get(k).and_then(Value::as_array).map_or(0, Vec::len);
    let mut out = format!("{}'s first-time setup is not finished: {} answered, {} to go.", app_name(), count("answered"), count("remaining"));
    match v.get("question").filter(|q| q.is_object()) {
        Some(q) => {
            out.push('\n');
            out.push_str(&question_text(q));
        }
        None => out.push_str("\nThere is no question to ask right now."),
    }
    out
}

fn setup_step_text(v: &Value) -> String {
    let mut out = String::new();
    if let Some(said) = v.get("said_back").and_then(Value::as_str).filter(|s| !s.is_empty()) {
        let _ = writeln!(out, "{said}");
    }
    if v.get("complete").and_then(Value::as_bool) == Some(true) {
        let _ = write!(out, "That was the last question. {}'s first-time setup is complete.", app_name());
    } else if let Some(next) = v.get("next").filter(|q| q.is_object()) {
        out.push_str(&question_text(next));
    } else {
        out.push_str("Saved.");
    }
    out.trim_end().to_string()
}

fn status_text(v: &Value) -> String {
    let flag = |k: &str| v.get(k).and_then(Value::as_bool);
    let word = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("unknown");
    let mut out = String::new();
    let version = v.get("version").and_then(Value::as_str).map(|s| format!(" {s}")).unwrap_or_default();
    let on = if flag("enabled") == Some(true) { "on" } else { "off" };
    let _ = writeln!(out, "{}{version}: \"Let other agents use {}\" is {on}.", app_name(), assistant_name());
    if let Some(client) = v.get("client") {
        let _ = writeln!(out, "Client: {} ({}).", client.get("name").and_then(Value::as_str).unwrap_or("this client"), client.get("approval").and_then(Value::as_str).unwrap_or("unknown"));
    }
    let _ = write!(out, "Permission mode: {}. Execution mode: {}.", word("permission_mode"), word("execution_mode"));
    if let Some(voice) = flag("voice") {
        let _ = write!(out, " Voice: {}.", if voice { "on" } else { "off" });
    }
    out.push('\n');
    let perm = |k: &str| v.get("permissions").and_then(|p| p.get(k)).and_then(Value::as_bool);
    let _ = write!(out, "Accessibility: {}. Screen Recording: {}.", granted(perm("accessibility")), granted(perm("screen_recording")));
    if perm("screen_recording") != Some(true) {
        out.push_str(" look is unavailable until it is granted.");
    }
    if let Some(app) = v.get("front_app") {
        let _ = write!(out, "\nFront app: {}.", app_label(app));
    }
    out
}

fn granted(v: Option<bool>) -> &'static str {
    match v {
        Some(true) => "granted",
        Some(false) => "not granted",
        None => "unknown",
    }
}

fn app_label(app: &Value) -> String {
    let name = app.get("name").and_then(Value::as_str).unwrap_or("unknown app");
    match app.get("bundle_id").and_then(Value::as_str) {
        Some(id) if !id.is_empty() => format!("{name} ({id})"),
        _ => name.to_string(),
    }
}

fn window_label(v: &Value) -> String {
    match v.get("window").and_then(|w| w.get("title")).and_then(Value::as_str) {
        Some(t) if !t.is_empty() => format!(", window {}", quote(t)),
        _ => String::new(),
    }
}

fn tabs_text(v: &Value) -> String {
    if let Some(text) = v.get("text").and_then(Value::as_str) {
        let message = v.get("message").and_then(Value::as_str).unwrap_or("");
        return format!("{message}\n{text}").trim().to_string();
    }
    let app = v.get("app").map(app_label).unwrap_or_else(|| "The browser".into());
    let tabs = v.get("tabs").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
    if tabs.is_empty() {
        return format!("{app} shows no tab bar.");
    }
    let mut out = format!("{app} has {} tabs:", tabs.len());
    for (i, t) in tabs.iter().enumerate() {
        let title = t.get("title").and_then(Value::as_str).unwrap_or("");
        let window = t.get("window").and_then(Value::as_str).unwrap_or("");
        let selected = if t.get("selected").and_then(Value::as_bool) == Some(true) { " (showing)" } else { "" };
        let _ = write!(out, "\n{}. {title}{selected} (window \"{window}\")", i + 1);
    }
    out
}

fn screen_text(v: &Value) -> String {
    if let Some(text) = v.get("text").and_then(Value::as_str) {
        let mut out = text.to_string();
        if let Some(note) = v.get("note").and_then(Value::as_str) {
            out.push('\n');
            out.push_str(note);
        }
        return out;
    }
    let elements = v.get("elements").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
    let mut out = String::new();
    let app = v.get("app").map(app_label).unwrap_or_else(|| "The front app".into());
    let _ = write!(out, "{app}{}. {} elements.", window_label(v), elements.len());
    if let Some(focused) = v.get("focused").and_then(Value::as_str) {
        let _ = write!(out, " Focused: {focused}.");
    }
    out.push_str("\nEach line: id role \"label\" = \"value\" [x,y widthxheight] actions.");
    for e in elements {
        out.push('\n');
        element_line(&mut out, e, true);
    }
    if v.get("truncated").and_then(Value::as_bool) == Some(true) {
        let total = v.get("total").and_then(Value::as_u64);
        let _ = match total {
            Some(t) => write!(out, "\nShowing the first {} of {t} elements (max_elements).", elements.len()),
            None => write!(out, "\nShowing the first {} elements (max_elements).", elements.len()),
        };
    }
    out
}

fn find_text(v: &Value) -> String {
    let matches = v.get("matches").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
    let place = v.get("app").and_then(|a| a.get("name")).and_then(Value::as_str).map(|n| format!(" in {n}")).unwrap_or_default();
    if matches.is_empty() {
        return format!("No matches{place}.");
    }
    let mut out = format!("{} match{}{place}:", matches.len(), if matches.len() == 1 { "" } else { "es" });
    for e in matches {
        out.push('\n');
        element_line(&mut out, e, false);
    }
    if v.get("truncated").and_then(Value::as_bool) == Some(true) {
        out.push_str("\nMore elements match (max_results).");
    }
    out
}

fn element_line(out: &mut String, e: &Value, indent: bool) {
    if indent {
        let depth = e.get("depth").and_then(Value::as_u64).unwrap_or(0).min(20) as usize;
        out.push_str(&"  ".repeat(depth));
    }
    let s = |k: &str| e.get(k).and_then(Value::as_str).unwrap_or("");
    let _ = write!(out, "{} {}", s("id"), s("role"));
    if !s("label").is_empty() {
        let _ = write!(out, " {}", quote(s("label")));
    }
    if let Some(value) = e.get("value").and_then(Value::as_str) {
        let _ = write!(out, " = {}", quote(value));
    }
    if let Some(frame) = frame_text(e.get("frame")) {
        let _ = write!(out, " {frame}");
    }
    if e.get("enabled").and_then(Value::as_bool) == Some(false) {
        out.push_str(" (disabled)");
    }
    if e.get("focused").and_then(Value::as_bool) == Some(true) {
        out.push_str(" (focused)");
    }
    let actions: Vec<&str> = e.get("actions").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
    if !actions.is_empty() {
        let _ = write!(out, " {}", actions.join(","));
    }
}

fn look_text(v: &Value) -> String {
    let mut out = String::new();
    let app = v.get("app").map(app_label).unwrap_or_else(|| "the front app".into());
    let image = v.get("image");
    let dim = |k: &str| image.and_then(|i| i.get(k)).and_then(Value::as_u64).unwrap_or(0);
    let mime = image.and_then(|i| i.get("mime_type")).and_then(Value::as_str).unwrap_or("image");
    let _ = write!(
        out,
        "Screenshot of {app}{}: a {}x{} {mime} of the area {} in screen points.",
        window_label(v),
        dim("width"),
        dim("height"),
        frame_text(v.get("frame")).unwrap_or_else(|| "[unknown]".into())
    );
    let frame_w = v.get("frame").and_then(|f| f.get(2)).and_then(Value::as_f64);
    if let Some(w) = frame_w.filter(|_| dim("width") > 0) {
        let _ = write!(out, " One image pixel is {} screen points.", num(w / dim("width") as f64));
    }
    match v.get("ocr").and_then(Value::as_array) {
        None => out.push_str("\nText recognition was off."),
        Some(lines) if lines.is_empty() => out.push_str("\nNo text was recognized."),
        Some(lines) => {
            out.push_str("\nRecognized text, with frames in screen points:");
            for line in lines {
                let text = line.get("text").and_then(Value::as_str).unwrap_or("");
                let _ = write!(out, "\n{}", quote(text));
                if let Some(frame) = frame_text(line.get("frame")) {
                    let _ = write!(out, " {frame}");
                }
            }
        }
    }
    out
}

fn log_text(v: &Value) -> String {
    let entries = v.get("entries").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
    if entries.is_empty() {
        return "No recent actions.".into();
    }
    let mut out = String::from("Recent actions, newest first:");
    for e in entries {
        let s = |k: &str| e.get(k).and_then(Value::as_str).unwrap_or("");
        let _ = write!(out, "\n{} {}: {} [{}", s("time"), s("tool"), one_line(s("summary")), s("outcome"));
        match (s("decision"), s("answer")) {
            ("pause", "") => out.push_str(", waited for the user"),
            ("pause", answer) => {
                let _ = write!(out, ", waited for the user: {answer}");
            }
            ("block", _) => out.push_str(", refused"),
            _ => {}
        }
        out.push(']');
        if !s("reason").is_empty() {
            let _ = write!(out, " {}", one_line(s("reason")));
        }
    }
    out
}

fn action_text(v: &Value) -> String {
    let mut out = one_line(v.get("message").and_then(Value::as_str).unwrap_or("Done."));
    if v.get("screen_changed").and_then(Value::as_bool) == Some(true) {
        out.push_str(" The screen changed, so earlier element ids have expired.");
    }
    if let Some(changes) = v.get("changes").and_then(Value::as_str).filter(|c| !c.is_empty()) {
        out.push('\n');
        out.push_str(changes);
    }
    out
}

fn frame_text(frame: Option<&Value>) -> Option<String> {
    let f = frame?.as_array()?;
    let n: Vec<f64> = f.iter().filter_map(Value::as_f64).collect();
    if n.len() != 4 {
        return None;
    }
    Some(format!("[{},{} {}x{}]", num(n[0]), num(n[1]), num(n[2]), num(n[3])))
}

fn num(x: f64) -> String {
    if (x - x.round()).abs() < 0.05 { format!("{}", x.round() as i64) } else { format!("{x:.1}") }
}

fn one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Quotes screen text for one line: escapes quotes and backslashes, folds line
/// breaks, and keeps at most 200 characters.
fn quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len().min(210) + 2);
    out.push('"');
    for (count, c) in s.chars().enumerate() {
        if count == 200 {
            out.push_str("...");
            break;
        }
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' | '\r' | '\t' => out.push(' '),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// A duration in words: "300 ms", "30 seconds", "2 minutes".
pub fn human(d: Duration) -> String {
    let ms = d.as_millis();
    if ms < 1000 {
        return format!("{ms} ms");
    }
    let s = d.as_secs();
    if s >= 60 && s.is_multiple_of(60) {
        let m = s / 60;
        return if m == 1 { "1 minute".into() } else { format!("{m} minutes") };
    }
    if s == 1 { "1 second".into() } else { format!("{s} seconds") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_helpers() {
        assert_eq!(human(Duration::from_secs(120)), "2 minutes");
        assert_eq!(human(Duration::from_secs(30)), "30 seconds");
        assert_eq!(human(Duration::from_millis(250)), "250 ms");
        assert_eq!(quote("a \"b\"\nc"), "\"a \\\"b\\\" c\"");
        assert_eq!(quote(&"x".repeat(300)).len(), 205);
        assert_eq!(num(12.0), "12");
        assert_eq!(num(0.5), "0.5");
        assert_eq!(frame_text(Some(&json!([1, 2.0, 3.5, 4]))).unwrap(), "[1,2 3.5x4]");
    }

    #[test]
    fn the_old_ninja_execution_mode_is_passed_on_as_ghost_alias() {
        let mut old = Map::new();
        old.insert("execution_mode".into(), json!("ninja"));
        old_mode_names(&mut old);
        assert_eq!(old["execution_mode"], "ghost");
        for kept in ["ghost", "watch"] {
            let mut map = Map::new();
            map.insert("execution_mode".into(), json!(kept));
            old_mode_names(&mut map);
            assert_eq!(map["execution_mode"], kept);
        }
    }
}
