//! The wake word (D85): "Hey Flow" (or the user's own words) said while
//! dictating hands the rest of what was said to Flow. "Hey Ashlee, the deck
//! is ready. Hey Flow, in ninja mode send this email to all of my staff" types
//! the email as usual, then asks Flow to send it in Ninja mode.
//!
//! Careful on purpose, so talking about the wake word never triggers it: the
//! wake word must start a sentence or clause (after punctuation, or with a
//! capital), and what follows must read like a request ("I said hey Flow and
//! nothing happened" stays dictation).

use crate::text::edit_distance;
use crate::token::{capitalize, lower};

/// Watch or Ninja, when the request says which ("in ninja mode").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaidMode {
    Watch,
    Ninja,
}

/// A dictation that ends with a request for Flow.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wake {
    /// What was dictated before the wake word, typed as usual (may be empty).
    pub before: String,
    /// What Flow should do, without the wake word or the mode.
    pub request: String,
    pub mode: Option<SaidMode>,
    /// Coding work, for Code rather than Agent.
    pub code: bool,
}

/// Words a request needs at least, so a stray "hey Flow" stays words.
const MIN_REQUEST_WORDS: usize = 2;

/// Spellings a recognizer writes for the same spoken word.
const ALIKE: &[&[&str]] = &[&["hey", "hay", "hei", "heh"], &["ok", "okay"], &["hi", "hiya"]];

/// Words a request does not start with; after them the wake word was talked
/// about, not said to Flow ("hey Flow is the name", "and nothing happened").
const NOT_A_REQUEST: &[&str] = &[
    "is", "was", "and", "but", "or", "the", "a", "an", "said", "says", "did", "didn't", "doesn't", "isn't", "wasn't", "nothing", "works", "worked",
    "thing", "feature", "word", "trigger", "thanks", "thank",
];

/// How the mode is said, at the start or the end of a request.
const MODES: &[(&str, SaidMode)] = &[
    ("in ninja mode", SaidMode::Ninja),
    ("using ninja mode", SaidMode::Ninja),
    ("use ninja mode", SaidMode::Ninja),
    ("with ninja mode", SaidMode::Ninja),
    ("ninja mode", SaidMode::Ninja),
    ("in ninja", SaidMode::Ninja),
    ("in the background", SaidMode::Ninja),
    ("in watch mode", SaidMode::Watch),
    ("using watch mode", SaidMode::Watch),
    ("use watch mode", SaidMode::Watch),
    ("with watch mode", SaidMode::Watch),
    ("watch mode", SaidMode::Watch),
    ("while i watch", SaidMode::Watch),
];

/// One word of a text: where it is and its lowercase letters.
struct Span {
    start: usize,
    end: usize,
    core: String,
    capital: bool,
}

fn spans(text: &str) -> Vec<Span> {
    let mut out = Vec::new();
    let mut start: Option<usize> = None;
    let is_part = |c: char| c.is_alphanumeric() || c == '\'' || c == '\u{2019}';
    for (i, c) in text.char_indices() {
        match (start, is_part(c)) {
            (None, true) => start = Some(i),
            (Some(s), false) => {
                out.push(span(text, s, i));
                start = None;
            }
            _ => {}
        }
    }
    if let Some(s) = start {
        out.push(span(text, s, text.len()));
    }
    out
}

fn span(text: &str, start: usize, end: usize) -> Span {
    let word = &text[start..end];
    Span { start, end, core: lower(word).replace('\u{2019}', "'"), capital: word.chars().next().is_some_and(char::is_uppercase) }
}

fn same_word(heard: &str, said: &str) -> bool {
    heard == said
        || ALIKE.iter().any(|group| group.contains(&heard) && group.contains(&said))
        || (said.chars().count() >= 4 && heard.chars().next() == said.chars().next() && edit_distance(heard, said) <= 1)
}

/// The wake word starts a sentence or clause: the text's start, after
/// punctuation, or written with a capital the way a recognizer starts a sentence.
fn starts_clause(text: &str, word: &Span) -> bool {
    let before = text[..word.start].trim_end();
    before.is_empty() || before.ends_with(['.', '!', '?', ',', ';', ':', '\n']) || word.capital
}

/// Takes "in ninja mode" from the start or the end of a request.
fn take_mode(request: &str) -> (String, Option<SaidMode>) {
    let trim = |s: &str| s.trim_matches(|c: char| c.is_whitespace() || matches!(c, ',' | '.' | ';' | ':' | '-')).to_string();
    let request = trim(request);
    let lowered = request.to_ascii_lowercase();
    for (phrase, mode) in MODES {
        if lowered.starts_with(phrase) && lowered[phrase.len()..].starts_with([' ', ',', ':', ';']) {
            return (trim(&request[phrase.len()..]), Some(*mode));
        }
        if let Some(head) = lowered.strip_suffix(phrase)
            && head.ends_with([' ', ','])
        {
            return (trim(&request[..head.len()]), Some(*mode));
        }
    }
    (request, None)
}

/// Code words: coding work goes to Code ("fix the failing test in the flowship repo").
const CODE_WORDS: &[&str] = &[
    "code", "coding", "codebase", "repo", "repository", "refactor", "refactoring", "commit", "compile", "compiler", "lint", "linter", "typescript",
    "javascript", "endpoint", "api", "function", "npm", "pnpm", "cargo", "git", "bug", "bugs", "debug",
];
const CODE_PHRASES: &[&str] = &["pull request", "unit test", "unit tests", "test suite", "stack trace", "build error", "failing test", "failing tests"];
/// Words before "code" that make it something else: a promo code, VS Code.
const NOT_CODE: &[&str] = &[
    "zip", "promo", "discount", "coupon", "verification", "access", "qr", "area", "dress", "postal", "security", "confirmation", "gift", "vs", "studio",
    "country", "bar", "morse", "pin",
];
/// Requests that only open something stay with Agent, whatever they open.
const OPENS: &[&str] = &["open", "launch", "show", "start", "go", "switch"];

