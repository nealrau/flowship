//! Anthropic's Messages API over raw HTTP (there is no official Rust SDK),
//! following the claude-api reference:
//!
//! - `anthropic-version: 2026-10-21` (no `temperature`, `top_p`, or `top_k`).
//! - Default model `claude-opus-5-5`, adaptive thinking (always on there),
//!   effort set explicitly because its default is only `medium`.
//! - Streaming with `max_tokens` 64000 and `eager_input_streaming` on every
//!   tool; tool input is parsed strictly and handed back when it is broken.
//! - Prompt caching: a breakpoint on the last tool, one on the system rules
//!   (both fixed for the whole task, so Buddies and later turns read them),
//!   and top-level automatic caching for the growing conversation. Lines that
//!   change come in the messages, after this prefix. Old results are trimmed
//!   in one batch when the history grows large (`super::tokens`).
//! - `fallbacks: "default"` (beta `server-side-fallback-2026-07-01`) so a
//!   safety decline is retried on Anthropic's recommended model.
//! - Assistant turns, thinking blocks included, are sent back unchanged; the
//!   transcript is append-only, and `prefix_mismatch_behavior: "drop_block"`
//!   (beta `thinking-binding-controls-2026-08-01`) is set explicitly so an
//!   unexpected mismatch drops a thinking block instead of failing the turn.
//! - Server-side web search (`web_search_tool`): `web_search_20260318` with
//!   `allowed_callers: ["direct"]` (no dynamic filtering, so no code
//!   execution container) on Claude 4.6 and later, `web_search_20250305` when
//!   an older model may answer a turn; no beta header. Its blocks go back
//!   unchanged (`encrypted_content` included), `pause_turn` resumes as any
//!   pause, and the `web_search_result_location` citations are kept for the
//!   answer's sources. An organization that turned web search off answers
//!   400: the conversation then goes on with the client-side tool it replaced.

use super::events::Usage;
use super::net;
use super::session::{Conversation, ModelTurn, Paragraphs, Stop, TextSink, ToolCall, ToolResult};
use super::sse::SseParser;
use super::tools::ToolSpec;
use futures_util::future::BoxFuture;
use reqwest::header::{CONTENT_TYPE, HeaderMap, HeaderValue};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::time::Duration;

pub const API_VERSION: &str = "2026-10-21";
pub const DEFAULT_MODEL: &str = "claude-opus-5-5";
const MAX_TOKENS: u64 = super::rules::OUTPUT_LIMIT_STREAMED;
const FALLBACK_BETA: &str = "server-side-fallback-2026-07-01";
const BINDING_BETA: &str = "thinking-binding-controls-2026-08-01";
/// How long a stream may go quiet (the API sends pings while it works).
const IDLE: Duration = Duration::from_secs(300);

/// What a model accepts, so a model chosen in settings later gets a valid request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Caps {
    pub adaptive: bool,
    pub effort: Option<&'static str>,
    pub fallback: bool,
    pub binding: bool,
}

pub fn caps(model: &str) -> Caps {
    let m = model.trim();
    let adaptive = ["claude-fable-5", "claude-mythos-5", "claude-opus-5", "claude-opus-4-8", "claude-opus-4-7", "claude-opus-4-6", "claude-sonnet-5", "claude-sonnet-4-6", "claude-haiku-5"]
        .iter()
        .any(|p| m.starts_with(p));
    // Fable and Mythos start at high; the Opus, Sonnet, and Haiku lines at medium for agentic coding.
    let effort = if !adaptive {
        None
    } else if m.starts_with("claude-fable-5") || m.starts_with("claude-mythos-5") {
        Some("high")
    } else {
        Some("medium")
    };
    let fallback = ["claude-fable-5-2", "claude-fable-5-1", "claude-opus-5-5", "claude-opus-5", "claude-sonnet-5-5"].contains(&m);
    let binding = adaptive && ["claude-fable-5-1", "claude-fable-5-2", "claude-mythos-5-1", "claude-mythos-5-2", "claude-opus-5-5", "claude-sonnet-5-5", "claude-haiku-5-5"].contains(&m);
    Caps { adaptive, effort, fallback, binding }
}

pub fn messages_url(base: &str) -> String {
    let base = base.trim().trim_end_matches('/');
    let base = if base.is_empty() { "https://api.anthropic.com" } else { base };
    if base.ends_with("/v1") { format!("{base}/messages") } else { format!("{base}/v1/messages") }
}

pub fn betas(model: &str) -> Option<String> {
    let caps = caps(model);
    let mut list = Vec::new();
    if caps.fallback {
        list.push(FALLBACK_BETA);
    }
    if caps.binding {
        list.push(BINDING_BETA);
    }
    (!list.is_empty()).then(|| list.join(","))
}

pub fn request_body(model: &str, system: &str, tools: &[ToolSpec], messages: &[Value]) -> Value {
    let caps = caps(model);
    let mut tools: Vec<Value> = tools.iter().map(|t| json!({ "name": t.name, "description": t.description, "input_schema": t.schema, "eager_input_streaming": true })).collect();
    // Breakpoint 1: the tools, which never change during a task.
    if let Some(last) = tools.last_mut() {
        last["cache_control"] = json!({ "type": "ephemeral" });
    }
    let mut body = json!({
        "model": model,
        "max_tokens": MAX_TOKENS,
        "stream": true,
        // Breakpoint 2: the system rules, fixed for the task (no dates or modes in it).
        "system": [{ "type": "text", "text": system, "cache_control": { "type": "ephemeral" } }],
        "tools": tools,
        "messages": messages,
        // Breakpoint 3: automatic, on the newest block of the growing conversation.
        "cache_control": { "type": "ephemeral" },
    });
    if caps.adaptive {
        let mut thinking = json!({ "type": "adaptive" });
        if caps.binding {
            thinking["block_binding"] = json!({ "prefix_mismatch_behavior": "drop_block" });
        }
        body["thinking"] = thinking;
    }
    if let Some(effort) = caps.effort {
        body["output_config"] = json!({ "effort": effort });
    }
    if caps.fallback {
        body["fallbacks"] = json!("default");
    }
    body
}

