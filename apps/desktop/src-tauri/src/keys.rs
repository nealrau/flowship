//! Code mode API keys. Keys live only in FlowShip's one vault item
//! (`crate::vault`, read once per launch): the macOS Keychain, or on Windows
//! one file protected for the user's Windows account (W24). The database keeps a masked hint, the base URL, and
//! the model. Keys are never logged and never returned to the webview.

use crate::db::ProviderKeyStatus;
use crate::state::AppState;
use flowship_core::providers::{self, Detection, Provider};
use tauri::State;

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
        Provider::Cerebras => ("cerebras", None),
        Provider::HuggingFace => ("huggingface", None),
        Provider::Nvidia => ("nvidia", None),
        Provider::Together => ("together", None),
        Provider::Fireworks | Provider::Perplexity => ("custom", Some(p.base_url())),
        Provider::Custom => ("custom", None),
    }
}

pub(crate) const KNOWN: &[&str] = &["anthropic", "openai", "openrouter", "groq", "xai", "google", "mistral", "deepseek", "cerebras", "huggingface", "nvidia", "together", "custom"];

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
        "cerebras" => Provider::Cerebras,
        "huggingface" => Provider::HuggingFace,
        "nvidia" => Provider::Nvidia,
        "together" => Provider::Together,
        _ => return None,
    };
    Some(p.base_url().to_string())
}

/// The stored key for a provider, for the Code mode runtime only. Never send it to the UI.
/// Answered from memory after the first read of a launch (`crate::vault`).
pub fn load_secret(provider_id: &str) -> Result<Option<String>, String> {
    crate::vault::get(&crate::vault::provider(provider_id))
}

fn save_secret(provider_id: &str, key: &str) -> Result<(), String> {
    crate::vault::set(&crate::vault::provider(provider_id), key)
}

fn delete_secret(provider_id: &str) -> Result<(), String> {
    crate::vault::remove(&crate::vault::provider(provider_id))
}

