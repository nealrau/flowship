//! Tool calls relayed to a fake FlowShip app over the Unix socket: round trips,
//! image content, approval waits with progress, timeouts, the app not running,
//! refusals, cancellation, errors, reconnection, concurrency, and shutdown.
#![cfg(unix)]

mod support;

use serde_json::{Value, json};
use std::thread;
use std::time::{Duration, Instant};
use support::*;

#[test]
fn a_call_carries_client_tool_and_arguments() {
    let app = FakeApp::start(|r| {
        r.reply_with(
            sample_result(r.tool()),
            verdict(
                "run",
                "An ordinary press: nothing is sent, bought, or deleted.",
                None,
            ),
        )
    });
    let mut mcp = Mcp::start(config(&app.path));
    mcp.init_legacy("2025-11-25");

    let r = mcp.request(
        7,
        "tools/call",
        legacy_call("press", json!({ "element": "e2" })),
    );
    let result = &r["result"];
    assert!(result.get("isError").is_none(), "{r}");
    // The action's message, then what changed on screen.
    assert_eq!(text_of(result), "Did press.\nWhat changed on screen:\n+ status: Correct!");
    assert_eq!(result["structuredContent"]["message"], "Did press.");
    assert_eq!(result["structuredContent"]["verdict"]["decision"], "run");

    let hello = app.wait_for("hello", |m| m["method"] == "hello");
    assert_eq!(hello["params"]["protocolVersion"], 1);
    assert_eq!(hello["params"]["bridge"]["name"], "flowship-mcp");
    assert_eq!(hello["params"]["client"]["name"], "test-client");
    assert_eq!(hello["params"]["client"]["displayName"], "Test Client");
    assert_eq!(hello["params"]["client"]["version"], "9.9");
    assert_eq!(hello["params"]["mcpProtocolVersion"], "2025-11-25");
    let call = app.wait_for("call", |m| m["method"] == "call");
    assert_eq!(call["params"]["tool"], "press");
    assert_eq!(call["params"]["arguments"], json!({ "element": "e2" }));
    assert_eq!(call["params"]["client"]["name"], "test-client");
    assert!(call["id"].as_u64().unwrap() > hello["id"].as_u64().unwrap());

    // The outline reaches the model as compact text, the full data as structuredContent.
    let r = mcp.request(8, "tools/call", legacy_call("screen", json!({})));
    let text = text_of(&r["result"]);
    assert!(
        text.starts_with(
            "TextEdit (com.apple.TextEdit), window \"Notes.txt\". 3 elements. Focused: e3."
        ),
        "{text}"
    );
    assert!(
        text.contains("\n  e2 button \"Save\" [10,20 80x24] press"),
        "{text}"
    );
    assert!(
        text.contains("e3 text area = \"Hello\" [10,60 780x500] (focused) set_value,type,scroll"),
        "{text}"
    );
    assert_eq!(
        r["result"]["structuredContent"]["elements"]
            .as_array()
            .unwrap()
            .len(),
        3
    );

    let r = mcp.request(9, "tools/call", legacy_call("status", json!({})));
    let text = text_of(&r["result"]);
    assert!(
        text.contains("FlowShip 0.1.0: \"Let other agents use Flow\" is on."),
        "{text}"
    );
    assert!(
        text.contains("Screen Recording: not granted. look is unavailable"),
        "{text}"
    );

    assert_eq!(app.count("hello"), 1, "calls share one connection");
    mcp.close().unwrap();
}

#[test]
fn a_modern_client_is_named_from_meta() {
    let app = FakeApp::start_with(Hello::Ask, |r| {
        r.event(
            "waiting",
            json!({ "reason": "Modern Client wants to use Flow." }),
        );
        thread::sleep(Duration::from_millis(150));
        r.reply(sample_result(r.tool()));
    });
    let mut mcp = Mcp::start(config(&app.path));
    let r = mcp.request(
        "m-1",
        "tools/call",
        modern_call("find", json!({ "text": "Save" })),
    );
    assert_eq!(r["result"]["resultType"], "complete");
    assert!(
        text_of(&r["result"]).starts_with("1 match in TextEdit:"),
        "{r}"
    );
    let hello = app.wait_for("hello", |m| m["method"] == "hello");
    assert_eq!(hello["params"]["client"]["displayName"], "Modern Client");
    assert_eq!(hello["params"]["mcpProtocolVersion"], "2026-07-28");
    mcp.close().unwrap();
}

