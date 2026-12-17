//! Checks that a model's version of a dictation still says everything the person said, and nothing they did
//! not: a polish or a shaped prompt that summarized, shortened, merged, answered or padded the text is refused,
//! and the text the rules made is used instead (scribe.rs). The checks compare content words: what is left
//! when the small words, fillers and spoken symbols ("dot", "slash") are set aside.

use crate::prompt::{self, LABELS};

/// Words that carry no content of their own, or that a cleanup may rightly drop or change.
const SMALL: &[&str] = &[
    "a",
    "an",
    "the",
    "and",
    "or",
    "but",
    "so",
    "to",
    "of",
    "in",
    "on",
    "at",
    "by",
    "for",
    "with",
    "from",
    "as",
    "is",
    "are",
    "was",
    "were",
    "be",
    "been",
    "being",
    "am",
    "it",
    "its",
    "it's",
    "this",
    "that",
    "these",
    "those",
    "there",
    "here",
    "i",
    "i'm",
    "me",
    "my",
    "we",
    "our",
    "you",
    "your",
    "he",
    "she",
    "they",
    "them",
    "their",
    "his",
    "her",
    "do",
    "does",
    "did",
    "have",
    "has",
    "had",
    "can",
    "could",
    "would",
    "will",
    "should",
    "shall",
    "may",
    "might",
    "must",
    "not",
    "no",
    "if",
    "then",
    "than",
    "just",
    "also",
    "too",
    "very",
    "really",
    "actually",
    "basically",
    "literally",
    "like",
    "um",
    "uh",
    "er",
    "ah",
    "hmm",
    "okay",
    "ok",
    "well",
    "yeah",
    "oh",
    "right",
    "kind",
    "sort",
    "mean",
    "know",
    "please",
    "let",
    "let's",
    "what",
    "which",
    "who",
    "when",
    "where",
    "how",
    "why",
    "about",
    "up",
    "out",
    "into",
    "over",
    "some",
    "any",
    "all",
    "one",
    "get",
    "got",
    "go",
    "going",
    "want",
    "need",
    "think",
    "make",
    "sure",
    "thing",
    "things",
    "stuff",
    "something",
    "now",
    "again",
    "wait",
    "sorry",
    "done",
    "you're",
    "we're",
    "they're",
    "don't",
    "doesn't",
    "isn't",
    "can't",
    "won't",
    "i'll",
    "i've",
    "i'd",
    "that's",
    "there's",
    "what's",
    "via",
    "etc",
    "maybe",
    "probably",
];
/// Spoken symbols that become punctuation ("settings dot ts" is `settings.ts`).
const SPOKEN_SYMBOLS: &[&str] = &["dot", "slash", "dash", "underscore", "comma", "period", "colon", "semicolon", "percent", "hashtag", "hyphen", "backslash", "quote", "unquote", "paren", "bracket"];
/// Number words, which a cleanup writes as digits.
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
    "million",
    "billion",
    "first",
    "second",
    "third",
    "fourth",
    "fifth",
    "half",
    "quarter",
    "point",
];

/// The words of `text`, lower case, split at anything that is not a letter, digit or apostrophe.
fn words(text: &str) -> Vec<String> {
    text.to_lowercase().replace('\u{2019}', "'").split(|c: char| !(c.is_alphanumeric() || c == '\'')).map(|w| w.trim_matches('\'').to_string()).filter(|w| !w.is_empty()).collect()
}

/// The content words of `text`.
pub fn content_words(text: &str) -> Vec<String> {
    words(text).into_iter().filter(|w| w.chars().count() > 1 && !SMALL.contains(&w.as_str()) && !SPOKEN_SYMBOLS.contains(&w.as_str())).collect()
}

/// 1 for the same word, 0 for nothing in common (edit distance over the longer length).
fn similarity(a: &str, b: &str) -> f64 {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let longest = a.len().max(b.len());
    if longest == 0 {
        return 1.0;
    }
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut previous = row[0];
        row[0] = i;
        for j in 1..=b.len() {
            let current = row[j];
            row[j] = (row[j] + 1).min(row[j - 1] + 1).min(previous + usize::from(a[i - 1] != b[j - 1]));
            previous = current;
        }
    }
    1.0 - row[b.len()] as f64 / longest as f64
}

