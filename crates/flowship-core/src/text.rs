//! Text rules after the natural edits: dictionary, snippets, names from
//! context, sentence casing and end punctuation, writing styles, and fitting the
//! result to the text around the cursor.

use crate::token::{Tok, capitalize, decapitalize, lower, render, tidy, tokenize};

/* ------------------------------------------------------------- dictionary */

/// A personal dictionary entry. With `heard_as`, a literal replacement; without,
/// a spelling to enforce (case) and a hint for the recognizer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DictEntry {
    pub term: String,
    pub heard_as: Option<String>,
}

fn phrase_tokens(s: &str) -> Vec<String> {
    tokenize(s)
        .iter()
        .filter_map(|t| t.word().map(lower))
        .collect()
}

/// Replaces whole-word, case-insensitive matches, longest phrase first.
/// Possessives keep their suffix ("ashley's" with term "Ashlee" gives "Ashlee's").
pub fn apply_dictionary(toks: Vec<Tok>, entries: &[DictEntry]) -> (Vec<Tok>, bool) {
    let mut rules: Vec<(Vec<String>, Vec<Tok>)> = entries
        .iter()
        .map(|e| {
            let from = phrase_tokens(e.heard_as.as_deref().unwrap_or(&e.term));
            (from, tokenize(&e.term))
        })
        .filter(|(from, _)| !from.is_empty())
        .collect();
    rules.sort_by_key(|a| std::cmp::Reverse(a.0.len()));
    let mut out: Vec<Tok> = Vec::with_capacity(toks.len());
    let mut changed = false;
    let mut i = 0;
    'outer: while i < toks.len() {
        for (from, to) in &rules {
            let n = from.len();
            if i + n > toks.len() {
                continue;
            }
            let mut possessive = None;
            let hit = (0..n).all(|k| match toks[i + k].word() {
                Some(w) => {
                    let lw = lower(w);
                    if lw == from[k] {
                        true
                    } else if k == n - 1 {
                        for suffix in ["'s", "\u{2019}s"] {
                            if lw.strip_suffix(suffix) == Some(from[k].as_str()) {
                                possessive = Some(suffix);
                                return true;
                            }
                        }
                        false
                    } else {
                        false
                    }
                }
                None => false,
            });
            if hit {
                let mut replacement = to.clone();
                if let (Some(suffix), Some(Tok::Word(last))) = (possessive, replacement.last_mut())
                {
                    last.push_str(suffix);
                }
                if replacement != toks[i..i + n] {
                    changed = true;
                }
                out.extend(replacement);
                i += n;
                continue 'outer;
            }
        }
        out.push(toks[i].clone());
        i += 1;
    }
    (out, changed)
}

/* --------------------------------------------------------------- snippets */

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snippet {
    pub trigger: String,
    pub expansion: String,
}

/// Expands trigger phrases (case-insensitive, whole words, longest first).
/// Expansions are inserted verbatim, including their line breaks.
pub fn apply_snippets(text: &str, snippets: &[Snippet]) -> (String, bool) {
    let mut sorted: Vec<&Snippet> = snippets
        .iter()
        .filter(|s| !s.trigger.trim().is_empty())
        .collect();
    sorted.sort_by_key(|a| std::cmp::Reverse(a.trigger.len()));
    let mut result = text.to_string();
    let mut changed = false;
    for s in sorted {
        let needle = lower(s.trigger.trim());
        let mut search_from = 0;
        loop {
            let hay = lower(&result);
            let Some(pos) = hay[search_from..].find(&needle).map(|p| p + search_from) else {
                break;
            };
            let before_ok = pos == 0
                || !hay[..pos]
                    .chars()
                    .next_back()
                    .is_some_and(char::is_alphanumeric);
            let end = pos + needle.len();
            let after_ok =
                end >= hay.len() || !hay[end..].chars().next().is_some_and(char::is_alphanumeric);
            if before_ok && after_ok {
                // Swallow punctuation the recognizer put right after the trigger.
                let mut cut = end;
                if result[cut..].starts_with(['.', ',']) && result.len() - cut <= 1 {
                    cut += 1;
                }
                result.replace_range(pos..cut, &s.expansion);
                search_from = pos + s.expansion.len();
                changed = true;
            } else {
                search_from = end;
            }
            if search_from >= result.len() {
                break;
            }
        }
    }
    (result, changed)
}

