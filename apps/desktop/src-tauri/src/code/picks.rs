//! Automatic model selection (idea 6): Flow chooses the model when a key is
//! saved, from the provider's own list (`catalog::list_infos`) with the rules
//! in `flowship_core::model_pick`. Who chose each model is kept next to the
//! key (`model-choice:<provider>` in the database): a model the user chose
//! stays while the provider lists it under any close spelling (a tag, case);
//! Flow's own choices follow the list when it is read again. The Premium
//! service's list is read each time a Premium task starts, so a model the
//! service dropped is replaced instead of failing every task.

use super::{Choice, catalog};
use crate::db::{Db, ProviderKeyStatus};
use flowship_core::model_pick::{self, ModelInfo};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::future::Future;
use tauri::State;

/// `ModelChoice` in bridge/areas/providers.ts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelChoice {
    /// Empty when no model could be chosen (the provider has no list Flow can read).
    pub model: String,
    /// "flow" or "user".
    pub by: String,
    pub reason: String,
    /// A free variant (its reason says a free tier may use what is sent for training).
    #[serde(default)]
    pub free: bool,
    /// The provider's list says the model takes a reasoning effort.
    #[serde(default)]
    pub reasoning: bool,
    /// The fast model for quick steps (Agent speed), when Flow chose a pair.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fast: Option<String>,
    /// The list says the fast model takes a reasoning effort.
    #[serde(default)]
    pub fast_reasoning: bool,
}

impl ModelChoice {
    fn flow(model: impl Into<String>, reason: impl Into<String>) -> ModelChoice {
        ModelChoice { model: model.into(), by: "flow".into(), reason: reason.into(), free: false, reasoning: false, fast: None, fast_reasoning: false }
    }

    pub fn user(model: &str) -> ModelChoice {
        ModelChoice { model: model.to_string(), by: "user".into(), reason: String::new(), free: false, reasoning: false, fast: None, fast_reasoning: false }
    }

    fn by_user(&self) -> bool {
        self.by == "user"
    }
}

/// A provider's list and whether the key can use paid models (when the provider says).
#[derive(Clone, Debug, Default)]
pub struct Listed {
    pub models: Vec<ModelInfo>,
    pub paid_ok: Option<bool>,
}

impl From<Vec<ModelInfo>> for Listed {
    fn from(models: Vec<ModelInfo>) -> Listed {
        Listed { models, paid_ok: None }
    }
}

/// Reads a provider's list with this key, and whether the key can pay.
pub async fn read_list(http: &reqwest::Client, provider: &str, base_url: &str, key: &str, name: &str) -> Result<Listed, String> {
    let models = catalog::list_infos(http, provider, base_url, key, name).await?;
    let paid_ok = catalog::paid_ok(http, provider, base_url, key).await;
    Ok(Listed { models, paid_ok })
}

fn record(provider: &str) -> String {
    format!("model-choice:{provider}")
}

pub fn load(db: &Db, provider: &str) -> Option<ModelChoice> {
    db.kv_get(&record(provider)).ok().flatten().filter(|s| !s.is_empty()).and_then(|s| serde_json::from_str(&s).ok())
}

pub fn store(db: &Db, provider: &str, choice: &ModelChoice) -> Result<(), String> {
    let text = serde_json::to_string(choice).map_err(|e| e.to_string())?;
    db.kv_set(&record(provider), &text)
}

pub fn forget(db: &Db, provider: &str) -> Result<(), String> {
    db.kv_set(&record(provider), "")
}

/// A model name without the parts that do not change which model it is:
/// case, Gemini's "models/" prefix, and Ollama's ":latest" tag.
fn plain(id: &str) -> String {
    let id = id.trim().to_lowercase();
    let id = id.strip_prefix("models/").unwrap_or(&id).to_string();
    id.strip_suffix(":latest").unwrap_or(&id).to_string()
}

