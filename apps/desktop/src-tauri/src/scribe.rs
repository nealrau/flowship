//! Raw recognizer text in, the text FlowShip inserts out.
//!
//! `flowship_core::process` does the deterministic work (natural edits,
//! dictionary, names from context, snippets, Prompt Mode's layout, style,
//! cursor fit), in a few milliseconds.
//!
//! Speed comes first: the text is in the app about a second after the stop.
//! - Medium cleanup: the on-device model polishes the text only when it can
//!   finish by `DICTATION_TARGET` after the stop, judged from how fast it has
//!   been on this Mac (`Speed`); the worker stops at that time too. Otherwise,
//!   and when its text drops or adds words (`flowship_core::faithful`), the
//!   rules' text goes in.
//! - Prompt Mode: the rules lay the prompt out at once, in the shape the target
//!   assistant reads best (`flowship_core::prompt::shape`). With Prompt Mode
//!   refinement on Cloud, the person's provider shapes that one dictation's
//!   words within `CLOUD_BUDGET` of the stop (`crate::refine`), held to the same
//!   checks; the rules' prompt is used when it is late or refused.
//!
//! Every text ends at the output gate (`flowship_core::gate::final_text`): no
//! prompt delimiter or template token reaches the person's app.

use crate::settings::{CleanupLevel, Settings, StyleTone};
use flowship_core::{Agent, AppKind, Cleanup, Context, DictEntry, Known, Lexicon, Options, Snippet, Stage, classify, faithful, gate, process, prompt};
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// A dictation's text is in the app this long after the stop.
pub const DICTATION_TARGET: Duration = Duration::from_millis(1000);
/// Prompt Mode's cloud shaping must answer within this long of the stop.
pub const CLOUD_BUDGET: Duration = Duration::from_millis(2500);
/// Kept for the steps after the model (the rules again, the insertion).
const AFTER_MODEL: Duration = Duration::from_millis(60);

/// How fast the on-device model polishes on this Mac: a fixed start and a time per character it writes,
/// learned from each polish (starting from Qwen3 4B on an M-series Mac, measured in the benchmarks).
pub struct Speed {
    /// Microseconds per character written.
    per_char_us: AtomicU64,
}

impl Speed {
    /// Reading the request and setting up, before the first character.
    const START_MS: u64 = 150;
    const INITIAL_PER_CHAR_US: u64 = 5_500;

    pub const fn new() -> Speed {
        Speed { per_char_us: AtomicU64::new(Speed::INITIAL_PER_CHAR_US) }
    }

    /// How long polishing `chars` characters is likely to take.
    pub fn predict(&self, chars: usize) -> Duration {
        Duration::from_millis(Speed::START_MS + chars as u64 * self.per_char_us.load(Ordering::Relaxed) / 1000)
    }

    /// Learns from a polish that wrote `chars` characters in `ms` milliseconds (a moving average, bounded).
    pub fn learn(&self, chars: usize, ms: u64) {
        if chars < 20 {
            return;
        }
        let seen = (ms.saturating_sub(Speed::START_MS) * 1000 / chars as u64).clamp(1_000, 40_000);
        let before = self.per_char_us.load(Ordering::Relaxed);
        self.per_char_us.store((before * 7 + seen * 3) / 10, Ordering::Relaxed);
    }
}

impl Default for Speed {
    fn default() -> Speed {
        Speed::new()
    }
}

static SPEED: Speed = Speed::new();

/// Everything decided about one dictation before its text is processed.
#[derive(Clone, Debug)]
pub struct Plan {
    pub opts: Options,
    pub ctx: Context,
    pub kind: Option<AppKind>,
    pub prompt_mode: bool,
    /// In Prompt Mode, the assistant the prompt is for (Claude, Codex, ChatGPT...), which shapes it.
    pub agent: Agent,
    /// Medium cleanup by the on-device model (outside Prompt Mode).
    pub polish: bool,
    /// Prompt Mode refinement in the cloud: the words of this dictation go to the person's provider.
    pub cloud: bool,
    pub tone: Option<StyleTone>,
    pub app_name: Option<String>,
}

