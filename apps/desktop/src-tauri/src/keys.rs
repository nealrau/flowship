//! Code mode API keys. Keys live only in the system keychain (macOS Keychain,
//! Windows Credential Manager) under the service "FlowShip Code", one entry per
//! provider. The database keeps a masked hint, the base URL, and the model.
//! Keys are never logged and never returned to the webview.

use crate::db::ProviderKeyStatus;
use crate::state::AppState;
use flowship_core::providers::{self, Detection, Provider};
use tauri::State;

pub const SERVICE: &str = "FlowShip Code";

/// Provider ids the UI knows (`ProviderId` in bridge/types.ts). Providers the
/// core can detect but the UI does not list are stored as "custom" with their
/// base URL, which works because they are OpenAI-compatible.
fn ui_provider(p: Provider) -> (&'static str, Option<&'static str>) {
    match p {
        Provider::Anthropic => ("anthropic", None),
        Provider::OpenAi => ("openai", None),
        Provider::OpenRouter => ("openrouter", None),
        Provider::Groq => ("groq", None),
        Provider::Xai => ("xai", None),
        Provider::Google => ("google", None),
        Provider::Mistral => ("mistral", None),
        Provider::DeepSeek => ("deepseek", None),
        Provider::Fireworks | Provider::Perplexity => ("custom", Some(p.base_url())),
        Provider::Custom => ("custom", None),
    }
}

const KNOWN: &[&str] = &["anthropic", "openai", "openrouter", "groq", "xai", "google", "mistral", "deepseek", "custom"];

fn default_base_url(provider_id: &str) -> Option<String> {
    let p = match provider_id {
        "anthropic" => Provider::Anthropic,
        "openai" => Provider::OpenAi,
        "openrouter" => Provider::OpenRouter,
        "groq" => Provider::Groq,
        "xai" => Provider::Xai,
        "google" => Provider::Google,
        "mistral" => Provider::Mistral,
        "deepseek" => Provider::DeepSeek,
        _ => return None,
    };
    Some(p.base_url().to_string())
}

fn entry(provider_id: &str) -> Result<keyring::Entry, String> {
    keyring::Entry::new(SERVICE, provider_id).map_err(|e| format!("The keychain is not available: {e}"))
}

/// The stored key for a provider, for the Code mode runtime only. Never send it to the UI.
#[allow(dead_code)] // Used by the Code mode runtime (src/code), which is built in a later step.
pub fn load_secret(provider_id: &str) -> Result<Option<String>, String> {
    match entry(provider_id)?.get_password() {
        Ok(key) => Ok(Some(key)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(format!("The keychain did not return the key: {e}")),
    }
}

fn save_secret(provider_id: &str, key: &str) -> Result<(), String> {
    entry(provider_id)?.set_password(key).map_err(|e| format!("The keychain did not save the key: {e}"))
}

fn delete_secret(provider_id: &str) -> Result<(), String> {
    match entry(provider_id)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(format!("The keychain did not remove the key: {e}")),
    }
}

fn clean(s: Option<String>) -> Option<String> {
    s.map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

/// Detects the provider and builds the status to store. Pure, so it can be tested.
pub fn describe(key: &str, base_url: Option<String>, model: Option<String>) -> Result<ProviderKeyStatus, String> {
    let key = key.trim();
    if key.is_empty() {
        return Err("Paste an API key first.".into());
    }
    if key.chars().any(char::is_whitespace) {
        return Err("That does not look like an API key. Paste only the key.".into());
    }
    let provider = match providers::detect(key) {
        Detection::Refused { reason } => return Err(reason.to_string()),
        Detection::Key { provider, .. } => provider,
    };
    let (id, implied_url) = ui_provider(provider);
    let base_url = clean(base_url).or(implied_url.map(str::to_string)).or_else(|| default_base_url(id));
    if id == "custom" && base_url.is_none() {
        return Err("FlowShip could not tell which service this key is for. Add the service's base URL.".into());
    }
    Ok(ProviderKeyStatus { provider: id.to_string(), hint: providers::mask(key), base_url, model: clean(model), verified: false })
}

#[tauri::command]
pub async fn code_keys(state: State<'_, AppState>) -> Result<Vec<ProviderKeyStatus>, String> {
    state.db.keys_list()
}

#[tauri::command(rename_all = "camelCase")]
pub async fn code_save_key(state: State<'_, AppState>, key: String, base_url: Option<String>, model: Option<String>) -> Result<ProviderKeyStatus, String> {
    let status = describe(&key, base_url, model)?;
    let provider = status.provider.clone();
    // Keychain calls can block on a system prompt; keep them off the async workers.
    tauri::async_runtime::spawn_blocking(move || save_secret(&provider, key.trim()))
        .await
        .map_err(|_| "The keychain did not answer.".to_string())??;
    state.db.keys_upsert(&status)?;
    log::info!("saved a {} key", status.provider);
    Ok(status)
}

#[tauri::command]
pub async fn code_remove_key(state: State<'_, AppState>, provider: String) -> Result<(), String> {
    if !KNOWN.contains(&provider.as_str()) {
        return Err("Unknown provider.".into());
    }
    let id = provider.clone();
    tauri::async_runtime::spawn_blocking(move || delete_secret(&id)).await.map_err(|_| "The keychain did not answer.".to_string())??;
    state.db.keys_remove(&provider)?;
    log::info!("removed the {provider} key");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn describes_keys_without_keeping_them() {
        let s = describe("sk-ant-api03-SECRETSECRET7Qxz", None, Some(" claude-sonnet ".into())).unwrap();
        assert_eq!(s.provider, "anthropic");
        assert_eq!(s.hint, "sk-ant-...7Qxz");
        assert_eq!(s.base_url.as_deref(), Some("https://api.anthropic.com"));
        assert_eq!(s.model.as_deref(), Some("claude-sonnet"));
        let json = serde_json::to_string(&s).unwrap();
        assert!(!json.contains("SECRET"));
    }

    #[test]
    fn refuses_subscription_tokens_and_unknown_keys() {
        assert!(describe("sk-ant-oat01-abc", None, None).is_err());
        assert!(describe("", None, None).is_err());
        assert!(describe("totally-unknown-format-key-123", None, None).is_err());
        let custom = describe("totally-unknown-format-key-123", Some("http://localhost:11434/v1".into()), None).unwrap();
        assert_eq!(custom.provider, "custom");
    }

    #[test]
    fn maps_extra_providers_to_custom_with_their_url() {
        let s = describe("pplx-abcdef", None, None).unwrap();
        assert_eq!(s.provider, "custom");
        assert_eq!(s.base_url.as_deref(), Some("https://api.perplexity.ai"));
    }
}
