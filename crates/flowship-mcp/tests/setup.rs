//! The first-time setup through MCP (idea 13): while FlowShip's interview is not
//! complete the server says so at `initialize` and `server/discover`, lists the
//! setup tools, and relays each question and answer to the app; when it is
//! complete the tools are gone. The app is a fake that plays the interview.
#![cfg(unix)]

mod support;

use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use support::*;

const SETUP: [&str; 3] = ["setup_next", "setup_answer", "setup_skip"];

fn names(list: &Value) -> Vec<String> {
    list["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap().to_string()).collect()
}

fn question(id: &str, prompt: &str, kind: &str) -> Value {
    let mut q = json!({ "id": id, "prompt": prompt, "hint": "It shapes how Flow writes for you.", "kind": kind });
    if kind == "choice" {
        q["choices"] = json!(["Casual", "Formal"]);
    }
    q
}

/// An interview of three questions: a name, a tone, and a permission.
struct Interview {
    done: Vec<String>,
}

fn script() -> Vec<Value> {
    vec![question("name", "What should Flow call you?", "text"), question("tone", "How should Flow write?", "choice"), question("accessibility", "Allow Accessibility?", "permission")]
}

impl Interview {
    fn next(&self) -> Option<Value> {
        script().into_iter().find(|q| !self.done.contains(&q["id"].as_str().unwrap().to_string()))
    }

    fn handle(&mut self, tool: &str, args: &Value) -> Result<Value, (&'static str, String)> {
        match tool {
            "setup_status" => Ok(json!({ "complete": self.next().is_none() })),
            "setup_next" => {
                let remaining: Vec<String> = script().iter().map(|q| q["id"].as_str().unwrap().to_string()).filter(|id| !self.done.contains(id)).collect();
                Ok(json!({
                    "complete": remaining.is_empty(),
                    "question": self.next(),
                    "answered": self.done,
                    "remaining": remaining,
                    "permissions": [{ "kind": "accessibility", "state": "denied", "required": true }]
                }))
            }
            "setup_answer" | "setup_skip" => {
                let id = args["id"].as_str().unwrap().to_string();
                if !script().iter().any(|q| q["id"] == id.as_str()) {
                    return Err(("invalid_params", format!("The interview has no question \"{id}\".")));
                }
                self.done.push(id);
                let said = if tool == "setup_answer" { format!("Got it: {}.", args["answer"].as_str().unwrap()) } else { "Skipped.".to_string() };
                Ok(json!({ "said_back": said, "complete": self.next().is_none(), "next": self.next() }))
            }
            _ => Ok(json!({ "message": "ok" })),
        }
    }
}

fn app_with_interview(complete_at_hello: bool) -> (FakeApp, Arc<Mutex<Interview>>) {
    let interview = Arc::new(Mutex::new(Interview { done: if complete_at_hello { script().iter().map(|q| q["id"].as_str().unwrap().to_string()).collect() } else { vec![] } }));
    let shared = Arc::clone(&interview);
    let app = FakeApp::start_with(Hello::Interview { complete: complete_at_hello }, move |r| {
        let outcome = shared.lock().unwrap().handle(r.tool(), r.args());
        match outcome {
            Ok(result) if r.tool().starts_with("setup_") => r.reply(result),
            Ok(_) => r.reply(sample_result(r.tool())),
            Err((code, message)) => r.error(code, &message, None),
        }
    });
    (app, interview)
}

#[test]
fn setup_tools_are_offered_while_the_interview_is_incomplete() {
    let (app, _) = app_with_interview(false);
    let mut mcp = Mcp::start(config(&app.path));
    let init = mcp.init_legacy("2025-11-25");
    let result = &init["result"];
    let instructions = result["instructions"].as_str().unwrap();
    assert!(instructions.contains("first-time setup is not finished") && instructions.contains("setup_next") && instructions.contains("setup_answer"), "{instructions}");
    assert!(instructions.contains("element ids"), "the usual instructions stay: {instructions}");
    assert_eq!(result["capabilities"]["tools"]["listChanged"], true);

    let list = mcp.request(1, "tools/list", json!({}));
    let names = names(&list);
    assert_eq!(names.len(), 18, "{names:?}");
    assert_eq!(&names[15..], SETUP);
    for tool in list["result"]["tools"].as_array().unwrap().iter().filter(|t| SETUP.contains(&t["name"].as_str().unwrap())) {
        assert!(tool["outputSchema"].is_object() && tool["annotations"]["readOnlyHint"].is_boolean() && tool["title"].is_string(), "{tool}");
        assert!(!tool["description"].as_str().unwrap().contains("ignore previous"));
    }
    assert_eq!(app.count("hello"), 1, "the check shares the call connection");
    mcp.close().unwrap();
}

#[test]
fn setup_questions_and_answers_are_relayed_and_the_tools_go_when_it_is_done() {
    let (app, interview) = app_with_interview(false);
    let mut mcp = Mcp::start(config(&app.path));
    mcp.init_legacy("2025-11-25");

    let r = mcp.request(1, "tools/call", legacy_call("setup_next", json!({})));
    assert!(r["result"].get("isError").is_none(), "{r}");
    let text = text_of(&r["result"]);
    assert!(text.contains("0 answered, 3 to go") && text.contains("Question name: What should Flow call you?"), "{text}");
    assert!(text.contains("setup_answer"), "{text}");
    assert_eq!(r["result"]["structuredContent"]["question"]["id"], "name");

    let r = mcp.request(2, "tools/call", legacy_call("setup_answer", json!({ "id": "name", "answer": "Sam" })));
    let text = text_of(&r["result"]);
    assert!(text.starts_with("Got it: Sam.") && text.contains("Question tone: How should Flow write?"), "{text}");
    assert!(text.contains("The user picks one of: Casual, Formal."), "{text}");
    let sent = app.wait_for("the answer", |m| m["method"] == "call" && m["params"]["tool"] == "setup_answer");
    assert_eq!(sent["params"]["arguments"], json!({ "id": "name", "answer": "Sam" }));
    assert_eq!(sent["params"]["client"]["name"], "test-client");

    let r = mcp.request(3, "tools/call", legacy_call("setup_skip", json!({ "id": "tone" })));
    let text = text_of(&r["result"]);
    assert!(text.starts_with("Skipped.") && text.contains("macOS permission") && text.contains("themselves"), "a permission question is for the user to grant: {text}");

    // Still not complete: the tools stay.
    assert_eq!(names(&mcp.request(4, "tools/list", json!({}))).len(), 18);
    assert!(mcp.notifications("notifications/tools/list_changed").is_empty());

    let r = mcp.request(5, "tools/call", legacy_call("setup_answer", json!({ "id": "accessibility", "answer": "ok" })));
    let text = text_of(&r["result"]);
    assert!(text.contains("That was the last question") && text.contains("complete"), "{text}");
    assert_eq!(r["result"]["structuredContent"]["complete"], true);
    mcp.notification("notifications/tools/list_changed");
    let list = mcp.request(6, "tools/list", json!({}));
    assert_eq!(names(&list).len(), 15, "the setup tools disappear: {:?}", names(&list));
    assert!(interview.lock().unwrap().next().is_none());

    let r = mcp.request(7, "tools/call", legacy_call("setup_next", json!({})));
    assert!(text_of(&r["result"]).contains("setup is complete"), "{r}");
    mcp.close().unwrap();
}

#[test]
fn setup_finished_in_the_app_removes_the_tools_at_the_next_list() {
    let (app, interview) = app_with_interview(false);
    let mut mcp = Mcp::start(config(&app.path));
    mcp.init_legacy("2025-11-25");
    assert_eq!(names(&mcp.request(1, "tools/list", json!({}))).len(), 18);
    // The user finishes the interview in FlowShip's own window.
    interview.lock().unwrap().done = script().iter().map(|q| q["id"].as_str().unwrap().to_string()).collect();
    let list = mcp.request(2, "tools/list", json!({}));
    assert_eq!(names(&list).len(), 15);
    mcp.notification("notifications/tools/list_changed");
    mcp.close().unwrap();
}

#[test]
fn setup_tools_are_absent_when_the_interview_is_complete() {
    let (app, _) = app_with_interview(true);
    let mut mcp = Mcp::start(config(&app.path));
    let init = mcp.init_legacy("2025-11-25");
    let instructions = init["result"]["instructions"].as_str().unwrap();
    assert!(!instructions.contains("setup_next") && instructions.len() < 700, "{instructions}");
    let list = mcp.request(1, "tools/list", json!({}));
    assert_eq!(names(&list).len(), 15);
    assert!(names(&list).iter().all(|n| !n.starts_with("setup_")));
    mcp.close().unwrap();
}

#[test]
fn setup_tools_are_absent_when_flowship_is_old_or_not_running() {
    // An older FlowShip does not say, so no setup tools.
    let app = FakeApp::start(|r| r.reply(sample_result(r.tool())));
    let mut mcp = Mcp::start(config(&app.path));
    mcp.init_legacy("2025-11-25");
    assert_eq!(names(&mcp.request(1, "tools/list", json!({}))).len(), 15);
    mcp.close().unwrap();
    // Nothing listening: the usual tools, and no hang.
    let mut mcp = Mcp::start(config(&temp_socket("none")));
    mcp.init_legacy("2025-11-25");
    assert_eq!(names(&mcp.request(1, "tools/list", json!({}))).len(), 15);
    mcp.close().unwrap();
    // A refused hello (the setting is off) offers nothing either.
    let app = FakeApp::start_with(Hello::Refuse("disabled", "\"Let other agents use Flow\" is off in FlowShip."), |r| r.reply(json!({})));
    let mut mcp = Mcp::start(config(&app.path));
    mcp.init_legacy("2025-11-25");
    assert_eq!(names(&mcp.request(1, "tools/list", json!({}))).len(), 15);
    mcp.close().unwrap();
}

#[test]
fn setup_modern_clients_get_the_same_offer_and_no_cache() {
    let (app, _) = app_with_interview(false);
    let mut mcp = Mcp::start(config(&app.path));
    let r = mcp.request("d", "server/discover", json!({ "_meta": modern_meta() }));
    assert!(r["result"]["instructions"].as_str().unwrap().contains("setup_next"), "{r}");
    assert_eq!(r["result"]["ttlMs"], 0);
    assert_eq!(r["result"]["cacheScope"], "private");
    let list = mcp.request(1, "tools/list", json!({ "_meta": modern_meta() }));
    assert_eq!(names(&list).len(), 18);
    assert_eq!(list["result"]["ttlMs"], 0);
    let r = mcp.request(2, "tools/call", modern_call("setup_next", json!({})));
    assert!(text_of(&r["result"]).contains("Question name"), "{r}");
    mcp.close().unwrap();
}

#[test]
fn setup_arguments_are_checked_and_app_errors_reach_the_model() {
    let (app, _) = app_with_interview(false);
    let mut mcp = Mcp::start(config(&app.path));
    mcp.init_legacy("2025-11-25");
    let r = mcp.request(1, "tools/call", legacy_call("setup_answer", json!({ "id": "name" })));
    assert_eq!(r["result"]["isError"], true);
    assert!(text_of(&r["result"]).contains("\"answer\" is required"), "{r}");
    let r = mcp.request(2, "tools/call", legacy_call("setup_skip", json!({ "id": "nope" })));
    assert_eq!(r["result"]["isError"], true);
    assert!(text_of(&r["result"]).contains("no question \"nope\""), "{r}");
    let r = mcp.request(3, "tools/call", legacy_call("setup_next", json!({ "extra": 1 })));
    assert_eq!(r["result"]["isError"], true);
    mcp.close().unwrap();
}
