//! Flow Buddies: when a task is worth splitting, into what, and what it costs in usage (idea 7). Owner: builder-models.
//! See docs/flow-upgrade/contracts.md. Standard library only, like the rest of this crate.
//!
//! For a large task Flow can call Buddies: helpers that each do one part of
//! the task while the others do theirs. Each Buddy thinks with its own
//! conversation, so while they work the task uses the user's usage about as
//! many times faster as there are Buddies thinking at once. Buddies share one
//! screen: they take turns on it (a Buddy holds it from a reading through
//! the actions that follow), so parts in different apps or windows go
//! fastest. The user reads an estimate, computed from this task's own turns,
//! and says yes before any Buddy starts; a usage ceiling stops them.

/// Most Buddies that may think at the same time, whatever the device allows.
pub const MAX_AT_ONCE: usize = 4;
/// Most parts one task is split into.
pub const MAX_PARTS: usize = 8;
/// Fewest parts worth Buddies: one part is just the task.
pub const MIN_PARTS: usize = 2;
/// Longest part, in characters: a part is one instruction, not a whole task.
pub const MAX_PART_CHARS: usize = 600;
/// Turns one part is assumed to take: a reading, two or three actions, and the report.
/// The one assumption in the estimate; the token sizes come from the task.
pub const TURNS_PER_PART: u64 = 4;
/// Used when the task has no turns measured yet (Buddies called at once):
/// tokens in a first turn (rules, tools, task), in a later turn, and out per turn.
const ROUGH: Measured = Measured { turns: 1, input_tokens: 12_000, output_tokens: 300, first_turn_input: 6_000 };

/// What this task has used so far, measured from its own turns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Measured {
    pub turns: u64,
    /// Every input token so far (cached or not).
    pub input_tokens: u64,
    pub output_tokens: u64,
    /// Input tokens of the first turn: the shared rules, tools, and task, which a Buddy starts from.
    pub first_turn_input: u64,
}

/// How Buddies would run, and what that costs.
#[derive(Clone, Debug, PartialEq)]
pub struct Split {
    /// The parts, cleaned, in order.
    pub parts: Vec<String>,
    /// Buddies thinking at the same time (the rest wait for a free one).
    pub at_once: usize,
    pub estimate: Estimate,
}

/// The usage estimate the user reads before saying yes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Estimate {
    /// While Buddies work, usage goes about this many times faster than alone.
    pub faster: usize,
    /// In total, about this many times the tokens the rest of the task would use alone.
    pub total: f64,
    /// Tokens the Buddies are expected to use.
    pub tokens: u64,
    /// Buddies stop when together they pass this many tokens.
    pub ceiling: u64,
    /// Computed from this task's own turns (false: from rough sizes, before any turn).
    pub measured: bool,
}

/// Whether to call Buddies, and why not when not.
#[derive(Clone, Debug, PartialEq)]
pub enum Verdict {
    Split(Split),
    /// Do the task alone, for this plain reason (said to the model).
    Alone(String),
}

/// The estimate for `parts` parts with `at_once` Buddies at a time, from what
/// the task used so far. Alone, each part takes `TURNS_PER_PART` turns of
/// the growing conversation (about the average turn so far). With Buddies,
/// each part starts a new conversation from the shared first turn (rules,
/// tools, task, mostly from the cache), takes one more turn to read its own
/// screen, and Flow takes one turn to read their results.
pub fn estimate(parts: usize, at_once: usize, measured: Option<Measured>) -> Estimate {
    let m = measured.filter(|m| m.turns > 0).unwrap_or(ROUGH);
    let parts_n = parts.max(1) as u64;
    let average_in = m.input_tokens / m.turns.max(1);
    let average_out = (m.output_tokens / m.turns.max(1)).max(1);
    let first_in = m.first_turn_input;
    // A Buddy's conversation grows from the first turn toward the size of Flow's.
    let buddy_in = (first_in + average_in.max(first_in)) / 2;
    let alone = parts_n * TURNS_PER_PART * (average_in + average_out);
    let buddies = parts_n * (TURNS_PER_PART + 1) * (buddy_in + average_out) + (average_in + average_out);
    let total = buddies as f64 / alone.max(1) as f64;
    Estimate {
        faster: at_once.max(1),
        total: (total * 10.0).round() / 10.0,
        tokens: buddies,
        // Twice the expected use: room for parts that take longer, a hard stop for runaways.
        ceiling: (buddies * 2).div_ceil(10_000) * 10_000,
        measured: measured.is_some_and(|m| m.turns > 0),
    }
}

