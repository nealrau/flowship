//! Flow asks the person a question mid-task (owner: "let flow ask the user
//! questions in other tasks with A, B, C or type yourself style answers").
//! Pure rules; the app's `agent/ask.rs` runs them on the notch, the Agent
//! screen, the keyboard and the voice listener.
//!
//! - A question is short, with 2 to 4 short choices labelled A, B, C, D, and
//!   (unless Flow says otherwise) a field to type an answer of one's own.
//! - The model hears the answer as plain words: "The person chose B: <text>",
//!   "The person typed: <text>", that they skipped, or that nobody answered in
//!   `WAIT_SECS`, after which Flow says what it waits for and stops.
//! - On the keyboard, after Tab opens the question, A to D or 1 to 4 pick a
//!   choice at once while the field is empty (`key_choice`).
//! - Said aloud while Flow listens during a task, "A", "option two" or the
//!   choice's own words pick it (`spoken_choice`), matched here, with no model.

/// Fewest and most choices a question may offer.
pub const MIN_OPTIONS: usize = 2;
pub const MAX_OPTIONS: usize = 4;
/// Longest question, choice, reason and typed answer, in characters.
pub const QUESTION_CHARS: usize = 200;
pub const OPTION_CHARS: usize = 80;
pub const WHY_CHARS: usize = 160;
pub const TYPED_CHARS: usize = 500;
/// How long Flow waits for an answer before it stops asking.
pub const WAIT_SECS: u64 = 300;

/// A question as the model asked it, checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    pub question: String,
    pub options: Vec<String>,
    pub allow_typed: bool,
    pub why: Option<String>,
}

/// Collapses runs of white space and trims.
fn tidy(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

impl Question {
    /// Checks a question: words to ask, 2 to 4 distinct short choices. The
    /// error is what the model hears, so it can ask again correctly.
    pub fn new(question: &str, options: &[String], allow_typed: bool, why: Option<&str>) -> Result<Question, String> {
        let question = tidy(question);
        if question.is_empty() {
            return Err("ask_person needs a question.".into());
        }
        if question.chars().count() > QUESTION_CHARS {
            return Err(format!("Keep the question under {QUESTION_CHARS} characters."));
        }
        let options: Vec<String> = options.iter().map(|o| tidy(o)).collect();
        if options.len() < MIN_OPTIONS || options.len() > MAX_OPTIONS {
            return Err(format!("Give {MIN_OPTIONS} to {MAX_OPTIONS} options."));
        }
        if options.iter().any(String::is_empty) {
            return Err("An option is empty.".into());
        }
        if options.iter().any(|o| o.chars().count() > OPTION_CHARS) {
            return Err(format!("Keep each option under {OPTION_CHARS} characters."));
        }
        for (i, a) in options.iter().enumerate() {
            if options[..i].iter().any(|b| b.eq_ignore_ascii_case(a)) {
                return Err("Two options are the same.".into());
            }
        }
        let why = why.map(tidy).filter(|w| !w.is_empty()).map(|w| w.chars().take(WHY_CHARS).collect());
        Ok(Question { question, options, allow_typed, why })
    }
}

/// How a question ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reply {
    /// The person picked a choice (by index).
    Chose(usize),
    /// The person typed an answer of their own.
    Typed(String),
    /// The person skipped (Esc, or Skip).
    Skipped,
    /// Nobody answered in `WAIT_SECS`.
    TimedOut,
    /// The task was stopped while it waited.
    Stopped,
}

/// The letter of choice `index`: A, B, C, D.
pub fn letter(index: usize) -> char {
    (b'A' + (index.min(25)) as u8) as char
}

/// What the model hears as the tool's result.
pub fn reply_text(question: &Question, reply: &Reply) -> String {
    match reply {
        Reply::Chose(i) => match question.options.get(*i) {
            Some(text) => format!("The person chose {}: {text}", letter(*i)),
            None => "The person skipped this question; decide sensibly, or stop if it truly needs them.".into(),
        },
        Reply::Typed(text) => format!("The person typed: {}", text.trim().chars().take(TYPED_CHARS).collect::<String>()),
        Reply::Skipped => "The person skipped this question; decide sensibly, or stop if it truly needs them.".into(),
        Reply::TimedOut => format!("No answer came in {} minutes. Do not ask again: finish now (ending needs_person) and say in one sentence what you are waiting for from them.", WAIT_SECS / 60),
        Reply::Stopped => "Stopped.".into(),
    }
}

