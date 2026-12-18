//! OpenAI-compatible Chat Completions with tools, for every provider except
//! Anthropic (OpenAI, OpenRouter, Groq, xAI, Gemini's compatibility layer,
//! Mistral, DeepSeek, and local servers such as Ollama or LM Studio).
//! Streamed (Agent speed): words are shown as they arrive, and a tool call is
//! used only once the turn has ended, never one that was cut off. A provider
//! that will not stream gets the same request without it, or answers in one
//! piece, which is read the same way.
//!
//! The same rules and tools as the Anthropic path, and an explicit output
//! limit (idea 5). A provider that rejects the limit gets the request again
//! without it (only that setting changes, never the words). Most providers
//! cache a stable prefix by themselves; the system message and tools never
//! change during a task, OpenAI gets a `prompt_cache_key`, and routes that
//! take Anthropic-style cache control (OpenRouter's Claude and Gemini models,
//! the Premium service) get a breakpoint on the system rules. The Premium
//! service picks its model itself (Claude models that cache), so its requests
//! always carry the rules breakpoint and a top-level one for the
//! conversation, which the service passes through unchanged; its pacing
//! answers are waited out (`super::premium`).

use super::events::Usage;
use super::net;
use super::session::{Conversation, ModelTurn, Paragraphs, Stop, TextSink, ToolCall, ToolResult};
use super::tools::ToolSpec;
use futures_util::future::BoxFuture;
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE, HeaderMap, HeaderValue};
use serde_json::{Value, json};
use std::time::Duration;

/// A non-streamed turn can take a while on a long answer.
const TURN_TIMEOUT: Duration = Duration::from_secs(600);
/// Screen pictures kept in the conversation; older ones become a line of text,
/// so long tasks stay under providers' per-request image limits.
const MAX_PICTURES: usize = 2;
/// What a picture becomes for a model that reads text only.
pub const TEXT_ONLY_PICTURE: &str = "(A picture was taken here; this model reads text only, so use the text found in it.)";
const OLD_PICTURE: &str = "(An earlier picture, no longer shown.)";

/// A provider refused a request that held pictures: the model reads text only.
fn rejects_pictures(error: &str) -> bool {
    let e = error.to_ascii_lowercase();
    e.contains("did not accept the request") || ["image", "vision", "multimodal", "multi-modal", "content must be a string"].iter().any(|w| e.contains(w))
}

fn has_pictures(messages: &[Value]) -> bool {
    messages.iter().any(|m| m["content"].as_array().is_some_and(|parts| parts.iter().any(|p| p["type"] == "image_url")))
}

/// Replaces picture parts in user messages, oldest first, keeping the newest `keep`.
/// Returns how many were replaced.
fn replace_pictures(messages: &mut [Value], keep: usize, with: &str) -> usize {
    let total: usize = messages.iter().map(|m| m["content"].as_array().map_or(0, |parts| parts.iter().filter(|p| p["type"] == "image_url").count())).sum();
    let mut drop = total.saturating_sub(keep);
    let replaced = drop;
    for message in messages.iter_mut() {
        if drop == 0 {
            break;
        }
        if let Some(parts) = message["content"].as_array_mut() {
            for part in parts.iter_mut() {
                if drop > 0 && part["type"] == "image_url" {
                    *part = json!({ "type": "text", "text": with });
                    drop -= 1;
                }
            }
        }
    }
    replaced
}

pub fn chat_url(base: &str) -> String {
    format!("{}/chat/completions", base.trim().trim_end_matches('/'))
}

pub fn tools_json(specs: &[ToolSpec]) -> Vec<Value> {
    specs.iter().map(|t| json!({ "type": "function", "function": { "name": t.name, "description": t.description, "parameters": t.schema } })).collect()
}

/// The output-limit field this provider reads: OpenAI's newer models take
/// only `max_completion_tokens`; other compatible services read `max_tokens`.
fn limit_field(provider: &str) -> &'static str {
    if provider == "openai" { "max_completion_tokens" } else { "max_tokens" }
}

