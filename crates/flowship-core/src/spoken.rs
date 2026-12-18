//! Words for listening (D70). Agent replies are shown on screen and spoken;
//! what is spoken is rewritten so it sounds right: no markdown, no code read
//! out symbol by symbol, and web addresses reduced to their site name.
//! Mirrors `forSpeech` in apps/desktop/src/lib/voices.ts, except that
//! punctuation right after an address (the period ending a sentence) is kept.

mod math;
mod numbers;
mod say;
mod tables;
mod tone;

pub use say::{Said, Span, say, say_for_model, say_in_tone};
pub use tone::{Tone, key_term, tone_of};

/// Rewrites text the way it should be shown while it is heard: no markdown,
/// no code, short addresses. `say` then turns it into the words a voice says.
pub fn for_speech(text: &str) -> String {
    let text = drop_fenced_code(text);
    let text = unwrap_inline_code(&text);
    let text = unwrap_links(&text);
    let text = shorten_urls(&text);
    let lines: Vec<String> = text.lines().map(plain_line).filter(|l| !l.is_empty()).collect();
    lines.join(" ").split_whitespace().collect::<Vec<_>>().join(" ")
}

/// One line without its markdown marks. A heading or a list item ends with a
/// period, so the voice does not run it into the next line.
fn plain_line(line: &str) -> String {
    let line = line.trim().trim_start_matches(['>', ' ']);
    // A rule, or the line under a table's head.
    if line.len() >= 3 && line.chars().all(|c| matches!(c, '-' | '*' | '_' | '=' | '|' | ':' | ' ')) {
        return String::new();
    }
    let heading = line.trim_start_matches('#');
    let is_heading = heading.len() < line.len() && heading.starts_with(' ');
    let item = ["- [ ] ", "- [x] ", "- ", "* ", "+ ", "\u{2022} "].iter().find_map(|mark| line.strip_prefix(mark));
    let numbered = line.split_once(['.', ')']).is_some_and(|(n, rest)| !n.is_empty() && n.len() <= 2 && n.bytes().all(|b| b.is_ascii_digit()) && rest.starts_with(' '));
    let body = if is_heading { heading } else { item.unwrap_or(line) };
    // A table's row is its cells, one after the other.
    let cells = if body.starts_with('|') { body.trim_matches('|').split('|').map(str::trim).filter(|c| !c.is_empty()).collect::<Vec<_>>().join(", ") } else { body.to_string() };
    let mut out = unmark(cells.trim());
    if (is_heading || item.is_some() || numbered || body.starts_with('|')) && out.ends_with(|c: char| c.is_alphanumeric() || matches!(c, ')' | '%' | '"' | '\'')) {
        out.push('.');
    }
    out
}

/// Takes off the marks for emphasis (`*`, `_`, `~~`) and keeps those that mean
/// something: "2 * 3", "snake_case", "C#".
fn unmark(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mark = |c: char| matches!(c, '*' | '_');
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let end = (i..chars.len()).find(|j| chars[*j] != c).unwrap_or(chars.len());
        let before = i.checked_sub(1).map(|p| chars[p]);
        let after = chars.get(end).copied();
        let space = |c: Option<char>| c.is_none_or(char::is_whitespace);
        let inside = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
        let lone = space(before) && space(after);
        let drop = match c {
            '*' => end - i >= 2 || !(lone || (inside(before) && inside(after))),
            '_' => !lone && !(inside(before) && inside(after)),
            '~' => end - i == 2,
            _ => false,
        };
        if mark(c) || c == '~' {
            if !drop {
                out.extend(&chars[i..end]);
            }
            i = end;
        } else {
            out.push(c);
            i += 1;
        }
    }
    out
}

