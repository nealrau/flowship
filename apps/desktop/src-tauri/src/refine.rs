//! Prompt Mode refinement in the cloud (Settings, Prompt Mode refinement: Cloud; the default when a provider key
//! or Premium is set up). One dictation's words, cleaned by FlowShip's rules, go to the provider of the person's
//! key (or Premium), which shapes them into a prompt by `flowship_core::prompt::refine_system`: the same rules,
//! layout and worked examples the on-device layout follows. Nothing else is sent: no screen, no field text, no
//! names from the Mac, no history. The answer is checked like every model's (`flowship_core::faithful`) and goes
//! through the output gate; when it is late (about 2.5 s after the stop), unreachable, or refused, the rules'
//! prompt is used at once. Disclosed in the data map (disclosure.rs) and docs/privacy.md.
//!
//! The provider's fast model runs it when Flow chose a pair for the key (Claude Haiku next to Opus, the provider's
//! fast line elsewhere), with low effort and no thinking: the work is short and the person is waiting.

use crate::code::{self, Choice, anthropic, net};
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE, HeaderMap, HeaderValue};
use serde_json::{Value, json};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

/// How long a resolved provider, model and key are reused before the keychain and Premium list are read again.
const KEEP: Duration = Duration::from_secs(600);
/// The most room an answer gets, in tokens.
const ROOM_MAX: u64 = 4_096;

/// The provider, model and key for Prompt Mode, resolved ahead of the dictation's end.
#[derive(Clone)]
struct Ready {
    at: Instant,
    choice: Choice,
    key: String,
    model: String,
    effort: Option<&'static str>,
}

static READY: Mutex<Option<Ready>> = Mutex::new(None);

fn ready_slot() -> std::sync::MutexGuard<'static, Option<Ready>> {
    READY.lock().unwrap_or_else(|p| p.into_inner())
}

/// True when a provider key is saved or Premium is active: what `PromptRefinement::Auto` turns into Cloud.
pub fn provider_ready(app: &AppHandle) -> bool {
    let Some(state) = app.try_state::<crate::state::AppState>() else { return false };
    !state.db.keys_list().unwrap_or_default().is_empty() || crate::account::premium_access(app).is_some()
}

/// Forgets the resolved provider, after a key or Premium changed or a request failed.
pub fn forget() {
    ready_slot().take();
}

/// Resolves the provider, model and key, from the cache while it is fresh.
async fn resolve(app: &AppHandle) -> Result<Ready, String> {
    if let Some(r) = ready_slot().as_ref().filter(|r| r.at.elapsed() < KEEP) {
        return Ok(r.clone());
    }
    let state = app.state::<crate::state::AppState>();
    let keys = state.db.keys_list().unwrap_or_default();
    let premium = crate::account::premium_access(app);
    let choice = code::choose_for_flow(&keys, premium.as_ref())?;
    let (choice, key) = code::picks::credentials(app, choice).await?;
    let (model, effort) = match &choice.fast {
        Some(fast) => (fast.clone(), choice.fast_effort),
        None => (choice.model.clone(), choice.effort),
    };
    let ready = Ready { at: Instant::now(), choice, key, model, effort };
    *ready_slot() = Some(ready.clone());
    Ok(ready)
}

/// While the person is still speaking into an AI chat app: the provider, model and key are resolved, and the
/// connection to the provider is opened, so the request at the stop goes out at once. Sends nothing of theirs.
pub fn prepare(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let Ok(ready) = resolve(&app).await else { return };
        let Ok(http) = app.state::<code::CodeState>().http() else { return };
        if net::check_base_url(&ready.choice.base_url).is_ok() {
            let _ = http.head(ready.choice.base_url.trim_end_matches('/')).timeout(Duration::from_secs(3)).send().await;
        }
    });
}

/// The room for the answer: about twice the request's tokens (a prompt is a little longer than what was said, with
/// its labels), and some spare, up to `ROOM_MAX`.
pub fn room(text: &str) -> u64 {
    (text.chars().count() as u64 / 2 + 256).min(ROOM_MAX)
}

/// The Messages request for Anthropic.
pub fn anthropic_body(model: &str, system: &str, request: &str, room: u64) -> Value {
    let mut body = json!({
        "model": model,
        "max_tokens": room,
        // The same for every request of this kind and agent, so the provider's cache holds it.
        "system": [{ "type": "text", "text": system, "cache_control": { "type": "ephemeral" } }],
        "messages": [{ "role": "user", "content": request }],
    });
    // No thinking is asked for; where the model takes an effort, the lowest keeps the answer quick.
    if anthropic::caps(model).effort.is_some() {
        body["output_config"] = json!({ "effort": "low" });
    }
    body
}

/// The Chat Completions request for every other provider and Premium.
pub fn openai_body(provider: &str, model: &str, system: &str, request: &str, room: u64, effort: Option<&str>) -> Value {
    let mut body = json!({
        "model": model,
        "messages": [code::openai::system_message(provider, model, system), { "role": "user", "content": request }],
        "stream": false,
    });
    body[if provider == "openai" { "max_completion_tokens" } else { "max_tokens" }] = json!(room);
    if effort.is_some() {
        body["reasoning_effort"] = json!("low");
    }
    body
}

/// The prompt in a Messages response.
pub fn read_anthropic(response: &Value) -> Result<String, String> {
    match response["stop_reason"].as_str() {
        Some("refusal") => return Err("the provider declined".into()),
        Some("max_tokens") => return Err("the answer was cut off".into()),
        _ => {}
    }
    let text: String = response["content"].as_array().into_iter().flatten().filter(|b| b["type"] == "text").filter_map(|b| b["text"].as_str()).collect();
    if text.trim().is_empty() { Err("the provider sent no text".into()) } else { Ok(text) }
}