/// How long a streamed reply may go quiet.
const IDLE: Duration = Duration::from_secs(300);

/// The provider would not stream (or not take `stream_options`).
fn rejects_stream(error: &str) -> bool {
    let e = error.to_ascii_lowercase();
    e.contains("did not accept the request") && e.contains("stream")
}

/// A streamed Chat Completions reply, put back together chunk by chunk into
/// the shape of a reply in one piece, so it is read the same way.
#[derive(Default)]
pub struct Streamed {
    text: String,
    refusal: String,
    /// By index: id, name, arguments as sent so far.
    calls: Vec<(String, String, String)>,
    finish: Option<String>,
    usage: Option<Value>,
    model: Option<String>,
    error: Option<Value>,
    done: bool,
}

impl Streamed {
    /// Takes in one event's data; returns new words to show.
    pub fn apply(&mut self, data: &str) -> Option<String> {
        let data = data.trim();
        if data == "[DONE]" {
            self.done = true;
            return None;
        }
        let v: Value = serde_json::from_str(data).ok()?;
        if let Some(error) = v.get("error") {
            self.error = Some(error.clone());
            return None;
        }
        if let Some(model) = v.get("model").and_then(Value::as_str) {
            self.model.get_or_insert_with(|| model.to_string());
        }
        if let Some(usage) = v.get("usage").filter(|u| u.is_object()) {
            self.usage = Some(usage.clone());
        }
        let choice = v.pointer("/choices/0")?;
        if let Some(finish) = choice.get("finish_reason").and_then(Value::as_str) {
            self.finish = Some(finish.to_string());
        }
        let delta = choice.get("delta")?;
        if let Some(refusal) = delta.get("refusal").and_then(Value::as_str) {
            self.refusal.push_str(refusal);
        }
        for call in delta.get("tool_calls").and_then(Value::as_array).into_iter().flatten() {
            let index = call.get("index").and_then(Value::as_u64).map_or(self.calls.len().saturating_sub(1), |i| i as usize);
            while self.calls.len() <= index {
                self.calls.push(Default::default());
            }
            let slot = &mut self.calls[index];
            if let Some(id) = call.get("id").and_then(Value::as_str) {
                slot.0 = id.to_string();
            }
            if let Some(name) = call.pointer("/function/name").and_then(Value::as_str) {
                slot.1.push_str(name);
            }
            if let Some(args) = call.pointer("/function/arguments").and_then(Value::as_str) {
                slot.2.push_str(args);
            }
        }
        let text = delta.get("content").and_then(Value::as_str).filter(|t| !t.is_empty())?;
        self.text.push_str(text);
        Some(text.to_string())
    }

    /// The reply in one piece, or None when the stream ended before any
    /// finish reason (cut off: nothing of it is used).
    pub fn finish(self) -> Option<Value> {
        if let Some(error) = self.error {
            return Some(json!({ "error": error }));
        }
        let finish = self.finish?;
        let calls: Vec<Value> = self.calls.into_iter().map(|(id, name, args)| json!({ "id": id, "type": "function", "function": { "name": name, "arguments": args } })).collect();
        let mut message = json!({ "role": "assistant", "content": if self.text.is_empty() { Value::Null } else { json!(self.text) } });
        if !calls.is_empty() {
            message["tool_calls"] = json!(calls);
        }
        if !self.refusal.is_empty() {
            message["refusal"] = json!(self.refusal);
        }
        Some(json!({ "model": self.model, "choices": [{ "finish_reason": finish, "message": message }], "usage": self.usage.unwrap_or(Value::Null) }))
    }
}

/// The provider rejected the output limit (too high for the model, or a name it does not take).
fn rejects_limit(error: &str) -> bool {
    let e = error.to_ascii_lowercase();
    e.contains("max_tokens") || e.contains("max_completion_tokens") || e.contains("max tokens") || e.contains("maximum output")
}

