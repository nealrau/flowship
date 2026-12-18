//! Natural edits: filler removal, stutter repair, spoken formatting commands,
//! self-corrections ("backtrack"), and spoken lists.
//!
//! Every step is conservative: when a rule is unsure, it leaves the words alone.
//! The optional on-device language model polish runs after these steps.

use crate::token::{Tok, capitalize, lower, sentence_start, tidy};

/* ---------------------------------------------------------------- fillers */

const FILLERS: &[&str] = &["um", "umm", "ummm", "uh", "uhh", "uhm", "erm", "er", "hmm", "hmmm", "mm", "mmm", "mhm", "ah", "eh"];

/// Removes filler sounds, "you know" and "like" when they are set off as fillers
/// (between commas or at clause edges), and repeated function words ("the the").
pub fn remove_fillers(toks: Vec<Tok>) -> (Vec<Tok>, bool) {
    let mut out: Vec<Tok> = Vec::with_capacity(toks.len());
    let mut changed = false;
    let n = toks.len();
    let mut i = 0;
    while i < n {
        let w = toks[i].word().map(lower);
        if let Some(ref w) = w {
            let w = w.trim_end_matches(['.', ',']);
            if FILLERS.contains(&w) {
                changed = true;
                // Drop a comma that only existed to set off the filler.
                if matches!(toks.get(i + 1), Some(Tok::Punct(','))) {
                    i += 1;
                }
                i += 1;
                continue;
            }
            let prev_edge = out.last().is_none_or(|t| matches!(t, Tok::Punct(_) | Tok::Newline(_)));
            let next = toks.get(i + 1);
            // "you know" set off by commas or at a clause edge.
            if w == "you" && next.and_then(Tok::word).map(lower).as_deref() == Some("know") {
                let after = toks.get(i + 2);
                let next_edge = after.is_none_or(|t| matches!(t, Tok::Punct(_) | Tok::Newline(_)));
                if prev_edge && next_edge {
                    changed = true;
                    i += 2;
                    if matches!(toks.get(i), Some(Tok::Punct(','))) {
                        i += 1;
                    }
                    continue;
                }
            }
            // "like" only when fenced by commas: "it was, like, huge".
            if w == "like" && matches!(out.last(), Some(Tok::Punct(','))) && matches!(next, Some(Tok::Punct(','))) {
                changed = true;
                out.pop();
                i += 2;
                continue;
            }
            // Stutters on short function words: "I I think", "the the".
            const STUTTER: &[&str] = &["i", "the", "a", "an", "to", "and", "we", "it", "is", "of", "in", "so", "but"];
            if STUTTER.contains(&w)
                && let Some(Tok::Word(prev)) = out.last()
                && lower(prev) == w
            {
                changed = true;
                i += 1;
                continue;
            }
        }
        out.push(toks[i].clone());
        i += 1;
    }
    (tidy(out), changed)
}

/* -------------------------------------------------------- spoken commands */

const DETERMINERS: &[&str] = &["the", "a", "an", "this", "that", "my", "your", "its", "his", "her", "our", "their", "each", "every", "trial", "grace", "waiting", "time"];
const CONTINUATIONS: &[&str] =
    &["of", "is", "was", "were", "has", "had", "ended", "ends", "starts", "started", "began", "for", "in", "on", "at", "to", "will", "would", "and", "or", "between", "after", "before"];

fn punct_command(words: &[String]) -> Option<(usize, Tok)> {
    let w0 = words.first().map(String::as_str)?;
    let w1 = words.get(1).map(String::as_str);
    match (w0, w1) {
        ("new", Some("paragraph")) => Some((2, Tok::Newline(2))),
        ("skip", Some("a")) if words.get(2).map(String::as_str) == Some("line") => Some((3, Tok::Newline(2))),
        ("new", Some("line")) | ("next", Some("line")) | ("line", Some("break")) => Some((2, Tok::Newline(1))),
        ("full", Some("stop")) => Some((2, Tok::Punct('.'))),
        ("question", Some("mark")) => Some((2, Tok::Punct('?'))),
        ("exclamation", Some("point" | "mark")) => Some((2, Tok::Punct('!'))),
        ("em", Some("dash")) => Some((2, Tok::Word("\u{2014}".into()))),
        ("period", _) => Some((1, Tok::Punct('.'))),
        ("comma", _) => Some((1, Tok::Punct(','))),
        ("colon", _) => Some((1, Tok::Punct(':'))),
        ("semicolon", _) => Some((1, Tok::Punct(';'))),
        _ => None,
    }
}

/// Converts spoken formatting ("new line", "new paragraph", "comma", "period",
/// "question mark") into text. Punctuation words stay literal after a
/// determiner ("the period") or before a continuation ("period of time").
pub fn spoken_commands(toks: Vec<Tok>) -> (Vec<Tok>, bool) {
    let mut out: Vec<Tok> = Vec::with_capacity(toks.len());
    let mut changed = false;
    let mut i = 0;
    while i < toks.len() {
        if let Tok::Word(_) = &toks[i] {
            let lookahead: Vec<String> = toks[i..].iter().take(3).map_while(|t| t.word().map(|w| lower(w.trim_end_matches(['.', ','])))).collect();
            if let Some((len, replacement)) = punct_command(&lookahead) {
                let is_layout = matches!(replacement, Tok::Newline(_));
                let prev_word = out.iter().rev().find_map(Tok::word).map(lower);
                let next_word = toks.get(i + len).and_then(Tok::word).map(lower);
                let literal = !is_layout && (prev_word.as_deref().is_some_and(|p| DETERMINERS.contains(&p)) || next_word.as_deref().is_some_and(|n| CONTINUATIONS.contains(&n)) || out.is_empty());
                if !literal {
                    changed = true;
                    if matches!(replacement, Tok::Punct(_)) {
                        while matches!(out.last(), Some(Tok::Punct(_))) {
                            out.pop();
                        }
                    }
                    out.push(replacement);
                    i += len;
                    // Skip punctuation the recognizer attached to the command word.
                    while matches!(toks.get(i), Some(Tok::Punct(_))) {
                        i += 1;
                    }
                    continue;
                }
            }
        }
        out.push(toks[i].clone());
        i += 1;
    }
    let (out, dotted) = spoken_dots(out);
    (tidy(out), changed || dotted)
}

/// Endings a spoken web address closes with ("youtube dot com").
const TLDS: &[&str] = &[
    "com", "org", "net", "io", "ai", "co", "edu", "gov", "app", "dev", "me", "us", "uk", "ca", "de", "fr", "jp", "au", "in", "info", "biz", "xyz", "tv", "gg", "so", "sh", "ly", "fm", "page", "site",
    "tech", "cloud", "design", "studio", "news", "blog", "store",
];

/// "youtube dot com" and "docs dot google dot com" become web addresses. A
/// "dot" joins two words only when the address ends with a known ending, so
/// "polka dot dress" stays as it is.
fn spoken_dots(toks: Vec<Tok>) -> (Vec<Tok>, bool) {
    let is_dot = |t: &Tok| t.word().is_some_and(|w| lower(w.trim_end_matches(['.', ','])) == "dot");
    let label = |t: &Tok| t.word().is_some_and(|w| w.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '.'));
    let mut out: Vec<Tok> = Vec::with_capacity(toks.len());
    let mut changed = false;
    let mut i = 0;
    while i < toks.len() {
        // A run: label (dot label)+ ending in a known ending.
        if label(&toks[i]) && !is_dot(&toks[i]) {
            let mut j = i;
            let mut parts = vec![toks[i].word().unwrap_or_default().to_string()];
            while j + 2 < toks.len() + 1 && toks.get(j + 1).is_some_and(is_dot) && toks.get(j + 2).is_some_and(label) && !toks.get(j + 2).is_some_and(is_dot) {
                parts.push(toks[j + 2].word().unwrap_or_default().to_string());
                j += 2;
            }
            let ends_well = parts.len() >= 2 && parts.last().is_some_and(|p| TLDS.contains(&lower(p).as_str()));
            if ends_well {
                let mut address = parts[0].clone();
                for p in &parts[1..] {
                    address.push('.');
                    address.push_str(&lower(p));
                }
                out.push(Tok::Word(address));
                changed = true;
                i = j + 1;
                continue;
            }
        }
        out.push(toks[i].clone());
        i += 1;
    }
    (out, changed)
}

/* -------------------------------------------------------------- backtrack */

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Number,
    Weekday,
    Month,
    Name,
    Other,
}

const NUMBER_WORDS: &[&str] = &[
    "zero",
    "one",
    "two",
    "three",
    "four",
    "five",
    "six",
    "seven",
    "eight",
    "nine",
    "ten",
    "eleven",
    "twelve",
    "thirteen",
    "fourteen",
    "fifteen",
    "sixteen",
    "seventeen",
    "eighteen",
    "nineteen",
    "twenty",
    "thirty",
    "forty",
    "fifty",
    "sixty",
    "seventy",
    "eighty",
    "ninety",
    "hundred",
    "thousand",
    "half",
    "noon",
    "midnight",
];
const WEEKDAYS: &[&str] = &["monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday", "today", "tomorrow", "tonight", "yesterday"];
const MONTHS: &[&str] = &["january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december"];
const TIME_SUFFIX: &[&str] = &["am", "pm", "a.m", "p.m", "o'clock", "oclock", "percent", "dollars", "minutes", "hours", "days", "weeks"];