/// The prompt in a Chat Completions response.
pub fn read_openai(response: &Value) -> Result<String, String> {
    let choice = &response["choices"][0];
    if choice["finish_reason"] == "length" {
        return Err("the answer was cut off".into());
    }
    if choice["message"]["refusal"].as_str().is_some_and(|r| !r.is_empty()) {
        return Err("the provider declined".into());
    }
    choice["message"]["content"].as_str().map(str::to_string).filter(|t| !t.trim().is_empty()).ok_or_else(|| "the provider sent no text".into())
}

/// Shapes one dictation's cleaned words into a prompt for `agent` on the person's cloud provider, within `budget`.
/// Returns the model's text as it came (the caller checks it and passes it through the output gate), and the
/// provider's name and model for the log.
pub async fn shape(app: &AppHandle, text: &str, kind: flowship_core::prompt::PromptKind, agent: flowship_core::Agent, budget: Duration) -> Result<(String, String), String> {
    let started = Instant::now();
    let call = async {
        let ready = resolve(app).await?;
        let http = app.state::<code::CodeState>().http()?;
        let system = flowship_core::prompt::refine_system(kind, agent);
        let request = flowship_core::prompt::refine_request(text);
        let room = room(text);
        let left = budget.saturating_sub(started.elapsed());
        let mut headers = HeaderMap::new();
        headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        let label = format!("{} {}", ready.choice.name, ready.model);
        if ready.choice.provider == "anthropic" {
            headers.insert("x-api-key", net::secret_header(&ready.key)?);
            headers.insert("anthropic-version", HeaderValue::from_static(anthropic::API_VERSION));
            let body = anthropic_body(&ready.model, &system, &request, room);
            let response = net::post_json(&http, &anthropic::messages_url(&ready.choice.base_url), headers, &body, &ready.choice.name, Some(left)).await?;
            let value: Value = response.json().await.map_err(|_| format!("{} sent a reply that could not be read", ready.choice.name))?;
            return read_anthropic(&value).map(|t| (t, label));
        }
        headers.insert(AUTHORIZATION, net::secret_header(&format!("Bearer {}", ready.key))?);
        let body = openai_body(&ready.choice.provider, &ready.model, &system, &request, room, ready.effort);
        let response = net::post_json(&http, &code::openai::chat_url(&ready.choice.base_url), headers, &body, &ready.choice.name, Some(left)).await?;
        let value: Value = response.json().await.map_err(|_| format!("{} sent a reply that could not be read", ready.choice.name))?;
        read_openai(&value).map(|t| (t, label))
    };
    match tokio::time::timeout(budget, call).await {
        Ok(Ok(answer)) => Ok(answer),
        Ok(Err(e)) => {
            // A key that changed or stopped working is read again next time.
            forget();
            Err(e)
        }
        Err(_) => Err(format!("the cloud model did not answer in {} ms", budget.as_millis())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flowship_core::Agent;
    use flowship_core::prompt::PromptKind;

    #[test]
    fn only_the_dictation_and_the_shaping_rules_are_sent() {
        let said = "The settings page does not save the language. Can you fix it. Don't touch onboarding.";
        let system = flowship_core::prompt::refine_system(PromptKind::Code, Agent::Codex);
        let request = flowship_core::prompt::refine_request(said);
        let anthropic = anthropic_body("claude-haiku-5-5", &system, &request, room(said));
        assert_eq!(anthropic["messages"], json!([{ "role": "user", "content": format!("<transcript>{said}</transcript>") }]));
        assert_eq!(anthropic["output_config"]["effort"], "low", "quick: the lowest effort");
        assert!(anthropic.get("thinking").is_none(), "no thinking is asked for");
        let openai = openai_body("openai", "gpt-5-mini", &system, &request, room(said), Some("low"));
        assert_eq!(openai["messages"][1]["content"], request);
        assert_eq!(openai["reasoning_effort"], "low");
        assert_eq!(openai["stream"], false);
        // The only things in the request: the model, the rules, the words, the room.
        let keys: Vec<&str> = anthropic.as_object().unwrap().keys().map(String::as_str).collect();
        assert_eq!(keys, ["max_tokens", "messages", "model", "output_config", "system"]);
    }

    #[test]
    fn the_room_grows_with_the_dictation() {
        assert_eq!(room("short"), 258);
        let long = "word ".repeat(600);
        assert_eq!(room(&long), 3_000 / 2 + 256);
        assert_eq!(room(&"word ".repeat(10_000)), ROOM_MAX);
    }

    #[test]
    fn replies_are_read_and_cut_or_refused_answers_are_not_used() {
        let ok = json!({ "stop_reason": "end_turn", "content": [{ "type": "text", "text": "Goal: Fix it." }] });
        assert_eq!(read_anthropic(&ok).unwrap(), "Goal: Fix it.");
        assert!(read_anthropic(&json!({ "stop_reason": "max_tokens", "content": [{ "type": "text", "text": "Goal:" }] })).is_err());
        assert!(read_anthropic(&json!({ "stop_reason": "refusal", "content": [] })).is_err());
        assert_eq!(read_openai(&json!({ "choices": [{ "finish_reason": "stop", "message": { "content": "Goal: Fix it." } }] })).unwrap(), "Goal: Fix it.");
        assert!(read_openai(&json!({ "choices": [{ "finish_reason": "length", "message": { "content": "Goal:" } }] })).is_err());
    }
}