/// Where the text is going, as far as FlowShip can tell.
#[derive(Clone, Debug, Default)]
pub struct Target<'a> {
    pub app_id: &'a str,
    pub app_name: &'a str,
    pub window_title: &'a str,
    pub url: Option<&'a str>,
    pub names: Vec<String>,
    pub before_cursor: String,
    pub after_cursor: String,
    /// What Flow knows from this Mac (D83), and the words that are not names.
    pub known: Arc<Vec<Known>>,
    pub lexicon: Option<Arc<Lexicon>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Processed {
    pub text: String,
    pub edits: Vec<String>,
    /// What the bubble tells the person when they chose Medium cleanup and it could not run, so Light was used
    /// instead (`fallback_notice`). None when nothing needs saying.
    pub notice: Option<&'static str>,
    /// The text after each step that changed it, from what was heard to `text`
    /// (for the live transcript).
    pub stages: Vec<Stage>,
    /// What made the text, for the log: "rules", "polish", "prompt mode", "prompt mode cloud".
    pub how: &'static str,
}

/// The bubble's words when Medium cleanup could not run and the text was cleaned the Light way instead.
pub const LIGHT_TOO_LONG: &str = "Inserted with Light cleanup. This was too long for Medium.";
pub const LIGHT_TOO_SLOW: &str = "Inserted with Light cleanup. Medium took too long.";
pub const LIGHT_NO_MEDIUM: &str = "Inserted with Light cleanup. Medium could not run.";

/// What to tell the person when the on-device model could not clean a dictation (`error` is what `llm::request`
/// gave). None when the model ran and its answer was judged unsafe (the safeguards of D90 and of the worker work
/// as designed and the text is cleaned the Light way without a word); a failure to run is never silent.
pub fn fallback_notice(error: &str) -> Option<&'static str> {
    if crate::llm::too_long_message(error).is_some() {
        Some(LIGHT_TOO_LONG)
    } else if error.starts_with("invalid_output") {
        None
    } else if crate::llm::timed_out(error) {
        Some(LIGHT_TOO_SLOW)
    } else {
        Some(LIGHT_NO_MEDIUM)
    }
}

pub fn app_kind(settings: &Settings, app_id: &str, title: &str, url: Option<&str>) -> Option<AppKind> {
    settings.smart_mode.then(|| classify(app_id, title, url))
}

/// The label the bubble shows when Smart mode changes behavior ("prompt", "code").
pub fn smart_label(settings: &Settings, kind: Option<AppKind>) -> Option<String> {
    let kind = kind?;
    if kind == AppKind::AiChat && !settings.prompt_mode {
        return None;
    }
    kind.mode_label().map(str::to_string)
}

/// The writing style for a dictation. Without Smart mode the "other" style applies everywhere.
pub fn tone_for(settings: &Settings, kind: Option<AppKind>) -> Option<StyleTone> {
    match kind {
        Some(k) => settings.styles.for_category(k.style_category()),
        None if settings.smart_mode => None,
        None => Some(settings.styles.other),
    }
}

/// `llm_available`: Flow's on-device model can run. `provider_ready`: a provider key or Premium is set up.
pub fn plan(settings: &Settings, dictionary: Vec<DictEntry>, snippets: Vec<Snippet>, target: Target<'_>, llm_available: bool, provider_ready: bool) -> Plan {
    let kind = app_kind(settings, target.app_id, target.window_title, target.url);
    let prompt_mode = settings.smart_mode && settings.prompt_mode && kind == Some(AppKind::AiChat);
    // An AI chat app with Prompt Mode off: no prompt shaping, and no style either.
    let effective_kind = if kind == Some(AppKind::AiChat) && !prompt_mode { None } else { kind };
    let tone = if kind == Some(AppKind::AiChat) { None } else { tone_for(settings, kind) };
    let agent = if prompt_mode { prompt::agent_for(target.app_id, target.window_title, target.url) } else { Agent::Other };
    let opts = Options {
        cleanup: settings.cleanup.core(),
        backtrack: settings.backtrack,
        spoken_formatting: settings.spoken_formatting,
        dictionary,
        snippets,
        tone: tone.map(StyleTone::core),
        smart: settings.smart_mode,
        app_kind: effective_kind,
        prompt_agent: agent,
    };
    let ctx = Context {
        names: if settings.smart_mode { target.names } else { Vec::new() },
        before_cursor: target.before_cursor,
        after_cursor: target.after_cursor,
        known: target.known,
        lexicon: target.lexicon,
    };
    // Prompt Mode's layout comes from the rules (instant) or the cloud; the on-device model was measured slower than
    // the person should wait and less faithful than the rules for it (CHANGELOG, docs/prompt-mode.md).
    let polish = llm_available && settings.polish_enabled() && settings.cleanup == CleanupLevel::Medium && !prompt_mode;
    let cloud = prompt_mode && settings.cleanup != CleanupLevel::None && settings.prompt_refinement.cloud(provider_ready);
    let app_name = Some(target.app_name.trim().to_string()).filter(|n| !n.is_empty());
    Plan { opts, ctx, kind, prompt_mode, agent, polish, cloud, tone, app_name }
}

