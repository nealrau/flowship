//! OpenAI-compatible Chat Completions with tools, for every provider except
//! Anthropic (OpenAI, OpenRouter, Groq, xAI, Gemini's compatibility layer,
//! Mistral, DeepSeek, and local servers such as Ollama or LM Studio). Not
//! streamed: each turn's text is shown when the turn arrives.

use super::events::Usage;
use super::net;
use super::session::{Conversation, ModelTurn, Paragraphs, Stop, TextSink, ToolCall, ToolResult};
use super::tools::ToolSpec;
use futures_util::future::BoxFuture;
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE, HeaderMap, HeaderValue};
use serde_json::{Map, Value, json};
use std::time::Duration;

/// A non-streamed turn can take a while on a long answer.
const TURN_TIMEOUT: Duration = Duration::from_secs(600);

pub fn chat_url(base: &str) -> String {
    format!("{}/chat/completions", base.trim().trim_end_matches('/'))
}

pub fn tools_json(specs: &[ToolSpec]) -> Vec<Value> {
    specs.iter().map(|t| json!({ "type": "function", "function": { "name": t.name, "description": t.description, "parameters": t.schema } })).collect()
}

pub fn request_body(model: &str, messages: &[Value], tools: &[Value], extra: &Map<String, Value>) -> Value {
    let mut body = json!({ "model": model, "messages": messages, "tools": tools, "stream": false });
    for (key, value) in extra {
        body[key] = value.clone();
    }
    body
}

/// Tool results as `tool` messages, one per call, in call order.
pub fn result_messages(results: Vec<ToolResult>) -> Vec<Value> {
    results
        .into_iter()
        .map(|r| {
            let content = if r.is_error { format!("Error: {}", r.content) } else { r.content };
            json!({ "role": "tool", "tool_call_id": r.id, "content": content })
        })
        .collect()
}

#[derive(Debug)]
pub struct Parsed {
    pub text: Option<String>,
    /// The assistant message to keep in the transcript.
    pub message: Value,
    pub calls: Vec<ToolCall>,
    pub stop: Stop,
    pub usage: Usage,
}

/// Reads one Chat Completions answer. Calls without an id get one, so every
/// result can be matched to its call.
pub fn parse_response(v: &Value, next_id: &mut usize) -> Result<Parsed, String> {
    if v.get("choices").is_none()
        && let Some(message) = v.pointer("/error/message").and_then(Value::as_str)
    {
        return Err(format!("the service reported an error ({})", message.chars().take(200).collect::<String>()));
    }
    let choice = v.pointer("/choices/0").ok_or("the reply had no answer in it")?;
    let message = choice.get("message").ok_or("the reply had no message in it")?;
    let text = match message.get("content") {
        Some(Value::String(s)) => Some(s.clone()),
        Some(Value::Array(parts)) => Some(parts.iter().filter_map(|p| p.get("text").and_then(Value::as_str)).collect::<Vec<_>>().join("")),
        _ => None,
    }
    .filter(|t| !t.trim().is_empty());

    let mut calls = Vec::new();
    let mut stored_calls = Vec::new();
    for call in message.get("tool_calls").and_then(Value::as_array).into_iter().flatten() {
        let name = call.pointer("/function/name").and_then(Value::as_str).unwrap_or("").to_string();
        let id = match call.get("id").and_then(Value::as_str).filter(|s| !s.is_empty()) {
            Some(id) => id.to_string(),
            None => {
                *next_id += 1;
                format!("call_{next_id}")
            }
        };
        let input = match call.pointer("/function/arguments") {
            Some(Value::String(s)) if s.trim().is_empty() => Ok(json!({})),
            Some(Value::String(s)) => serde_json::from_str::<Value>(s).ok().filter(Value::is_object).ok_or_else(|| s.clone()),
            Some(object @ Value::Object(_)) => Ok(object.clone()),
            _ => Ok(json!({})),
        };
        let arguments = match &input {
            Ok(args) => args.to_string(),
            Err(raw) => raw.clone(),
        };
        stored_calls.push(json!({ "id": id, "type": "function", "function": { "name": name, "arguments": arguments } }));
        calls.push(ToolCall { id, name, input });
    }

    let stop = match choice.get("finish_reason").and_then(Value::as_str) {
        Some("length") => Stop::MaxTokens,
        _ if !calls.is_empty() => Stop::ToolUse,
        Some("content_filter") => Stop::Refusal(None),
        _ => Stop::EndTurn,
    };
    let mut stored = json!({ "role": "assistant", "content": text.clone().map(Value::String).unwrap_or(Value::Null) });
    if !stored_calls.is_empty() {
        stored["tool_calls"] = Value::Array(stored_calls);
    }
    let count = |path: &str| v.pointer(path).and_then(Value::as_u64).unwrap_or(0);
    let usage = Usage { input_tokens: count("/usage/prompt_tokens"), output_tokens: count("/usage/completion_tokens") };
    Ok(Parsed { text, message: stored, calls, stop, usage })
}

