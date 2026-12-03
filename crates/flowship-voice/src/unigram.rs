//! Phonon's tokenizer, read from the checkpoint's `tokenizer.json`: a
//! SentencePiece Unigram model with byte fallback, behind a `Prepend("▁")`
//! normalizer and a `Metaspace` pre-tokenizer. It reproduces the Hugging Face
//! `tokenizers` pipeline for exactly that configuration, so FlowShip does not
//! need the `tokenizers` crate (ptts's `hf` feature stays off).
//!
//! Anything else in a tokenizer.json (another model type, a different
//! normalizer or pre-tokenizer) is refused rather than guessed.

use serde_json::Value;
use std::collections::HashMap;

/// The metaspace character that stands for a space.
const SPACE: char = '\u{2581}';
/// How much worse than the rarest piece an unknown character scores (as in `tokenizers`).
const UNK_PENALTY: f64 = 10.0;

pub struct Unigram {
    pieces: Vec<(String, f64)>,
    ids: HashMap<String, u32>,
    /// Longest piece in bytes, to bound the search.
    max_len: usize,
    min_score: f64,
    unk_id: u32,
    byte_fallback: bool,
}

impl Unigram {
    pub fn from_json(json: &str) -> Result<Unigram, String> {
        let v: Value = serde_json::from_str(json)
            .map_err(|e| format!("tokenizer.json could not be read: {e}"))?;
        let model = v.get("model").ok_or("tokenizer.json has no model")?;
        if model.get("type").and_then(Value::as_str) != Some("Unigram") {
            return Err("tokenizer.json is not a Unigram model".into());
        }
        let prepend = v.pointer("/normalizer/type").and_then(Value::as_str) == Some("Prepend")
            && v.pointer("/normalizer/prepend").and_then(Value::as_str) == Some("\u{2581}");
        let metaspace = v.pointer("/pre_tokenizer/type").and_then(Value::as_str)
            == Some("Metaspace")
            && v.pointer("/pre_tokenizer/replacement")
                .and_then(Value::as_str)
                == Some("\u{2581}")
            && v.pointer("/pre_tokenizer/split").and_then(Value::as_bool) == Some(true);
        if !prepend || !metaspace {
            return Err(
                "tokenizer.json uses a normalizer or pre-tokenizer this reader does not support"
                    .into(),
            );
        }
        let vocab = model
            .get("vocab")
            .and_then(Value::as_array)
            .ok_or("tokenizer.json has no vocabulary")?;
        let mut pieces = Vec::with_capacity(vocab.len());
        for entry in vocab {
            let piece = entry
                .get(0)
                .and_then(Value::as_str)
                .ok_or("a vocabulary entry has no piece")?;
            let score = entry
                .get(1)
                .and_then(Value::as_f64)
                .ok_or("a vocabulary entry has no score")?;
            pieces.push((piece.to_string(), score));
        }
        let unk_id = model.get("unk_id").and_then(Value::as_u64).unwrap_or(0) as u32;
        let byte_fallback = model
            .get("byte_fallback")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        Ok(Unigram::new(pieces, unk_id, byte_fallback))
    }

    pub fn new(pieces: Vec<(String, f64)>, unk_id: u32, byte_fallback: bool) -> Unigram {
        let mut ids = HashMap::with_capacity(pieces.len());
        for (i, (piece, _)) in pieces.iter().enumerate() {
            // The first occurrence wins, as in tokenizers.
            ids.entry(piece.clone()).or_insert(i as u32);
        }
        let max_len = pieces.iter().map(|(p, _)| p.len()).max().unwrap_or(1);
        let min_score = pieces.iter().map(|(_, s)| *s).fold(f64::INFINITY, f64::min);
        Unigram {
            pieces,
            ids,
            max_len,
            min_score,
            unk_id,
            byte_fallback,
        }
    }