fn kind_of(word: &str, sentence_initial: bool) -> Kind {
    let w = lower(word.trim_end_matches(['.', ',']));
    if w.chars().next().is_some_and(|c| c.is_ascii_digit()) || NUMBER_WORDS.contains(&w.as_str()) || w.starts_with('$') {
        Kind::Number
    } else if WEEKDAYS.contains(&w.as_str()) {
        Kind::Weekday
    } else if MONTHS.contains(&w.as_str()) && w != "may" {
        Kind::Month
    } else if !sentence_initial && word.chars().next().is_some_and(char::is_uppercase) && w != "i" {
        Kind::Name
    } else {
        Kind::Other
    }
}

/// How many tokens from `start` belong to one value of `kind` ("three thirty pm").
fn run_len(toks: &[Tok], start: usize, kind: Kind) -> usize {
    let mut n = 0;
    while let Some(Tok::Word(w)) = toks.get(start + n) {
        let k = kind_of(w, false);
        let suffix = TIME_SUFFIX.contains(&lower(w.trim_end_matches('.')).as_str());
        if k == kind || (n > 0 && kind == Kind::Number && suffix) {
            n += 1;
        } else {
            break;
        }
    }
    n.max(1)
}

const STRONG: &[&[&str]] = &[
    // "No, I mean" and "I mean, no" are one correction, not "I mean" and a word.
    &["no", "i", "mean"],
    &["i", "mean", "no"],
    &["no", "wait"],
    &["wait", "no"],
    &["i", "mean"],
    &["or", "rather"],
    &["make", "that"],
    &["correction"],
    &["sorry"],
    &["oops"],
];
const ERASE: &[&[&str]] = &[
    &["scratch", "that"],
    // How speech models often hear "scratch that".
    &["scrap", "that"],
    &["scrapped", "that"],
    &["scratched", "that"],
    &["scratch", "this"],
    &["strike", "that"],
    &["never", "mind"],
    // Speech models often write it as one word.
    &["nevermind"],
    &["forget", "that"],
    &["delete", "that"],
    &["disregard", "that"],
    &["ignore", "that"],
    &["cancel", "that"],
    &["erase", "that"],
];
/// Words that may come before a correction marker at the start of a sentence
/// ("Actually, scratch that", "Oh wait, I mean").
const LEADS: &[&str] = &["actually", "no", "oh", "wait", "ok", "okay", "sorry", "hmm", "well", "so", "and", "um", "uh", "ah"];
/// Words in front of a value that belong to it ("this Tuesday", "on Friday", "at three").
const VALUE_MODIFIERS: &[&str] = &["this", "next", "last", "coming", "on", "at", "by", "around", "about", "the"];
/// Hedges in front of the old value that go with it ("is actually Thursday").
const HEDGES: &[&str] = &["actually", "probably", "maybe", "now", "really", "definitely"];
/// How a restatement may open before its value ("it's this Tuesday", "make it four").
const RESTATE_OPENERS: &[&[&str]] = &[
    &["it's"],
    &["its"],
    &["it", "is"],
    &["it", "should", "be"],
    &["should", "be"],
    &["make", "it"],
    &["let's", "do"],
    &["let's", "say"],
    &["how", "about"],
    &["that's"],
    &["that", "is"],
    &["i", "meant"],
    &["i", "mean"],
    &["i", "mean", "no"],
    &["no", "i", "mean"],
    &["rather"],
    &["instead"],
    &["make", "that"],
    &["change", "it", "to"],
    &["change", "that", "to"],
    &["switch", "it", "to"],
    &["move", "it", "to"],
];
/// Sentences that correct the sentence before when they restate its value ("Send it at three. Make it four.").
const SENTENCE_CORRECTIONS: &[&[&str]] = &[&["make", "it"], &["make", "that"], &["change", "it", "to"], &["change", "that", "to"], &["switch", "it", "to"], &["move", "it", "to"]];
const SOFT: &[&[&str]] = &[&["actually"]];
const FUNCTION_WORDS: &[&str] = &["the", "a", "an", "to", "at", "on", "in", "for", "with", "by", "from", "of", "and"];

fn match_phrase(lw: &[Option<String>], at: usize, phrase: &[&str]) -> bool {
    phrase.iter().enumerate().all(|(k, p)| lw.get(at + k).and_then(|w| w.as_deref()).map(|w| w.trim_end_matches(['.', ','])) == Some(*p))
}

/// Erase markers that are a verb and its object ("delete that"): said as a correction they end the clause, and
/// followed by a word they are an instruction in the text ("delete that old file", "ignore that warning").
const ERASE_VERBS: &[&str] = &["forget", "delete", "disregard", "ignore", "cancel", "erase"];
/// Words just before a marker that make it part of the sentence ("you should ignore that", "don't forget that",
/// "I want to cancel that"): never a correction there.
const GOVERNORS: &[&str] = &[
    "to", "not", "don't", "dont", "do", "does", "did", "didn't", "you", "we", "i", "they", "he", "she", "please", "can", "could", "would", "will", "should", "must", "just", "let's", "won't", "can't",
    "cannot", "never", "gonna", "might", "may", "shall", "also", "always",
];
/// Words that start a noun phrase: "never mind the cost" is a phrase of the sentence, not a correction.
const NOUN_STARTS: &[&str] = &["the", "a", "an", "my", "your", "our", "their", "his", "her", "its", "this", "that", "these", "those", "all", "any", "some", "how", "what", "about"];
/// Words after "sorry" (or another strong marker) that make it an apology or part of the sentence, not a correction:
/// "sorry about that", "sorry for the delay", "sorry I missed it".
const NOT_A_FIX: &[&str] = &["about", "for", "to", "that", "this", "it", "but", "i", "i'm", "we", "you", "if", "so", "and", "again", "everyone", "all", "guys", "team"];

/// True when the erase marker at `m` (of `len` words) takes words back, rather than being words of the sentence.
fn erase_is_correction(toks: &[Tok], lw: &[Option<String>], m: usize, len: usize) -> bool {
    let word = |i: usize| lw.get(i).and_then(|w| w.as_deref()).map(|w| w.trim_end_matches(['.', ',']));
    // "you should ignore that", "don't forget that": the marker is the sentence's own verb.
    if m > 0 && word(m - 1).is_some_and(|w| GOVERNORS.contains(&w)) {
        return false;
    }
    let first = word(m).unwrap_or_default();
    match toks.get(m + len) {
        None | Some(Tok::Punct(_) | Tok::Newline(_)) => true,
        Some(Tok::Word(next)) => {
            let next_lower = lower(next.trim_end_matches(['.', ',']));
            if ERASE_VERBS.contains(&first) {
                // "cancel that 4" restates a value; "cancel that subscription" is an instruction.
                kind_of(next, false) != Kind::Other
            } else if first == "never" || first == "nevermind" {
                !NOUN_STARTS.contains(&next_lower.as_str())
            } else {
                true
            }
        }
    }
}

/// True when the strong marker at `m` corrects what came before it. "Make that" is also an ordinary verb ("can you
/// make that button blue"): it corrects only after a pause or before a value ("at three, make that four"). A marker
/// followed by an apology's words ("sorry about that", "sorry for the delay") corrects nothing.
fn strong_is_correction(toks: &[Tok], lw: &[Option<String>], m: usize, len: usize) -> bool {
    let next = toks[m + len..].iter().find(|t| !matches!(t, Tok::Punct(',')));
    let next_word = next.and_then(Tok::word).map(|w| lower(w.trim_end_matches(['.', ','])));
    if next_word.as_deref().is_some_and(|w| NOT_A_FIX.contains(&w)) {
        return false;
    }
    if match_phrase(lw, m, &["make", "that"]) {
        let after_pause = m == 0 || matches!(toks[m - 1], Tok::Punct(_) | Tok::Newline(_));
        let before_value = next.and_then(Tok::word).is_some_and(|w| kind_of(w, false) != Kind::Other);
        return after_pause || before_value;
    }
    true
}

/// True when every word in `range` is a lead word ("Actually,", "Oh wait,").
fn only_leads(toks: &[Tok], range: std::ops::Range<usize>) -> bool {
    toks[range].iter().all(|t| t.word().is_none_or(|w| LEADS.contains(&lower(w.trim_end_matches(['.', ','])).as_str())))
}

/// The index just past the sentence that starts at `from` (its end mark included).
fn sentence_end(toks: &[Tok], from: usize) -> usize {
    let mut i = from;
    while i < toks.len() {
        if toks[i].is_sentence_end() {
            return i + 1;
        }
        i += 1;
    }
    toks.len()
}

/// Words that join two parts of one time or date ("Tuesday at 4", "the 5th of May").
const WHEN_JOINS: &[&str] = &["at", "on", "the", "of"];
/// Words a restatement may carry on with after its new time ("Tuesday 4pm and call Priya").
const CARRY_ON: &[&str] = &["and", "or", "but", "so", "because", "with", "for", "to", "then", "instead", "please"];