#[test]
fn look_returns_image_content() {
    let app = FakeApp::start(|r| r.reply(sample_result(r.tool())));
    let mut mcp = Mcp::start(config(&app.path));
    mcp.init_legacy("2025-06-18");
    let r = mcp.request(1, "tools/call", legacy_call("look", json!({ "ocr": true })));
    let result = &r["result"];
    let content = result["content"].as_array().unwrap();
    let image = content
        .iter()
        .find(|b| b["type"] == "image")
        .expect("an image block");
    assert_eq!(image["mimeType"], "image/png");
    assert_eq!(image["data"], TINY_PNG_BASE64);
    let text = text_of(result);
    assert!(
        text.contains("a 400x300 image/png of the area [0,25 800x600]"),
        "{text}"
    );
    assert!(
        text.contains("One image pixel is 2 screen points."),
        "{text}"
    );
    assert!(text.contains("\"Hello\" [12,40 60x18]"), "{text}");
    let structured = &result["structuredContent"];
    assert!(
        structured["image"].get("data").is_none(),
        "image bytes stay out of structuredContent"
    );
    assert_eq!(structured["image"]["width"], 400);
    assert_eq!(structured["ocr"][0]["text"], "Hello");
    mcp.close().unwrap();
}

#[test]
fn waiting_for_the_user_sends_progress_and_extends_the_timeout() {
    let app = FakeApp::start(|r| {
        r.event("waiting", json!({ "reason": "Pressing \"Send\" sends a message, so Flow checks with you first." }));
        thread::sleep(Duration::from_millis(700));
        r.reply_with(
            json!({ "message": "Pressed \"Send\" in Mail.", "screen_changed": true }),
            verdict(
                "pause",
                "Pressing \"Send\" sends a message, so Flow checks with you first.",
                Some("approved"),
            ),
        );
    });
    let mut cfg = config(&app.path);
    cfg.call_timeout = Duration::from_millis(300);
    cfg.progress_interval = Duration::from_millis(100);
    let mut mcp = Mcp::start(cfg);
    mcp.init_legacy("2025-11-25");
    let params = json!({ "name": "press", "arguments": { "element": "e5" }, "_meta": { "progressToken": "tok-1" } });
    let r = mcp.request(9, "tools/call", params);
    let result = &r["result"];
    assert!(
        result.get("isError").is_none(),
        "the wait outlasted the 300 ms call timeout: {r}"
    );
    let text = text_of(result);
    assert!(text.contains("Pressed \"Send\" in Mail."), "{text}");
    assert!(text.contains("earlier element ids have expired"), "{text}");
    assert!(
        text.contains("The user approved this in FlowShip."),
        "{text}"
    );
    assert_eq!(result["structuredContent"]["verdict"]["answer"], "approved");

    let progress = mcp.notifications("notifications/progress");
    assert!(
        progress.len() >= 3,
        "a first report plus heartbeats: {progress:?}"
    );
    let values: Vec<f64> = progress
        .iter()
        .map(|p| p["params"]["progress"].as_f64().unwrap())
        .collect();
    assert!(
        values.windows(2).all(|w| w[1] > w[0]),
        "progress increases: {values:?}"
    );
    for p in &progress {
        assert_eq!(p["params"]["progressToken"], "tok-1");
        let message = p["params"]["message"].as_str().unwrap();
        assert!(
            message.starts_with("Waiting for the user's OK in FlowShip: Pressing"),
            "{message}"
        );
    }
    mcp.close().unwrap();
}

