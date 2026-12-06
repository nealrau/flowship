//! Raw recognizer text in, the text FlowShip inserts out.
//!
//! `flowship_core::process` does the deterministic work (natural edits,
//! dictionary, names from context, snippets, Prompt Mode, style, cursor fit).
//! With Medium cleanup, or Prompt Mode in an AI chat app, the on-device model
//! may polish the text first: it gets 2.5 s, and the deterministic text is
//! used whenever it is slower, unavailable, or refuses. In Prompt Mode the
//! model follows `flowship_core::prompt::guide` for the kind of request and the
//! agent it is for (docs/prompt-mode.md).

use crate::settings::{CleanupLevel, Settings, StyleTone};
use flowship_core::{Agent, AppKind, Cleanup, Context, DictEntry, Known, Lexicon, Options, Snippet, Stage, classify, process, prompt};
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;

/// The model's whole budget, engine side.
const POLISH_BUDGET_MS: u64 = 4000;

/// Everything decided about one dictation before its text is processed.
#[derive(Clone, Debug)]
pub struct Plan {
    pub opts: Options,
    pub ctx: Context,
    pub kind: Option<AppKind>,
    pub prompt_mode: bool,
    /// In Prompt Mode, the assistant the prompt is for (Claude, Codex, ChatGPT...), which shapes it.
    pub agent: Agent,
    pub polish: bool,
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

pub fn plan(settings: &Settings, dictionary: Vec<DictEntry>, snippets: Vec<Snippet>, target: Target<'_>, llm_available: bool) -> Plan {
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
    let polish = llm_available && settings.polish_enabled() && settings.cleanup != CleanupLevel::None && (settings.cleanup == CleanupLevel::Medium || prompt_mode);
    let app_name = Some(target.app_name.trim().to_string()).filter(|n| !n.is_empty());
    Plan { opts, ctx, kind, prompt_mode, agent, polish, tone, app_name }
}

/// Deterministic processing only.
pub fn deterministic(raw: &str, plan: &Plan) -> Processed {
    let out = process(raw, &plan.opts, &plan.ctx);
    Processed { text: out.text, edits: out.edits.into_iter().map(str::to_string).collect(), notice: None, stages: out.stages }
}

/// Full processing: polish when the plan allows it, deterministic otherwise.
pub async fn run(models_dir: &std::path::Path, raw: &str, plan: &Plan) -> Processed {
    let fallback = deterministic(raw, plan);
    if !plan.polish || fallback.text.trim().is_empty() {
        return fallback;
    }
    // The model gets cleaned text without snippets, style, prompt shaping, or cursor fitting.
    let base_opts = Options { snippets: Vec::new(), tone: None, app_kind: None, ..plan.opts.clone() };
    let base_ctx = Context { names: plan.ctx.names.clone(), known: plan.ctx.known.clone(), lexicon: plan.ctx.lexicon.clone(), ..Default::default() };
    let base = process(raw, &base_opts, &base_ctx);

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
    // Prompt Mode: what kind of request this is and who it is for pick the model's shaping rules.
    let guide = plan.prompt_mode.then(|| {
        let kind = prompt::kind_of(&base.text, plan.agent);
        log::info!("prompt mode: a {} request for {}", kind.id(), plan.agent.id());
        prompt::guide(kind, plan.agent)
    });
    let params = json!({
        "text": base.text,
        "prompt": guide,
        "appName": plan.app_name,
        "names": names,
        "tone": if plan.prompt_mode { None } else { plan.tone.map(StyleTone::id) },
        "timeoutMs": POLISH_BUDGET_MS,
    });
    let budget = Duration::from_millis(POLISH_BUDGET_MS + 300);
    let mut notice = None;
    let polished = match crate::llm::request(models_dir, "llm.polish", params, budget).await {
        Ok(v) => v.get("text").and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty()).map(str::to_string),
        Err(e) => {
            log::info!("polish skipped ({e}); using the deterministic text");
            // Medium cleanup was chosen and could not run: Light is used, and the bubble says so.
            notice = fallback_notice(&e).filter(|_| plan.opts.cleanup == Cleanup::Medium);
            None
        }
    };
    let Some(polished) = polished else { return Processed { notice, ..fallback } };
    // A polish that lost words the speaker said after a correction changed the
    // meaning ("Hey Colin, never mind, Leo, meeting is at 4am" is not "Hey Leo,
    // meeting."): the rules' text is safer (D90). Prompt Mode reshapes on purpose.
    if !plan.prompt_mode && !flowship_core::edits::polish_keeps_meaning(&polished, &base.text) {
        log::info!("polish dropped words the speaker meant; using the deterministic text");
        return fallback;
    }