/// A typed answer, checked: trimmed, not empty, not too long.
pub fn typed(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()).then(|| text.chars().take(TYPED_CHARS).collect())
}

/// A key pressed in the open question (after Tab): A to D or 1 to 4 pick
/// that choice while the field is empty and the choice exists; anything
/// else is typing. `key` is the key's text, as the page reads it.
pub fn key_choice(key: &str, options: usize, field_empty: bool) -> Option<usize> {
    if !field_empty {
        return None;
    }
    let mut chars = key.chars();
    let (Some(c), None) = (chars.next(), chars.next()) else { return None };
    let index = match c.to_ascii_lowercase() {
        'a'..='d' => c.to_ascii_lowercase() as usize - 'a' as usize,
        '1'..='4' => c as usize - '1' as usize,
        _ => return None,
    };
    (index < options).then_some(index)
}

/// Words around a choice that say nothing about which: "option two", "I'll go with B please".
const FILLER: &[&str] = &[
    "option", "choice", "number", "answer", "letter", "the", "a", "an", "i", "ill", "id", "choose", "pick", "go", "with", "lets", "let", "us", "please", "um", "uh", "er", "erm", "okay", "ok", "so",
    "say", "take", "want", "one", "its", "it", "is", "that", "use",
];

/// Lower case, letters and digits only, split into words ("Option B." is ["option", "b"]).
fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .chars()
        .map(|c| {
            if c.is_alphanumeric() {
                c
            } else if c == '\'' || c == '\u{2019}' {
                '\0'
            } else {
                ' '
            }
        })
        .filter(|c| *c != '\0')
        .collect::<String>()
        .split_whitespace()
        .map(str::to_string)
        .collect()
}

/// A word that names a choice's place: a letter as heard ("bee", "see"), a digit, or "two", "second".
fn place_word(word: &str, after_marker: bool) -> Option<usize> {
    let index = match word {
        "a" | "eh" | "ay" | "1" | "first" | "one" => 0,
        "b" | "bee" | "be" | "2" | "two" | "second" => 1,
        "c" | "see" | "sea" | "3" | "three" | "third" => 2,
        "d" | "dee" | "4" | "four" | "fourth" => 3,
        // Heard for "two" and "four", but common words too: only right after "option", "number" or "choice".
        "to" | "too" if after_marker => 1,
        "for" | "fore" if after_marker => 3,
        _ => return None,
    };
    Some(index)
}

