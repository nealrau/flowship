//! Agent mode (experimental): placeholder commands so the UI's invoke calls
//! resolve. The native runtime (plan with the engine's `llm.plan`, approve,
//! execute, action log, undo) is built in a later step; see
//! `flowship_core::agent` for the tool catalog and risk policy it will use.

use serde_json::Value;

const NOT_BUILT: &str = "Agent native runtime is not built yet.";

#[tauri::command]
pub async fn agent_plan(request: String) -> Result<Value, String> {
    let _ = request;
    Err(NOT_BUILT.into())
}

#[tauri::command(rename_all = "camelCase")]
pub async fn agent_approve(plan_id: String, step_id: String) -> Result<Value, String> {
    let _ = (plan_id, step_id);
    Err(NOT_BUILT.into())
}

#[tauri::command(rename_all = "camelCase")]
pub async fn agent_deny(plan_id: String, step_id: String) -> Result<Value, String> {
    let _ = (plan_id, step_id);
    Err(NOT_BUILT.into())
}

#[tauri::command(rename_all = "camelCase")]
pub async fn agent_run(plan_id: String) -> Result<Value, String> {
    let _ = plan_id;
    Err(NOT_BUILT.into())
}

/// Nothing has run yet, so the log is empty rather than an error.
#[tauri::command]
pub async fn agent_log() -> Result<Vec<Value>, String> {
    Ok(Vec::new())
}

#[tauri::command(rename_all = "camelCase")]
pub async fn agent_undo(entry_id: String) -> Result<Value, String> {
    let _ = entry_id;
    Err(NOT_BUILT.into())
}