/* ----------------------------------------------------- names from context */

/// A rough phonetic key for English names: "Ashley", "Ashlee", "Ashleigh",
/// "Ashlie" share a key; so do "Katherine" and "Catherine", "Sara" and "Sarah".
pub fn name_key(word: &str) -> String {
    let w: String = lower(word).chars().filter(|c| c.is_alphabetic()).collect();
    let mut s = w
        .replace("ph", "f")
        .replace("ck", "k")
        .replace("gh", "")
        .replace("th", "t")
        .replace("ce", "se")
        .replace("ci", "si")
        .replace("cy", "sy")
        .replace(['c', 'q'], "k")
        .replace('z', "s")
        .replace("dg", "j");
    for ending in ["eigh", "ey", "ee", "ie", "ea", "ei", "y", "i"] {
        if let Some(stem) = s.strip_suffix(ending)
            && stem.len() >= 2
        {
            s = format!("{stem}i");
            break;
        }
    }
    if s.len() > 3 {
        if let Some(stem) = s.strip_suffix('h') {
            s = stem.to_string();
        }
        if let Some(stem) = s.strip_suffix('e') {
            s = stem.to_string();
        }
    }
    // Collapse vowels after the first letter into one marker, and doubled letters.
    let mut out = String::new();
    for (k, ch) in s.chars().enumerate() {
        let c = if k > 0 && "aeiouy".contains(ch) {
            '*'
        } else {
            ch
        };
        if !out.ends_with(c) {
            out.push(c);
        }
    }
    out
}

pub(crate) fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut cur = vec![i; b.len() + 1];
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
        }
        prev = cur;
    }
    prev[b.len()]
}

/// Respells capitalized words to match a name seen in context (an email
/// recipient, a chat participant, a name in the surrounding text) when the two
/// sound alike. "Ashley" becomes "Ashlee" if Ashlee is in context.
pub fn apply_context_names(toks: Vec<Tok>, names: &[String]) -> (Vec<Tok>, bool) {
    let known: Vec<(String, String, String)> = names
        .iter()
        .filter(|n| {
            n.chars().count() >= 3
                && n.chars().next().is_some_and(char::is_uppercase)
                && !n.contains(' ')
        })
        .map(|n| (n.clone(), name_key(n), lower(n)))
        .collect();
    if known.is_empty() {
        return (toks, false);
    }
    let mut changed = false;
    let out = toks
        .into_iter()
        .map(|t| match t {
            Tok::Word(ref w) if w.chars().next().is_some_and(char::is_alphabetic) => {
                let (core, suffix) = match w.strip_suffix("'s") {
                    Some(c) => (c.to_string(), "'s"),
                    None => (w.clone(), ""),
                };
                let lw = lower(&core);
                if known.iter().any(|(_, _, l)| *l == lw) {
                    // Already a known spelling; fix casing only.
                    if let Some((n, _, _)) = known.iter().find(|(_, _, l)| *l == lw)
                        && *n != core
                    {
                        changed = true;
                        return Tok::Word(format!("{n}{suffix}"));
                    }
                    return t;
                }
                let key = name_key(&core);
                let capitalized = core.chars().next().is_some_and(char::is_uppercase);
                let best = known
                    .iter()
                    .filter(|(_, k, _)| *k == key || (k.len() >= 5 && edit_distance(k, &key) <= 1))
                    .min_by_key(|(n, _, _)| edit_distance(&lower(n), &lw));
                match best {
                    Some((n, _, _)) if capitalized && edit_distance(&lower(n), &lw) <= 3 => {
                        changed = true;
                        Tok::Word(format!("{n}{suffix}"))
                    }
                    _ => t,
                }
            }
            other => other,
        })
        .collect();
    (out, changed)
}

/* ----------------------------------------------------- casing, punctuation */

