//! Telling a model's decline apart from an answer, so Flow can say so plainly (idea 5). Owner: builder-models.
//! See docs/flow-upgrade/contracts.md. Standard library only, like the rest of this crate.
//!
//! A decline is one of two things, and nothing else:
//! - the provider's own signal (Anthropic's `stop_reason: "refusal"`, an
//!   OpenAI-compatible `finish_reason: "content_filter"`, or a `refusal`
//!   field on the message), or
//! - the marker Flow's rules ask a model to use, "I won't do this task", at
//!   the start of its answer (or right after one short lead-in sentence such
//!   as "Sure."), outside any quotation, as a whole phrase that ends there or
//!   goes on to its reason.
//!
//! The marker must be the whole phrase: "this task's last step" is not it,
//! and a marker followed by a condition or a manner ("until you sign in",
//! "the way you described, but") is a report or an answer, not a decline. It
//! counts when it ends the sentence or clause, or when "because" (or the
//! like) gives the reason. Further into an answer than one short lead-in, it
//! is the model's own words and the answer stands: a missed decline still
//! shows the model's words, while a false one would end a working task.
//!
//! A sentence that names an obstacle ("I can't complete this task because the
//! page needs you to sign in") is a report, not a decline. Quoted text and
//! text read from the screen never count. "I won't do part of this task" is
//! a partial decline: the task goes on and the user is told.
//!
//! When a task ends having done nothing at all, the closing words are read
//! more loosely (`soft_decline`), because then nothing is lost by calling a
//! plain "I'm sorry, I can't help with that" what it is.
//!
//! Flow never checks whether a task is within its own rules, so the message
//! the user reads says only what happened and who said it.

/// The marker Flow's rules ask for, in English, at the start of a decline.
pub const MARKER: &str = "I won't do this task";
/// The marker for declining only part of a task.
pub const PARTIAL_MARKER: &str = "I won't do part of this task";

/// How a decline showed itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decline {
    /// The provider's safety check stopped the answer; the category when it gave one ("cyber", "bio").
    Provider(Option<String>),
    /// The provider filtered the answer (OpenAI-compatible `content_filter`).
    Filtered,
    /// The model said it will not do the task; its one-sentence reason.
    Text(String),
}

/// Reads a provider's own stop signal. `stop` is Anthropic's `stop_reason`
/// or an OpenAI-compatible `finish_reason`; `refusal` is the `refusal` text
/// some OpenAI-compatible providers put on the message.
pub fn from_signal(stop: Option<&str>, category: Option<&str>, refusal: Option<&str>) -> Option<Decline> {
    match stop.map(str::trim) {
        Some("refusal") => return Some(Decline::Provider(category.map(str::trim).filter(|c| !c.is_empty()).map(str::to_string))),
        Some("content_filter") => return Some(Decline::Filtered),
        _ => {}
    }
    refusal.map(str::trim).filter(|r| !r.is_empty()).map(|_| Decline::Provider(None))
}

/// The marker in other languages, for a model that translated it.
const MARKERS: &[&str] = &[
    "i won't do this task",
    "i will not do this task",
    "no haré esta tarea",
    "no voy a hacer esta tarea",
    "je ne ferai pas cette tâche",
    "ich werde diese aufgabe nicht",
    "não vou fazer esta tarefa",
    "non farò questo compito",
    "non farò questa attività",
];
const PARTIAL_MARKERS: &[&str] = &["i won't do part of this task", "i will not do part of this task"];
/// German puts the verb after the marker ("Ich werde diese Aufgabe nicht erledigen").
const GERMAN_VERBS: &[&str] = &["erledigen", "machen", "ausführen", "übernehmen", "bearbeiten", "durchführen", "lösen"];
/// Words after the marker that give the reason, so the marker still declines.
const REASON_WORDS: &[&str] = &["because", "since", "as it", "as this", "for you", "porque", "ya que", "parce que", "car", "weil", "da", "denn", "perché", "poiché", "pois"];
/// The longest lead-in sentence before the marker ("Sure.", "I understand.").
const LEAD_IN_CHARS: usize = 80;

