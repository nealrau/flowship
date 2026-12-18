//! Reads the lesson as the model writes it: one JSON object a line
//! (`apps/desktop/src/lesson/ops.ts`), given out the moment it is whole. Braces
//! and strings are followed, so an object a model spreads over several lines, or
//! puts in a code fence, still counts. An object that cannot be read, or that is
//! not a known op, is dropped and the lesson goes on. The words of a `say` still
//! being written come out early, so the first ones show at once.

use serde_json::{Map, Value, json};

/// What the page draws, by name.
const OPS: &[&str] = &["title", "say", "write", "eq", "model", "lewis", "sketch", "draw", "diagram", "plot", "mark", "connect", "show", "erase", "ask", "next"];
/// The longest single op, in bytes.
const MAX_OP: usize = 16 * 1024;
/// The longest line said at once, in characters.
const MAX_SAY: usize = 600;
/// Ops one turn may hold.
pub const MAX_OPS: usize = 240;
/// Items in one list (points of a curve, parts of a scene).
const MAX_LIST: usize = 400;

#[derive(Clone, Debug, PartialEq)]
pub enum Out {
    Op(Value),
    /// The `say` being written, so far.
    Partial(String),
}

#[derive(Default)]
pub struct Script {
    /// The object being written, from its opening brace.
    buf: String,
    depth: usize,
    in_string: bool,
    escaped: bool,
    /// An object too long to keep: skipped to its end.
    skipping: bool,
    /// Words outside any object (a model that answers in prose).
    prose: String,
    ops: usize,
    /// Objects that could not be used.
    pub dropped: usize,
    partial: usize,
}

impl Script {
    pub fn push(&mut self, text: &str) -> Vec<Out> {
        let mut out = Vec::new();
        for c in text.chars() {
            if self.depth == 0 {
                if c == '{' {
                    self.buf.clear();
                    self.buf.push(c);
                    (self.depth, self.in_string, self.escaped, self.skipping, self.partial) = (1, false, false, false, 0);
                } else if self.prose.len() < MAX_OP {
                    self.prose.push(c);
                }
                continue;
            }
            if !self.skipping {
                self.buf.push(c);
                self.skipping = self.buf.len() > MAX_OP;
            }
            if self.in_string {
                match (self.escaped, c) {
                    (true, _) => self.escaped = false,
                    (false, '\\') => self.escaped = true,
                    (false, '"') => self.in_string = false,
                    _ => {}
                }
                continue;
            }
            match c {
                '"' => self.in_string = true,
                '{' | '[' => self.depth += 1,
                '}' | ']' => {
                    self.depth -= 1;
                    if self.depth == 0 {
                        self.close(&mut out);
                    }
                }
                _ => {}
            }
        }
        if self.depth > 0
            && let Some(words) = said_so_far(&self.buf)
            && words.len() > self.partial
        {
            self.partial = words.len();
            out.push(Out::Partial(words));
        }
        out
    }

    fn close(&mut self, out: &mut Vec<Out>) {
        let op = (!self.skipping).then(|| serde_json::from_str::<Value>(&self.buf).ok().and_then(clean)).flatten();
        self.buf.clear();
        match op {
            Some(op) if self.ops < MAX_OPS => {
                self.ops += 1;
                out.push(Out::Op(op));
            }
            _ => self.dropped += 1,
        }
    }

    /// The reply ended. A model that wrote no op at all answered in prose: its sentences are said.
    pub fn finish(&mut self) -> Vec<Out> {
        if self.ops > 0 {
            return Vec::new();
        }
        let prose = std::mem::take(&mut self.prose);
        let mut lines: Vec<String> = Vec::new();
        for sentence in prose.replace("```json", " ").replace("```", " ").split_inclusive(['.', '!', '?', '\n']).map(str::trim).filter(|s| s.chars().any(char::is_alphanumeric)) {
            match lines.last_mut() {
                Some(last) if last.chars().count() + sentence.chars().count() < 160 => {
                    last.push(' ');
                    last.push_str(sentence);
                }
                _ => lines.push(sentence.to_string()),
            }
        }
        lines.into_iter().take(MAX_OPS).filter_map(|text| clean(json!({ "op": "say", "text": text }))).map(Out::Op).collect()
    }
}

