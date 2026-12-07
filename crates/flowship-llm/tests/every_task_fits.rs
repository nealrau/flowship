//! Check 10.5: every task of Flow's model fits, at a realistic size, on every device profile.
//!
//! The owner's rule for idea 10 is that the experience is the same on every device: a lighter device gets
//! lighter models and settings, never a function that fails. A profile caps what one request may take
//! (`request_max`), so this test builds each task the way the app builds it, at the size a person really
//! produces, and asks what the worker would do with it on each device and each choice.
//!
//! The sizes are estimates (`estimate_tokens`: one token for three bytes, at or above the real count),
//! because there is no tokenizer here. The prompts themselves are the real ones: `flowship_llm::run`
//! builds each request, with the real tools list of Agent for the plan.

use flowship_core::agent::planner_tools;
use flowship_core::device::{self as rules, Preference, SpeechNeed, System, fixtures};
use flowship_llm::{Admission, Answer, Generate, Generator, TaskError, admit, run};
use serde_json::{Value, json};

/// Records the request a task makes instead of answering it.
struct Recorder(Option<Generate>);

impl Generator for Recorder {
    fn generate(&mut self, request: &Generate) -> Result<Answer, TaskError> {
        self.0 = Some(request.clone());
        Err(TaskError::new("recorded", "only the size was wanted"))
    }
}

fn request_of(method: &str, params: &Value) -> Generate {
    let mut recorder = Recorder(None);
    let _ = run(&mut recorder, method, params);
    recorder.0.unwrap_or_else(|| panic!("{method} made no request"))
}

const WORDS: [&str; 40] = [
    "so",
    "the",
    "quarterly",
    "numbers",
    "look",
    "fine",
    "but",
    "we",
    "should",
    "double",
    "check",
    "the",
    "churn",
    "figure",
    "before",
    "sending",
    "the",
    "draft",
    "to",
    "marcus",
    "and",
    "ask",
    "whether",
    "the",
    "launch",
    "can",
    "move",
    "to",
    "the",
    "fifteenth",
    "because",
    "customers",
    "need",
    "a",
    "week",
    "of",
    "notice",
    "and",
    "the",
    "budget",
];

/// Made-up English of about `words` words (nothing real).
fn prose(words: usize) -> String {
    (0..words).map(|i| WORDS[(i * 7 + i / 40) % WORDS.len()]).collect::<Vec<_>>().join(" ")
}

/// About `chars` characters of made-up English.
fn prose_of(chars: usize) -> String {
    let mut text = prose(chars / 4);
    while text.len() < chars {
        text.push_str(" and then more");
    }
    text.truncate(chars);
    text
}

/// The catalog's tools in the engine's format, as `agent/plan.rs` (`engine_tools`) builds them.
fn engine_tools(windows: bool) -> Vec<Value> {
    planner_tools()
        .filter(|t| if windows { t.windows } else { t.macos })
        .filter_map(|t| {
            let parameters: Value = serde_json::from_str(t.parameters).ok()?;
            Some(json!({ "name": t.name, "description": t.description, "parameters": parameters }))
        })
        .collect()
}

/// The four tasks at a realistic size, as the app asks for them.
fn tasks(system: System) -> Vec<(&'static str, Generate)> {
    let windows = system == System::Windows;
    // A dictation of 10 minutes: about 150 words a minute. The 30 names are the most the app sends.
    let names: Vec<String> = (0..30).map(|i| format!("Name{i:02}Smith")).collect();
    let polish = request_of("llm.polish", &json!({ "text": prose(1_500), "names": names, "tone": "formal", "appName": "Mail" }));
    // A selection of three pages (about 9,000 characters) and a spoken instruction.
    let edit = request_of("llm.edit", &json!({ "instruction": "make this shorter and friendlier, keep every name and number", "selection": prose_of(9_000), "appName": "Pages" }));
    // A long spoken request (the app refuses more than 2,000 characters), with the context the app builds for it.
    let known: Vec<String> =
        (0..10).map(|i| format!("Name{i:02} Smith is a contact on this Mac, with an email address at example.com, a phone number and a note about the team she works on.")).collect();
    let folders: Vec<String> = (0..5).map(|i| format!("~/Documents/Projects/Client{i}/Deliverables")).collect();
    let plan = request_of(
        "llm.plan",
        &json!({
            "request": prose_of(2_000),
            "tools": engine_tools(windows),
            "context": {
                "defaultBrowser": "Google Chrome",
                "frontmostApp": "Safari",
                "approvedFolders": folders,
                "known": known,
                "extra": "The computer runs macOS. A later step can use an earlier step's result: write {default_browser} for the default browser's name, \
                          and {recommendation.url} or {recommendation.name} for the extension that knowledge.extensions picked. \
                          Never install anything directly: use handoff.install so the user clicks Install.",
            },
            "maxSteps": 8,
        }),
    );
    // A Code task spoken for about three minutes.
    let shape = request_of("llm.shapeTask", &json!({ "spoken": prose_of(3_000) }));
    vec![("a polish of a 10-minute dictation", polish), ("a voice edit of a three-page selection", edit), ("an Agent plan with the real tools and a long request", plan), ("a shaped Code task", shape)]
}