fn clean(s: Option<String>) -> Option<String> {
    s.map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

/// Detects the provider and builds the status to store. Pure, so it can be tested.
/// `provider` is the user's pick for a key whose shape fits several services;
/// it wins over detection. Subscription tokens are refused either way.
pub fn describe(key: &str, base_url: Option<String>, model: Option<String>, provider: Option<String>) -> Result<ProviderKeyStatus, String> {
    let key = key.trim();
    if key.is_empty() {
        return Err("Paste an API key first.".into());
    }
    if key.chars().any(char::is_whitespace) {
        return Err("That does not look like an API key. Paste only the key.".into());
    }
    let detected = match providers::detect(key) {
        Detection::Refused { reason } => return Err(reason.to_string()),
        Detection::Key { provider, .. } => provider,
    };
    let (id, implied_url) = match clean(provider).map(|p| p.to_ascii_lowercase()) {
        Some(picked) => match KNOWN.iter().find(|k| **k == picked) {
            Some(id) => (*id, None),
            None => return Err("Unknown provider.".into()),
        },
        None => ui_provider(detected),
    };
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

/// Saves a key. With no model named, Flow reads the provider's own list
/// with this key and chooses the model (idea 6), so the user has no step.
#[tauri::command(rename_all = "camelCase")]
pub async fn code_save_key(
    state: State<'_, AppState>,
    code: State<'_, crate::code::CodeState>,
    key: String,
    base_url: Option<String>,
    model: Option<String>,
    provider: Option<String>,
) -> Result<ProviderKeyStatus, String> {
    let status = describe(&key, base_url, model, provider)?;
    let provider = status.provider.clone();
    let secret = key.trim().to_string();
    // Keychain calls can block on a system prompt; keep them off the async workers.
    tauri::async_runtime::spawn_blocking(move || save_secret(&provider, &secret)).await.map_err(|_| "The keychain did not answer.".to_string())??;
    log::info!("saved a {} key", status.provider);
    let base = status.base_url.clone().unwrap_or_default();
    let name = crate::code::provider_name(&status.provider, &base);
    let http = code.http()?;
    let id = status.provider.clone();
    let list = crate::code::picks::read_list(&http, &id, &base, key.trim(), &name);
    let (status, _) = crate::code::picks::save_with_choice(&state.db, status, list).await?;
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
    crate::code::picks::forget(&state.db, &provider)?;
    log::info!("removed the {provider} key");
    Ok(())
}

/// The models a provider offers, for the model picker: read with the key being
/// added, or with the saved key for that provider. The key goes only to that
/// provider's own address (D95).
#[tauri::command(rename_all = "camelCase")]
pub async fn code_models(state: State<'_, AppState>, code: State<'_, crate::code::CodeState>, provider: String, key: Option<String>, base_url: Option<String>) -> Result<Vec<String>, String> {
    let provider = provider.trim().to_ascii_lowercase();
    if !KNOWN.contains(&provider.as_str()) {
        return Err("Unknown provider.".into());
    }
    let saved = state.db.keys_list()?.into_iter().find(|k| k.provider == provider);
    let base_url = clean(base_url).or_else(|| saved.as_ref().and_then(|s| s.base_url.clone())).or_else(|| default_base_url(&provider)).ok_or("Add the service's base URL first.")?;
    let key = match clean(key) {
        Some(key) => key,
        None => {
            let id = provider.clone();
            tauri::async_runtime::spawn_blocking(move || load_secret(&id)).await.map_err(|_| "The keychain did not answer.".to_string())??.ok_or("Paste the key first.")?
        }
    };
    let name = crate::code::provider_name(&provider, &base_url);
    crate::code::catalog::list(&code.http()?, &provider, &base_url, &key, &name).await
}

/// "Use this key": Flow and Code use the key saved or picked most recently (D95).
#[tauri::command]
pub async fn code_use_key(state: State<'_, AppState>, provider: String) -> Result<Vec<ProviderKeyStatus>, String> {
    if !KNOWN.contains(&provider.as_str()) {
        return Err("Unknown provider.".into());
    }
    state.db.keys_touch(&provider)?;
    log::info!("using the {provider} key");
    state.db.keys_list()
}

/// Changes the model a saved key uses, without pasting the key again. The
/// user chose it, so it stays when Flow reads the list again (idea 6).
#[tauri::command]
pub async fn code_set_model(state: State<'_, AppState>, provider: String, model: String) -> Result<ProviderKeyStatus, String> {
    let model = model.trim();
    if model.is_empty() {
        return Err("Choose a model first.".into());
    }
    crate::code::picks::set_by_user(&state.db, &provider, model)?;
    state.db.keys_list()?.into_iter().find(|k| k.provider == provider).ok_or_else(|| "That key is not saved.".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn free_tier_providers_keep_their_own_names_and_addresses() {
        for (key, id, url) in [
            ("csk-SECRETabcd", "cerebras", "https://api.cerebras.ai/v1"),
            ("hf_SECRETabcd", "huggingface", "https://router.huggingface.co/v1"),
            ("nvapi-SECRETabcd", "nvidia", "https://integrate.api.nvidia.com/v1"),
            ("tgp_v1_SECRETabcd", "together", "https://api.together.xyz/v1"),
        ] {
            let s = describe(key, None, Some("m".into()), None).unwrap();
            assert_eq!((s.provider.as_str(), s.base_url.as_deref()), (id, Some(url)), "{key}");
            assert!(KNOWN.contains(&id) && !s.hint.contains("SECRET"));
        }
        let google = describe("AQ.Ab8RN6SECRETabcd", None, Some("gemini-3.8-flash".into()), None).unwrap();
        assert_eq!(google.provider, "google");
        // GitHub Models closed on July 30, 2026: a GitHub token is refused, with why, and never stored.
        assert!(describe("github_pat_11SECRET", None, Some("m".into()), None).unwrap_err().contains("GitHub Models closed"));
    }

    #[test]
    fn describes_keys_without_keeping_them() {
        let s = describe("sk-ant-api03-SECRETSECRET7Qxz", None, Some(" claude-sonnet ".into()), None).unwrap();
        assert_eq!(s.provider, "anthropic");
        assert_eq!(s.hint, "sk-ant-...7Qxz");
        assert_eq!(s.base_url.as_deref(), Some("https://api.anthropic.com"));
        assert_eq!(s.model.as_deref(), Some("claude-sonnet"));
        let json = serde_json::to_string(&s).unwrap();
        assert!(!json.contains("SECRET"));
    }

    #[test]
    fn refuses_subscription_tokens_and_unknown_keys() {
        assert!(describe("sk-ant-oat01-abc", None, None, None).is_err());
        assert!(describe("", None, None, None).is_err());
        assert!(describe("totally-unknown-format-key-123", None, None, None).is_err());
        let custom = describe("totally-unknown-format-key-123", Some("http://localhost:11434/v1".into()), None, None).unwrap();
        assert_eq!(custom.provider, "custom");
    }

    #[test]
    fn the_users_provider_pick_wins_over_detection() {
        // A bare "sk-" key with 32 characters is detected as DeepSeek; the user says OpenAI.
        let key = "sk-0123456789abcdef0123456789abcdef";
        assert_eq!(describe(key, None, None, None).unwrap().provider, "deepseek");
        let picked = describe(key, None, None, Some(" OpenAI ".into())).unwrap();
        assert_eq!(picked.provider, "openai");
        assert_eq!(picked.base_url.as_deref(), Some("https://api.openai.com/v1"));
        let custom = describe(key, Some("https://llm.example.com/v1".into()), Some("m".into()), Some("custom".into())).unwrap();
        assert_eq!((custom.provider.as_str(), custom.base_url.as_deref()), ("custom", Some("https://llm.example.com/v1")));
        assert!(describe(key, None, None, Some("custom".into())).is_err(), "custom still needs a base URL");
        assert!(describe(key, None, None, Some("acme".into())).is_err());
        assert!(describe("sk-ant-oat01-abc", None, None, Some("anthropic".into())).is_err(), "subscription tokens stay refused");
    }

    #[test]
    fn maps_extra_providers_to_custom_with_their_url() {
        let s = describe("pplx-abcdef", None, None, None).unwrap();
        assert_eq!(s.provider, "custom");
        assert_eq!(s.base_url.as_deref(), Some("https://api.perplexity.ai"));
    }
}