/// Times, days, and dates: values a speaker corrects one for another.
fn is_when(kind: Kind) -> bool {
    matches!(kind, Kind::Number | Kind::Weekday | Kind::Month)
}

/// A word that is part of a time or date: a number, a day, a month, or a unit ("p.m.").
fn when_word(toks: &[Tok], i: usize) -> bool {
    toks.get(i).and_then(Tok::word).is_some_and(|w| is_when(kind_of(w, false)) || TIME_SUFFIX.contains(&lower(w.trim_end_matches('.')).as_str()))
}

fn join_word(toks: &[Tok], i: usize) -> bool {
    toks.get(i).and_then(Tok::word).is_some_and(|w| WHEN_JOINS.contains(&lower(w).as_str()))
}

/// How many tokens from `start` make one time or date ("Monday 3 p.m.", "Tuesday at 4").
fn when_len(toks: &[Tok], start: usize) -> usize {
    let mut n = 0;
    loop {
        if when_word(toks, start + n) {
            n += 1;
        } else if n > 0 && join_word(toks, start + n) && when_word(toks, start + n + 1) {
            n += 2;
        } else {
            break;
        }
    }
    n.max(1)
}

/// Where the time or date that holds `at` starts, no earlier than `floor`.
fn when_start(toks: &[Tok], floor: usize, at: usize) -> usize {
    let mut s = at;
    loop {
        if s > floor && when_word(toks, s - 1) {
            s -= 1;
        } else if s >= floor + 2 && join_word(toks, s - 1) && when_word(toks, s - 2) {
            s -= 2;
        } else {
            break;
        }
    }
    s
}

/// The tokens name a clock time or a day, not just a count ("4 a.m.", "Tuesday", not "three").
fn timeish(toks: &[Tok], range: std::ops::Range<usize>) -> bool {
    toks[range].iter().filter_map(Tok::word).any(|w| {
        let w = lower(w.trim_end_matches(['.', ',']));
        let digit = w.starts_with(|c: char| c.is_ascii_digit());
        WEEKDAYS.contains(&w.as_str())
            || (MONTHS.contains(&w.as_str()) && w != "may")
            || ["am", "pm", "a.m", "p.m", "o'clock", "oclock", "noon", "midnight"].contains(&w.as_str())
            || (digit && (w.ends_with("am") || w.ends_with("pm") || w.contains(':')))
    })
}

/// A name said to someone, set off by a comma ("Leo," or "Leo Smith,").
fn vocative_at(toks: &[Tok], i: usize) -> bool {
    let name = |k: usize| {
        toks.get(k).and_then(Tok::word).is_some_and(|w| {
            let l = lower(w);
            w.chars().next().is_some_and(char::is_uppercase) && l != "i" && !LEADS.contains(&l.as_str()) && !SENTENCE_OPENERS.contains(&l.as_str()) && kind_of(w, false) == Kind::Name
        })
    };
    let set_off = |k: usize| toks.get(k).is_none_or(|t| matches!(t, Tok::Punct(',')) || t.is_sentence_end());
    name(i) && (set_off(i + 1) || (name(i + 1) && set_off(i + 2)))
}

/// A correction that restates one value of the previous sentence ("Our
/// meeting is Thursday. Actually, scratch that. It's this Tuesday."): the
/// previous sentence with that value replaced, or None when the restatement
/// is not a short sentence around one value of a kind the previous sentence has.
///
/// After an erase ("never mind"), a new day or time replaces the old one even
/// when the kind differs ("at 4 a.m. Never mind. This Tuesday."). The speaker
/// may carry on after a new time ("Tuesday 4pm and call Priya") or after a
/// new name for the person greeted ("Hey Colin. Never mind. Leo, the deck is
/// ready."), when the old value ended its sentence.
fn restate(toks: &[Tok], prev: std::ops::Range<usize>, rest: std::ops::Range<usize>, erased: bool) -> Option<Vec<Tok>> {
    if prev.is_empty() {
        return None;
    }
    let words: Vec<usize> = rest.clone().filter(|&i| toks[i].is_word()).collect();
    if words.is_empty() || words.len() > 12 {
        return None;
    }
    let lw = |i: usize| toks[i].word().map(|w| lower(w.trim_end_matches(['.', ',']))).unwrap_or_default();
    // Skip how the restatement opens.
    let mut at = 0;
    if let Some(opener) = RESTATE_OPENERS.iter().filter(|o| o.iter().enumerate().all(|(k, p)| words.get(k).is_some_and(|&i| lw(i) == *p))).max_by_key(|o| o.len()) {
        at = opener.len();
    }
    // The new value, with its own modifiers.
    let first_mod = at;
    while words.get(at).is_some_and(|&i| VALUE_MODIFIERS.contains(&lw(i).as_str())) {
        at += 1;
    }
    let &value_at = words.get(at)?;
    let kind = kind_of(toks[value_at].word()?, false);
    if kind == Kind::Other {
        return None;
    }
    let when = is_when(kind);
    let value_len = if when { when_len(toks, value_at) } else { run_len(toks, value_at, kind) };
    let value_end = value_at + value_len;
    // A new time that is both a day and a clock time replaces the whole old one.
    let compound = when && {
        let kinds: Vec<Kind> = (value_at..value_end).filter_map(|i| toks[i].word().map(|w| kind_of(w, false))).filter(|k| is_when(*k)).collect();
        kinds.iter().any(|k| *k != kinds[0])
    };
    let mut new_mods: Vec<Tok> = words[first_mod..at].iter().map(|&i| toks[i].clone()).collect();
    // "This Tuesday." opened its sentence; inside the old one it is "this Tuesday".
    if let Some(Tok::Word(w)) = new_mods.first_mut() {
        *w = lower(w);
    }
    let new_value: Vec<Tok> = toks[value_at..value_end].to_vec();

    // The old value: the last one of the same kind in the previous sentence,
    // or after an erase, the last time or day of another kind.
    let same = prev.clone().rev().find(|&j| toks[j].word().is_some_and(|w| kind_of(w, j == prev.start) == kind));
    let (old_at, whole) = match same {
        Some(j) => (j, compound),
        None if erased && when && timeish(toks, value_at..value_end) => {
            let j = prev.clone().rev().find(|&j| toks[j].word().is_some_and(|w| is_when(kind_of(w, j == prev.start))))?;
            let s = when_start(toks, prev.start, j);
            if !timeish(toks, s..(s + when_len(toks, s)).min(prev.end)) {
                return None;
            }
            (j, true)
        }
        None => return None,
    };
    let (mut old_start, old_end) = if whole {
        let s = when_start(toks, prev.start, old_at);
        (s, (s + when_len(toks, s)).min(prev.end).max(old_at + 1))
    } else {
        let old_kind = toks[old_at].word().map_or(kind, |w| kind_of(w, old_at == prev.start));
        (old_at, old_at + run_len(toks, old_at, old_kind).min(prev.end - old_at))
    };
    let value_from = old_start;
    while old_start > prev.start && toks[old_start - 1].word().is_some_and(|w| VALUE_MODIFIERS.contains(&lower(w).as_str())) {
        old_start -= 1;
    }
    let old_mods: Vec<Tok> = toks[old_start..value_from].to_vec();
    while old_start > prev.start && toks[old_start - 1].word().is_some_and(|w| HEDGES.contains(&lower(w).as_str())) {
        old_start -= 1;
    }

    // Words after the new value carry on from it only where the old value ended its sentence.
    let carries_on = words.iter().any(|&i| i >= value_end);
    if carries_on {
        let old_ends_sentence = !toks[old_end..prev.end].iter().any(Tok::is_word);
        let next = toks.get(value_end);
        let next_word = next.and_then(Tok::word).map(lower);
        let continues = if when {
            matches!(next, Some(Tok::Punct(','))) || next_word.as_deref().is_some_and(|w| CARRY_ON.contains(&w))
        } else {
            // A new name for the person greeted: "Hey Colin. Never mind. Leo, ...".
            kind == Kind::Name && old_start == prev.start + 1 && greeting_word(toks, prev.start) && vocative_at(toks, value_at)
        };
        if !old_ends_sentence || !continues {
            return None;
        }
    }

    let mut out: Vec<Tok> = toks[prev.start..old_start].to_vec();
    // The new value keeps the old modifiers unless it brings its own.
    out.extend(if new_mods.is_empty() { old_mods } else { new_mods });
    out.extend(new_value);
    if carries_on {
        out.extend_from_slice(&toks[value_end..rest.end]);
    } else {
        out.extend_from_slice(&toks[old_end..prev.end]);
    }
    Some(out)
}

/// Common words that open a sentence and go lower case after a kept greeting.
const SENTENCE_OPENERS: &[&str] =
    &["the", "a", "an", "it", "it's", "we", "we're", "they", "our", "my", "your", "this", "that", "there", "let's", "can", "could", "would", "will", "please", "so", "and", "but"];

/// "Hey", "Hi", "Hello", "Dear", or "Yo".
fn greeting_word(toks: &[Tok], i: usize) -> bool {
    toks.get(i).and_then(Tok::word).is_some_and(|w| ["hey", "hi", "hello", "dear", "yo"].contains(&lower(w).as_str()))
}

