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
//! (`output_config.format`), effort `low` (planning is short), and the
//! server-side refusal fallback where the model has it. Claude Opus 5.5
//! rejects a forced `tool_choice`, which is why the plan comes back as JSON
//! text rather than a tool call. Other providers: OpenAI-compatible Chat
//! Completions in JSON mode, with the same schema in the prompt.
//!
//! The schema is small on purpose. An earlier one had an `anyOf` branch per
//! tool with each tool's own parameters, and providers rejected it as too
//! large a grammar to compile (structured outputs allow at most 24 optional
//! parameters and 16 union-typed ones across a request, plus an internal size
//! limit). Now every field is required, nothing is a union, and a step's
//! `args` is one JSON object written as a string, which `parse_plan` reads
//! and the plan's catalog validation checks against the tool, as before.
//!
//! The tool catalog and Flow's rules are in the system prompt, which stays
//! the same from request to request, so it is cached; the request and its
//! context come after it.

use super::anthropic;
use super::net;
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE, HeaderMap, HeaderValue};
use serde_json::{Value, json};
use std::time::Duration;

/// Planning is short; a slow provider gives way to the on-device model.
const TIMEOUT: Duration = Duration::from_secs(45);
const MAX_TOKENS: u64 = super::rules::OUTPUT_LIMIT;
const FALLBACK_BETA: &str = "server-side-fallback-2026-07-01";

/// The same rules the on-device planner follows (engine Prompts.plan).
const PLANNER: &str = "You plan actions for a computer assistant. You turn a spoken request into a short, ordered plan of tool calls. \
You never run anything yourself: a separate executor runs the steps after the user approves them.\n\n\
Rules:\n\
1. Use only the tools listed. Each step calls exactly one tool, with arguments that match that tool's parameters.\n\
2. Use the fewest steps that complete the request, in the order they should run.\n\
3. Fill arguments with concrete values taken from the request and the context. Only use file paths inside the approved folders.\n\
4. If the tools cannot do what was asked, return no steps and say so in the summary.\n\
5. reasoning: one or two short sentences on how the steps achieve the request. summary: one sentence telling the user what will happen. detail: one short line, or an empty string.\n\
6. args: the tool's arguments as one JSON object written as a string, for example \"{\\\"url\\\": \\\"https://example.com\\\"}\", or \"{}\" when the tool takes none.\n\
7. Reply with the plan only.";

/// The system prompt: the planner's rules, Flow's rules, and the tool
/// catalog with each tool's parameters. The same for every request with the
/// same catalog, so the provider's cache holds it.
pub fn system(params: &Value) -> String {
    let mut lines = vec![PLANNER.to_string(), String::new(), super::rules::flow_rules(super::rules::Sender::Planner), String::new(), "Tools:".to_string()];
    for tool in params["tools"].as_array().into_iter().flatten() {
        lines.push(format!("- {}: {} Arguments: {}", tool["name"].as_str().unwrap_or(""), tool["description"].as_str().unwrap_or(""), arguments(&tool["parameters"])));
    }
    lines.join("\n")
}

/// A tool's parameters in one short line: `{"url": string (required), "app": string}`.
fn arguments(schema: &Value) -> String {
    let required: Vec<&str> = schema["required"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let fields: Vec<String> = schema["properties"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(name, s)| {
            let kind = s["type"].as_str().unwrap_or("value");
            let options = s["enum"].as_array().map(|e| format!(" one of {}", Value::Array(e.clone()))).unwrap_or_default();
            let note = s["description"].as_str().map(|d| format!(", {d}")).unwrap_or_default();
            format!("\"{name}\": {kind}{options}{}{note}", if required.contains(&name.as_str()) { " (required)" } else { "" })
        })
        .collect();
    if fields.is_empty() { "none".into() } else { format!("{{{}}}", fields.join(", ")) }
}

/// The user message: the request and its context. These change from request
/// to request, so they come after the cached system prompt.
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
    lines.join("\n")
}

