//! The first-time setup through MCP (idea 13): `setup_next`, `setup_answer`,
//! and `setup_skip` relay the interview's questions and answers between an MCP
//! client (Claude, Codex) and FlowShip's interview engine (`crate::interview`).
//! The questions and what each answer changes live in the engine; this file only
//! carries them.
//!
//! Reading the next question needs no approval, like `status`. An answer or a
//! skip changes FlowShip's settings, so it needs the user's first-use OK for the
//! client. A permission question cannot be granted by a client: the engine opens
//! the right System Settings pane and reports the state.

use super::server::{Cancel, Events, Server};
use super::tools::{Reply, blocking};
use crate::agent::Outcome;
use flowship_mcp::wire::{CallParams, ClientInfo, ErrorBody, code};
use serde_json::{Map, Value, json};
use std::sync::Arc;

fn invalid(message: impl Into<String>) -> (ErrorBody, Option<flowship_mcp::wire::Verdict>) {
    (ErrorBody { code: code::INVALID_PARAMS.into(), message: message.into(), data: None }, None)
}

/// A question without empty fields, so it matches the tool's output schema.
fn clean_question(q: &Value) -> Value {
    let Some(map) = q.as_object() else {
        return Value::Null;
    };
    let kept: Map<String, Value> = map.iter().filter(|(_, v)| !v.is_null()).map(|(k, v)| (k.clone(), v.clone())).collect();
    Value::Object(kept)
}

fn question_or_null(q: Option<&Value>) -> Value {
    q.map(clean_question).unwrap_or(Value::Null)
}

/// `setup_status`: whether the setup is finished, and nothing else. The bridge asks it to decide whether to list the setup tools, so it
/// needs no approval and holds no prompts, answers, or permission states.
pub fn status(server: &Arc<Server>, client: &ClientInfo) -> Value {
    let complete = server.side().interview_status(client).get("complete").and_then(Value::as_bool).unwrap_or(true);
    json!({ "complete": complete })
}

/// `setup_next`: the interview's state and its next question. The client has been allowed first: the questions and permission
/// states are about this person's Mac.
pub async fn next(server: &Arc<Server>, call: &CallParams, cancel: &Cancel, events: &Events) -> Reply {
    server.client_ok(&call.client, cancel, events).await.map_err(|e| (e, None))?;
    Ok((next_state(server, &call.client), None))
}

fn next_state(server: &Arc<Server>, client: &ClientInfo) -> Value {
    let side = server.side().clone();
    let status = side.interview_status(client);
    let question = side.interview_next(client);
    let complete = status.get("complete").and_then(Value::as_bool).unwrap_or(true) || question.is_none();
    let list = |key: &str| status.get(key).filter(|v| v.is_array()).cloned().unwrap_or_else(|| json!([]));
    json!({
        "complete": complete,
        "question": if complete { Value::Null } else { question_or_null(question.as_ref()) },
        "answered": list("answered"),
        "remaining": list("remaining"),
        "permissions": list("permissions"),
    })
}

/// `setup_answer` and `setup_skip`.
pub async fn step(server: &Arc<Server>, call: &CallParams, cancel: &Cancel, events: &Events) -> Reply {
    let args = &call.arguments;
    let id = args
        .get("id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.chars().count() <= 100)
        .ok_or_else(|| invalid("id is required: the question id from setup_next."))?
        .to_string();
    let answer = if call.tool == "setup_answer" {
        let text = args.get("answer").and_then(Value::as_str).ok_or_else(|| invalid("answer is required and must be text."))?;
        if text.trim().is_empty() || text.chars().count() > 2000 {
            return Err(invalid("answer must have 1 to 2000 characters."));
        }
        Some(text.to_string())
    } else {
        None
    };
    server.client_ok(&call.client, cancel, events).await.map_err(|e| (e, None))?;
    let side = server.side().clone();
    let reply = {
        let side = side.clone();
        let id = id.clone();
        // As this client, never as the setup window: an answer that needs the person waits for the approval queue.
        let client = call.client.clone();
        blocking(move || match answer {
            Some(answer) => side.interview_answer(&client, &id, &answer),
            None => side.interview_skip(&client, &id),
        })
        .await?
    };
    let display = call.client.display_name.clone();
    match reply {
        Ok(reply) => {
            // The question and the person's words are not logged, only that one was answered.
            side.log(Some(&display), if call.tool == "setup_answer" { "setup.answer" } else { "setup.skip" }, "Handled a setup question.", Outcome::Done);
            server.used(&call.client, true);
            let said_back = reply.get("saidBack").and_then(Value::as_str).unwrap_or("").to_string();
            let complete = reply.get("complete").and_then(Value::as_bool).unwrap_or(false);
            let mut out = json!({ "complete": complete, "next": if complete { Value::Null } else { question_or_null(reply.get("next")) } });
            if !said_back.is_empty() {
                out["said_back"] = json!(said_back);
            }
            Ok((out, None))
        }
        Err(message) => Err(invalid(message)),
    }
}