/// True when `word` is in `among`: exactly, as a close spelling (a corrected name, a plural), as a number
/// written in digits, or as two words written as one ("youtube" "com" as "youtubecom").
fn found(word: &str, among: &[String], digits: bool) -> bool {
    if among.iter().any(|w| w == word) {
        return true;
    }
    if NUMBER_WORDS.contains(&word) && digits {
        return true;
    }
    if word.chars().count() >= 4 && among.iter().any(|w| similarity(w, word) >= 0.75 || (w.len() > word.len() && w.starts_with(word))) {
        return true;
    }
    false
}

/// How much of the person's content a model's text kept, and how much it brought in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Coverage {
    /// Content words of the source.
    pub source: usize,
    /// Of those, the ones the output lost.
    pub missing: usize,
    /// Content words of the output.
    pub output: usize,
    /// Of those, the ones the source never said.
    pub novel: usize,
}

/// The coverage of `source` by `output`, with Prompt Mode's section labels set aside.
pub fn coverage(output: &str, source: &str) -> Coverage {
    let out_words = content_words(&without_labels(output));
    let src_words = content_words(source);
    let digits = output.chars().any(|c| c.is_ascii_digit());
    let missing = src_words.iter().filter(|w| !found(w, &out_words, digits)).count();
    let all_source = words(source);
    let novel = out_words
        .iter()
        .filter(|w| {
            let numeric = w.chars().any(|c| c.is_ascii_digit());
            !numeric && !found(w, &src_words, false) && !all_source.iter().any(|s| s == *w) && !all_source.windows(2).any(|p| format!("{}{}", p[0], p[1]) == **w)
        })
        .count();
    Coverage { source: src_words.len(), missing, output: out_words.len(), novel }
}