    /// Token ids for text, as `tokenizers` encodes it without special tokens.
    pub fn encode(&self, text: &str) -> Vec<u32> {
        if text.is_empty() {
            return Vec::new();
        }
        // Normalizer: Prepend("▁"). Pre-tokenizer: spaces become "▁", then the
        // text splits before every "▁" (the mark stays with what follows).
        let normalized: String = std::iter::once(SPACE)
            .chain(text.chars().map(|c| if c == ' ' { SPACE } else { c }))
            .collect();
        let mut out = Vec::new();
        for word in split_before_spaces(&normalized) {
            for piece in self.segment(word) {
                match self.ids.get(piece) {
                    Some(id) => out.push(*id),
                    None => out.extend(self.unknown(piece)),
                }
            }
        }
        out
    }

    /// An unknown piece as UTF-8 byte tokens (`<0xE2>`), or the unknown token.
    fn unknown(&self, piece: &str) -> Vec<u32> {
        if self.byte_fallback {
            let bytes: Option<Vec<u32>> = piece
                .bytes()
                .map(|b| self.ids.get(&format!("<0x{b:02X}>")).copied())
                .collect();
            if let Some(bytes) = bytes {
                return bytes;
            }
        }
        vec![self.unk_id]
    }

    /// The best segmentation of one pre-token (Viterbi over piece scores).
    /// Unknown characters next to each other are fused into one piece.
    fn segment<'a>(&self, word: &'a str) -> Vec<&'a str> {
        let size = word.len();
        // best[end] = (score, start, known piece?) of the best path ending at byte `end`.
        let mut best: Vec<Option<(f64, usize, bool)>> = vec![None; size + 1];
        best[0] = Some((0.0, 0, true));
        let unk_score = self.min_score - UNK_PENALTY;
        let mut start = 0;
        while start < size {
            let char_len = word[start..]
                .chars()
                .next()
                .map(char::len_utf8)
                .unwrap_or(1);
            let Some((here, _, _)) = best[start] else {
                start += char_len;
                continue;
            };
            let mut single = false;
            let limit = (start + self.max_len).min(size);
            for end in (start + 1)..=limit {
                if !word.is_char_boundary(end) {
                    continue;
                }
                if let Some(id) = self.ids.get(&word[start..end]) {
                    let candidate = here + self.pieces[*id as usize].1;
                    if best[end].is_none_or(|(score, ..)| candidate > score) {
                        best[end] = Some((candidate, start, true));
                    }
                    single |= end - start == char_len;
                }
            }
            if !single {
                let end = start + char_len;
                let candidate = here + unk_score;
                if best[end].is_none_or(|(score, ..)| candidate > score) {
                    best[end] = Some((candidate, start, false));
                }
            }
            start += char_len;
        }
        // Walk back from the end, fusing runs of unknown characters.
        let mut pieces: Vec<&str> = Vec::new();
        let mut end = size;
        let mut unknown_end: Option<usize> = None;
        while end > 0 {
            let Some((_, start, known)) = best[end] else {
                break;
            };
            if known {
                if let Some(u) = unknown_end.take() {
                    pieces.push(&word[end..u]);
                }
                pieces.push(&word[start..end]);
            } else if unknown_end.is_none() {
                unknown_end = Some(end);
            }
            end = start;
        }
        if let Some(u) = unknown_end {
            pieces.push(&word[0..u]);
        }
        pieces.reverse();
        pieces
    }

    /// Text for token ids: byte tokens rejoined, "▁" back to spaces, special
    /// tokens skipped, and the leading space the normalizer added removed.
    pub fn decode(&self, ids: &[u32]) -> String {
        let mut bytes: Vec<u8> = Vec::new();
        for id in ids {
            let Some((piece, _)) = self.pieces.get(*id as usize) else {
                continue;
            };
            if piece.starts_with('\u{0}') {
                continue;
            }
            match byte_token(piece) {
                Some(b) => bytes.push(b),
                None => bytes.extend(piece.replace(SPACE, " ").as_bytes()),
            }
        }
        let text = String::from_utf8_lossy(&bytes).into_owned();
        text.strip_prefix(' ').map(str::to_string).unwrap_or(text)
    }
}

