//! Agent planning with a remote model (Settings, "Use a remote model for
//! Agent"; off by default): one request to the provider of the user's Code key,
//! Anthropic first, returning a plan in the same shape the on-device model
//! gives (`summary`, `reasoning`, `steps` of `{tool, title, args, detail}`).
//! The plan then goes through the same catalog validation and permission
//! decisions as an on-device plan.
//!
//! What leaves the device is only what planning needs: the request, the tool
//! catalog (names, descriptions, parameters), and the context planning already
//! gathers (front app name, default browser name, approved folders, a note on
//! placeholders). Never screen contents or file contents.
//!
//! Anthropic: a non-streamed Messages request with JSON outputs
//! (`output_config.format`, a `json_schema` with one `anyOf` branch per tool so
//! each step's `args` match that tool), effort `low` (planning is short), and
//! the server-side refusal fallback where the model has it. Claude Opus 5.5
//! rejects a forced `tool_choice`, which is why the plan comes back as JSON
//! text rather than a tool call. Other providers: OpenAI-compatible Chat
//! Completions in JSON mode, with the schema in the prompt.

use super::anthropic;
use super::net;
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE, HeaderMap, HeaderValue};
use serde_json::{Map, Value, json};
use std::time::Duration;

/// Planning is short; a slow provider gives way to the on-device model.
const TIMEOUT: Duration = Duration::from_secs(45);
const MAX_TOKENS: u64 = 16_000;
const FALLBACK_BETA: &str = "server-side-fallback-2026-07-01";

/// The same rules the on-device planner follows (engine Prompts.plan).
const SYSTEM: &str = "You plan actions for a computer assistant. You turn a spoken request into a short, ordered plan of tool calls. \
You never run anything yourself: a separate executor runs the steps after the user approves them.\n\n\
Rules:\n\
1. Use only the tools listed. Each step calls exactly one tool, with arguments that match that tool's parameters.\n\
2. Use the fewest steps that complete the request, in the order they should run.\n\
3. Fill arguments with concrete values taken from the request and the context. Only use file paths inside the approved folders.\n\
4. If the tools cannot do what was asked, return no steps and say so in the summary.\n\
5. reasoning: one or two short sentences on how the steps achieve the request. summary: one sentence telling the user what will happen.\n\
6. Reply with the plan only.";