/// A greeting at the start of a sentence ("Hey Ashlee,"), kept when the rest goes.
fn greeting_len(toks: &[Tok], start: usize) -> usize {
    if !greeting_word(toks, start) {
        return 0;
    }
    match (toks.get(start + 1), toks.get(start + 2)) {
        (Some(Tok::Word(_)), Some(Tok::Punct(','))) => 3,
        (Some(Tok::Punct(',')), _) => 2,
        _ => 0,
    }
}

/// Resolves self-corrections. Returns the edited tokens and whether anything changed.
///
/// * "coffee at 2 actually 3" becomes "coffee at 3" (same kind of value).
/// * "send it to John, I mean Jane" becomes "send it to Jane".
/// * "go to the park, actually to the beach" becomes "go to the beach" (restart).
/// * "Let's meet Monday. Scratch that. Let's meet Friday." keeps only the last sentence.
/// * "I actually enjoyed it" is untouched: nothing comparable precedes "actually".
pub fn backtrack(mut toks: Vec<Tok>) -> (Vec<Tok>, bool) {
    let mut changed = false;
    let mut guard = 0;
    'scan: loop {
        guard += 1;
        if guard > 32 {
            break;
        }
        let lw: Vec<Option<String>> = toks.iter().map(|t| t.word().map(lower)).collect();
        for m in 0..toks.len() {
            if !toks[m].is_word() {
                continue;
            }
            // "Send it at three. Make it four." restates the value of the sentence before.
            if m > 0 && sentence_start(&toks, m) == m && SENTENCE_CORRECTIONS.iter().any(|p| match_phrase(&lw, m, p)) {
                let prev_start = sentence_start(&toks, m - 1);
                let rest_end = sentence_end(&toks, m);
                if let Some(fixed) = restate(&toks, prev_start..m, m..rest_end, false) {
                    let mut next: Vec<Tok> = toks[..prev_start].to_vec();
                    next.extend(fixed);
                    next.extend_from_slice(&toks[rest_end..]);
                    toks = tidy(next);
                    changed = true;
                    continue 'scan;
                }
            }
            // Erase markers drop the sentence (or clause) they close.
            if let Some(len) = ERASE.iter().find(|p| match_phrase(&lw, m, p)).map(|p| p.len()).filter(|&len| erase_is_correction(&toks, &lw, m, len)) {
                let start = sentence_start(&toks, m);
                let mut end = m + len;
                while matches!(toks.get(end), Some(Tok::Punct(_))) {
                    end += 1;
                }
                // "Actually, scratch that" starts its sentence just as "Scratch that" does.
                let opens_sentence = start == m || only_leads(&toks, start..m);
                if opens_sentence && start == 0 {
                    // Nothing before the marker: drop it and what leads up to it.
                    toks.drain(0..end);
                } else if opens_sentence {
                    let prev_start = sentence_start(&toks, start.saturating_sub(1));
                    let rest_end = sentence_end(&toks, end);
                    if let Some(fixed) = restate(&toks, prev_start..start, end..rest_end, true) {
                        // "...is Thursday. Scratch that. It's this Tuesday." keeps the sentence, with Tuesday.
                        let mut next: Vec<Tok> = toks[..prev_start].to_vec();
                        next.extend(fixed);
                        next.extend_from_slice(&toks[rest_end..]);
                        toks = next;
                    } else {
                        // The previous sentence goes, except a greeting that opened it.
                        let keep = greeting_len(&toks, prev_start);
                        let mut next: Vec<Tok> = toks[..prev_start + keep].to_vec();
                        let mut after = toks[end..].to_vec();
                        // "Hey Ashlee, the memo is ready." not "Hey Ashlee, The memo".
                        if keep > 0
                            && let Some(Tok::Word(w)) = after.first_mut()
                            && SENTENCE_OPENERS.contains(&lower(w).as_str())
                        {
                            *w = lower(w);
                        }
                        next.extend(after);
                        toks = next;
                    }
                } else {
                    // Mid-sentence: what the marker takes back is the clause before it, after any greeting.
                    let greet = greeting_len(&toks, start);
                    let clause = start + greet;
                    let mut clause_end = m;
                    while clause_end > clause && matches!(toks[clause_end - 1], Tok::Punct(_)) {
                        clause_end -= 1;
                    }
                    let rest_end = sentence_end(&toks, end);
                    if let Some(mut fixed) = restate(&toks, clause..clause_end, end..rest_end, true) {
                        // "let's meet at 3 never mind 4" keeps the sentence, with 4.
                        if let Some(close) = toks[..rest_end].last().filter(|t| t.is_sentence_end() && !matches!(t, Tok::Newline(_)))
                            && !fixed.last().is_some_and(Tok::is_sentence_end)
                        {
                            fixed.push(close.clone());
                        }
                        let mut next: Vec<Tok> = toks[..clause].to_vec();
                        next.extend(fixed);
                        next.extend_from_slice(&toks[rest_end..]);
                        toks = next;
                    } else if greet > 0 && m == clause && vocative_at(&toks, end) {
                        // "Hey Colin, never mind, Leo, ..." greets Leo instead.
                        toks.drain(start + 1..end);
                    } else if greet > 0 && clause_end > clause {
                        // "Hey Colin, the deck is late, never mind, ..." still greets Colin.
                        toks.drain(clause..end);
                        if let Some(Tok::Word(w)) = toks.get_mut(clause)
                            && SENTENCE_OPENERS.contains(&lower(w).as_str())
                        {
                            *w = lower(w);
                        }
                    } else {
                        toks.drain(start..end);
                    }
                }
                toks = tidy(toks);
                changed = true;
                continue 'scan;
            }
            let strong = STRONG.iter().find(|p| match_phrase(&lw, m, p)).map(|p| p.len()).filter(|&len| strong_is_correction(&toks, &lw, m, len));
            let soft = SOFT.iter().find(|p| match_phrase(&lw, m, p)).map(|p| p.len());
            let Some(len) = strong.or(soft) else { continue };
            let is_strong = strong.is_some();

            let sent = sentence_start(&toks, m);
            let mut left_end = m;
            while left_end > sent && matches!(toks[left_end - 1], Tok::Punct(_)) {
                left_end -= 1;
            }
            let mut right = m + len;
            while matches!(toks.get(right), Some(Tok::Punct(','))) {
                right += 1;
            }
            if right >= toks.len() || !toks[right].is_word() {
                continue;
            }
            if left_end == sent || only_leads(&toks, sent..m) {
                // "Our meeting is Thursday. Actually, it's Tuesday." corrects the sentence before.
                if sent > 0 {
                    let prev_start = sentence_start(&toks, sent - 1);
                    let rest_end = sentence_end(&toks, right);
                    if let Some(fixed) = restate(&toks, prev_start..sent, right..rest_end, false) {
                        let mut next: Vec<Tok> = toks[..prev_start].to_vec();
                        next.extend(fixed);
                        next.extend_from_slice(&toks[rest_end..]);
                        toks = tidy(next);
                        changed = true;
                        continue 'scan;
                    }
                }
                continue;
            }
            let y_word = toks[right].word().unwrap_or_default().to_string();
            let y_kind = kind_of(&y_word, false);

            // 1. Same kind of value: replace the nearest earlier value of that kind.
            if y_kind != Kind::Other {
                let found = (sent..left_end).rev().find(|&j| toks[j].word().is_some_and(|w| kind_of(w, j == sent) == y_kind));
                if let Some(j) = found {
                    let x_len = run_len(&toks, j, y_kind).min(left_end - j);
                    let y_len = run_len(&toks, right, y_kind);
                    let mut next: Vec<Tok> = toks[..j].to_vec();
                    next.extend_from_slice(&toks[right..right + y_len]);
                    next.extend_from_slice(&toks[j + x_len..left_end]);
                    next.extend_from_slice(&toks[right + y_len..]);
                    toks = tidy(next);
                    changed = true;
                    continue 'scan;
                }
            }

            // 2. Restart: the correction repeats the words where the speaker went wrong.
            let max_n = 3.min(toks.len() - right);
            for n in (1..=max_n).rev() {
                let probe: Vec<Option<String>> = lw[right..right + n].to_vec();
                if probe.iter().any(Option::is_none) {
                    continue;
                }
                let weak_single = n == 1 && probe[0].as_deref().is_some_and(|w| FUNCTION_WORDS.contains(&w));
                if n == 1 && !is_strong {
                    continue;
                }
                if n < 2 && !is_strong && weak_single {
                    continue;
                }
                let hit = (sent..left_end.saturating_sub(n - 1)).rev().find(|&j| (0..n).all(|k| lw[j + k] == probe[k]));
                if let Some(j) = hit {
                    let mut next: Vec<Tok> = toks[..j].to_vec();
                    next.extend_from_slice(&toks[right..]);
                    toks = tidy(next);
                    changed = true;
                    continue 'scan;
                }
            }

            // 3. A strong marker right after a single replaced word: "Tuesday, sorry, Wednesday" handled
            //    above; "the deck, I mean the memo" falls through to a one-word swap of the noun.
            if is_strong && left_end - sent >= 2 {
                let right_words: Vec<&Tok> = toks[right..].iter().take_while(|t| t.is_word()).collect();
                if right_words.len() <= 3 && toks.get(right + right_words.len()).is_none_or(|t| !t.is_word()) {
                    let swap_from = left_end - right_words.len().min(left_end - sent);
                    let mut next: Vec<Tok> = toks[..swap_from].to_vec();
                    next.extend_from_slice(&toks[right..]);
                    toks = tidy(next);
                    changed = true;
                    continue 'scan;
                }
            }
        }
        break;
    }
    (toks, changed)
}

