//! Automatic model selection from a provider's own model list (idea 6). Owner: builder-models.
//! See docs/flow-upgrade/contracts.md. Standard library only, like the rest of this crate.
//!
//! When the user adds a key, Flow chooses the model; the user is never made
//! to. The choice comes only from the provider's own list (never a name
//! Flow made up), prefers a model that uses tools and sees pictures (Flow
//! acts through tools and sometimes needs to see the screen), and says why
//! in one plain sentence. What a list says about a model (OpenRouter's
//! `supported_parameters` and input modalities, Anthropic's capabilities,
//! Mistral's capabilities) counts first; for lists that say nothing, the
//! model family's name is the hint. The app crate reads each list into
//! `ModelInfo` and asks `pick`.
//!
//! Order of preference: ability first (uses tools, sees pictures, a general
//! chat model of the provider's main line, never a special-purpose variant
//! such as `-codex`, `-pro`, search, or math), then price where the list
//! gives prices (the cheaper of equally able models), then the newest. A free
//! variant is chosen only when the key cannot use paid models; the reason
//! then says that a free tier may use what is sent for training.

/// One model as the provider's list describes it. `None` means the list does not say.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModelInfo {
    pub id: String,
    /// The list says whether it takes tools (function calling).
    pub tools: Option<bool>,
    /// The list says whether it takes pictures.
    pub vision: Option<bool>,
    /// The list says whether it holds a conversation (Mistral's `completion_chat`).
    pub chat: Option<bool>,
    /// Context window in tokens.
    pub context: Option<u64>,
    /// When it was released, as a sortable number (a Unix time or YYYYMMDD).
    pub created: Option<u64>,
    /// Costs nothing to use (OpenRouter's `:free` models, zero prices).
    pub free: bool,
    /// Price for a million tokens in and a million out, in thousandths of a dollar, when the list gives it.
    pub price: Option<u64>,
    /// The list says the model takes a reasoning effort (OpenRouter's `reasoning`).
    pub reasoning: Option<bool>,
}

impl ModelInfo {
    pub fn named(id: &str) -> ModelInfo {
        ModelInfo { id: id.to_string(), ..ModelInfo::default() }
    }
}

/// Where a capability came from, for the reason the user reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// The provider's list says so.
    List,
    /// Known for this model family.
    Family,
    /// Not known.
    Unknown,
}

/// Flow's choice and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pick {
    pub model: String,
    /// One plain sentence for the key form.
    pub reason: String,
    pub tools: bool,
    pub vision: bool,
    pub free: bool,
    /// Send a reasoning effort: the list said the model takes one.
    pub reasoning: bool,
}

/// Models that cannot hold a tool-using conversation: embeddings, speech,
/// pictures out, moderation, guards, and agent products with their own tools.
const NOT_CHAT: &[&str] = &[
    "embed",
    "whisper",
    "tts",
    "dall-e",
    "moderation",
    "transcri",
    "rerank",
    "imagen",
    "veo-",
    "speech",
    "audio",
    "realtime",
    "-image",
    "image-",
    "guard",
    "aqa",
    "compound",
    "deep-research",
    "search-preview",
    "computer-use",
    "-live",
    "native-audio",
    "babbage",
    "davinci",
    "turbo-instruct",
    "-ocr",
    // Special-purpose variants that may not work with chat completions, or are made for one job.
    "codex",
    "-search",
    "search-",
    "-math",
    "lyria",
];

/// Families known to use tools in an OpenAI-compatible request.
const TOOL_FAMILIES: &[&str] = &[
    "claude",
    "gpt-4",
    "gpt-5",
    "gpt-6",
    "gpt-oss",
    "o3",
    "o4",
    "gemini",
    "llama-3.1",
    "llama-3.3",
    "llama-4",
    "llama3.1",
    "llama3.2",
    "llama3.3",
    "llama4",
    "qwen",
    "mistral",
    "mixtral",
    "magistral",
    "devstral",
    "pixtral",
    "codestral",
    "deepseek",
    "grok",
    "command-r",
    "command-a",
    "kimi",
    "glm",
    "nemotron",
    "hermes",
    "granite",
];

/// Families known to see pictures.
const VISION_FAMILIES: &[&str] = &[
    "claude",
    "gpt-4o",
    "gpt-4.1",
    "gpt-5",
    "gpt-6",
    "o3",
    "o4",
    "gemini",
    "llama-4",
    "llama4",
    "-vl",
    "vl-",
    "vl:",
    "vision",
    "pixtral",
    "llava",
    "gemma-3",
    "gemma3",
    "gemma-4",
    "gemma4",
    "omni",
    "grok-4",
    "mistral-medium",
    "mistral-small-3",
    "mistral-large-3",
    "kimi-k2.5",
    "minicpm-v",
    "moondream",
];

fn lower(id: &str) -> String {
    id.to_ascii_lowercase()
}