/// The plan's JSON schema. Small and flat, so every provider compiles it:
/// every field required, no unions, the tool's name from a plain list, and
/// `args` as a JSON object written as a string (checked after the reply).
pub fn schema(params: &Value) -> Value {
    let names: Vec<Value> = params["tools"].as_array().into_iter().flatten().filter_map(|t| t["name"].as_str()).map(|n| json!(n)).collect();
    json!({
        "type": "object",
        "properties": {
            "summary": { "type": "string" },
            "reasoning": { "type": "string" },
            "steps": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {
                        "tool": { "type": "string", "enum": names },
                        "title": { "type": "string" },
                        "detail": { "type": "string" },
                        "args": { "type": "string", "description": "The tool's arguments as one JSON object, written as a string." },
                    },
                    "required": ["tool", "title", "detail", "args"],
                    "additionalProperties": false,
                },
            },
        },
        "required": ["summary", "reasoning", "steps"],
        "additionalProperties": false,
    })
}

pub fn anthropic_body(model: &str, params: &Value) -> Value {
    let mut body = json!({
        "model": model,
        "max_tokens": MAX_TOKENS,
        // Fixed for a given catalog, so cached from one request to the next.
        "system": [{ "type": "text", "text": system(params), "cache_control": { "type": "ephemeral" } }],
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
        Some("refusal") => return Err(DECLINED.into()),
        Some("max_tokens") => return Err("the remote plan was cut off".into()),
        _ => {}
    }
    let text = response["content"].as_array().and_then(|blocks| blocks.iter().find(|b| b["type"] == "text")).and_then(|b| b["text"].as_str()).ok_or("the remote model sent no plan")?;
    parse_plan(text)
}

pub fn openai_body(provider: &str, model: &str, params: &Value) -> Value {
    let system = format!("{}\n\nAnswer with one JSON object that matches this JSON Schema:\n{}", system(params), schema(params));
    let mut body = json!({
        "model": model,
        "messages": [
            super::openai::system_message(provider, model, &system),
            { "role": "user", "content": prompt(params) },
        ],
        "response_format": { "type": "json_object" },
        "stream": false,
    });
    body[if provider == "openai" { "max_completion_tokens" } else { "max_tokens" }] = json!(MAX_TOKENS);
    body
}

/// The plan from a Chat Completions response.
pub fn read_openai(response: &Value) -> Result<Value, String> {
    let choice = &response["choices"][0];
    if choice["finish_reason"] == "length" {
        return Err("the remote plan was cut off".into());
    }
    let message = &choice["message"];
    if message["refusal"].as_str().is_some_and(|r| !r.is_empty()) {
        return Err(DECLINED.into());
    }
    parse_plan(message["content"].as_str().ok_or("the remote model sent no plan")?)
}

/// The JSON plan, allowing a model that wraps it in a code fence.
fn parse_plan(text: &str) -> Result<Value, String> {
    let trimmed = text.trim();
    let inner = trimmed.strip_prefix("```json").or_else(|| trimmed.strip_prefix("```")).map(|t| t.trim_end_matches("```").trim()).unwrap_or(trimmed);
    let mut plan: Value = serde_json::from_str(inner).map_err(|_| "the remote plan was not valid JSON".to_string())?;
    let Some(steps) = plan["steps"].as_array_mut() else { return Err("the remote plan had no steps list".into()) };
    // `args` comes as a JSON object written as a string; older replies may send the object itself.
    for step in steps.iter_mut() {
        let args = match &step["args"] {
            Value::String(s) if s.trim().is_empty() => json!({}),
            Value::String(s) => serde_json::from_str::<Value>(s).ok().filter(Value::is_object).ok_or("the remote plan had arguments that were not a JSON object")?,
            Value::Object(_) => step["args"].clone(),
            Value::Null => json!({}),
            _ => return Err("the remote plan had arguments that were not a JSON object".into()),
        };
        step["args"] = args;
        if step["detail"].as_str().is_some_and(|d| d.trim().is_empty()) {
            step.as_object_mut().map(|o| o.remove("detail"));
        }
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
        return read_reply(choice, &value);
    }
    headers.insert(AUTHORIZATION, net::secret_header(&format!("Bearer {key}"))?);
    let body = openai_body(&choice.provider, &choice.model, params);
    let url = super::openai::chat_url(&choice.base_url);
    let response = if choice.provider == super::PREMIUM { premium_reply(http, &url, headers, &body).await? } else { net::post_json(http, &url, headers, &body, &choice.name, Some(TIMEOUT)).await? };
    let value: Value = response.json().await.map_err(|_| format!("{} sent a reply that could not be read.", choice.name))?;
    read_reply(choice, &value)
}

/// Planning on Premium: a pacing answer is waited out and the same request
/// sent again while the waits add up to `premium::PLAN_WAIT`; a longer wait
/// ends planning with a plain line, and Flow plans another way (planning is
/// short, and a screen task that follows waits out its own pacing with the
/// user told and Stop at hand).
async fn premium_reply(http: &reqwest::Client, url: &str, headers: HeaderMap, body: &Value) -> Result<reqwest::Response, String> {
    premium_reply_with(http, url, headers, body, tokio::time::sleep).await
}

/// `premium_reply` with the waits on a clock the caller gives (a test's own).
async fn premium_reply_with<S, SF>(http: &reqwest::Client, url: &str, headers: HeaderMap, body: &Value, sleep: S) -> Result<reqwest::Response, String>
where
    S: Fn(Duration) -> SF,
    SF: std::future::Future<Output = ()>,
{
    use super::premium::{self, Sent};
    let mut waited = Duration::ZERO;
    loop {
        match premium::post(http, url, headers.clone(), body, Some(TIMEOUT)).await? {
            Sent::Reply(response) => return Ok(response),
            Sent::Paced(wait) if waited + wait <= premium::PLAN_WAIT => {
                log::info!("premium: planning waits {} s for pacing", wait.as_secs());
                sleep(wait).await;
                waited += wait;
            }
            Sent::Paced(wait) => return Err(premium::plan_pace_line(wait)),
        }
    }
}

/// Reads a planning reply and says plainly, naming the provider and the
/// model that answered, when it declined or could not be read (idea 5).
pub fn read_reply(choice: &super::Choice, value: &Value) -> Result<Value, String> {
    use flowship_core::refusal::{self, Decline};
    let model = value["model"].as_str().filter(|m| !m.is_empty()).unwrap_or(&choice.model).to_string();
    let read = if choice.provider == "anthropic" { read_anthropic(value) } else { read_openai(value) };
    match read {
        Err(e) if e == DECLINED => {
            let category = value.pointer("/stop_details/category").and_then(Value::as_str).map(str::to_string);
            Err(refusal::message(&choice.name, &model, &Decline::Provider(category)))
        }
        Err(e) => Err(format!("{} ({model}): {e}", choice.name)),
        Ok(plan) => {
            // A plan with no steps whose summary declines, as the rules ask.
            let empty = plan["steps"].as_array().is_some_and(Vec::is_empty);
            match plan["summary"].as_str().and_then(refusal::text_decline) {
                Some(decline) if empty => Err(refusal::message(&choice.name, &model, &decline)),
                _ => Ok(plan),
            }
        }
    }
}

/// What the readers return for a provider's own decline signal.
const DECLINED: &str = "the remote model declined to plan this";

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
            "Request: Open the App Store page for an ad blocker\n\nContext:\n- Frontmost app: Safari\n- Default browser: Safari\n- Approved folders: ~/Downloads\n- Notes: The computer runs macOS."
        );
        let s = system(&params());
        assert!(
            s.ends_with("Tools:\n- open.url: Open a web address in the default browser. Arguments: {\"url\": string (required)}\n- system.default_browser: Find the default browser. Arguments: none")
        );
        assert!(s.contains(&crate::code::rules::flow_rules(crate::code::rules::Sender::Planner)), "the planner gets Flow's rules too");
        let body = anthropic_body("claude-opus-5-5", &params());
        assert_eq!(body["system"][0]["cache_control"], json!({ "type": "ephemeral" }), "the fixed system prompt is cached");
        let mut keys: Vec<&String> = body.as_object().unwrap().keys().collect();
        keys.sort();
        assert_eq!(keys, vec!["fallbacks", "max_tokens", "messages", "model", "output_config", "system"]);
        assert_eq!(body["messages"].as_array().unwrap().len(), 1);
        assert!(body.get("tool_choice").is_none() && body.get("thinking").is_none() && body.get("temperature").is_none());
        assert_eq!(body["output_config"]["effort"], "low");
        assert_eq!(body["fallbacks"], "default");
    }

    /// Counts what structured outputs limit: optional parameters (at most 24
    /// per request), parameters with union types (at most 16), and objects.
    fn complexity(schema: &Value, optional: &mut usize, unions: &mut usize, objects: &mut usize) {
        match schema {
            Value::Object(map) => {
                if map.contains_key("anyOf") || map.contains_key("oneOf") || map.get("type").is_some_and(Value::is_array) {
                    *unions += 1;
                }
                if map.get("type").and_then(Value::as_str) == Some("object") {
                    *objects += 1;
                    let required: Vec<&str> = map.get("required").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect();
                    *optional += map.get("properties").and_then(Value::as_object).map_or(0, |p| p.keys().filter(|k| !required.contains(&k.as_str())).count());
                }
                for v in map.values() {
                    complexity(v, optional, unions, objects);
                }
            }
            Value::Array(items) => items.iter().for_each(|v| complexity(v, optional, unions, objects)),
            _ => {}
        }
    }

    /// The catalog Flow sends, as large as it gets: forty tools with optional parameters.
    fn big_catalog() -> Value {
        let tools: Vec<Value> = (0..40)
            .map(|i| {
                json!({ "name": format!("tool.number_{i}"), "description": "Does a thing.", "parameters": {
                    "type": "object",
                    "properties": { "path": { "type": "string" }, "app": { "type": "string" }, "mode": { "type": "string", "enum": ["a", "b"] }, "count": { "type": ["integer", "null"] } },
                    "required": ["path"]
                } })
            })
            .collect();
        json!({ "request": "x", "tools": tools, "context": {} })
    }

    /// Measured: the old schema (an `anyOf` branch per tool, each with its own
    /// parameters) went over the compiler's limits and was rejected. This one
    /// has no optional parameters and no unions whatever the catalog, and
    /// grows only by a tool's name.
    #[test]
    fn plan_schema_stays_small_enough_to_compile() {
        let s = schema(&big_catalog());
        let (mut optional, mut unions, mut objects) = (0, 0, 0);
        complexity(&s, &mut optional, &mut unions, &mut objects);
        assert_eq!(optional, 0, "every field is required");
        assert_eq!(unions, 0, "no anyOf, oneOf, or type lists");
        assert_eq!(objects, 2, "the plan and one step shape, nothing nested per tool");
        let size = s.to_string().len();
        assert!(size < 1_400, "the plan schema grew to {size} bytes; keep it flat (each tool adds only its name)");
        assert_eq!(s["properties"]["steps"]["items"]["properties"]["tool"]["enum"].as_array().unwrap().len(), 40);
        assert_eq!(s["properties"]["steps"]["items"]["properties"]["args"]["type"], "string");
        let text = s.to_string();
        for banned in ["minLength", "maxLength", "minimum", "maximum", "maxItems", "minItems", "anyOf", "const"] {
            assert!(!text.contains(banned), "{banned}");
        }
        // Each tool's parameters go to the model as words in the system prompt instead.
        assert!(system(&big_catalog()).contains("- tool.number_7: Does a thing. Arguments: {"));
    }

    /// A recorded Messages response (thinking omitted, then the JSON text).
    #[test]
    fn reads_a_recorded_anthropic_plan() {
        let recorded = json!({
            "id": "msg_01", "type": "message", "role": "assistant", "model": "claude-opus-5-5",
            "content": [
                { "type": "thinking", "thinking": "", "signature": "sig" },
                { "type": "text", "text": "{\"summary\":\"Open the ad blocker's page in Safari.\",\"reasoning\":\"Safari is the default browser.\",\"steps\":[{\"tool\":\"open.url\",\"title\":\"Open the store page\",\"detail\":\"\",\"args\":\"{\\\"url\\\":\\\"https://apps.apple.com/app/id1\\\"}\"}]}" }
            ],
            "stop_reason": "end_turn",
            "usage": { "input_tokens": 900, "output_tokens": 120 }
        });
        let plan = read_anthropic(&recorded).unwrap();
        assert_eq!(plan["steps"][0]["tool"], "open.url");
        assert_eq!(plan["steps"][0]["args"]["url"], "https://apps.apple.com/app/id1", "args written as a string become the object");
        assert!(plan["steps"][0].get("detail").is_none(), "an empty detail is left out");
        let bad_args = json!({ "content": [{ "type": "text", "text": "{\"summary\":\"s\",\"reasoning\":\"\",\"steps\":[{\"tool\":\"open.url\",\"title\":\"t\",\"detail\":\"\",\"args\":\"url=x\"}]}" }], "stop_reason": "end_turn" });
        assert!(read_anthropic(&bad_args).unwrap_err().contains("not a JSON object"));
        let declined = json!({ "content": [], "stop_reason": "refusal", "stop_details": { "type": "refusal", "category": "cyber" } });
        assert_eq!(read_anthropic(&declined).unwrap_err(), "the remote model declined to plan this");
        let cut = json!({ "content": [{ "type": "text", "text": "{\"summ" }], "stop_reason": "max_tokens" });
        assert_eq!(read_anthropic(&cut).unwrap_err(), "the remote plan was cut off");
        let garbled = json!({ "content": [{ "type": "text", "text": "Sure! Here you go." }], "stop_reason": "end_turn" });
        assert!(read_anthropic(&garbled).is_err());
    }

    /// Item 9: a rejected request and a declined plan, as the provider sends
    /// them, end in a plain line that names the provider and the model.
    #[test]
    fn plan_schema_rejection_and_declines_name_the_provider() {
        // The body Anthropic sends with a 400 when a schema is too complex to compile.
        let rejected = r#"{"type":"error","error":{"type":"invalid_request_error","message":"Schema is too complex for compilation. Simplify your tool schemas."},"request_id":"req_1"}"#;
        let why = super::super::net::http_error("Anthropic", 400, rejected);
        assert_eq!(why, "Anthropic did not accept the request (Schema is too complex for compilation. Simplify your tool schemas.).");

        let claude =
            crate::code::Choice { provider: "anthropic".into(), name: "Anthropic".into(), base_url: "https://api.anthropic.com".into(), model: "claude-opus-5-5".into(), ..Default::default() };
        let refused = json!({ "model": "claude-opus-5-5", "content": [], "stop_reason": "refusal", "stop_details": { "type": "refusal", "category": "cyber" } });
        assert_eq!(read_reply(&claude, &refused).unwrap_err(), "Anthropic's safety check stopped this task (its reason: \"cyber\"). Model: claude-opus-5-5.");
        let declined = json!({ "model": "claude-opus-5-5", "content": [{ "type": "text", "text": "{\"summary\":\"I won't do this task. It is a graded exam.\",\"reasoning\":\"\",\"steps\":[]}" }], "stop_reason": "end_turn" });
        assert!(read_reply(&claude, &declined).unwrap_err().starts_with("Anthropic (claude-opus-5-5) said it will not do this task: \"It is a graded exam.\""));
        let groq = crate::code::Choice { provider: "groq".into(), name: "Groq".into(), base_url: "https://api.groq.com/openai/v1".into(), model: "qwen/qwen3.8-27b".into(), ..Default::default() };
        let cut = json!({ "choices": [{ "finish_reason": "length", "message": { "content": "{" } }] });
        assert_eq!(read_reply(&groq, &cut).unwrap_err(), "Groq (qwen/qwen3.8-27b): the remote plan was cut off");
    }

    /// A recorded Chat Completions response, with the plan in a code fence.
    #[test]
    fn reads_a_recorded_openai_compatible_plan() {
        let body = openai_body("openai", "gpt-6.2-sol", &params());
        assert_eq!(body["response_format"]["type"], "json_object");
        assert_eq!(body["max_completion_tokens"], 16_000, "an explicit output limit, as on Anthropic");
        assert!(body["messages"][0]["content"].as_str().unwrap().contains("\"enum\":[\"open.url\",\"system.default_browser\"]"));
        assert_eq!(openai_body("groq", "m", &params())["max_tokens"], 16_000);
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

    /// Check 8.9: the remote planner on Premium sends to the service with the
    /// token, waits out a short pacing answer and sends the same request
    /// again, and after a long one ends planning with a plain line, so Flow
    /// plans another way.
    #[test]
    fn premium_task_the_planner_waits_briefly_or_plans_another_way() {
        use crate::code::premium::tests::{StandIn, body_of, pacing_answer};
        let content =
            json!({ "summary": "Open the page.", "reasoning": "One step.", "steps": [{ "tool": "open.url", "title": "Open the page", "detail": "", "args": "{\"url\": \"https://example.com\"}" }] });
        let reply = json!({ "model": "anthropic/claude-haiku-5.5", "choices": [{ "finish_reason": "stop", "message": { "content": content.to_string() } }] });
        let service = StandIn::start(vec![pacing_answer(1), ("200 OK", vec![], reply.to_string()), pacing_answer(900)]);
        let choice = super::super::Choice {
            provider: super::super::PREMIUM.into(),
            name: "FlowShip Premium".into(),
            base_url: format!("{}/v1", service.base),
            model: "flow-flagship".into(),
            ..Default::default()
        };
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let http = reqwest::Client::builder().timeout(Duration::from_secs(10)).build().unwrap();
        let run = |key: &'static str| rt.block_on(async { tokio::time::timeout(Duration::from_secs(10), request(&http, &choice, key, &params())).await.expect("planning never hangs") });
        let plan = run("planner-session-tok").unwrap();
        assert_eq!(plan["steps"][0]["tool"], "open.url");
        let long = run("planner-session-tok").unwrap_err();
        assert_eq!(long, "FlowShip Premium is pacing itself after heavy use and could plan again in about 15 minutes");
        let seen = service.seen();
        assert_eq!(seen.len(), 3);
        for request in &seen {
            assert!(request.starts_with("POST /v1/chat/completions "));
            assert!(request.to_ascii_lowercase().contains("authorization: bearer planner-session-tok"));
        }
        assert_eq!(body_of(&seen[0]), body_of(&seen[1]), "the same request again after the short wait");
        let sent: Value = serde_json::from_str(body_of(&seen[0])).unwrap();
        assert_eq!(sent["messages"][0]["content"][0]["cache_control"], json!({ "type": "ephemeral" }), "the planner's rules stay cacheable through the service");
        assert_eq!(sent["response_format"]["type"], "json_object");
    }

    /// Check 8.9: the planner gives up once its pacing waits would pass 20
    /// seconds in all, across several short waits; up to 20 seconds, it waits.
    #[test]
    fn premium_task_the_planner_gives_up_after_twenty_seconds_in_all() {
        use crate::code::premium::tests::{StandIn, pacing_answer};
        let content = json!({ "summary": "Open the page.", "reasoning": "", "steps": [] });
        let plan = json!({ "choices": [{ "finish_reason": "stop", "message": { "content": content.to_string() } }] }).to_string();
        // Waits of 7 seconds: 7 and 14 are within the limit, 21 is not.
        let service = StandIn::start(vec![pacing_answer(7), pacing_answer(7), pacing_answer(7), pacing_answer(10), pacing_answer(10), ("200 OK", vec![], plan)]);
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let http = reqwest::Client::builder().timeout(Duration::from_secs(10)).build().unwrap();
        let url = format!("{}/v1/chat/completions", service.base);
        let slept = std::sync::Mutex::new(Vec::new());
        // The test's own clock: a wait is noted and passes at once.
        let sleep = |wait: Duration| {
            slept.lock().unwrap().push(wait);
            async {}
        };
        let body = openai_body("premium", "flow-flagship", &params());
        let given_up = rt.block_on(premium_reply_with(&http, &url, HeaderMap::new(), &body, &sleep)).expect_err("it gives up");
        assert_eq!(given_up, "FlowShip Premium is pacing itself after heavy use and could plan again in about 7 seconds");
        assert_eq!(*slept.lock().unwrap(), vec![Duration::from_secs(7), Duration::from_secs(7)], "14 seconds waited; a third wait would pass 20");
        assert_eq!(service.seen().len(), 3);
        // Two waits of 10 seconds make exactly 20: it waits them out and plans.
        slept.lock().unwrap().clear();
        assert!(rt.block_on(premium_reply_with(&http, &url, HeaderMap::new(), &body, &sleep)).is_ok());
        assert_eq!(*slept.lock().unwrap(), vec![Duration::from_secs(10), Duration::from_secs(10)]);
        assert_eq!(service.seen().len(), 6);
    }
}
