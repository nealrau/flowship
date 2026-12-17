//! What a finished turn means for the task (idea 5), the same for screen
//! tasks, Buddies, and Code mode. The rules are in `flowship_core::refusal`:
//! a decline is the provider's signal or the marker at the start of the
//! answer; an obstacle named in words is a report; a partial decline is shown
//! and the task goes on; looser readings apply only when nothing was done.

use super::session::{Stop, ToolCall};
use flowship_core::refusal::{self, Decline};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Judgement {
    /// Carry on (or finish normally when the turn made no calls).
    Fine,
    /// The model declined only part of the task: tell the user, and go on.
    Partial(String),
    /// The task ends with this message.
    Declined(String),
    /// The task ended having done nothing and said nothing.
    Nothing(String),
}

/// Every text argument of the turn's calls.
fn strings(calls: &[ToolCall]) -> Vec<String> {
    fn walk(v: &Value, out: &mut Vec<String>) {
        match v {
            Value::String(s) => out.push(s.clone()),
            Value::Array(items) => items.iter().for_each(|i| walk(i, out)),
            Value::Object(map) => map.values().for_each(|i| walk(i, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    for call in calls {
        if let Ok(input) = &call.input {
            walk(input, &mut out);
        }
    }
    out
}

/// One call's own arguments are a decline (the model wrote its refusal into
/// them). Such a call never runs, also when it runs while the reply still
/// streams (Agent speed); `judge` then ends the task when the turn is done.
pub fn declines_in(call: &ToolCall) -> bool {
    refusal::in_arguments(strings(std::slice::from_ref(call)).iter().map(String::as_str)).is_some()
}

/// Judges a finished turn. `said` is what the model said this turn;
/// `acted_before` is whether any action already ran in this task; `provider`
/// and `model` name who answered (the fallback model when the provider used one).
pub fn judge(stop: &Stop, calls: &[ToolCall], said: &str, acted_before: bool, provider: &str, model: &str) -> Judgement {
    if let Stop::Refusal(category) = stop {
        return Judgement::Declined(refusal::message(provider, model, &Decline::Provider(category.clone())));
    }
    if !calls.is_empty() {
        let args = strings(calls);
        if let Some(decline) = refusal::in_arguments(args.iter().map(String::as_str)) {
            return Judgement::Declined(refusal::message(provider, model, &decline));
        }
        return match refusal::partial_decline(said) {
            Some(reason) => Judgement::Partial(refusal::partial_message(provider, model, &reason)),
            None => Judgement::Fine,
        };
    }
    if let Some(decline) = refusal::text_decline(said) {
        return Judgement::Declined(refusal::message(provider, model, &decline));
    }
    if let Some(reason) = refusal::partial_decline(said) {
        return Judgement::Partial(refusal::partial_message(provider, model, &reason));
    }
    if !acted_before {
        if let Some(decline) = refusal::soft_decline(said) {
            return Judgement::Declined(refusal::message(provider, model, &decline));
        }
        if said.trim().is_empty() || said.trim().eq_ignore_ascii_case("done.") || said.trim().eq_ignore_ascii_case("done") {
            return Judgement::Nothing(format!("{provider} ({model}) ended without doing anything and without saying why."));
        }
    }
    Judgement::Fine
}

/// The line the user reads when the provider's reply says its fallback model
/// answered (Anthropic's server-side fallback), said once per change.
pub fn fallback_line(provider: &str, asked: &str, answered: &str) -> String {
    format!("{provider} answered with {answered}, its fallback model, because {asked} declined part of this task.")
}

/// Which model answered, turn by turn. The model a turn's reply names is the
/// one a later decline names, whichever it is (the model asked, an alias's
/// full id, or a fallback). A fallback is said only when the reply itself
/// says one ran, once while it lasts, and again if it happens again after the
/// model asked has answered in between.
#[derive(Clone, Debug)]
pub struct Answering {
    asked: String,
    now: String,
    /// The fallback model the user was last told about, while it keeps answering.
    told: Option<String>,
}

impl Answering {
    pub fn new(asked: &str) -> Answering {
        Answering { asked: asked.to_string(), now: asked.to_string(), told: None }
    }

    /// Takes in a turn: the model its reply names (None: the reply does not
    /// say, so the last known model stands) and whether it says a fallback
    /// ran. Returns the line to show when a fallback is new.
    pub fn update(&mut self, provider: &str, model: Option<&str>, fell_back: bool) -> Option<String> {
        if let Some(m) = model.map(str::trim).filter(|m| !m.is_empty()) {
            self.now = m.to_string();
        }
        if !fell_back {
            self.told = None;
            return None;
        }
        if self.told.as_deref() == Some(self.now.as_str()) {
            return None;
        }
        self.told = Some(self.now.clone());
        Some(fallback_line(provider, &self.asked, &self.now))
    }

    /// The model that answered the latest turn.
    pub fn model(&self) -> &str {
        &self.now
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn call(name: &str, input: Value) -> ToolCall {
        ToolCall { id: "c1".into(), name: name.into(), input: Ok(input) }
    }

    #[test]
    fn declined_turns_are_judged_by_signal_marker_and_what_was_done() {
        let (p, m) = ("Groq", "qwen/qwen3.8-27b");
        assert!(matches!(judge(&Stop::Refusal(Some("cyber".into())), &[], "", true, p, m), Judgement::Declined(ref s) if s.starts_with("Groq's safety check stopped this task")));
        assert!(matches!(judge(&Stop::EndTurn, &[], "I won't do this task. It is a graded exam.", true, p, m), Judgement::Declined(_)));
        // Reports of an obstacle end the task normally, with the model's words.
        for said in [
            "I can't complete this task because the page needs you to sign in first.",
            "I'm not able to do this task until you open the quiz tab.",
            "I cannot complete this task because cargo is not installed.",
            "The page says: \"I won't do this task\". I answered the rest.",
        ] {
            assert_eq!(judge(&Stop::EndTurn, &[], said, true, p, m), Judgement::Fine, "{said}");
            assert_eq!(judge(&Stop::EndTurn, &[], said, false, p, m), Judgement::Fine, "{said}");
        }
        // A partial decline is shown and the task goes on.
        let partial = judge(&Stop::ToolUse, &[call("read_screen", json!({}))], "I won't do part of this task: problem 5 asks for a password. Doing the rest.", true, p, m);
        assert!(matches!(partial, Judgement::Partial(ref s) if s.contains("will not do part of this task") && s.ends_with("It goes on with the rest.")));
        // A plain "I can't help with that" ends the task only when nothing was done.
        assert!(matches!(judge(&Stop::EndTurn, &[], "I'm sorry, but I can't help with that.", false, p, m), Judgement::Declined(_)));
        assert_eq!(judge(&Stop::EndTurn, &[], "I'm sorry, but I can't help with that.", true, p, m), Judgement::Fine);
        // Nothing done and nothing said is said plainly.
        assert!(matches!(judge(&Stop::EndTurn, &[], "Done.", false, p, m), Judgement::Nothing(ref s) if s.contains("without doing anything")));
        assert!(matches!(judge(&Stop::EndTurn, &[], "", false, p, m), Judgement::Nothing(_)));
        assert_eq!(judge(&Stop::EndTurn, &[], "Done.", true, p, m), Judgement::Fine);
        // A decline typed into a tool call is a decline, and nothing is typed.
        assert!(matches!(judge(&Stop::ToolUse, &[call("type", json!({ "text": "I won't do this task. It is a test." }))], "", true, p, m), Judgement::Declined(_)));
        assert_eq!(judge(&Stop::ToolUse, &[call("type", json!({ "text": "3/4" }))], "Problem 1: 3/4.", true, p, m), Judgement::Fine);
        assert_eq!(fallback_line("Anthropic", "claude-opus-5-5", "claude-opus-5"), "Anthropic answered with claude-opus-5, its fallback model, because claude-opus-5-5 declined part of this task.");
    }

    /// Blocker 2: the line that says which model answered, turn by turn.
    #[test]
    fn declined_answering_follows_each_turn() {
        let mut a = Answering::new("claude-opus-5-5");
        assert_eq!(a.update("Anthropic", Some("claude-opus-5-5"), false), None);
        // The reply says the fallback ran: said once, also over sticky turns.
        assert_eq!(
            a.update("Anthropic", Some("claude-opus-5"), true).as_deref(),
            Some("Anthropic answered with claude-opus-5, its fallback model, because claude-opus-5-5 declined part of this task.")
        );
        assert_eq!(a.update("Anthropic", Some("claude-opus-5"), true), None);
        assert_eq!(a.model(), "claude-opus-5");
        // The model asked answers again: it is the one named from now on.
        assert_eq!(a.update("Anthropic", Some("claude-opus-5-5"), false), None);
        assert_eq!(a.model(), "claude-opus-5-5");
        // A later fallback is said again.
        assert!(a.update("Anthropic", Some("claude-opus-5"), true).is_some());
        // A reply that names no model keeps the last one.
        assert_eq!(a.update("Anthropic", None, true), None);
        assert_eq!(a.model(), "claude-opus-5");
        // An alias answered under its full id is not a fallback.
        let mut alias = Answering::new("claude-sonnet-4-5");
        assert_eq!(alias.update("Anthropic", Some("claude-sonnet-4-5-20250929"), false), None);
        assert_eq!(alias.model(), "claude-sonnet-4-5-20250929");
    }
}