/// Deterministic processing only, through the output gate.
pub fn deterministic(raw: &str, plan: &Plan) -> Processed {
    let out = process(raw, &plan.opts, &plan.ctx);
    let how = if plan.prompt_mode { "prompt mode" } else { "rules" };
    let mut processed = Processed { text: out.text, edits: out.edits.into_iter().map(str::to_string).collect(), notice: None, stages: out.stages, how };
    gated(&mut processed);
    processed
}

/// The output gate on a result: its text, and the last stage the live transcript shows.
fn gated(p: &mut Processed) {
    let text = gate::final_text(&p.text);
    if text != p.text {
        log::warn!("the output gate removed prompt delimiters or template tokens from a dictation");
        p.text = text.clone();
        if p.stages.last().is_some_and(|s| s.text != text) {
            p.stages.push(Stage { kind: "cursor fit", text });
        }
    }
}

/// The cleaned text the models work from: the rules without snippets, style, prompt layout or cursor fitting.
fn base(raw: &str, plan: &Plan) -> flowship_core::Output {
    let base_opts = Options { snippets: Vec::new(), tone: None, app_kind: None, ..plan.opts.clone() };
    let base_ctx = Context { names: plan.ctx.names.clone(), known: plan.ctx.known.clone(), lexicon: plan.ctx.lexicon.clone(), ..Default::default() };
    process(raw, &base_opts, &base_ctx)
}

/// What is left of `target` after the stop, less the time the steps after the model need.
fn left(stopped: Instant, target: Duration) -> Duration {
    target.saturating_sub(stopped.elapsed()).saturating_sub(AFTER_MODEL)
}

/// Full processing: the cloud's prompt or the on-device polish when the plan allows it and there is time, the
/// rules' text otherwise. `stopped` is when the person stopped speaking.
pub async fn run(app: &tauri::AppHandle, models_dir: &std::path::Path, raw: &str, plan: &Plan, stopped: Instant) -> Processed {
    let fallback = deterministic(raw, plan);
    if fallback.text.trim().is_empty() {
        return fallback;
    }
    if plan.prompt_mode {
        if plan.cloud {
            return cloud_prompt(app, raw, plan, stopped, fallback).await;
        }
        log::info!("prompt mode: a {} request for {}, laid out by the rules", prompt::kind_of(&fallback.text, plan.agent).id(), plan.agent.id());
        return fallback;
    }
    if plan.polish {
        return polish(models_dir, raw, plan, stopped, fallback).await;
    }
    fallback
}

/// Prompt Mode with cloud refinement (`crate::refine`): the provider's prompt when it comes in time and keeps
/// every detail, in the target's layout; the rules' prompt otherwise.
async fn cloud_prompt(app: &tauri::AppHandle, raw: &str, plan: &Plan, stopped: Instant, fallback: Processed) -> Processed {
    let base = base(raw, plan);
    let kind = prompt::kind_of(&base.text, plan.agent);
    // One or two short sentences go as said: there is nothing to lay out, and no reason to wait.
    if prompt::is_short(&base.text) {
        log::info!("prompt mode: a short {} request for {}, sent as said", kind.id(), plan.agent.id());
        return fallback;
    }
    let budget = left(stopped, CLOUD_BUDGET);
    let asked = Instant::now();
    let answer = crate::refine::shape(app, &base.text, kind, plan.agent, budget).await;
    let ms = asked.elapsed().as_millis();
    let (text, label) = match answer {
        Ok(a) => a,
        Err(e) => {
            log::info!("prompt mode: a {} request for {}; the cloud did not shape it ({e}) after {ms} ms, so the rules laid it out", kind.id(), plan.agent.id());
            return fallback;
        }
    };
    let shaped = gate::final_text(text.trim());
    if let Err(refusal) = faithful::check_prompt(&shaped, &base.text, plan.agent) {
        log::info!("prompt mode: the cloud prompt was refused ({}); the rules laid it out", refusal.reason());
        return fallback;
    }
    log::info!("prompt mode: a {} request for {}, shaped on {label} in {ms} ms", kind.id(), plan.agent.id());
    after_model(&base, shaped, plan, "prompt mode cloud")
}

