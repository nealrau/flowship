//! The tone a sentence asks for, read from its words (docs/voices.md). Small,
//! deterministic rules: a sentence that gives no sign is `Plain`, which every
//! voice says the way the model makes it.

/// How a sentence should be said.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Tone {
    /// No sign of anything else.
    #[default]
    Plain,
    /// A greeting, thanks, or something that worked.
    Warm,
    /// Something went wrong, or is bad news: calm and a little slower.
    Calm,
    /// A question: a small lift.
    Curious,
    /// An explanation: clear, with room around the key term.
    Teaching,
    /// Praise and "you can do it".
    Bright,
}

/// Phrases that settle a tone, checked in this order. Each is matched on whole words.
const CALM: &[&str] = &[
    "could not",
    "couldn't",
    "can't",
    "cannot",
    "unable",
    "failed",
    "fails",
    "failure",
    "didn't work",
    "did not work",
    "won't work",
    "went wrong",
    "problem",
    "sorry",
    "unfortunately",
    "error",
    "crashed",
    "lost",
    "missing",
    "denied",
    "refused",
    "stopped working",
    "not found",
    "no longer",
    "careful",
    "warning",
    "cancelled",
    "overdue",
    "declined",
    "bad news",
    "afraid",
];
const BRIGHT: &[&str] = &[
    "great job",
    "good job",
    "nice work",
    "great work",
    "well done",
    "you've got this",
    "you got this",
    "you can do",
    "keep going",
    "exactly right",
    "that's right",
    "you got it",
    "almost there",
    "so close",
    "nicely done",
    "perfect",
    "excellent",
    "awesome",
    "congratulations",
    "good try",
    "nice try",
    "proud of you",
];
const WARM: &[&str] = &[
    "hi",
    "hello",
    "hey",
    "welcome",
    "good morning",
    "good afternoon",
    "good evening",
    "thanks",
    "thank you",
    "glad",
    "happy to",
    "all done",
    "all set",
    "done",
    "here you go",
    "there you go",
    "good news",
    "it worked",
    "ready",
    "saved",
    "finished",
    "you're welcome",
    "good night",
    "goodbye",
    "bye",
    "nice to",
];
const TEACHING: &[&str] = &[
    "is called",
    "are called",
    "is when",
    "means that",
    "which means",
    "remember",
    "notice",
    "for example",
    "in other words",
    "think of",
    "imagine",
    "let's look",
    "let's say",
    "the key",
    "is defined as",
    "stands for",
    "the rule",
    "step one",
    "because",
    "that's why",
    "this is why",
    "we call",
];
/// What a question may open with when it has no question mark yet.
const ASKING: &[&str] = &["what", "why", "how", "who", "where", "when", "which", "can you", "could you", "would you", "do you", "should i", "want me to", "shall i"];

/// The tone of one sentence.
pub fn tone_of(sentence: &str) -> Tone {
    // Lowercase words with single spaces around each, so phrases match on whole words.
    let mut plain = String::from(" ");
    for c in sentence.chars() {
        match c {
            '\u{2019}' => plain.push('\''),
            c if c.is_alphanumeric() || c == '\'' => plain.extend(c.to_lowercase()),
            _ if !plain.ends_with(' ') => plain.push(' '),
            _ => {}
        }
    }
    if !plain.ends_with(' ') {
        plain.push(' ');
    }
    let has = |phrases: &[&str]| phrases.iter().any(|p| plain.contains(&format!(" {p} ")));
    let opens = |phrases: &[&str]| phrases.iter().any(|p| plain.starts_with(&format!(" {p} ")));
    let asks = sentence.trim_end_matches(['"', '\'', ')', '\u{201d}', ' ']).ends_with('?');
    // "No problem" and "no errors" are good news.
    let fine = ["no problem", "no problems", "no error", "no errors", "without a problem", "without errors", "fixed", "solved", "not a problem", "nothing is missing", "nothing missing"];
    if has(CALM) && !has(&fine) {
        Tone::Calm
    } else if asks {
        Tone::Curious
    } else if has(BRIGHT) {
        Tone::Bright
    } else if opens(WARM) || has(&["thank you", "good news", "it worked", "all set", "all done", "glad", "you're welcome"]) || has(&fine[..1]) {
        Tone::Warm
    } else if has(TEACHING) {
        Tone::Teaching
    } else if opens(ASKING) && sentence.split_whitespace().count() <= 4 {
        Tone::Curious
    } else {
        Tone::Plain
    }
}

/// Where the key term of a teaching sentence starts, as a byte of `text`: the
/// name after "is called", or the term being defined. A voice leaves a short
/// pause there.
pub fn key_term(text: &str) -> Option<usize> {
    let lower = text.to_lowercase();
    if lower.len() != text.len() {
        return None;
    }
    ["is called ", "are called ", "we call it ", "we call this ", "is known as ", "the key is ", "stands for "]
        .iter()
        .filter_map(|p| lower.find(p).map(|at| at + p.len()))
        .min()
        .filter(|at| *at < text.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_words_of_a_sentence_set_its_tone() {
        for (tone, lines) in [
            (Tone::Warm, vec!["Hi, I'm Flow.", "All done.", "Good news, it worked.", "Thanks for waiting.", "Saved the file to Documents."]),
            (Tone::Calm, vec!["I couldn't open the file.", "Sorry, the upload failed.", "The page was not found.", "Unfortunately it's gone."]),
            (Tone::Curious, vec!["Which one do you want?", "Should I send it?", "Is that right?"]),
            (Tone::Bright, vec!["Great job, that's the one.", "Exactly right!", "You're so close, keep going."]),
            (Tone::Teaching, vec!["This side is called the hypotenuse.", "Remember, both sides must match.", "It floats because ice is less dense."]),
            (Tone::Plain, vec!["The capital of France is Paris.", "I opened Safari and searched for flights.", "", "The history of Rome is long."]),
        ] {
            for line in lines {
                assert_eq!(tone_of(line), tone, "{line}");
            }
        }
    }

    #[test]
    fn good_news_about_a_problem_is_not_bad_news() {
        assert_ne!(tone_of("I fixed the error."), Tone::Calm);
        assert_eq!(tone_of("No problem, it's open."), Tone::Warm);
        // Bad news asked as a question stays calm.
        assert_eq!(tone_of("It failed, should I try again?"), Tone::Calm);
    }

    #[test]
    fn the_key_term_of_a_lesson() {
        let line = "The longest side is called the hypotenuse.";
        assert_eq!(key_term(line).map(|at| &line[at..]), Some("the hypotenuse."));
        assert_eq!(key_term("It is long."), None);
        assert_eq!(key_term("It is called "), None);
    }
}
