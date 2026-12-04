//! Tokenizer and renderer shared by every pipeline step.
//!
//! Words keep inner apostrophes, hyphens, digit punctuation, and dots with no
//! space around them ("don't", "e-mail", "3:30", "1,000", "2.5",
//! "youtube.com", "neal@veramast.com"). Sentence punctuation becomes its own
//! token so steps can reason about clauses. Newlines are explicit tokens.

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Tok {
    Word(String),
    Punct(char),
    /// 1 = line break, 2 = paragraph break.
    Newline(u8),
}

impl Tok {
    pub fn word(&self) -> Option<&str> {
        match self {
            Tok::Word(w) => Some(w),
            _ => None,
        }
    }
    pub fn is_word(&self) -> bool {
        matches!(self, Tok::Word(_))
    }
    pub fn is_sentence_end(&self) -> bool {
        matches!(self, Tok::Punct('.' | '!' | '?') | Tok::Newline(_))
    }
}

const PUNCT: &[char] = &[',', '.', '!', '?', ';', ':'];

pub fn tokenize(input: &str) -> Vec<Tok> {
    let chars: Vec<char> = input.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '\n' {
            let mut n = 0u8;
            while i < chars.len() && (chars[i] == '\n' || chars[i] == '\r') {
                if chars[i] == '\n' {
                    n = n.saturating_add(1);
                }
                i += 1;
            }
            out.push(Tok::Newline(n.min(2)));
            continue;
        }
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        if PUNCT.contains(&c) {
            // Digit punctuation inside a number stays in the word: 3:30, 1,000, 2.5
            let prev_digit = i > 0 && chars[i - 1].is_ascii_digit();
            let next_digit = i + 1 < chars.len() && chars[i + 1].is_ascii_digit();
            if !(prev_digit && next_digit && matches!(c, ':' | ',' | '.')) {
                out.push(Tok::Punct(c));
                i += 1;
                continue;
            }
        }
        let start = i;
        while i < chars.len() {
            let ch = chars[i];
            if ch.is_whitespace() || ch == '\n' {
                break;
            }
            if PUNCT.contains(&ch) {
                let prev_digit = i > start && chars[i - 1].is_ascii_digit();
                let next_digit = i + 1 < chars.len() && chars[i + 1].is_ascii_digit();
                let inner_abbrev = ch == '.'
                    && i + 1 < chars.len()
                    && chars[i + 1].is_alphabetic()
                    && i > start
                    && chars[i - 1].is_alphabetic()
                    && i - start == 1;
                // A dot between letters or digits with no space is part of the word:
                // web addresses, emails, file names, versions ("youtube.com", "a@b.io", "v1.2").
                let inner_dot = ch == '.'
                    && i > start
                    && chars[i - 1].is_alphanumeric()
                    && chars.get(i + 1).is_some_and(|c| c.is_alphanumeric());
                if !((prev_digit && next_digit && matches!(ch, ':' | ',' | '.')) || inner_abbrev || inner_dot) {
                    break;
                }
            }
            i += 1;
        }
        // "3 p.m. and the video": the dot of a.m. or p.m. before a lower case
        // word belongs to the abbreviation and does not end the sentence.
        if i > start && chars.get(i) == Some(&'.') {
            let word: String = chars[start..i].iter().collect::<String>().to_lowercase();
            let next = chars[i + 1..].iter().find(|c| !c.is_whitespace() || **c == '\n');
            if (word == "a.m" || word == "p.m") && next.is_some_and(|c| c.is_lowercase()) {
                i += 1;
            }
        }
        if i > start {
            out.push(Tok::Word(chars[start..i].iter().collect()));
        } else {
            i += 1;
        }
    }
    out
}

pub fn render(toks: &[Tok]) -> String {
    let mut s = String::new();
    for (idx, t) in toks.iter().enumerate() {
        match t {
            Tok::Word(w) => {
                let prev_is_newline = idx == 0 || matches!(toks[idx - 1], Tok::Newline(_));
                if !s.is_empty() && !prev_is_newline {
                    s.push(' ');
                }
                s.push_str(w);
            }
            Tok::Punct(c) => s.push(*c),
            Tok::Newline(n) => {
                while s.ends_with(' ') {
                    s.pop();
                }
                for _ in 0..*n {
                    s.push('\n');
                }
            }
        }
    }
    s.trim().to_string()
}

pub fn lower(w: &str) -> String {
    w.to_lowercase()
}

pub fn capitalize(w: &str) -> String {
    let mut c = w.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

pub fn decapitalize(w: &str) -> String {
    let mut c = w.chars();
    match c.next() {
        Some(f) => f.to_lowercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

/// Lowercased words of a token slice, for phrase matching.
pub fn words_lower(toks: &[Tok]) -> Vec<Option<String>> {
    toks.iter().map(|t| t.word().map(lower)).collect()
}

/// Index of the first token of the sentence that contains `idx`.
pub fn sentence_start(toks: &[Tok], idx: usize) -> usize {
    let mut i = idx.min(toks.len());
    while i > 0 {
        if toks[i - 1].is_sentence_end() {
            return i;
        }
        i -= 1;
    }
    0
}

/// Cleans punctuation left behind by removals: leading punctuation, doubled
/// marks, and a comma directly before a sentence end.
pub fn tidy(toks: Vec<Tok>) -> Vec<Tok> {
    let mut out: Vec<Tok> = Vec::with_capacity(toks.len());
    for t in toks {
        match (&t, out.last()) {
            (Tok::Punct(_), None) => continue,
            (Tok::Punct(_), Some(Tok::Newline(_))) => continue,
            (Tok::Punct(c), Some(Tok::Punct(p))) => {
                if *p == ',' && matches!(c, '.' | '!' | '?' | ':' | ';') {
                    out.pop();
                    out.push(t);
                } else if *p == *c || matches!(c, ',') {
                    continue;
                } else {
                    out.push(t);
                }
            }
            (Tok::Newline(n), Some(Tok::Newline(m))) => {
                let k = (*n).max(*m);
                out.pop();
                out.push(Tok::Newline(k));
            }
            _ => out.push(t),
        }
    }
    while matches!(
        out.last(),
        Some(Tok::Punct(',' | ';')) | Some(Tok::Newline(_))
    ) {
        out.pop();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn p_m_ends_a_sentence_only_before_a_capital() {
        let inside = tokenize("the meeting at 3 p.m. and the video");
        assert!(!inside.iter().any(Tok::is_sentence_end), "{inside:?}");
        assert_eq!(render(&inside), "the meeting at 3 p.m. and the video");
        let ends = tokenize("the meeting at 3 p.m. Then the video");
        assert!(ends.iter().any(Tok::is_sentence_end), "{ends:?}");
    }

    #[test]
    fn roundtrip_keeps_numbers_and_contractions() {
        let t = tokenize("Hey, it's 3:30 and 1,000 people don't care. Right?");
        assert_eq!(
            render(&t),
            "Hey, it's 3:30 and 1,000 people don't care. Right?"
        );
    }

    #[test]
    fn newlines_are_tokens() {
        let t = tokenize("one\n\ntwo\nthree");
        assert_eq!(t[1], Tok::Newline(2));
        assert_eq!(render(&t), "one\n\ntwo\nthree");
    }

    #[test]
    fn tidy_removes_orphan_punctuation() {
        let t = tidy(vec![
            Tok::Punct(','),
            Tok::Word("so".into()),
            Tok::Punct(','),
            Tok::Punct('.'),
            Tok::Punct(','),
        ]);
        assert_eq!(render(&t), "so.");
    }
}