/// Medium cleanup on the on-device model, when it can finish in time.
async fn polish(models_dir: &std::path::Path, raw: &str, plan: &Plan, stopped: Instant, fallback: Processed) -> Processed {
    let base = base(raw, plan);
    let budget = left(stopped, DICTATION_TARGET);
    let predicted = SPEED.predict(base.text.chars().count());
    if predicted > budget {
        // Too long to polish in time: the rules' text goes in now. Not a failure, so the bubble says nothing.
        log::info!("polish skipped: about {} ms of work, {} ms left before the target; using the rules' text", predicted.as_millis(), budget.as_millis());
        let mut out = fallback;
        out.edits.push("light for speed".into());
        return out;
    }

    let mut names: Vec<String> = plan.ctx.names.clone();
    // Known names the text mentions, so the model keeps their spelling (D83).
    for k in flowship_core::known::mentions(&base.text, &plan.ctx.known, plan.ctx.lexicon.as_deref()) {
        if !names.iter().any(|n| n.eq_ignore_ascii_case(&k.name)) {
            names.push(k.name.clone());
        }
    }
    for d in &plan.opts.dictionary {
        if !names.iter().any(|n| n.eq_ignore_ascii_case(&d.term)) {
            names.push(d.term.clone());
        }
    }
    names.truncate(30);
    let budget_ms = budget.as_millis() as u64;
    let params = json!({
        "text": base.text,
        "appName": plan.app_name,
        "names": names,
        "tone": plan.tone.map(StyleTone::id),
        // The worker stops writing at the same time, so a late answer never holds up the next dictation.
        "timeoutMs": budget_ms,
    });
    let asked = Instant::now();
    let answer =
        tokio::time::timeout(budget, crate::llm::request(models_dir, "llm.polish", params, budget)).await.unwrap_or_else(|_| Err("the on-device model did not answer llm.polish in time".into()));
    let polished = match answer {
        Ok(v) => {
            let text = v.get("text").and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty()).map(str::to_string);
            if let Some(t) = &text {
                SPEED.learn(t.chars().count(), v.get("latencyMs").and_then(Value::as_u64).unwrap_or(asked.elapsed().as_millis() as u64));
            }
            text
        }
        Err(e) => {
            log::info!("polish skipped ({e}); using the deterministic text");
            // Medium cleanup was chosen and could not run: Light is used, and the bubble says so.
            let notice = fallback_notice(&e).filter(|_| plan.opts.cleanup == Cleanup::Medium);
            return Processed { notice, ..fallback };
        }
    };
    let Some(polished) = polished else { return fallback };
    let polished = gate::final_text(&polished);
    // A polish that lost words the speaker said after a correction changed the meaning ("Hey Colin, never mind,
    // Leo, meeting is at 4am" is not "Hey Leo, meeting."), and one that summarized, shortened or added words is
    // not what was said: the rules' text is safer (D90).
    if !flowship_core::edits::polish_keeps_meaning(&polished, &base.text) {
        log::info!("polish dropped words the speaker meant; using the deterministic text");
        return fallback;
    }
    if let Err(refusal) = faithful::check_polish(&polished, &base.text) {
        log::info!("polish refused ({}); using the deterministic text", refusal.reason());
        return fallback;
    }
    log::info!("polish: {} characters in {} ms", polished.chars().count(), asked.elapsed().as_millis());
    after_model(&base, polished, plan, "polish")
}