/// Whether the list still has the model the user chose, under any close
/// spelling: "llama3.2" matches "llama3.2:latest" and "llama3.2:3b".
pub fn listed_as(chosen: &str, models: &[ModelInfo]) -> bool {
    let want = plain(chosen);
    models.iter().any(|m| {
        let have = plain(&m.id);
        have == want || have.strip_prefix(&want).is_some_and(|rest| rest.starts_with(':'))
    })
}

/// Flow's choice from a list it read, or what to say when it could not read one.
/// Premium names its two tiers by id (brand.json: Flagship, the strong one;
/// Clipper, the fast one). None for any other provider, or when the list does
/// not have the strong one.
fn premium_pair(provider: &str, name: &str, l: &Listed) -> Option<(Option<model_pick::Pick>, Option<model_pick::Pick>)> {
    if provider != super::PREMIUM {
        return None;
    }
    let (strong, fast) = crate::brand::premium_ids();
    model_pick::pick_named_pair(provider, name, &l.models, l.paid_ok, strong, fast).map(|(p, f)| (Some(p), f))
}

pub fn choose_from(provider: &str, name: &str, listed: &Result<Listed, String>) -> ModelChoice {
    let flow = crate::brand::assistant_name();
    match listed {
        Ok(l) => match premium_pair(provider, name, l).unwrap_or_else(|| {
            let p = model_pick::pick(provider, name, &l.models, l.paid_ok);
            // Agent speed: a fast model from the same list for quick steps, when it has one.
            let fast = p.as_ref().and_then(|p| model_pick::pick_fast(provider, &l.models, p));
            (p, fast)
        }) {
            (Some(p), fast) => {
                let reason = match &fast {
                    Some(f) => format!("{}{}", p.reason, model_pick::pair_note(crate::brand::premium_name(&p.model), crate::brand::premium_name(&f.model))),
                    None => p.reason.clone(),
                };
                ModelChoice { model: p.model, by: "flow".into(), reason, free: p.free, reasoning: p.reasoning, fast_reasoning: fast.as_ref().is_some_and(|f| f.reasoning), fast: fast.map(|f| f.model) }
            }
            (None, _) => ModelChoice::flow("", format!("{name} lists no model {flow} can work with. Type a model name with Change.")),
        },
        // Anthropic's current default, from its own reference, when its list could not be read.
        Err(e) if provider == "anthropic" => {
            ModelChoice::flow(super::anthropic::DEFAULT_MODEL, format!("{flow} could not read Anthropic's model list ({}), so it uses Anthropic's current default model.", e.trim_end_matches('.')))
        }
        Err(e) => ModelChoice::flow("", format!("{flow} could not read {name}'s model list ({}). Type the model name with Change.", e.trim_end_matches('.'))),
    }
}

/// Saving a key: a model the user named is theirs; otherwise Flow reads the
/// provider's list and chooses, with no step for the user. Stores the key's
/// status (with the model) and who chose it.
pub async fn save_with_choice<F>(db: &Db, mut status: ProviderKeyStatus, list: F) -> Result<(ProviderKeyStatus, ModelChoice), String>
where
    F: Future<Output = Result<Listed, String>>,
{
    let choice = match status.model.clone() {
        Some(model) => ModelChoice::user(&model),
        None => {
            let name = super::provider_name(&status.provider, status.base_url.as_deref().unwrap_or_default());
            let listed = list.await;
            // The provider answered with this key: it accepted it.
            status.verified = listed.is_ok();
            let choice = choose_from(&status.provider, &name, &listed);
            status.model = Some(choice.model.clone()).filter(|m| !m.is_empty());
            choice
        }
    };
    db.keys_upsert(&status)?;
    store(db, &status.provider, &choice)?;
    log::info!("{} model for the {} key: {}", if choice.by_user() { "user's" } else { "Flow chose a" }, status.provider, if choice.model.is_empty() { "none yet" } else { &choice.model });
    Ok((status, choice))
}

/// The user chose a model with Change.
pub fn set_by_user(db: &Db, provider: &str, model: &str) -> Result<(), String> {
    db.keys_set_model(provider, model)?;
    store(db, provider, &ModelChoice::user(model))
}