/// Whether the model can hold a conversation at all.
pub fn is_chat(m: &ModelInfo) -> bool {
    let id = lower(&m.id);
    m.chat != Some(false) && !id.is_empty() && !NOT_CHAT.iter().any(|w| id.contains(w))
}

fn family(id: &str, families: &[&str]) -> bool {
    let id = lower(id);
    // "openai/gpt-4.1" and "models/gemini-3.8-flash" name their family after the slash.
    let name = id.rsplit('/').next().unwrap_or(&id);
    // Short plain names ("o3", "glm") only at the start; the rest anywhere ("-vl", "llama-4").
    families.iter().any(|f| if f.len() <= 3 && f.chars().all(|c| c.is_ascii_alphanumeric()) { name.starts_with(f) } else { name.contains(f) })
}

/// What is known about tools: the list first, then the family.
pub fn tools(m: &ModelInfo, provider: &str) -> (bool, Source) {
    match m.tools {
        Some(t) => (t, Source::List),
        // Gemma on Google's own API takes no function calling.
        None if provider == "google" && lower(&m.id).contains("gemma") => (false, Source::Family),
        None if family(&m.id, TOOL_FAMILIES) => (true, Source::Family),
        None => (false, Source::Unknown),
    }
}

/// What is known about pictures: the list first, then the family.
pub fn vision(m: &ModelInfo) -> (bool, Source) {
    match m.vision {
        Some(v) => (v, Source::List),
        None if family(&m.id, VISION_FAMILIES) => (true, Source::Family),
        None => (false, Source::Unknown),
    }
}

/// The numbers in a model's name, without dates: "claude-opus-5-5" is [5, 5],
/// "gpt-4.1-2025-04-14" is [4, 1], "qwen3.8-27b" is [3, 8, 27].
fn version(id: &str) -> Vec<u64> {
    let name = lower(id);
    let name = name.rsplit('/').next().unwrap_or(&name).to_string();
    let mut out = Vec::new();
    let mut digits = String::new();
    for c in name.chars().chain(std::iter::once(' ')) {
        if c.is_ascii_digit() {
            digits.push(c);
        } else if !digits.is_empty() {
            // A date (2025-04-14, 20250514) says when, not which version: the rest is the date.
            if digits.len() >= 4 {
                break;
            }
            out.push(digits.parse().unwrap_or(0));
            digits.clear();
        }
    }
    out
}

/// A dated snapshot ("-2025-04-14", "-20250514", "-001") rather than the family's alias.
fn snapshot(id: &str) -> bool {
    let name = lower(id);
    let parts: Vec<&str> = name.split(['-', '@']).collect();
    parts.iter().any(|p| p.len() >= 6 && p.chars().all(|c| c.is_ascii_digit()))
        || parts.windows(3).any(|w| w[0].len() == 4 && w[0].chars().all(|c| c.is_ascii_digit()) && w[1].len() == 2 && w[2].len() == 2)
        || parts.last().is_some_and(|p| p.len() == 3 && p.starts_with('0') && p.chars().all(|c| c.is_ascii_digit()))
}

/// How well a model suits Flow's work, beyond tools and pictures.
fn fit(m: &ModelInfo, provider: &str) -> i64 {
    let id = lower(&m.id);
    let name = id.rsplit('/').next().unwrap_or(&id).to_string();
    let mut score = 0i64;
    // Anthropic: the current default line first (claude-api reference: Opus), then Sonnet, Haiku.
    // Fable costs twice Opus; Mythos is for verified organizations only.
    if name.starts_with("claude-") {
        score += if name.contains("opus") {
            12
        } else if name.contains("sonnet") {
            10
        } else if name.contains("fable") {
            6
        } else if name.contains("haiku") {
            4
        } else if name.contains("mythos") {
            -50
        } else {
            0
        };
    }
    // Smaller, preview, and experimental models do Flow's work less reliably;
    // premium tiers (-pro, -max, -ultra) cost the most and are not the main line;
    // coding models are made for one job.
    for (word, cost) in [
        ("nano", 6),
        ("mini", 3),
        ("lite", 3),
        ("tiny", 6),
        ("small", 2),
        ("preview", 4),
        ("-exp", 4),
        ("experimental", 4),
        ("beta", 3),
        ("distill", 3),
        ("-pro", 8),
        ("-max", 8),
        ("-ultra", 8),
        ("-high", 4),
        ("coder", 4),
    ] {
        if name.contains(word) {
            score -= cost;
        }
    }
    // Google's free tier is generous on Flash and thin on Pro.
    if provider == "google" && name.contains("flash") {
        score += 3;
    }
    // "-latest" names the family's current model; Ollama's ":latest" tag only names the default download.
    if name.contains("-latest") && !name.contains(':') {
        score += 1;
    }
    if snapshot(&name) {
        score -= 2;
    }
    // More parameters reason better ("27b" over "8b"), up to a point; very small models act poorly.
    if let Some(size) = name.split([':', '-', '_']).find_map(|p| p.strip_suffix('b').and_then(|n| n.parse::<f64>().ok())) {
        score += (size.min(80.0) / 20.0) as i64;
        if size < 10.0 {
            score -= 6;
        }
    }
    if let Some(context) = m.context {
        score += (context / 128_000).min(3) as i64;
    }
    score
}