/// Cleans the parts a model proposed: trimmed, empty and repeated ones out.
pub fn clean(parts: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for p in parts {
        let p = p.split_whitespace().collect::<Vec<_>>().join(" ");
        if p.is_empty() || out.iter().any(|o| o.eq_ignore_ascii_case(&p)) {
            continue;
        }
        out.push(p);
    }
    out
}

/// Decides whether a proposed split is worth Buddies. `limit` is how many
/// this device may run at once (`crate::device::buddy_limit`); `enabled` is
/// the user's setting; `measured` is what the task used so far.
pub fn plan(parts: &[String], limit: usize, enabled: bool, measured: Option<Measured>) -> Verdict {
    if !enabled {
        return Verdict::Alone("Buddies are turned off in Settings. Do the task yourself, one part at a time.".into());
    }
    let parts = clean(parts);
    if parts.len() < MIN_PARTS {
        return Verdict::Alone("One part is not worth Buddies. Do it yourself.".into());
    }
    if parts.len() > MAX_PARTS {
        return Verdict::Alone(format!("That is {} parts; Buddies take at most {MAX_PARTS}. Group them into fewer, larger parts, or do the task yourself.", parts.len()));
    }
    if let Some(long) = parts.iter().find(|p| p.chars().count() > MAX_PART_CHARS) {
        return Verdict::Alone(format!("A part is too long ({} characters); each part should be one short instruction a helper can do alone.", long.chars().count()));
    }
    let at_once = limit.min(MAX_AT_ONCE).min(parts.len());
    if at_once < MIN_PARTS {
        return Verdict::Alone("This device runs one helper at a time, so Buddies would not be faster. Do the task yourself.".into());
    }
    let estimate = estimate(parts.len(), at_once, measured);
    Verdict::Split(Split { parts, at_once, estimate })
}

/// Whether a request looks large enough for Buddies to help: several
/// separate items ("problems 1 to 12", a list of six things). The model
/// decides; this only adds a hint to its prompt.
pub fn looks_large(goal: &str) -> bool {
    let lower = goal.to_ascii_lowercase();
    let numbers: Vec<u64> = lower.split(|c: char| !c.is_ascii_digit()).filter_map(|n| n.parse().ok()).collect();
    let range = lower.contains(" to ") || lower.contains(" through ") || lower.contains('-');
    let span = numbers.windows(2).any(|w| range && w[1] > w[0] && w[1] - w[0] >= 5);
    let items = lower.matches(',').count() + lower.matches(" and ").count();
    span || items >= 5
}

/// "about 3 times", "about 1.6 times".
fn times(n: f64) -> String {
    if (n - n.round()).abs() < 0.05 { format!("{}", n.round() as u64) } else { format!("{n:.1}") }
}

