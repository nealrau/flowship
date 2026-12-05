//! The models a provider offers, read from its own list so FlowShip never
//! guesses a model name: Anthropic's `/v1/models`, and `GET {base}/models`
//! on every OpenAI-compatible service. The key goes
//! only to the provider it belongs to.

use super::net;
use flowship_core::model_pick::ModelInfo;
use reqwest::header::{ACCEPT, AUTHORIZATION, HeaderMap, HeaderValue};
use serde_json::Value;
use std::time::Duration;

const LIST_TIMEOUT: Duration = Duration::from_secs(15);
/// More than any picker needs; OpenRouter lists a few hundred.
const MAX_MODELS: usize = 1000;
/// Models that cannot hold a conversation: embeddings, speech, images, moderation.
const NOT_CHAT: &[&str] = &["embed", "whisper", "tts", "dall-e", "moderation", "transcri", "rerank", "imagen", "veo-", "speech", "audio"];

/// Where the list lives for this provider.
pub fn list_url(provider: &str, base_url: &str) -> String {
    let base = base_url.trim().trim_end_matches('/');
    match provider {
        "anthropic" => format!("{base}/v1/models?limit=1000"),
        _ => format!("{base}/models"),
    }
}

/// Model ids from a list answer: `{"data": [...]}`, a bare array, or `{"models": [...]}`.
/// Gemini's ids lose their "models/" prefix, conversation models only, sorted,
/// and OpenRouter's free models first.
pub fn parse(provider: &str, v: &Value) -> Vec<String> {
    let items = v.get("data").and_then(Value::as_array).or_else(|| v.as_array()).or_else(|| v.get("models").and_then(Value::as_array));
    let mut ids: Vec<String> = items
        .into_iter()
        .flatten()
        .filter_map(|m| m.get("id").or_else(|| m.get("name")).and_then(Value::as_str))
        .map(|id| id.trim().strip_prefix("models/").unwrap_or(id.trim()).to_string())
        .filter(|id| !id.is_empty() && !NOT_CHAT.iter().any(|w| id.to_ascii_lowercase().contains(w)))
        .collect();
    ids.sort();
    ids.dedup();
    if provider == "openrouter" {
        ids.sort_by_key(|id| !id.ends_with(":free"));
    }
    ids.truncate(MAX_MODELS);
    ids
}

fn headers(provider: &str, key: &str) -> Result<HeaderMap, String> {
    let mut headers = HeaderMap::new();
    headers.insert(ACCEPT, HeaderValue::from_static("application/json"));
    if provider == "anthropic" {
        headers.insert("x-api-key", net::secret_header(key)?);
        // The current version, so each model comes with its capabilities.
        headers.insert("anthropic-version", HeaderValue::from_static(super::anthropic::API_VERSION));
    } else {
        headers.insert(AUTHORIZATION, net::secret_header(&format!("Bearer {key}"))?);
    }
    Ok(headers)
}

/// "2026-10-01T00:00:00Z" as 20261001, so release dates sort.
fn date_number(text: &str) -> Option<u64> {
    let digits: String = text.chars().take(10).filter(char::is_ascii_digit).collect();
    (digits.len() == 8).then(|| digits.parse().ok()).flatten()
}

/// What a list says about each model, for `flowship_core::model_pick`:
/// OpenRouter's `supported_parameters` and `architecture.input_modalities`,
/// Anthropic's `capabilities.image_input`, Mistral's `capabilities`, and the
/// release time and context size most lists give.
pub fn infos(v: &Value) -> Vec<ModelInfo> {
    let items = v.get("data").and_then(Value::as_array).or_else(|| v.as_array()).or_else(|| v.get("models").and_then(Value::as_array));
    let mut out: Vec<ModelInfo> = Vec::new();
    for m in items.into_iter().flatten() {
        let Some(id) = m.get("id").or_else(|| m.get("name")).and_then(Value::as_str).map(str::trim) else { continue };
        let id = id.strip_prefix("models/").unwrap_or(id).to_string();
        if id.is_empty() || out.iter().any(|o| o.id == id) {
            continue;
        }
        let tools = m.get("supported_parameters").and_then(Value::as_array).map(|p| p.iter().any(|x| x == "tools")).or_else(|| m.pointer("/capabilities/function_calling").and_then(Value::as_bool));
        let vision = m
            .pointer("/architecture/input_modalities")
            .and_then(Value::as_array)
            .map(|p| p.iter().any(|x| x == "image"))
            .or_else(|| m.pointer("/capabilities/image_input/supported").and_then(Value::as_bool))
            .or_else(|| m.pointer("/capabilities/vision").and_then(Value::as_bool));
        let chat = m.pointer("/capabilities/completion_chat").and_then(Value::as_bool);
        let context = ["context_length", "context_window", "max_input_tokens", "max_context_length"].iter().find_map(|k| m.get(*k).and_then(Value::as_u64));
        let created = m.get("created").and_then(Value::as_u64).or_else(|| m.get("created_at").and_then(Value::as_str).and_then(date_number));
        // OpenRouter gives dollars per token as strings.
        let per_token = |p: &str| m.pointer(p).and_then(Value::as_str).and_then(|s| s.parse::<f64>().ok());
        let zero = |p: &str| per_token(p).is_some_and(|n| n == 0.0);
        let free = id.ends_with(":free") || (zero("/pricing/prompt") && zero("/pricing/completion"));
        // Thousandths of a dollar for a million tokens in and a million out.
        let price = match (per_token("/pricing/prompt"), per_token("/pricing/completion")) {
            (Some(a), Some(b)) if a >= 0.0 && b >= 0.0 => Some(((a + b) * 1_000_000_000.0).round() as u64),
            _ => None,
        };
        let reasoning = m.get("supported_parameters").and_then(Value::as_array).map(|p| p.iter().any(|x| x == "reasoning" || x == "reasoning_effort"));
        out.push(ModelInfo { id, tools, vision, chat, context, created, free, price, reasoning });
    }
    out.truncate(MAX_MODELS);
    out
}