/// Chooses a model from the provider's own list, or `None` when nothing on
/// it can hold a conversation. `provider` is the provider's id ("openai"),
/// `name` its name for the reason ("OpenAI"). `paid_ok` is whether the key
/// can use paid models (`Some(false)` for a free-tier key); free variants are
/// chosen only then, or when the list has nothing else.
pub fn pick(provider: &str, name: &str, models: &[ModelInfo], paid_ok: Option<bool>) -> Option<Pick> {
    let usable: Vec<&ModelInfo> = models.iter().filter(|m| is_chat(m) && m.tools != Some(false)).collect();
    let free_only = paid_ok == Some(false) && usable.iter().any(|m| m.free);
    let any_paid = usable.iter().any(|m| !m.free);
    // (ability, cheaper first, newest, version)
    type Key = (i64, i64, u64, Vec<u64>);
    let mut best: Option<(Key, &ModelInfo)> = None;
    for m in usable.into_iter().filter(|m| if free_only { m.free } else { !m.free || !any_paid }) {
        let (t, ts) = tools(m, provider);
        let (v, vs) = vision(m);
        // Tools are needed to act; a model the list says takes none is left out.
        if m.tools == Some(false) {
            continue;
        }
        let mut score = fit(m, provider);
        score += match (t, ts) {
            (true, Source::List) => 40,
            (true, _) => 30,
            _ => 0,
        };
        score += match (v, vs) {
            (true, Source::List) => 20,
            (true, _) => 15,
            _ => 0,
        };
        let key: Key = (score, -(m.price.unwrap_or(0) as i64), m.created.unwrap_or(0), version(&m.id));
        let better = match &best {
            None => true,
            Some((k, b)) => key > *k || (key == *k && (m.id.len(), &m.id) < (b.id.len(), &b.id)),
        };
        if better {
            best = Some((key, m));
        }
    }
    let (_, m) = best?;
    let (t, ts) = tools(m, provider);
    let (v, vs) = vision(m);
    Some(Pick { model: m.id.clone(), reason: reason(name, m, (t, ts), (v, vs)), tools: t, vision: v, free: m.free, reasoning: m.reasoning == Some(true) })
}

/// Words in a model's name that mark the provider's fast line.
const FAST_WORDS: &[(&str, i64)] = &[("haiku", 10), ("flash", 8), ("fast", 8), ("instant", 6), ("mini", 6), ("lite", 4), ("small", 4), ("turbo", 3)];

/// How strongly a model's name says it is the fast line.
fn fast_hint(id: &str) -> i64 {
    let name = lower(id);
    let name = name.rsplit('/').next().unwrap_or(&name).to_string();
    FAST_WORDS.iter().filter(|(w, _)| name.contains(w)).map(|(_, s)| s).sum()
}

/// The vendor part of an id ("anthropic" of "anthropic/claude-haiku-5-5", "claude" of "claude-haiku-5-5").
fn vendor(id: &str) -> String {
    let id = lower(id);
    match id.split_once('/') {
        Some((v, _)) => v.to_string(),
        None => id.split(['-', '.', ':']).next().unwrap_or("").to_string(),
    }
}

/// The fast model to pair with `strong` (Agent speed): from the same list, as
/// able as Flow needs (tools, and pictures when `strong` sees them), never a
/// free model next to a paid one, never a special-purpose or tiny one; the
/// provider's fast line first ("haiku", "flash", "mini"), the same vendor
/// first, then the cheapest, then the newest. A cheaper model counts as fast
/// when the list gives prices and it costs at most a third. None when the
/// list has no such model: then every step runs on `strong`.
pub fn pick_fast(provider: &str, models: &[ModelInfo], strong: &Pick) -> Option<Pick> {
    let strong_info = models.iter().find(|m| m.id == strong.model);
    let strong_price = strong_info.and_then(|m| m.price);
    type Key = (i64, i64, i64, u64, Vec<u64>);
    let mut best: Option<(Key, &ModelInfo)> = None;
    for m in models.iter().filter(|m| is_chat(m) && m.tools != Some(false) && m.id != strong.model && m.free == strong.free) {
        let (t, _) = tools(m, provider);
        let (v, _) = vision(m);
        if (strong.tools && !t) || (strong.vision && !v) {
            continue;
        }
        let name = lower(&m.id);
        // Very small or special models act poorly; the premium tiers are not fast.
        if ["nano", "tiny", "-pro", "-max", "-ultra", "preview", "-exp"].iter().any(|w| name.contains(w)) {
            continue;
        }
        let cheaper = matches!((m.price, strong_price), (Some(p), Some(s)) if p.saturating_mul(3) <= s);
        let hint = fast_hint(&m.id);
        if hint == 0 && !cheaper {
            continue;
        }
        let same_vendor = i64::from(vendor(&m.id) == vendor(&strong.model));
        let key: Key = (hint + 5 * i64::from(cheaper), same_vendor, -(m.price.unwrap_or(0) as i64), m.created.unwrap_or(0), version(&m.id));
        if best.as_ref().is_none_or(|(k, b)| key > *k || (key == *k && (m.id.len(), &m.id) < (b.id.len(), &b.id))) {
            best = Some((key, m));
        }
    }
    let (_, m) = best?;
    let (t, ts) = tools(m, provider);
    let (v, vs) = vision(m);
    Some(Pick { model: m.id.clone(), reason: reason("", m, (t, ts), (v, vs)), tools: t, vision: v, free: m.free, reasoning: m.reasoning == Some(true) })
}

