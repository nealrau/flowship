//! Learning from corrections. After FlowShip inserts text, the app watches the
//! field briefly. If the user fixes the spelling of a word FlowShip wrote, the
//! corrected word becomes a dictionary entry. Only small, single-word spelling
//! fixes count; rewrites and deletions are ignored.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Correction {
    pub heard: String,
    pub corrected: String,
}

fn words(s: &str) -> Vec<String> {
    s.split_whitespace()
        .map(|w| {
            w.trim_matches(|c: char| !c.is_alphanumeric() && c != '\'')
                .to_string()
        })
        .filter(|w| !w.is_empty())
        .collect()
}

fn distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.to_lowercase().chars().collect();
    let b: Vec<char> = b.to_lowercase().chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut cur = vec![i; b.len() + 1];
        for j in 1..=b.len() {
            cur[j] = (prev[j] + 1)
                .min(cur[j - 1] + 1)
                .min(prev[j - 1] + usize::from(a[i - 1] != b[j - 1]));
        }
        prev = cur;
    }
    prev[b.len()]
}

/// Compares what FlowShip inserted with what the field contains now.
/// Returns a correction when exactly one word changed into a similar word.
pub fn detect_correction(inserted: &str, now: &str) -> Option<Correction> {
    let a = words(inserted);
    let b = words(now);
    if a.is_empty() || a.len() != b.len() {
        return None;
    }
    let diffs: Vec<usize> = (0..a.len()).filter(|&i| a[i] != b[i]).collect();
    if diffs.len() != 1 {
        return None;
    }
    let (heard, corrected) = (&a[diffs[0]], &b[diffs[0]]);
    let d = distance(heard, corrected);
    let longest = heard.chars().count().max(corrected.chars().count());
    // A spelling fix, not a different word: small edit relative to length, and not just case.
    if d == 0
        || longest < 3
        || d * 3 > longest + 1
        || heard.to_lowercase() == corrected.to_lowercase()
    {
        return None;
    }
    Some(Correction {
        heard: heard.clone(),
        corrected: corrected.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn learns_single_spelling_fixes() {
        assert_eq!(
            detect_correction("Hey Ashley, see you soon.", "Hey Ashlee, see you soon."),
            Some(Correction {
                heard: "Ashley".into(),
                corrected: "Ashlee".into()
            })
        );
        assert_eq!(
            detect_correction("Ship it on Tuesday.", "Ship it on Friday."),
            None
        );
        assert_eq!(detect_correction("one two", "one two three"), None);
        assert_eq!(detect_correction("hello there", "Hello there"), None);
    }
}