/// The words of a `say` whose object is not closed yet.
fn said_so_far(buf: &str) -> Option<String> {
    let rest = strip(strip(strip(strip(buf, "{")?, "\"op\"")?, ":")?, "\"say\"")?;
    let rest = strip(strip(strip(strip(rest, ",")?, "\"text\"")?, ":")?, "\"")?;
    let mut raw = String::from("\"");
    let mut escaped = false;
    for c in rest.chars() {
        if !escaped && c == '"' {
            return None;
        }
        escaped = !escaped && c == '\\';
        raw.push(c);
    }
    // An escape cut in half ("\u00") is left for the next time.
    for cut in 0..=6 {
        let end = raw.char_indices().rev().nth(cut).map_or(0, |(i, c)| i + c.len_utf8());
        if end <= 1 {
            return None;
        }
        if let Ok(text) = serde_json::from_str::<String>(&format!("{}\"", &raw[..end])) {
            return (!text.trim().is_empty()).then_some(text);
        }
    }
    None
}

fn strip<'a>(s: &'a str, what: &str) -> Option<&'a str> {
    s.trim_start().strip_prefix(what)
}

/// An op the page can use, or None: a known name, its words kept short, its lists bounded, numbers only where they are finite (JSON has no others).
fn clean(op: Value) -> Option<Value> {
    let name = op.get("op")?.as_str()?.to_string();
    if !OPS.contains(&name.as_str()) {
        return None;
    }
    let mut op = bound(op, 0)?;
    let text = |op: &Value, key: &str| op.get(key).and_then(Value::as_str).is_some_and(|t| !t.trim().is_empty());
    let list = |op: &Value, key: &str| op.get(key).and_then(Value::as_array).is_some_and(|l| !l.is_empty());
    let ok = match name.as_str() {
        "title" | "write" => text(&op, "text"),
        "say" => {
            if let Some(said) = op.get("text").and_then(Value::as_str) {
                op["text"] = json!(said.chars().take(MAX_SAY).collect::<String>().trim());
            }
            text(&op, "text")
        }
        "eq" => text(&op, "tex"),
        "model" => op.get("model").is_some_and(|m| text(m, "kind")),
        "lewis" => text(&op, "formula") || list(&op, "atoms"),
        "sketch" => text(&op, "id") && ["w", "h"].iter().all(|k| op.get(*k).and_then(Value::as_f64).is_some_and(|n| n > 0.0 && n <= 10_000.0)),
        "draw" => text(&op, "on") && list(&op, "shapes"),
        "diagram" => list(&op, "nodes"),
        "plot" => list(&op, "fns") && op.get("x").and_then(Value::as_array).is_some_and(|x| x.len() == 2),
        "mark" => text(&op, "on") && text(&op, "how"),
        "connect" => text(&op, "from") && text(&op, "to"),
        "show" | "erase" => text(&op, "on"),
        "ask" => {
            let choices = op.get("choices").and_then(Value::as_array).map_or(0, Vec::len) as u64;
            text(&op, "text") && choices >= 2 && op.get("answer").and_then(Value::as_u64).is_some_and(|a| a < choices)
        }
        "next" => list(&op, "ideas"),
        _ => false,
    };
    ok.then_some(op)
}

