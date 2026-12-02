//! Deterministic fallback that shapes rambling speech into a structured agentic
//! coding task. The engine's language model is tried first; this keeps Code mode
//! useful without it. Mirrors apps/desktop/src/lib/task-shaper.ts.

use crate::edits::remove_fillers;
use crate::token::{capitalize, render, tokenize};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StructuredTask {
    pub goal: String,
    pub context: String,
    pub constraints: Vec<String>,
    pub done_when: Vec<String>,
}

const GOAL: &[&str] = &[
    "i want",
    "i need",
    "we need",
    "can you",
    "could you",
    "please",
    "let's",
    "add ",
    "fix ",
    "build ",
    "make ",
    "create ",
    "refactor ",
    "write ",
    "update ",
    "remove ",
    "rename ",
    "implement ",
];
const CONSTRAINT: &[&str] = &[
    "don't",
    "do not",
    "never",
    "without",
    "must",
    "should not",
    "shouldn't",
    "only",
    "keep ",
    "avoid",
    "make sure",
    "no more than",
    "at most",
];
const DONE: &[&str] = &[
    "done when",
    "when it",
    "so that",
    "until",
    "should pass",
    "tests pass",
    "test passes",
    "is green",
    "works when",
];

fn tidy_sentence(s: &str) -> String {
    let mut t = s
        .trim()
        .trim_matches(|c: char| c == ',' || c == ';')
        .to_string();
    const PREFIXES: [&str; 9] = [
        "so ",
        "okay ",
        "ok ",
        "right ",
        "well ",
        "i want you to ",
        "can you ",
        "could you ",
        "please ",
    ];
    let mut was_request = false;
    while let Some(p) = PREFIXES.iter().find(|p| t.to_lowercase().starts_with(**p)) {
        was_request |= matches!(*p, "can you " | "could you " | "please " | "i want you to ");
        t = t[p.len()..].trim_start_matches([',', ' ']).to_string();
    }
    let mut t = capitalize(t.trim());
    // "Can you add X?" becomes the imperative "Add X."
    if was_request && t.ends_with('?') {
        t.pop();
    }
    if !t.ends_with(['.', '!', '?']) {
        t.push('.');
    }
    t
}

pub fn shape(spoken: &str) -> StructuredTask {
    let cleaned = render(&remove_fillers(tokenize(spoken)).0);
    let mut parts: Vec<String> = Vec::new();
    for sentence in cleaned.split_inclusive(['.', '!', '?']) {
        for piece in sentence.split(" and then ").flat_map(|p| p.split(" also ")) {
            let p = piece.trim();
            if p.len() > 2 {
                parts.push(p.to_string());
            }
        }
    }
    let lower: Vec<String> = parts.iter().map(|p| p.to_lowercase()).collect();
    let goal_idx = lower
        .iter()
        .position(|p| GOAL.iter().any(|g| p.contains(g)))
        .unwrap_or(0);
    let mut task = StructuredTask::default();
    let mut context = Vec::new();
    for (i, p) in parts.iter().enumerate() {
        let l = &lower[i];
        if i == goal_idx {
            task.goal = tidy_sentence(p);
        } else if DONE.iter().any(|d| l.contains(d)) {
            let cut = DONE
                .iter()
                .filter_map(|d| l.find(d).map(|at| at + d.len()))
                .min()
                .unwrap_or(0);
            let rest = if l.contains("done when") {
                &p[cut..]
            } else {
                p.as_str()
            };
            task.done_when.push(tidy_sentence(rest));
        } else if CONSTRAINT.iter().any(|c| l.contains(c)) {
            task.constraints.push(tidy_sentence(p));
        } else {
            context.push(tidy_sentence(p));
        }
    }
    if task.done_when.is_empty() && !task.goal.is_empty() {
        task.done_when
            .push("The change works and existing tests still pass.".into());
    }
    task.context = context.join(" ");
    task
}

pub fn to_prompt(t: &StructuredTask) -> String {
    let mut out = format!("Goal: {}", t.goal);
    if !t.context.is_empty() {
        out.push_str(&format!("\n\nContext: {}", t.context));
    }
    if !t.constraints.is_empty() {
        out.push_str("\n\nConstraints:");
        for c in &t.constraints {
            out.push_str(&format!("\n- {c}"));
        }
    }
    if !t.done_when.is_empty() {
        out.push_str("\n\nDone when:");
        for d in &t.done_when {
            out.push_str(&format!("\n- {d}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapes_rambling_speech() {
        let t = shape(
            "um okay so the profile page is flaky. can you add a retry to fetchProfile. don't touch the auth code. done when the profile tests pass",
        );
        assert_eq!(t.goal, "Add a retry to fetchProfile.");
        assert_eq!(t.context, "The profile page is flaky.");
        assert_eq!(
            t.constraints,
            vec!["Don't touch the auth code.".to_string()]
        );
        assert_eq!(t.done_when, vec!["The profile tests pass.".to_string()]);
        assert!(to_prompt(&t).starts_with("Goal: Add a retry"));
    }
}