pub struct OpenAiConversation {
    http: reqwest::Client,
    key: String,
    url: String,
    model: String,
    /// The provider's name for messages ("OpenAI", "Groq").
    provider: String,
    tools: Vec<Value>,
    messages: Vec<Value>,
    extra: Map<String, Value>,
    next_id: usize,
}

impl OpenAiConversation {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        http: reqwest::Client,
        key: String,
        base_url: &str,
        model: &str,
        provider: &str,
        system: String,
        tools: &[ToolSpec],
        prompt: &str,
        extra: Map<String, Value>,
    ) -> OpenAiConversation {
        OpenAiConversation {
            http,
            key,
            url: chat_url(base_url),
            model: model.to_string(),
            provider: provider.to_string(),
            tools: tools_json(tools),
            messages: vec![json!({ "role": "system", "content": system }), json!({ "role": "user", "content": prompt })],
            extra,
            next_id: 0,
        }
    }

    fn headers(&self) -> Result<HeaderMap, String> {
        let mut headers = HeaderMap::new();
        headers.insert(AUTHORIZATION, net::secret_header(&format!("Bearer {}", self.key))?);
        headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        Ok(headers)
    }

    async fn turn(&mut self, on_text: &TextSink<'_>) -> Result<ModelTurn, String> {
        let body = request_body(&self.model, &self.messages, &self.tools, &self.extra);
        let response = net::post_json(&self.http, &self.url, self.headers()?, &body, &self.provider, Some(TURN_TIMEOUT)).await?;
        let value: Value = response.json().await.map_err(|_| format!("{} sent a reply that could not be read.", self.provider))?;
        let parsed = parse_response(&value, &mut self.next_id).map_err(|e| format!("{}: {e}.", self.provider))?;
        if let Some(text) = &parsed.text {
            let mut paragraphs = Paragraphs::default();
            paragraphs.push(0, text, on_text);
            paragraphs.flush(on_text);
        }
        self.messages.push(parsed.message);
        Ok(ModelTurn { tool_calls: parsed.calls, stop: parsed.stop, usage: parsed.usage })
    }
}