/// The user message that carries tool results back, in call order.
pub fn results_message(results: Vec<ToolResult>) -> Value {
    let content: Vec<Value> = results
        .into_iter()
        .map(|r| {
            let mut block = json!({ "type": "tool_result", "tool_use_id": r.id, "content": r.content });
            if r.is_error {
                block["is_error"] = json!(true);
            }
            block
        })
        .collect();
    json!({ "role": "user", "content": content })
}

fn kind(v: &Value) -> &str {
    v.get("type").and_then(Value::as_str).unwrap_or("")
}

/// The assistant content to send back next turn. After a mid-reply fallback,
/// only text survives before the last `fallback` block (which stays where it
/// was); everything after it is kept. Empty text blocks are not accepted back.
pub fn echo_content(blocks: Vec<Value>) -> Vec<Value> {
    let boundary = blocks.iter().rposition(|b| kind(b) == "fallback");
    blocks
        .into_iter()
        .enumerate()
        .filter(|(i, b)| {
            let t = kind(b);
            if t == "text" && b.get("text").and_then(Value::as_str).is_some_and(str::is_empty) {
                return false;
            }
            match boundary {
                Some(at) if *i < at => t == "text" || t == "fallback",
                _ => true,
            }
        })
        .map(|(_, b)| b)
        .collect()
}

pub enum Signal {
    Text(usize, String),
    BlockDone(usize),
}

/// Rebuilds the message from stream events, keeping every field the API sent
/// (thinking signatures, fallback markers) so it can go back unchanged.
#[derive(Default)]
pub struct Accumulator {
    blocks: Vec<Value>,
    partial: HashMap<usize, String>,
    /// tool_use id to the raw input that was not a valid JSON object.
    invalid: HashMap<String, String>,
    stop_reason: Option<String>,
    category: Option<String>,
    tokens: [u64; 4],
    done: bool,
    /// The model `message_start` named (after a fallback before any output, or a sticky turn, the fallback model).
    started_by: Option<String>,
    /// The model a mid-stream `fallback` block handed over to.
    handed_to: Option<String>,
    /// The reply says a fallback model ran: a `fallback` block, or a
    /// `fallback_message` entry in `usage.iterations` (sticky turns carry no
    /// block, only the entry).
    fell_back: bool,
    /// Server-side searches as they happen: Some(query) when one starts, None when its results came.
    searches: Vec<Option<String>>,
}

#[derive(Debug)]
pub struct Finished {
    pub content: Vec<Value>,
    pub calls: Vec<ToolCall>,
    pub stop: Stop,
    pub usage: Usage,
    /// The model that produced the answer, as the stream says.
    pub model: Option<String>,
    /// The stream says the provider's fallback model answered.
    pub fell_back: bool,
}

fn append(block: &mut Value, field: &str, text: &str) {
    match block.get_mut(field) {
        Some(Value::String(s)) => s.push_str(text),
        _ => block[field] = json!(text),
    }
}

fn stream_error(data: &Value) -> String {
    let kind = data.pointer("/error/type").and_then(Value::as_str).unwrap_or("");
    let message = data.pointer("/error/message").and_then(Value::as_str).unwrap_or("");
    match kind {
        "overloaded_error" => "Anthropic is busy right now. Try again in a moment.".into(),
        "rate_limit_error" => "Anthropic is limiting requests for this key right now. Wait a minute, then try again.".into(),
        _ if message.is_empty() => "Anthropic stopped the reply partway. Try again.".into(),
        _ => format!("Anthropic stopped the reply partway ({}).", message.chars().take(200).collect::<String>()),
    }
}

impl Accumulator {
    fn read_usage(&mut self, u: &Value) {
        let fields = ["input_tokens", "cache_creation_input_tokens", "cache_read_input_tokens", "output_tokens"];
        for (slot, field) in self.tokens.iter_mut().zip(fields) {
            if let Some(n) = u.get(field).and_then(Value::as_u64) {
                *slot = n;
            }
        }
        // The served-by signal (claude-api reference, refusal fallbacks): a fallback model ran.
        if u.get("iterations").and_then(Value::as_array).is_some_and(|list| list.iter().any(|entry| kind(entry) == "fallback_message")) {
            self.fell_back = true;
        }
    }