/// Which choice an utterance picks, if it clearly picks one: its letter or
/// number ("B", "option two", "the second one"), or a choice's own words
/// ("the blue one" for "Blue"). None when it is anything else, so a note to
/// the task is never taken as an answer by mistake. `name` and `wake_word`
/// (Flow's name, said first) are dropped.
pub fn spoken_choice(utterance: &str, options: &[String], name: &str, wake_word: &str) -> Option<usize> {
    let mut said = words(utterance);
    let drop: Vec<String> = words(name).into_iter().chain(words(wake_word)).collect();
    said.retain(|w| !drop.contains(w));
    if said.is_empty() || said.len() > 8 {
        return None;
    }
    // A choice's own words: every word of exactly one choice, and little else.
    let own: Vec<usize> = options
        .iter()
        .enumerate()
        .filter(|(_, o)| {
            let ow = words(o);
            !ow.is_empty() && ow.iter().all(|w| said.contains(w)) && said.iter().filter(|w| !ow.contains(w) && !FILLER.contains(&w.as_str())).count() == 0
        })
        .map(|(i, _)| i)
        .collect();
    if own.len() == 1 {
        return own.first().copied();
    }
    // Its place: one place word, the rest filler.
    let mut found = None;
    let mut marker = false;
    for w in &said {
        let w = w.as_str();
        if let Some(i) = place_word(w, marker).filter(|i| *i < options.len()) {
            // "a" and "one" are filler too ("pick a", "the second one"): count them only when nothing else names a place.
            if matches!(w, "a" | "one") && said.iter().any(|o| o != w && place_word(o, true).is_some()) {
                continue;
            }
            if found.is_some_and(|f| f != i) {
                return None;
            }
            found = Some(i);
        } else if !FILLER.contains(&w) {
            return None;
        }
        marker = matches!(w, "option" | "number" | "choice" | "letter");
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opts(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn ask_questions_are_short_with_two_to_four_distinct_choices() {
        let q = Question::new("  Which  file? ", &opts(&["Report v2.pdf", " Report final.pdf "]), true, Some(" Two match. ")).unwrap();
        assert_eq!(q.question, "Which file?");
        assert_eq!(q.options, opts(&["Report v2.pdf", "Report final.pdf"]));
        assert_eq!(q.why.as_deref(), Some("Two match."));
        assert!(Question::new("", &opts(&["a", "b"]), true, None).is_err());
        assert!(Question::new("Which?", &opts(&["only"]), true, None).is_err());
        assert!(Question::new("Which?", &opts(&["a", "b", "c", "d", "e"]), true, None).is_err());
        assert!(Question::new("Which?", &opts(&["a", " "]), true, None).is_err());
        assert!(Question::new("Which?", &opts(&["Blue", "blue"]), true, None).is_err());
        assert!(Question::new(&"x".repeat(QUESTION_CHARS + 1), &opts(&["a", "b"]), true, None).is_err());
        assert!(Question::new("Which?", &opts(&[&"x".repeat(OPTION_CHARS + 1), "b"]), true, None).is_err());
        assert_eq!(Question::new("Which?", &opts(&["a", "b"]), false, Some("  ")).unwrap().why, None);
    }

    #[test]
    fn ask_answers_reach_the_model_in_plain_words() {
        let q = Question::new("Which account?", &opts(&["Work", "Personal", "Both"]), true, None).unwrap();
        assert_eq!(reply_text(&q, &Reply::Chose(1)), "The person chose B: Personal");
        assert_eq!(reply_text(&q, &Reply::Chose(0)), "The person chose A: Work");
        assert_eq!(reply_text(&q, &Reply::Typed("  the shared one ".into())), "The person typed: the shared one");
        assert!(reply_text(&q, &Reply::Skipped).starts_with("The person skipped this question; decide sensibly, or stop if it truly needs them"));
        assert!(reply_text(&q, &Reply::Chose(9)).starts_with("The person skipped"), "a choice that is not there is no answer");
        let late = reply_text(&q, &Reply::TimedOut);
        assert!(late.contains("5 minutes") && late.contains("needs_person") && late.contains("what you are waiting for"));
        assert_eq!(reply_text(&q, &Reply::Stopped), "Stopped.");
        assert_eq!((letter(0), letter(3)), ('A', 'D'));
        assert_eq!(typed("  "), None);
        assert_eq!(typed(" yes ").as_deref(), Some("yes"));
        assert_eq!(typed(&"y".repeat(TYPED_CHARS + 9)).map(|t| t.chars().count()), Some(TYPED_CHARS));
        assert_eq!(WAIT_SECS, 5 * 60);
    }

    #[test]
    fn ask_letters_and_numbers_pick_only_an_existing_choice_in_an_empty_field() {
        assert_eq!(key_choice("a", 3, true), Some(0));
        assert_eq!(key_choice("B", 3, true), Some(1));
        assert_eq!(key_choice("3", 3, true), Some(2));
        assert_eq!(key_choice("d", 3, true), None, "there is no D");
        assert_eq!(key_choice("4", 4, true), Some(3));
        assert_eq!(key_choice("b", 3, false), None, "typing a word that starts with b");
        assert_eq!(key_choice("e", 4, true), None);
        assert_eq!(key_choice("Enter", 4, true), None);
        assert_eq!(key_choice("", 4, true), None);
    }

    #[test]
    fn ask_spoken_answers_match_locally_and_only_when_clear() {
        let colors = opts(&["Blue", "Dark green", "Red"]);
        for (said, want) in [
            ("B", Some(1)),
            ("b.", Some(1)),
            ("Bee", Some(1)),
            ("option two", Some(1)),
            ("Option 2", Some(1)),
            ("option to", Some(1)),
            ("the second one", Some(1)),
            ("A", Some(0)),
            ("pick a", Some(0)),
            ("the first one", Some(0)),
            ("Flow, C please", Some(2)),
            ("dark green", Some(1)),
            ("the blue one", Some(0)),
            ("I'll go with red", Some(2)),
            ("D", None),
            ("go to the store", None),
            ("blue or red", None),
            ("make it bigger and then send it to Sam", None),
            ("", None),
        ] {
            assert_eq!(spoken_choice(said, &colors, "Flow", "hey flow"), want, "{said:?}");
        }
        let four = opts(&["Monday", "Tuesday", "Wednesday", "Thursday"]);
        assert_eq!(spoken_choice("number four", &four, "Flow", ""), Some(3));
        assert_eq!(spoken_choice("for", &four, "Flow", ""), None, "\"for\" alone is not four");
        assert_eq!(spoken_choice("Thursday", &four, "Flow", ""), Some(3));
    }
}