#[test]
fn every_task_fits_every_profile_at_a_realistic_size() {
    let mut cases = 0;
    let mut problems = Vec::new();
    for (device, specs) in fixtures::devices() {
        for preference in Preference::ALL {
            let profile = rules::profile(&specs, preference, SpeechNeed::English);
            for (task, request) in tasks(specs.system) {
                let wanted = request.tokens_estimate();
                // The worker must run it, however long: a lighter device is slower with it, never refused.
                let admission = admit(wanted, profile.request_max);
                if admission == Admission::TooLong {
                    problems.push(format!("{device}, {preference:?}: {task} needs about {wanted} tokens, and this profile refuses any request over {}", profile.request_max));
                }
                // And the memory of that moment (the kept context let go, for a request over the limit) is inside the
                // share the profile holds it to.
                let (mb, allowed) = (profile.request_mb(wanted), profile.budget_for(wanted));
                if mb > allowed {
                    problems.push(format!("{device}, {preference:?}: {task} ({admission:?}, about {wanted} tokens) takes {mb} MB, over the {allowed} MB this profile allows for it"));
                }
                cases += 1;
            }
        }
    }
    assert_eq!(cases, fixtures::devices().len() * 3 * 4);
    assert!(problems.is_empty(), "{} of {cases} cases do not fit:\n{}", problems.len(), problems.join("\n"));
}

#[test]
fn a_request_over_the_profiles_limit_runs_alone_on_the_smaller_devices() {
    // The profile's limit decides how the worker runs a task, not whether: the 8 GB Mac's limit is 4,096 tokens.
    let neo = rules::profile(&fixtures::devices()[0].1, Preference::Balanced, SpeechNeed::English);
    assert_eq!(neo.request_max, 4_096);
    let by_task: Vec<(&str, Admission)> = tasks(System::MacOs).into_iter().map(|(task, request)| (task, admit(request.tokens_estimate(), neo.request_max))).collect();
    assert_eq!(by_task[0].1, Admission::Alone, "the polish of a 10-minute dictation");
    assert_eq!(by_task[1].1, Admission::Alone, "the voice edit of three pages");
    assert_eq!(by_task[3].1, Admission::Normal, "a shaped Code task fits the limit");
    // The smallest limit of any profile, Windows with 8 GB on the longest battery: even a plan is handled alone, never refused.
    let smallest = rules::profile(&fixtures::devices()[4].1, Preference::Battery, SpeechNeed::English);
    assert_eq!(smallest.request_max, 2_048);
    assert!(tasks(System::Windows).iter().all(|(_, request)| admit(request.tokens_estimate(), smallest.request_max) != Admission::TooLong));
}

#[test]
fn a_selection_too_big_for_any_device_is_refused_with_advice() {
    // The check can fail: a selection of about 50 pages is over the worker's own limit of 16,384 tokens on every profile.
    let request = request_of("llm.edit", &json!({ "instruction": "shorter", "selection": prose_of(150_000) }));
    for (device, specs) in fixtures::devices() {
        for preference in Preference::ALL {
            let profile = rules::profile(&specs, preference, SpeechNeed::English);
            assert_eq!(admit(request.tokens_estimate(), profile.request_max), Admission::TooLong, "{device}, {preference:?}");
        }
    }
}

#[test]
fn the_workers_limit_is_the_ones_the_rules_use() {
    assert_eq!(flowship_llm::MAX_REQUEST_TOKENS, rules::MAX_REQUEST_TOKENS);
}

#[test]
fn the_sizes_are_realistic() {
    // The test is only worth something if the tasks are as big as real ones. Printed with --nocapture.
    let mac = tasks(System::MacOs);
    for (task, request) in &mac {
        println!(
            "{task}: about {} tokens ({} characters of instructions and request, room for {} tokens of answer)",
            request.tokens_estimate(),
            request.system.len() + request.user.len(),
            request.max_tokens
        );
    }
    let [polish, edit, plan, shape] = [&mac[0].1, &mac[1].1, &mac[2].1, &mac[3].1];
    assert!(polish.user.len() > 8_000, "10 minutes of talking is about 1,500 words, over 8,000 characters");
    assert!(edit.user.len() > 9_000);
    assert!(plan.user.contains("system.default_browser") && plan.user.contains("open.url"), "the real tools list is in the prompt");
    assert!(plan.tokens_estimate() > 3_400, "the tools list and the room for the answer alone take about 3,400 tokens");
    assert!(shape.user.len() > 3_000);
}