    pub fn apply(&mut self, data: &Value) -> Result<Option<Signal>, String> {
        let index = || data.get("index").and_then(Value::as_u64).and_then(|i| usize::try_from(i).ok());
        match kind(data) {
            "message_start" => {
                if let Some(u) = data.pointer("/message/usage") {
                    self.read_usage(u);
                }
                self.started_by = data.pointer("/message/model").and_then(Value::as_str).map(str::to_string);
            }
            "content_block_start" => {
                let Some(i) = index() else { return Ok(None) };
                let block = data.get("content_block").cloned().unwrap_or(Value::Null);
                while self.blocks.len() <= i {
                    self.blocks.push(Value::Null);
                }
                if matches!(kind(&block), "tool_use" | "server_tool_use") {
                    self.partial.insert(i, String::new());
                }
                if kind(&block) == "web_search_tool_result" {
                    self.searches.push(None);
                }
                if kind(&block) == "fallback" {
                    self.fell_back = true;
                    if let Some(to) = block.pointer("/to/model").and_then(Value::as_str) {
                        self.handed_to = Some(to.to_string());
                    }
                }
                self.blocks[i] = block;
            }
            "content_block_delta" => {
                let (Some(i), Some(delta)) = (index(), data.get("delta")) else { return Ok(None) };
                let text = |field: &str| delta.get(field).and_then(Value::as_str).unwrap_or("");
                let Some(block) = self.blocks.get_mut(i) else { return Ok(None) };
                match kind(delta) {
                    "text_delta" => {
                        append(block, "text", text("text"));
                        return Ok(Some(Signal::Text(i, text("text").to_string())));
                    }
                    "thinking_delta" => append(block, "thinking", text("thinking")),
                    "signature_delta" => append(block, "signature", text("signature")),
                    "input_json_delta" => {
                        if let Some(p) = self.partial.get_mut(&i) {
                            p.push_str(text("partial_json"));
                        }
                    }
                    "citations_delta" => {
                        if let Some(citation) = delta.get("citation") {
                            match block.get_mut("citations") {
                                Some(Value::Array(list)) => list.push(citation.clone()),
                                _ => block["citations"] = json!([citation]),
                            }
                        }
                    }
                    _ => {}
                }
            }
            "content_block_stop" => {
                let Some(i) = index() else { return Ok(None) };
                if let (Some(raw), Some(block)) = (self.partial.remove(&i), self.blocks.get_mut(i)) {
                    // A block that came whole (no deltas) keeps the input it came with.
                    let parsed = if raw.trim().is_empty() { Ok(block.get("input").filter(|v| v.is_object()).cloned().unwrap_or_else(|| json!({}))) } else { serde_json::from_str::<Value>(&raw) };
                    match parsed {
                        Ok(input) if input.is_object() => block["input"] = input,
                        _ => {
                            let id = block.get("id").and_then(Value::as_str).unwrap_or("").to_string();
                            self.invalid.insert(id, raw);
                            block["input"] = json!({});
                        }
                    }
                }
                if let Some(block) = self.blocks.get(i)
                    && kind(block) == "server_tool_use"
                    && block.get("name").and_then(Value::as_str) == Some("web_search")
                {
                    self.searches.push(Some(block.pointer("/input/query").and_then(Value::as_str).unwrap_or("").to_string()));
                }
                return Ok(Some(Signal::BlockDone(i)));
            }
            "message_delta" => {
                if let Some(reason) = data.pointer("/delta/stop_reason").and_then(Value::as_str) {
                    self.stop_reason = Some(reason.to_string());
                }
                if let Some(category) = data.pointer("/delta/stop_details/category").and_then(Value::as_str) {
                    self.category = Some(category.to_string());
                }
                if let Some(u) = data.get("usage") {
                    self.read_usage(u);
                }
            }
            "message_stop" => self.done = true,
            "error" => return Err(stream_error(data)),
            // ping, and anything newer than this client.
            _ => {}
        }
        Ok(None)
    }

    /// The server-side searches since the last call: Some(query) as one starts, None as its results arrive.
    pub fn take_searches(&mut self) -> Vec<Option<String>> {
        std::mem::take(&mut self.searches)
    }

    pub fn finish(mut self) -> Result<Finished, String> {
        if !self.done && self.stop_reason.is_none() {
            return Err("The reply from Anthropic stopped before it finished. Try again.".into());
        }
        // A tool call whose block never closed was cut off: it is never used (Agent speed acts on whole calls only).
        for (i, raw) in std::mem::take(&mut self.partial) {
            if let Some(id) = self.blocks.get(i).and_then(|b| b.get("id")).and_then(Value::as_str) {
                self.invalid.insert(id.to_string(), raw);
            }
        }
        let content = echo_content(self.blocks.into_iter().filter(|b| !b.is_null()).collect());
        let calls = content
            .iter()
            .filter(|b| kind(b) == "tool_use")
            .map(|b| {
                let id = b.get("id").and_then(Value::as_str).unwrap_or("").to_string();
                let name = b.get("name").and_then(Value::as_str).unwrap_or("").to_string();
                let input = match self.invalid.get(&id) {
                    Some(raw) => Err(raw.clone()),
                    None => Ok(b.get("input").cloned().unwrap_or_else(|| json!({}))),
                };
                ToolCall { id, name, input }
            })
            .collect();
        let stop = match self.stop_reason.as_deref() {
            Some("tool_use") => Stop::ToolUse,
            Some("max_tokens") => Stop::MaxTokens,
            Some("model_context_window_exceeded") => Stop::ContextFull,
            Some("refusal") => Stop::Refusal(self.category),
            Some("pause_turn") => Stop::Pause,
            _ => Stop::EndTurn,
        };
        let [input, created, read, output] = self.tokens;
        let model = self.handed_to.or(self.started_by);
        let usage = Usage { input_tokens: input + created + read, output_tokens: output, cache_read_tokens: read, cache_write_tokens: created };
        Ok(Finished { content, calls, stop, usage, model, fell_back: self.fell_back })
    }
}

pub struct AnthropicConversation {
    http: reqwest::Client,
    key: String,
    url: String,
    model: String,
    system: String,
    tools: Vec<ToolSpec>,
    messages: Vec<Value>,
    /// Effort instead of the model's default (screen tasks reason harder than Code's edits).
    effort: Option<&'static str>,
    /// Batches of old results trimmed so far (`tidy`).
    trims: usize,
    /// An output limit for this turn instead of the streamed default (small for quick steps).
    limit: Option<u64>,
    /// Anthropic's own tools (web search), sent before the client tools.
    server_tools: Vec<Value>,
    /// Client tools a server tool stands in for, back in use if the organization turned the server tool off.
    replaced: Vec<ToolSpec>,
    /// Told of each server-side search: Some(query) as it starts, None as its results come.
    on_search: Option<SearchNotice>,
    /// Sources the answers cited (title, address), until taken.
    cited: Vec<(String, String)>,
}