#[test]
fn no_progress_without_a_token() {
    let app = FakeApp::start(|r| {
        r.event("waiting", json!({ "reason": "Needs an OK." }));
        thread::sleep(Duration::from_millis(300));
        r.reply(sample_result(r.tool()));
    });
    let mut mcp = Mcp::start(config(&app.path));
    mcp.init_legacy("2025-11-25");
    let r = mcp.request(
        1,
        "tools/call",
        legacy_call("press", json!({ "element": "e1" })),
    );
    assert!(r["result"].get("isError").is_none());
    assert!(mcp.notifications("notifications/progress").is_empty());
    mcp.close().unwrap();
}

#[test]
fn an_unanswered_approval_times_out_and_is_cancelled() {
    let app = FakeApp::start(|r| {
        r.event(
            "waiting",
            json!({ "reason": "Deleting is hard to take back." }),
        )
    });
    let mut cfg = config(&app.path);
    cfg.approval_timeout = Duration::from_millis(300);
    let mut mcp = Mcp::start(cfg);
    mcp.init_legacy("2025-11-25");
    let started = Instant::now();
    let r = mcp.request(
        3,
        "tools/call",
        legacy_call("press", json!({ "element": "e9" })),
    );
    assert_eq!(r["result"]["isError"], true);
    let text = text_of(&r["result"]);
    assert_eq!(
        text,
        "Nobody answered in FlowShip within 300 ms, so the action did not run."
    );
    assert!(started.elapsed() < Duration::from_secs(4));
    let call = app.wait_for("call", |m| m["method"] == "call");
    let cancel = app.wait_for("cancel", |m| m["method"] == "cancel");
    assert_eq!(cancel["params"]["id"], call["id"]);
    assert!(cancel.get("id").is_none(), "cancel is a notification");
    mcp.close().unwrap();
}

#[test]
fn a_silent_app_times_out() {
    let app = FakeApp::start(|_r| {});
    let mut cfg = config(&app.path);
    cfg.call_timeout = Duration::from_millis(300);
    let mut mcp = Mcp::start(cfg);
    mcp.init_legacy("2025-11-25");
    let r = mcp.request(1, "tools/call", legacy_call("screen", json!({})));
    assert_eq!(r["result"]["isError"], true);
    assert!(text_of(&r["result"]).starts_with("FlowShip did not answer within 300 ms"));
    app.wait_for("cancel", |m| m["method"] == "cancel");
    mcp.close().unwrap();
}

#[test]
fn every_tool_says_when_flowship_is_not_running() {
    let path = temp_socket("gone");
    let mut mcp = Mcp::start(config(&path));
    mcp.init_legacy("2025-11-25");
    let expect = "FlowShip is not running, or \"Let other agents use Flow\" is off. Ask the user to open FlowShip and turn on \"Let other agents use Flow\"";
    for (i, tool) in ["status", "screen", "press"].iter().enumerate() {
        let args = support::sample_args(tool);
        let r = mcp.request(i, "tools/call", legacy_call(tool, args));
        assert_eq!(r["result"]["isError"], true, "{tool}");
        assert!(text_of(&r["result"]).starts_with(expect), "{tool}: {r}");
    }
    // A socket file left behind by a crash reads the same.
    drop(std::os::unix::net::UnixListener::bind(&path).unwrap());
    assert!(path.exists());
    let r = mcp.request(10, "tools/call", legacy_call("status", json!({})));
    assert!(text_of(&r["result"]).starts_with(expect), "{r}");
    std::fs::remove_file(&path).unwrap();
    // And in the stateless era.
    let r = mcp.request(11, "tools/call", modern_call("status", json!({})));
    assert_eq!(r["result"]["isError"], true);
    assert_eq!(r["result"]["resultType"], "complete");
    assert!(text_of(&r["result"]).starts_with(expect));
    mcp.close().unwrap();
}