/// Reads a saved key's list again. Flow's own choice follows the list; a
/// model the user chose stays while the provider lists it under any close
/// spelling, and only when it is truly gone does Flow choose again, saying
/// so. A list that cannot be read changes nothing. Returns the choice now in effect.
pub async fn refresh_one<F>(db: &Db, status: &ProviderKeyStatus, list: F) -> Result<ModelChoice, String>
where
    F: Future<Output = Result<Listed, String>>,
{
    let name = super::provider_name(&status.provider, status.base_url.as_deref().unwrap_or_default());
    // Keys saved before Flow chose models carry the user's own pick.
    let current = load(db, &status.provider).or_else(|| status.model.as_deref().map(ModelChoice::user));
    let listed = list.await;
    let Ok(l) = &listed else {
        return Ok(current.unwrap_or_else(|| choose_from(&status.provider, &name, &listed)));
    };
    let next = match current {
        Some(c) if c.by_user() && listed_as(&c.model, &l.models) => return Ok(c),
        Some(c) if c.by_user() => {
            let mut fresh = choose_from(&status.provider, &name, &listed);
            fresh.reason = format!("The model you chose, {}, is no longer in {name}'s list, so {} chose another. {}", c.model, crate::brand::assistant_name(), fresh.reason);
            fresh
        }
        _ => choose_from(&status.provider, &name, &listed),
    };
    if !next.model.is_empty() && status.model.as_deref() != Some(next.model.as_str()) {
        db.keys_set_model(&status.provider, &next.model)?;
    }
    store(db, &status.provider, &next)?;
    Ok(next)
}

/// The Premium service's model, from its list read now: the model chosen
/// before while the service still lists it, otherwise a new choice. When the
/// list cannot be read, the model chosen before.
pub async fn premium_model<F>(db: &Db, list: F) -> Result<ModelChoice, String>
where
    F: Future<Output = Result<Listed, String>>,
{
    let name = format!("{} Premium", crate::brand::app_name());
    let before = load(db, super::PREMIUM).filter(|c| !c.model.is_empty());
    let listed = list.await;
    match (&listed, before) {
        (Err(e), Some(c)) => {
            log::info!("premium: the model list could not be read ({e}); using the model chosen before");
            Ok(c)
        }
        // The reason is already a plain line from the status and code only (`premium::error_line`), never the service's words.
        (Err(e), None) => Err(format!("{name}'s model list could not be read. {e}")),
        (Ok(l), Some(c)) if listed_as(&c.model, &l.models) => {
            // The same strong model, and the fast one the list has now (Agent speed).
            let fresh = choose_from(super::PREMIUM, &name, &listed);
            let fast = if fresh.model == c.model { fresh.fast.clone() } else { c.fast.clone().filter(|f| listed_as(f, &l.models)) };
            let kept = ModelChoice { fast, ..c };
            store(db, super::PREMIUM, &kept)?;
            Ok(kept)
        }
        (Ok(_), _) => {
            let choice = choose_from(super::PREMIUM, &name, &listed);
            if choice.model.is_empty() {
                return Err(choice.reason);
            }
            store(db, super::PREMIUM, &choice)?;
            Ok(choice)
        }
    }
}

/// The credentials and model for a choice: the Keychain key for the user's
/// own key, or the account's token for Premium (its model checked against
/// the service's list each time). Also sets the reasoning effort where the
/// provider's list said the model takes one.
pub async fn credentials(app: &tauri::AppHandle, mut choice: Choice) -> Result<(Choice, String), String> {
    use tauri::Manager;
    let state = app.state::<crate::state::AppState>();
    if choice.provider == super::PREMIUM {
        let premium = crate::account::premium_access(app).ok_or_else(|| format!("Premium is not active on this {}. Sign in again, or add your own key.", super::COMPUTER))?;
        let http = app.state::<super::CodeState>().http()?;
        return premium_credentials(&state.db, &http, &premium, choice).await;
    }
    let stored = load(&state.db, &choice.provider).filter(|c| c.model == choice.model);
    choice.effort = stored.as_ref().filter(|c| c.reasoning).map(|_| "high");
    let by_user = stored.as_ref().is_some_and(|c| c.by_user());
    // Agent speed: Flow's own pair; a model the user chose with Change runs every step.
    if let Some(c) = stored.filter(|c| !c.by_user()) {
        choice.fast_effort = c.fast_reasoning.then_some("low");
        choice.fast = c.fast;
    }
    default_pair(&mut choice, by_user);
    let provider = choice.provider.clone();
    let key = tauri::async_runtime::spawn_blocking(move || crate::keys::load_secret(&provider))
        .await
        .map_err(|_| "The keychain did not answer.".to_string())??
        .ok_or_else(|| format!("The {} key is missing from the {}. Add it again in Code, Key and folder.", choice.name, super::KEY_STORE))?;
    Ok((choice, key))
}

