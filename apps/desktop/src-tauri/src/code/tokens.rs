//! Token efficiency for every cloud request (owner's request, 2026-12-04).
//!
//! Requests are built for the provider's prompt cache: the rules and tools
//! come first and never change during a task, the conversation only grows,
//! and lines that change (the date, the front app, notes) come after the
//! fixed part. What the model no longer needs is trimmed in one batch when
//! the history grows large, not a little every turn, so the cache is rebuilt
//! rarely: old screen readings and old pictures become a short line, the
//! newest results stay whole. Flow's rules are never shortened to save tokens.

use serde_json::{Value, json};

/// Tool-result text the history may hold before old results are trimmed.
pub const TRIM_AT_CHARS: usize = 160_000;
/// Messages with tool results, newest first, that are never trimmed.
pub const KEEP_RECENT: usize = 6;
/// Results shorter than this stay; they cost little and say what happened.
const SMALL: usize = 1_200;
/// Pictures kept whole in the history (the newest ones).
pub const KEEP_PICTURES: usize = 2;
pub const TRIMMED: &str = "(An earlier result, trimmed to save space. Read the screen or the file again if you need it.)";
pub const OLD_PICTURE: &str = "(An earlier picture, no longer shown.)";

/// The text of one tool result: a string, or the text blocks of a list.
fn result_text_len(content: &Value) -> usize {
    match content {
        Value::String(s) => s.len(),
        Value::Array(parts) => parts.iter().filter_map(|p| p.get("text").and_then(Value::as_str)).map(str::len).sum(),
        _ => 0,
    }
}

/// Where tool results live in a message, for both shapes: Anthropic's
/// `tool_result` blocks in a user message, and OpenAI's `tool` messages.
fn results_in(message: &mut Value) -> Vec<&mut Value> {
    if message["role"] == "tool" {
        return message.get_mut("content").into_iter().collect();
    }
    match message.get_mut("content") {
        Some(Value::Array(blocks)) => blocks.iter_mut().filter(|b| b["type"] == "tool_result").filter_map(|b| b.get_mut("content")).collect(),
        _ => Vec::new(),
    }
}

fn holds_results(message: &Value) -> bool {
    message["role"] == "tool" || message["content"].as_array().is_some_and(|blocks| blocks.iter().any(|b| b["type"] == "tool_result"))
}

/// Trims old tool results once the history holds more than `TRIM_AT_CHARS`
/// of them: every result outside the newest `KEEP_RECENT` result messages
/// that is longer than a short line becomes `TRIMMED`, and pictures in them
/// are dropped too. Returns how many results were trimmed (0 most turns, so
/// the cached prefix stays as it was).
pub fn trim_history(messages: &mut [Value]) -> usize {
    let total: usize = messages.iter_mut().flat_map(|m| results_in(m).into_iter().map(|c| result_text_len(c)).collect::<Vec<_>>()).sum();
    if total <= TRIM_AT_CHARS {
        return 0;
    }
    let with_results: Vec<usize> = messages.iter().enumerate().filter(|(_, m)| holds_results(m)).map(|(i, _)| i).collect();
    let keep_from = with_results.len().saturating_sub(KEEP_RECENT);
    let mut trimmed = 0;
    for &i in &with_results[..keep_from] {
        for content in results_in(&mut messages[i]) {
            let has_picture = content.as_array().is_some_and(|parts| parts.iter().any(|p| p["type"] == "image"));
            if result_text_len(content) > SMALL || has_picture {
                *content = match content {
                    Value::String(_) => Value::String(TRIMMED.into()),
                    _ => json!([{ "type": "text", "text": TRIMMED }]),
                };
                trimmed += 1;
            }
        }
    }
    trimmed
}

/// Keeps the newest `keep` pictures in Anthropic tool results and user
/// messages; older ones become a line. Runs with `trim_history`, so it edits
/// the history only when that does.
pub fn drop_old_pictures(messages: &mut [Value], keep: usize) -> usize {
    let is_picture = |b: &Value| b["type"] == "image" || b["type"] == "image_url";
    let mut seen = 0usize;
    let mut dropped = 0usize;
    for message in messages.iter_mut().rev() {
        let Some(blocks) = message.get_mut("content").and_then(Value::as_array_mut) else { continue };
        for block in blocks.iter_mut().rev() {
            if block["type"] == "tool_result" {
                for part in block.get_mut("content").and_then(Value::as_array_mut).into_iter().flatten().rev() {
                    if is_picture(part) {
                        seen += 1;
                        if seen > keep {
                            *part = json!({ "type": "text", "text": OLD_PICTURE });
                            dropped += 1;
                        }
                    }
                }
            } else if is_picture(block) {
                seen += 1;
                if seen > keep {
                    *block = json!({ "type": "text", "text": OLD_PICTURE });
                    dropped += 1;
                }
            }
        }
    }
    dropped
}

/// The first words of the line that goes with each live-view picture (agent/live.rs).
pub const LIVE_TAG: &str = "Live view of";
/// Live-view pictures the history may hold before the older ones become a line.
pub const LIVE_AT_MOST: usize = 4;
/// Live-view pictures kept whole when they are trimmed: the newest.
pub const LIVE_KEEP: usize = 1;
pub const OLD_LIVE: &str = "(An earlier live view, no longer shown; the newest one is below.)";

