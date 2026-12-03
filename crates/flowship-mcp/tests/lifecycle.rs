//! MCP lifecycle in both eras: the 2025 initialize handshake with version
//! negotiation, the 2026-07-28 stateless form (server/discover, per-request
//! _meta, resultType, caching hints, error -32022), a mixed sequence on one
//! process, and JSON-RPC errors for malformed input.
#![cfg(unix)]

mod support;

use serde_json::{Value, json};
use std::time::Duration;
use support::*;

const SERVER_INFO: &str = "io.modelcontextprotocol/serverInfo";

fn no_app() -> Mcp {
    Mcp::start(config(&temp_socket("none")))
}

#[test]
fn initialize_negotiates_the_legacy_version() {
    for (asked, answered) in [
        ("2025-06-18", "2025-06-18"),
        ("2025-11-25", "2025-11-25"),
        ("2025-03-26", "2025-11-25"),
        ("2024-11-05", "2025-11-25"),
        ("2026-07-28", "2025-11-25"),
        ("someday", "2025-11-25"),
    ] {
        let mut mcp = no_app();
        let r = mcp.init_legacy(asked);
        let result = &r["result"];
        assert_eq!(result["protocolVersion"], answered, "asked for {asked}");
        let info = &result["serverInfo"];
        assert_eq!(info["name"], "flow");
        assert_eq!(info["version"], env!("CARGO_PKG_VERSION"));
        assert_eq!(info["title"], "Flow (FlowShip)");
        assert!(result["capabilities"]["tools"].is_object());
        assert!(
            result.get("resultType").is_none(),
            "legacy results have no resultType"
        );
        let instructions = result["instructions"].as_str().unwrap();
        assert!(
            instructions.contains("element ids") && instructions.len() < 700,
            "{instructions}"
        );
        if answered == "2025-11-25" {
            let icon = info["icons"][0]["src"].as_str().unwrap();
            assert!(icon.starts_with("data:image/png;base64,"));
            assert!(info["websiteUrl"].as_str().unwrap().starts_with("https://"));
            assert!(info["description"].as_str().unwrap().contains("FlowShip"));
        } else {
            assert!(info.get("icons").is_none(), "2025-06-18 has no icons");
        }
        assert_eq!(mcp.request(1, "ping", json!({}))["result"], json!({}));
        let second = mcp.request(2, "initialize", json!({ "protocolVersion": asked }));
        assert_eq!(second["error"]["code"], -32600);
        mcp.close().unwrap();
    }
}

#[test]
fn discover_lists_versions_capabilities_and_identity() {
    let mut mcp = no_app();
    let r = mcp.request("d-1", "server/discover", json!({ "_meta": modern_meta() }));
    let result = &r["result"];
    assert_eq!(result["resultType"], "complete");
    assert_eq!(
        result["supportedVersions"],
        json!(["2026-07-28", "2025-11-25", "2025-06-18"])
    );
    assert!(result["capabilities"]["tools"].is_object());
    assert_eq!(result["cacheScope"], "public");
    assert!(result["ttlMs"].as_u64().unwrap() > 0);
    assert!(
        result["instructions"]
            .as_str()
            .unwrap()
            .contains("Password fields are refused")
    );
    let info = &result["_meta"][SERVER_INFO];
    assert_eq!(info["name"], "flow");
    assert_eq!(info["version"], env!("CARGO_PKG_VERSION"));
    assert!(info["icons"].is_array());

    let list = mcp.request(2, "tools/list", json!({ "_meta": modern_meta() }));
    let result = &list["result"];
    assert_eq!(result["resultType"], "complete");
    assert_eq!(result["cacheScope"], "public");
    assert!(result["ttlMs"].as_u64().unwrap() > 0);
    assert_eq!(result["_meta"][SERVER_INFO]["name"], "flow");
    assert_eq!(result["tools"].as_array().unwrap().len(), 15);
    mcp.close().unwrap();
}