/// A provider that names its two tiers by id (FlowShip Premium: a strong
/// one and a fast one). The strong id when the list has it and Flow can work
/// with it, and the fast id beside it when the list has it and it is as able
/// (tools, and pictures when the strong one sees them). None when the strong
/// id is not listed: then the usual choice applies.
pub fn pick_named_pair(provider: &str, name: &str, models: &[ModelInfo], paid_ok: Option<bool>, strong_id: &str, fast_id: &str) -> Option<(Pick, Option<Pick>)> {
    let only = |id: &str| models.iter().filter(|m| m.id == id).cloned().collect::<Vec<_>>();
    let strong = pick(provider, name, &only(strong_id), paid_ok)?;
    let fast = pick(provider, name, &only(fast_id), paid_ok).filter(|f| (!strong.tools || f.tools) && (!strong.vision || f.vision) && f.free == strong.free);
    Some((strong, fast))
}

/// What the key panel adds when Flow chose a pair.
pub fn pair_note(strong: &str, fast: &str) -> String {
    format!(" For quick steps Flow uses {fast}, which answers faster; it switches to {strong} to plan a task and when a step goes wrong.")
}

/// Whether a request needs planning before its first action: it names more
/// than one thing to do, or is long. One clear action ("press Submit") starts
/// on the fast model and acts in its first turn.
pub fn needs_plan(request: &str) -> bool {
    let lower = request.to_lowercase();
    let words = lower.split_whitespace().count();
    let joined = [" and ", " then ", ", ", "; ", "\n", " after ", " before ", " each ", " every ", " all "].iter().any(|j| lower.contains(j));
    words > 12 || joined
}

/// Which model a turn runs on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tier {
    Fast,
    Strong,
}

/// The rule for a task's turns (Agent speed): step turns on the fast model,
/// the strong one only where it pays: the first turn of a task that needs a
/// plan, after two failed steps in a row, and when the fast model asks for
/// help. Back on the fast model once a step succeeds. Each change of model
/// loses the prompt cache, so nothing else changes it; `switches` counts them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Steps {
    tier: Tier,
    failed_in_a_row: u32,
    pub switches: u32,
    /// One model for the task: once it moves to the strong model it stays (`Steps::one_model`).
    sticky: bool,
}

impl Steps {
    pub fn start(needs_plan: bool) -> Steps {
        Steps { tier: if needs_plan { Tier::Strong } else { Tier::Fast }, failed_in_a_row: 0, switches: 0, sticky: false }
    }

    /// One model for the whole task (Agent speed: a provider's prompt cache is per model, so
    /// every change of model reads the whole history again at full price and speed). Every turn
    /// runs on the fast model; after two failed steps in a row, or when the model asks for help,
    /// the task moves to the strong model and stays there. At most one switch a task.
    pub fn one_model() -> Steps {
        Steps { tier: Tier::Fast, failed_in_a_row: 0, switches: 0, sticky: true }
    }

    /// The model the next turn runs on.
    pub fn tier(&self) -> Tier {
        self.tier
    }

    fn set(&mut self, tier: Tier) {
        if tier != self.tier {
            self.tier = tier;
            self.switches += 1;
        }
    }

    /// After a turn: its steps in order (true for one that worked), and
    /// whether the model asked for a stronger one.
    pub fn after(&mut self, steps: &[bool], asked_for_help: bool) {
        for ok in steps {
            self.failed_in_a_row = if *ok { 0 } else { self.failed_in_a_row + 1 };
        }
        let worked = steps.iter().any(|ok| *ok);
        if asked_for_help || self.failed_in_a_row >= 2 {
            self.set(Tier::Strong);
            // The strong model gets its own count from here.
            self.failed_in_a_row = 0;
        } else if self.tier == Tier::Strong && worked && !self.sticky {
            self.set(Tier::Fast);
        }
    }
}

