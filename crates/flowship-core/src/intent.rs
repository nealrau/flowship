//! Smart parsing: whether what was said while dictating is a request for
//! Flow, said without the wake word ("open Safari", "do my DeltaMath
//! homework"), or words to type.
//!
//! Careful on purpose, because the talk key means "type this". A dictation is
//! handed to Flow by itself only when it is certain: the assistant was called
//! by name ("Flow, open Safari"), or a command about the computer was said
//! where there is no text field to type into. A request that could as well be
//! a sentence for someone else ("close the window", said into a chat box) is
//! `Unsure`: the app asks the person, and types it when they do not answer.
//! Everything else is dictation, as before.
//!
//! The wake word itself is `wake::find_wake`; this is asked only when it
//! found none.

use crate::known::{Known, KnownKind, Lexicon, mentions};
use crate::token::capitalize;
use crate::wake::{BROWSERS, COMMANDS, SCHOOL_WORDS, SaidMode, WEB_WORDS, Wake, names_browser, names_learning_site, same_word, spans, take_mode, wants_code};

/// What a dictation with no wake word is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Intent {
    /// Words to type.
    Dictation,
    /// A request for Flow: nothing is typed.
    Request(Wake),
    /// It reads like a request, and it could be dictation: the person is asked.
    Unsure(Wake),
}

/// Where the words would be typed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Place {
    /// A text field has the keyboard focus (or it cannot be told).
    pub editable: bool,
    /// The field belongs to an AI assistant, a code editor, or a terminal,
    /// where people dictate commands all day ("fix the failing test").
    pub prompt_box: bool,
}

/// A dictation longer than this is prose, whatever it starts with.
const MAX_WORDS: usize = 40;
/// A bare command with nothing about the computer in it is asked about only when it is this short.
const SHORT: usize = 12;

/// Words of `COMMANDS` that ask politely instead of naming the action.
const LEADS: &[&str] = &["please", "can", "could", "would", "will"];

/// Things on a computer a request is about: "close the window", "turn up the volume".
const COMPUTER_WORDS: &[&str] = &[
    "window",
    "windows",
    "app",
    "apps",
    "application",
    "applications",
    "file",
    "files",
    "folder",
    "folders",
    "desktop",
    "screen",
    "screenshot",
    "settings",
    "volume",
    "brightness",
    "wifi",
    "bluetooth",
    "dock",
    "downloads",
    "trash",
    "finder",
    "page",
    "music",
    "song",
    "playlist",
    "video",
    "clipboard",
    "inbox",
    "calendar",
    "reminder",
    "reminders",
    "timer",
    "alarm",
];

/// Words that show the sentence is for a person: Flow is not "you" once the
/// polite start ("can you") is taken off, and it does not hear about "we".
const TALK: &[&str] = &[
    "i", "i'm", "i'll", "i've", "i'd", "we", "we're", "we'll", "we've", "you", "your", "you're", "you'll", "yours", "us", "let's", "he", "she", "they", "he's", "she's", "they're", "his", "her",
    "their",
];

/// "this email", "that tab": the request points at what is on screen.
const POINTING: &[&str] = &["this", "that", "these", "those"];

/// The assistant's name in the wake word: "Flow" in "Hey Flow". A wake word
/// of one word is the name itself, which `find_wake` already looks for.
fn name_of(wake_word: &str) -> Vec<String> {
    let words: Vec<String> = spans(wake_word).into_iter().map(|s| s.core).collect();
    if words.len() >= 2 { words[1..].to_vec() } else { Vec::new() }
}

