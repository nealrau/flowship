//! The models a provider offers, read from its own list so FlowShip never
//! guesses a model name: Anthropic's `/v1/models`, and `GET {base}/models`
//! on every OpenAI-compatible service. The key goes
//! only to the provider it belongs to.

use super::net;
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
        headers.insert("anthropic-version", HeaderValue::from_static("2023-06-01"));
    } else {
        headers.insert(AUTHORIZATION, net::secret_header(&format!("Bearer {key}"))?);
    }
    Ok(headers)
}

/// Asks the provider for its models with this key.
pub async fn list(http: &reqwest::Client, provider: &str, base_url: &str, key: &str, name: &str) -> Result<Vec<String>, String> {
    net::check_base_url(base_url)?;
    let url = list_url(provider, base_url);
    let response = http.get(&url).headers(headers(provider, key)?).timeout(LIST_TIMEOUT).send().await.map_err(|e| net::network_error(name, &e))?;
    let status = response.status().as_u16();
    let body = response.text().await.unwrap_or_default();
    if !(200..300).contains(&status) {
        return Err(net::http_error(name, status, &body));
    }
    let value: Value = serde_json::from_str(&body).map_err(|_| format!("{name} sent a model list that could not be read."))?;
    let models = parse(provider, &value);
    if models.is_empty() {
        return Err(format!("{name} listed no models for this key. Type the model's name instead."));
    }
    Ok(models)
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