#[test]
fn refusals_at_hello_explain_what_to_do() {
    let app = FakeApp::start_with(
        Hello::Refuse(
            "client_denied",
            "The user has not allowed Test Client to use Flow.",
        ),
        |_r| {},
    );
    let mut mcp = Mcp::start(config(&app.path));
    mcp.init_legacy("2025-11-25");
    let r = mcp.request(1, "tools/call", legacy_call("status", json!({})));
    assert_eq!(r["result"]["isError"], true);
    assert_eq!(
        text_of(&r["result"]),
        "The user has not allowed Test Client to use Flow.",
        "the bridge's note repeats nothing"
    );
    mcp.close().unwrap();

    let app = FakeApp::start_with(
        Hello::Refuse("disabled", "Other agents are turned off."),
        |_r| {},
    );
    let mut mcp = Mcp::start(config(&app.path));
    mcp.init_legacy("2025-11-25");
    let r = mcp.request(1, "tools/call", legacy_call("status", json!({})));
    let text = text_of(&r["result"]);
    assert!(
        text.starts_with("Other agents are turned off. \"Let other agents use Flow\" is off."),
        "{text}"
    );
    mcp.close().unwrap();
}

#[test]
fn cancelling_stops_the_request_and_sends_nothing_back() {
    let app = FakeApp::start(|r| {
        r.event("waiting", json!({ "reason": "Sending needs an OK." }));
        thread::sleep(Duration::from_secs(3));
        r.reply(sample_result(r.tool()));
    });
    let mut mcp = Mcp::start(config(&app.path));
    mcp.init_legacy("2025-11-25");
    let call = json!({ "jsonrpc": "2.0", "id": "c1", "method": "tools/call", "params": legacy_call("press", json!({ "element": "e1" })) });
    mcp.send(call.clone());
    let relayed = app.wait_for("call", |m| m["method"] == "call");
    mcp.send(json!({
        "jsonrpc": "2.0",
        "method": "notifications/cancelled",
        "params": { "requestId": "c1", "reason": "The user pressed stop." }
    }));
    let cancel = app.wait_for("cancel", |m| m["method"] == "cancel");
    assert_eq!(cancel["params"]["id"], relayed["id"]);
    assert_eq!(cancel["params"]["reason"], "The user pressed stop.");

    assert_eq!(mcp.request(2, "ping", json!({}))["result"], json!({}));
    mcp.drain(Duration::from_millis(300));
    assert!(
        mcp.seen.iter().all(|m| m["id"] != "c1"),
        "no response after cancel: {:?}",
        mcp.seen
    );

    // The id is free again at once.
    mcp.send(call);
    app.wait_for("a second call", |m| {
        m["method"] == "call" && m["id"] != relayed["id"]
    });
    mcp.send(json!({ "jsonrpc": "2.0", "method": "notifications/cancelled", "params": { "requestId": "c1" } }));
    mcp.close().unwrap();
}

#[test]
fn errors_from_flowship_reach_the_model() {
    let app = FakeApp::start(|r| match r.tool() {
        "type" => r.error(
            "blocked",
            "Flow never types into password fields.",
            Some(verdict(
                "block",
                "Flow never types into password fields.",
                None,
            )),
        ),
        "press" => r.error(
            "stale_element",
            "Element e9 is from an earlier screen.",
            None,
        ),
        "menu" => r.error(
            "denied",
            "The user declined File > Delete.",
            Some(verdict(
                "pause",
                "Deleting is hard to take back, so Flow checks with you first.",
                Some("denied"),
            )),
        ),
        "look" => r.error(
            "permission_missing",
            "Screen Recording is off for FlowShip.",
            None,
        ),
        _ => r.reply(json!({ "message": 5 })),
    });
    let mut mcp = Mcp::start(config(&app.path));
    mcp.init_legacy("2025-11-25");
    let mut ask = |id: u64, tool: &str, args: Value| {
        let r = mcp.request(id, "tools/call", legacy_call(tool, args));
        assert_eq!(r["result"]["isError"], true, "{tool}: {r}");
        assert!(r["result"].get("structuredContent").is_none());
        text_of(&r["result"])
    };
    let text = ask(1, "type", json!({ "text": "hunter2" }));
    assert_eq!(text.matches("password fields").count(), 1, "{text}");
    assert!(
        text.contains("FlowShip refuses this in every permission mode."),
        "{text}"
    );
    let text = ask(2, "press", json!({ "element": "e9" }));
    assert!(text.contains("screen returns the current ids"), "{text}");
    let text = ask(3, "menu", json!({ "path": ["File", "Delete"] }));
    assert!(text.contains("Deleting is hard to take back"), "{text}");
    assert!(text.contains("declined"), "{text}");
    let text = ask(4, "look", json!({}));
    assert!(
        text.contains("System Settings, Privacy & Security"),
        "{text}"
    );
    let text = ask(5, "key", json!({ "keys": "cmd+s" }));
    assert!(
        text.contains("does not understand"),
        "a result that breaks the outputSchema: {text}"
    );
    mcp.close().unwrap();
}

