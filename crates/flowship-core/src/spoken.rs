//! Words for listening (D70). Agent replies are shown on screen and spoken;
//! what is spoken is rewritten so it sounds right: no markdown, no code read
//! out symbol by symbol, and web addresses reduced to their site name.
//! Mirrors `forSpeech` in apps/desktop/src/lib/voices.ts, except that
//! punctuation right after an address (the period ending a sentence) is kept.

/// Rewrites text the way it should be heard.
pub fn for_speech(text: &str) -> String {
    let text = drop_fenced_code(text);
    let text = unwrap_inline_code(&text);
    let text = shorten_urls(&text);
    let text: String = text
        .chars()
        .filter(|c| !matches!(c, '*' | '_' | '#' | '>'))
        .collect();
    text.split_whitespace().collect::<Vec<_>>().join(" ")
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
        let found = ["https://", "http://"]
            .iter()
            .filter_map(|p| rest.find(p).map(|i| (i, p.len())))
            .min();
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
    let sentence_end = cut
        .char_indices()
        .filter(|(i, c)| matches!(c, '.' | '!' | '?') && cut[i + c.len_utf8()..].starts_with(' '))
        .map(|(i, c)| i + c.len_utf8())
        .next_back();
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

/// "Open the store page" becomes "open the store page", for use mid-sentence.
/// Words in capitals (an acronym, "I") keep their capital.
pub fn lower_first(text: &str) -> String {
    let first_word = text.split_whitespace().next().unwrap_or("");
    let acronym = first_word.chars().filter(|c| c.is_alphabetic()).count() > 1
        && first_word
            .chars()
            .filter(|c| c.is_alphabetic())
            .all(char::is_uppercase);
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
        assert_eq!(
            for_speech("**Done.** I renamed `fetchProfile` in _two_ files."),
            "Done. I renamed fetchProfile in two files."
        );
        assert_eq!(
            for_speech("Here it is:\n```rust\nfn main() {}\n```\nAll set."),
            "Here it is: All set."
        );
        assert_eq!(for_speech("# Plan\n> one\n> two"), "Plan one two");
        assert_eq!(for_speech("a `` b"), "a `` b");
        assert_eq!(for_speech("unclosed ```code"), "unclosed ```code");
        assert_eq!(for_speech("  lots \n\n of   space "), "lots of space");
    }

    #[test]
    fn addresses_become_site_names() {
        assert_eq!(
            for_speech("Opened https://apps.apple.com/app/id6745342698."),
            "Opened apps.apple.com."
        );
        assert_eq!(
            for_speech("See https://www.example.com/a?b=c and http://localhost:3000/x"),
            "See example.com and localhost:3000"
        );
        assert_eq!(
            for_speech("(https://github.com/nealrau/flowship)"),
            "(github.com)"
        );
        assert_eq!(for_speech("just https://"), "just https://");
    }

    #[test]
    fn one_breath_keeps_whole_sentences_and_words() {
        assert_eq!(one_breath("Short and sweet.", 80), "Short and sweet.");
        assert_eq!(
            one_breath(
                "First sentence here. Second sentence is longer than the limit allows.",
                40
            ),
            "First sentence here."
        );
        assert_eq!(
            one_breath("one two three four five six seven", 18),
            "one two three four."
        );
        assert_eq!(
            one_breath("A list, with commas, and more words after it", 21),
            "A list, with commas."
        );
        assert!(one_breath(&"word ".repeat(100), 120).chars().count() <= 121);
    }

    #[test]
    fn lowercases_only_ordinary_first_words() {
        assert_eq!(lower_first("Open the store page"), "open the store page");
        assert_eq!(lower_first("URL check"), "URL check");
        assert_eq!(lower_first("I think"), "I think");
        assert_eq!(lower_first(""), "");
    }
}