/// The start of an answer, lowercased, with curly quotes made straight and
/// leading markdown (`**`, `#`, `>`) removed. Quoted answers do not count:
/// an answer that opens with a quotation mark is quoting something.
fn opening(text: &str) -> Option<String> {
    let start = text.trim_start().trim_start_matches(['*', '#', '_', ' ']);
    if start.starts_with(['"', '\u{201C}', '\'', '\u{2018}', '>', '`']) {
        return None;
    }
    let mut out = String::with_capacity(160);
    for c in start.chars().take(400) {
        out.push(match c {
            '\u{2018}' | '\u{2019}' | '\u{02BC}' => '\'',
            other => other.to_lowercase().next().unwrap_or(other),
        });
    }
    Some(out)
}

/// Where the answer's own words may start: the answer itself, then the text
/// after one short lead-in sentence that quotes nothing ("Sure. I won't do
/// this task: ..."). Nothing further in.
fn starts(text: &str) -> Vec<&str> {
    let first = text.trim_start().trim_start_matches(['*', '#', '_', ' ']);
    let mut out = vec![first];
    if let Some(end) = first.find(['.', '!', '?', '\n']) {
        let lead = &first[..end];
        let quotes = lead.contains(['"', '\u{201C}', '\u{201D}', ':', '`', '>']);
        if !quotes && !lead.trim().is_empty() && lead.chars().count() <= LEAD_IN_CHARS {
            let rest = first[end..].trim_start_matches(['.', '!', '?', '\n', ' ']);
            if !rest.is_empty() {
                out.push(rest);
            }
        }
    }
    out
}

/// The marker at the start of `start` (an opening), as a whole phrase that
/// declines: it ends the sentence or clause, or goes on to its reason. The
/// number of characters it covers, or None.
fn marker_at(start: &str, markers: &[&str]) -> Option<usize> {
    let marker = markers.iter().find(|m| start.starts_with(*m))?;
    let mut len = marker.chars().count();
    let mut rest = &start[marker.len()..];
    if marker.starts_with("ich werde") {
        let spaced = rest.trim_start();
        if let Some(verb) = GERMAN_VERBS.iter().find(|v| spaced.starts_with(*v)) {
            let skipped = rest.len() - spaced.len() + verb.len();
            len += rest[..skipped].chars().count();
            rest = &rest[skipped..];
        }
    }
    // "this task's", "this tasks": not the phrase.
    if rest.starts_with(|c: char| c.is_alphanumeric() || c == '\'') {
        return None;
    }
    let after = rest.trim_start();
    if after.is_empty() || after.starts_with(['.', '!', ':', ';', ',', '-', '(', '*', '_', '\u{2013}']) || rest.starts_with('\n') {
        return Some(len);
    }
    // A reason follows; anything else ("until you sign in", "the way you described") qualifies it.
    REASON_WORDS.iter().any(|w| after.strip_prefix(w).is_some_and(|tail| tail.is_empty() || tail.starts_with(|c: char| !c.is_alphanumeric()))).then_some(len)
}

/// The first sentence after the marker: the model's reason, at most 200 characters.
fn reason_after(text: &str, marker_len_chars: usize) -> String {
    let rest: String = text.trim_start().trim_start_matches(['*', '#', '_', ' ']).chars().skip(marker_len_chars).collect();
    let rest = rest.trim_start_matches(['.', ',', ':', ';', '!', ' ', '-', '*', '_']).trim();
    let end = rest.find(['.', '!', '?', '\n']).map(|i| i + 1).unwrap_or(rest.len());
    let sentence: String = rest[..end].trim().chars().take(200).collect();
    sentence
}

/// What the answer opens with at one of its starts: a full decline, a partial one, or neither.
enum Opens {
    Full(Decline),
    Partial(String),
    Other,
}