/// Whether this route passes Anthropic-style `cache_control` on to the model.
/// The Premium service names no model to the app (it picks one of its own
/// Claude models), and passes `cache_control` through: always.
pub fn takes_cache_control(provider: &str, model: &str) -> bool {
    let m = model.to_ascii_lowercase();
    let cacheable_model = m.starts_with("anthropic/") || m.starts_with("google/") || m.starts_with("claude") || m.starts_with("gemini");
    provider == super::PREMIUM || (provider == "openrouter" && cacheable_model)
}

/// The system message: plain text, or one text part with a cache breakpoint
/// where the route takes one.
pub fn system_message(provider: &str, model: &str, system: &str) -> Value {
    if takes_cache_control(provider, model) {
        json!({ "role": "system", "content": [{ "type": "text", "text": system, "cache_control": { "type": "ephemeral" } }] })
    } else {
        json!({ "role": "system", "content": system })
    }
}

/// One request. `limit` is the output limit (left out once the provider rejected it).
#[cfg(test)]
pub fn request_body(provider: &str, model: &str, messages: &[Value], tools: &[Value], limit: Option<u64>) -> Value {
    request_body_streamed(provider, model, messages, tools, limit, false)
}

/// `request_body`, streamed or not. A streamed request asks for the usage in the last chunk.
pub fn request_body_streamed(provider: &str, model: &str, messages: &[Value], tools: &[Value], limit: Option<u64>, stream: bool) -> Value {
    let mut body = json!({ "model": model, "messages": messages, "stream": stream });
    // An empty list is refused by some providers (a lesson has no tools).
    if !tools.is_empty() {
        body["tools"] = json!(tools);
    }
    if stream && provider != super::PREMIUM {
        // The Premium service sets this itself and forwards only its own list of fields.
        body["stream_options"] = json!({ "include_usage": true });
    }
    if let Some(limit) = limit {
        body[limit_field(provider)] = json!(limit);
    }
    if provider == "openai" {
        // Routes requests with the same prefix to the same cache.
        body["prompt_cache_key"] = json!(CACHE_KEY);
    }
    if provider == super::PREMIUM {
        // Automatic caching of the growing conversation; the service forwards it as sent.
        body["cache_control"] = json!({ "type": "ephemeral" });
    }
    body
}

/// One key for every Flow request, so screen tasks, Buddies, and Code share cached prefixes.
const CACHE_KEY: &str = "flowship-flow";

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

    let finish = choice.get("finish_reason").and_then(Value::as_str);
    let refusal = message.get("refusal").and_then(Value::as_str);
    let stop = match finish {
        Some("length") => Stop::MaxTokens,
        _ if !calls.is_empty() => Stop::ToolUse,
        _ => match flowship_core::refusal::from_signal(finish, None, refusal) {
            Some(_) => Stop::Refusal(None),
            None => Stop::EndTurn,
        },
    };
    // A refusal with no other text: keep its words, so the user can read them.
    let text = text.or_else(|| refusal.map(str::trim).filter(|r| !r.is_empty()).map(str::to_string));
    let mut stored = json!({ "role": "assistant", "content": text.clone().map(Value::String).unwrap_or(Value::Null) });
    if !stored_calls.is_empty() {
        stored["tool_calls"] = Value::Array(stored_calls);
    }
    let count = |path: &str| v.pointer(path).and_then(Value::as_u64).unwrap_or(0);
    // Cached input: OpenAI, OpenRouter, Groq and most others in prompt_tokens_details; DeepSeek on its own.
    let read = count("/usage/prompt_tokens_details/cached_tokens").max(count("/usage/prompt_cache_hit_tokens"));
    let write = count("/usage/prompt_tokens_details/cache_write_tokens");
    let usage = Usage { input_tokens: count("/usage/prompt_tokens"), output_tokens: count("/usage/completion_tokens"), cache_read_tokens: read, cache_write_tokens: write };
    Ok(Parsed { text, message: stored, calls, stop, usage })
}