const AUXILIARIES: &[&str] = &[
    "can",
    "could",
    "would",
    "will",
    "should",
    "shall",
    "is",
    "are",
    "am",
    "was",
    "were",
    "do",
    "does",
    "did",
    "have",
    "has",
    "had",
    "may",
    "might",
    "isn't",
    "aren't",
    "don't",
    "doesn't",
    "didn't",
    "won't",
    "wouldn't",
    "can't",
    "couldn't",
    "shouldn't",
];
const WH: &[&str] = &["who", "what", "when", "where", "why", "how", "which"];
const SUBJECTS: &[&str] = &[
    "i", "we", "you", "it", "they", "he", "she", "this", "that", "there", "these", "those", "the",
    "a", "an", "my", "your", "our", "their", "his", "her", "anyone", "someone", "everyone",
];

/// A sentence reads as a question when it starts with an auxiliary followed by
/// a subject ("can we", "is it", "do you"), or with a question word followed by
/// an auxiliary ("what is", "how do"). "How we work matters" is not a question.
fn is_question(first: &str, second: Option<&str>) -> bool {
    let second = second.unwrap_or_default();
    (AUXILIARIES.contains(&first) && SUBJECTS.contains(&second))
        || (WH.contains(&first)
            && (AUXILIARIES.contains(&second) || second.is_empty() || second.ends_with("'s")))
}

/// Sentence casing, "i" to "I", and end punctuation. Sentences without an end
/// mark get one; a recognizer's period after a clear question becomes "?".
pub fn finish_sentences(toks: Vec<Tok>) -> Vec<Tok> {
    // A web address, email, or file name on its own is not a sentence ("youtube.com").
    if let [Tok::Word(w)] = toks.as_slice()
        && (w.contains('@') || w.trim_end_matches('.').contains('.'))
    {
        return toks;
    }
    let mut out: Vec<Tok> = Vec::with_capacity(toks.len() + 4);
    let mut at_start = true;
    let mut first_two: Vec<String> = Vec::new();
    let mut words_in_sentence = 0;
    let question_now = |first_two: &[String]| {
        first_two
            .first()
            .is_some_and(|f| is_question(f, first_two.get(1).map(String::as_str)))
    };
    let close = |out: &mut Vec<Tok>, question: bool, words: usize| {
        if words == 0 {
            return;
        }
        let line: Vec<&Tok> = out
            .iter()
            .rev()
            .take_while(|t| !matches!(t, Tok::Newline(_)))
            .collect();
        let first = line.last().and_then(|t| t.word());
        let second = line.len().checked_sub(2).and_then(|i| line.get(i)).copied();
        let numbered =
            |w: &str| !w.is_empty() && w.trim_end_matches('.').chars().all(|c| c.is_ascii_digit());
        let is_list_item = first.is_some_and(|w| {
            w == "-"
                || (w.ends_with('.') && numbered(w))
                || (numbered(w) && matches!(second, Some(Tok::Punct('.'))))
        });
        // A line that ends in a comma before a break is a salutation ("Dear team,").
        if is_list_item || matches!(out.last(), Some(Tok::Punct('.' | '!' | '?' | ':' | ','))) {
            return;
        }
        while matches!(out.last(), Some(Tok::Punct(_))) {
            out.pop();
        }
        out.push(Tok::Punct(if question { '?' } else { '.' }));
    };
    for t in toks {
        match t {
            Tok::Word(w) => {
                let mut w = if lower(&w) == "i" {
                    "I".to_string()
                } else if let Some(rest) = w.strip_prefix("i'") {
                    format!("I'{rest}")
                } else {
                    w
                };
                if first_two.len() < 2 {
                    first_two.push(lower(&w));
                }
                if at_start {
                    w = capitalize(&w);
                    at_start = false;
                }
                words_in_sentence += 1;
                out.push(Tok::Word(w));
            }
            Tok::Punct(c) => {
                let c = if c == '.' && words_in_sentence > 1 && question_now(&first_two) {
                    '?'
                } else {
                    c
                };
                out.push(Tok::Punct(c));
                if matches!(c, '.' | '!' | '?') {
                    at_start = true;
                    words_in_sentence = 0;
                    first_two.clear();
                }
            }
            Tok::Newline(n) => {
                if out.last().is_some_and(|t| !matches!(t, Tok::Punct(','))) {
                    close(&mut out, question_now(&first_two), words_in_sentence);
                }
                out.push(Tok::Newline(n));
                at_start = true;
                words_in_sentence = 0;
                first_two.clear();
            }
        }
    }
    close(&mut out, question_now(&first_two), words_in_sentence);
    tidy(out)
}