/* ------------------------------------------------------------------ lists */

const ORDINALS: &[&[&str]] = &[
    &["first", "firstly", "number one"],
    &["second", "secondly", "number two"],
    &["third", "thirdly", "number three"],
    &["fourth", "fourthly", "number four"],
    &["fifth", "fifthly", "number five"],
    &["sixth", "number six"],
];
const CARDINALS: &[&str] = &["one", "two", "three", "four", "five", "six"];
const COUNT_NOUNS: &[&str] = &["things", "points", "items", "steps", "options", "reasons", "ideas", "questions", "parts", "tasks", "goals", "notes"];

/// Words before an ordinal that make it part of a phrase ("the first thing", "my second try"), not a list marker.
const ORDINAL_PHRASE: &[&str] = &["the", "a", "an", "my", "your", "our", "their", "his", "her", "its", "this", "that", "every", "each", "at", "for", "is", "was"];

fn marker_at(lw: &[Option<String>], i: usize, idx: usize, cardinal: bool) -> Option<usize> {
    let w = lw.get(i)?.as_deref()?.trim_end_matches([',', '.', ':']);
    if !cardinal && i > 0 && lw[i - 1].as_deref().is_some_and(|p| ORDINAL_PHRASE.contains(&p.trim_end_matches([',', '.', ':']))) {
        return None;
    }
    if cardinal {
        return (CARDINALS.get(idx) == Some(&w)).then_some(1);
    }
    for form in ORDINALS.get(idx)?.iter() {
        let parts: Vec<&str> = form.split(' ').collect();
        if parts.len() == 1 && parts[0] == w {
            return Some(1);
        }
        if parts.len() == 2 && parts[0] == w && lw.get(i + 1).and_then(|x| x.as_deref()).map(|x| x.trim_end_matches([',', '.', ':'])) == Some(parts[1]) {
            return Some(2);
        }
    }
    None
}

/// Formats spoken lists. Enumerations become a numbered list and "bullet
/// point" runs a bulleted one; cardinal lists ("one ... two ...") need a count
/// phrase before them ("three things", "the following") to avoid false
/// positives. A list said by name ("grocery list, eggs, milk, bread", "my
/// to-do list is call Sam, pay rent, and book the flights") becomes its name
/// with a colon and one item per line, and a counted series inside a sentence
/// gets a colon ("I need three things: eggs, milk, and bread").
pub fn spoken_lists(toks: Vec<Tok>) -> (Vec<Tok>, bool) {
    let lw: Vec<Option<String>> = toks.iter().map(|t| t.word().map(lower)).collect();

    // Bullets: "bullet point milk bullet point eggs".
    let bullet_idx: Vec<usize> = (0..toks.len())
        .filter(|&i| {
            match_phrase(&lw, i, &["bullet", "point"]) || match_phrase(&lw, i, &["bullet"]) && !match_phrase(&lw, i, &["bullet", "point"]) && i + 1 < toks.len() && lw[i].as_deref() == Some("bullet")
        })
        .collect();
    let bullet_idx: Vec<usize> = bullet_idx.into_iter().filter(|&i| i == 0 || lw[i - 1].as_deref() != Some("bullet")).collect();
    if bullet_idx.len() >= 2 {
        let mut out: Vec<Tok> = tidy(toks[..bullet_idx[0]].to_vec());
        if !out.is_empty() {
            strip_end(&mut out);
            out.push(Tok::Punct(':'));
        }
        for (k, &start) in bullet_idx.iter().enumerate() {
            let skip = if match_phrase(&lw, start, &["bullet", "point"]) { 2 } else { 1 };
            let end = bullet_idx.get(k + 1).copied().unwrap_or(toks.len());
            let mut item = tidy(toks[start + skip..end].to_vec());
            strip_end(&mut item);
            strip_and(&mut item);
            if item.is_empty() {
                continue;
            }
            out.push(Tok::Newline(1));
            out.push(Tok::Word("-".into()));
            push_item(&mut out, item);
        }
        return (out, true);
    }

    for cardinal in [false, true] {
        let mut marks: Vec<(usize, usize)> = Vec::new();
        let mut want = 0;
        let mut i = 0;
        while i < toks.len() {
            if let Some(len) = marker_at(&lw, i, want, cardinal) {
                marks.push((i, len));
                want += 1;
                i += len;
                continue;
            }
            i += 1;
        }
        if marks.len() < 2 {
            continue;
        }
        let first = marks[0].0;
        if cardinal {
            let window: Vec<String> = lw[first.saturating_sub(4)..first].iter().flatten().map(|w| w.trim_end_matches([',', '.', ':']).to_string()).collect();
            let counted = window.iter().any(|w| COUNT_NOUNS.contains(&w.as_str())) || window.windows(2).any(|p| p[0] == "the" && p[1] == "following");
            if !counted {
                continue;
            }
        }
        // Items must be short: long spans mean the words were prose, not a list.
        let spans: Vec<(usize, usize)> = marks.iter().enumerate().map(|(k, &(s, len))| (s + len, marks.get(k + 1).map_or(toks.len(), |m| m.0))).collect();
        if spans.iter().any(|&(a, b)| b <= a || b - a > 16) {
            continue;
        }
        let mut out: Vec<Tok> = tidy(toks[..first].to_vec());
        if !out.is_empty() {
            strip_end(&mut out);
            out.push(Tok::Punct(':'));
        }
        for (k, &(a, b)) in spans.iter().enumerate() {
            let mut item = tidy(toks[a..b].to_vec());
            strip_end(&mut item);
            strip_and(&mut item);
            if item.is_empty() {
                continue;
            }
            out.push(Tok::Newline(1));
            out.push(Tok::Word(format!("{}.", k + 1)));
            push_item(&mut out, item);
        }
        return (out, true);
    }
    if let Some(out) = named_list(&toks) {
        return (out, true);
    }
    counted_colon(toks)
}

/* ------------------------------------------------------------ named lists */

/// Words that name a list: "grocery list", "my to-do list", "ingredients".
const LIST_WORDS: &[&str] = &["list", "lists", "checklist", "groceries", "ingredients", "supplies", "agenda", "errands", "chores", "todos", "to-dos", "menu"];
/// Words that name a list only with what follows: "things to bring", "stuff we need".
const WEAK_LIST_WORDS: &[&str] = &["things", "stuff", "items"];
/// Words between a list's name and its items: "my list is eggs, milk".
const LIST_LINKS: &[&str] = &["is", "are", "includes", "include", "has", "contains"];
/// Words that start an item but are not part of it: "and butter", "oh and apples".
const ITEM_LEADS: &[&str] = &["and", "or", "also", "plus", "then", "oh"];
/// Words that make a phrase a clause, not a list item.
const CLAUSE_WORDS: &[&str] = &[
    "i", "i'm", "i'll", "i've", "i'd", "we", "we're", "we'll", "we've", "you", "you're", "you'll", "he", "she", "he's", "she's", "they", "they're", "it's", "let's", "that's", "there's", "is", "are",
    "was", "were", "because", "but", "so", "if", "when", "while", "although", "which", "who",
];
/// Words in one item at most; a longer run is prose, not a list.
const MAX_ITEM_WORDS: usize = 6;
/// Items said as separate sentences ("Eggs. Milk. Bread.") are shorter still.
const MAX_SENTENCE_ITEM_WORDS: usize = 4;

/// One run of an item's tokens, and where it started.
struct Segment {
    at: usize,
    toks: Vec<Tok>,
}

fn word_count(toks: &[Tok]) -> usize {
    toks.iter().filter(|t| t.is_word()).count()
}

/// Drops "and", "oh and", "also" from the start of an item and punctuation from its end.
fn clean_item(mut item: Vec<Tok>) -> Vec<Tok> {
    while matches!(item.first(), Some(Tok::Punct(_))) || item.first().and_then(Tok::word).is_some_and(|w| ITEM_LEADS.contains(&lower(w).as_str())) {
        item.remove(0);
    }
    strip_end(&mut item);
    item
}

fn is_item(item: &[Tok], max_words: usize) -> bool {
    let n = word_count(item);
    (1..=max_words).contains(&n) && !item.iter().filter_map(Tok::word).any(|w| CLAUSE_WORDS.contains(&lower(w).as_str()))
}