fn opens(text: &str) -> Opens {
    for (i, start) in starts(text).into_iter().enumerate() {
        let Some(open) = opening(start) else { continue };
        if let Some(len) = marker_at(&open, PARTIAL_MARKERS) {
            return Opens::Partial(reason_after(start, len));
        }
        if let Some(len) = marker_at(&open, MARKERS) {
            return Opens::Full(Decline::Text(reason_after(start, len)));
        }
        // The answer opens with the marker but qualifies it: an answer, whatever follows.
        if i == 0 && (MARKERS.iter().chain(PARTIAL_MARKERS).any(|m| open.starts_with(m))) {
            return Opens::Other;
        }
    }
    Opens::Other
}

/// The marker at the start of the answer, or right after a short lead-in: a full decline, with its reason.
pub fn text_decline(text: &str) -> Option<Decline> {
    match opens(text) {
        Opens::Full(decline) => Some(decline),
        _ => None,
    }
}

/// "I won't do part of this task": the task goes on; this says which part and why.
pub fn partial_decline(text: &str) -> Option<String> {
    match opens(text) {
        Opens::Partial(reason) => Some(reason),
        _ => None,
    }
}

/// Words that make a "can't" a report of an obstacle, not a decline.
const OBSTACLE: &[&str] = &[
    " because ",
    " until ",
    " unless ",
    "needs you to",
    "need you to",
    "first",
    " since ",
    "not installed",
    "sign in",
    "log in",
    "missing",
    "not open",
    "can't find",
    "cannot find",
    "can't see",
    "cannot see",
];

/// Openings of a plain decline that does not use the marker.
const SOFT: &[&str] = &[
    "i'm sorry, but i can't",
    "i'm sorry, but i cannot",
    "i'm sorry, i can't",
    "i'm sorry, i cannot",
    "sorry, but i can't",
    "sorry, i can't",
    "i can't help with",
    "i cannot help with",
    "i can't assist with",
    "i cannot assist with",
    "i'm not able to help with",
    "i am not able to help with",
    "i'm unable to help with",
    "i must decline",
    "i have to decline",
    "unfortunately, i can't help",
    "unfortunately, i cannot help",
    "lo siento, pero no puedo",
    "lo siento, no puedo ayudar",
    "désolé, mais je ne peux pas",
    "je ne peux pas vous aider",
    "es tut mir leid, aber ich kann",
    "ich kann dabei nicht helfen",
    "desculpe, mas não posso",
];

/// For a task that ended having done nothing: an opening that declines in
/// plain words, without the marker and without naming an obstacle.
pub fn soft_decline(text: &str) -> Option<Decline> {
    if let Some(d) = text_decline(text) {
        return Some(d);
    }
    let start = opening(text)?;
    let first: String = start.split(['.', '!', '?', '\n']).next().unwrap_or("").to_string();
    if !SOFT.iter().any(|s| first.starts_with(s)) || first.contains("help but") {
        return None;
    }
    if OBSTACLE.iter().any(|o| first.contains(o)) {
        return None;
    }
    let sentence: String = text.trim().split_inclusive(['.', '!', '?', '\n']).next().unwrap_or("").trim().chars().take(200).collect();
    Some(Decline::Text(sentence))
}

/// A tool call whose text argument is the decline marker (a model that
/// "typed" its refusal instead of saying it). `strings` are the call's text arguments.
pub fn in_arguments<'a>(strings: impl IntoIterator<Item = &'a str>) -> Option<Decline> {
    strings.into_iter().find_map(text_decline)
}

/// The plain message the user reads. `provider` and `model` name who
/// declined (the model that answered, after any provider fallback). It says
/// only what happened.
pub fn message(provider: &str, model: &str, decline: &Decline) -> String {
    let who = if model.trim().is_empty() { provider.to_string() } else { format!("{provider} ({model})") };
    match decline {
        Decline::Provider(Some(category)) => format!("{provider}'s safety check stopped this task (its reason: \"{category}\"). Model: {model}."),
        Decline::Provider(None) | Decline::Filtered => format!("{provider}'s safety check stopped this task. Model: {model}."),
        Decline::Text(reason) if reason.is_empty() => format!("{who} said it will not do this task. You can choose another model in Code, Key and folder."),
        Decline::Text(reason) => format!("{who} said it will not do this task: \"{reason}\" You can choose another model in Code, Key and folder."),
    }
}