/// The model's text through the rules that must still hold after it (dictionary spellings, snippets, the cursor
/// fit) and the output gate, with the stages from what was heard to what goes in.
fn after_model(base: &flowship_core::Output, model_text: String, plan: &Plan, how: &'static str) -> Processed {
    let post_opts = Options {
        cleanup: Cleanup::None,
        backtrack: false,
        spoken_formatting: false,
        dictionary: plan.opts.dictionary.clone(),
        snippets: plan.opts.snippets.clone(),
        tone: None,
        smart: false,
        app_kind: None,
        prompt_agent: Agent::Other,
    };
    let post = process(&model_text, &post_opts, &plan.ctx);
    let label = if plan.prompt_mode { "prompt mode" } else { "polish" };
    let mut edits: Vec<String> = base.edits.iter().map(|e| e.to_string()).collect();
    edits.push(label.into());
    for e in post.edits {
        if !edits.iter().any(|x| x == e) {
            edits.push(e.to_string());
        }
    }
    // The stages: the rules before the model, the model's text, then the rules after it.
    let mut stages = base.stages.clone();
    for stage in std::iter::once(Stage { kind: label, text: model_text.clone() }).chain(post.stages.iter().skip(1).cloned()) {
        if stages.last().is_none_or(|s| s.text != stage.text) {
            stages.push(stage);
        }
    }
    if stages.last().is_none_or(|s| s.text != post.text) {
        stages.push(Stage { kind: "cursor fit", text: post.text.clone() });
    }
    let mut out = Processed { text: post.text, edits, notice: None, stages, how };
    gated(&mut out);
    out
}