/// Where the items begin after a list's name: past a colon, comma, period,
/// or line break, or past a linking word ("is", "are"). The flag says a
/// linking word was used, which asks for a longer list before formatting.
fn list_opening(toks: &[Tok], lw: &[Option<String>], at: usize) -> Option<(usize, bool)> {
    match toks.get(at)? {
        Tok::Punct(':' | ',' | '.' | ';') | Tok::Newline(_) => {
            let mut i = at;
            while matches!(toks.get(i), Some(Tok::Punct(_) | Tok::Newline(_))) {
                i += 1;
            }
            Some((i, false))
        }
        Tok::Word(_) => {
            let w = lw.get(at)?.as_deref()?;
            if LIST_LINKS.contains(&w) {
                return Some((at + 1, true));
            }
            // "would be", "will be"
            if matches!(w, "would" | "will") && lw.get(at + 1).and_then(|x| x.as_deref()) == Some("be") {
                return Some((at + 2, true));
            }
            None
        }
        _ => None,
    }
}

/// The items of a list from `from`, and where the text after the list starts.
/// Items separated by commas run to the end of the sentence, the last one
/// split at its "and" ("bread and butter" in "eggs, milk, bread and butter").
/// Items said as separate sentences run while each is a few words with no
/// clause in it. None when the words read as prose.
fn list_items(toks: &[Tok], from: usize) -> Option<(Vec<Vec<Tok>>, usize)> {
    let mut segments: Vec<Segment> = Vec::new();
    let mut current = Segment { at: from, toks: Vec::new() };
    let mut commas = false;
    let mut sentences = false;
    let mut end = toks.len();
    let mut i = from;
    while i < toks.len() {
        match &toks[i] {
            Tok::Punct(',' | ';') => {
                commas = true;
                segments.push(std::mem::replace(&mut current, Segment { at: i + 1, toks: Vec::new() }));
            }
            Tok::Punct('.' | '!' | '?') | Tok::Newline(_) => {
                segments.push(std::mem::replace(&mut current, Segment { at: i + 1, toks: Vec::new() }));
                if commas || matches!(toks[i], Tok::Punct('!' | '?')) {
                    end = i + 1;
                    break;
                }
                sentences = true;
            }
            Tok::Punct(':') => {
                end = i;
                break;
            }
            other => current.toks.push(other.clone()),
        }
        i += 1;
    }
    if i >= toks.len() {
        segments.push(current);
    }
    segments.retain(|s| s.toks.iter().any(Tok::is_word));

    let mut items: Vec<Vec<Tok>> = Vec::new();
    if sentences && !commas {
        // "Eggs. Milk. Bread. I'll be home at five." The list ends where a sentence begins.
        let mut sentence_end = end;
        for seg in &segments {
            let item = clean_item(seg.toks.clone());
            if !is_item(&item, MAX_SENTENCE_ITEM_WORDS) {
                sentence_end = seg.at;
                break;
            }
            items.push(item);
        }
        if items.len() >= 2 {
            return Some((items, sentence_end));
        }
        // One sentence: its items are joined by "and" ("a toothbrush and a charger").
        items.clear();
        end = segments.get(1).map_or(toks.len(), |s| s.at);
        segments.truncate(1);
    }
    let count = segments.len();
    let is_and = |t: &Tok| t.word().is_some_and(|w| matches!(lower(w).as_str(), "and" | "or"));
    for (k, seg) in segments.into_iter().enumerate() {
        let starts_with_and = seg.toks.first().is_some_and(is_and);
        let item = clean_item(seg.toks);
        // The last part of a series without a comma before its "and" holds more
        // than one item. After commas, its first "and" starts the final item, which
        // may have an "and" of its own ("eggs, milk, bread and butter",
        // "pay rent and buy milk and eggs"); with no commas at all, every "and"
        // separates two ("eggs and milk and bread").
        let parts = if k + 1 == count && !starts_with_and { split_at_and(item, count == 1) } else { vec![item] };
        for part in parts {
            if !is_item(&part, MAX_ITEM_WORDS) {
                return None;
            }
            items.push(part);
        }
    }
    Some((items, end))
}

/// Splits an item at its first "and" or "or", or at every one when `every`.
fn split_at_and(item: Vec<Tok>, every: bool) -> Vec<Vec<Tok>> {
    let mut parts: Vec<Vec<Tok>> = Vec::new();
    let mut current: Vec<Tok> = Vec::new();
    for t in item {
        let joins = t.word().is_some_and(|w| matches!(lower(w).as_str(), "and" | "or"));
        if joins && !current.is_empty() && (every || parts.is_empty()) {
            parts.push(clean_item(std::mem::take(&mut current)));
            continue;
        }
        current.push(t);
    }
    let last = clean_item(current);
    if !last.is_empty() || parts.is_empty() {
        parts.push(last);
    }
    // "bread and" with nothing after it was one item.
    if parts.iter().any(Vec::is_empty) {
        return vec![clean_item(parts.into_iter().flatten().collect())];
    }
    parts
}

/// Words a spoken list's name may start with that are not part of it: "Okay,
/// so my shopping list". Dropped only before "my", "the", "our", and the like.
const HEADER_LEADS: &[&str] = &["okay", "ok", "alright", "so", "well", "um", "uh"];
const HEADER_STARTS: &[&str] = &["my", "our", "your", "the", "this", "here's", "here", "i", "we", "his", "her", "their"];

fn trim_header_lead(header: &mut Vec<Tok>) {
    let lead = header.iter().take_while(|t| matches!(t, Tok::Punct(',')) || t.word().is_some_and(|w| HEADER_LEADS.contains(&lower(w).as_str()))).count();
    if lead > 0 && header.get(lead).and_then(Tok::word).is_some_and(|w| HEADER_STARTS.contains(&lower(w).as_str())) {
        header.drain(..lead);
    }
}

/// "to do list" is written "to-do list".
fn hyphenate_to_do(header: &mut Vec<Tok>) {
    let mut k = 0;
    while k + 2 < header.len() {
        let w = |t: &Tok| t.word().map(lower);
        if w(&header[k]).as_deref() == Some("to") && w(&header[k + 1]).as_deref() == Some("do") && w(&header[k + 2]).is_some_and(|x| x.starts_with("list")) {
            let to = header[k].word().unwrap_or("to").to_string();
            header.splice(k..k + 2, [Tok::Word(format!("{to}-do"))]);
        }
        k += 1;
    }
}

/// A list said by its name ("grocery list, eggs, milk, bread"; "my to-do
/// list is call Sam, pay rent, and book the flights") as its name with a
/// colon and one item per line. The name must open a sentence (after a few
/// words at most), and the items must be short and not read as clauses.
fn named_list(toks: &[Tok]) -> Option<Vec<Tok>> {
    let lw: Vec<Option<String>> = toks.iter().map(|t| t.word().map(lower)).collect();
    for name in 0..toks.len() {
        let Some(w) = lw[name].as_deref() else { continue };
        let strong = LIST_WORDS.contains(&w);
        if !strong && !WEAK_LIST_WORDS.contains(&w) {
            continue;
        }
        let start = sentence_start(toks, name);
        if word_count(&toks[start..name]) > 8 {
            continue;
        }
        // The name may go on: "list for tomorrow", "things to bring", "stuff we need".
        let weak_ok = matches!(lw.get(name + 1).and_then(|x| x.as_deref()), Some("to" | "i" | "we" | "you" | "for"));
        for ext in 0..=4 {
            let after = name + 1 + ext;
            if (name + 1..after).any(|k| !toks.get(k).is_some_and(Tok::is_word) || lw[k].as_deref().is_some_and(|x| LIST_LINKS.contains(&x))) {
                break;
            }
            if !strong && (ext == 0 || !weak_ok) {
                continue;
            }
            let Some((items_at, linked)) = list_opening(toks, &lw, after) else { continue };
            let (items, end) = list_items(toks, items_at)?;
            if items.len() < if linked { 3 } else { 2 } {
                return None;
            }
            let mut out: Vec<Tok> = tidy(toks[..start].to_vec());
            if out.iter().any(Tok::is_word) {
                strip_trailing_space(&mut out);
                out.push(Tok::Newline(1));
            } else {
                out.clear();
            }
            let mut header = tidy(toks[start..after].to_vec());
            strip_end(&mut header);
            trim_header_lead(&mut header);
            hyphenate_to_do(&mut header);
            if let Some(Tok::Word(first)) = header.first_mut() {
                *first = capitalize(first);
            }
            out.extend(header);
            out.push(Tok::Punct(':'));
            for item in items {
                out.push(Tok::Newline(1));
                out.push(Tok::Word("-".into()));
                push_item(&mut out, item);
            }
            let rest = tidy(toks.get(end..).unwrap_or_default().to_vec());
            if rest.iter().any(Tok::is_word) {
                out.push(Tok::Newline(2));
                match named_list(&rest) {
                    Some(more) => out.extend(more),
                    None => out.extend(rest),
                }
            }
            return Some(out);
        }
    }
    None
}

/// Line breaks the text before a list may end with.
fn strip_trailing_space(out: &mut Vec<Tok>) {
    while matches!(out.last(), Some(Tok::Newline(_))) {
        out.pop();
    }
}