/// Live-view pictures are dropped in one batch (so the cached prefix is rebuilt
/// rarely): once the history holds more than `at_most`, all but the newest
/// `keep` become a line. A live picture is any picture in a message part list
/// that holds a text starting with `LIVE_TAG`. Returns how many were dropped.
pub fn drop_live_views(messages: &mut [Value], at_most: usize, keep: usize) -> usize {
    let is_picture = |b: &Value| b["type"] == "image" || b["type"] == "image_url";
    let live = |parts: &[Value]| parts.iter().any(|p| p["text"].as_str().is_some_and(|t| t.starts_with(LIVE_TAG)));
    let count: usize = messages.iter().filter_map(|m| m["content"].as_array()).filter(|parts| live(parts)).map(|parts| parts.iter().filter(|p| is_picture(p)).count()).sum();
    if count <= at_most {
        return 0;
    }
    let mut seen = 0usize;
    let mut dropped = 0usize;
    for message in messages.iter_mut().rev() {
        let Some(parts) = message.get_mut("content").and_then(Value::as_array_mut) else { continue };
        if !live(parts) {
            continue;
        }
        for part in parts.iter_mut().rev() {
            if is_picture(part) {
                seen += 1;
                if seen > keep {
                    *part = json!({ "type": "text", "text": OLD_LIVE });
                    dropped += 1;
                }
            }
        }
    }
    dropped
}

/// Trims the history before a request, in one batch. Returns whether old
/// results were trimmed (old live-view pictures are dropped here too, in
/// their own batch, which leaves every reading in place).
pub fn tidy(messages: &mut [Value]) -> bool {
    drop_live_views(messages, LIVE_AT_MOST, LIVE_KEEP);
    if trim_history(messages) > 0 {
        drop_old_pictures(messages, KEEP_PICTURES);
        true
    } else {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reading(n: usize) -> Value {
        json!({ "role": "user", "content": [{ "type": "tool_result", "tool_use_id": format!("t{n}"), "content": [{ "type": "text", "text": "x".repeat(20_000) }] }] })
    }

    #[test]
    fn token_efficiency_old_readings_are_trimmed_in_one_batch() {
        let mut small: Vec<Value> = (0..4).map(reading).collect();
        let before = small.clone();
        assert_eq!(trim_history(&mut small), 0, "under the limit nothing changes, so the cached prefix holds");
        assert_eq!(small, before);

        let mut long: Vec<Value> = (0..12).map(reading).collect();
        long.push(json!({ "role": "user", "content": [{ "type": "tool_result", "tool_use_id": "s", "content": "Done." }] }));
        let trimmed = trim_history(&mut long);
        assert_eq!(trimmed, 7, "all but the newest six result messages, which here include the short one");
        assert_eq!(long[0]["content"][0]["content"][0]["text"], TRIMMED);
        assert_eq!(long[11]["content"][0]["content"][0]["text"].as_str().unwrap().len(), 20_000, "recent readings stay whole");
        assert_eq!(trim_history(&mut long), 0, "after a trim the history is small again, so the next turns cache");

        // OpenAI-compatible tool messages are trimmed the same way.
        let mut openai: Vec<Value> = (0..12).map(|n| json!({ "role": "tool", "tool_call_id": format!("c{n}"), "content": "y".repeat(20_000) })).collect();
        assert_eq!(trim_history(&mut openai), 6);
        assert_eq!(openai[0]["content"], TRIMMED);
    }

    #[test]
    fn skydive_see_old_live_views_go_in_one_batch() {
        let live = |n: usize| {
            json!({ "role": "user", "content": [
                { "type": "tool_result", "tool_use_id": format!("t{n}"), "content": [{ "type": "text", "text": "ok" }] },
                { "type": "text", "text": format!("{LIVE_TAG} Safari window, picture 1024x640") },
                { "type": "image", "source": { "type": "base64", "media_type": "image/jpeg", "data": "AAAA" } }
            ] })
        };
        let mut few: Vec<Value> = (0..4).map(live).collect();
        assert_eq!(drop_live_views(&mut few, LIVE_AT_MOST, LIVE_KEEP), 0, "four live views stay, so the cached prefix holds");
        let mut many: Vec<Value> = (0..5).map(live).collect();
        // A picture the model asked for (look) is not a live view.
        many.insert(0, json!({ "role": "user", "content": [{ "type": "tool_result", "tool_use_id": "l", "content": [{ "type": "image", "source": {} }, { "type": "text", "text": "seen" }] }] }));
        assert_eq!(drop_live_views(&mut many, LIVE_AT_MOST, LIVE_KEEP), 4);
        assert_eq!(many[5]["content"][2]["type"], "image", "the newest stays");
        assert_eq!(many[1]["content"][2]["text"], OLD_LIVE);
        assert_eq!(many[0]["content"][0]["content"][0]["type"], "image", "look pictures follow their own rule");
        // OpenAI-compatible pictures: the live line first, then the picture parts.
        let mut openai: Vec<Value> = (0..6).map(|n| json!({ "role": "user", "content": [{ "type": "text", "text": format!("{LIVE_TAG} Finder window {n}") }, { "type": "image_url", "image_url": { "url": "data:image/jpeg;base64,AA" } }] })).collect();
        assert_eq!(drop_live_views(&mut openai, LIVE_AT_MOST, LIVE_KEEP), 5);
    }

    #[test]
    fn token_efficiency_only_the_newest_pictures_stay() {
        let picture = || json!({ "type": "image", "source": { "type": "base64", "media_type": "image/png", "data": "AAAA" } });
        let mut messages: Vec<Value> =
            (0..4).map(|n| json!({ "role": "user", "content": [{ "type": "tool_result", "tool_use_id": format!("l{n}"), "content": [picture(), { "type": "text", "text": "seen" }] }] })).collect();
        assert_eq!(drop_old_pictures(&mut messages, KEEP_PICTURES), 2);
        assert_eq!(messages[0]["content"][0]["content"][0]["text"], OLD_PICTURE);
        assert_eq!(messages[3]["content"][0]["content"][0]["type"], "image");
    }
}
