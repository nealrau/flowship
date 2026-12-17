//! The last step before dictated text reaches the person's app: every dictation and every Prompt Mode prompt
//! passes through `final_text`, whichever path made it (the rules, the on-device model, a cloud model).
//!
//! It removes only what FlowShip's own machinery can leave behind, in the exact forms the code uses:
//! - the delimiters of FlowShip's model prompts (`<transcript>`, `<guide>`, `<selection>` and their closers),
//! - the tags of Prompt Mode's old XML layout (`<task>`, `<context>`, `<requirements>`, `<constraints>`,
//!   `<done_when>`, ...), which a model may still imitate,
//! - chat-template tokens (`<|im_start|>`, `<|im_end|>`, `<|endoftext|>`, any `<|name|>`) and the forms a model
//!   writes them in as text (`<im_start>`, `</im_end>`),
//! - a model's thinking (`<think>...</think>`),
//! - the start or end of one of these cut in half (`</transcr` at the very end, `script>` at the very start).
//!
//! Words are never touched: "less than start", "a <b> tag", "x < y" and anything else the person said stay as
//! they are. Text with none of these forms comes back unchanged, byte for byte.

/// The delimiters FlowShip's prompts put around what the person said (crates/flowship-llm, `prompt::refine_*`).
const DELIMITERS: &[&str] = &["transcript", "guide", "selection"];
/// The tags of Prompt Mode's old XML layout.
const LAYOUT_TAGS: &[&str] = &["task", "context", "requirements", "constraints", "done_when", "expectations", "source", "goal", "request", "question", "background"];
/// Chat-template tokens as a model may write them out as text, without the bars.
const TEMPLATE_WORDS: &[&str] = &["im_start", "im_end", "endoftext", "im_sep"];
/// The roles that follow `<|im_start|>` in a chat template.
const TEMPLATE_ROLES: &[&str] = &["system", "user", "assistant"];

/// Every exact tag this gate removes: `<name>` and `</name>` for each name.
fn tags() -> impl Iterator<Item = String> {
    DELIMITERS.iter().chain(LAYOUT_TAGS).chain(TEMPLATE_WORDS).chain(["think"].iter()).flat_map(|n| [format!("<{n}>"), format!("</{n}>")])
}

/// The text with FlowShip's delimiters, template tokens, thinking and partial tags removed (see the module).
pub fn final_text(text: &str) -> String {
    let mut s = text.to_string();
    let mut changed = false;

    // A model's thinking goes with its tags.
    while let (Some(open), Some(close)) = (find_ci(&s, "<think>"), find_ci(&s, "</think>")) {
        if close < open {
            break;
        }
        s.replace_range(open..close + "</think>".len(), "");
        changed = true;
    }

    // Chat-template tokens: `<|name|>`, and after `<|im_start|>` its role and line break.
    let mut at = 0;
    while let Some(rel) = s[at..].find("<|") {
        let open = at + rel;
        let Some(len) = s[open + 2..].find("|>").filter(|&n| n > 0 && n <= 40) else {
            at = open + 2;
            continue;
        };
        let name = &s[open + 2..open + 2 + len];
        if !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            at = open + 2;
            continue;
        }
        let mut end = open + 2 + len + 2;
        if name.eq_ignore_ascii_case("im_start") {
            end += role_after(&s[end..]);
        }
        s.replace_range(open..end, "");
        changed = true;
        at = open;
    }

    // Exact tags, in any letter case; `<im_start>` takes its role with it too.
    for tag in tags() {
        while let Some(at) = find_ci(&s, &tag) {
            let mut end = at + tag.len();
            if tag.eq_ignore_ascii_case("<im_start>") {
                end += role_after(&s[end..]);
            }
            s.replace_range(at..end, "");
            changed = true;
        }
    }

    // A tag cut in half at the very end ("</transcr", "<|im_e") or the very start ("script>").
    if let Some(cut) = partial_at_end(&s) {
        s.truncate(cut);
        changed = true;
    }
    if let Some(cut) = partial_at_start(&s) {
        s.replace_range(..cut, "");
        changed = true;
    }

    if !changed {
        return text.to_string();
    }
    tidy(text, &s)
}

/// The length of a chat role and its line break right after `<|im_start|>` ("assistant\n"), or 0.
fn role_after(rest: &str) -> usize {
    for role in TEMPLATE_ROLES {
        if rest.len() >= role.len() && rest[..role.len()].eq_ignore_ascii_case(role) {
            let after = &rest[role.len()..];
            let newline = after.len() - after.trim_start_matches([' ', '\r', '\n']).len();
            return role.len() + newline;
        }
    }
    0
}

/// Where `needle` starts in `hay`, ignoring ASCII letter case.
fn find_ci(hay: &str, needle: &str) -> Option<usize> {
    let h = hay.as_bytes();
    let n = needle.as_bytes();
    if n.is_empty() || h.len() < n.len() {
        return None;
    }
    (0..=h.len() - n.len()).find(|&i| hay.is_char_boundary(i) && h[i..i + n.len()].eq_ignore_ascii_case(n))
}

/// Where a tag cut short at the end of `s` starts: the text ends in the first part (three or more characters,
/// and short of the whole) of one of the tags, or in `<|` and a name.
fn partial_at_end(s: &str) -> Option<usize> {
    let start = s.rfind('<')?;
    let tail = &s[start..];
    if tail.len() < 3 || tail.contains(char::is_whitespace) || tail.ends_with('>') {
        return None;
    }
    let lower = tail.to_ascii_lowercase();
    let template = lower.starts_with("<|") && lower[2..].chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '|');
    (template || tags().any(|t| t.starts_with(&lower))).then_some(start)
}