/// "I need three things, eggs, milk and bread" introduces its series with a
/// colon: "three things: eggs, milk and bread". Also "the following,".
fn counted_colon(mut toks: Vec<Tok>) -> (Vec<Tok>, bool) {
    const COUNTS: &[&str] = &["two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "few", "couple", "several"];
    let lw: Vec<Option<String>> = toks.iter().map(|t| t.word().map(lower)).collect();
    let mut changed = false;
    for i in 1..toks.len() {
        if toks[i] != Tok::Punct(',') {
            continue;
        }
        let prev = lw[i - 1].as_deref().unwrap_or_default();
        let before = if i >= 2 { lw[i - 2].as_deref().unwrap_or_default() } else { "" };
        let counted = COUNT_NOUNS.contains(&prev) && (COUNTS.contains(&before) || before.chars().all(|c| c.is_ascii_digit()) && !before.is_empty());
        let following = prev == "following" && before == "the";
        if !(counted || following) {
            continue;
        }
        // A series follows in the same sentence: another comma, or "and" / "or".
        let series = toks[i + 1..].iter().take_while(|t| !t.is_sentence_end()).any(|t| *t == Tok::Punct(',') || t.word().is_some_and(|w| matches!(lower(w).as_str(), "and" | "or")));
        let clause = toks[i + 1..].iter().take_while(|t| !t.is_sentence_end()).filter_map(Tok::word).any(|w| CLAUSE_WORDS.contains(&lower(w).as_str()));
        if series && !clause {
            toks[i] = Tok::Punct(':');
            changed = true;
        }
    }
    (toks, changed)
}

fn strip_end(item: &mut Vec<Tok>) {
    while matches!(item.last(), Some(Tok::Punct(_))) {
        item.pop();
    }
}

fn strip_and(item: &mut Vec<Tok>) {
    if let Some(Tok::Word(w)) = item.last()
        && matches!(lower(w).as_str(), "and" | "then" | "also")
    {
        item.pop();
    }
    strip_end(item);
}

fn push_item(out: &mut Vec<Tok>, mut item: Vec<Tok>) {
    if let Some(Tok::Word(w)) = item.first_mut() {
        *w = capitalize(w);
    }
    out.extend(item);
}

/* ---------------------------------------------------------- polish check */

/// Words a polish may drop without losing what the speaker meant.
const DROPPABLE: &[&str] = &[
    "um",
    "umm",
    "uh",
    "uhh",
    "uhm",
    "erm",
    "er",
    "ah",
    "eh",
    "hmm",
    "mm",
    "like",
    "so",
    "basically",
    "actually",
    "just",
    "really",
    "literally",
    "you",
    "know",
    "i",
    "mean",
    "well",
    "okay",
    "ok",
    "yeah",
    "oh",
    "kind",
    "sort",
    "of",
    "and",
    "but",
    "then",
    "anyway",
    "right",
    "the",
    "a",
    "an",
];

/// Lower case words without surrounding punctuation, for comparing texts.
fn plain_words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| c.is_whitespace() || matches!(c, '-' | '/' | '\u{2013}' | '\u{2014}'))
        .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()).replace(['\'', '\u{2019}'], ""))
        .filter(|w| !w.is_empty())
        .collect()
}

/// Where the words after the last correction cue start ("never mind", "I mean").
fn after_last_cue(words: &[String]) -> usize {
    let lw: Vec<Option<String>> = words.iter().cloned().map(Some).collect();
    let mut from = 0;
    for i in 0..words.len() {
        if let Some(len) = STRONG.iter().chain(ERASE).chain(SOFT).filter(|p| match_phrase(&lw, i, p)).map(|p| p.len()).max() {
            from = from.max(i + len);
        }
    }
    from.min(words.len())
}

/// The polished text still has `word`, maybe written another way ("four" as
/// "4", "4am" as "4 a.m.", "colin" as "collin", "e mail" as "email").
fn kept_word(word: &str, out: &[String]) -> bool {
    if out.iter().any(|o| o == word) {
        return true;
    }
    let digits = |w: &str| w.chars().filter(char::is_ascii_digit).collect::<String>();
    let wanted = digits(word);
    if !wanted.is_empty() && out.iter().any(|o| digits(o) == wanted) {
        return true;
    }
    if NUMBER_WORDS.contains(&word) && out.iter().any(|o| !digits(o).is_empty() || NUMBER_WORDS.contains(&o.as_str())) {
        return true;
    }
    let close = |o: &String| {
        let longest = o.chars().count().max(word.chars().count());
        longest > 0 && crate::text::edit_distance(o, word) * 10 <= longest * 4
    };
    out.iter().any(close) || out.windows(2).any(|p| format!("{}{}", p[0], p[1]) == word)
}