/* ----------------------------------------------------------------- styles */

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Formal,
    Casual,
    VeryCasual,
    Excited,
}

impl Tone {
    pub fn parse(s: &str) -> Option<Tone> {
        match s {
            "formal" => Some(Tone::Formal),
            "casual" => Some(Tone::Casual),
            "very-casual" => Some(Tone::VeryCasual),
            "excited" => Some(Tone::Excited),
            _ => None,
        }
    }
}

/// Styles change capitalization and punctuation only, never wording.
/// Formal keeps everything. Casual drops the final period of short messages.
/// Very casual also lowercases sentence starts (names and "I" stay).
/// Excited ends the last sentence with an exclamation mark.
pub fn apply_tone(text: &str, tone: Tone, names: &[String]) -> String {
    let sentences = text.matches(['.', '!', '?']).count().max(1);
    let mut t = text.to_string();
    match tone {
        Tone::Formal => {}
        Tone::Casual => {
            // A one-line message loses its period, the way people text; longer text,
            // a list included, keeps every period.
            if sentences <= 1 && !t.contains('\n') && t.ends_with('.') && !t.ends_with("..") {
                t.pop();
            }
        }
        Tone::VeryCasual => {
            if t.ends_with('.') && !t.ends_with("..") {
                t.pop();
            }
            let toks = tokenize(&t);
            let mut out = Vec::with_capacity(toks.len());
            let mut start = true;
            for tok in toks {
                match tok {
                    Tok::Word(w) => {
                        let keep = w == "I"
                            || w.starts_with("I'")
                            || names.iter().any(|n| n == &w)
                            || w.chars().filter(|c| c.is_uppercase()).count() > 1;
                        out.push(Tok::Word(if start && !keep { decapitalize(&w) } else { w }));
                        start = false;
                    }
                    Tok::Punct(c) => {
                        start = matches!(c, '.' | '!' | '?');
                        out.push(Tok::Punct(c));
                    }
                    Tok::Newline(n) => {
                        start = true;
                        out.push(Tok::Newline(n));
                    }
                }
            }
            t = render(&out);
        }
        Tone::Excited => {
            if t.ends_with('.') && !t.ends_with("..") {
                t.pop();
                t.push('!');
            }
        }
    }
    t
}

/* ------------------------------------------------------ fitting the cursor */

