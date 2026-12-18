//! The wake word (D85): "Hey Flow" (or the user's own words) said while
//! dictating hands the rest of what was said to Flow. "Hey Ashlee, the deck
//! is ready. Hey Flow, in ghost mode send this email to all of my staff" types
//! the email as usual, then asks Flow to send it in Ghost mode.
//!
//! Careful on purpose, so talking about the wake word never triggers it: the
//! wake word must start a sentence or clause (after punctuation, or with a
//! capital) or be followed by a command ("hey flow send this"), and what
//! follows must read like a request ("I said hey Flow and nothing happened"
//! stays dictation).
//!
//! Routing (D87): work in a browser, on a site, or for school goes to Agent,
//! whatever it is about ("do the CodeHS in Safari"); Code takes only clear
//! coding work on a project (a repo, a commit, a failing test, a function).

use crate::known::{Known, KnownKind, Lexicon, apply_known_terms, mentions, squash};
use crate::text::edit_distance;
use crate::token::{capitalize, lower, render, tokenize};

/// Watch or Ghost, when the request says which ("in ghost mode").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaidMode {
    Watch,
    Ghost,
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
const NOT_A_REQUEST: &[&str] =
    &["is", "was", "and", "but", "or", "said", "says", "did", "didn't", "doesn't", "isn't", "wasn't", "nothing", "works", "worked", "thing", "feature", "word", "trigger", "thanks", "thank"];

/// Words that start a request when said to Flow ("send this", "can you open").
/// A request that starts with "the" or "a" needs one of them somewhere
/// ("the CodeHS assignment, do it"), and so does a wake word said mid-sentence
/// with no pause ("the deck is ready hey flow send this").
pub(crate) const COMMANDS: &[&str] = &[
    "do",
    "open",
    "send",
    "write",
    "reply",
    "make",
    "fix",
    "find",
    "check",
    "play",
    "pause",
    "finish",
    "complete",
    "solve",
    "answer",
    "fill",
    "book",
    "schedule",
    "add",
    "create",
    "delete",
    "remove",
    "move",
    "read",
    "summarize",
    "summarise",
    "type",
    "click",
    "go",
    "show",
    "start",
    "close",
    "quit",
    "turn",
    "set",
    "change",
    "put",
    "email",
    "text",
    "message",
    "call",
    "remind",
    "submit",
    "review",
    "look",
    "search",
    "take",
    "get",
    "grab",
    "help",
    "please",
    "can",
    "could",
    "would",
    "will",
    "copy",
    "paste",
    "save",
    "share",
    "upload",
    "download",
    "order",
    "buy",
    "translate",
    "draft",
    "edit",
    "rename",
    "sort",
    "clean",
    "tidy",
    "organize",
    "organise",
    "run",
    "install",
    "update",
    "research",
    "compare",
    "practice",
    "study",
    "watch",
    "listen",
    "explain",
    "tell",
    "ask",
    "launch",
    "use",
    "pull",
    "bring",
    "switch",
    "refactor",
    "commit",
];

/// How the mode is said, at the start or the end of a request.
const MODES: &[(&str, SaidMode)] = &[
    ("in ghost mode", SaidMode::Ghost),
    ("using ghost mode", SaidMode::Ghost),
    ("use ghost mode", SaidMode::Ghost),
    ("with ghost mode", SaidMode::Ghost),
    ("ghost mode", SaidMode::Ghost),
    ("in ghost", SaidMode::Ghost),
    ("in the background", SaidMode::Ghost),
    // Ghost was called Ninja before; people still say it (alias).
    ("in ninja mode", SaidMode::Ghost),
    ("using ninja mode", SaidMode::Ghost),
    ("use ninja mode", SaidMode::Ghost),
    ("with ninja mode", SaidMode::Ghost),
    ("ninja mode", SaidMode::Ghost),
    ("in ninja", SaidMode::Ghost),
    ("in watch mode", SaidMode::Watch),
    ("using watch mode", SaidMode::Watch),
    ("use watch mode", SaidMode::Watch),
    ("with watch mode", SaidMode::Watch),
    ("watch mode", SaidMode::Watch),
    ("while i watch", SaidMode::Watch),
];