pub struct OpenAiConversation {
    http: reqwest::Client,
    key: String,
    url: String,
    model: String,
    /// The provider's name for messages ("OpenAI", "Groq").
    provider: String,
    /// The provider's id ("openai", "openrouter", "custom"), for its request fields.
    provider_id: String,
    tools: Vec<Value>,
    messages: Vec<Value>,
    next_id: usize,
    /// Pictures go to the model until it turns out to read text only (D95).
    vision: bool,
    /// The output limit, until the provider turns out not to take it.
    limit: Option<u64>,
    /// Reasoning effort, sent where the provider's list says the model takes it (OpenRouter's `reasoning`).
    effort: Option<&'static str>,
    /// Batches of old results trimmed so far.
    trims: usize,
    /// Premium: where to tell the user that Flow is pacing.
    pace: Option<super::premium::Notice>,
    /// Replies are streamed, until the provider turns out not to stream.
    stream: bool,
    /// Gets every piece of text exactly as it streams (lessons read their lines from it).
    raw: Option<super::anthropic::PartialSink>,
    /// The provider would not take an output limit: none is sent again.
    limit_rejected: bool,
}

impl OpenAiConversation {
    /// `provider` is the provider's name for messages, `provider_id` its id.
    #[allow(clippy::too_many_arguments)]
    pub fn new(http: reqwest::Client, key: String, base_url: &str, model: &str, provider: &str, provider_id: &str, system: String, tools: &[ToolSpec], prompt: &str) -> OpenAiConversation {
        OpenAiConversation {
            http,
            key,
            url: chat_url(base_url),
            model: model.to_string(),
            provider: provider.to_string(),
            provider_id: provider_id.to_string(),
            tools: tools_json(tools),
            messages: vec![system_message(provider_id, model, &system), json!({ "role": "user", "content": prompt })],
            next_id: 0,
            vision: true,
            // The Premium service caps every answer at its own limit; Flow asks for the same.
            limit: Some(if provider_id == super::PREMIUM { super::premium::OUTPUT_LIMIT } else { super::rules::OUTPUT_LIMIT }),
            effort: None,
            trims: 0,
            pace: None,
            stream: true,
            raw: None,
            limit_rejected: false,
        }
    }

    /// The next turns run on `model`, with `effort` where the provider's list
    /// says the model takes one, and an output limit (Agent speed).
    pub fn set_turn(&mut self, model: &str, effort: Option<&'static str>, limit: u64) {
        if model != self.model {
            self.switch_model(model);
        }
        self.effort = effort;
        if !self.limit_rejected {
            let cap = if self.provider_id == super::PREMIUM { super::premium::OUTPUT_LIMIT } else { limit };
            self.limit = Some(limit.min(cap));
        }
    }

    /// Premium: tells the user through `notice` while Flow waits out a pacing answer.
    pub fn with_pace_notice(mut self, notice: super::premium::Notice) -> OpenAiConversation {
        self.pace = Some(notice);
        self
    }

    /// Goes on with another model of the same provider (the history is kept;
    /// the system message is rebuilt, since its cache field depends on the model).
    pub fn switch_model(&mut self, model: &str) {
        let system = match &self.messages[0]["content"] {
            Value::String(s) => s.clone(),
            Value::Array(parts) => parts.iter().filter_map(|p| p["text"].as_str()).collect::<Vec<_>>().join(""),
            _ => String::new(),
        };
        self.model = model.to_string();
        self.messages[0] = system_message(&self.provider_id, model, &system);
    }

    /// The request body the next turn sends, for tests that compare providers.
    pub fn body(&self) -> Value {
        let mut body = request_body_streamed(&self.provider_id, &self.model, &self.messages, &self.tools, self.limit, self.stream);
        // Only OpenRouter's list says which models take an effort, and its field is `reasoning`.
        if let Some(effort) = self.effort
            && self.provider_id == "openrouter"
        {
            body["reasoning"] = json!({ "effort": effort });
        }
        body
    }

    /// Uses this reasoning effort where the provider's list said the model takes one.
    pub fn with_effort(mut self, effort: Option<&'static str>) -> OpenAiConversation {
        self.effort = effort;
        self
    }

    pub fn trims(&self) -> usize {
        self.trims
    }

    /// Trims old results in one batch, only when the history is large.
    pub fn tidy(&mut self) {
        if super::tokens::tidy(&mut self.messages) {
            self.trims += 1;
        }
    }

