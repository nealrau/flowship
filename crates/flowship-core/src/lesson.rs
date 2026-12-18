//! Lessons: whether a request asks to be taught, and what about, from the
//! words alone (no model call, so the lesson window opens at once).
//!
//! Only plain teaching words count: "teach me", "give me a lesson on",
//! "tutor me in", "help me understand", "walk me through how", "explain how".
//! A question ("what is a polyatomic ion?") stays with Flow's normal answer,
//! and so does anything about what is on the screen or a job to do ("explain
//! this error", "teach me what this email says", "help me understand this
//! page and reply").

/// What opens a lesson, longest first so the longest match wins. `true`: the
/// words alone are enough; `false`: only when the rest names a subject, not
/// something on the screen (every opener checks for that too).
const OPENERS: &[&str] = &[
    "can you give me a lesson on",
    "could you give me a lesson on",
    "can you give me a lesson about",
    "i want to learn about",
    "i'd like to learn about",
    "i want to learn how",
    "i want to learn",
    "i'd like to learn",
    "give me a short lesson on",
    "give me a quick lesson on",
    "give me a lesson on",
    "give me a lesson about",
    "give me a lesson in",
    "start a lesson on",
    "start a lesson about",
    "open a lesson on",
    "open a lesson about",
    "a lesson on",
    "a lesson about",
    "lesson on",
    "lesson about",
    "teach me all about",
    "teach me about",
    "teach me how to",
    "teach me how",
    "teach me what",
    "teach me why",
    "teach me the",
    "teach me",
    "teach us about",
    "teach us",
    "tutor me on",
    "tutor me in",
    "tutor me about",
    "help me understand",
    "help me learn about",
    "help me learn",
    "walk me through how",
    "walk me through why",
    "explain to me how",
    "explain to me why",
    "explain to me what",
    "explain how",
    "explain why",
    "explain what",
    "explain the concept of",
    "explain the idea of",
];

/// Words before the request that change nothing ("okay, can you please teach me").
const LEADS: &[&str] = &["hey", "flow", "ok", "okay", "please", "can you", "could you", "would you", "will you", "can", "you", "now", "so", "um", "uh", "just", "and", "alright"];

/// The rest is about something on the screen or on this Mac, so it is work for Flow, not a lesson.
const HERE: &[&str] = &[
    "this",
    "that",
    "these",
    "those",
    "it",
    "here",
    "my",
    "our",
    "the screen",
    "on screen",
    "on my screen",
    "the page",
    "this page",
    "the email",
    "the error",
    "the document",
    "the file",
    "the window",
    "the tab",
    "the article",
    "the video",
    "the code",
    "the homework",
    "the assignment",
    "flowship",
];

/// A second request in the same breath: Flow's whole agent takes it.
const ALSO: &[&str] =
    &[" and then ", " and open ", " and send ", " and email ", " and write ", " and make ", " and do ", " and create ", " and reply ", " then open ", " and put ", " and add ", " and save "];

/// The longest topic sent on.
const MAX_TOPIC: usize = 300;