/// Hears server-side searches as they happen.
pub type SearchNotice = std::sync::Arc<dyn Fn(Option<&str>) + Send + Sync>;

/// Anthropic's web search tool for a conversation whose turns may run on any of `models`:
/// the newest version where every one of them takes it, called directly (no dynamic filtering).
pub fn web_search_tool(models: &[&str]) -> Value {
    if models.iter().all(|m| caps(m).adaptive) {
        json!({ "type": "web_search_20260318", "name": "web_search", "max_uses": 5, "allowed_callers": ["direct"] })
    } else {
        json!({ "type": "web_search_20250305", "name": "web_search", "max_uses": 5 })
    }
}

/// Whether an error says the organization has web search turned off.
pub fn search_not_enabled(error: &str) -> bool {
    let lower = error.to_ascii_lowercase();
    lower.contains("web search") || lower.contains("web_search")
}

/// The web pages an answer cites (`web_search_result_location`), as (title, address).
pub fn citations(content: &[Value]) -> Vec<(String, String)> {
    content
        .iter()
        .filter(|b| kind(b) == "text")
        .flat_map(|b| b.get("citations").and_then(Value::as_array).cloned().unwrap_or_default())
        .filter(|c| kind(c) == "web_search_result_location")
        .filter_map(|c| {
            let url = c.get("url").and_then(Value::as_str)?.to_string();
            Some((c.get("title").and_then(Value::as_str).unwrap_or("").to_string(), url))
        })
        .collect()
}

impl AnthropicConversation {
    pub fn new(http: reqwest::Client, key: String, base_url: &str, model: &str, system: String, tools: Vec<ToolSpec>, prompt: &str) -> AnthropicConversation {
        AnthropicConversation {
            http,
            key,
            url: messages_url(base_url),
            model: model.to_string(),
            system,
            tools,
            messages: vec![json!({ "role": "user", "content": prompt })],
            effort: None,
            trims: 0,
            limit: None,
            server_tools: Vec::new(),
            replaced: Vec::new(),
            on_search: None,
            cited: Vec::new(),
        }
    }

    /// Uses Anthropic's own tools in place of client tools of the same name
    /// (web search). Set before the first turn, so the cached prefix holds.
    pub fn use_server_tools(&mut self, tools: Vec<Value>, on_search: Option<SearchNotice>) {
        let names: Vec<String> = tools.iter().filter_map(|t| t.get("name").and_then(Value::as_str).map(str::to_string)).collect();
        let (gone, kept): (Vec<ToolSpec>, Vec<ToolSpec>) = std::mem::take(&mut self.tools).into_iter().partition(|t| names.iter().any(|n| n == t.name));
        self.tools = kept;
        self.replaced.extend(gone);
        self.server_tools = tools;
        self.on_search = on_search;
    }

    /// The sources cited since the last call, as (title, address).
    pub fn take_citations(&mut self) -> Vec<(String, String)> {
        std::mem::take(&mut self.cited)
    }

    /// The organization turned a server tool off: the client tools it stood in for come back.
    fn drop_server_tools(&mut self) {
        self.server_tools.clear();
        self.tools.append(&mut self.replaced);
    }

    /// Uses this effort where the model takes one.
    pub fn with_effort(mut self, effort: &'static str) -> AnthropicConversation {
        self.effort = Some(effort);
        self
    }

    /// The next turns run on `model`, with `effort` and an output limit (Agent
    /// speed: quick steps on the fast model at low effort). The history goes
    /// back unchanged; thinking blocks another model cannot read are dropped
    /// by the API (`drop_block`).
    pub fn set_turn(&mut self, model: &str, effort: Option<&'static str>, limit: Option<u64>) {
        self.model = model.to_string();
        self.effort = effort;
        self.limit = limit;
    }

    /// Adds tool results whose content may hold pictures as well as text
    /// (`{"type":"tool_result","tool_use_id":..,"content":[{"type":"image",..},{"type":"text",..}]}`).
    pub fn add_result_blocks(&mut self, blocks: Vec<Value>) {
        self.messages.push(json!({ "role": "user", "content": blocks }));
    }

    fn headers(&self) -> Result<HeaderMap, String> {
        let mut headers = HeaderMap::new();
        headers.insert("x-api-key", net::secret_header(&self.key)?);
        headers.insert("anthropic-version", HeaderValue::from_static(API_VERSION));
        headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        if let Some(betas) = betas(&self.model) {
            headers.insert("anthropic-beta", HeaderValue::from_str(&betas).map_err(|_| "The request could not be built.".to_string())?);
        }
        Ok(headers)
    }

    /// The request body the next turn sends, for tests that compare providers.
    #[cfg(test)]
    pub fn body(&self) -> Value {
        self.request()
    }

    /// The next turn's request: the cached prefix, the history, and this turn's model, effort, and limit.
    fn request(&self) -> Value {
        let mut body = request_body(&self.model, &self.system, &self.tools, &self.messages);
        if let Some(effort) = self.effort
            && caps(&self.model).effort.is_some()
        {
            body["output_config"] = json!({ "effort": effort });
        }
        if let Some(limit) = self.limit {
            body["max_tokens"] = json!(limit);
        }
        // Server tools first: the last client tool keeps the tools breakpoint.
        if !self.server_tools.is_empty()
            && let Some(list) = body["tools"].as_array_mut()
        {
            for (i, tool) in self.server_tools.iter().enumerate() {
                list.insert(i, tool.clone());
            }
        }
        body
    }