/// `<0xE2>` as the byte 0xE2.
fn byte_token(piece: &str) -> Option<u8> {
    let hex = piece.strip_prefix("<0x")?.strip_suffix('>')?;
    (hex.len() == 2)
        .then(|| u8::from_str_radix(hex, 16).ok())
        .flatten()
}

/// Splits before every "▁", which stays with the text after it.
fn split_before_spaces(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    for (i, c) in text.char_indices() {
        if c == SPACE && i > start {
            out.push(&text[start..i]);
            start = i;
        }
    }
    if start < text.len() {
        out.push(&text[start..]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tiny() -> Unigram {
        let pieces = [
            ("\u{0}<unk>", 0.0),
            ("\u{2581}", -1.0),
            ("\u{2581}he", -2.0),
            ("llo", -2.0),
            ("\u{2581}hello", -3.0),
            ("h", -4.0),
            ("e", -4.0),
            ("l", -4.0),
            ("o", -4.0),
            ("<0xC3>", -5.0),
            ("<0xA9>", -5.0),
        ];
        Unigram::new(
            pieces.iter().map(|(p, s)| (p.to_string(), *s)).collect(),
            0,
            true,
        )
    }

    #[test]
    fn picks_the_best_path_and_falls_back_to_bytes() {
        let t = tiny();
        // "▁hello" (-3) beats "▁he" + "llo" (-4).
        assert_eq!(t.encode("hello"), vec![4]);
        // Two spaces: "▁" then "▁hello".
        assert_eq!(t.encode(" hello"), vec![1, 4]);
        // An unknown "é" becomes its UTF-8 bytes.
        assert_eq!(t.encode("h\u{e9}"), vec![1, 5, 9, 10]);
        // An unknown character without byte tokens is the unknown id.
        assert_eq!(t.encode("z"), vec![1, 0]);
        assert_eq!(t.encode(""), Vec::<u32>::new());
        assert_eq!(t.decode(&[4, 1, 5, 9, 10]), "hello h\u{e9}");
    }

    #[test]
    fn splits_before_each_space_mark() {
        assert_eq!(
            split_before_spaces("\u{2581}\u{2581}\u{2581}double"),
            vec!["\u{2581}", "\u{2581}", "\u{2581}double"]
        );
        assert_eq!(
            split_before_spaces("\u{2581}a\u{2581}b\u{2581}"),
            vec!["\u{2581}a", "\u{2581}b", "\u{2581}"]
        );
    }

    /// Against Hugging Face `tokenizers` on Phonon's real tokenizer.json. The
    /// files are not in the repository; set FLOWSHIP_PHONON_DIR to a folder
    /// with tokenizer.json and tokenizer_reference.json to run it.
    #[test]
    fn matches_hugging_face_on_the_real_tokenizer() {
        let Some(dir) = std::env::var_os("FLOWSHIP_PHONON_DIR").map(std::path::PathBuf::from)
        else {
            eprintln!("FLOWSHIP_PHONON_DIR is not set; skipping");
            return;
        };
        let t = Unigram::from_json(&std::fs::read_to_string(dir.join("tokenizer.json")).unwrap())
            .unwrap();
        let reference: Vec<Value> = serde_json::from_str(
            &std::fs::read_to_string(dir.join("tokenizer_reference.json")).unwrap(),
        )
        .unwrap();
        assert!(!reference.is_empty());
        for case in reference {
            let text = case["text"].as_str().unwrap();
            let expected: Vec<u32> = case["ids"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_u64().unwrap() as u32)
                .collect();
            assert_eq!(t.encode(text), expected, "{text:?}");
            assert_eq!(
                t.decode(&expected),
                case["decoded"].as_str().unwrap(),
                "{text:?}"
            );
        }
    }
}