/// "12,000".
pub fn thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// The approval request the user reads before any Buddy starts: (title, detail).
pub fn notice(assistant: &str, split: &Split) -> (String, String) {
    let n = split.parts.len();
    let e = &split.estimate;
    let title = format!("Let {assistant} use {n} Buddies for this task?");
    let basis = if e.measured { "an estimate from this task so far" } else { "a rough estimate, since this task has just started" };
    let total = if e.total < 1.05 { "about the same number of tokens as working alone".to_string() } else { format!("about {} times as many tokens as working alone", times(e.total)) };
    let detail = format!(
        "Buddies are helpers that do parts of the task at the same time. While they work, this task will use your usage about {} times faster. In total it should use {total} ({basis}). Buddies stop on their own after about {} tokens. Say no and {assistant} does it alone.",
        e.faster,
        thousands(e.ceiling)
    );
    (title, detail)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parts(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn buddies_split_rules() {
        let three = parts(&["Do problems 1 to 4", "Do problems 5 to 8", "Do problems 9 to 12"]);
        let Verdict::Split(split) = plan(&three, 3, true, None) else { panic!("three parts on a device that runs three is worth Buddies") };
        assert_eq!((split.parts.len(), split.at_once), (3, 3));
        // The device's limit caps how many think at once; the rest wait.
        let Verdict::Split(split) = plan(&three, 2, true, None) else { panic!() };
        assert_eq!(split.at_once, 2);
        // The cap holds whatever the device allows.
        let many = parts(&["a1", "a2", "a3", "a4", "a5", "a6"]);
        let Verdict::Split(split) = plan(&many, 16, true, None) else { panic!() };
        assert_eq!(split.at_once, MAX_AT_ONCE);
        assert!(matches!(plan(&parts(&["Do it all"]), 3, true, None), Verdict::Alone(_)), "one part is the task itself");
        assert!(matches!(plan(&parts(&["Same part", " same   PART "]), 3, true, None), Verdict::Alone(_)), "repeats count once");
        assert!(matches!(plan(&three, 1, true, None), Verdict::Alone(ref w) if w.contains("one helper at a time")));
        assert!(matches!(plan(&three, 3, false, None), Verdict::Alone(ref w) if w.contains("turned off")));
        let nine: Vec<String> = (1..=9).map(|i| format!("part {i}")).collect();
        assert!(matches!(plan(&nine, 4, true, None), Verdict::Alone(ref w) if w.contains("at most 8")));
        assert!(matches!(plan(&parts(&["x".repeat(700).as_str(), "short"]), 3, true, None), Verdict::Alone(ref w) if w.contains("too long")));
        assert_eq!(clean(&parts(&["  a  b ", "", "A B", "c"])), parts(&["a b", "c"]));
    }

    #[test]
    fn buddies_usage_estimate_comes_from_the_task() {
        // A long task: Flow's turns have grown to 40,000 tokens; a Buddy starts from the 8,000-token prefix.
        let long = Measured { turns: 10, input_tokens: 400_000, output_tokens: 3_000, first_turn_input: 8_000 };
        let e = estimate(3, 3, Some(long));
        assert_eq!(e.faster, 3);
        assert!(e.measured);
        assert!(e.total < 1.0, "Buddies start small, so a long task can use fewer tokens in total: {}", e.total);
        // A short task: Flow's turns are near the prefix size, so Buddies add their own readings.
        let short = Measured { turns: 2, input_tokens: 17_000, output_tokens: 600, first_turn_input: 8_000 };
        let e = estimate(3, 3, Some(short));
        assert!(e.total > 1.0, "{}", e.total);
        assert!(e.ceiling >= e.tokens * 2 && e.ceiling.is_multiple_of(10_000));
        // Grows with the number of parts and the size of a turn.
        assert!(estimate(6, 3, Some(short)).tokens > estimate(3, 3, Some(short)).tokens);
        let rough = estimate(3, 2, None);
        assert!(!rough.measured && rough.faster == 2);
        assert_eq!(thousands(1_234_567), "1,234,567");
        assert_eq!(thousands(400), "400");
    }

    #[test]
    fn buddies_notice_states_the_faster_usage_and_the_estimate() {
        let short = Measured { turns: 2, input_tokens: 17_000, output_tokens: 600, first_turn_input: 8_000 };
        let Verdict::Split(split) = plan(&parts(&["one", "two", "three"]), 3, true, Some(short)) else { panic!() };
        let (title, detail) = notice("Flow", &split);
        assert_eq!(title, "Let Flow use 3 Buddies for this task?");
        assert!(detail.contains("use your usage about 3 times faster"), "{detail}");
        assert!(detail.contains("times as many tokens as working alone (an estimate from this task so far)"), "{detail}");
        assert!(detail.contains(&format!("stop on their own after about {} tokens", thousands(split.estimate.ceiling))));
        assert!(detail.contains("Say no and Flow does it alone"));
        assert!(!detail.contains('\u{2014}'));
        let Verdict::Split(rough) = plan(&parts(&["a", "b"]), 2, true, None) else { panic!() };
        assert!(notice("Flow", &rough).1.contains("a rough estimate"));
    }

    #[test]
    fn buddies_large_task_hint() {
        assert!(looks_large("do problems 1 to 20 on the practice page"));
        assert!(looks_large("Rename these: a, b, c, d, e, f"));
        assert!(!looks_large("do problem 3"));
        assert!(!looks_large("open the tab with the quiz"));
    }
}