/// Matches casing and spacing to the text around the insertion point, the way a
/// person would continue typing: mid-sentence insertions start lowercase and
/// lose their final period when more text follows; spaces are added only where
/// a word would otherwise touch the neighbouring text.
pub fn fit_to_cursor(text: &str, before: &str, after: &str, keep_case: &[String]) -> String {
    if text.is_empty() {
        return String::new();
    }
    let mut t = text.to_string();
    let prev = before.trim_end_matches([' ', '\t']).chars().next_back();
    let mid_sentence =
        matches!(prev, Some(c) if c.is_alphanumeric() || c == ',' || c == ';' || c == '(');
    if mid_sentence {
        let first: String = t
            .split_whitespace()
            .next()
            .unwrap_or_default()
            .trim_matches(|c: char| !c.is_alphanumeric())
            .to_string();
        let protected = first == "I"
            || first.starts_with("I'")
            || keep_case.iter().any(|k| k == &first)
            || first.chars().filter(|c| c.is_uppercase()).count() > 1;
        if !protected {
            t = decapitalize(&t);
        }
        let next = after.chars().find(|c| !c.is_whitespace());
        if next.is_some_and(|c| c.is_lowercase() || c.is_ascii_digit())
            && t.ends_with('.')
            && !t.contains('\n')
        {
            t.pop();
        }
    }
    if before.chars().next_back().is_some_and(|c| {
        !c.is_whitespace() && !matches!(c, '(' | '[' | '{' | '"' | '\'' | '/' | '@' | '#')
    }) {
        t.insert(0, ' ');
    }
    if after.chars().next().is_some_and(|c| c.is_alphanumeric()) {
        t.push(' ');
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::token::render;

    fn dict(term: &str, heard: Option<&str>) -> DictEntry {
        DictEntry {
            term: term.into(),
            heard_as: heard.map(Into::into),
        }
    }

    #[test]
    fn dictionary_replaces_whole_words_longest_first() {
        let entries = vec![
            dict("kubectl", Some("cube cuddle")),
            dict("FlowShip", None),
            dict("Q4", Some("q four")),
        ];
        let (t, c) = apply_dictionary(
            tokenize("run cube cuddle get pods for flowship in q four"),
            &entries,
        );
        assert!(c);
        assert_eq!(render(&t), "run kubectl get pods for FlowShip in Q4");
        let (t, _) = apply_dictionary(tokenize("flowship's roadmap"), &entries);
        assert_eq!(render(&t), "FlowShip's roadmap");
        let (_, c) = apply_dictionary(tokenize("cube"), &entries);
        assert!(!c);
    }

    #[test]
    fn snippets_expand_on_word_boundaries() {
        let s = vec![Snippet {
            trigger: "my calendar link".into(),
            expansion: "https://cal.example.com/me".into(),
        }];
        let (t, c) = apply_snippets("Here is my calendar link.", &s);
        assert!(c);
        assert_eq!(t, "Here is https://cal.example.com/me");
        let (t, c) = apply_snippets("my calendar linkage", &s);
        assert!(!c);
        assert_eq!(t, "my calendar linkage");
    }

    #[test]
    fn names_follow_context_spelling() {
        let names = vec!["Ashlee".to_string(), "Katherine".to_string()];
        let (t, c) = apply_context_names(tokenize("Hey Ashley, can Catherine join?"), &names);
        assert!(c);
        assert_eq!(render(&t), "Hey Ashlee, can Katherine join?");
        let (t, c) = apply_context_names(tokenize("the ashes settled"), &names);
        assert!(!c);
        assert_eq!(render(&t), "the ashes settled");
        assert_eq!(name_key("Ashley"), name_key("Ashleigh"));
        assert_eq!(name_key("Sara"), name_key("Sarah"));
    }

    #[test]
    fn sentences_get_case_and_end_marks() {
        let t = finish_sentences(tokenize("can we move the sync to four. i think it works"));
        assert_eq!(
            render(&t),
            "Can we move the sync to four? I think it works."
        );
        let t = finish_sentences(tokenize("three things:\n1. The budget\n2. The timeline"));
        assert_eq!(render(&t), "Three things:\n1. The budget\n2. The timeline");
    }

    #[test]
    fn tones_touch_only_case_and_punctuation() {
        assert_eq!(
            apply_tone("See you at 4.", Tone::Formal, &[]),
            "See you at 4."
        );
        assert_eq!(
            apply_tone("See you at 4.", Tone::Casual, &[]),
            "See you at 4"
        );
        assert_eq!(
            apply_tone(
                "Sounds good. See you Ashlee.",
                Tone::VeryCasual,
                &["Ashlee".into()]
            ),
            "sounds good. see you Ashlee"
        );
        assert_eq!(
            apply_tone("We shipped it.", Tone::Excited, &[]),
            "We shipped it!"
        );
    }

    #[test]
    fn cursor_fit_matches_neighbours() {
        assert_eq!(fit_to_cursor("Sounds good.", "", "", &[]), "Sounds good.");
        assert_eq!(
            fit_to_cursor("Sounds good.", "Hi Sam,", "", &[]),
            " sounds good."
        );
        assert_eq!(
            fit_to_cursor("The budget.", "we should review", "before Friday", &[]),
            " the budget "
        );
        assert_eq!(fit_to_cursor("I agree.", "ok so", "", &[]), " I agree.");
        assert_eq!(
            fit_to_cursor("Next point.", "Done. ", "", &[]),
            "Next point."
        );
    }
}