/// Reads a dictation in which `find_wake` found no wake word.
pub fn classify(transcript: &str, wake_word: &str, known: &[Known], lexicon: Option<&Lexicon>, place: Place) -> Intent {
    let text = transcript.trim();
    let words = spans(text);
    if words.len() < 2 || words.len() > MAX_WORDS {
        return Intent::Dictation;
    }
    // "Flow, open Safari": the assistant called by name at the very start.
    let name = name_of(wake_word);
    let mut at = 0;
    let addressed = !name.is_empty() && words.len() > name.len() && (0..name.len()).all(|k| same_word(&words[k].core, &name[k]));
    if addressed {
        at = name.len();
    }
    // "Please", "can you", "could you please": asked politely.
    let mut asked = false;
    loop {
        match (words.get(at).map(|w| w.core.as_str()), words.get(at + 1).map(|w| w.core.as_str())) {
            (Some("please"), _) => at += 1,
            (Some("can" | "could" | "would" | "will"), Some("you")) => {
                asked = true;
                at += 2;
            }
            _ => break,
        }
    }
    let Some(start) = words.get(at) else { return Intent::Dictation };
    let (request, mode) = take_mode(&text[start.start..]);
    let said = spans(&request);
    let Some(verb) = said.first() else { return Intent::Dictation };
    if said.len() < 2 || !COMMANDS.contains(&verb.core.as_str()) || LEADS.contains(&verb.core.as_str()) {
        return Intent::Dictation;
    }
    let cores: Vec<String> = said.iter().map(|s| s.core.clone()).collect();
    let has = |list: &[&str]| cores.iter().any(|w| list.contains(&w.as_str()));

    // What the request is about: an app, a site, a browser, a part of the computer, a project's code, a mode.
    let names_known = mentions(&request, known, lexicon).iter().any(|k| matches!(k.kind, KnownKind::App | KnownKind::Site));
    // A browser by name wherever it is said ("switch to Chrome"); one that is also a word needs its capital ("Arc").
    let browser = said.iter().any(|w| BROWSERS.iter().any(|b| b.eq_ignore_ascii_case(&w.core) && (w.capital || matches!(w.core.as_str(), "safari" | "chrome" | "firefox" | "chromium" | "vivaldi"))));
    let computer = names_known || browser || names_browser(&cores) || names_learning_site(&cores) || has(WEB_WORDS) || has(COMPUTER_WORDS) || wants_code(&request) || said_mode(mode);
    // "Do my homework", "finish the assignment for me": schoolwork handed over.
    let for_me = cores.windows(2).any(|w| w[0] == "for" && w[1] == "me");
    let school = has(SCHOOL_WORDS) && (cores.iter().any(|w| w == "my") || for_me);
    let about = computer || school;
    let pointing = cores.iter().skip(1).take(3).any(|w| POINTING.contains(&w.as_str()));
    let talk = has(TALK);

    let wake = Wake { before: String::new(), request: capitalize(request.trim_end_matches(['.', '!', '?']).trim()), mode, code: wants_code(&request) };
    if addressed {
        return Intent::Request(wake);
    }
    // Commands are what people type to an assistant or a terminal: only the name hands one to Flow there.
    if place.prompt_box {
        return Intent::Dictation;
    }
    // No text field: there is nowhere to type, so a command about the computer is for Flow.
    let free = !place.editable;
    match (about, talk, free) {
        (true, false, true) => Intent::Request(wake),
        (true, false, false) | (true, true, true) => Intent::Unsure(wake),
        (true, true, false) => Intent::Dictation,
        (false, false, true) if pointing || for_me || asked || said.len() <= SHORT => Intent::Unsure(wake),
        _ => Intent::Dictation,
    }
}