async fn fetch(http: &reqwest::Client, provider: &str, base_url: &str, key: &str, name: &str) -> Result<Value, String> {
    net::check_base_url(base_url)?;
    let url = list_url(provider, base_url);
    let response = http.get(&url).headers(headers(provider, key)?).timeout(LIST_TIMEOUT).send().await.map_err(|e| net::network_error(name, &e))?;
    let status = response.status().as_u16();
    let body = response.text().await.unwrap_or_default();
    if !(200..300).contains(&status) {
        // The Premium service's answers become a plain line from the status and code only, never its words.
        return Err(if provider == super::PREMIUM { super::premium::error_line(status, &body) } else { net::http_error(name, status, &body) });
    }
    serde_json::from_str(&body).map_err(|_| format!("{name} sent a model list that could not be read."))
}

/// Asks the provider for its models with this key.
pub async fn list(http: &reqwest::Client, provider: &str, base_url: &str, key: &str, name: &str) -> Result<Vec<String>, String> {
    let models = parse(provider, &fetch(http, provider, base_url, key, name).await?);
    if models.is_empty() {
        return Err(format!("{name} listed no models for this key. Type the model's name instead."));
    }
    Ok(models)
}

/// Whether this key can use paid models, where the provider says so:
/// OpenRouter's `/key` reports `is_free_tier` (no credits bought). `None` when unknown.
pub async fn paid_ok(http: &reqwest::Client, provider: &str, base_url: &str, key: &str) -> Option<bool> {
    if provider != "openrouter" {
        return None;
    }
    let url = format!("{}/key", base_url.trim().trim_end_matches('/'));
    let response = http.get(&url).headers(headers(provider, key).ok()?).timeout(LIST_TIMEOUT).send().await.ok()?;
    if !response.status().is_success() {
        return None;
    }
    let v: Value = response.json().await.ok()?;
    read_free_tier(&v)
}

/// `{"data": {"is_free_tier": true}}` means the key cannot use paid models.
pub fn read_free_tier(v: &Value) -> Option<bool> {
    v.pointer("/data/is_free_tier").and_then(Value::as_bool).map(|free| !free)
}