    /// How many times old results were trimmed from the history; a reading
    /// sent before a trim is no longer there for the model.
    pub fn trims(&self) -> usize {
        self.trims
    }

    /// Trims old results in one batch, only when the history is large.
    pub fn tidy(&mut self) {
        if super::tokens::tidy(&mut self.messages) {
            self.trims += 1;
        }
    }

    async fn turn(&mut self, on_text: &TextSink<'_>) -> Result<ModelTurn, String> {
        self.tidy();
        let body = self.request();
        let started = std::time::Instant::now();
        let mut first_byte = None;
        let mut response = match net::post_json(&self.http, &self.url, self.headers()?, &body, "Anthropic", None).await {
            // The organization turned web search off: go on with the client-side search.
            Err(e) if !self.server_tools.is_empty() && search_not_enabled(&e) => {
                log::info!("anthropic: web search is off for this organization; Flow searches by itself");
                self.drop_server_tools();
                net::post_json(&self.http, &self.url, self.headers()?, &self.request(), "Anthropic", None).await?
            }
            other => other?,
        };
        let mut parser = SseParser::default();
        let mut acc = Accumulator::default();
        let mut text = Paragraphs::default();
        loop {
            let chunk =
                tokio::time::timeout(IDLE, response.chunk()).await.map_err(|_| "Anthropic stopped sending the reply. Try again.".to_string())?.map_err(|e| net::network_error("Anthropic", &e))?;
            let Some(bytes) = chunk else { break };
            first_byte.get_or_insert_with(|| started.elapsed());
            for event in parser.push(&bytes) {
                if event.data.trim().is_empty() {
                    continue;
                }
                let data: Value = serde_json::from_str(&event.data).map_err(|_| "Anthropic sent part of a reply that could not be read.".to_string())?;
                match acc.apply(&data)? {
                    Some(Signal::Text(i, t)) => text.push(i, &t, on_text),
                    Some(Signal::BlockDone(i)) => text.end(i, on_text),
                    None => {}
                }
                if let Some(notice) = &self.on_search {
                    for search in acc.take_searches() {
                        notice(search.as_deref());
                    }
                }
            }
        }
        text.flush(on_text);
        let finished = acc.finish()?;
        self.cited.extend(citations(&finished.content));
        if !finished.content.is_empty() {
            self.messages.push(json!({ "role": "assistant", "content": finished.content }));
        }
        // The model that answered this turn, and whether the reply says Anthropic's fallback ran.
        let timing = super::timing::TurnTiming { first_byte: first_byte.unwrap_or_else(|| started.elapsed()), total: started.elapsed(), paced: std::time::Duration::ZERO };
        Ok(ModelTurn { tool_calls: finished.calls, stop: finished.stop, usage: finished.usage, model: finished.model, fell_back: finished.fell_back, timing })
    }
}