#[test]
fn modern_requests_are_checked() {
    let mut mcp = no_app();
    let mut meta = modern_meta();
    meta["io.modelcontextprotocol/protocolVersion"] = json!("1900-01-01");
    let r = mcp.request(1, "tools/list", json!({ "_meta": meta }));
    assert_eq!(r["error"]["code"], -32022);
    assert_eq!(r["error"]["message"], "Unsupported protocol version");
    assert_eq!(r["error"]["data"]["requested"], "1900-01-01");
    assert_eq!(r["error"]["data"]["supported"][0], "2026-07-28");

    // Legacy revisions are only spoken after initialize.
    let mut meta = modern_meta();
    meta["io.modelcontextprotocol/protocolVersion"] = json!("2025-11-25");
    let r = mcp.request(2, "server/discover", json!({ "_meta": meta }));
    assert_eq!(r["error"]["code"], -32022);

    let mut meta = modern_meta();
    meta.as_object_mut()
        .unwrap()
        .remove("io.modelcontextprotocol/clientCapabilities");
    let r = mcp.request(3, "tools/list", json!({ "_meta": meta }));
    assert_eq!(r["error"]["code"], -32602);

    let mut meta = modern_meta();
    meta["io.modelcontextprotocol/protocolVersion"] = json!(20260728);
    let r = mcp.request(4, "tools/list", json!({ "_meta": meta }));
    assert_eq!(r["error"]["code"], -32602);

    let r = mcp.request(5, "server/discover", json!({}));
    assert_eq!(
        r["error"]["code"], -32602,
        "discover needs the modern _meta"
    );

    let r = mcp.request(6, "tools/list", json!({ "_meta": "nope" }));
    assert_eq!(r["error"]["code"], -32602);

    // Stateless: a modern call needs no handshake, and a missing clientInfo is fine.
    let mut meta = modern_meta();
    meta.as_object_mut()
        .unwrap()
        .remove("io.modelcontextprotocol/clientInfo");
    let r = mcp.request(7, "tools/call", json!({ "name": "status", "_meta": meta }));
    assert_eq!(r["result"]["isError"], true, "no app is running");
    assert_eq!(r["result"]["resultType"], "complete");
    mcp.close().unwrap();
}

#[test]
fn both_eras_share_one_process() {
    let app = FakeApp::start(|r| r.reply(sample_result(r.tool())));
    let mut mcp = Mcp::start(config(&app.path));

    // A dual-era client probes first, as the stdio binding suggests.
    let probe = mcp.request(1, "server/discover", json!({ "_meta": modern_meta() }));
    assert_eq!(probe["result"]["resultType"], "complete");

    // A legacy client on the same process.
    let init = mcp.init_legacy("2025-06-18");
    assert_eq!(init["result"]["protocolVersion"], "2025-06-18");
    let legacy_list = mcp.request(2, "tools/list", json!({}));
    assert!(legacy_list["result"].get("ttlMs").is_none());
    assert!(legacy_list["result"].get("resultType").is_none());
    let modern_list = mcp.request(3, "tools/list", json!({ "_meta": modern_meta() }));
    assert_eq!(
        modern_list["result"]["tools"],
        legacy_list["result"]["tools"]
    );

    let legacy = mcp.request(4, "tools/call", legacy_call("status", json!({})));
    assert!(legacy["result"].get("resultType").is_none());
    assert_eq!(
        legacy["result"]["structuredContent"]["permission_mode"],
        "auto"
    );
    let modern = mcp.request(5, "tools/call", modern_call("status", json!({})));
    assert_eq!(modern["result"]["resultType"], "complete");
    assert_eq!(modern["result"]["_meta"][SERVER_INFO]["name"], "flow");
    assert_eq!(
        modern["result"]["structuredContent"],
        legacy["result"]["structuredContent"]
    );

    // Each call names its own client and revision.
    let calls: Vec<Value> = app
        .messages()
        .into_iter()
        .filter(|m| m["method"] == "call")
        .collect();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0]["params"]["client"]["name"], "test-client");
    assert_eq!(calls[0]["params"]["client"]["displayName"], "Test Client");
    assert_eq!(calls[0]["params"]["mcpProtocolVersion"], "2025-06-18");
    assert_eq!(calls[1]["params"]["client"]["name"], "modern-client");
    assert_eq!(calls[1]["params"]["client"]["displayName"], "Modern Client");
    assert_eq!(calls[1]["params"]["mcpProtocolVersion"], "2026-07-28");
    assert_eq!(app.count("hello"), 1, "one socket connection serves both");

    // Inside the legacy session, naming its revision in _meta is accepted.
    let r = mcp.request(
        6,
        "tools/list",
        json!({ "_meta": { "io.modelcontextprotocol/protocolVersion": "2025-06-18" } }),
    );
    assert!(r["result"]["tools"].is_array());
    mcp.close().unwrap();
}