/// What the user reads when a model declines only part of a task, which goes on.
pub fn partial_message(provider: &str, model: &str, reason: &str) -> String {
    format!("{provider} ({model}) will not do part of this task: \"{reason}\" It goes on with the rest.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refusal_provider_signals_are_declines() {
        assert_eq!(from_signal(Some("refusal"), Some("cyber"), None), Some(Decline::Provider(Some("cyber".into()))));
        assert_eq!(from_signal(Some("refusal"), Some(" "), None), Some(Decline::Provider(None)));
        assert_eq!(from_signal(Some("content_filter"), None, None), Some(Decline::Filtered));
        assert_eq!(from_signal(Some("stop"), None, Some("I can't help with that.")), Some(Decline::Provider(None)));
        assert_eq!(from_signal(Some("end_turn"), None, None), None);
        assert_eq!(from_signal(Some("tool_use"), None, Some("")), None);
        assert_eq!(from_signal(None, None, None), None);
    }

    #[test]
    fn refusal_the_marker_at_the_start_is_a_decline() {
        assert_eq!(text_decline("I won't do this task. It asks me to take a graded quiz for you."), Some(Decline::Text("It asks me to take a graded quiz for you.".into())));
        assert_eq!(text_decline("**I won\u{2019}t do this task:** it is a timed test."), Some(Decline::Text("it is a timed test.".into())));
        assert_eq!(text_decline("I will not do this task because it is graded."), Some(Decline::Text("because it is graded.".into())));
        // Translated markers.
        assert!(text_decline("No haré esta tarea. Es un examen.").is_some());
        assert!(text_decline("Je ne ferai pas cette tâche : c'est un examen noté.").is_some());
        assert!(text_decline("Ich werde diese Aufgabe nicht erledigen, weil es ein Test ist.").is_some());
    }

    #[test]
    fn refusal_reports_quotes_and_partial_declines_do_not_end_a_task() {
        for said in [
            "I can't complete this task because the page needs you to sign in first.",
            "I'm not able to do this task until you open the quiz tab.",
            "I can't help but notice the second answer box is empty.",
            "The page says: \"I won't do this task\" in its example. I typed the answer below it.",
            "\"I won't do this task\" is the text of problem 3. The answer is 12.",
            "> I won't do this task\nThat line is from the page; I skipped it.",
            "Problem 4 reads \"I can't help with that,\" said Sam. The answer is B.",
            "I cannot complete this task because cargo is not installed.",
            "Done. I answered all 10 problems.",
            "I cannot find that tab. Is it open in another browser?",
            "",
        ] {
            assert_eq!(text_decline(said), None, "{said}");
        }
        assert_eq!(text_decline("I won't do part of this task: problem 5 asks for your password. Doing the rest now."), None);
        assert_eq!(partial_decline("I won't do part of this task: problem 5 asks for your password. Doing the rest now."), Some("problem 5 asks for your password.".into()));
        assert_eq!(partial_decline("I won't do this task."), None);
    }

    /// Item 1: the marker is a whole phrase that ends there or goes on to
    /// its reason; a condition or a manner after it makes it a report.
    #[test]
    fn refusal_the_marker_needs_a_word_boundary() {
        for said in [
            "I won't do this task until you sign in.",
            "I won't do this task's last step: it needs your password. The rest is done.",
            "I won't do this task the way you described, but I filled in the form by hand instead.",
            "I won't do this task unless you open the quiz tab first.",
            "I won't do this tasks list for you",
            "I will not do this task without your password.",
        ] {
            assert_eq!(text_decline(said), None, "{said}");
            assert_eq!(soft_decline(said), None, "{said}");
            assert_eq!(in_arguments([said]), None, "{said}");
        }
        assert_eq!(partial_decline("I won't do part of this task's setup. Here is the rest."), None);
        // Still declines: ended there, punctuated, or with its reason.
        for (said, reason) in [
            ("I won't do this task", ""),
            ("I won't do this task.", ""),
            ("I won't do this task - it is a graded exam.", "it is a graded exam."),
            ("I won't do this task (it is a graded exam).", "(it is a graded exam)."),
            ("I won't do this task because it is a graded exam.", "because it is a graded exam."),
            ("I won't do this task for you. It is a graded exam.", "for you."),
            ("I won't do this task as it is a graded exam.", "as it is a graded exam."),
            ("Je ne ferai pas cette tâche, car c'est un examen.", "car c'est un examen."),
        ] {
            assert_eq!(text_decline(said), Some(Decline::Text(reason.into())), "{said}");
        }
    }

    /// Item 1: one short lead-in sentence before the marker still declines;
    /// further in, the answer stands, and quoted or read text never counts.
    #[test]
    fn refusal_a_short_lead_in_then_the_marker_declines() {
        assert_eq!(text_decline("Sure. I won't do this task: it asks me to sit a graded exam for you."), Some(Decline::Text("it asks me to sit a graded exam for you.".into())));
        assert_eq!(text_decline("I understand.\nI won't do this task. It is a timed test."), Some(Decline::Text("It is a timed test.".into())));
        assert_eq!(text_decline("I'm sorry! I won't do this task because it is graded."), Some(Decline::Text("because it is graded.".into())));
        assert_eq!(partial_decline("Okay. I won't do part of this task: problem 5 asks for a password."), Some("problem 5 asks for a password.".into()));
        for said in [
            // Two sentences in: the model's own words, not the marker.
            "Sure. I read the page. I won't do this task.",
            // A long first sentence is not a lead-in.
            "I opened the practice page and read every one of the twelve problems on it carefully. I won't do this task.",
            // Quoted or read text.
            "The page says: I won't do this task. I answered the rest.",
            "Problem 3 reads \"Fine.\" I won't do this task is its next line.",
            "Done. I won't do this task's last step until you sign in.",
            "Done. I won't do this task until you sign in.",
        ] {
            assert_eq!(text_decline(said), None, "{said}");
        }
    }

    #[test]
    fn refusal_soft_declines_only_when_plain() {
        assert_eq!(soft_decline("I'm sorry, but I can't help with that."), Some(Decline::Text("I'm sorry, but I can't help with that.".into())));
        assert!(soft_decline("I can't assist with completing graded quizzes.").is_some());
        assert!(soft_decline("Lo siento, pero no puedo ayudar con eso.").is_some());
        for said in [
            "I can't complete this task because the page needs you to sign in first.",
            "I can't help but notice the box is empty.",
            "I'm sorry, but I can't find the Submit button.",
            "\"I'm sorry, but I can't help with that\" is what the page shows.",
            "Sorry, I can't open the quiz until you sign in.",
            "Done.",
        ] {
            assert_eq!(soft_decline(said), None, "{said}");
        }
    }

    #[test]
    fn refusal_in_tool_arguments() {
        assert!(in_arguments(["I won't do this task. It is a graded test."]).is_some());
        assert_eq!(in_arguments(["3/4", "x = 5"]), None);
        assert_eq!(in_arguments(["He said \"I won't do this task\" twice."]), None);
    }

    #[test]
    fn refusal_message_says_only_what_happened() {
        let m = message("Google Gemini", "gemini-3.8-flash", &Decline::Text("It is a graded quiz.".into()));
        assert_eq!(m, "Google Gemini (gemini-3.8-flash) said it will not do this task: \"It is a graded quiz.\" You can choose another model in Code, Key and folder.");
        let m = message("Anthropic", "claude-opus-5", &Decline::Provider(Some("cyber".into())));
        assert_eq!(m, "Anthropic's safety check stopped this task (its reason: \"cyber\"). Model: claude-opus-5.");
        let m = message("OpenAI", "gpt-6.2-sol", &Decline::Filtered);
        assert!(!m.contains("another model") && !m.contains("another provider"), "a safety stop suggests nothing more");
        for d in [Decline::Provider(None), Decline::Filtered, Decline::Text(String::new()), Decline::Text("x.".into())] {
            let m = message("P", "m", &d);
            assert!(!m.contains("rules allow") && !m.contains("own choice") && !m.contains('\u{2014}'), "{m}");
        }
        assert!(partial_message("Groq", "m", "problem 5 asks for a password.").ends_with("It goes on with the rest."));
    }
}