/// Whether a request is coding work for Code rather than Agent.
pub fn wants_code(request: &str) -> bool {
    let lowered = lower(request);
    if CODE_PHRASES.iter().any(|p| lowered.contains(p)) {
        return true;
    }
    let words: Vec<String> = spans(request).into_iter().map(|s| s.core).collect();
    if words.first().is_some_and(|w| OPENS.contains(&w.as_str())) {
        return false;
    }
    words.iter().enumerate().any(|(i, w)| CODE_WORDS.contains(&w.as_str()) && !(matches!(w.as_str(), "code" | "coding") && i > 0 && NOT_CODE.contains(&words[i - 1].as_str())))
}

/// Finds the wake word in a transcript and splits it into what to type and
/// what to ask Flow. `wake_word` is "Hey Flow" or the user's own words.
pub fn find_wake(transcript: &str, wake_word: &str) -> Option<Wake> {
    let wake: Vec<String> = spans(wake_word).into_iter().map(|s| s.core).collect();
    if wake.is_empty() {
        return None;
    }
    let words = spans(transcript);
    for i in 0..words.len().saturating_sub(wake.len() - 1) {
        if !(0..wake.len()).all(|k| same_word(&words[i + k].core, &wake[k])) || !starts_clause(transcript, &words[i]) {
            continue;
        }
        let after = &transcript[words[i + wake.len() - 1].end..];
        let (request, mode) = take_mode(after);
        let request_words = spans(&request);
        let Some(first) = request_words.first() else { continue };
        if request_words.len() < MIN_REQUEST_WORDS || NOT_A_REQUEST.contains(&first.core.as_str()) {
            continue;
        }
        let before = transcript[..words[i].start].trim_end().trim_end_matches([',', ';', ':', '-']).trim_end().to_string();
        let request = capitalize(request.trim_end_matches(['.', '!']).trim());
        let code = wants_code(&request);
        return Some(Wake { before, request, mode, code });
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEY_FLOW: &str = "Hey Flow";

    #[test]
    fn the_users_example() {
        let wake = find_wake("Hey Ashlee, the deck is ready. Hey Flow, in ninja mode send this email to all of my staff.", HEY_FLOW).unwrap();
        assert_eq!(wake.before, "Hey Ashlee, the deck is ready.");
        assert_eq!(wake.request, "Send this email to all of my staff");
        assert_eq!(wake.mode, Some(SaidMode::Ninja));
        assert!(!wake.code);
    }

    #[test]
    fn requests_alone_modes_and_spellings() {
        let wake = find_wake("hey flow open deltamath", HEY_FLOW).unwrap();
        assert_eq!((wake.before.as_str(), wake.request.as_str(), wake.mode), ("", "Open deltamath", None));
        let wake = find_wake("Hey Flow, send this to my staff in ninja mode.", HEY_FLOW).unwrap();
        assert_eq!((wake.request.as_str(), wake.mode), ("Send this to my staff", Some(SaidMode::Ninja)));
        let wake = find_wake("Hey Flow, in watch mode, do my DeltaMath homework.", HEY_FLOW).unwrap();
        assert_eq!((wake.request.as_str(), wake.mode), ("Do my DeltaMath homework", Some(SaidMode::Watch)));
        // What recognizers write for "Hey Flow".
        for heard in ["Hey, Flow, open Safari.", "Hay flow, open Safari", "Hey Flo, open Safari.", "HEY FLOW open Safari"] {
            assert_eq!(find_wake(heard, HEY_FLOW).map(|w| w.request), Some("Open Safari".to_string()), "{heard}");
        }
        // The user's own wake word.
        let wake = find_wake("Thanks for the notes. Computer, open my calendar.", "Computer").unwrap();
        assert_eq!((wake.before.as_str(), wake.request.as_str()), ("Thanks for the notes.", "Open my calendar"));
        assert_eq!(find_wake("I bought a computer and returned it", "Computer"), None);
    }

    #[test]
    fn talking_about_the_wake_word_is_just_dictation() {
        for said in [
            "I said hey Flow and nothing happened.",
            "Hey Flow is the name of the assistant.",
            "Hey Flow.",
            "Hey Flow, thanks.",
            "Hey Floyd, can you send me the deck?",
            "Hey, slow down a little.",
            "The flow of the meeting was great.",
        ] {
            assert_eq!(find_wake(said, HEY_FLOW), None, "{said}");
        }
        assert_eq!(find_wake("anything", ""), None);
    }

    #[test]
    fn coding_work_goes_to_code() {
        assert!(find_wake("Hey Flow, fix the failing test in the flowship repo.", HEY_FLOW).unwrap().code);
        for code in ["refactor the settings function", "commit my changes", "open a pull request for this branch", "why does the build error say that"] {
            assert!(wants_code(code), "{code}");
        }
        for not in ["open the flowship repo in VS Code", "enter the promo code at checkout", "play Taylor Swift on Spotify", "send this email to my staff", "do my DeltaMath homework"] {
            assert!(!wants_code(not), "{not}");
        }
    }
}