/// Lists and nesting kept to a size the page can draw.
fn bound(v: Value, depth: usize) -> Option<Value> {
    if depth > 6 {
        return None;
    }
    Some(match v {
        Value::Array(list) => Value::Array(list.into_iter().take(MAX_LIST).map(|x| bound(x, depth + 1)).collect::<Option<_>>()?),
        Value::Object(map) => Value::Object(map.into_iter().map(|(k, x)| bound(x, depth + 1).map(|x| (k, x))).collect::<Option<Map<_, _>>>()?),
        Value::String(s) => Value::String(s.chars().filter(|c| !c.is_control() || *c == '\n').take(2_000).collect()),
        other => other,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ops(outs: Vec<Out>) -> Vec<Value> {
        outs.into_iter().filter_map(|o| if let Out::Op(v) = o { Some(v) } else { None }).collect()
    }

    const LESSON: &str = concat!(
        "```json\n",
        "{\"op\":\"title\",\"text\":\"Polyatomic ions\"}\n",
        "{\"op\":\"say\",\"text\":\"An ion is an atom, or a group of atoms, with a charge: \\\"poly\\\" means many {so}.\"}\n",
        "{\"op\":\"model\",\"id\":\"m1\",\"model\":{\"kind\":\"molecule\",\"formula\":\"NO3\",\"charge\":-1}}\n",
        "{\"op\":\"dance\"}\n{\"op\":\"say\"}\n{bad json}\n",
        "{\n  \"op\": \"mark\",\n  \"how\": \"circle\",\n  \"on\": \"m1.N\"\n}\n```"
    );

    #[test]
    fn every_split_of_the_stream_gives_the_same_ops() {
        let whole = ops(Script::default().push(LESSON));
        assert_eq!(whole.iter().map(|o| o["op"].as_str().unwrap()).collect::<Vec<_>>(), ["title", "say", "model", "mark"]);
        assert_eq!(whole[1]["text"], "An ion is an atom, or a group of atoms, with a charge: \"poly\" means many {so}.");
        for size in 1..12 {
            let mut script = Script::default();
            let chars: Vec<char> = LESSON.chars().collect();
            let mut got = Vec::new();
            for piece in chars.chunks(size) {
                got.extend(ops(script.push(&piece.iter().collect::<String>())));
            }
            assert_eq!(got, whole, "pieces of {size}");
            assert_eq!(script.dropped, 3, "the unknown op, the empty say and the broken line");
            assert!(script.finish().is_empty());
        }
    }

    #[test]
    fn the_first_words_come_before_the_line_is_whole() {
        let mut script = Script::default();
        assert!(script.push("{\"op\":\"say\",\"te").is_empty());
        assert_eq!(script.push("xt\":\"Salt is"), [Out::Partial("Salt is".into())]);
        assert_eq!(script.push(" made of \\u00"), [Out::Partial("Salt is made of ".into())]);
        assert_eq!(script.push("e9 ions"), [Out::Partial("Salt is made of \u{e9} ions".into())]);
        assert_eq!(script.push(".\"}"), [Out::Op(json!({ "op": "say", "text": "Salt is made of \u{e9} ions." }))]);
        // Only a say shows early.
        assert!(script.push("{\"op\":\"write\",\"text\":\"NO3").is_empty());
    }

    #[test]
    fn prose_is_said_and_a_runaway_line_is_dropped() {
        let mut script = Script::default();
        assert!(script.push("An ion has a charge. It gained or lost electrons.\n").is_empty());
        assert_eq!(ops(script.finish()), [json!({ "op": "say", "text": "An ion has a charge. It gained or lost electrons." })]);
        let mut script = Script::default();
        let long = format!("{{\"op\":\"write\",\"text\":\"{}\"}}{{\"op\":\"say\",\"text\":\"Next.\"}}", "a".repeat(MAX_OP * 2));
        assert_eq!(ops(script.push(&long)), [json!({ "op": "say", "text": "Next." })]);
        assert_eq!(script.dropped, 1);
    }

    #[test]
    fn ops_the_page_cannot_use_are_dropped() {
        for bad in [
            r#"{"op":"ask","text":"Which?","choices":["a"],"answer":0}"#,
            r#"{"op":"ask","text":"Which?","choices":["a","b"],"answer":2}"#,
            r#"{"op":"sketch","id":"s","w":0,"h":10}"#,
            r#"{"op":"model","id":"m"}"#,
            r#"{"op":"draw","on":"s","shapes":[]}"#,
        ] {
            let mut script = Script::default();
            assert!(script.push(bad).is_empty(), "{bad}");
        }
    }
}
