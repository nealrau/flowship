//! `flowship-llm`: Flow's on-device language model worker (decision D80).
//!
//! FlowShip starts it the first time it polishes dictation, edits text by
//! voice, plans an Agent request, or shapes a Code task, and closes it after
//! a quiet spell so the model's memory goes back to the system (like
//! `flowship-voice`, D73). The model is an open one sized for the Mac, which
//! FlowShip downloads and verifies; this worker only loads it and runs it.
//!
//! Protocol: one JSON object per line on stdin and stdout (docs/engine-protocol.md).
//!
//! | Request | Result |
//! |---|---|
//! | `{"id":1,"method":"load","params":{"path":"<model.gguf>"}}` | `{loadMs, primeMs}`: the polish instructions are read ahead (D86) |
//! | `{"id":2,"method":"llm.polish","params":{...}}` (also `llm.edit`, `llm.plan`, `llm.shapeTask`) | the task's result plus `latencyMs` |
//! | `{"id":3,"method":"shutdown"}` | `{}`, then the process exits; so does closing stdin |
//!
//! Errors are `{"id":..,"error":{code, message}}`. Requests run one at a time.

#[cfg(target_os = "macos")]
mod llama;

use serde_json::{Value, json};
use std::io::{BufRead, Write};
use std::time::Instant;

fn send(value: &Value) {
    let mut out = std::io::stdout().lock();
    if writeln!(out, "{value}").and_then(|()| out.flush()).is_err() {
        // FlowShip is gone; nobody is listening.
        std::process::exit(0);
    }
}

fn fail(id: &Value, code: &str, message: &str) {
    send(&json!({ "id": id, "error": { "code": code, "message": message } }));
}

fn main() {
    #[cfg(target_os = "macos")]
    let mut runtime: Option<llama::Llama> = None;
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let Ok(request) = serde_json::from_str::<Value>(&line) else {
            fail(&Value::Null, "invalid_request", "Each line must be a JSON object.");
            continue;
        };
        let id = request.get("id").cloned().unwrap_or(Value::Null);
        let method = request.get("method").and_then(Value::as_str).unwrap_or_default();
        let params = request.get("params").cloned().unwrap_or_else(|| json!({}));
        if method == "shutdown" {
            send(&json!({ "id": id, "result": {} }));
            return;
        }
        #[cfg(target_os = "macos")]
        {
            if runtime.is_none() {
                match llama::Llama::new() {
                    Ok(r) => runtime = Some(r),
                    Err(e) => {
                        fail(&id, e.code, &e.message);
                        continue;
                    }
                }
            }
            let Some(llama) = runtime.as_mut() else { continue };
            match method {
                "load" => match params.get("path").and_then(Value::as_str) {
                    Some(path) => {
                        let fresh = llama.loaded() != Some(path);
                        match llama.load(path) {
                            Ok(ms) => {
                                // The polish instructions go into the kept context now, so even the
                                // first dictation reads only itself (D86). A failure here costs speed only.
                                let prime_ms = if fresh { llama.prime(flowship_llm::POLISH).unwrap_or(0) } else { 0 };
                                send(&json!({ "id": id, "result": { "loadMs": ms, "primeMs": prime_ms } }));
                            }
                            Err(e) => fail(&id, e.code, &e.message),
                        }
                    }
                    None => fail(&id, "invalid_params", "load needs the model's path."),
                },
                _ if llama.loaded().is_none() => fail(&id, "not_loaded", "Load a model first."),
                _ => {
                    let started = Instant::now();
                    match flowship_llm::run(llama, method, &params) {
                        Ok(mut result) => {
                            if let Some(o) = result.as_object_mut() {
                                o.insert("latencyMs".into(), json!(started.elapsed().as_millis()));
                            }
                            send(&json!({ "id": id, "result": result }));
                        }
                        Err(e) => fail(&id, e.code, &e.message),
                    }
                }
            }
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = params;
            fail(&id, "unsupported", "Flow's on-device language model runs on macOS for now.");
        }
    }
}