/// The user message: the request, the context, and the tools, as the on-device planner sees them.
pub fn prompt(params: &Value) -> String {
    let context = &params["context"];
    let mut lines = vec![format!("Request: {}", params["request"].as_str().unwrap_or("")), String::new(), "Context:".to_string()];
    if let Some(v) = context["frontmostApp"].as_str() {
        lines.push(format!("- Frontmost app: {v}"));
    }
    if let Some(v) = context["defaultBrowser"].as_str() {
        lines.push(format!("- Default browser: {v}"));
    }
    let folders: Vec<&str> = context["approvedFolders"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
    lines.push(format!("- Approved folders: {}", if folders.is_empty() { "none".to_string() } else { folders.join(", ") }));
    // What this Mac knows about the names in the request (D83).
    for known in context["known"].as_array().into_iter().flatten().filter_map(Value::as_str).take(10) {
        lines.push(format!("- {known}"));
    }
    if let Some(v) = context["extra"].as_str().filter(|v| !v.is_empty()) {
        lines.push(format!("- Notes: {v}"));
    }
    lines.push(String::new());
    lines.push("Tools:".to_string());
    for tool in params["tools"].as_array().into_iter().flatten() {
        lines.push(format!("- {}: {}", tool["name"].as_str().unwrap_or(""), tool["description"].as_str().unwrap_or("")));
    }
    lines.join("\n")
}

/// Makes every object in a parameter schema closed, as JSON outputs require.
fn closed(schema: &Value) -> Value {
    match schema {
        Value::Object(map) => {
            let mut out = Map::new();
            for (k, v) in map {
                out.insert(k.clone(), if k == "properties" { Value::Object(v.as_object().map(|p| p.iter().map(|(n, s)| (n.clone(), closed(s))).collect()).unwrap_or_default()) } else { v.clone() });
            }
            if out.get("type").and_then(Value::as_str) == Some("object") {
                out.insert("additionalProperties".into(), json!(false));
                out.entry("properties").or_insert_with(|| json!({}));
            }
            Value::Object(out)
        }
        other => other.clone(),
    }
}

/// The plan's JSON schema: one `anyOf` branch per tool, so a step's `args` match its tool.
pub fn schema(params: &Value) -> Value {
    let branches: Vec<Value> = params["tools"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|tool| {
            json!({
                "type": "object",
                "properties": {
                    "tool": { "type": "string", "const": tool["name"] },
                    "title": { "type": "string" },
                    "detail": { "type": "string" },
                    "args": closed(&tool["parameters"]),
                },
                "required": ["tool", "title", "args"],
                "additionalProperties": false,
            })
        })
        .collect();
    json!({
        "type": "object",
        "properties": {
            "summary": { "type": "string" },
            "reasoning": { "type": "string" },
            "steps": { "type": "array", "items": { "anyOf": branches } },
        },
        "required": ["summary", "reasoning", "steps"],
        "additionalProperties": false,
    })
}

pub fn anthropic_body(model: &str, params: &Value) -> Value {
    let mut body = json!({
        "model": model,
        "max_tokens": MAX_TOKENS,
        "system": SYSTEM,
        "messages": [{ "role": "user", "content": prompt(params) }],
        "output_config": {
            "format": { "type": "json_schema", "schema": schema(params) },
        },
    });
    let caps = anthropic::caps(model);
    if let Some(effort) = caps.effort {
        // Planning a few steps needs little thought; the lowest level keeps it quick.
        body["output_config"]["effort"] = json!(if effort == "low" { effort } else { "low" });
    }
    if caps.fallback {
        body["fallbacks"] = json!("default");
    }
    body
}

/// The plan from a Messages response: the JSON in its text block.
pub fn read_anthropic(response: &Value) -> Result<Value, String> {
    match response["stop_reason"].as_str() {
        Some("refusal") => return Err("the remote model declined to plan this".into()),
        Some("max_tokens") => return Err("the remote plan was cut off".into()),
        _ => {}
    }
    let text = response["content"]
        .as_array()
        .and_then(|blocks| blocks.iter().find(|b| b["type"] == "text"))
        .and_then(|b| b["text"].as_str())
        .ok_or("the remote model sent no plan")?;
    parse_plan(text)
}

pub fn openai_body(model: &str, params: &Value) -> Value {
    let system = format!("{SYSTEM}\n\nAnswer with one JSON object that matches this JSON Schema:\n{}", schema(params));
    json!({
        "model": model,
        "messages": [
            { "role": "system", "content": system },
            { "role": "user", "content": prompt(params) },
        ],
        "response_format": { "type": "json_object" },
        "stream": false,
    })
}

/// The plan from a Chat Completions response.
pub fn read_openai(response: &Value) -> Result<Value, String> {
    let choice = &response["choices"][0];
    if choice["finish_reason"] == "length" {
        return Err("the remote plan was cut off".into());
    }
    let message = &choice["message"];
    if message["refusal"].as_str().is_some_and(|r| !r.is_empty()) {
        return Err("the remote model declined to plan this".into());
    }
    parse_plan(message["content"].as_str().ok_or("the remote model sent no plan")?)
}

/// The JSON plan, allowing a model that wraps it in a code fence.
fn parse_plan(text: &str) -> Result<Value, String> {
    let trimmed = text.trim();
    let inner = trimmed.strip_prefix("```json").or_else(|| trimmed.strip_prefix("```")).map(|t| t.trim_end_matches("```").trim()).unwrap_or(trimmed);
    let plan: Value = serde_json::from_str(inner).map_err(|_| "the remote plan was not valid JSON".to_string())?;
    if !plan["steps"].is_array() {
        return Err("the remote plan had no steps list".into());
    }
    Ok(plan)
}

/// One planning request to the chosen provider. Returns the plan JSON.
pub async fn request(http: &reqwest::Client, choice: &super::Choice, key: &str, params: &Value) -> Result<Value, String> {
    let mut headers = HeaderMap::new();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    if choice.provider == "anthropic" {
        headers.insert("x-api-key", net::secret_header(key)?);
        headers.insert("anthropic-version", HeaderValue::from_static(anthropic::API_VERSION));
        if anthropic::caps(&choice.model).fallback {
            headers.insert("anthropic-beta", HeaderValue::from_static(FALLBACK_BETA));
        }
        let url = anthropic::messages_url(&choice.base_url);
        let body = anthropic_body(&choice.model, params);
        let response = net::post_json(http, &url, headers, &body, &choice.name, Some(TIMEOUT)).await?;
        let value: Value = response.json().await.map_err(|_| format!("{} sent a reply that could not be read.", choice.name))?;
        return read_anthropic(&value);
    }
    headers.insert(AUTHORIZATION, net::secret_header(&format!("Bearer {key}"))?);
    let body = openai_body(&choice.model, params);
    let response = net::post_json(http, &super::openai::chat_url(&choice.base_url), headers, &body, &choice.name, Some(TIMEOUT)).await?;
    let value: Value = response.json().await.map_err(|_| format!("{} sent a reply that could not be read.", choice.name))?;
    read_openai(&value)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn params() -> Value {
        json!({
            "request": "Open the App Store page for an ad blocker",
            "tools": [
                { "name": "open.url", "description": "Open a web address in the default browser.", "parameters": {"type":"object","properties":{"url":{"type":"string"}},"required":["url"]} },
                { "name": "system.default_browser", "description": "Find the default browser.", "parameters": {"type":"object","properties":{}} },
            ],
            "context": { "frontmostApp": "Safari", "defaultBrowser": "Safari", "approvedFolders": ["~/Downloads"], "extra": "The computer runs macOS." },
            "maxSteps": 8,
            "timeoutMs": 7500,
        })
    }

    #[test]
    fn only_the_request_catalog_and_context_go_out() {
        let p = prompt(&params());
        assert_eq!(
            p,
            "Request: Open the App Store page for an ad blocker\n\nContext:\n- Frontmost app: Safari\n- Default browser: Safari\n- Approved folders: ~/Downloads\n- Notes: The computer runs macOS.\n\nTools:\n- open.url: Open a web address in the default browser.\n- system.default_browser: Find the default browser."
        );
        let body = anthropic_body("claude-opus-5-5", &params());
        let mut keys: Vec<&String> = body.as_object().unwrap().keys().collect();
        keys.sort();
        assert_eq!(keys, vec!["fallbacks", "max_tokens", "messages", "model", "output_config", "system"]);
        assert_eq!(body["messages"].as_array().unwrap().len(), 1);
        assert!(body.get("tool_choice").is_none() && body.get("thinking").is_none() && body.get("temperature").is_none());
        assert_eq!(body["output_config"]["effort"], "low");
        assert_eq!(body["fallbacks"], "default");
    }

    #[test]
    fn the_schema_closes_every_object_and_ties_args_to_their_tool() {
        let s = schema(&params());
        assert_eq!(s["additionalProperties"], false);
        let branches = s["properties"]["steps"]["items"]["anyOf"].as_array().unwrap();
        assert_eq!(branches.len(), 2);
        assert_eq!(branches[0]["properties"]["tool"]["const"], "open.url");
        assert_eq!(branches[0]["properties"]["args"]["additionalProperties"], false);
        assert_eq!(branches[0]["properties"]["args"]["required"], json!(["url"]));
        assert_eq!(branches[1]["properties"]["args"], json!({ "type": "object", "properties": {}, "additionalProperties": false }));
        assert_eq!(branches[1]["additionalProperties"], false);
        // No constraint JSON outputs rejects.
        let text = s.to_string();
        for banned in ["minLength", "maxLength", "minimum", "maximum", "maxItems", "minItems"] {
            assert!(!text.contains(banned), "{banned}");
        }
    }

    /// A recorded Messages response (thinking omitted, then the JSON text).
    #[test]
    fn reads_a_recorded_anthropic_plan() {
        let recorded = json!({
            "id": "msg_01", "type": "message", "role": "assistant", "model": "claude-opus-5-5",
            "content": [
                { "type": "thinking", "thinking": "", "signature": "sig" },
                { "type": "text", "text": "{\"summary\":\"Open the ad blocker's page in Safari.\",\"reasoning\":\"Safari is the default browser.\",\"steps\":[{\"tool\":\"open.url\",\"title\":\"Open the store page\",\"args\":{\"url\":\"https://apps.apple.com/app/id1\"}}]}" }
            ],
            "stop_reason": "end_turn",
            "usage": { "input_tokens": 900, "output_tokens": 120 }
        });
        let plan = read_anthropic(&recorded).unwrap();
        assert_eq!(plan["steps"][0]["tool"], "open.url");
        assert_eq!(plan["steps"][0]["args"]["url"], "https://apps.apple.com/app/id1");
        let declined = json!({ "content": [], "stop_reason": "refusal", "stop_details": { "type": "refusal", "category": "cyber" } });
        assert_eq!(read_anthropic(&declined).unwrap_err(), "the remote model declined to plan this");
        let cut = json!({ "content": [{ "type": "text", "text": "{\"summ" }], "stop_reason": "max_tokens" });
        assert_eq!(read_anthropic(&cut).unwrap_err(), "the remote plan was cut off");
        let garbled = json!({ "content": [{ "type": "text", "text": "Sure! Here you go." }], "stop_reason": "end_turn" });
        assert!(read_anthropic(&garbled).is_err());
    }

    /// A recorded Chat Completions response, with the plan in a code fence.
    #[test]
    fn reads_a_recorded_openai_compatible_plan() {
        let body = openai_body("gpt-6.2-sol", &params());
        assert_eq!(body["response_format"]["type"], "json_object");
        assert!(body["messages"][0]["content"].as_str().unwrap().contains("\"anyOf\""));
        let recorded = json!({
            "id": "chatcmpl-1", "object": "chat.completion",
            "choices": [{ "index": 0, "finish_reason": "stop", "message": { "role": "assistant", "content": "```json\n{\"summary\":\"Find your browser.\",\"reasoning\":\"\",\"steps\":[{\"tool\":\"system.default_browser\",\"title\":\"Find your default browser\",\"args\":{}}]}\n```" } }]
        });
        let plan = read_openai(&recorded).unwrap();
        assert_eq!(plan["steps"][0]["tool"], "system.default_browser");
        let refused = json!({ "choices": [{ "finish_reason": "stop", "message": { "content": null, "refusal": "I can't help with that." } }] });
        assert_eq!(read_openai(&refused).unwrap_err(), "the remote model declined to plan this");
        let cut = json!({ "choices": [{ "finish_reason": "length", "message": { "content": "{" } }] });
        assert_eq!(read_openai(&cut).unwrap_err(), "the remote plan was cut off");
        let no_steps = json!({ "choices": [{ "finish_reason": "stop", "message": { "content": "{\"summary\":\"x\"}" } }] });
        assert_eq!(read_openai(&no_steps).unwrap_err(), "the remote plan had no steps list");
    }
}
