//! Code mode (experimental): placeholder commands so the UI's invoke calls
//! resolve. The native runtime (FlowShip's provider-neutral tool loop with
//! permission prompts, see docs/decisions.md D32) is built in a later step.
//!
//! Key storage is already real: `code_keys`, `code_save_key`, and
//! `code_remove_key` live in `crate::keys`, and the runtime reads a key with
//! `crate::keys::load_secret`.

use serde_json::Value;

const NOT_BUILT: &str = "Code mode native runtime is not built yet.";

#[tauri::command]
pub async fn code_shape_task(spoken: String) -> Result<Value, String> {
    let _ = spoken;
    Err(NOT_BUILT.into())
}

#[tauri::command(rename_all = "camelCase")]
pub async fn code_start(task: Value, project_dir: String) -> Result<Value, String> {
    let _ = (task, project_dir);
    Err(NOT_BUILT.into())
}

#[tauri::command(rename_all = "camelCase")]
pub async fn code_respond(session_id: String, request_id: String, allow: bool) -> Result<(), String> {
    let _ = (session_id, request_id, allow);
    Err(NOT_BUILT.into())
}

#[tauri::command(rename_all = "camelCase")]
pub async fn code_stop(session_id: String) -> Result<(), String> {
    let _ = session_id;
    Err(NOT_BUILT.into())
}

#[tauri::command]
pub async fn code_pick_project() -> Result<Option<String>, String> {
    Err(NOT_BUILT.into())
}