#[test]
fn a_dropped_connection_fails_the_call_and_the_next_call_reconnects() {
    let app = FakeApp::start(|r| {
        if r.tool() == "press" {
            r.global_event(
                "closing",
                json!({ "reason": "The user turned off Let other agents use Flow." }),
            );
            r.hang_up();
        } else {
            r.reply(sample_result(r.tool()));
        }
    });
    let mut mcp = Mcp::start(config(&app.path));
    mcp.init_legacy("2025-11-25");
    let r = mcp.request(
        1,
        "tools/call",
        legacy_call("press", json!({ "element": "e1" })),
    );
    assert_eq!(r["result"]["isError"], true);
    let text = text_of(&r["result"]);
    assert!(
        text.starts_with(
            "FlowShip closed the connection: The user turned off Let other agents use Flow."
        ),
        "{text}"
    );
    let r = mcp.request(2, "tools/call", legacy_call("status", json!({})));
    assert!(r["result"].get("isError").is_none(), "{r}");
    assert_eq!(
        app.count("hello"),
        2,
        "the next call opened a new connection"
    );
    mcp.close().unwrap();
}

#[test]
fn concurrent_calls_get_their_own_answers() {
    let app = FakeApp::start(|r| {
        if r.tool() == "find" {
            thread::sleep(Duration::from_millis(400));
        }
        r.reply(sample_result(r.tool()));
    });
    let mut mcp = Mcp::start(config(&app.path));
    mcp.init_legacy("2025-11-25");
    mcp.send(json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": legacy_call("find", json!({ "role": "button" })) }));
    mcp.send(json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": legacy_call("status", json!({})) }));
    let status = mcp.response(&json!(2));
    assert_eq!(
        status["result"]["structuredContent"]["execution_mode"],
        "watch"
    );
    let find = mcp.response(&json!(1));
    assert_eq!(
        find["result"]["structuredContent"]["matches"][0]["id"],
        "e2"
    );
    let lines = mcp.raw_lines();
    let pos = |id: u64| {
        lines
            .iter()
            .position(|l| serde_json::from_str::<Value>(l).is_ok_and(|v| v["id"] == id))
            .unwrap()
    };
    assert!(pos(2) < pos(1), "the quick call answered first");
    mcp.close().unwrap();
}

#[test]
fn closing_stdin_cancels_waiting_calls() {
    let app = FakeApp::start(|r| {
        r.event("waiting", json!({ "reason": "Needs an OK." }));
        thread::sleep(Duration::from_secs(5));
    });
    let mut mcp = Mcp::start(config(&app.path));
    mcp.init_legacy("2025-11-25");
    mcp.send(json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": legacy_call("press", json!({ "element": "e1" })) }));
    app.wait_for("call", |m| m["method"] == "call");
    let started = Instant::now();
    mcp.close().unwrap();
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "the bridge exits promptly"
    );
    let cancel = app.wait_for("cancel", |m| m["method"] == "cancel");
    assert_eq!(
        cancel["params"]["reason"],
        "The MCP client closed the connection."
    );
    assert!(
        mcp.drain(Duration::from_millis(200))
            .iter()
            .all(|m| m["id"] != 1)
    );
}