/// What a free tier may do with what Flow sends. The key panel shows it, with
/// a link to the free-keys guide, for every free tier it can recognize; a
/// task that moves to a free model says it too.
pub const TRAINING_NOTE: &str = "A free tier may use what you send, including what Flow reads on your screen, to train models.";
/// What the reason adds when Flow chose a free model.
pub const FREE_NOTE: &str = " It is free to use.";

fn reason(name: &str, m: &ModelInfo, (t, ts): (bool, Source), (v, vs): (bool, Source)) -> String {
    let said = |s: Source| if s == Source::List { format!("{name}'s list says so") } else { "known for this model family".to_string() };
    let free = if m.free { FREE_NOTE } else { "" };
    match (t, v) {
        (true, true) if ts == vs => format!("It uses tools and sees pictures ({}).{free}", said(ts)),
        (true, true) => format!("It uses tools ({}) and sees pictures ({}).{free}", said(ts), said(vs)),
        (true, false) => format!("It uses tools ({}). None of {name}'s models that use tools say they see pictures, so {} reads the screen as text.{free}", said(ts), "Flow"),
        (false, true) => format!("It sees pictures ({}). {name}'s list does not say which models use tools, so this one may not act well.{free}", said(vs)),
        (false, false) => format!("{name}'s list does not say which models use tools or see pictures, so Flow chose the newest model it lists. Change it if it does not act well.{free}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Notch speed: one model for the task, so the prompt cache hits from the second turn on.
    #[test]
    fn notch_speed_one_model_a_task_and_a_switch_stays() {
        let mut s = Steps::one_model();
        assert_eq!(s.tier(), Tier::Fast, "even a task that names several things starts on the one model");
        s.after(&[true, true], false);
        s.after(&[false], false);
        assert_eq!((s.tier(), s.switches), (Tier::Fast, 0), "one failure is not enough");
        s.after(&[false], false);
        assert_eq!((s.tier(), s.switches), (Tier::Strong, 1), "two failed steps in a row");
        s.after(&[true, true, true], false);
        assert_eq!((s.tier(), s.switches), (Tier::Strong, 1), "it stays on the strong model");
        let mut help = Steps::one_model();
        help.after(&[], true);
        help.after(&[true], false);
        assert_eq!((help.tier(), help.switches), (Tier::Strong, 1), "think_harder moves it once, for good");
    }

    fn ids(list: &[&str]) -> Vec<ModelInfo> {
        list.iter().map(|id| ModelInfo::named(id)).collect()
    }

    /// Recorded from Anthropic's /v1/models (ids, capabilities, release dates).
    fn anthropic() -> Vec<ModelInfo> {
        [
            ("claude-fable-5-2", 20261020),
            ("claude-opus-5-5", 20261001),
            ("claude-sonnet-5-5", 20260915),
            ("claude-haiku-5-5", 20260901),
            ("claude-opus-5", 20260601),
            ("claude-opus-4-8", 20260301),
            ("claude-sonnet-4-6", 20260110),
            ("claude-haiku-4-5", 20251015),
        ]
        .iter()
        .map(|(id, created)| ModelInfo { id: id.to_string(), vision: Some(true), created: Some(*created), context: Some(1_000_000), ..ModelInfo::default() })
        .collect()
    }

    #[test]
    fn model_pick_anthropic_takes_the_current_opus() {
        let p = pick("anthropic", "Anthropic", &anthropic(), None).unwrap();
        assert_eq!(p.model, "claude-opus-5-5");
        assert!(p.tools && p.vision);
        assert!(p.reason.starts_with("It uses tools (known for this model family) and sees pictures (Anthropic's list says so)."), "{}", p.reason);
        // An older key's list without the newest Opus: the newest Opus it has.
        let older: Vec<ModelInfo> = anthropic().into_iter().filter(|m| m.id != "claude-opus-5-5" && m.id != "claude-opus-5").collect();
        assert_eq!(pick("anthropic", "Anthropic", &older, None).unwrap().model, "claude-opus-4-8");
    }

    #[test]
    fn model_pick_openai_takes_a_general_model_not_a_snapshot_or_special_one() {
        // Recorded from OpenAI's /v1/models: ids and created times only.
        let list: Vec<ModelInfo> = [
            ("gpt-6.2-sol", 1_790_000_000),
            ("gpt-6.2-sol-mini", 1_790_000_000),
            ("gpt-6.2-sol-2026-09-30", 1_790_000_000),
            ("gpt-4.1", 1_744_000_000),
            ("gpt-4o-realtime-preview", 1_730_000_000),
            ("gpt-image-1", 1_745_000_000),
            ("text-embedding-3-large", 1_705_000_000),
            ("whisper-1", 1_677_000_000),
            ("gpt-3.5-turbo-instruct", 1_692_000_000),
            ("tts-1-hd", 1_699_000_000),
            ("omni-moderation-latest", 1_731_000_000),
        ]
        .iter()
        .map(|(id, c)| ModelInfo { id: id.to_string(), created: Some(*c), ..ModelInfo::default() })
        .collect();
        let p = pick("openai", "OpenAI", &list, None).unwrap();
        assert_eq!(p.model, "gpt-6.2-sol");
        assert!(p.reason.contains("known for this model family"));
    }

    #[test]
    fn model_pick_openrouter_believes_its_list_and_chooses_free_only_for_a_free_key() {
        // Recorded from OpenRouter's /api/v1/models: supported_parameters, input_modalities, and pricing.
        let m = |id: &str, tools: bool, vision: bool, free: bool, price: u64| ModelInfo {
            id: id.into(),
            tools: Some(tools),
            vision: Some(vision),
            free,
            price: Some(price),
            created: Some(1_780_000_000),
            ..ModelInfo::default()
        };
        let list = vec![
            m("nvidia/nemotron-3.5-super-vl:free", true, true, true, 0),
            m("google/gemma-4-31b-it:free", true, true, true, 0),
            m("meta-llama/llama-3.2-3b-instruct:free", true, true, true, 0),
            m("deepseek/deepseek-r2:free", false, false, true, 0),
            m("anthropic/claude-opus-5-5", true, true, false, 24_000),
            m("openai/gpt-6.2-sol", true, true, false, 12_000),
            m("openai/gpt-6.2-sol-pro", true, true, false, 120_000),
        ];
        // A key that can pay: the strongest able model, never a free one, never the premium tier.
        for paid_ok in [None, Some(true)] {
            let p = pick("openrouter", "OpenRouter", &list, paid_ok).unwrap();
            assert!(["anthropic/claude-opus-5-5", "openai/gpt-6.2-sol"].contains(&p.model.as_str()), "{}", p.model);
            assert!(!p.free && !p.reason.contains("free"));
        }
        // A free-tier key: a free model, and the user is told about training.
        let p = pick("openrouter", "OpenRouter", &list, Some(false)).unwrap();
        assert!(p.model.ends_with(":free") && p.tools && p.vision, "{}", p.model);
        assert_ne!(p.model, "meta-llama/llama-3.2-3b-instruct:free", "a tiny model is not chosen over able ones");
        // The reason says it is free and names no repository path: the key panel shows the training note with a link to the guide.
        assert!(p.reason.contains("OpenRouter's list says so") && p.reason.ends_with(FREE_NOTE) && !p.reason.contains("docs/"), "{}", p.reason);
        // Among equally able models, the cheaper one.
        let twins = vec![m("a/model-x", true, true, false, 30_000), m("b/model-y", true, true, false, 10_000)];
        assert_eq!(pick("openrouter", "OpenRouter", &twins, None).unwrap().model, "b/model-y");
        // A model the list says takes no tools is never chosen.
        assert_eq!(pick("openrouter", "OpenRouter", &[m("deepseek/deepseek-r2:free", false, false, true, 0)], None), None);
    }

    #[test]
    fn model_pick_never_takes_a_special_purpose_or_premium_variant() {
        let list: Vec<ModelInfo> = [("gpt-6.2-sol", 1_790_000_000), ("gpt-6.3-sol-pro", 1_795_000_000), ("gpt-6.3-sol-codex", 1_795_000_000), ("gpt-6.3-search", 1_795_000_000)]
            .iter()
            .map(|(id, c)| ModelInfo { id: id.to_string(), created: Some(*c), ..ModelInfo::default() })
            .collect();
        assert_eq!(pick("openai", "OpenAI", &list, None).unwrap().model, "gpt-6.2-sol");
        // A math variant is never chosen, even newer, larger, and said by the list to use tools and see pictures.
        let able = |id: &str, created: u64| ModelInfo { id: id.into(), tools: Some(true), vision: Some(true), created: Some(created), context: Some(262_144), ..ModelInfo::default() };
        let qwen = vec![able("qwen/qwen3.9-math-72b", 1_800_000_000), able("qwen/qwen3.8-27b", 1_780_000_000), able("deepseek/deepseek-math-v3", 1_800_000_000)];
        for provider in ["openrouter", "groq", "custom"] {
            assert_eq!(pick(provider, "P", &qwen, None).unwrap().model, "qwen/qwen3.8-27b", "{provider}");
        }
        assert_eq!(pick("custom", "P", &qwen[..1], None), None, "a list of only math variants has nothing to choose");
        // Ollama's ":latest" tag is not "newest".
        let local = ids(&["qwen3.8:27b", "qwen3.8:latest"]);
        assert_eq!(pick("custom", "localhost:11434", &local, None).unwrap().model, "qwen3.8:27b");
    }

    #[test]
    fn model_pick_google_takes_flash_and_skips_gemma_and_media_models() {
        // Recorded from Gemini's OpenAI-compatible /models: ids only.
        let list = ids(&[
            "gemini-3.8-flash",
            "gemini-3.8-flash-lite",
            "gemini-3.8-pro-preview",
            "gemini-4-hydrogen-preview",
            "gemini-flash-latest",
            "gemini-3.8-flash-image",
            "gemini-3.8-flash-native-audio",
            "gemini-embedding-001",
            "gemma-4-31b-it",
            "imagen-4.0-generate-001",
        ]);
        let p = pick("google", "Google Gemini", &list, None).unwrap();
        assert!(["gemini-3.8-flash", "gemini-flash-latest"].contains(&p.model.as_str()), "{}", p.model);
        assert!(p.tools && p.vision);
    }

    #[test]
    fn model_pick_groq_prefers_a_model_that_also_sees() {
        // Recorded from Groq's /openai/v1/models: ids, created, context_window.
        let m = |id: &str, ctx: u64| ModelInfo { id: id.into(), context: Some(ctx), created: Some(1_760_000_000), ..ModelInfo::default() };
        let list = vec![
            m("qwen/qwen3.8-27b", 131_072),
            m("meta-llama/llama-4-maverick-17b-128e-instruct", 131_072),
            m("llama-3.3-70b-versatile", 131_072),
            m("openai/gpt-oss-120b", 131_072),
            m("whisper-large-v3", 448),
            m("meta-llama/llama-guard-4-12b", 131_072),
            m("groq/compound", 131_072),
            m("playai-tts", 8_192),
        ];
        let p = pick("groq", "Groq", &list, None).unwrap();
        assert!(list.iter().any(|x| x.id == p.model), "never a name the list does not have");
        assert!(p.tools && p.vision, "{} should see pictures", p.model);
    }

    #[test]
    fn model_pick_a_local_server_with_unknown_models_still_gets_a_choice() {
        // Recorded from Ollama's /v1/models.
        let list = ids(&["qwen3.8:27b", "qwen3.8:8b", "nomic-embed-text:latest", "gemma4:12b", "llava:7b"]);
        let p = pick("custom", "localhost:11434", &list, None).unwrap();
        assert!(p.model == "gemma4:12b" || p.model.starts_with("qwen3.8"), "{}", p.model);
        // Names Flow knows nothing about: the newest listed, said plainly.
        let unknown = vec![ModelInfo { id: "acme-one".into(), created: Some(10), ..ModelInfo::default() }, ModelInfo { id: "acme-two".into(), created: Some(20), ..ModelInfo::default() }];
        let p = pick("custom", "llm.example.com", &unknown, None).unwrap();
        assert_eq!(p.model, "acme-two");
        assert!(p.reason.contains("does not say which models use tools"));
        assert_eq!(pick("custom", "x", &ids(&["text-embedding-3-small", "whisper-1"]), None), None);
        assert_eq!(pick("custom", "x", &[], None), None);
    }

    #[test]
    fn model_pick_never_invents_a_name_and_always_gives_a_reason() {
        for list in [anthropic(), ids(&["gpt-4.1", "gpt-4.1-mini"]), ids(&["mistral-medium-latest", "mistral-small-latest", "pixtral-large-latest", "mistral-embed"])] {
            let p = pick("x", "X", &list, None).unwrap();
            assert!(list.iter().any(|m| m.id == p.model));
            assert!(!p.reason.is_empty() && p.reason.ends_with('.') && !p.reason.contains('\u{2014}'));
        }
        assert_eq!(version("gpt-4.1-2025-04-14"), vec![4, 1]);
        assert_eq!(version("claude-opus-5-5"), vec![5, 5]);
        assert!(snapshot("gpt-4.1-2025-04-14") && snapshot("claude-sonnet-4-20250514") && snapshot("gemini-embedding-001") && !snapshot("claude-opus-5-5"));
    }

    /// Agent speed: a fast model next to the strong one, from the same list,
    /// as able as Flow needs.
    #[test]
    fn speed_pair_fast_and_strong_from_each_list() {
        let strong = pick("anthropic", "Anthropic", &anthropic(), None).unwrap();
        let fast = pick_fast("anthropic", &anthropic(), &strong).unwrap();
        assert_eq!((strong.model.as_str(), fast.model.as_str()), ("claude-opus-5-5", "claude-haiku-5-5"));
        assert!(fast.tools && fast.vision);
        // OpenAI: the mini of the same line, never the nano or a snapshot of the strong one.
        let openai: Vec<ModelInfo> = ["gpt-6.2-sol", "gpt-6.2-sol-mini", "gpt-6.2-sol-nano", "gpt-6.2-sol-2026-09-30"]
            .iter()
            .map(|id| ModelInfo { id: id.to_string(), created: Some(1_790_000_000), ..ModelInfo::default() })
            .collect();
        let strong = pick("openai", "OpenAI", &openai, None).unwrap();
        assert_eq!(pick_fast("openai", &openai, &strong).unwrap().model, "gpt-6.2-sol-mini");
        // OpenRouter: by price when the list gives it; a paid strong model never gets a free fast one.
        let m = |id: &str, vision: bool, free: bool, price: u64| ModelInfo {
            id: id.into(),
            tools: Some(true),
            vision: Some(vision),
            free,
            price: Some(price),
            created: Some(1_780_000_000),
            ..ModelInfo::default()
        };
        let router = vec![
            m("anthropic/claude-opus-5-5", true, false, 24_000),
            m("anthropic/claude-haiku-5-5", true, false, 600),
            m("z-ai/glm-5-text", false, false, 300),
            m("nvidia/nemotron-3.5-super-vl:free", true, true, 0),
        ];
        let strong = pick("openrouter", "OpenRouter", &router, None).unwrap();
        let fast = pick_fast("openrouter", &router, &strong).unwrap();
        assert_eq!(fast.model, "anthropic/claude-haiku-5-5", "able (pictures), paid like the strong one, cheaper");
        // Premium names its two tiers by id (Flagship, the strong one; Clipper, the fast one), in either order on the list.
        let premium = vec![ModelInfo::named("flow-clipper"), ModelInfo::named("flow-flagship")];
        let (strong, fast) = pick_named_pair("premium", "FlowShip Premium", &premium, None, "flow-flagship", "flow-clipper").unwrap();
        assert_eq!(strong.model, "flow-flagship");
        assert_eq!(fast.unwrap().model, "flow-clipper");
        // Only the strong one listed: every step on it. The strong one missing: the usual choice applies.
        let one = vec![ModelInfo::named("flow-flagship")];
        assert_eq!(pick_named_pair("premium", "FlowShip Premium", &one, None, "flow-flagship", "flow-clipper").unwrap().1, None);
        assert_eq!(pick_named_pair("premium", "FlowShip Premium", &ids(&["flow-clipper"]), None, "flow-flagship", "flow-clipper"), None);
        // An id the pair does not name is ignored: never the strong one, never the fast one.
        let odd = ids(&["flow-schooner", "flow-flagship"]);
        let (strong, fast) = pick_named_pair("premium", "FlowShip Premium", &odd, None, "flow-flagship", "flow-clipper").unwrap();
        assert_eq!((strong.model.as_str(), fast), ("flow-flagship", None));
        assert_eq!(pick_named_pair("premium", "FlowShip Premium", &ids(&["flow-schooner"]), None, "flow-flagship", "flow-clipper"), None);
        // No fast line: every step runs on the strong model.
        let groq = ids(&["qwen/qwen3.8-27b", "llama-3.3-70b-versatile"]);
        let strong = pick("groq", "Groq", &groq, None).unwrap();
        assert_eq!(pick_fast("groq", &groq, &strong), None);
        assert_eq!(pick_fast("x", &ids(&["only-one"]), &pick("x", "X", &ids(&["only-one"]), None).unwrap()), None);
        assert!(pair_note("claude-opus-5-5", "claude-haiku-5-5").contains("For quick steps Flow uses claude-haiku-5-5"));
    }

    /// Agent speed: step turns on the fast model; the strong one for the first
    /// turn of a task that needs a plan, after two failed steps in a row, and
    /// when the fast model asks; back once a step works; no other switches.
    #[test]
    fn speed_pair_escalation_rule() {
        assert!(!needs_plan("Press the Submit button"));
        assert!(!needs_plan("click Next"));
        assert!(needs_plan("Open my email and reply to Sam, then archive it"));
        assert!(needs_plan("do problems 1 to 12 on the practice page and check each answer before you submit"));
        let mut s = Steps::start(false);
        assert_eq!(s.tier(), Tier::Fast);
        s.after(&[true, true], false);
        s.after(&[false], false);
        assert_eq!(s.tier(), Tier::Fast, "one failure is not enough");
        s.after(&[false], false);
        assert_eq!(s.tier(), Tier::Strong, "two failed steps in a row");
        s.after(&[false], false);
        assert_eq!(s.tier(), Tier::Strong, "the strong model keeps the task while it fails");
        s.after(&[true], false);
        assert_eq!(s.tier(), Tier::Fast, "back once a step works");
        s.after(&[], true);
        assert_eq!(s.tier(), Tier::Strong, "the fast model asked for help");
        assert_eq!(s.switches, 3);
        // A task that needs a plan starts strong, then steps on the fast model.
        let mut p = Steps::start(true);
        assert_eq!(p.tier(), Tier::Strong);
        p.after(&[true], false);
        assert_eq!((p.tier(), p.switches), (Tier::Fast, 1));
        // Failures split by a success do not add up.
        let mut f = Steps::start(false);
        f.after(&[false, true, false], false);
        assert_eq!(f.tier(), Tier::Fast);
    }
}