impl Conversation for AnthropicConversation {
    fn next<'a>(&'a mut self, on_text: &'a TextSink<'a>) -> BoxFuture<'a, Result<ModelTurn, String>> {
        Box::pin(self.turn(on_text))
    }

    fn add_results(&mut self, results: Vec<ToolResult>) {
        self.messages.push(results_message(results));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::code::tools::specs;
    use std::sync::{Arc, Mutex};

    #[test]
    fn requests_follow_the_reference() {
        let messages = vec![json!({"role": "user", "content": "Goal: fix the tests"})];
        let body = request_body(DEFAULT_MODEL, "system text", &specs(), &messages);
        assert_eq!(body["model"], "claude-opus-5-5");
        assert_eq!(body["max_tokens"], 64000);
        assert_eq!(body["stream"], true);
        assert_eq!(body["system"], json!([{"type": "text", "text": "system text", "cache_control": {"type": "ephemeral"}}]));
        assert_eq!(body["thinking"], json!({"type": "adaptive", "block_binding": {"prefix_mismatch_behavior": "drop_block"}}));
        assert_eq!(body["output_config"], json!({"effort": "medium"}));
        assert_eq!(body["fallbacks"], "default");
        assert_eq!(body["cache_control"], json!({"type": "ephemeral"}));
        assert_eq!(body["messages"], json!(messages));
        for removed in ["temperature", "top_p", "top_k", "tool_choice"] {
            assert!(body.get(removed).is_none(), "{removed} must not be sent");
        }
        let tools = body["tools"].as_array().unwrap();
        assert_eq!(tools.len(), 7);
        assert!(tools.iter().all(|t| t["eager_input_streaming"] == true && t["input_schema"]["type"] == "object"));
        assert_eq!(tools[6]["cache_control"], json!({"type": "ephemeral"}), "the last tool carries the tools breakpoint");
        assert!(tools[..6].iter().all(|t| t.get("cache_control").is_none()));
        assert_eq!(betas(DEFAULT_MODEL).as_deref(), Some("server-side-fallback-2026-07-01,thinking-binding-controls-2026-08-01"));
        assert_eq!(messages_url("https://api.anthropic.com"), "https://api.anthropic.com/v1/messages");
        assert_eq!(messages_url("https://proxy.example.com/v1/"), "https://proxy.example.com/v1/messages");

        // An older model chosen later gets only what it accepts.
        let old = request_body("claude-haiku-4-5", "s", &specs(), &messages);
        assert!(old.get("thinking").is_none() && old.get("output_config").is_none() && old.get("fallbacks").is_none());
        assert_eq!(betas("claude-haiku-4-5"), None);
        assert_eq!(caps("claude-fable-5-2").effort, Some("high"));
        assert!(!caps("claude-opus-4-8").fallback && caps("claude-opus-4-8").adaptive);
    }

    #[test]
    fn tool_results_go_back_in_one_user_message() {
        let message = results_message(vec![
            ToolResult { id: "toolu_1".into(), content: "fn main() {}".into(), is_error: false },
            ToolResult { id: "toolu_2".into(), content: "Denied by the user.".into(), is_error: true },
        ]);
        assert_eq!(
            message,
            json!({"role": "user", "content": [
                {"type": "tool_result", "tool_use_id": "toolu_1", "content": "fn main() {}"},
                {"type": "tool_result", "tool_use_id": "toolu_2", "content": "Denied by the user.", "is_error": true}
            ]})
        );
    }

    fn run_stream(stream: &str) -> (Result<Finished, String>, Vec<String>) {
        let said: Arc<Mutex<Vec<String>>> = Arc::default();
        let sink_list = said.clone();
        let sink = move |t: &str| sink_list.lock().unwrap().push(t.to_string());
        let mut parser = SseParser::default();
        let mut acc = Accumulator::default();
        let mut text = Paragraphs::default();
        for event in parser.push(stream.as_bytes()) {
            let data: Value = serde_json::from_str(&event.data).unwrap();
            match acc.apply(&data) {
                Ok(Some(Signal::Text(i, t))) => text.push(i, &t, &sink),
                Ok(Some(Signal::BlockDone(i))) => text.end(i, &sink),
                Ok(None) => {}
                Err(e) => return (Err(e), said.lock().unwrap().clone()),
            }
        }
        text.flush(&sink);
        let said = said.lock().unwrap().clone();
        (acc.finish(), said)
    }

    fn sse(events: &[Value]) -> String {
        events.iter().map(|e| format!("event: {}\ndata: {}\n\n", e["type"].as_str().unwrap(), e)).collect()
    }

    #[test]
    fn server_web_search_blocks_go_back_whole_and_their_citations_are_kept() {
        let stream = sse(&[
            json!({"type": "message_start", "message": {"id": "msg_2", "model": "claude-opus-5-5", "usage": {"input_tokens": 10, "output_tokens": 1}}}),
            json!({"type": "content_block_start", "index": 0, "content_block": {"type": "server_tool_use", "id": "srvtoolu_1", "name": "web_search"}}),
            json!({"type": "content_block_delta", "index": 0, "delta": {"type": "input_json_delta", "partial_json": "{\"query\":\"weather paris\"}"}}),
            json!({"type": "content_block_stop", "index": 0}),
            json!({"type": "content_block_start", "index": 1, "content_block": {"type": "web_search_tool_result", "tool_use_id": "srvtoolu_1", "content": [{"type": "web_search_result", "url": "https://meteo.example/paris", "title": "Paris", "encrypted_content": "EQ==", "page_age": null}]}}),
            json!({"type": "content_block_stop", "index": 1}),
            json!({"type": "content_block_start", "index": 2, "content_block": {"type": "text", "text": ""}}),
            json!({"type": "content_block_delta", "index": 2, "delta": {"type": "text_delta", "text": "Sunny, 21 degrees."}}),
            json!({"type": "content_block_delta", "index": 2, "delta": {"type": "citations_delta", "citation": {"type": "web_search_result_location", "url": "https://meteo.example/paris", "title": "Paris", "encrypted_index": "Eo8=", "cited_text": "Sunny"}}}),
            json!({"type": "content_block_stop", "index": 2}),
            json!({"type": "message_delta", "delta": {"stop_reason": "end_turn"}, "usage": {"output_tokens": 20}}),
            json!({"type": "message_stop"}),
        ]);
        let mut parser = SseParser::default();
        let mut acc = Accumulator::default();
        let mut searches = Vec::new();
        for event in parser.push(stream.as_bytes()) {
            acc.apply(&serde_json::from_str(&event.data).unwrap()).unwrap();
            searches.extend(acc.take_searches());
        }
        assert_eq!(searches, vec![Some("weather paris".to_string()), None], "the search is heard as it starts and as its results come");
        let finished = acc.finish().unwrap();
        assert!(finished.calls.is_empty(), "a server tool is never run by Flow");
        assert_eq!(finished.content[0], json!({"type": "server_tool_use", "id": "srvtoolu_1", "name": "web_search", "input": {"query": "weather paris"}}));
        assert_eq!(finished.content[1]["content"][0]["encrypted_content"], "EQ==", "results go back unchanged");
        assert_eq!(citations(&finished.content), vec![("Paris".to_string(), "https://meteo.example/paris".to_string())]);
    }

    #[test]
    fn server_web_search_takes_the_client_tools_place_until_the_organization_says_no() {
        let mut c = AnthropicConversation::new(reqwest::Client::new(), "k".into(), "", DEFAULT_MODEL, "s".into(), specs(), "Goal");
        let client_names = |c: &AnthropicConversation| c.request()["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap().to_string()).collect::<Vec<_>>();
        let before = client_names(&c);
        let replaced = before[0].clone();
        c.use_server_tools(vec![json!({ "type": "web_search_20260318", "name": replaced, "max_uses": 5, "allowed_callers": ["direct"] })], None);
        let body = c.request();
        let tools = body["tools"].as_array().unwrap();
        assert_eq!(tools.len(), before.len(), "the server tool stands in for the client tool of its name");
        assert_eq!(tools[0]["type"], "web_search_20260318");
        assert!(tools[0].get("input_schema").is_none() && tools[0].get("eager_input_streaming").is_none());
        assert_eq!(tools.last().unwrap()["cache_control"], json!({"type": "ephemeral"}), "the last client tool keeps the breakpoint");
        assert_eq!(tools.iter().filter(|t| t["name"] == replaced.as_str()).count(), 1);
        c.drop_server_tools();
        assert_eq!(client_names(&c).len(), before.len(), "after a no, the client tool is back");
        assert!(c.request()["tools"].as_array().unwrap().iter().all(|t| t.get("type").is_none()));
        assert!(search_not_enabled("Anthropic did not accept the request (web search is not enabled for this organization)."));
        assert!(!search_not_enabled("Anthropic is busy right now. Try again in a moment."));
        assert_eq!(web_search_tool(&["claude-opus-5-5", "claude-haiku-5-5"])["type"], "web_search_20260318");
        assert_eq!(web_search_tool(&["claude-opus-5-5", "claude-haiku-4-5"])["type"], "web_search_20250305", "an older fast model takes only the basic tool");
        assert!(web_search_tool(&["claude-haiku-4-5"]).get("allowed_callers").is_none());
    }

    #[test]
    fn reads_a_streamed_turn_with_thinking_text_and_a_tool_call() {
        let stream = sse(&[
            json!({"type": "message_start", "message": {"id": "msg_1", "model": "claude-opus-5-5", "usage": {"input_tokens": 1200, "cache_creation_input_tokens": 300, "cache_read_input_tokens": 500, "output_tokens": 1}}}),
            json!({"type": "content_block_start", "index": 0, "content_block": {"type": "thinking", "thinking": "", "signature": ""}}),
            json!({"type": "content_block_delta", "index": 0, "delta": {"type": "signature_delta", "signature": "c2lnbmF0dXJl"}}),
            json!({"type": "content_block_stop", "index": 0}),
            json!({"type": "ping"}),
            json!({"type": "content_block_start", "index": 1, "content_block": {"type": "text", "text": ""}}),
            json!({"type": "content_block_delta", "index": 1, "delta": {"type": "text_delta", "text": "I will read "}}),
            json!({"type": "content_block_delta", "index": 1, "delta": {"type": "text_delta", "text": "the file."}}),
            json!({"type": "content_block_stop", "index": 1}),
            json!({"type": "content_block_start", "index": 2, "content_block": {"type": "tool_use", "id": "toolu_1", "name": "read_file", "input": {}}}),
            json!({"type": "content_block_delta", "index": 2, "delta": {"type": "input_json_delta", "partial_json": "{\"path\": \"src/"}}),
            json!({"type": "content_block_delta", "index": 2, "delta": {"type": "input_json_delta", "partial_json": "main.rs\"}"}}),
            json!({"type": "content_block_stop", "index": 2}),
            json!({"type": "message_delta", "delta": {"stop_reason": "tool_use", "stop_sequence": null}, "usage": {"output_tokens": 87}}),
            json!({"type": "message_stop"}),
        ]);
        let (finished, said) = run_stream(&stream);
        let finished = finished.unwrap();
        assert_eq!(said, vec!["I will read the file."]);
        assert_eq!(finished.stop, Stop::ToolUse);
        assert_eq!(finished.usage, Usage { input_tokens: 2000, output_tokens: 87, cache_read_tokens: 500, cache_write_tokens: 300 });
        assert_eq!(
            finished.content,
            vec![
                json!({"type": "thinking", "thinking": "", "signature": "c2lnbmF0dXJl"}),
                json!({"type": "text", "text": "I will read the file."}),
                json!({"type": "tool_use", "id": "toolu_1", "name": "read_file", "input": {"path": "src/main.rs"}}),
            ],
            "the thinking block goes back unchanged, signature included"
        );
        assert_eq!(finished.calls.len(), 1);
        assert_eq!((finished.calls[0].id.as_str(), finished.calls[0].name.as_str()), ("toolu_1", "read_file"));
        assert_eq!(finished.calls[0].input, Ok(json!({"path": "src/main.rs"})));
    }

    #[test]
    fn broken_tool_input_refusals_and_stream_errors() {
        let broken = sse(&[
            json!({"type": "message_start", "message": {"usage": {"input_tokens": 10, "output_tokens": 1}}}),
            json!({"type": "content_block_start", "index": 0, "content_block": {"type": "tool_use", "id": "toolu_9", "name": "write_file", "input": {}}}),
            json!({"type": "content_block_delta", "index": 0, "delta": {"type": "input_json_delta", "partial_json": "{\"path\": \"a.txt\", \"content\": \"unterminated"}}),
            json!({"type": "content_block_stop", "index": 0}),
            json!({"type": "message_delta", "delta": {"stop_reason": "max_tokens"}, "usage": {"output_tokens": 64000}}),
            json!({"type": "message_stop"}),
        ]);
        let finished = run_stream(&broken).0.unwrap();
        assert_eq!(finished.stop, Stop::MaxTokens);
        assert_eq!(finished.calls[0].input, Err("{\"path\": \"a.txt\", \"content\": \"unterminated".to_string()));
        assert_eq!(finished.content[0]["input"], json!({}), "the echoed block still carries an object");

        let refusal = sse(&[
            json!({"type": "message_start", "message": {"usage": {"input_tokens": 10, "output_tokens": 0}}}),
            json!({"type": "message_delta", "delta": {"stop_reason": "refusal", "stop_details": {"type": "refusal", "category": "cyber"}}, "usage": {"output_tokens": 0}}),
            json!({"type": "message_stop"}),
        ]);
        let finished = run_stream(&refusal).0.unwrap();
        assert_eq!(finished.stop, Stop::Refusal(Some("cyber".into())));
        assert!(finished.content.is_empty());

        let overloaded = sse(&[json!({"type": "message_start", "message": {"usage": {}}}), json!({"type": "error", "error": {"type": "overloaded_error", "message": "Overloaded"}})]);
        assert!(run_stream(&overloaded).0.unwrap_err().contains("busy"));
        let cut = sse(&[json!({"type": "message_start", "message": {"usage": {}}})]);
        assert!(run_stream(&cut).0.unwrap_err().contains("stopped before it finished"));
    }

    /// Idea 5, item 7: when Anthropic's own fallback answers, the model that
    /// answered is known, so Flow can name it truthfully.
    #[test]
    fn declined_then_answered_by_the_fallback_model_is_named() {
        // A decline before any output: message_start already names the fallback model.
        let before = sse(&[
            json!({"type": "message_start", "message": {"model": "claude-opus-5", "usage": {"input_tokens": 10, "output_tokens": 1}}}),
            json!({"type": "content_block_start", "index": 0, "content_block": {"type": "fallback", "from": {"model": "claude-opus-5-5"}, "to": {"model": "claude-opus-5"}}}),
            json!({"type": "content_block_stop", "index": 0}),
            json!({"type": "content_block_start", "index": 1, "content_block": {"type": "text", "text": ""}}),
            json!({"type": "content_block_delta", "index": 1, "delta": {"type": "text_delta", "text": "Done."}}),
            json!({"type": "content_block_stop", "index": 1}),
            json!({"type": "message_delta", "delta": {"stop_reason": "end_turn"}, "usage": {"output_tokens": 5}}),
            json!({"type": "message_stop"}),
        ]);
        let finished = run_stream(&before).0.unwrap();
        assert_eq!((finished.model.as_deref(), finished.fell_back), (Some("claude-opus-5"), true));
        // Mid-stream: the fallback block names the model that took over.
        let mid = sse(&[
            json!({"type": "message_start", "message": {"model": "claude-opus-5-5", "usage": {"input_tokens": 10, "output_tokens": 1}}}),
            json!({"type": "content_block_start", "index": 0, "content_block": {"type": "fallback", "from": {"model": "claude-opus-5-5"}, "to": {"model": "claude-opus-4-8"}}}),
            json!({"type": "content_block_stop", "index": 0}),
            json!({"type": "message_delta", "delta": {"stop_reason": "end_turn"}, "usage": {"output_tokens": 5}}),
            json!({"type": "message_stop"}),
        ]);
        let finished = run_stream(&mid).0.unwrap();
        assert_eq!((finished.model.as_deref(), finished.fell_back), (Some("claude-opus-4-8"), true));
        // A sticky turn: no block, only a fallback_message entry in usage.iterations.
        let sticky = sse(&[
            json!({"type": "message_start", "message": {"model": "claude-opus-5", "usage": {"input_tokens": 10, "output_tokens": 1}}}),
            json!({"type": "message_delta", "delta": {"stop_reason": "end_turn"}, "usage": {"output_tokens": 5, "iterations": [{"type": "fallback_message", "model": "claude-opus-5", "input_tokens": 10, "output_tokens": 5}]}}),
            json!({"type": "message_stop"}),
        ]);
        let finished = run_stream(&sticky).0.unwrap();
        assert_eq!((finished.model.as_deref(), finished.fell_back), (Some("claude-opus-5"), true));
        // An alias answered under its full id, with no fallback in the reply: not a fallback.
        let alias = sse(&[
            json!({"type": "message_start", "message": {"model": "claude-sonnet-4-5-20250929", "usage": {"input_tokens": 10, "output_tokens": 1}}}),
            json!({"type": "message_delta", "delta": {"stop_reason": "end_turn"}, "usage": {"output_tokens": 5, "iterations": [{"type": "message", "input_tokens": 10, "output_tokens": 5}]}}),
            json!({"type": "message_stop"}),
        ]);
        let finished = run_stream(&alias).0.unwrap();
        assert_eq!((finished.model.as_deref(), finished.fell_back), (Some("claude-sonnet-4-5-20250929"), false));
    }

    /// Agent speed, 3c: a tool call whose block never closed (the reply was
    /// cut) is never used, even when what arrived of it parses.
    #[test]
    fn speed_streaming_a_cut_call_is_never_used() {
        let cut = sse(&[
            json!({"type": "message_start", "message": {"model": "claude-haiku-5-5", "usage": {"input_tokens": 10, "output_tokens": 1}}}),
            json!({"type": "content_block_start", "index": 0, "content_block": {"type": "tool_use", "id": "toolu_1", "name": "click", "input": {}}}),
            json!({"type": "content_block_delta", "index": 0, "delta": {"type": "input_json_delta", "partial_json": "{\"id\": \"e3-1\"}"}}),
            json!({"type": "message_delta", "delta": {"stop_reason": "max_tokens"}, "usage": {"output_tokens": 8192}}),
            json!({"type": "message_stop"}),
        ]);
        let finished = run_stream(&cut).0.unwrap();
        assert_eq!(finished.stop, Stop::MaxTokens);
        assert!(finished.calls[0].input.is_err(), "a call that never closed is not whole: {:?}", finished.calls[0].input);
    }

    #[test]
    fn after_a_fallback_only_text_is_echoed_before_the_boundary() {
        let blocks = vec![
            json!({"type": "thinking", "thinking": "", "signature": "a"}),
            json!({"type": "text", "text": "Partial answer"}),
            json!({"type": "tool_use", "id": "toolu_x", "name": "read_file", "input": {}}),
            json!({"type": "fallback", "from": {"model": "claude-opus-5-5"}, "to": {"model": "claude-opus-5"}}),
            json!({"type": "thinking", "thinking": "", "signature": "b"}),
            json!({"type": "text", "text": ""}),
            json!({"type": "tool_use", "id": "toolu_y", "name": "list_dir", "input": {}}),
        ];
        let echoed = echo_content(blocks);
        let kinds: Vec<&str> = echoed.iter().map(kind).collect();
        assert_eq!(kinds, ["text", "fallback", "thinking", "tool_use"]);
        assert_eq!(echoed[3]["id"], "toolu_y", "only calls after the boundary run");
    }
}