/// Where the text starts after a tag cut short at its start: `s` begins with the last part (four or more
/// characters) of one of the tags ("script>", "_start|>").
fn partial_at_start(s: &str) -> Option<usize> {
    let end = s.find('>')? + 1;
    let head = &s[..end];
    if head.len() < 4 || head.starts_with('<') || head.contains(char::is_whitespace) {
        return None;
    }
    let lower = head.to_ascii_lowercase();
    let template = lower.ends_with("|>") && lower.trim_end_matches("|>").chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    (template || tags().any(|t| t.ends_with(&lower))).then_some(end)
}

/// After a removal: no runs of spaces or blank lines where a tag was, the original's leading and trailing
/// whitespace kept (a cursor fit's leading space stays).
fn tidy(original: &str, s: &str) -> String {
    let lines: Vec<String> = s
        .lines()
        .map(|line| {
            let indent = line.len() - line.trim_start().len();
            let body = line.trim().split(' ').filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
            format!("{}{body}", &line[..indent])
        })
        .collect();
    let mut out = String::new();
    let mut blank = 0;
    for line in lines {
        if line.trim().is_empty() {
            blank += 1;
            continue;
        }
        if !out.is_empty() {
            out.push_str(if blank > 0 { "\n\n" } else { "\n" });
        }
        blank = 0;
        out.push_str(&line);
    }
    let lead = &original[..original.len() - original.trim_start().len()];
    let trail = &original[original.trim_end().len()..];
    let lead = if lead.contains('\n') { "" } else { lead };
    let trail = if trail.contains('\n') { "" } else { trail };
    format!("{lead}{}{trail}", out.trim())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_delimiter_the_prompts_use_is_removed() {
        for name in DELIMITERS.iter().chain(LAYOUT_TAGS) {
            let leaked = format!("<{name}>Fix the login bug.</{name}>");
            assert_eq!(final_text(&leaked), "Fix the login bug.", "{name}");
        }
        assert_eq!(final_text("<transcript>send it to Sam</transcript>"), "send it to Sam");
        assert_eq!(final_text("<guide>\n- rules\n</guide>\n\nAdd a retry."), "- rules\n\nAdd a retry.");
        // The old XML layout, as the deterministic shaper wrote it, comes out as plain paragraphs.
        assert_eq!(
            final_text("<task>Add a retry.</task>\n\n<context>The page is flaky.</context>\n\n<done_when>\n- The tests pass\n</done_when>"),
            "Add a retry.\n\nThe page is flaky.\n\n- The tests pass"
        );
        // Any letter case.
        assert_eq!(final_text("<Transcript>Hi.</TRANSCRIPT>"), "Hi.");
    }

    #[test]
    fn chat_template_tokens_and_thinking_are_removed() {
        assert_eq!(final_text("<|im_start|>assistant\nSend it to Sam.<|im_end|>"), "Send it to Sam.");
        assert_eq!(final_text("Send it to Sam.<|endoftext|>"), "Send it to Sam.");
        assert_eq!(final_text("Send it<|im_sep|> to Sam."), "Send it to Sam.");
        assert_eq!(final_text("<im_start>assistant Send it.</im_end>"), "Send it.");
        assert_eq!(final_text("</start> is not ours"), "</start> is not ours", "only the forms the code uses");
        assert_eq!(final_text("<think>\nThe user wants a cleanup.\n</think>\n\nSend it to Sam."), "Send it to Sam.");
        assert_eq!(final_text("<think></think>Send it."), "Send it.");
        assert_eq!(final_text("Send it.</think>"), "Send it.");
    }

    #[test]
    fn a_tag_cut_in_half_is_removed() {
        assert_eq!(final_text("Send it to Sam.</transcr"), "Send it to Sam.");
        assert_eq!(final_text("Send it to Sam.<|im_e"), "Send it to Sam.");
        assert_eq!(final_text("Send it to Sam. <tran"), "Send it to Sam.");
        assert_eq!(final_text("script>Send it to Sam."), "Send it to Sam.");
        assert_eq!(final_text("_start|>Send it."), "Send it.");
        assert_eq!(final_text("done_when>\n- Tests pass"), "- Tests pass");
    }

    #[test]
    fn what_the_person_said_is_never_touched() {
        for said in [
            "less than start",
            "x < y and y > z",
            "Use a <b> tag for bold.",
            "I <3 this",
            "Send it to Sam.",
            " can Ashlee send the deck.",
            "My list:\n- Eggs\n- Milk",
            "The transcript is ready, the guide too.",
            "Wrap it in a <div>.",
            "Map<String, Vec<u8>> is the type.",
            "Is a < b?",
            "Ends with <",
        ] {
            assert_eq!(final_text(said), said, "{said:?}");
        }
    }

    #[test]
    fn whitespace_around_a_removed_tag_is_tidied_and_the_cursor_space_is_kept() {
        assert_eq!(final_text(" <transcript>can Ashlee send the deck.</transcript>"), " can Ashlee send the deck.");
        assert_eq!(final_text("Goal: Fix it.\n\n\n<context></context>\n\n\nDone when:\n- Tests pass"), "Goal: Fix it.\n\nDone when:\n- Tests pass");
        assert_eq!(final_text("Fix <guide></guide> it."), "Fix it.");
    }
}