    /// Whether pictures still go to this model.
    pub fn sees_pictures(&self) -> bool {
        self.vision
    }

    /// Adds a user message with pictures (`(media type, base64)`), as image
    /// parts the model can see; for a model that reads text only, a line instead.
    pub fn add_user_pictures(&mut self, text: &str, pictures: &[(String, String)]) {
        if !self.vision || pictures.is_empty() {
            let line = if pictures.is_empty() { text.to_string() } else { format!("{text}\n{TEXT_ONLY_PICTURE}") };
            self.add_user_text(&line);
            return;
        }
        let mut parts = vec![json!({ "type": "text", "text": text })];
        parts.extend(pictures.iter().map(|(mime, data)| json!({ "type": "image_url", "image_url": { "url": format!("data:{mime};base64,{data}") } })));
        self.messages.push(json!({ "role": "user", "content": parts }));
    }

    /// Hands every piece of text on as it streams, unchanged and at once.
    pub fn set_raw(&mut self, sink: super::anthropic::PartialSink) {
        self.raw = Some(sink);
    }

    /// Adds what the model had written before it was cut off, so it knows where it stopped.
    pub fn add_unfinished(&mut self, text: &str) {
        self.messages.push(json!({ "role": "assistant", "content": text }));
    }

    /// Adds a plain user message (a note from the user between turns).
    pub fn add_user_text(&mut self, text: &str) {
        self.messages.push(json!({ "role": "user", "content": text }));
    }

    fn headers(&self) -> Result<HeaderMap, String> {
        let mut headers = HeaderMap::new();
        headers.insert(AUTHORIZATION, net::secret_header(&format!("Bearer {}", self.key))?);
        headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        Ok(headers)
    }

    /// One request; the reply and how long Premium's pacing held it.
    async fn send(&mut self) -> Result<(reqwest::Response, std::time::Duration), String> {
        let body = self.body();
        if self.provider_id == super::PREMIUM {
            // The same request again after each pacing wait; the user is told while Flow waits.
            return super::premium::post_paced(&self.http, &self.url, self.headers()?, &body, Some(TURN_TIMEOUT), self.pace.as_ref()).await;
        }
        net::post_json(&self.http, &self.url, self.headers()?, &body, &self.provider, Some(TURN_TIMEOUT)).await.map(|r| (r, std::time::Duration::ZERO))
    }