/// Agent speed: an Anthropic key whose choice holds no fast model steps on
/// Anthropic's fast line anyway (`anthropic::default_fast`), unless the user
/// chose the model with Change, which runs every step.
fn default_pair(choice: &mut Choice, by_user: bool) {
    if choice.provider == "anthropic" && choice.fast.is_none() && !by_user {
        choice.fast = super::anthropic::default_fast(&choice.model).map(str::to_string);
    }
}

/// A Premium task's model and token: the service's list is read now, at the
/// start of the task, with the token, from the service's own address. The
/// service drops reasoning settings, so none is sent.
pub async fn premium_credentials(db: &Db, http: &reqwest::Client, premium: &crate::account::PremiumAccess, mut choice: Choice) -> Result<(Choice, String), String> {
    let name = super::premium::name();
    choice.base_url = premium.base_url.clone();
    let picked = premium_model(db, read_list(http, super::PREMIUM, &premium.base_url, &premium.token, &name)).await?;
    choice.model = picked.model;
    // On Premium the steps run on the service's fast model when its list names one (Agent speed).
    choice.fast = picked.fast;
    choice.effort = None;
    choice.fast_effort = None;
    Ok((choice, premium.token.clone()))
}

/// What the person reads when their own key could not pay for its model
/// (L21): what happened, and the three things they can do, with what a free
/// tier may do with what is sent. Flow moves nothing by itself.
pub fn payment_message(name: &str, model: &str) -> String {
    format!(
        "{name} asked for payment to use {model}, so the task stopped. You can add credit at {name}, use another key in Code, Key and folder, or run the task again and go on with a free model. {}",
        model_pick::TRAINING_NOTE
    )
}

/// The question the task asks once after a payment error: going on with a
/// free model is the person's own action. Title and the reason under it.
pub fn free_question(name: &str, model: &str) -> (String, String) {
    (
        "Go on with a free model".to_string(),
        format!(
            "{name} asked for payment to use {model}, so the task stopped. You can add credit at {name}, use another key in Code, Key and folder, or go on with a free model now: choose Allow. {}",
            model_pick::TRAINING_NOTE
        ),
    )
}

/// The person chose to go on with a free model: the key's list is read now
/// (not before), the best free model on it is saved as their choice, and the
/// line they read says which. An error ends the task with a plain line.
pub async fn take_free(db: &Db, http: &reqwest::Client, choice: &Choice, key: &str) -> Result<(String, String), String> {
    let flow = crate::brand::assistant_name();
    let name = &choice.name;
    let listed = read_list(http, &choice.provider, &choice.base_url, key, name).await.map_err(|e| {
        format!("{flow} could not read {name}'s model list ({}), so the task stopped. You can add credit at {name} or use another key in Code, Key and folder.", e.trim_end_matches('.'))
    })?;
    let pick = model_pick::pick(&choice.provider, name, &listed.models, Some(false))
        .filter(|p| p.free && p.model != choice.model)
        .ok_or_else(|| format!("{name} lists no free model {flow} can work with, so the task stopped. You can add credit at {name} or use another key in Code, Key and folder."))?;
    let chosen = ModelChoice { free: true, ..ModelChoice::user(&pick.model) };
    db.keys_set_model(&choice.provider, &pick.model)?;
    store(db, &choice.provider, &chosen)?;
    let line = format!("{flow} goes on with {}, a free model on your {name} key, and uses it for your next tasks too. You can pick another with Change in Code, Key and folder.", pick.model);
    Ok((pick.model, line))
}

