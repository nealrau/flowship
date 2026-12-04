//! Raw recognizer text in, the text FlowShip inserts out.
//!
//! `flowship_core::process` does the deterministic work (natural edits,
//! dictionary, names from context, snippets, Prompt Mode, style, cursor fit).
//! With Medium cleanup, or Prompt Mode in an AI chat app, the on-device model
//! may polish the text first: it gets 2.5 s, and the deterministic text is
//! used whenever it is slower, unavailable, or refuses.

use crate::settings::{CleanupLevel, Settings, StyleTone};
use flowship_core::{AppKind, Cleanup, Context, DictEntry, Known, Lexicon, Options, Snippet, classify, process};
use std::sync::Arc;
use serde_json::{Value, json};
use std::time::Duration;

/// The model's whole budget, engine side.
const POLISH_BUDGET_MS: u64 = 4000;

const PROMPT_INSTRUCTIONS: &str = "Shape this into a clear prompt for an AI assistant: the request first, then any background, then requirements as a short list. Keep the speaker's own words. Do not answer it.";

/// Everything decided about one dictation before its text is processed.
#[derive(Clone, Debug)]
pub struct Plan {
    pub opts: Options,
    pub ctx: Context,
    pub kind: Option<AppKind>,
    pub prompt_mode: bool,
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
    let opts = Options {
        cleanup: settings.cleanup.core(),
        backtrack: settings.backtrack,
        spoken_formatting: settings.spoken_formatting,
        dictionary,
        snippets,
        tone: tone.map(StyleTone::core),
        smart: settings.smart_mode,
        app_kind: effective_kind,
    };
    let ctx = Context {
        names: if settings.smart_mode { target.names } else { Vec::new() },
        before_cursor: target.before_cursor,
        after_cursor: target.after_cursor,
        known: target.known,
        lexicon: target.lexicon,
    };
    let polish = llm_available
        && settings.polish_enabled()
        && settings.cleanup != CleanupLevel::None
        && (settings.cleanup == CleanupLevel::Medium || prompt_mode);
    let app_name = Some(target.app_name.trim().to_string()).filter(|n| !n.is_empty());
    Plan { opts, ctx, kind, prompt_mode, polish, tone, app_name }
}

/// Deterministic processing only.
pub fn deterministic(raw: &str, plan: &Plan) -> Processed {
    let out = process(raw, &plan.opts, &plan.ctx);
    Processed { text: out.text, edits: out.edits.into_iter().map(str::to_string).collect() }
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
    let params = json!({
        "text": base.text,
        "instructions": if plan.prompt_mode { Some(PROMPT_INSTRUCTIONS) } else { None },
        "appName": plan.app_name,
        "names": names,
        "tone": if plan.prompt_mode { None } else { plan.tone.map(StyleTone::id) },
        "timeoutMs": POLISH_BUDGET_MS,
    });
    let budget = Duration::from_millis(POLISH_BUDGET_MS + 300);
    let polished = match crate::llm::request(models_dir, "llm.polish", params, budget).await {
        Ok(v) => v.get("text").and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty()).map(str::to_string),
        Err(e) => {
            log::info!("polish skipped ({e}); using the deterministic text");
            None
        }
    };
    let Some(polished) = polished else { return fallback };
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
    };
    let post = process(&polished, &post_opts, &plan.ctx);
    let mut edits: Vec<String> = base.edits.iter().map(|e| e.to_string()).collect();
    edits.push(if plan.prompt_mode { "prompt mode".into() } else { "polish".into() });
    for e in post.edits {
        if !edits.iter().any(|x| x == e) {
            edits.push(e.to_string());
        }
    }
    Processed { text: post.text, edits }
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
        assert!(chat.polish);
        assert_eq!(chat.tone, None);
        assert_eq!(smart_label(&s, chat.kind).as_deref(), Some("prompt"));

        let no_prompt = Settings { prompt_mode: false, ..s.clone() };
        let chat_off = plan(&no_prompt, vec![], vec![], target("com.openai.chat", "ChatGPT"), true);
        assert!(!chat_off.prompt_mode);
        assert_eq!(chat_off.opts.app_kind, None);
        assert_eq!(smart_label(&no_prompt, chat_off.kind), None);

        let medium = Settings { cleanup: CleanupLevel::Medium, ..s.clone() };
        assert!(plan(&medium, vec![], vec![], target("com.apple.mail", "Inbox"), true).polish);
        assert!(!plan(&medium, vec![], vec![], target("com.apple.mail", "Inbox"), false).polish, "no model, no polish");
        let off = Settings { cleanup: CleanupLevel::Medium, polish_model: "off".into(), ..Settings::default() };
        assert!(!plan(&off, vec![], vec![], target("com.apple.mail", "Inbox"), true).polish);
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