/// A mode was said with the word "mode" ("in ghost mode"): only Flow has modes.
fn said_mode(mode: Option<SaidMode>) -> bool {
    mode.is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEY_FLOW: &str = "Hey Flow";
    const FIELD: Place = Place { editable: true, prompt_box: false };
    const NO_FIELD: Place = Place { editable: false, prompt_box: false };
    const PROMPT_BOX: Place = Place { editable: true, prompt_box: true };

    fn read(text: &str, place: Place) -> Intent {
        let known = vec![Known::new(KnownKind::Site, "DeltaMath").detail("https://www.deltamath.com").app("Safari").uses(40), Known::new(KnownKind::App, "Notes")];
        classify(text, HEY_FLOW, &known, None, place)
    }

    fn request(intent: &Intent) -> Option<&str> {
        match intent {
            Intent::Request(w) | Intent::Unsure(w) => Some(w.request.as_str()),
            Intent::Dictation => None,
        }
    }

    #[test]
    fn a_command_about_the_computer_with_no_text_field_is_a_request() {
        for said in [
            "Open Safari.",
            "open safari and do my DeltaMath assignment",
            "Do my DeltaMath homework",
            "Close all windows except Safari",
            "Switch to Chrome",
            "Find the DeltaMath tab and finish the assignment",
            "Turn up the volume",
            "Please open Safari",
            "Can you open the downloads folder?",
            "Do the AP Music Theory assignment for me in Safari",
            "In ghost mode, reply to Ashlee",
        ] {
            assert!(matches!(read(said, NO_FIELD), Intent::Request(_)), "{said}");
        }
        assert_eq!(request(&read("Open Safari.", NO_FIELD)), Some("Open Safari"));
        assert_eq!(request(&read("Can you open the downloads folder?", NO_FIELD)), Some("Open the downloads folder"));
        match read("In ghost mode, reply to Ashlee", NO_FIELD) {
            Intent::Request(w) => assert_eq!((w.request.as_str(), w.mode), ("Reply to Ashlee", Some(SaidMode::Ghost))),
            other => panic!("{other:?}"),
        }
        match read("Fix the failing test in the flowship repo", NO_FIELD) {
            Intent::Request(w) => assert!(w.code),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn the_same_command_in_a_text_field_is_asked_about() {
        for said in ["Open Safari.", "Do my DeltaMath homework", "Close all windows except Safari", "Find the DeltaMath tab and finish the assignment", "Can you open the downloads folder?"] {
            assert!(matches!(read(said, FIELD), Intent::Unsure(_)), "{said}");
        }
    }

    #[test]
    fn the_name_at_the_start_is_always_a_request() {
        for place in [FIELD, NO_FIELD, PROMPT_BOX] {
            for said in ["Flow, open Safari.", "Flow open Safari", "Flo, can you send this email to my staff", "Flow, please fix the failing test"] {
                assert!(matches!(read(said, place), Intent::Request(_)), "{said} {place:?}");
            }
        }
        assert_eq!(request(&read("Flo, can you send this email to my staff", FIELD)), Some("Send this email to my staff"));
        // The name with no command after it is a sentence about something called Flow.
        for said in ["Flow charts are due Friday", "Flow is the name of the assistant", "Flow"] {
            assert_eq!(read(said, FIELD), Intent::Dictation, "{said}");
        }
        // A wake word of one word has no separate name: `find_wake` looks for it.
        assert_eq!(classify("Computer charts are due", "Computer", &[], None, FIELD), Intent::Dictation);
    }

    #[test]
    fn sentences_for_people_stay_dictation() {
        for said in [
            "Send me the report by Friday",
            "Check this out",
            "Make sure to call your mom",
            "Tell Ashlee the deck is ready",
            "Open the door",
            "Do you want to grab lunch tomorrow?",
            "Let me know when you are free",
            "Hey Ashlee, the deck is ready.",
            "The window was open all night",
            "Thanks, see you then",
            "Add milk and eggs to the list",
            "Close the window when you leave",
            "Open the link I sent you in Safari",
        ] {
            assert_eq!(read(said, FIELD), Intent::Dictation, "{said}");
        }
        // Long prose is never a request, whatever it starts with.
        let long = "Open Safari ".to_string() + &"and then keep going with the plan we talked about ".repeat(6);
        assert_eq!(read(&long, NO_FIELD), Intent::Dictation);
        assert_eq!(read("Open", NO_FIELD), Intent::Dictation);
        assert_eq!(read("", NO_FIELD), Intent::Dictation);
    }

    #[test]
    fn with_no_text_field_a_doubtful_command_is_asked_about() {
        // Words for a person in it, or nothing about the computer: Flow asks instead of acting.
        for said in ["Open the link I sent you in Safari", "Email this to John", "Summarize this", "Search for flights to Boston", "Send the report to Ashlee", "Can you book a table for two"] {
            assert!(matches!(read(said, NO_FIELD), Intent::Unsure(_)), "{said}");
        }
        // Not a command at all: dictation, wherever it is said.
        for said in ["The deck is ready", "Thanks, see you then", "What time is the meeting"] {
            assert_eq!(read(said, NO_FIELD), Intent::Dictation, "{said}");
        }
    }

    #[test]
    fn commands_typed_to_an_assistant_or_a_terminal_are_typed() {
        for said in ["Open Safari.", "Fix the failing test in the flowship repo", "Do my DeltaMath homework", "Refactor this function", "Run the tests and commit"] {
            assert_eq!(read(said, PROMPT_BOX), Intent::Dictation, "{said}");
        }
        assert_eq!(read("Open Safari.", Place { editable: false, prompt_box: true }), Intent::Dictation);
    }

    #[test]
    fn what_the_mac_knows_counts_only_as_an_app_or_a_site() {
        // "Notes" is an ordinary word: it counts when the request points at the app.
        assert!(matches!(read("Open Notes", NO_FIELD), Intent::Request(_)));
        let people = vec![Known::new(KnownKind::Person, "Ashlee Smith")];
        assert_eq!(classify("Send Ashlee the notes from today", HEY_FLOW, &people, None, FIELD), Intent::Dictation);
        // Nothing learned from the Mac: browsers and the parts of a computer are still known.
        assert!(matches!(classify("Open Safari", HEY_FLOW, &[], None, NO_FIELD), Intent::Request(_)));
        assert!(matches!(classify("Take a screenshot", HEY_FLOW, &[], None, NO_FIELD), Intent::Request(_)));
    }
}