/// A shaped prompt without its section labels ("Goal:", "Done when:") and list dashes.
pub fn without_labels(text: &str) -> String {
    text.lines()
        .map(|line| {
            let bare = line.trim_start().trim_start_matches(['#', '*', '-', ' ']).trim_start();
            let lower = bare.to_ascii_lowercase();
            match LABELS.iter().find(|l| lower.starts_with(*l) && lower[l.len()..].trim_start_matches('*').starts_with(':')) {
                Some(l) => bare[l.len()..].trim_start_matches(['*', ':']).trim().to_string(),
                None => bare.to_string(),
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Why a model's text was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// It left out things the person said (it summarized, shortened, or merged).
    Dropped,
    /// It brought in things the person did not say (it answered, or padded).
    Added,
    /// The person asked a question and the text no longer asks it.
    Answered,
    /// A long request came back without the sections of a prompt.
    Unshaped,
}

impl Refusal {
    pub fn reason(self) -> &'static str {
        match self {
            Refusal::Dropped => "it dropped words the speaker said",
            Refusal::Added => "it added words the speaker did not say",
            Refusal::Answered => "it answered the question instead of keeping it",
            Refusal::Unshaped => "it did not lay the request out as a prompt",
        }
    }
}

/// A cleanup (Medium) keeps every content word but a few a correction may drop: one, and one more for every
/// twelve. It may add very little: one word, and one more for every ten.
pub fn check_polish(output: &str, source: &str) -> Result<(), Refusal> {
    let c = coverage(output, source);
    if c.missing > 1 + c.source / 12 {
        return Err(Refusal::Dropped);
    }
    if c.novel > 1 + c.output / 10 {
        return Err(Refusal::Added);
    }
    if source.contains('?') && !output.contains('?') {
        return Err(Refusal::Answered);
    }
    Ok(())
}

/// A shaped prompt keeps every content word but one, and one more for every ten; it may add a few words of
/// its own ("Write" for "can you write", a label the layout uses), one in five at most; a question stays a
/// question; and a request of three or more sentences comes back laid out (labels or a list), as the rules would.
pub fn check_prompt(output: &str, source: &str, agent: prompt::Agent) -> Result<(), Refusal> {
    let c = coverage(output, source);
    if c.missing > 1 + c.source / 10 {
        return Err(Refusal::Dropped);
    }
    if c.novel > 2 + c.output / 5 {
        return Err(Refusal::Added);
    }
    let asked = prompt::kind_of(source, agent) == prompt::PromptKind::Question && source.contains('?');
    if asked && !output.contains('?') {
        return Err(Refusal::Answered);
    }
    let shaped_by_rules = prompt::shape(source, agent);
    let rules_laid_out = shaped_by_rules != source && shaped_by_rules.contains('\n');
    let laid_out = output.lines().any(|l| {
        let t = l.trim_start();
        t.starts_with("- ") || t.starts_with("1. ") || LABELS.iter().any(|label| t.to_ascii_lowercase().starts_with(&format!("{label}:")))
    });
    if rules_laid_out && prompt::sentences(source).len() >= 3 && !laid_out {
        return Err(Refusal::Unshaped);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prompt::Agent;

    const SAID: &str = "The settings page has a problem where the save button does nothing when you change the language. \
I think it is in the settings store, probably the update function in settings.ts; it never calls persist. \
Can you fix it so that changing the language saves right away? Also the toggle for sounds has the same issue, so fix that too. \
Do not change the layout of the page and do not touch the onboarding flow. It should work on both Mac and Windows.";

    #[test]
    fn a_faithful_cleanup_passes_and_a_summary_does_not() {
        let cleaned = "So I was thinking we could meet on Wednesday at ten. Which room are we in?";
        assert_eq!(check_polish("I was thinking we could meet on Wednesday at 10. Which room are we in?", cleaned), Ok(()));
        // The model summarized: half the content is gone.
        assert_eq!(check_polish("The settings page does not save the language. Fix it.", SAID), Err(Refusal::Dropped));
        // The model answered a question.
        assert_eq!(check_polish("Paris is the capital of France.", "What is the capital of France?"), Err(Refusal::Answered));
        assert_eq!(check_polish("Room 4B, on the second floor near the lifts.", "Which room are we in?"), Err(Refusal::Added));
    }

    #[test]
    fn spoken_forms_count_as_kept() {
        assert_eq!(check_polish("Visit youtube.com at 3 p.m.", "visit youtube dot com at three pm"), Ok(()));
        assert_eq!(check_polish("Open `settings.ts`.", "open settings dot ts"), Ok(()));
        assert_eq!(check_polish("Ship version 2.1 to Ashlee.", "ship version two point one to Ashley"), Ok(()));
    }

    #[test]
    fn a_shaped_prompt_keeps_every_detail_and_its_layout() {
        let good = "Goal:\n- Fix it so that changing the language saves right away\n- Also fix the toggle for sounds; it has the same issue\n\n\
Context: The settings page has a problem where the save button does nothing when you change the language. I think it is in the settings store, probably the update function in `settings.ts`; it never calls persist.\n\n\
Constraints:\n- Do not change the layout of the page\n- Do not touch the onboarding flow\n- It should work on both Mac and Windows";
        assert_eq!(check_prompt(good, SAID, Agent::Codex), Ok(()));
        // The rules' own layout passes its own check.
        assert_eq!(check_prompt(&prompt::shape(SAID, Agent::Codex), SAID, Agent::Codex), Ok(()));
        // Merged and shortened: the details are gone.
        let merged = "Goal: Fix the settings save for language and sounds.\n\nConstraints:\n- Keep the layout";
        assert_eq!(check_prompt(merged, SAID, Agent::Codex), Err(Refusal::Dropped));
        // Invented requirements and examples.
        let padded = format!(
            "{good}\n- Add logging for every failed save with the error code and a timestamp\n- Write unit tests covering edge cases such as empty strings, unicode names and network errors\n- Document the persistence behavior in the README for future contributors"
        );
        assert_eq!(check_prompt(&padded, SAID, Agent::Codex), Err(Refusal::Added));
        // One paragraph back for a long request: not laid out.
        let flat = SAID.replace("Can you fix", "Fix").replace('?', ".");
        assert_eq!(check_prompt(&flat, SAID, Agent::Codex), Err(Refusal::Unshaped));
        // A question for a chat assistant stays a question.
        let question = "I'm going to Lisbon in May with two kids. What should we see in three days? Keep it walkable.";
        assert!(
            check_prompt("Context: I'm going to Lisbon in May with two kids.\n\nRequirements:\n- Keep it walkable\n\nSee the Belem Tower, the Alfama and the Oceanarium.", question, Agent::Gemini)
                .is_err()
        );
        assert_eq!(check_prompt("What should we see in three days?\n\nContext: I'm going to Lisbon in May with two kids.\n\nRequirements:\n- Keep it walkable", question, Agent::ChatGpt), Ok(()));
    }
}