/// One word of a text: where it is and its lowercase letters.
pub(crate) struct Span {
    pub(crate) start: usize,
    pub(crate) end: usize,
    pub(crate) core: String,
    pub(crate) capital: bool,
}

pub(crate) fn spans(text: &str) -> Vec<Span> {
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

pub(crate) fn same_word(heard: &str, said: &str) -> bool {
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

/// Takes "in ghost mode" from the start or the end of a request.
pub(crate) fn take_mode(request: &str) -> (String, Option<SaidMode>) {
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

/// Strong signs of coding work on a project ("fix the failing test in the flowship repo").
const CODE_WORDS: &[&str] = &["codebase", "repo", "repos", "repository", "refactor", "refactoring", "commit", "compile", "compiler", "lint", "linter", "function", "npm", "pnpm", "cargo", "git"];
const CODE_PHRASES: &[&str] = &["pull request", "unit test", "unit tests", "test suite", "stack trace", "build error", "failing test", "failing tests"];
/// "the code", "my code": code of the user's own. Not "the Code HS".
const OWNERS: &[&str] = &["the", "my", "this", "our", "your", "that", "some"];
/// Requests that only open something stay with Agent, whatever they open.
const OPENS: &[&str] = &["open", "launch", "show", "start", "go", "switch"];

/// Browsers by name: "in safar" means Safari, and work in a browser is Agent work.
pub const BROWSERS: &[&str] = &["Safari", "Chrome", "Arc", "Firefox", "Edge", "Brave", "Opera", "Vivaldi", "Orion", "Chromium"];
/// Words that point at an app by name: "in Safari", "using Chrome".
const POINTERS: &[&str] = &["in", "on", "using", "use", "with", "open", "from", "via", "into", "launch"];
/// Work in a browser is Agent work.
pub(crate) const WEB_WORDS: &[&str] = &["browser", "tab", "tabs", "website", "webpage", "web"];
/// Schoolwork on a site is Agent work, even when the class is about coding.
pub(crate) const SCHOOL_WORDS: &[&str] = &["homework", "assignment", "assignments", "quiz", "quizzes", "worksheet", "lesson", "lessons", "classwork", "exam", "course", "class"];
/// Sites for learning to code, squashed: work on them is Agent work.
const LEARNING_SITES: &[&str] =
    &["codehs", "codecademy", "codeacademy", "leetcode", "replit", "codeorg", "hackerrank", "codewars", "freecodecamp", "w3schools", "khanacademy", "scratch", "codeavengers", "tynker"];

/// A word heard for a browser: exact after a pointer ("in arc"), or close
/// enough when it has four letters or more ("safar", "chrom", "firefx").
fn browser_like(word: &str) -> bool {
    BROWSERS.iter().any(|b| {
        let b = lower(b);
        word == b || (word.chars().count() >= 4 && word.chars().next() == b.chars().next() && edit_distance(word, &b) <= if b.len() <= 5 { 1 } else { 2 })
    })
}

/// The request names a browser: "in Safari", "on chrom", "using Firefox".
pub(crate) fn names_browser(words: &[String]) -> bool {
    words.iter().enumerate().any(|(i, w)| (i > 0 && POINTERS.contains(&words[i - 1].as_str()) && browser_like(w)) || matches!(w.as_str(), "safari" | "firefox"))
}

/// The request names a site for learning to code, in one to three words
/// ("CodeHS", "Code HS", "code dot org" gives "code", "org").
pub(crate) fn names_learning_site(words: &[String]) -> bool {
    (0..words.len()).any(|i| {
        let mut joined = String::new();
        words.iter().skip(i).take(3).filter(|w| w.as_str() != "dot").any(|w| {
            joined.push_str(&squash(w));
            LEARNING_SITES.contains(&joined.as_str())
        })
    })
}

/// Whether a request is coding work for Code rather than Agent. Work in a
/// browser, on a site, or for school is Agent work whatever it is about;
/// Code takes clear coding work on a project only.
pub fn wants_code(request: &str) -> bool {
    let spans = spans(request);
    let words: Vec<String> = spans.iter().map(|s| s.core.clone()).collect();
    if names_browser(&words) || names_learning_site(&words) || words.iter().any(|w| WEB_WORDS.contains(&w.as_str()) || SCHOOL_WORDS.contains(&w.as_str())) {
        return false;
    }
    let lowered = lower(request);
    if CODE_PHRASES.iter().any(|p| lowered.contains(p)) {
        return true;
    }
    if words.first().is_some_and(|w| OPENS.contains(&w.as_str()) || w == "do") {
        return false;
    }
    words.iter().enumerate().any(|(i, w)| CODE_WORDS.contains(&w.as_str()) || (w == "code" && i > 0 && OWNERS.contains(&words[i - 1].as_str()) && spans.get(i + 1).is_none_or(|next| !next.capital)))
}

/// Spells app names the way the Mac does where a request points at one ("in",
/// "on", "using", "with", "open"): "in safar" becomes "in Safari". `apps` are
/// the installed apps the Mac knows (D83); browsers are always known. A heard
/// word that is an ordinary English word is left alone unless it is an app's
/// name exactly ("in notes" stays words; "in safari" becomes "in Safari").
pub fn fix_app_names(request: &str, apps: &[String], lexicon: Option<&Lexicon>) -> String {
    let spans = spans(request);
    let mut names: Vec<&str> = BROWSERS.to_vec();
    names.extend(apps.iter().map(String::as_str).filter(|a| !a.contains(char::is_whitespace) && a.chars().count() >= 3));
    let mut out = String::with_capacity(request.len() + 8);
    let mut last = 0;
    for i in 1..spans.len() {
        if !POINTERS.contains(&spans[i - 1].core.as_str()) {
            continue;
        }
        let heard = spans[i].core.as_str();
        let exact = names.iter().find(|n| lower(n) == heard);
        let near = || {
            if heard.chars().count() < 4 || lexicon.is_some_and(|l| l.is_word(heard)) {
                return None;
            }
            names
                .iter()
                .filter(|n| n.chars().count() >= 4 && lower(n).chars().next() == heard.chars().next())
                .map(|n| (edit_distance(&lower(n), heard), *n))
                .filter(|(d, n)| *d <= if n.chars().count() <= 5 { 1 } else { 2 })
                .min_by_key(|(d, _)| *d)
                .map(|(_, n)| n)
        };
        let Some(name) = exact.copied().or_else(near) else { continue };
        if &request[spans[i].start..spans[i].end] != name {
            out.push_str(&request[last..spans[i].start]);
            out.push_str(name);
            last = spans[i].end;
        }
    }
    out.push_str(&request[last..]);
    out
}

/// A request cleaned with what the Mac knows (D83) and routed again (D87):
/// names spelled the Mac's way ("code hs" becomes "CodeHS" when CodeHS is a
/// site the user visits), app names fixed after "in" or "on" ("in safar"
/// becomes "in Safari"), and Code only when the request names no site or
/// browser the Mac knows. Returns the request and whether it is Code work.
pub fn clean_request(request: &str, known: &[Known], lexicon: Option<&Lexicon>) -> (String, bool) {
    let mut cleaned = request.trim().to_string();
    if !known.is_empty() {
        let (toks, changed) = apply_known_terms(tokenize(&cleaned), known, lexicon);
        if changed {
            cleaned = render(&toks);
        }
    }
    let apps: Vec<String> = known.iter().filter(|k| k.kind == KnownKind::App).map(|k| k.name.clone()).collect();
    cleaned = fix_app_names(&cleaned, &apps, lexicon);
    let browser = |name: &str| name.split_whitespace().any(|w| BROWSERS.iter().any(|b| b.eq_ignore_ascii_case(w)));
    let web = mentions(&cleaned, known, lexicon).iter().any(|k| k.kind == KnownKind::Site || (k.kind == KnownKind::App && browser(&k.name)));
    let code = wants_code(&cleaned) && !web;
    (cleaned, code)
}

/// The wake word at the very start of an utterance ("Hey Flow, open Safari"),
/// and what follows it, trimmed. For the always-on listener (idea 1), where
/// anything said before the wake word is not for Flow.
pub fn wake_at_start(transcript: &str, wake_word: &str) -> Option<String> {
    let wake: Vec<String> = spans(wake_word).into_iter().map(|s| s.core).collect();
    let words = spans(transcript);
    if wake.is_empty() || words.is_empty() {
        return None;
    }
    let joined: String = wake.concat();
    let len = if wake.len() <= words.len() && (0..wake.len()).all(|k| same_word(&words[k].core, &wake[k])) {
        wake.len()
    } else if wake.len() > 1 && same_word(&words[0].core, &joined) {
        1
    } else {
        return None;
    };
    let rest = transcript[words[len - 1].end..].trim_matches(|c: char| c.is_whitespace() || matches!(c, ',' | '.' | ';' | ':' | '-' | '!' | '?'));
    Some(rest.to_string())
}

/// Finds the wake word in a transcript and splits it into what to type and
/// what to ask Flow. `wake_word` is "Hey Flow" or the user's own words.
pub fn find_wake(transcript: &str, wake_word: &str) -> Option<Wake> {
    let wake: Vec<String> = spans(wake_word).into_iter().map(|s| s.core).collect();
    if wake.is_empty() {
        return None;
    }
    let joined: String = wake.concat();
    let words = spans(transcript);
    for i in 0..words.len() {
        // "Hey Flow" as said, or run together as one word ("Heyflow").
        let len = if i + wake.len() <= words.len() && (0..wake.len()).all(|k| same_word(&words[i + k].core, &wake[k])) {
            wake.len()
        } else if wake.len() > 1 && same_word(&words[i].core, &joined) {
            1
        } else {
            continue;
        };
        let after = &transcript[words[i + len - 1].end..];
        let (request, mode) = take_mode(after);
        let request_words = spans(&request);
        let Some(first) = request_words.first() else { continue };
        if request_words.len() < MIN_REQUEST_WORDS || NOT_A_REQUEST.contains(&first.core.as_str()) {
            continue;
        }
        let commanded = COMMANDS.contains(&first.core.as_str()) || mode.is_some();
        // Mid-sentence with no pause, the request has to start with a command.
        if !starts_clause(transcript, &words[i]) && !commanded {
            continue;
        }
        // "Hey Flow, the CodeHS assignment, do it": after "the", a clause starts with a command.
        let clause_commands = || request.split([',', ';', '.', ':']).any(|clause| spans(clause).first().is_some_and(|w| COMMANDS.contains(&w.core.as_str())));
        if matches!(first.core.as_str(), "the" | "a" | "an") && !clause_commands() {
            continue;
        }
        let before = transcript[..words[i].start].trim_end().trim_end_matches([',', ';', ':', '-']).trim_end().to_string();
        let request = capitalize(request.trim_end_matches(['.', '!']).trim());
        let code = wants_code(&request);
        return Some(Wake { before, request, mode, code });
    }
    None
}

/// The live words of a dictation under way hold the wake word and a request
/// for Flow (the same careful rules as `find_wake`, so talking about the wake
/// word never switches): the session switches to Agent mode while the person
/// is still talking. Checked on each new live pass.
pub fn heard_live(partial: &str, wake_word: &str) -> bool {
    find_wake(partial, wake_word).is_some()
}

/// The final words of a dictation that switched to Agent mode on the wake
/// word: what to type (`before`) and what Flow gets (`request`). The final
/// pass reads the whole recording again and may write the words a little
/// differently from the live pass, so: the careful rules decide when they
/// find the wake word; else the wake word wherever it is splits the words;
/// and with no wake word left in the final words at all, everything said is
/// the request, because the person saw Agent mode start. The wake word itself
/// is never typed.
pub fn after_switch(transcript: &str, wake_word: &str) -> Wake {
    if let Some(wake) = find_wake(transcript, wake_word) {
        return wake;
    }
    if let Some((start, end)) = wake_anywhere(transcript, wake_word) {
        let (request, mode) = take_mode(&transcript[end..]);
        let request = capitalize(request.trim_matches(|c: char| c.is_whitespace() || matches!(c, ',' | '.' | ';' | ':' | '-' | '!' | '?')).trim());
        if !request.is_empty() {
            let before = transcript[..start].trim_end().trim_end_matches([',', ';', ':', '-']).trim_end().to_string();
            let code = wants_code(&request);
            return Wake { before, request, mode, code };
        }
    }
    let (request, mode) = take_mode(transcript);
    let request = capitalize(request.trim_end_matches(['.', '!']).trim());
    let code = wants_code(&request);
    Wake { before: String::new(), request, mode, code }
}

/// The first place the wake word is said, with no rule about what follows:
/// byte range of the wake word in `transcript`.
fn wake_anywhere(transcript: &str, wake_word: &str) -> Option<(usize, usize)> {
    let wake: Vec<String> = spans(wake_word).into_iter().map(|s| s.core).collect();
    if wake.is_empty() {
        return None;
    }
    let joined: String = wake.concat();
    let words = spans(transcript);
    (0..words.len()).find_map(|i| {
        if i + wake.len() <= words.len() && (0..wake.len()).all(|k| same_word(&words[i + k].core, &wake[k])) {
            Some((words[i].start, words[i + wake.len() - 1].end))
        } else if wake.len() > 1 && same_word(&words[i].core, &joined) {
            Some((words[i].start, words[i].end))
        } else {
            None
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEY_FLOW: &str = "Hey Flow";

    /// Live passes of one dictation, as the open model writes them while the person talks.
    fn first_switch(passes: &[&str]) -> Option<usize> {
        passes.iter().position(|p| heard_live(p, HEY_FLOW))
    }

    #[test]
    fn live_words_switch_to_agent_mode_once_the_request_starts() {
        let passes = [
            "Send the notes",
            "Send the notes to Marcus.",
            "Send the notes to Marcus. Hey",
            "Send the notes to Marcus. Hey Flow,",
            "Send the notes to Marcus. Hey Flow, open",
            "Send the notes to Marcus. Hey Flow, open Safari",
            "Send the notes to Marcus. Hey Flow, open Safari and check the weather.",
        ];
        // Not on the wake word alone: on the first live pass with a request after it.
        assert_eq!(first_switch(&passes), Some(5));
        // The final words: the dictation before it is typed, the wake word is not, the rest is Flow's.
        let wake = after_switch("Send the notes to Marcus. Hey Flow, open Safari and check the weather.", HEY_FLOW);
        assert_eq!(wake.before, "Send the notes to Marcus.");
        assert_eq!(wake.request, "Open Safari and check the weather");
        assert!(!wake.before.to_lowercase().contains("flow") && !wake.request.to_lowercase().contains("hey flow"));
    }

    #[test]
    fn live_words_about_the_wake_word_never_switch() {
        let passes = ["I said hey Flow", "I said hey Flow and nothing happened", "I said hey Flow and nothing happened, which is odd."];
        assert_eq!(first_switch(&passes), None);
        assert_eq!(first_switch(&["Hey Flow is the name of the feature"]), None);
        assert_eq!(first_switch(&["Hey Ashlee, the deck is ready."]), None);
    }

    #[test]
    fn after_a_switch_the_final_words_still_route_to_flow() {
        // The final pass wrote the request so the careful rules no longer take it: the wake word still splits it.
        let wake = after_switch("Thanks for the notes. Hey Flow the weather in Paris tomorrow", HEY_FLOW);
        assert_eq!((wake.before.as_str(), wake.request.as_str()), ("Thanks for the notes.", "The weather in Paris tomorrow"));
        // The final pass lost the wake word: everything said is the request (Agent mode was shown).
        let wake = after_switch("open Safari and check the weather", HEY_FLOW);
        assert_eq!((wake.before.as_str(), wake.request.as_str()), ("", "Open Safari and check the weather"));
        // A mode said with it is taken, as with the careful rules.
        let wake = after_switch("Hey Flow in ghost mode reply to Ashlee", HEY_FLOW);
        assert_eq!((wake.request.as_str(), wake.mode), ("Reply to Ashlee", Some(SaidMode::Ghost)));
        // Run together as one word.
        assert_eq!(after_switch("Heyflow, open Safari.", HEY_FLOW).request, "Open Safari");
    }

    #[test]
    fn the_users_example() {
        let wake = find_wake("Hey Ashlee, the deck is ready. Hey Flow, in ghost mode send this email to all of my staff.", HEY_FLOW).unwrap();
        assert_eq!(wake.before, "Hey Ashlee, the deck is ready.");
        assert_eq!(wake.request, "Send this email to all of my staff");
        assert_eq!(wake.mode, Some(SaidMode::Ghost));
        assert!(!wake.code);
    }

    #[test]
    fn the_old_ninja_name_still_picks_ghost_alias() {
        let wake = find_wake("Hey Ashlee, the deck is ready. Hey Flow, in ninja mode send this email to all of my staff.", HEY_FLOW).unwrap();
        assert_eq!(wake.before, "Hey Ashlee, the deck is ready.");
        assert_eq!((wake.request.as_str(), wake.mode), ("Send this email to all of my staff", Some(SaidMode::Ghost)));
        let wake = find_wake("Hey Flow, send this to my staff in ninja mode.", HEY_FLOW).unwrap();
        assert_eq!((wake.request.as_str(), wake.mode), ("Send this to my staff", Some(SaidMode::Ghost)));
        let wake = find_wake("Hey Flow, using ninja mode, reply to Ashlee.", HEY_FLOW).unwrap();
        assert_eq!((wake.request.as_str(), wake.mode), ("Reply to Ashlee", Some(SaidMode::Ghost)));
    }

    #[test]
    fn requests_alone_modes_and_spellings() {
        let wake = find_wake("hey flow open deltamath", HEY_FLOW).unwrap();
        assert_eq!((wake.before.as_str(), wake.request.as_str(), wake.mode), ("", "Open deltamath", None));
        let wake = find_wake("Hey Flow, send this to my staff in ghost mode.", HEY_FLOW).unwrap();
        assert_eq!((wake.request.as_str(), wake.mode), ("Send this to my staff", Some(SaidMode::Ghost)));
        let wake = find_wake("Hey Flow, using ghost mode, reply to Ashlee.", HEY_FLOW).unwrap();
        assert_eq!((wake.request.as_str(), wake.mode), ("Reply to Ashlee", Some(SaidMode::Ghost)));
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
    fn site_and_school_work_goes_to_agent_with_the_browser_spelled_right() {
        for (heard, request) in [
            ("Hey flow do the CodeHS in safar", "Do the CodeHS in Safari"),
            ("Hey flow, do the Code HS in Safari.", "Do the Code HS in Safari"),
            ("Hey Flow do my code hs assignment", "Do my code hs assignment"),
            ("Hey Flow open Codecademy", "Open Codecademy"),
            ("Hey Flow, finish the LeetCode problem in chrom.", "Finish the LeetCode problem in Chrome"),
            ("Hey Flow, check my code.org lesson", "Check my code.org lesson"),
        ] {
            let wake = find_wake(heard, HEY_FLOW).unwrap_or_else(|| panic!("no wake in {heard}"));
            assert!(!wake.code, "{heard} went to Code");
            assert_eq!(fix_app_names(&wake.request, &[], None), request, "{heard}");
        }
    }

    #[test]
    fn the_wake_word_in_more_of_the_ways_it_is_heard() {
        let wake = find_wake("Heyflow, open Safari.", HEY_FLOW).unwrap();
        assert_eq!(wake.request, "Open Safari");
        let wake = find_wake("Hey-Flow open Safari", HEY_FLOW).unwrap();
        assert_eq!(wake.request, "Open Safari");
        // Said without a pause in the middle of a sentence, followed by a command.
        let wake = find_wake("The deck is ready hey flow send this email to all of my staff", HEY_FLOW).unwrap();
        assert_eq!((wake.before.as_str(), wake.request.as_str()), ("The deck is ready", "Send this email to all of my staff"));
        // "The ..." needs a command after it.
        let wake = find_wake("Hey Flow, the CodeHS assignment, do it in Safari.", HEY_FLOW).unwrap();
        assert!(!wake.code);
        assert_eq!(find_wake("I said Hey Flow, the assistant didn't answer.", HEY_FLOW).map(|w| w.request), None);
        assert_eq!(find_wake("Hey Flow, the app is great.", HEY_FLOW), None);
    }

    #[test]
    fn app_names_after_in_on_and_using() {
        let apps = vec!["Spotify".to_string(), "Xcode".to_string(), "Notes".to_string(), "Visual Studio Code".to_string()];
        assert_eq!(fix_app_names("Play my liked songs in spotfy", &apps, None), "Play my liked songs in Spotify");
        assert_eq!(fix_app_names("open it in xcod please", &apps, None), "open it in Xcode please");
        assert_eq!(fix_app_names("do it in safari", &apps, None), "do it in Safari");
        // Only right after a pointer word, and not ordinary words heard there.
        assert_eq!(fix_app_names("the safar trip", &apps, None), "the safar trip");
        let lexicon = Lexicon::from_lines("notes\nnote\nedge\nmy\nput");
        assert_eq!(fix_app_names("put it in notes", &apps, Some(&lexicon)), "put it in Notes");
        assert_eq!(fix_app_names("put it in nodes", &apps, Some(&lexicon)), "put it in Notes");
        assert_eq!(fix_app_names("nothing to fix", &apps, Some(&lexicon)), "nothing to fix");
    }

    #[test]
    fn what_the_mac_knows_cleans_and_routes_the_request() {
        let known = vec![Known::new(KnownKind::Site, "CodeHS").detail("https://codehs.com").app("Safari").uses(30), Known::new(KnownKind::App, "Spotify"), Known::new(KnownKind::App, "Safari")];
        // "code hs" is the site the user visits: Agent work, spelled its way.
        let words = Lexicon::from_lines("do\nthe\ncode\nassignment\nfix\nproject\nplay\nmy\nliked\nsong\nin");
        assert_eq!(clean_request("Do the code hs assignment", &known, Some(&words)), ("Do the CodeHS assignment".to_string(), false));
        assert_eq!(clean_request("Fix the code hs project", &known, Some(&words)), ("Fix the CodeHS project".to_string(), false));
        assert_eq!(clean_request("Play my liked songs in spotfy", &known, Some(&words)).0, "Play my liked songs in Spotify");
        assert_eq!(clean_request("Do the CodeHS in safar", &[], None), ("Do the CodeHS in Safari".to_string(), false));
        // Project work still goes to Code, with or without what the Mac knows.
        assert_eq!(clean_request("Fix the failing test in the flowship repo", &known, None), ("Fix the failing test in the flowship repo".to_string(), true));
        assert!(clean_request("Refactor the settings function", &[], None).1);
    }

    #[test]
    fn coding_work_goes_to_code() {
        assert!(find_wake("Hey Flow, fix the failing test in the flowship repo.", HEY_FLOW).unwrap().code);
        for code in ["refactor the settings function", "commit my changes", "open a pull request for this branch", "why does the build error say that"] {
            assert!(wants_code(code), "{code}");
        }
        for not in [
            "open the flowship repo in VS Code",
            "enter the promo code at checkout",
            "play Taylor Swift on Spotify",
            "send this email to my staff",
            "do my DeltaMath homework",
            "do the CodeHS in safar",
            "do the Code HS in Safari",
            "fix the bug in my CodeHS project in the browser",
            "finish my coding assignment",
        ] {
            assert!(!wants_code(not), "{not}");
        }
        for code in ["fix the code in the settings file", "why is my code not compiling", "run the unit tests in the flowship repo"] {
            assert!(wants_code(code), "{code}");
        }
    }
}