/// Finds the text FlowShip inserted inside the field's current text, given the
/// text that was before and after the cursor at insertion time. Returns None
/// when the surrounding text changed too much to tell.
pub fn inserted_region<'a>(now: &'a str, before: &str, after: &str) -> Option<&'a str> {
    let start = if now.starts_with(before) {
        before.len()
    } else if before.chars().count() >= 8 {
        now.find(before)? + before.len()
    } else {
        return None;
    };
    let rest = &now[start..];
    let end = if after.is_empty() {
        rest.len()
    } else if rest.ends_with(after) {
        rest.len() - after.len()
    } else if after.chars().count() >= 8 {
        rest.find(after)?
    } else {
        return None;
    };
    Some(&rest[..end])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;

    fn target<'a>(app_id: &'a str, title: &'a str) -> Target<'a> {
        Target { app_id, app_name: "App", window_title: title, ..Default::default() }
    }

    #[test]
    fn plans_follow_the_app() {
        let s = Settings { polish_model: crate::llm::QWEN3_4B.into(), cleanup: CleanupLevel::Light, ..Settings::default() };
        let slack = plan(&s, vec![], vec![], target("com.tinyspeck.slackmacgap", "Slack"), true, false);
        assert_eq!(slack.kind, Some(AppKind::WorkChat));
        assert_eq!(slack.tone, Some(StyleTone::Formal));
        assert!(!slack.polish, "light cleanup never polishes outside Prompt Mode");

        let chat = plan(&s, vec![], vec![], target("com.openai.chat", "ChatGPT"), true, false);
        assert!(chat.prompt_mode);
        assert_eq!(chat.agent, Agent::ChatGpt);
        assert_eq!(chat.opts.prompt_agent, Agent::ChatGpt);
        assert!(!chat.polish, "Prompt Mode is laid out by the rules or the cloud, never the slow on-device rewrite");
        assert!(!chat.cloud, "no key and no Premium: on this Mac");
        assert_eq!(chat.tone, None);
        // Cloud refinement follows the setting: Auto and Cloud use the provider when one is set up.
        assert!(plan(&s, vec![], vec![], target("com.openai.chat", "ChatGPT"), true, true).cloud);
        let on_device = Settings { prompt_refinement: crate::settings::PromptRefinement::OnDevice, ..s.clone() };
        assert!(!plan(&on_device, vec![], vec![], target("com.openai.chat", "ChatGPT"), true, true).cloud, "On device keeps the words on this Mac");
        let cloud = Settings { prompt_refinement: crate::settings::PromptRefinement::Cloud, ..s.clone() };
        assert!(!plan(&cloud, vec![], vec![], target("com.openai.chat", "ChatGPT"), true, false).cloud, "Cloud with no provider: on this Mac");
        assert!(!plan(&s, vec![], vec![], target("com.apple.mail", "Inbox"), true, true).cloud, "only Prompt Mode ever goes to the cloud");
        assert_eq!(smart_label(&s, chat.kind).as_deref(), Some("prompt"));

        let no_prompt = Settings { prompt_mode: false, ..s.clone() };
        let chat_off = plan(&no_prompt, vec![], vec![], target("com.openai.chat", "ChatGPT"), true, false);
        assert!(!chat_off.prompt_mode);
        assert_eq!(chat_off.agent, Agent::Other);
        assert_eq!(chat_off.opts.app_kind, None);
        assert_eq!(smart_label(&no_prompt, chat_off.kind), None);

        let medium = Settings { cleanup: CleanupLevel::Medium, ..s.clone() };
        assert!(plan(&medium, vec![], vec![], target("com.apple.mail", "Inbox"), true, false).polish);
        assert!(!plan(&medium, vec![], vec![], target("com.apple.mail", "Inbox"), false, false).polish, "no model, no polish");
        let off = Settings { cleanup: CleanupLevel::Medium, polish_model: "off".into(), ..Settings::default() };
        assert!(!plan(&off, vec![], vec![], target("com.apple.mail", "Inbox"), true, false).polish);
    }

    #[test]
    fn prompt_mode_picks_the_agent_and_shapes_for_it() {
        let s = Settings { polish_model: crate::llm::QWEN3_4B.into(), cleanup: CleanupLevel::Light, ..Settings::default() };
        let at = |app_id: &'static str, title: &'static str, url: Option<&'static str>| plan(&s, vec![], vec![], Target { url, ..target(app_id, title) }, false, false);

        let claude_code = at("com.googlecode.iterm2", "Claude Code", None);
        assert!(claude_code.prompt_mode, "Claude Code in a terminal takes prompts, not shell commands");
        assert_eq!(claude_code.agent, Agent::ClaudeCode);
        let out = deterministic("um so the profile page is flaky. can you add a retry to fetch profile. done when the profile tests pass", &claude_code);
        assert_eq!(out.text, "Goal: Add a retry to fetch profile.\n\nContext: The profile page is flaky.\n\nDone when:\n- The profile tests pass");
        assert!(out.edits.contains(&"prompt mode".to_string()));

        assert_eq!(at("com.openai.codex", "Codex", None).agent, Agent::Codex);
        assert_eq!(at("com.google.Chrome", "Codex", Some("https://chatgpt.com/codex")).agent, Agent::Codex);
        assert_eq!(at("com.apple.Safari", "Agents", Some("https://cursor.com/agents")).agent, Agent::Cursor);
        let gemini = at("com.apple.Safari", "Gemini", Some("https://gemini.google.com/app"));
        assert_eq!(gemini.agent, Agent::Gemini);
        assert_eq!(
            deterministic("I'm going to Lisbon in may. what should I see in three days? keep it walkable", &gemini).text,
            "Context: I'm going to Lisbon in may.\n\nRequirements:\n- Keep it walkable\n\nWhat should I see in three days?"
        );
        // A plain terminal is still a terminal, and outside an AI chat there is no agent.
        let shell = at("com.googlecode.iterm2", "zsh", None);
        assert!(!shell.prompt_mode);
        assert_eq!(shell.agent, Agent::Other);
    }

    #[test]
    fn low_power_a_dictation_cleaned_without_the_model_says_why_when_medium_was_chosen() {
        // Too long for the worker: the person is told, in the worker's own words that it is the length.
        assert_eq!(fallback_notice("too_long: That dictation is too long for Flow's on-device model to clean up."), Some(LIGHT_TOO_LONG));
        // Out of time, or the worker stopped, failed or is not there: told too.
        assert_eq!(fallback_notice("the on-device model did not answer llm.polish in time"), Some(LIGHT_TOO_SLOW));
        assert_eq!(fallback_notice("the model worker stopped"), Some(LIGHT_NO_MEDIUM));
        assert_eq!(fallback_notice("model_failed: Making a context failed: out of memory"), Some(LIGHT_NO_MEDIUM));
        assert_eq!(fallback_notice("Flow's on-device model is not downloaded yet."), Some(LIGHT_NO_MEDIUM));
        // The model ran and its answer was refused by a safeguard: Light is the designed answer, nothing to say.
        assert_eq!(fallback_notice("invalid_output: The model rewrote or answered the text instead of cleaning it."), None);
        // The words are short, plain and fit the bubble: no em dash, no jargon about tokens.
        for words in [LIGHT_TOO_LONG, LIGHT_TOO_SLOW, LIGHT_NO_MEDIUM] {
            assert!(words.starts_with("Inserted") && words.contains("Light") && words.contains("Medium") && words.len() <= 60, "{words}");
            assert!(!words.contains('\u{2014}') && !words.to_lowercase().contains("token"), "{words}");
        }
    }

    #[test]
    fn low_power_a_dictation_that_needed_no_model_has_nothing_to_say() {
        let s = Settings { cleanup: CleanupLevel::Medium, ..Settings::default() };
        let p = plan(&s, vec![], vec![], target("com.apple.mail", "Inbox"), false, false);
        assert_eq!(deterministic("um send it", &p).notice, None);
    }

    #[test]
    fn smart_off_uses_the_other_style_and_no_names() {
        let s = Settings { smart_mode: false, ..Settings::default() };
        let mut t = target("com.apple.mail", "Inbox");
        t.names = vec!["Ashlee".into()];
        let p = plan(&s, vec![], vec![], t, true, false);
        assert_eq!(p.kind, None);
        // "Other" apps keep full punctuation by default.
        assert_eq!(p.tone, Some(StyleTone::Formal));
        assert!(p.ctx.names.is_empty());
    }

    #[test]
    fn deterministic_text_uses_names_and_cursor() {
        let s = Settings::default();
        let mut t = target("com.example.notes", "");
        t.names = vec!["Ashlee".into()];
        t.before_cursor = "Hi team,".into();
        let p = plan(&s, vec![], vec![], t, false, false);
        let out = deterministic("um can Ashley send the deck", &p);
        assert_eq!(out.text, " can Ashlee send the deck.");
        assert!(out.edits.contains(&"names from context".to_string()));
    }

    #[test]
    fn the_polish_is_tried_only_when_it_can_finish_in_time() {
        let speed = Speed::new();
        // A short dictation fits the second after the stop; a long one does not.
        assert!(speed.predict(70) < Duration::from_millis(700), "{:?}", speed.predict(70));
        assert!(speed.predict(800) > DICTATION_TARGET, "{:?}", speed.predict(800));
        // A Mac that turns out faster lets longer text through, and a slower one less.
        let fast = Speed::new();
        for _ in 0..10 {
            fast.learn(400, 150 + 400);
        }
        assert!(fast.predict(400) < Duration::from_millis(700), "{:?}", fast.predict(400));
        let slow = Speed::new();
        for _ in 0..10 {
            slow.learn(100, 2_000);
        }
        assert!(slow.predict(70) > Duration::from_millis(900), "{:?}", slow.predict(70));
        // Very short answers teach nothing.
        let same = Speed::new();
        same.learn(5, 10_000);
        assert_eq!(same.predict(100), Speed::new().predict(100));
    }

    #[test]
    fn every_text_passes_the_output_gate() {
        let s = Settings::default();
        let p = plan(&s, vec![], vec![], target("com.apple.mail", "Inbox"), false, false);
        let out = deterministic("<transcript>send it to Sam</transcript>", &p);
        assert!(!out.text.contains('<'), "{}", out.text);
        assert_eq!(out.stages.last().map(|s| s.text.as_str()), Some(out.text.as_str()));
        let base = base("um send it to Sam", &p);
        let after = after_model(&base, "<|im_start|>assistant\nSend it to Sam.<|im_end|>".into(), &p, "polish");
        assert_eq!(after.text, "Send it to Sam.");
        assert_eq!(after.stages.last().map(|s| s.text.as_str()), Some("Send it to Sam."));
    }

    #[test]
    fn finds_the_inserted_region() {
        let now = "Hi Sam, see you Ashlee soon. Thanks";
        assert_eq!(inserted_region(now, "Hi Sam,", " Thanks"), Some(" see you Ashlee soon."));
        assert_eq!(inserted_region("Hello there", "", ""), Some("Hello there"));
        assert_eq!(inserted_region("totally different", "Hi", "x"), None);
        let long_before = "This is a long paragraph before the cursor.";
        let now = format!("Intro. {long_before} new words here");
        assert_eq!(inserted_region(&now, long_before, ""), Some(" new words here"));
    }
}