/// The provider's models with what its list says about each, for Flow's choice.
pub async fn list_infos(http: &reqwest::Client, provider: &str, base_url: &str, key: &str, name: &str) -> Result<Vec<ModelInfo>, String> {
    Ok(infos(&fetch(http, provider, base_url, key, name).await?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_every_list_shape() {
        let openai = json!({ "object": "list", "data": [{ "id": "gpt-4.1" }, { "id": "text-embedding-3-small" }, { "id": "whisper-1" }, { "id": "gpt-4.1" }] });
        assert_eq!(parse("openai", &openai), vec!["gpt-4.1"]);
        let gemini = json!({ "data": [{ "id": "models/gemini-2.5-flash" }, { "id": "models/text-embedding-004" }] });
        assert_eq!(parse("google", &gemini), vec!["gemini-2.5-flash"]);
        let bare = json!([{ "id": "openai/gpt-4.1" }, { "name": "meta/llama-4-scout" }]);
        assert_eq!(parse("nvidia", &bare), vec!["meta/llama-4-scout", "openai/gpt-4.1"]);
        let router = json!({ "data": [{ "id": "a/paid" }, { "id": "z/free-one:free" }, { "id": "b/also:free" }] });
        assert_eq!(parse("openrouter", &router), vec!["b/also:free", "z/free-one:free", "a/paid"]);
        assert!(parse("groq", &json!({ "error": "nope" })).is_empty());
    }

    /// Recorded list shapes read into what Flow's choice needs, then chosen from.
    #[test]
    fn save_key_picks_model_from_recorded_lists() {
        use flowship_core::model_pick::pick;
        let anthropic = json!({ "data": [
            { "type": "model", "id": "claude-opus-5-5", "display_name": "Claude Opus 5.5", "created_at": "2026-10-01T00:00:00Z", "max_input_tokens": 1000000, "max_tokens": 128000, "capabilities": { "image_input": { "supported": true } } },
            { "type": "model", "id": "claude-haiku-5-5", "display_name": "Claude Haiku 5.5", "created_at": "2026-09-01T00:00:00Z", "max_input_tokens": 1000000, "capabilities": { "image_input": { "supported": true } } }
        ], "has_more": false });
        let list = infos(&anthropic);
        assert_eq!((list[0].vision, list[0].created, list[0].context), (Some(true), Some(20261001), Some(1_000_000)));
        assert_eq!(pick("anthropic", "Anthropic", &list, None).unwrap().model, "claude-opus-5-5");

        let openrouter = json!({ "data": [
            { "id": "z-ai/glm-5:free", "created": 1780000000, "context_length": 131072, "architecture": { "input_modalities": ["text"] }, "pricing": { "prompt": "0", "completion": "0" }, "supported_parameters": ["tools", "tool_choice"] },
            { "id": "nvidia/nemotron-3.5-super-vl:free", "created": 1780000000, "context_length": 131072, "architecture": { "input_modalities": ["text", "image"] }, "pricing": { "prompt": "0", "completion": "0" }, "supported_parameters": ["tools", "max_tokens"] },
            { "id": "deepseek/deepseek-r2:free", "created": 1790000000, "architecture": { "input_modalities": ["text"] }, "pricing": { "prompt": "0", "completion": "0" }, "supported_parameters": ["max_tokens"] },
            { "id": "openai/gpt-6.2-sol", "created": 1790000000, "architecture": { "input_modalities": ["text", "image", "file"] }, "pricing": { "prompt": "0.000002", "completion": "0.00001" }, "supported_parameters": ["tools"] }
        ] });
        let list = infos(&openrouter);
        assert_eq!((list[1].tools, list[1].vision, list[1].free), (Some(true), Some(true), true));
        assert_eq!((list[2].tools, list[3].free), (Some(false), false));
        assert_eq!(pick("openrouter", "OpenRouter", &list, None).unwrap().model, "openai/gpt-6.2-sol", "a key that can pay gets a paid model");
        assert_eq!(pick("openrouter", "OpenRouter", &list, read_free_tier(&json!({ "data": { "is_free_tier": true } }))).unwrap().model, "nvidia/nemotron-3.5-super-vl:free");
        assert_eq!(list[3].price, Some(12_000));
        assert_eq!(read_free_tier(&json!({ "data": { "is_free_tier": false } })), Some(true));

        let mistral = json!({ "object": "list", "data": [
            { "id": "mistral-medium-latest", "capabilities": { "completion_chat": true, "function_calling": true, "vision": true }, "max_context_length": 131072 },
            { "id": "mistral-ocr-latest", "capabilities": { "completion_chat": false, "function_calling": false, "vision": true } },
            { "id": "codestral-latest", "capabilities": { "completion_chat": true, "function_calling": true, "vision": false } }
        ] });
        assert_eq!(pick("mistral", "Mistral", &infos(&mistral), None).unwrap().model, "mistral-medium-latest");

        let gemini = json!({ "object": "list", "data": [{ "id": "models/gemini-3.8-flash", "object": "model", "owned_by": "google" }, { "id": "models/gemini-embedding-001", "object": "model" }] });
        assert_eq!(pick("google", "Google Gemini", &infos(&gemini), None).unwrap().model, "gemini-3.8-flash");
    }

    #[test]
    fn lists_live_where_each_provider_keeps_them() {
        assert_eq!(list_url("anthropic", "https://api.anthropic.com"), "https://api.anthropic.com/v1/models?limit=1000");
        assert_eq!(list_url("groq", "https://api.groq.com/openai/v1/"), "https://api.groq.com/openai/v1/models");
        assert_eq!(list_url("custom", "http://localhost:11434/v1"), "http://localhost:11434/v1/models");
    }

    #[test]
    fn keys_travel_only_as_sensitive_headers() {
        let h = headers("anthropic", "sk-ant-api03-SECRET").unwrap();
        assert!(h.get("x-api-key").unwrap().is_sensitive());
        let h = headers("groq", "gsk_SECRET").unwrap();
        assert!(h.get(AUTHORIZATION).unwrap().is_sensitive());
        assert!(!format!("{h:?}").contains("SECRET"));
    }
}
