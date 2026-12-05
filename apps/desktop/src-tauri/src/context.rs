//! Smart mode helpers that read the field context: names seen near the cursor
//! and the hint list ("contextual strings") given to the speech recognizer.
//! Pure functions; the context itself is held in memory for one dictation only.

use flowship_core::DictEntry;

/// Capitalized words that are not names. Kept short on purpose: a false name
/// only matters if a dictated word sounds like it, and `apply_context_names`
/// already requires a close phonetic match.
const NOT_NAMES: &[&str] = &[
    "The",
    "This",
    "That",
    "These",
    "Those",
    "There",
    "Then",
    "Than",
    "They",
    "Them",
    "Their",
    "What",
    "When",
    "Where",
    "Which",
    "Who",
    "Why",
    "How",
    "And",
    "But",
    "For",
    "Not",
    "You",
    "Your",
    "Yours",
    "Our",
    "Ours",
    "His",
    "Her",
    "Hers",
    "Its",
    "Was",
    "Were",
    "Are",
    "Has",
    "Have",
    "Had",
    "Will",
    "Would",
    "Could",
    "Should",
    "Can",
    "May",
    "Might",
    "Must",
    "Shall",
    "Did",
    "Does",
    "Done",
    "Yes",
    "Yeah",
    "Okay",
    "Hey",
    "Hello",
    "Hi",
    "Dear",
    "Thanks",
    "Thank",
    "Please",
    "Sorry",
    "Best",
    "Regards",
    "Cheers",
    "Sent",
    "From",
    "Subject",
    "Reply",
    "Forward",
    "Inbox",
    "Draft",
    "Drafts",
    "Today",
    "Tomorrow",
    "Yesterday",
    "Just",
    "Now",
    "New",
    "Also",
    "Some",
    "All",
    "Any",
    "One",
    "Two",
    "Three",
    "With",
    "Without",
    "About",
    "After",
    "Before",
    "Into",
    "Over",
    "Under",
    "Here",
    "Well",
    "Good",
    "Great",
    "Sure",
    "Let",
    "Lets",
    "Let's",
    "Maybe",
    "Message",
    "Messages",
    "Chat",
    "Search",
    "Settings",
    "File",
    "Edit",
    "View",
    "Window",
    "Help",
    "Home",
    "Untitled",
    "Close",
    "Open",
    "Save",
    "Cancel",
    "Send",
    "Share",
];

/// Most names Smart mode will use from one context.
pub const MAX_NAMES: usize = 40;
/// Most hints handed to the recognizer.
pub const MAX_CONTEXTUAL_STRINGS: usize = 100;

fn looks_like_name(word: &str) -> bool {
    let mut chars = word.chars();
    let Some(first) = chars.next() else { return false };
    if !first.is_uppercase() {
        return false;
    }
    let len = word.chars().count();
    if !(3..=24).contains(&len) {
        return false;
    }
    // "Ashlee", "McKenzie", "O'Brien", "Zoë"; not "NASA" or "iPhone" or "R2D2".
    let rest: Vec<char> = chars.collect();
    let letters_ok = rest.iter().all(|c| c.is_alphabetic() || *c == '\'' || *c == '\u{2019}');
    let has_lower = rest.iter().any(|c| c.is_lowercase());
    let uppers = word.chars().filter(|c| c.is_uppercase()).count();
    letters_ok && has_lower && uppers <= 2 && !NOT_NAMES.contains(&word)
}

/// Extracts likely names from text around the field (recipients, chat
/// participants, nearby lines) and the window title. A capitalized word in the
/// middle of a sentence counts. A word that starts a sentence or line counts
/// only when it heads a short line (a chat sender, a recipient row) and never
/// appears in lowercase. Labels such as "To:" make the next word a list item,
/// not a sentence start. Order: first seen first; duplicates removed.
pub fn extract_names(nearby_text: &str, window_title: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    let mut sentence_starts: Vec<String> = Vec::new();
    for source in [nearby_text, window_title] {
        for line in source.lines() {
            let mut at_sentence_start = true;
            for raw in line.split_whitespace() {
                let word = raw.trim_matches(|c: char| !c.is_alphanumeric() && c != '\'' && c != '\u{2019}');
                let word = word.strip_suffix("'s").or_else(|| word.strip_suffix("\u{2019}s")).unwrap_or(word);
                if looks_like_name(word) {
                    if at_sentence_start {
                        sentence_starts.push(word.to_string());
                    } else if !names.iter().any(|n| n == word) {
                        names.push(word.to_string());
                    }
                }
                at_sentence_start = raw.ends_with(['.', '!', '?']);
            }
        }
    }
    // A sentence-start word counts when the text has it nowhere else in lowercase.
    let lower_text = format!("{nearby_text} {window_title}");
    for word in sentence_starts {
        if names.contains(&word) {
            continue;
        }
        let lower = word.to_lowercase();
        let appears_lower = lower_text.split(|c: char| !c.is_alphanumeric()).any(|w| w == lower);
        if !appears_lower && is_line_start_list(nearby_text, &word) {
            names.push(word);
        }
    }
    names.truncate(MAX_NAMES);
    names
}