impl Conversation for OpenAiConversation {
    fn next<'a>(&'a mut self, on_text: &'a TextSink<'a>) -> BoxFuture<'a, Result<ModelTurn, String>> {
        Box::pin(self.turn(on_text))
    }

    fn add_results(&mut self, results: Vec<ToolResult>) {
        self.messages.extend(result_messages(results));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::code::tools::specs;

    #[test]
    fn requests_use_nested_function_tools() {
        let messages = vec![json!({"role": "system", "content": "s"}), json!({"role": "user", "content": "Goal: x"})];
        let tools = tools_json(&specs());
        let mut extra = Map::new();
        extra.insert("reasoning_effort".into(), json!("none"));
        let body = request_body("gpt-6.1-terra", &messages, &tools, &extra);
        assert_eq!(body["model"], "gpt-6.1-terra");
        assert_eq!(body["stream"], false);
        assert_eq!(body["reasoning_effort"], "none");
        assert_eq!(body["messages"][0]["role"], "system");
        assert_eq!(body["tools"][0]["type"], "function");
        assert_eq!(body["tools"][0]["function"]["name"], "read_file");
        assert_eq!(body["tools"][0]["function"]["parameters"]["required"], json!(["path"]));
        assert!(body.get("temperature").is_none());
        assert_eq!(chat_url("https://api.groq.com/openai/v1/"), "https://api.groq.com/openai/v1/chat/completions");
    }

    #[test]
    fn parses_tool_calls_and_results() {
        let reply = json!({
            "id": "chatcmpl-1",
            "choices": [{
                "index": 0,
                "finish_reason": "tool_calls",
                "message": {
                    "role": "assistant",
                    "content": "Let me look.",
                    "tool_calls": [
                        {"id": "call_a", "type": "function", "function": {"name": "read_file", "arguments": "{\"path\":\"README.md\"}"}},
                        {"type": "function", "function": {"name": "list_dir", "arguments": ""}},
                        {"id": "call_c", "type": "function", "function": {"name": "grep", "arguments": "{\"pattern\": "}}
                    ]
                }
            }],
            "usage": {"prompt_tokens": 900, "completion_tokens": 40, "total_tokens": 940}
        });
        let mut next = 0;
        let parsed = parse_response(&reply, &mut next).unwrap();
        assert_eq!(parsed.text.as_deref(), Some("Let me look."));
        assert_eq!(parsed.stop, Stop::ToolUse);
        assert_eq!(parsed.usage, Usage { input_tokens: 900, output_tokens: 40 });
        assert_eq!(parsed.calls[0].input, Ok(json!({"path": "README.md"})));
        assert_eq!(parsed.calls[1].id, "call_1", "a missing id is filled in");
        assert_eq!(parsed.calls[1].input, Ok(json!({})));
        assert_eq!(parsed.calls[2].input, Err("{\"pattern\": ".to_string()));
        assert_eq!(parsed.message["tool_calls"][1]["id"], "call_1");
        assert_eq!(parsed.message["content"], "Let me look.");
        assert_eq!(
            result_messages(vec![ToolResult { id: "call_a".into(), content: "# Readme".into(), is_error: false }, ToolResult::error("call_1", "Denied by the user.")]),
            vec![json!({"role": "tool", "tool_call_id": "call_a", "content": "# Readme"}), json!({"role": "tool", "tool_call_id": "call_1", "content": "Error: Denied by the user."})]
        );
    }

    #[test]
    fn parses_final_answers_limits_filters_and_errors() {
        let mut next = 0;
        let done = json!({"choices": [{"finish_reason": "stop", "message": {"role": "assistant", "content": "All set."}}]});
        let parsed = parse_response(&done, &mut next).unwrap();
        assert_eq!((parsed.stop, parsed.calls.len()), (Stop::EndTurn, 0));
        assert!(parsed.message.get("tool_calls").is_none());
        let cut = json!({"choices": [{"finish_reason": "length", "message": {"content": "...", "tool_calls": [{"id": "x", "function": {"name": "write_file", "arguments": "{\"pa"}}]}}]});
        assert_eq!(parse_response(&cut, &mut next).unwrap().stop, Stop::MaxTokens);
        let filtered = json!({"choices": [{"finish_reason": "content_filter", "message": {"content": null}}]});
        assert_eq!(parse_response(&filtered, &mut next).unwrap().stop, Stop::Refusal(None));
        let error = json!({"error": {"message": "Invalid model", "type": "invalid_request_error"}});
        assert!(parse_response(&error, &mut next).unwrap_err().contains("Invalid model"));
        let parts = json!({"choices": [{"finish_reason": "stop", "message": {"content": [{"type": "text", "text": "a"}, {"type": "text", "text": "b"}]}}]});
        assert_eq!(parse_response(&parts, &mut next).unwrap().text.as_deref(), Some("ab"));
    }
}
