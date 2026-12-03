//! tools/list: names, titles, factual descriptions, valid schemas, explicit
//! annotations, and example results that match each outputSchema.
#![cfg(unix)]

mod support;

use flowship_mcp::schema;
use serde_json::{Value, json};
use support::*;

const NAMES: [&str; 15] = [
    "status",
    "screen",
    "find",
    "press",
    "type",
    "set_value",
    "key",
    "scroll",
    "menu",
    "open",
    "tabs",
    "look",
    "point",
    "say",
    "log",
];
const READ_ONLY: [&str; 5] = ["status", "screen", "find", "look", "log"];
const NOT_DESTRUCTIVE: [&str; 5] = ["scroll", "open", "tabs", "point", "say"];

fn listed_tools() -> Vec<Value> {
    let mut mcp = Mcp::start(config(&temp_socket("none")));
    mcp.init_legacy("2025-11-25");
    let r = mcp.request(1, "tools/list", json!({}));
    mcp.close().unwrap();
    r["result"]["tools"].as_array().expect("tools").clone()
}

#[test]
fn names_follow_the_mcp_rules_and_stay_short() {
    let tools = listed_tools();
    let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(names, NAMES, "deterministic order, no flow_ prefix");
    for name in names {
        assert!(!name.is_empty() && name.len() <= 64, "{name}");
        assert!(
            name.chars()
                .all(|c| c.is_ascii_alphanumeric() || "_-.".contains(c)),
            "{name}"
        );
    }
}

#[test]
fn descriptions_are_factual() {
    let tools = listed_tools();
    for t in &tools {
        let name = t["name"].as_str().unwrap();
        let title = t["title"].as_str().unwrap();
        assert!(!title.is_empty());
        assert_eq!(t["annotations"]["title"], t["title"], "{name}");
        let description = t["description"].as_str().unwrap();
        assert!(description.len() > 60, "{name}");
        let lower = format!(" {} ", description.to_lowercase());
        for imperative in [
            " you ",
            " your ",
            "you'",
            "always use",
            "never try",
            "make sure",
            "be sure",
            " please ",
            "call this",
            "use this tool",
        ] {
            assert!(
                !lower.contains(imperative),
                "{name} tells the model what to do: {imperative:?}"
            );
        }
        assert!(!description.contains('\u{2014}'), "{name} has an em dash");
    }
    let mut mcp = Mcp::start(config(&temp_socket("none")));
    let init = mcp.init_legacy("2025-11-25");
    mcp.close().unwrap();
    let instructions = init["result"]["instructions"]
        .as_str()
        .unwrap()
        .to_lowercase();
    assert!(!instructions.contains(" you "), "{instructions}");
    assert!(
        instructions.len() <= 600,
        "keep the instructions short: {}",
        instructions.len()
    );
}

#[test]
fn schemas_are_valid_and_examples_match() {
    for t in listed_tools() {
        let name = t["name"].as_str().unwrap();
        let input = &t["inputSchema"];
        schema::check(input).unwrap_or_else(|e| panic!("{name} input: {e}"));
        assert_eq!(input["type"], "object", "{name}");
        assert_eq!(input["additionalProperties"], false, "{name}");
        assert!(
            input.get("anyOf").is_none() && input.get("oneOf").is_none(),
            "{name}: keep schemas plain"
        );
        schema::validate(input, &sample_args(name)).unwrap_or_else(|e| panic!("{name} args: {e}"));

        let output = &t["outputSchema"];
        schema::check(output).unwrap_or_else(|e| panic!("{name} output: {e}"));
        assert_eq!(output["type"], "object", "{name}");
        assert!(
            output["properties"]["verdict"].is_object(),
            "{name} reports the verdict"
        );
        let mut example = sample_result(name);
        if name == "look" {
            example["image"].as_object_mut().unwrap().remove("data");
        }
        schema::validate(output, &example).unwrap_or_else(|e| panic!("{name} result: {e}"));
    }
}

#[test]
fn annotations_are_explicit() {
    for t in listed_tools() {
        let name = t["name"].as_str().unwrap();
        let a = &t["annotations"];
        for hint in [
            "readOnlyHint",
            "destructiveHint",
            "idempotentHint",
            "openWorldHint",
        ] {
            assert!(a[hint].is_boolean(), "{name} {hint}");
        }
        if READ_ONLY.contains(&name) {
            assert_eq!(a["readOnlyHint"], true, "{name}");
            assert_eq!(a["destructiveHint"], false, "{name}");
            assert_eq!(a["openWorldHint"], false, "{name}");
        } else {
            assert_eq!(a["readOnlyHint"], false, "{name}");
            assert_eq!(
                a["destructiveHint"],
                !NOT_DESTRUCTIVE.contains(&name),
                "{name}"
            );
        }
    }
}

#[test]
fn modern_and_legacy_lists_match() {
    let legacy = listed_tools();
    let mut mcp = Mcp::start(config(&temp_socket("none")));
    let r = mcp.request(1, "tools/list", json!({ "_meta": modern_meta() }));
    mcp.close().unwrap();
    assert_eq!(r["result"]["tools"].as_array().unwrap(), &legacy);
}