/// Who chose each saved key's model.
#[tauri::command]
pub async fn providers_choices(state: State<'_, crate::state::AppState>) -> Result<BTreeMap<String, ModelChoice>, String> {
    let keys = state.db.keys_list()?;
    Ok(keys.iter().filter_map(|k| load(&state.db, &k.provider).or_else(|| k.model.as_deref().map(ModelChoice::user)).map(|c| (k.provider.clone(), c))).collect())
}

/// "Let Flow choose": Flow chooses again from the provider's list.
#[tauri::command]
pub async fn providers_let_flow_choose(state: State<'_, crate::state::AppState>, code: State<'_, super::CodeState>, provider: String) -> Result<serde_json::Value, String> {
    let status = state.db.keys_list()?.into_iter().find(|k| k.provider == provider).ok_or("That key is not saved.")?;
    forget(&state.db, &provider)?;
    let fresh = ProviderKeyStatus { model: None, ..status };
    let list = list_for(&code, &fresh).await;
    let (saved, choice) = save_with_choice(&state.db, fresh, async { list }).await?;
    Ok(serde_json::json!({ "status": saved, "choice": choice }))
}

/// Reads every saved key's list again (once a session, from the key panel).
#[tauri::command]
pub async fn providers_refresh(state: State<'_, crate::state::AppState>, code: State<'_, super::CodeState>) -> Result<BTreeMap<String, ModelChoice>, String> {
    let mut out = BTreeMap::new();
    for status in state.db.keys_list()? {
        let list = list_for(&code, &status).await;
        let choice = refresh_one(&state.db, &status, async { list }).await?;
        out.insert(status.provider.clone(), choice);
    }
    Ok(out)
}