    // Rules that must still hold after the model: dictionary spellings, snippets, and the cursor fit.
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
    let post = process(&polished, &post_opts, &plan.ctx);
    let mut edits: Vec<String> = base.edits.iter().map(|e| e.to_string()).collect();
    edits.push(if plan.prompt_mode { "prompt mode".into() } else { "polish".into() });
    for e in post.edits {
        if !edits.iter().any(|x| x == e) {
            edits.push(e.to_string());
        }
    }
    // The stages: the rules before the model, the model's text, then the rules after it.
    let mut stages = base.stages.clone();
    let model = if plan.prompt_mode { "prompt mode" } else { "polish" };
    for stage in std::iter::once(Stage { kind: model, text: polished.clone() }).chain(post.stages.iter().skip(1).cloned()) {
        if stages.last().is_none_or(|s| s.text != stage.text) {
            stages.push(stage);
        }
    }
    if stages.last().is_none_or(|s| s.text != post.text) {
        stages.push(Stage { kind: "cursor fit", text: post.text.clone() });
    }
    Processed { text: post.text, edits, notice: None, stages }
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
        let slack = plan(&s, vec![], vec![], target("com.tinyspeck.slackmacgap", "Slack"), true);
        assert_eq!(slack.kind, Some(AppKind::WorkChat));
        assert_eq!(slack.tone, Some(StyleTone::Formal));
        assert!(!slack.polish, "light cleanup never polishes outside Prompt Mode");

        let chat = plan(&s, vec![], vec![], target("com.openai.chat", "ChatGPT"), true);
        assert!(chat.prompt_mode);
        assert_eq!(chat.agent, Agent::ChatGpt);
        assert_eq!(chat.opts.prompt_agent, Agent::ChatGpt);
        assert!(chat.polish);
        assert_eq!(chat.tone, None);
        assert_eq!(smart_label(&s, chat.kind).as_deref(), Some("prompt"));

        let no_prompt = Settings { prompt_mode: false, ..s.clone() };
        let chat_off = plan(&no_prompt, vec![], vec![], target("com.openai.chat", "ChatGPT"), true);
        assert!(!chat_off.prompt_mode);
        assert_eq!(chat_off.agent, Agent::Other);
        assert_eq!(chat_off.opts.app_kind, None);
        assert_eq!(smart_label(&no_prompt, chat_off.kind), None);

        let medium = Settings { cleanup: CleanupLevel::Medium, ..s.clone() };
        assert!(plan(&medium, vec![], vec![], target("com.apple.mail", "Inbox"), true).polish);
        assert!(!plan(&medium, vec![], vec![], target("com.apple.mail", "Inbox"), false).polish, "no model, no polish");
        let off = Settings { cleanup: CleanupLevel::Medium, polish_model: "off".into(), ..Settings::default() };
        assert!(!plan(&off, vec![], vec![], target("com.apple.mail", "Inbox"), true).polish);
    }

    #[test]
    fn prompt_mode_picks_the_agent_and_shapes_for_it() {
        let s = Settings { polish_model: crate::llm::QWEN3_4B.into(), cleanup: CleanupLevel::Light, ..Settings::default() };
        let at = |app_id: &'static str, title: &'static str, url: Option<&'static str>| plan(&s, vec![], vec![], Target { url, ..target(app_id, title) }, false);

        let claude_code = at("com.googlecode.iterm2", "Claude Code", None);
        assert!(claude_code.prompt_mode, "Claude Code in a terminal takes prompts, not shell commands");
        assert_eq!(claude_code.agent, Agent::ClaudeCode);
        let out = deterministic("um so the profile page is flaky. can you add a retry to fetch profile. done when the profile tests pass", &claude_code);
        assert_eq!(out.text, "<task>Add a retry to fetch profile.</task>\n\n<context>The profile page is flaky.</context>\n\n<done_when>\n- The profile tests pass\n</done_when>");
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
        let p = plan(&s, vec![], vec![], target("com.apple.mail", "Inbox"), false);
        assert_eq!(deterministic("um send it", &p).notice, None);
    }

    #[test]
    fn smart_off_uses_the_other_style_and_no_names() {
        let s = Settings { smart_mode: false, ..Settings::default() };
        let mut t = target("com.apple.mail", "Inbox");
        t.names = vec!["Ashlee".into()];
        let p = plan(&s, vec![], vec![], t, true);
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
        let p = plan(&s, vec![], vec![], t, false);
        let out = deterministic("um can Ashley send the deck", &p);
        assert_eq!(out.text, " can Ashlee send the deck.");
        assert!(out.edits.contains(&"names from context".to_string()));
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