    async fn turn(&mut self, on_text: &TextSink<'_>) -> Result<ModelTurn, String> {
        self.tidy();
        replace_pictures(&mut self.messages, MAX_PICTURES, OLD_PICTURE);
        let started = std::time::Instant::now();
        let mut response = self.send().await;
        // A provider that will not stream: the same request in one piece.
        if let Err(e) = &response
            && self.stream
            && rejects_stream(e)
            && !net::is_payment_error(e)
        {
            log::info!("code: {} did not stream with {}; going on in one piece", self.provider, self.model);
            self.stream = false;
            response = self.send().await;
        }
        // A model whose own output limit is lower: the same request without the limit.
        if let Err(e) = &response
            && self.limit.is_some()
            && rejects_limit(e)
            // A payment error is the person's to answer: nothing is sent again by itself.
            && !net::is_payment_error(e)
        {
            log::info!("code: {} did not take the output limit with {}; going on without it", self.provider, self.model);
            self.limit = None;
            self.limit_rejected = true;
            response = self.send().await;
        }
        let (response, paced) = match response {
            Ok(sent) => sent,
            // A model that reads text only: go on with the text found in the pictures.
            Err(e) if self.vision && rejects_pictures(&e) && has_pictures(&self.messages) && !net::is_payment_error(&e) => {
                log::info!("code: {} did not take pictures with {}; going on with text", self.provider, self.model);
                self.vision = false;
                replace_pictures(&mut self.messages, 0, TEXT_ONLY_PICTURE);
                self.send().await?
            }
            Err(e) => return Err(e),
        };
        // The model that answered: the Premium service says which of its models it used; others name it in the body.
        let served = response.headers().get("x-flow-model").and_then(|v| v.to_str().ok()).map(str::to_string);
        let streamed = response.headers().get(CONTENT_TYPE).and_then(|v| v.to_str().ok()).is_some_and(|t| t.contains("text/event-stream"));
        let mut paragraphs = Paragraphs::default();
        let mut first_byte = None;
        let value: Value = if streamed {
            let mut response = response;
            let mut parser = super::sse::SseParser::default();
            let mut reply = Streamed::default();
            loop {
                let chunk = tokio::time::timeout(IDLE, response.chunk())
                    .await
                    .map_err(|_| format!("{} stopped sending the reply. Try again.", self.provider))?
                    .map_err(|e| net::network_error(&self.provider, &e))?;
                let Some(bytes) = chunk else { break };
                first_byte.get_or_insert_with(|| started.elapsed());
                for event in parser.push(&bytes) {
                    if let Some(text) = reply.apply(&event.data) {
                        if let Some(raw) = &self.raw {
                            raw(&text);
                        }
                        paragraphs.push(0, &text, on_text);
                    }
                }
            }
            reply.finish().ok_or_else(|| format!("{} stopped the reply before it finished. Try again.", self.provider))?
        } else {
            let value = response.json().await.map_err(|_| format!("{} sent a reply that could not be read.", self.provider))?;
            first_byte = Some(started.elapsed());
            value
        };
        let parsed = parse_response(&value, &mut self.next_id).map_err(|e| format!("{}: {e}.", self.provider))?;
        if !streamed && let Some(text) = &parsed.text {
            if let Some(raw) = &self.raw {
                raw(text);
            }
            paragraphs.push(0, text, on_text);
        }
        paragraphs.flush(on_text);
        self.messages.push(parsed.message);
        let model = served.or_else(|| value["model"].as_str().map(str::to_string)).filter(|m| !m.trim().is_empty());
        let timing = super::timing::TurnTiming { first_byte: first_byte.unwrap_or_else(|| started.elapsed()).saturating_sub(paced), total: started.elapsed(), paced };
        // These providers have no fallback signal of their own.
        Ok(ModelTurn { tool_calls: parsed.calls, stop: parsed.stop, usage: parsed.usage, model, fell_back: false, timing })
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
    fn pictures_are_kept_newest_first_and_dropped_for_text_models() {
        let picture =
            |n: u8| json!({ "role": "user", "content": [{ "type": "text", "text": format!("look {n}") }, { "type": "image_url", "image_url": { "url": format!("data:image/jpeg;base64,{n}") } }] });
        let mut messages = vec![json!({ "role": "user", "content": "task" }), picture(1), picture(2), picture(3)];
        assert_eq!(replace_pictures(&mut messages, MAX_PICTURES, OLD_PICTURE), 1);
        assert_eq!(messages[1]["content"][1]["text"], OLD_PICTURE);
        assert_eq!(messages[3]["content"][1]["type"], "image_url");
        assert_eq!(replace_pictures(&mut messages, 0, TEXT_ONLY_PICTURE), 2);
        assert!(!serde_json::to_string(&messages).unwrap().contains("image_url"));
        assert!(rejects_pictures("Groq did not accept the request (messages[3].content must be a string)."));
        assert!(rejects_pictures("Cerebras did not accept the request."));
        assert!(!rejects_pictures("Groq is limiting requests for this key right now."));
    }

    #[test]
    fn requests_use_nested_function_tools() {
        let messages = vec![json!({"role": "system", "content": "s"}), json!({"role": "user", "content": "Goal: x"})];
        let tools = tools_json(&specs());
        let body = request_body("openai", "gpt-6.2-sol", &messages, &tools, Some(16_000));
        assert_eq!(body["model"], "gpt-6.2-sol");
        assert_eq!(body["stream"], false);
        assert_eq!(body["max_completion_tokens"], 16_000);
        assert_eq!(body["prompt_cache_key"], "flowship-flow");
        assert_eq!(body["messages"][0]["role"], "system");
        assert_eq!(body["tools"][0]["type"], "function");
        assert_eq!(body["tools"][0]["function"]["name"], "read_file");
        assert_eq!(body["tools"][0]["function"]["parameters"]["required"], json!(["path"]));
        assert!(body.get("temperature").is_none());
        assert_eq!(chat_url("https://api.groq.com/openai/v1/"), "https://api.groq.com/openai/v1/chat/completions");
        // Other services read max_tokens and get no OpenAI-only fields; a rejected limit is left out.
        let groq = request_body("groq", "qwen/qwen3.8-27b", &messages, &tools, Some(16_000));
        assert_eq!(groq["max_tokens"], 16_000);
        assert!(groq.get("prompt_cache_key").is_none() && groq.get("max_completion_tokens").is_none());
        assert!(request_body("groq", "m", &messages, &tools, None).get("max_tokens").is_none());
        assert!(rejects_limit("Groq did not accept the request (max_tokens must be less than or equal to 8192)."));
        assert!(!rejects_limit("Groq is limiting requests for this key right now."));
    }

    #[test]
    fn token_efficiency_cache_routes_and_cached_usage() {
        assert_eq!(system_message("openrouter", "anthropic/claude-opus-5-5", "rules")["content"][0]["cache_control"], json!({ "type": "ephemeral" }));
        assert_eq!(system_message("premium", "gemini-3.8-flash", "rules")["content"][0]["text"], "rules");
        // Premium's ids ("flow-flagship") name no provider model; its Claude models cache, so the rules always carry a breakpoint.
        assert_eq!(system_message("premium", "flow-flagship", "rules")["content"][0]["cache_control"], json!({ "type": "ephemeral" }));
        let premium = request_body("premium", "flow-flagship", &[json!({"role": "user", "content": "x"})], &[], Some(4096));
        assert_eq!((premium["cache_control"].clone(), premium["max_tokens"].clone()), (json!({ "type": "ephemeral" }), json!(4096)));
        assert!(premium.get("prompt_cache_key").is_none() && premium.get("reasoning").is_none());
        assert_eq!(system_message("openrouter", "meta-llama/llama-4-scout", "rules")["content"], "rules", "routes without cache control get plain text");
        assert_eq!(system_message("openai", "gpt-6.2-sol", "rules")["content"], "rules");
        let reply = json!({ "choices": [{ "finish_reason": "stop", "message": { "content": "ok" } }], "usage": { "prompt_tokens": 5000, "completion_tokens": 20, "prompt_tokens_details": { "cached_tokens": 4096 } } });
        assert_eq!(parse_response(&reply, &mut 0).unwrap().usage, Usage { input_tokens: 5000, output_tokens: 20, cache_read_tokens: 4096, cache_write_tokens: 0 });
        let deepseek = json!({ "choices": [{ "finish_reason": "stop", "message": { "content": "ok" } }], "usage": { "prompt_tokens": 900, "completion_tokens": 9, "prompt_cache_hit_tokens": 640 } });
        assert_eq!(parse_response(&deepseek, &mut 0).unwrap().usage.cache_read_tokens, 640);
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
        assert_eq!(parsed.usage, Usage::new(900, 40));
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
        // A refusal field counts as the provider's own signal, and its words are kept for the user.
        let refused = json!({"choices": [{"finish_reason": "stop", "message": {"content": null, "refusal": "I can't help with that."}}]});
        let parsed = parse_response(&refused, &mut next).unwrap();
        assert_eq!((parsed.stop, parsed.text.as_deref()), (Stop::Refusal(None), Some("I can't help with that.")));
        let error = json!({"error": {"message": "Invalid model", "type": "invalid_request_error"}});
        assert!(parse_response(&error, &mut next).unwrap_err().contains("Invalid model"));
        let parts = json!({"choices": [{"finish_reason": "stop", "message": {"content": [{"type": "text", "text": "a"}, {"type": "text", "text": "b"}]}}]});
        assert_eq!(parse_response(&parts, &mut next).unwrap().text.as_deref(), Some("ab"));
    }
}