/// What to teach, in the learner's own words ("what polyatomic ions are"), or None when the request is not a lesson.
pub fn topic(request: &str) -> Option<String> {
    let plain = request.trim().trim_end_matches(['.', '!', '?', ' ']);
    if plain.is_empty() || plain.chars().count() > MAX_TOPIC {
        return None;
    }
    let lower = plain.to_lowercase().replace('\u{2019}', "'");
    // The same length in bytes, or the offsets below would not line up.
    if lower.len() != plain.replace('\u{2019}', "'").len() {
        return None;
    }
    let original = plain.replace('\u{2019}', "'");
    let mut at = 0;
    loop {
        let rest = lower[at..].trim_start_matches([' ', ',']);
        at = lower.len() - rest.len();
        match LEADS.iter().find(|w| rest.strip_prefix(**w).is_some_and(|after| after.starts_with([' ', ',']))) {
            Some(w) => at += w.len(),
            None => break,
        }
    }
    let rest = &lower[at..];
    let opener = OPENERS.iter().filter(|o| rest.strip_prefix(**o).is_some_and(|after| after.starts_with(' '))).max_by_key(|o| o.len())?;
    let subject = rest[opener.len()..].trim();
    if subject.is_empty() || HERE.iter().any(|h| subject == *h || subject.strip_prefix(h).is_some_and(|after| after.starts_with([' ', '\'', ',']))) {
        return None;
    }
    let padded = format!(" {subject} ");
    if ALSO.iter().any(|a| padded.contains(a)) || [" this page", " on my screen", " on the screen", " this email", " this error", " this code", " this app"].iter().any(|h| padded.contains(h)) {
        return None;
    }
    // The question word is part of the topic ("what polyatomic ions are", "how to bake bread").
    let word = ["what", "why", "how to", "how"].iter().find(|w| opener.ends_with(**w)).copied().unwrap_or("");
    let mut topic = original[at + opener.len()..].trim().to_string();
    if !word.is_empty() {
        topic = format!("{word} {topic}");
    }
    (topic.chars().filter(|c| c.is_alphanumeric()).count() >= 2).then_some(topic)
}

/// A short title for the window before Flow writes its own: "Polyatomic ions" from "what polyatomic ions are".
pub fn title(topic: &str) -> String {
    let mut words: Vec<&str> = topic.split_whitespace().collect();
    let same = |w: &str, list: &[&str]| list.iter().any(|x| w.eq_ignore_ascii_case(x));
    if words.len() > 2 && same(words[0], &["what"]) && same(words[words.len() - 1], &["is", "are", "means", "mean", "does"]) {
        words.pop();
        words.remove(0);
    } else if words.len() > 2 && same(words[0], &["what"]) && same(words[1], &["is", "are"]) {
        words.drain(..2);
    } else if words.len() > 2 && same(words[0], &["about"]) {
        words.remove(0);
    }
    while words.len() > 1 && same(words[0], &["a", "an", "the", "some"]) {
        words.remove(0);
    }
    let text = words.join(" ");
    let mut chars = text.chars();
    let Some(first) = chars.next() else { return "Lesson".into() };
    let out: String = first.to_uppercase().chain(chars).collect();
    if out.chars().count() > 60 { format!("{}...", out.chars().take(57).collect::<String>().trim_end()) } else { out }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn teaching_words_open_a_lesson() {
        for (said, want) in [
            ("Teach me what polyatomic ions are.", "what polyatomic ions are"),
            ("Hey Flow, teach me what polyatomic ions are", "what polyatomic ions are"),
            ("okay can you please teach me about the French Revolution?", "the French Revolution"),
            ("give me a lesson on photosynthesis", "photosynthesis"),
            ("Teach me how to solve quadratic equations", "how to solve quadratic equations"),
            ("explain how a solar eclipse happens", "how a solar eclipse happens"),
            ("Help me understand derivatives", "derivatives"),
            ("I\u{2019}d like to learn about DNA", "DNA"),
            ("walk me through how vaccines work", "how vaccines work"),
        ] {
            assert_eq!(topic(said).as_deref(), Some(want), "{said}");
        }
    }

    #[test]
    fn work_and_questions_stay_with_the_agent() {
        for said in [
            "What is a polyatomic ion?",
            "open Safari",
            "explain this error",
            "explain what this email says",
            "teach me",
            "teach me this",
            "help me understand this page",
            "help me understand my homework",
            "explain how the code on my screen works",
            "teach me about France and then open Safari",
            "email my teacher about the lesson on Monday",
            "",
            "do my DeltaMath",
        ] {
            assert_eq!(topic(said), None, "{said}");
        }
    }

    #[test]
    fn a_title_is_the_subject() {
        assert_eq!(title("what polyatomic ions are"), "Polyatomic ions");
        assert_eq!(title("the French Revolution"), "French Revolution");
        assert_eq!(title("how a solar eclipse happens"), "How a solar eclipse happens");
        assert_eq!(title("what is DNA"), "DNA");
        assert_eq!(title(""), "Lesson");
    }
}