/// [text](address) becomes text, and a picture goes.
fn unwrap_links(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('[') {
        let after = &rest[open + 1..];
        let found = after.find("](").and_then(|mid| after[mid + 2..].find(')').map(|end| (mid, mid + 2 + end))).filter(|(mid, _)| !after[..*mid].contains(['[', '\n']));
        match found {
            Some((mid, end)) => {
                let picture = rest[..open].ends_with('!');
                out.push_str(rest[..open].strip_suffix('!').filter(|_| picture).unwrap_or(&rest[..open]));
                if !picture {
                    out.push_str(&after[..mid]);
                }
                rest = &after[end + 1..];
            }
            None => {
                out.push_str(&rest[..=open]);
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// ```fenced``` blocks become a space; code is never read aloud.
fn drop_fenced_code(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find("```") {
        let after = &rest[open + 3..];
        match after.find("```") {
            Some(close) => {
                out.push_str(&rest[..open]);
                out.push(' ');
                rest = &after[close + 3..];
            }
            // An unclosed fence is left as it is, like the regular expression in voices.ts.
            None => break,
        }
    }
    out.push_str(rest);
    out
}

/// `name` becomes name.
fn unwrap_inline_code(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('`') {
        let after = &rest[open + 1..];
        match after.find('`') {
            Some(close) if close > 0 => {
                out.push_str(&rest[..open]);
                out.push_str(&after[..close]);
                rest = &after[close + 1..];
            }
            _ => {
                out.push_str(&rest[..=open]);
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// https://www.example.com/a/b?c becomes example.com.
fn shorten_urls(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    loop {
        let found = ["https://", "http://"].iter().filter_map(|p| rest.find(p).map(|i| (i, p.len()))).min();
        let Some((at, scheme)) = found else { break };
        out.push_str(&rest[..at]);
        let after = &rest[at + scheme..];
        let end = after.find(char::is_whitespace).unwrap_or(after.len());
        let mut address = &after[..end];
        // Sentence punctuation after an address belongs to the sentence.
        let trimmed = address.trim_end_matches(['.', ',', ';', ':', '!', '?', ')']);
        let tail = &address[trimmed.len()..];
        address = trimmed;
        let host = address.split('/').next().unwrap_or("");
        let host = host.strip_prefix("www.").unwrap_or(host);
        if host.is_empty() {
            out.push_str(&rest[at..at + scheme]);
        } else {
            out.push_str(host);
        }
        out.push_str(tail);
        rest = &after[end..];
    }
    out.push_str(rest);
    out
}

/// About one breath: the sentences that fit in `max_chars`, or the first
/// words of a long sentence ending with a period. Never cuts a word.
pub fn one_breath(text: &str, max_chars: usize) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.chars().count() <= max_chars {
        return text;
    }
    let cut: String = text.chars().take(max_chars).collect();
    // The last sentence end that fits.
    let sentence_end = cut.char_indices().filter(|(i, c)| matches!(c, '.' | '!' | '?') && cut[i + c.len_utf8()..].starts_with(' ')).map(|(i, c)| i + c.len_utf8()).next_back();
    if let Some(end) = sentence_end {
        return cut[..end].to_string();
    }
    // The cut may already end on a whole word.
    let whole = text.chars().nth(max_chars) == Some(' ');
    let words = match cut.rfind(' ') {
        Some(space) if !whole => &cut[..space],
        _ => cut.as_str(),
    };
    let words = words.trim_end_matches([',', ';', ':', ' ']);
    format!("{words}.")
}

/// Splits a reply into whole sentences while it is still being written, so
/// Flow starts speaking at the first one instead of after the whole reply
/// (Agent speed). Each sentence comes out once, in order, up to about
/// `budget` characters in all (one breath); the first always comes, cut to
/// the budget when it is longer. Code is never read aloud, so a paragraph
/// with a fenced block ends the stream.
///
/// The very first sentence does not have to be whole: when it runs long, the
/// part up to a comma comes out as soon as it is written, and the rest follows.
#[derive(Clone, Debug)]
pub struct Sentences {
    budget: usize,
    used: usize,
    /// Bytes of the paragraph being written already handed out (from its first non-space character).
    done: usize,
    /// The first part of a sentence came out, and its rest is owed even past the budget.
    midway: bool,
    spent: bool,
}

/// A first sentence is started before it is whole once its first part is this long (in characters)
/// and this much of the rest is there, so both halves are worth saying.
const FIRST_PART: usize = 32;
const REST_STARTED: usize = 14;

impl Sentences {
    pub fn new(budget: usize) -> Sentences {
        Sentences { budget, used: 0, done: 0, midway: false, spent: false }
    }

    /// The paragraph being written, so far: the sentences in it that are now whole.
    pub fn partial(&mut self, paragraph: &str) -> Vec<String> {
        self.take(paragraph, false)
    }

    /// The paragraph is whole: the rest of it. The next text starts a new paragraph.
    pub fn whole(&mut self, paragraph: &str) -> Vec<String> {
        let out = self.take(paragraph, true);
        self.done = 0;
        out
    }

    /// The budget is used up (or code came): nothing more comes out.
    pub fn spent(&self) -> bool {
        self.spent
    }

    fn take(&mut self, paragraph: &str, all: bool) -> Vec<String> {
        let mut out = Vec::new();
        let p = paragraph.trim_start();
        if self.spent || self.done > p.len() || !p.is_char_boundary(self.done) {
            return out;
        }
        let rest = &p[self.done..];
        if rest.contains("```") {
            self.spent = true;
            return out;
        }
        let mut from = 0;
        while let Some(end) = sentence_end(&rest[from..]).map(|e| from + e) {
            from = end;
            let piece = rest[self.done_in(rest, p)..end].trim();
            // "1." or "-" alone is not a sentence: it goes with what follows.
            if piece.chars().filter(|c| c.is_alphabetic()).count() < 2 {
                continue;
            }
            self.give(piece, &mut out);
            self.done = p.len() - rest.len() + end;
        }
        if !all && self.used == 0 && !self.spent {
            let owed = &rest[self.done_in(rest, p)..];
            if let Some(end) = first_part(owed) {
                self.give(owed[..end].trim(), &mut out);
                self.midway = true;
                self.done += end;
            }
        }
        if all {
            let piece = rest[self.done_in(rest, p)..].trim();
            if !piece.is_empty() {
                self.give(piece, &mut out);
            }
            self.done = p.len();
        }
        out
    }

    /// Where the part of `rest` not yet handed out starts.
    fn done_in(&self, rest: &str, p: &str) -> usize {
        self.done - (p.len() - rest.len())
    }

    fn give(&mut self, piece: &str, out: &mut Vec<String>) {
        if self.spent {
            return;
        }
        let n = piece.chars().count();
        let midway = std::mem::take(&mut self.midway);
        if midway && self.used + n > self.budget {
            // Never stop in the middle of a sentence that was started.
            out.push(one_breath(piece, (self.budget - self.used.min(self.budget)).max(60)));
            self.spent = true;
        } else if self.used == 0 && n > self.budget {
            out.push(one_breath(piece, self.budget));
            self.spent = true;
        } else if self.used + n > self.budget {
            self.spent = true;
        } else {
            out.push(piece.to_string());
            self.used += n + 1;
        }
    }
}

/// Where the first part of a long sentence ends: after a comma, semicolon or colon with enough on both sides.
fn first_part(text: &str) -> Option<usize> {
    let total = text.chars().count();
    let mut count = 0;
    for (i, c) in text.char_indices() {
        count += 1;
        let end = i + c.len_utf8();
        if count >= FIRST_PART && matches!(c, ',' | ';' | ':') && text[end..].starts_with(' ') {
            return (total - count >= REST_STARTED).then_some(end);
        }
    }
    None
}

/// The sentences of a whole reply, each with where it starts (in UTF-16 units of `text`). A piece with
/// no word in it ("1.") goes with the one after.
pub fn sentences(text: &str) -> Vec<(usize, &str)> {
    let mut out: Vec<(usize, &str)> = Vec::new();
    let mut from = 0;
    let mut at = 0;
    while from < text.len() {
        let end = sentence_end(&text[at..]).map_or(text.len(), |e| at + e);
        let piece = &text[from..end];
        at = end;
        if end < text.len() && piece.chars().filter(|c| c.is_alphanumeric()).count() < 2 && !piece.trim().is_empty() {
            continue;
        }
        let lead = piece.len() - piece.trim_start().len();
        if !piece.trim().is_empty() {
            out.push((text[..from + lead].encode_utf16().count(), piece.trim()));
        }
        from = end;
    }
    out
}

/// The byte just after the first sentence end in `text`: ".", "!" or "?" (and any closing quote,
/// bracket or emphasis mark) followed by a space, or the end of a line.
fn sentence_end(text: &str) -> Option<usize> {
    let mut chars = text.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if c == '\n' {
            return Some(i + 1);
        }
        if !matches!(c, '.' | '!' | '?') {
            continue;
        }
        let mut end = i + c.len_utf8();
        while let Some(&(j, d)) = chars.peek() {
            if matches!(d, '"' | '\'' | ')' | ']' | '*' | '_' | '\u{201d}' | '\u{2019}') {
                end = j + d.len_utf8();
                chars.next();
            } else {
                break;
            }
        }
        if chars.peek().is_some_and(|&(_, d)| d.is_whitespace()) && !(c == '.' && say::goes_on(&text[..end], text[end..].trim_start())) {
            return Some(end);
        }
    }
    None
}

/// "Open the store page" becomes "open the store page", for use mid-sentence.
/// Words in capitals (an acronym, "I") keep their capital.
pub fn lower_first(text: &str) -> String {
    let first_word = text.split_whitespace().next().unwrap_or("");
    let acronym = first_word.chars().filter(|c| c.is_alphabetic()).count() > 1 && first_word.chars().filter(|c| c.is_alphabetic()).all(char::is_uppercase);
    if acronym || first_word == "I" || first_word.starts_with("I'") {
        return text.to_string();
    }
    let mut chars = text.chars();
    match chars.next() {
        Some(c) => c.to_lowercase().chain(chars).collect(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_and_code_are_not_read_aloud() {
        assert_eq!(for_speech("**Done.** I renamed `fetchProfile` in _two_ files."), "Done. I renamed fetchProfile in two files.");
        assert_eq!(for_speech("Here it is:\n```rust\nfn main() {}\n```\nAll set."), "Here it is: All set.");
        assert_eq!(for_speech("# Plan\n> one\n> two"), "Plan. one two");
        assert_eq!(for_speech("Steps:\n- Open it\n- Save it!\n1. Go"), "Steps: Open it. Save it! 1. Go.");
        assert_eq!(for_speech("Use snake_case, 2 * 3 and C# in [the docs](https://a.com/x)."), "Use snake_case, 2 * 3 and C# in the docs.");
        assert_eq!(for_speech("| Name | Size |\n|---|---|\n| Safari | 5 MB |"), "Name, Size. Safari, 5 MB.");
        assert_eq!(for_speech("a `` b"), "a `` b");
        assert_eq!(for_speech("unclosed ```code"), "unclosed ```code");
        assert_eq!(for_speech("  lots \n\n of   space "), "lots of space");
    }

    #[test]
    fn addresses_become_site_names() {
        assert_eq!(for_speech("Opened https://apps.apple.com/app/id6745342698."), "Opened apps.apple.com.");
        assert_eq!(for_speech("See https://www.example.com/a?b=c and http://localhost:3000/x"), "See example.com and localhost:3000");
        assert_eq!(for_speech("(https://github.com/nealrau/flowship)"), "(github.com)");
        assert_eq!(for_speech("just https://"), "just https://");
    }

    #[test]
    fn one_breath_keeps_whole_sentences_and_words() {
        assert_eq!(one_breath("Short and sweet.", 80), "Short and sweet.");
        assert_eq!(one_breath("First sentence here. Second sentence is longer than the limit allows.", 40), "First sentence here.");
        assert_eq!(one_breath("one two three four five six seven", 18), "one two three four.");
        assert_eq!(one_breath("A list, with commas, and more words after it", 21), "A list, with commas.");
        assert!(one_breath(&"word ".repeat(100), 120).chars().count() <= 121);
    }

    #[test]
    fn sentences_come_out_as_they_are_written_once_each() {
        let mut s = Sentences::new(300);
        assert!(s.partial("The capital").is_empty());
        assert!(s.partial("The capital of France is Paris.").is_empty(), "not whole until the next word starts");
        assert_eq!(s.partial("The capital of France is Paris. It has"), vec!["The capital of France is Paris."]);
        assert!(s.partial("The capital of France is Paris. It has about two").is_empty());
        assert_eq!(s.whole("The capital of France is Paris. It has about two million people."), vec!["It has about two million people."]);
        // A new paragraph, which the model's side sends with a line break before it.
        assert_eq!(s.partial("**Fun fact:** it was Lutetia! Then"), vec!["**Fun fact:** it was Lutetia!"]);
        assert_eq!(s.whole("\n**Fun fact:** it was Lutetia! Then the name changed."), vec!["Then the name changed."]);
    }

    #[test]
    fn a_list_number_goes_with_its_words_and_lines_end_sentences() {
        let mut s = Sentences::new(300);
        assert_eq!(s.partial("1. Open Safari\n2. Search"), vec!["1. Open Safari"]);
        assert_eq!(s.whole("1. Open Safari\n2. Search for flights"), vec!["2. Search for flights"]);
        let mut q = Sentences::new(300);
        assert_eq!(q.partial("He said \"stop.\" Then left"), vec!["He said \"stop.\""]);
        assert!(q.partial("He said \"stop.\" Then left at 3.5 km").is_empty(), "a decimal point is not an end");
    }

    #[test]
    fn a_long_first_sentence_starts_at_a_comma() {
        let mut s = Sentences::new(300);
        let start = "The longest side of a right triangle,";
        assert!(s.partial(&format!("{start} the one")).is_empty(), "too little of the rest is there");
        assert_eq!(s.partial(&format!("{start} the one across from")), vec![start]);
        // The rest is one piece, and only the first sentence is split.
        assert!(s.partial(&format!("{start} the one across from the right angle, has a name")).is_empty());
        assert_eq!(s.whole(&format!("{start} the one across from the right angle, has a name.")), vec!["the one across from the right angle, has a name."]);
        // A started sentence is never left hanging, even at the end of the budget.
        let mut tight = Sentences::new(45);
        assert_eq!(tight.partial(&format!("{start} the one across from")).len(), 1);
        assert_eq!(tight.whole(&format!("{start} the one across from the right angle.")).len(), 1);
        assert!(tight.spent());
    }

    #[test]
    fn a_reply_splits_into_sentences_with_their_places() {
        assert_eq!(sentences("All done. Dr. Lee wrote back! 1. Open it"), vec![(0, "All done."), (10, "Dr. Lee wrote back!"), (30, "1. Open it")]);
        assert_eq!(sentences("\u{1F600} Hi. Yes"), vec![(0, "\u{1F600} Hi."), (7, "Yes")]);
        assert!(sentences("  ").is_empty());
    }

    #[test]
    fn a_short_form_does_not_end_the_sentence() {
        let mut s = Sentences::new(300);
        assert!(s.partial("Dr. Smith and J. Doe met at St. Mary's, e.g. on").is_empty());
        assert_eq!(s.partial("Dr. Smith and J. Doe met at St. Mary's, e.g. on Monday. Then"), vec!["Dr. Smith and J. Doe met at St. Mary's, e.g. on Monday."]);
        let mut q = Sentences::new(300);
        assert_eq!(q.partial("It ended at 5 p.m. We left"), vec!["It ended at 5 p.m."]);
        assert!(Sentences::new(300).partial("It ended at 5 p.m. and we left").is_empty());
    }

    #[test]
    fn about_one_breath_then_quiet_and_never_code() {
        let mut s = Sentences::new(40);
        assert_eq!(s.partial("Short one. Another short one here. And"), vec!["Short one.", "Another short one here."]);
        assert!(s.whole("Short one. Another short one here. And a third that does not fit.").is_empty());
        assert!(s.spent());
        assert!(s.whole("More.").is_empty(), "spent stays spent");
        // A first sentence longer than the budget is cut to it, and nothing follows.
        let mut long = Sentences::new(20);
        assert_eq!(long.partial("This first sentence runs far past the budget. Next"), vec!["This first sentence."]);
        assert!(long.spent());
        let mut code = Sentences::new(300);
        assert!(code.whole("Run this:\n```sh\nls -la\n```").is_empty() || code.spent());
        assert!(code.spent());
    }

    #[test]
    fn lowercases_only_ordinary_first_words() {
        assert_eq!(lower_first("Open the store page"), "open the store page");
        assert_eq!(lower_first("URL check"), "URL check");
        assert_eq!(lower_first("I think"), "I think");
        assert_eq!(lower_first(""), "");
    }
}