#[test]
fn a_legacy_call_needs_initialize_first() {
    let mut mcp = no_app();
    let r = mcp.request(1, "tools/call", legacy_call("status", json!({})));
    assert_eq!(r["error"]["code"], -32602);
    assert!(
        r["error"]["message"]
            .as_str()
            .unwrap()
            .contains("initialize")
    );
    // tools/list and ping are answered anyway.
    assert!(mcp.request(2, "tools/list", json!({}))["result"]["tools"].is_array());
    assert_eq!(mcp.request(3, "ping", Value::Null)["result"], json!({}));
    mcp.close().unwrap();
}

#[test]
fn malformed_input_gets_json_rpc_errors() {
    let mut mcp = no_app();
    let null = Value::Null;

    mcp.send_raw("{not json");
    assert_eq!(mcp.response(&null)["error"]["code"], -32700);
    mcp.send_bytes(b"{\"jsonrpc\":\"2.0\",\"id\":9,\"method\":\"p\xffng\"}");
    assert_eq!(
        mcp.response(&null)["error"]["code"],
        -32700,
        "invalid UTF-8"
    );
    mcp.send_raw(r#"[{"jsonrpc":"2.0","id":1,"method":"ping"}]"#);
    let batch = mcp.response(&null);
    assert_eq!(batch["error"]["code"], -32600);
    assert!(
        batch["error"]["message"]
            .as_str()
            .unwrap()
            .contains("Batches")
    );
    mcp.send_raw("42");
    assert_eq!(mcp.response(&null)["error"]["code"], -32600);
    mcp.send(json!({ "jsonrpc": "2.0", "id": null, "method": "ping" }));
    assert_eq!(mcp.response(&null)["error"]["code"], -32600);
    mcp.send(json!({ "jsonrpc": "2.0", "id": 1.5, "method": "ping" }));
    assert_eq!(mcp.response(&null)["error"]["code"], -32600);
    mcp.send(json!({ "id": 3, "method": "ping" }));
    assert_eq!(
        mcp.response(&json!(3))["error"]["code"],
        -32600,
        "jsonrpc is missing"
    );
    mcp.send(json!({ "jsonrpc": "2.0", "id": 4, "method": 7 }));
    assert_eq!(mcp.response(&json!(4))["error"]["code"], -32600);
    mcp.send(json!({ "jsonrpc": "2.0", "id": 5, "method": "ping", "params": [1, 2] }));
    assert_eq!(mcp.response(&json!(5))["error"]["code"], -32602);
    assert_eq!(
        mcp.request(6, "resources/list", json!({}))["error"]["code"],
        -32601
    );
    assert_eq!(
        mcp.request(7, "logging/setLevel", json!({ "level": "info" }))["error"]["code"],
        -32601
    );
    assert_eq!(
        mcp.request(8, "initialize", json!({}))["error"]["code"],
        -32602
    );

    mcp.init_legacy("2025-11-25");
    assert_eq!(
        mcp.request(10, "tools/call", json!({}))["error"]["code"],
        -32602
    );
    let unknown = mcp.request(11, "tools/call", legacy_call("flow_press", json!({})));
    assert_eq!(unknown["error"]["code"], -32602);
    assert!(
        unknown["error"]["message"]
            .as_str()
            .unwrap()
            .contains("Unknown tool")
    );
    let bad_args = mcp.request(
        12,
        "tools/call",
        json!({ "name": "press", "arguments": [1] }),
    );
    assert_eq!(bad_args["error"]["code"], -32602);

    // Notifications never get answers, known or not; blank lines are ignored.
    mcp.send(json!({ "jsonrpc": "2.0", "method": "notifications/whatever" }));
    mcp.send(json!({ "jsonrpc": "2.0", "method": "notifications/cancelled", "params": { "requestId": 404 } }));
    mcp.send_raw("");
    mcp.send_raw("   \r");
    // A response from the client is ignored too.
    mcp.send(json!({ "jsonrpc": "2.0", "id": 77, "result": {} }));
    assert_eq!(mcp.request(13, "ping", json!({}))["result"], json!({}));
    assert!(
        mcp.seen.is_empty(),
        "nothing unexpected arrived: {:?}",
        mcp.seen
    );
    mcp.close().unwrap();
}

#[test]
fn argument_problems_are_tool_errors_the_model_can_fix() {
    let mut mcp = no_app();
    mcp.init_legacy("2025-11-25");
    for (tool, args, expected) in [
        (
            "screen",
            json!({ "max_elements": 5000 }),
            "\"max_elements\" must be at most 1000.",
        ),
        (
            "press",
            json!({ "element_id": "e1" }),
            "\"element\" is required.",
        ),
        (
            "press",
            json!({ "element": "e1", "force": true }),
            "\"force\" is not a known argument. Known arguments:",
        ),
        ("find", json!({}), "find needs text, role, or both."),
        (
            "open",
            json!({ "url": "example.com" }),
            "url needs a scheme, such as https://example.com.",
        ),
        (
            "point",
            json!({ "x": 10 }),
            "point needs an element id, or both x and y.",
        ),
        (
            "scroll",
            json!({ "direction": "sideways" }),
            "\"direction\" must be one of",
        ),
        ("type", json!({ "text": "" }), "\"text\" must not be empty."),
    ] {
        let r = mcp.request(1, "tools/call", legacy_call(tool, args));
        assert_eq!(r["result"]["isError"], true, "{tool}: {r}");
        let text = text_of(&r["result"]);
        assert!(text.contains(expected), "{tool}: {text}");
    }
    mcp.close().unwrap();
}

#[test]
fn subscriptions_are_acknowledged_and_closed() {
    let mut mcp = no_app();
    let params = json!({ "_meta": modern_meta(), "notifications": { "toolsListChanged": true } });
    mcp.send(json!({ "jsonrpc": "2.0", "id": "sub-1", "method": "subscriptions/listen", "params": params }));
    let ack = mcp.notification("notifications/subscriptions/acknowledged");
    assert_eq!(
        ack["params"]["_meta"]["io.modelcontextprotocol/subscriptionId"],
        "sub-1"
    );
    assert_eq!(
        ack["params"]["notifications"],
        json!({}),
        "the tool list never changes"
    );

    // A second subscription, cancelled by the client: no response for it.
    mcp.send(json!({ "jsonrpc": "2.0", "id": "sub-2", "method": "subscriptions/listen", "params": { "_meta": modern_meta() } }));
    mcp.notification("notifications/subscriptions/acknowledged");
    mcp.send(json!({ "jsonrpc": "2.0", "method": "notifications/cancelled", "params": { "requestId": "sub-2" } }));

    // Legacy clients have no subscriptions.
    assert_eq!(
        mcp.request(1, "subscriptions/listen", json!({}))["error"]["code"],
        -32601
    );

    // Shutting down ends the open subscription with a result.
    mcp.close().unwrap();
    let end = mcp.response(&json!("sub-1"));
    assert_eq!(end["result"]["resultType"], "complete");
    assert_eq!(
        end["result"]["_meta"]["io.modelcontextprotocol/subscriptionId"],
        "sub-1"
    );
    let rest = mcp.drain(Duration::from_millis(200));
    assert!(rest.iter().all(|m| m["id"] != "sub-2"), "{rest:?}");
}