/// A saved key's model list, read with the key from the Keychain.
async fn list_for(code: &super::CodeState, status: &ProviderKeyStatus) -> Result<Listed, String> {
    let base_url = status
        .base_url
        .clone()
        .filter(|u| !u.trim().is_empty())
        .or_else(|| (status.provider == "anthropic").then(|| "https://api.anthropic.com".to_string()))
        .ok_or("This key has no service address.")?;
    let provider = status.provider.clone();
    let key = tauri::async_runtime::spawn_blocking(move || crate::keys::load_secret(&provider))
        .await
        .map_err(|_| "The keychain did not answer.".to_string())??
        .ok_or_else(|| format!("The key is missing from the {}.", super::KEY_STORE))?;
    let name = super::provider_name(&status.provider, &base_url);
    read_list(&code.http()?, &status.provider, &base_url, &key, &name).await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Skydive speed: with only an Anthropic key, quick steps run on Haiku even when the key's choice holds no pair.
    #[test]
    fn skydive_speed_anthropic_steps_default_to_the_fast_line() {
        let mut c = Choice { provider: "anthropic".into(), model: "claude-opus-5-5".into(), ..Choice::default() };
        default_pair(&mut c, false);
        assert_eq!(c.fast.as_deref(), Some("claude-haiku-5-5"));
        // A pair Flow chose from the list stays as it is.
        let mut kept = Choice { provider: "anthropic".into(), model: "claude-opus-5-5".into(), fast: Some("claude-sonnet-5-5".into()), ..Choice::default() };
        default_pair(&mut kept, false);
        assert_eq!(kept.fast.as_deref(), Some("claude-sonnet-5-5"));
        // The user's own Change runs every step on their model.
        let mut theirs = Choice { provider: "anthropic".into(), model: "claude-opus-5-5".into(), ..Choice::default() };
        default_pair(&mut theirs, true);
        assert_eq!(theirs.fast, None);
        // Other providers get no Claude name.
        let mut other = Choice { provider: "openai".into(), model: "gpt-6.2".into(), ..Choice::default() };
        default_pair(&mut other, false);
        assert_eq!(other.fast, None);
    }

    fn groq_list() -> Vec<ModelInfo> {
        ["qwen/qwen3.8-27b", "meta-llama/llama-4-maverick-17b-128e-instruct", "llama-3.3-70b-versatile", "whisper-large-v3"].iter().map(|id| ModelInfo::named(id)).collect()
    }

    fn block<T>(f: impl Future<Output = T>) -> T {
        tauri::async_runtime::block_on(f)
    }

    /// Idea 6, check 6.2: saving a key reads the provider's list and stores a
    /// model with no user step; a model the user chose is kept on refresh.
    #[test]
    fn save_key_picks_model_and_keeps_the_users_choice() {
        let db = Db::open_in_memory().unwrap();
        let status = crate::keys::describe("gsk_SECRETabcdefgh", None, None, None).unwrap();
        assert_eq!(status.model, None, "the form sends no model");
        let (saved, choice) = block(save_with_choice(&db, status, async { Ok(Listed::from(groq_list())) })).unwrap();
        assert_eq!(saved.model.as_deref(), Some("meta-llama/llama-4-maverick-17b-128e-instruct"), "Flow chose one that uses tools and sees pictures");
        assert!(saved.verified, "the provider answered with this key");
        assert_eq!(choice.by, "flow");
        assert!(choice.reason.contains("uses tools") && choice.reason.contains("sees pictures"));
        let stored = db.keys_list().unwrap();
        assert_eq!(stored[0].model, saved.model);
        assert_eq!(load(&db, "groq"), Some(choice));

        // Flow's own choice follows the list when it is read again.
        let mut newer = groq_list();
        newer.push(ModelInfo { id: "meta-llama/llama-5-vision-90b".into(), tools: Some(true), vision: Some(true), created: Some(2_000_000_000), ..ModelInfo::default() });
        let followed = block(refresh_one(&db, &db.keys_list().unwrap()[0], async { Ok(Listed::from(newer.clone())) })).unwrap();
        assert_eq!(followed.model, "meta-llama/llama-5-vision-90b");
        assert_eq!(db.keys_list().unwrap()[0].model.as_deref(), Some("meta-llama/llama-5-vision-90b"));

        // The user chooses with Change: kept on refresh while the list has it.
        set_by_user(&db, "groq", "qwen/qwen3.8-27b").unwrap();
        let kept = block(refresh_one(&db, &db.keys_list().unwrap()[0], async { Ok(Listed::from(newer.clone())) })).unwrap();
        assert_eq!((kept.model.as_str(), kept.by.as_str()), ("qwen/qwen3.8-27b", "user"));
        assert_eq!(db.keys_list().unwrap()[0].model.as_deref(), Some("qwen/qwen3.8-27b"));
        // A list that cannot be read changes nothing.
        let offline = block(refresh_one(&db, &db.keys_list().unwrap()[0], async { Err("Could not reach Groq.".to_string()) })).unwrap();
        assert_eq!(offline.model, "qwen/qwen3.8-27b");
        // Gone from the list: Flow chooses again and says why.
        let gone: Vec<ModelInfo> = newer.into_iter().filter(|m| m.id != "qwen/qwen3.8-27b").collect();
        let again = block(refresh_one(&db, &db.keys_list().unwrap()[0], async { Ok(Listed::from(gone)) })).unwrap();
        assert_eq!(again.by, "flow");
        assert!(again.reason.starts_with("The model you chose, qwen/qwen3.8-27b, is no longer in Groq's list"));
    }

    #[test]
    fn save_key_picks_model_never_invents_one() {
        let db = Db::open_in_memory().unwrap();
        // A service without a list: saved with no model, and the reason says what to do.
        let local = crate::keys::describe("cfut_SECRETabcdefgh", Some("https://api.cloudflare.com/client/v4/accounts/x/ai/v1".into()), None, None).unwrap();
        let (saved, choice) = block(save_with_choice(&db, local, async { Err("api.cloudflare.com could not find the model or address.".to_string()) })).unwrap();
        assert_eq!(saved.model, None);
        assert!(!saved.verified);
        assert!(choice.reason.contains("could not read") && choice.reason.contains("Change"));
        // Anthropic's list unreachable: its reference default, said plainly.
        let claude = crate::keys::describe("sk-ant-api03-SECRETabcdefgh", None, None, None).unwrap();
        let (saved, choice) = block(save_with_choice(&db, claude, async { Err("Could not reach Anthropic.".to_string()) })).unwrap();
        assert_eq!(saved.model.as_deref(), Some(crate::code::anthropic::DEFAULT_MODEL));
        assert!(choice.reason.contains("current default"));
        // A model the user named when saving is theirs.
        let named = crate::keys::describe("gsk_SECRETabcdefgh", None, Some("llama-3.3-70b-versatile".into()), None).unwrap();
        let (_, choice) = block(save_with_choice(&db, named, async { Ok(Listed::from(groq_list())) })).unwrap();
        assert_eq!(choice, ModelChoice::user("llama-3.3-70b-versatile"));
    }

    /// Item 5: a user's choice is matched loosely and never replaced while a matching model exists.
    #[test]
    fn save_key_picks_model_keeps_a_users_choice_under_another_spelling() {
        let db = Db::open_in_memory().unwrap();
        let local = crate::keys::describe("anyword", Some("http://localhost:11434/v1".into()), Some("llama3.2".into()), Some("custom".into())).unwrap();
        block(save_with_choice(&db, local, async { Ok(Listed::default()) })).unwrap();
        let ollama = Listed::from(vec![ModelInfo::named("llama3.2:latest"), ModelInfo::named("qwen3.8:27b")]);
        let kept = block(refresh_one(&db, &db.keys_list().unwrap()[0], async { Ok(ollama) })).unwrap();
        assert_eq!((kept.model.as_str(), kept.by.as_str()), ("llama3.2", "user"));
        assert!(listed_as("Llama3.2", &[ModelInfo::named("llama3.2:3b")]));
        assert!(listed_as("gemini-3.8-flash", &[ModelInfo::named("models/gemini-3.8-flash")]));
        assert!(!listed_as("llama3", &[ModelInfo::named("llama3.2:latest")]));
    }

    /// Item 4 of the third review: when Premium's list cannot be read, the
    /// error is a plain line from the status and code only, never the
    /// service's words.
    #[test]
    fn premium_task_a_list_error_is_a_plain_line() {
        use crate::code::premium::tests::StandIn;
        let leaky = serde_json::json!({ "error": { "code": "not_found", "message": "route /v1/models moved; upstream acct-991 SECRET" } }).to_string();
        let service = StandIn::start(vec![("404 Not Found", vec![], leaky)]);
        let access = crate::account::PremiumAccess { base_url: format!("{}/v1", service.base), token: "premium-session-tok".into() };
        let picked = super::super::choose_for_flow(&[], Some(&access)).unwrap();
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let http = reqwest::Client::builder().timeout(std::time::Duration::from_secs(10)).build().unwrap();
        let db = Db::open_in_memory().unwrap();
        let err = rt.block_on(premium_credentials(&db, &http, &access, picked)).expect_err("the list could not be read");
        assert_eq!(err, "FlowShip Premium's model list could not be read. FlowShip Premium did not take this request. Try again, or use your own key.");
        assert!(!err.contains("SECRET") && !err.contains("acct") && !err.contains("moved"), "{err}");
    }

    /// Agent speed, part 4: on Premium the steps run on the fast model of the
    /// service's list, and a key's own pair is saved with Flow's choice; a
    /// model the user chose runs every step.
    #[test]
    fn speed_pair_premium_and_own_keys() {
        let db = Db::open_in_memory().unwrap();
        let two = Listed::from(vec![ModelInfo::named("flow-clipper"), ModelInfo::named("flow-flagship")]);
        let picked = block(premium_model(&db, async { Ok(two) })).unwrap();
        assert_eq!((picked.model.as_str(), picked.fast.as_deref()), ("flow-flagship", Some("flow-clipper")));
        assert_eq!((picked.model.as_str(), picked.fast.as_deref().unwrap()), crate::brand::premium_ids(), "the ids come from brand.json");
        assert!(picked.reason.contains("For quick steps Flow uses Clipper") && picked.reason.contains("switches to Flagship"), "{}", picked.reason);
        // The service lists one model today: every step on it.
        let db = Db::open_in_memory().unwrap();
        let one = block(premium_model(&db, async { Ok(Listed::from(vec![ModelInfo::named("flow-flagship")])) })).unwrap();
        assert_eq!(one.fast, None);
        // An id brand.json does not know is ignored by the pair: the strong one runs, and nothing unknown becomes the fast one.
        let db = Db::open_in_memory().unwrap();
        let odd = block(premium_model(&db, async { Ok(Listed::from(vec![ModelInfo::named("flow-schooner"), ModelInfo::named("flow-flagship")])) })).unwrap();
        assert_eq!((odd.model.as_str(), odd.fast.as_deref()), ("flow-flagship", None));
        // Only unknown ids listed: no pair, and the task runs on what the service lists.
        let db = Db::open_in_memory().unwrap();
        let unknown = block(premium_model(&db, async { Ok(Listed::from(vec![ModelInfo::named("flow-schooner")])) })).unwrap();
        assert_eq!((unknown.model.as_str(), unknown.fast.as_deref()), ("flow-schooner", None));
        // An Anthropic key: Opus to plan, Haiku for quick steps, and the panel says so.
        let anthropic: Vec<ModelInfo> = ["claude-opus-5-5", "claude-haiku-5-5"].iter().map(|id| ModelInfo { id: id.to_string(), vision: Some(true), ..ModelInfo::default() }).collect();
        let status = crate::keys::describe("sk-ant-api03-SECRETabcdefgh", None, None, None).unwrap();
        let (_, choice) = block(save_with_choice(&db, status, async { Ok(Listed::from(anthropic)) })).unwrap();
        assert_eq!((choice.model.as_str(), choice.fast.as_deref()), ("claude-opus-5-5", Some("claude-haiku-5-5")));
        assert!(
            choice.reason.ends_with("For quick steps Flow uses claude-haiku-5-5, which answers faster; it switches to claude-opus-5-5 to plan a task and when a step goes wrong."),
            "{}",
            choice.reason
        );
        // The user's own Change wins: no pair.
        set_by_user(&db, "anthropic", "claude-opus-5-5").unwrap();
        assert_eq!(load(&db, "anthropic").unwrap().fast, None);
    }

    /// Item 8: Premium's list is read each time; a model the service dropped is replaced.
    #[test]
    fn save_key_picks_model_premium_follows_the_service_list() {
        let db = Db::open_in_memory().unwrap();
        let first = Listed::from(vec![ModelInfo::named("claude-opus-5-5"), ModelInfo::named("claude-haiku-5-5")]);
        assert_eq!(block(premium_model(&db, async { Ok(first) })).unwrap().model, "claude-opus-5-5");
        // Still listed: kept.
        let same = Listed::from(vec![ModelInfo::named("claude-opus-5-5"), ModelInfo::named("claude-sonnet-5-5")]);
        assert_eq!(block(premium_model(&db, async { Ok(same) })).unwrap().model, "claude-opus-5-5");
        // Dropped by the service: chosen again from what it lists now.
        let dropped = Listed::from(vec![ModelInfo::named("claude-sonnet-5-5")]);
        assert_eq!(block(premium_model(&db, async { Ok(dropped) })).unwrap().model, "claude-sonnet-5-5");
        // The list cannot be read: the model chosen before.
        assert_eq!(block(premium_model(&db, async { Err("Could not reach the service.".to_string()) })).unwrap().model, "claude-sonnet-5-5");
        let empty = Db::open_in_memory().unwrap();
        assert!(block(premium_model(&empty, async { Err("Could not reach the service.".to_string()) })).unwrap_err().contains("could not be read"));
    }
}
