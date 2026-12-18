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
//! | `{"id":2,"method":"llm.polish","params":{...}}` (also `llm.edit`, `llm.plan`, `llm.shapeTask`, `llm.write`) | the task's result plus `latencyMs` |
//! | `{"id":3,"method":"prime","params":{"task":"llm.polish"}}` | `{primeMs}`: that task's instructions are read into the kept context ahead of the request |
//! | `{"id":4,"method":"shutdown"}` | `{}`, then the process exits; so does closing stdin |
//!
//! A request may carry `timeoutMs`: the worker stops writing the answer at that time and fails it as not answered
//! in time, so a dictation that no longer waits for it does not hold up the next one. With `stream` true, each piece
//! of the answer is also sent as it is written, as `{"id":..,"piece":"..."}`, before the result.
//!
//! Errors are `{"id":..,"error":{code, message}}`. Requests run one at a time. A request over the
//! profile's limit is not refused: the kept context is let go for it and taken back after its answer
//! is sent; only a request over 16,384 tokens fails (`too_long`, with what to do about it). A voice
//! edit whose answer ran out of room fails with `cut_off`: the part written is never sent as the edit.

// llama.cpp: on Metal on macOS; on the processor on Windows when FlowShip builds the worker for it (`windows-cpu`, W43).
#[cfg(any(target_os = "macos", all(windows, feature = "windows-cpu")))]
mod llama;

use serde_json::{Value, json};
use std::io::{BufRead, Write};
#[cfg(any(target_os = "macos", all(windows, feature = "windows-cpu")))]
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
    #[cfg(any(target_os = "macos", all(windows, feature = "windows-cpu")))]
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
        #[cfg(any(target_os = "macos", all(windows, feature = "windows-cpu")))]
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
                "prime" => match params.get("task").and_then(Value::as_str).and_then(flowship_llm::instructions_for) {
                    // Reading them takes a few hundred milliseconds; a failure costs speed only.
                    Some(system) => send(&json!({ "id": id, "result": { "primeMs": llama.prime(system).unwrap_or(0) } })),
                    None => fail(&id, "invalid_params", "prime needs a task whose instructions are kept: llm.polish."),
                },
                _ => {
                    let started = Instant::now();
                    let limit = params.get("timeoutMs").and_then(Value::as_u64).filter(|&ms| ms > 0);
                    llama.set_deadline(limit.map(|ms| started + std::time::Duration::from_millis(ms)));
                    if params.get("stream").and_then(Value::as_bool).unwrap_or(false) {
                        let id = id.clone();
                        llama.set_on_piece(Some(Box::new(move |piece| send(&json!({ "id": id, "piece": piece })))));
                    }
                    // After the answer is out, a request that let go of the kept context gets it back, also when it
                    // failed (the next request waits for this, about 0.4 s). A failure there costs speed only.
                    flowship_llm::serve(llama, method, &params, |result| match result {
                        Ok(mut result) => {
                            if let Some(o) = result.as_object_mut() {
                                o.insert("latencyMs".into(), json!(started.elapsed().as_millis()));
                            }
                            send(&json!({ "id": id, "result": result }));
                        }
                        Err(e) => fail(&id, e.code, &e.message),
                    });
                    llama.set_deadline(None);
                    llama.set_on_piece(None);
                }
            }
        }
        #[cfg(not(any(target_os = "macos", all(windows, feature = "windows-cpu"))))]
        {
            let _ = params;
            fail(&id, "unsupported", "This build of Flow's on-device language model has no model runtime.");
        }
    }
}