/// True when `word` starts a short line (a header row such as "Ashlee Smith" or
/// "Bob:" in a chat), which is how participant names usually appear.
fn is_line_start_list(text: &str, word: &str) -> bool {
    text.lines().any(|line| {
        let line = line.trim();
        line.starts_with(word) && line.split_whitespace().count() <= 4 && !line.ends_with('.')
    })
}

/// Hints for the recognizer: dictionary terms first (the user's own words),
/// then names from context. Case-insensitive duplicates are dropped.
pub fn contextual_strings(dictionary: &[DictEntry], names: &[String], max: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut push = |s: &str| {
        let s = s.trim();
        if s.is_empty() || s.chars().count() > 60 || out.len() >= max {
            return;
        }
        if !out.iter().any(|o| o.eq_ignore_ascii_case(s)) {
            out.push(s.to_string());
        }
    };
    for d in dictionary {
        push(&d.term);
    }
    for n in names {
        push(n);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_recipient_and_participant_names() {
        let names = extract_names("To: Ashlee Smith, Bob Lee; Katherine\nThanks for the notes on the deck.", "Re: Q4 plan - Mail");
        assert!(names.contains(&"Ashlee".to_string()), "{names:?}");
        assert!(names.contains(&"Smith".to_string()), "{names:?}");
        assert!(names.contains(&"Bob".to_string()), "{names:?}");
        assert!(names.contains(&"Katherine".to_string()), "{names:?}");
        assert!(!names.contains(&"Thanks".to_string()));
    }

    #[test]
    fn mid_sentence_capitals_count_and_sentence_starts_need_support() {
        let names = extract_names("I talked to Priya about it. Sounds good to me. Meeting moved.", "");
        assert_eq!(names, vec!["Priya".to_string()]);
        let names = extract_names("Ashlee\nare you free later?", "");
        assert_eq!(names, vec!["Ashlee".to_string()]);
    }

    #[test]
    fn possessives_and_noise() {
        let names = extract_names("we need Ashlee's review and NASA data from the iPhone app", "");
        assert_eq!(names, vec!["Ashlee".to_string()]);
        assert!(extract_names("", "").is_empty());
    }

    #[test]
    fn contextual_strings_put_dictionary_first_and_dedupe() {
        let dict = vec![DictEntry { term: "FlowShip".into(), heard_as: None }, DictEntry { term: "kubectl".into(), heard_as: Some("cube cuddle".into()) }];
        let names = vec!["Ashlee".to_string(), "flowship".to_string()];
        assert_eq!(contextual_strings(&dict, &names, 100), vec!["FlowShip", "kubectl", "Ashlee"]);
        assert_eq!(contextual_strings(&dict, &names, 1), vec!["FlowShip"]);
    }
}

/// The name on the user's own account ("Neal Rau"), read once: macOS keeps
/// it in the account record. Speech models cannot hear the difference
/// between Neal and Neil, so this spelling wins whenever a name sounds like it.
pub fn own_name() -> Option<String> {
    static NAME: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    NAME.get_or_init(read_own_name).clone()
}

#[cfg(unix)]
fn read_own_name() -> Option<String> {
    // SAFETY: getpwuid returns a pointer into static storage or null; the
    // fields are read at once and copied, on a single call.
    unsafe {
        let entry = libc::getpwuid(libc::getuid());
        if entry.is_null() || (*entry).pw_gecos.is_null() {
            return None;
        }
        let gecos = std::ffi::CStr::from_ptr((*entry).pw_gecos).to_string_lossy().into_owned();
        // The full name is the first comma-separated field.
        let name = gecos.split(',').next().unwrap_or("").trim().to_string();
        (!name.is_empty()).then_some(name)
    }
}

/// Windows: the account's display name (idea 9, `platform::windows`).
#[cfg(windows)]
fn read_own_name() -> Option<String> {
    crate::platform::windows::own_full_name()
}

#[cfg(not(any(unix, windows)))]
fn read_own_name() -> Option<String> {
    None
}

/// Names for correcting what was heard: the ones near the cursor, plus the
/// user's own (the account's full name and the name they told Flow).
pub fn with_own_names(mut names: Vec<String>, display_name: &str) -> Vec<String> {
    let own = own_name().unwrap_or_default();
    for part in own.split_whitespace().chain(display_name.split_whitespace()) {
        let part = part.trim_matches(|c: char| !c.is_alphanumeric() && c != '\'' && c != '-');
        if part.chars().count() >= 2 && part.chars().next().is_some_and(char::is_uppercase) && !names.iter().any(|n| n == part) {
            names.push(part.to_string());
        }
    }
    names
}