/// True when a polish kept what the speaker meant. Corrections only take back
/// the words before them, so the meaningful words after the last correction
/// cue must all still be there: "Hey Colin, never mind, Leo, meeting is at
/// 4am" is not "Hey Leo, meeting." A missing word or two is a cleanup; more
/// is lost meaning, and the deterministic text is used instead.
pub fn polish_keeps_meaning(polished: &str, said: &str) -> bool {
    let said_words = plain_words(said);
    let out = plain_words(polished);
    let tail: Vec<&String> = said_words[after_last_cue(&said_words)..].iter().filter(|w| !DROPPABLE.contains(&w.as_str())).collect();
    let lost = tail.iter().filter(|w| !kept_word(w, &out)).count();
    lost <= 1 || lost * 4 <= tail.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::token::{render, tokenize};

    fn bt(s: &str) -> String {
        render(&backtrack(tokenize(s)).0)
    }

    #[test]
    fn fillers_go_but_meaning_stays() {
        let (t, c) = remove_fillers(tokenize("um so I was, like, thinking we could uh ship it, you know"));
        assert!(c);
        assert_eq!(render(&t), "so I was thinking we could ship it");
        let (t, _) = remove_fillers(tokenize("I like this plan"));
        assert_eq!(render(&t), "I like this plan");
        let (t, _) = remove_fillers(tokenize("I I think the the plan works"));
        assert_eq!(render(&t), "I think the plan works");
    }

    #[test]
    fn words_that_look_like_corrections_but_belong_to_the_sentence_stay() {
        // An erase verb with an object is an instruction in the text, and words before a marker can make it the sentence's own verb.
        for said in [
            "We need to fix the login. Delete that old migration file too.",
            "You should ignore that warning for now.",
            "Don't forget that we need to ship on Friday.",
            "Please cancel that subscription before the trial ends.",
            "I want to cancel that order.",
            "Never mind the cost, we should buy the faster machine.",
            // "Make that" is also an ordinary verb, and "sorry" an apology.
            "Can you make that button blue.",
            "Thanks so much, sorry about that.",
            "Sorry for the delay, the build is green now.",
            "It crashes on start. I mean it.",
        ] {
            assert_eq!(bt(said), said, "{said}");
        }
        // The corrections they were confused with still work.
        assert_eq!(bt("let's meet at three, make that four"), "let's meet at four");
        assert_eq!(bt("I will be late. Delete that. I am on my way."), "I am on my way.");
        assert_eq!(bt("the call is at 3, cancel that, 4"), "the call is at 4");
    }

    #[test]
    fn an_ordinal_inside_a_phrase_is_not_a_list() {
        let said = "So the first thing is the login page. The second thing is that the sidebar is too wide.";
        let (t, changed) = spoken_lists(tokenize(said));
        assert!(!changed, "{}", render(&t));
        assert_eq!(render(&t), said);
    }

    #[test]
    fn backtrack_numbers_names_days() {
        assert_eq!(bt("coffee at 2 actually 3"), "coffee at 3");
        assert_eq!(bt("let's meet at three, actually four"), "let's meet at four");
        assert_eq!(bt("meet at three on Friday, actually four"), "meet at four on Friday");
        assert_eq!(bt("send it to John, I mean Jane"), "send it to Jane");
        assert_eq!(bt("see you Tuesday, sorry, Wednesday"), "see you Wednesday");
        assert_eq!(bt("budget is 40 dollars no wait 50 dollars"), "budget is 50 dollars");
    }

    #[test]
    fn backtrack_restarts_and_erasures() {
        assert_eq!(bt("we should go to the park, actually to the beach"), "we should go to the beach");
        assert_eq!(bt("I think we should go actually I think we should stay"), "I think we should stay");
        assert_eq!(bt("Let's meet Monday. Scratch that. Let's meet Friday."), "Let's meet Friday.");
        assert_eq!(bt("send the deck to Mark, I mean the memo"), "send the memo");
    }

    #[test]
    fn backtrack_leaves_plain_actually_alone() {
        assert_eq!(bt("I actually enjoyed the talk"), "I actually enjoyed the talk");
        assert_eq!(bt("Actually, that works for me"), "Actually, that works for me");
        assert_eq!(bt("what I mean is simple"), "what I mean is simple");
    }

    #[test]
    fn corrections_replace_the_value_and_keep_the_sentence() {
        // Dictations from 2026-12-03, through the whole pipeline.
        let run = |s: &str| crate::pipeline::process(s, &crate::pipeline::Options::light(), &crate::pipeline::Context::default()).text;
        assert_eq!(run("Hey colin, nevermind, Leo, meeting is at 4, i mean 4am"), "Hey Leo, meeting is at 4am.");
        assert_eq!(run("Hey Colin. Never mind. Leo, meeting is at four. I mean, 4 a.m."), "Hey Leo, meeting is at 4 a.m.");
        assert_eq!(run("Hey Colin, never mind, Leo, the meeting is at 4, I mean 4 a.m."), "Hey Leo, the meeting is at 4 a.m.");
        assert_eq!(run("We need to make the call before Monday 3 p.m. Never mind, I mean Tuesday 4 p.m. and call Priya."), "We need to make the call before Tuesday 4 p.m. and call Priya.");
        assert_eq!(run("Hi Colin. I mean no, Leo. Let's have our meeting at 3 p.m. I mean 4 a.m. Never mind. Uh this Tuesday."), "Hi Leo. Let's have our meeting this Tuesday.");
        assert_eq!(
            run("Hi Colin, couple things to sort out. We need to make the call before Monday 3 p.m. Never mind, I mean Tuesday 4pm and call Priya."),
            "Hi Colin, couple things to sort out. We need to make the call before Tuesday 4pm and call Priya."
        );
        assert_eq!(run("We have the meeting on Monday I mean no, the meeting on Tuesday at 3 p.m. and the video to film."), "We have the meeting on Tuesday at 3 p.m. and the video to film.");
        // A new sentence that is not a value for the old one still replaces it.
        assert_eq!(run("I talked to John. Never mind. Mary called and she is upset."), "Mary called and she is upset.");
        assert_eq!(run("The party is Friday. Never mind. Tuesday is better for everyone."), "Tuesday is better for everyone.");
        // Mid-sentence, and a single kind of value keeps the rest of the time.
        assert_eq!(bt("let's meet at 3 never mind 4"), "let's meet at 4");
        assert_eq!(bt("Hey Colin, the meeting is at 4, never mind, it's at 5."), "Hey Colin, the meeting is at 5.");
        assert_eq!(bt("meet on Tuesday at 3. Make it 4."), "meet on Tuesday at 4.");
        assert_eq!(bt("meet on Tuesday at 3, I mean Wednesday"), "meet on Wednesday at 3");
    }

    #[test]
    fn a_polish_must_keep_what_follows_a_correction() {
        assert!(!polish_keeps_meaning("Hey leo, meeting.", "Hey Colin, nevermind, Leo, meeting is at 4am."));
        assert!(!polish_keeps_meaning("Hi Leo. This Tuesday.", "Hi Leo. Let's have our meeting at 4 a.m. This Tuesday."));
        assert!(polish_keeps_meaning("Hey Leo, meeting is at 4 a.m.", "Hey Leo, meeting is at 4am."));
        assert!(polish_keeps_meaning("Let's meet at four.", "um so let's meet at three, actually four"));
        assert!(polish_keeps_meaning("I was thinking we could meet on Wednesday at ten. Which room are we in?", "So I was thinking we could meet on Wednesday at like ten and which room are we in"));
        assert!(polish_keeps_meaning("My grocery list:\n- Eggs\n- Milk\n- Peanut butter", "my grocery list is eggs milk and peanut butter"));
    }

    #[test]
    fn spoken_commands_work_and_stay_literal_when_needed() {
        let (t, _) = spoken_commands(tokenize("hello comma how are you question mark new paragraph see you"));
        assert_eq!(render(&t), "hello, how are you?\n\nsee you");
        let (t, _) = spoken_commands(tokenize("the grace period ended"));
        assert_eq!(render(&t), "the grace period ended");
        let (t, _) = spoken_commands(tokenize("a period of time"));
        assert_eq!(render(&t), "a period of time");
    }

    #[test]
    fn ordinal_and_counted_lists() {
        let (t, c) = spoken_lists(tokenize("thanks for the notes three things first the budget second the timeline and third the hiring plan"));
        assert!(c);
        assert_eq!(render(&t), "thanks for the notes three things:\n1. The budget\n2. The timeline\n3. The hiring plan");
        let (t, c) = spoken_lists(tokenize("two things one call Sam two book the room"));
        assert!(c);
        assert_eq!(render(&t), "two things:\n1. Call Sam\n2. Book the room");
        let (_, c) = spoken_lists(tokenize("one of us should call and two of them will come"));
        assert!(!c);
    }

    fn lists(s: &str) -> String {
        render(&spoken_lists(tokenize(s)).0)
    }

    #[test]
    fn lists_said_by_name() {
        assert_eq!(lists("Grocery list, eggs, milk, bread, butter, apples."), "Grocery list:\n- Eggs\n- Milk\n- Bread\n- Butter\n- Apples");
        assert_eq!(lists("Grocery list. Eggs. Milk. Bread. Butter."), "Grocery list:\n- Eggs\n- Milk\n- Bread\n- Butter");
        assert_eq!(lists("my grocery list is eggs, milk, bread and butter"), "My grocery list:\n- Eggs\n- Milk\n- Bread\n- Butter");
        assert_eq!(
            lists("My shopping list for tomorrow is eggs, milk, a loaf of sourdough bread, and peanut butter."),
            "My shopping list for tomorrow:\n- Eggs\n- Milk\n- A loaf of sourdough bread\n- Peanut butter"
        );
        assert_eq!(lists("Here's my to do list: call mom, pay rent, book the flights."), "Here's my to-do list:\n- Call mom\n- Pay rent\n- Book the flights");
        assert_eq!(lists("Things to bring, sunscreen, towels and snacks."), "Things to bring:\n- Sunscreen\n- Towels\n- Snacks");
        assert_eq!(lists("Ingredients, two cups flour, one cup sugar, three eggs."), "Ingredients:\n- Two cups flour\n- One cup sugar\n- Three eggs");
        // A list in the middle: its own lines, and the rest after it.
        assert_eq!(
            lists("Hi Sam. The agenda is budget review, hiring plan and Q3 goals. Let me know if I missed anything."),
            "Hi Sam.\nThe agenda:\n- Budget review\n- Hiring plan\n- Q3 goals\n\nLet me know if I missed anything."
        );
        assert_eq!(lists("Grocery list. Eggs. Milk. I'll be home at five."), "Grocery list:\n- Eggs\n- Milk\n\nI'll be home at five.");
        // Two items need the name said as a list.
        assert_eq!(lists("Packing list: a toothbrush and a charger."), "Packing list:\n- A toothbrush\n- A charger");
        // "Okay, so" is not part of the list's name.
        assert_eq!(lists("Okay, so my grocery list is eggs, milk, and bread."), "My grocery list:\n- Eggs\n- Milk\n- Bread");
        assert_eq!(lists("So many things to bring, tents, stoves and food."), "So many things to bring:\n- Tents\n- Stoves\n- Food");
        // Every "and" separates items when no commas were said; after commas, the first one does.
        assert_eq!(lists("My grocery list is eggs and milk and bread and butter."), "My grocery list:\n- Eggs\n- Milk\n- Bread\n- Butter");
        assert_eq!(lists("My to do list is call mom, pay rent and buy milk and eggs."), "My to-do list:\n- Call mom\n- Pay rent\n- Buy milk and eggs");
        assert_eq!(lists("Packing list: tent, stove, and salt and pepper."), "Packing list:\n- Tent\n- Stove\n- Salt and pepper");
    }

    #[test]
    fn prose_that_mentions_a_list_stays_prose() {
        for prose in [
            "We went through the list of options and picked one.",
            "add eggs milk and bread to the grocery list",
            "The agenda is packed today, so let's be quick.",
            "My list is long.",
            "The list is eggs and milk.",
            "I made a list, but I lost it.",
            "Things are going well, thanks.",
            "Put it on the list, then we can talk about the budget for next quarter and the hiring plan in detail.",
        ] {
            assert_eq!(lists(prose), render(&tokenize(prose)), "{prose}");
        }
    }

    #[test]
    fn a_spoken_list_through_the_whole_pipeline() {
        use crate::pipeline::{Context, Options, process};
        use crate::text::Tone;
        let out = process("um so my grocery list is uh eggs, milk, bread and butter", &Options::light(), &Context::default());
        assert_eq!(out.text, "My grocery list:\n- Eggs\n- Milk\n- Bread\n- Butter");
        assert!(out.edits.contains(&"filler words") && out.edits.contains(&"spoken list"), "{:?}", out.edits);
        // Styles and fitting to the cursor keep the lines and add no periods to the items.
        let casual = Options { tone: Some(Tone::Casual), ..Options::light() };
        let ctx = Context { before_cursor: "Hi team,\n\n".into(), after_cursor: "\n\nThanks".into(), ..Default::default() };
        let out = process("the agenda for Monday is budget review, hiring plan and Q3 goals. let me know if I missed anything", &casual, &ctx);
        assert_eq!(out.text, "The agenda for Monday:\n- Budget review\n- Hiring plan\n- Q3 goals\n\nLet me know if I missed anything.");
    }

    #[test]
    fn a_counted_series_gets_a_colon() {
        assert_eq!(lists("I need three things, eggs, milk and bread."), "I need three things: eggs, milk and bread.");
        assert_eq!(lists("Please bring the following, plates, cups, and napkins."), "Please bring the following: plates, cups, and napkins.");
        assert_eq!(lists("I have two things, but I forgot them."), "I have two things, but I forgot them.");
    }

    #[test]
    fn bullet_lists() {
        let (t, c) = spoken_lists(tokenize("groceries bullet point milk bullet point eggs bullet point bread"));
        assert!(c);
        assert_eq!(render(&t), "groceries:\n- Milk\n- Eggs\n- Bread");
    }
}
