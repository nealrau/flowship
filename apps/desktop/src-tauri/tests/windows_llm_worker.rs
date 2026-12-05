//! Flow's language model worker on Windows (idea 9, W43): its first proof is this test in the
//! windows-latest CI job. build.rs builds the worker with llama.cpp on the processor; when that build
//! fails it leaves a placeholder and a warning (the app does not use the worker on Windows yet), and this
//! test says so. Otherwise it starts the worker, which must start llama.cpp and answer like the Mac's:
//! "model_missing" for a model file that is not there (not "unsupported"), then shut down.
//!
//! A model run (loading Qwen3 and polishing a sentence) needs the model file and a Windows PC: it is an
//! owner step in docs/flow-upgrade/owner-steps-windows.md. Nothing here waits without a limit.
#![cfg(windows)]

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

#[test]
fn windows_llm_worker_starts_llama_cpp_and_answers() {
    let worker = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("binaries").join(concat!("flowship-llm-", env!("FLOWSHIP_TARGET_TRIPLE"), ".exe"));
    let bytes = std::fs::read(&worker).unwrap_or_default();
    assert!(
        bytes.starts_with(b"MZ"),
        "{} is not a Windows program: flowship-llm did not build for Windows (see the build warnings: llama.cpp needs cmake, LLVM and MSVC). FlowShip keeps working without it.",
        worker.display()
    );
    let mut child = Command::new(&worker).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().expect("the worker starts");
    let mut stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    writeln!(stdin, r#"{{"id":1,"method":"load","params":{{"path":"C:\\no-such-folder\\model.gguf"}}}}"#).unwrap();
    stdin.flush().unwrap();
    // Starting llama.cpp on a cold runner takes a moment; a minute is the most this test waits.
    let first = rx.recv_timeout(Duration::from_secs(60));
    let _ = writeln!(stdin, r#"{{"id":2,"method":"shutdown"}}"#);
    let _ = stdin.flush();
    let second = rx.recv_timeout(Duration::from_secs(20));
    if second.is_err() {
        let _ = child.kill();
    }
    let _ = child.wait();
    let first: serde_json::Value = serde_json::from_str(&first.expect("the worker answers the load")).unwrap();
    assert_eq!(first["id"], 1);
    assert_eq!(first["error"]["code"], "model_missing", "llama.cpp started and looked for the model: {first}");
    let second: serde_json::Value = serde_json::from_str(&second.expect("the worker answers the shutdown")).unwrap();
    assert_eq!(second, serde_json::json!({ "id": 2, "result": {} }));
}
