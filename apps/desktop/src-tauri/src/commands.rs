//! Every command the UI calls through `apps/desktop/src/bridge/tauri.ts`.
//! Shapes match `bridge/types.ts` (camelCase); errors are plain strings.
//! Commands are async so none of them runs on the main thread.

use crate::bubble::BubbleSnapshot;
use crate::db::{DictionaryEntry, DictionaryInput, HistoryEntry, HistoryQuery, Snippet, SnippetInput};
use crate::dictation::{UiCommand, dictionary_entries, snippet_entries};
use crate::models::ModelInfo;
use crate::platform::{self, GlobeKeyAction, PermissionKind, PermissionState, SettingsPane};
use crate::scribe;
use crate::settings::Settings;
use crate::state::AppState;
use crate::updater::UpdateStatus;
use serde::Serialize;
use serde_json::{Value, json};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, State};

type Res<T> = Result<T, String>;

const ONBOARDING_KEY: &str = "onboardingDone";

/* -------------------------------------------------------------- dictation */

#[tauri::command(rename_all = "camelCase")]
pub async fn dictation_start(state: State<'_, AppState>, hands_free: bool, command: bool) -> Res<()> {
    state.dictation.ui(UiCommand::Start { hands_free, command });
    Ok(())
}

#[tauri::command]
pub async fn dictation_stop(state: State<'_, AppState>) -> Res<()> {
    state.dictation.ui(UiCommand::Stop);
    Ok(())
}

#[tauri::command]
pub async fn dictation_cancel(state: State<'_, AppState>) -> Res<()> {
    state.dictation.ui(UiCommand::Cancel);
    Ok(())
}

/// The bubble's undo button (within 3 s of a cancel).
#[tauri::command]
pub async fn dictation_undo(state: State<'_, AppState>) -> Res<()> {
    state.dictation.ui(UiCommand::Undo);
    Ok(())
}

/// The bubble's copy button and the menu's "Copy last transcript".
/// The button on the error bubble. Download starts the speech model's
/// download and opens Settings where its progress shows; Retry loads the
/// model again and finishes the recording that was waiting for it.
#[tauri::command]
pub async fn dictation_action(app: AppHandle, state: State<'_, AppState>) -> Res<()> {
    let Some(action) = state.bubble.action() else { return Ok(()) };
    match action.kind {
        crate::bubble::ActionKind::Download => {
            let id = action.model_id.ok_or("There is no model to download.")?;
            state.models.download(&app, &id)?;
            state.bubble.hide();
            crate::ui::show_main(&app);
            let _ = app.emit("navigate", json!({ "route": "/settings/speech" }));
        }
        crate::bubble::ActionKind::Retry => state.dictation.ui(UiCommand::Retry),
    }
    Ok(())
}

#[tauri::command]
pub async fn dictation_copy_last(state: State<'_, AppState>) -> Res<()> {
    crate::dictation::copy_last(&state)
}

#[tauri::command]
pub async fn dictation_snapshot(state: State<'_, AppState>) -> Res<BubbleSnapshot> {
    Ok(state.bubble.snapshot())
}

#[derive(Serialize)]
pub struct ProcessResult {
    pub text: String,
    pub edits: Vec<String>,
}

/// Runs text through the full Scribe pipeline without audio (playground and tests).
#[tauri::command(rename_all = "camelCase")]
pub async fn dictation_process(state: State<'_, AppState>, raw: String, app_bundle_id: Option<String>) -> Res<ProcessResult> {
    let settings = state.settings.get();
    let app_id = app_bundle_id.unwrap_or_default();
    let target = scribe::Target { app_id: &app_id, ..Default::default() };
    let plan = scribe::plan(&settings, dictionary_entries(&state), snippet_entries(&state), target, crate::llm::ready(&state.paths.models()));
    let out = scribe::run(&state.paths.models(), &raw, &plan).await;
    Ok(ProcessResult { text: out.text, edits: out.edits })
}

/* ---------------------------------------------------------------- history */

#[tauri::command]
pub async fn history_list(state: State<'_, AppState>, query: Option<HistoryQuery>) -> Res<Vec<HistoryEntry>> {
    state.db.history_list(&query.unwrap_or_default())
}

#[tauri::command]
pub async fn history_remove(state: State<'_, AppState>, id: String) -> Res<()> {
    if let Some(audio) = state.db.history_remove(&id)? {
        let _ = std::fs::remove_file(audio);
    }
    Ok(())
}

#[tauri::command]
pub async fn history_clear(state: State<'_, AppState>) -> Res<()> {
    for audio in state.db.history_clear()? {
        let _ = std::fs::remove_file(audio);
    }
    state.clear_last_text();
    Ok(())
}

#[tauri::command]
pub async fn history_copy(state: State<'_, AppState>, id: String) -> Res<()> {
    let entry = state.db.history_get(&id)?.ok_or_else(|| "That entry no longer exists.".to_string())?;
    platform::copy_to_clipboard(&entry.text).map_err(|e| e.to_string())
}

/* ------------------------------------------------------------- dictionary */

#[tauri::command]
pub async fn dictionary_list(state: State<'_, AppState>) -> Res<Vec<DictionaryEntry>> {
    state.db.dictionary_list()
}

#[tauri::command]
pub async fn dictionary_upsert(state: State<'_, AppState>, entry: DictionaryInput) -> Res<DictionaryEntry> {
    state.db.dictionary_upsert(entry)
}

#[tauri::command]
pub async fn dictionary_remove(state: State<'_, AppState>, id: String) -> Res<()> {
    state.db.dictionary_remove(&id)
}

/* --------------------------------------------------------------- snippets */

#[tauri::command]
pub async fn snippets_list(state: State<'_, AppState>) -> Res<Vec<Snippet>> {
    state.db.snippets_list()
}

#[tauri::command]
pub async fn snippets_upsert(state: State<'_, AppState>, snippet: SnippetInput) -> Res<Snippet> {
    state.db.snippets_upsert(snippet)
}

#[tauri::command]
pub async fn snippets_remove(state: State<'_, AppState>, id: String) -> Res<()> {
    state.db.snippets_remove(&id)
}

/* --------------------------------------------------------------- settings */

#[tauri::command]
pub async fn settings_get(state: State<'_, AppState>) -> Res<Settings> {
    Ok(state.settings.get())
}

#[tauri::command]
pub async fn settings_set(app: AppHandle, state: State<'_, AppState>, patch: Value) -> Res<Settings> {
    let (previous, next) = state.settings.apply_patch(&patch)?;
    apply_side_effects(&app, &state, &previous, &next);
    Ok(next)
}

fn apply_side_effects(app: &AppHandle, state: &AppState, previous: &Settings, next: &Settings) {
    if previous.push_key != next.push_key || previous.hands_free != next.hands_free {
        state.dictation.settings_changed();
    }
    if previous.bubble != next.bubble {
        state.bubble.set_mode(next.bubble);
    }
    if previous.launch_at_login != next.launch_at_login {
        set_launch_at_login(app, next.launch_at_login);
    }
    if previous.update_channel != next.update_channel {
        crate::updater::channel_changed(app);
    } else if !previous.check_for_updates && next.check_for_updates {
        crate::updater::check_in_background(app.clone(), false);
    }
    if previous.history_retention_days != next.history_retention_days
        && let Err(e) = state.db.history_purge(next.history_retention_days)
    {
        log::warn!("history cleanup failed: {e}");
    }
    if previous.speech_engine != next.speech_engine || previous.language != next.language {
        state.speech.prewarm(&next.speech_engine, &next.language, false);
    }
    if previous.mcp_enabled != next.mcp_enabled {
        crate::mcp::enabled_changed(app, next.mcp_enabled);
    }
    if previous.context != next.context {
        state.knowledge.settings_changed(&previous.context, &next.context);
    }
}

/// Registers or removes the login item.
pub fn set_launch_at_login(app: &AppHandle, on: bool) {
    use tauri_plugin_autostart::ManagerExt;
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let launcher = app.autolaunch();
        let result = if on { launcher.enable() } else { launcher.disable() };
        if let Err(e) = result {
            log::warn!("could not change launch at login: {e}");
        }
    });
}

/* ----------------------------------------------------------------- system */

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemInfo {
    pub platform: &'static str,
    pub app_version: String,
    /// The operating system version (macOS, or Windows on Windows).
    #[serde(rename = "macOS")]
    pub mac_os: String,
    pub chip: String,
    pub memory_gb: u32,
    /// "available" | "disabled" | "unsupported"
    pub apple_intelligence: &'static str,
    pub offline: bool,
    /// The name on the user's account ("Neal Rau"), when the system has one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub full_name: Option<String>,
}

struct Machine {
    os_version: String,
    chip: String,
    memory_gb: u32,
}

fn run(program: &str, args: &[&str]) -> Option<String> {
    let mut cmd = std::process::Command::new(program);
    cmd.args(args);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: no console flashes from a windowed app.
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string()).filter(|s| !s.is_empty())
}

/// The Mac's memory in GB (0 when unknown), for sizing Flow's on-device model.
pub fn memory_gb() -> u32 {
    machine().memory_gb
}

fn machine() -> &'static Machine {
    static MACHINE: OnceLock<Machine> = OnceLock::new();
    MACHINE.get_or_init(|| {
        if cfg!(target_os = "macos") {
            let memory = run("/usr/sbin/sysctl", &["-n", "hw.memsize"]).and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
            Machine {
                os_version: run("/usr/bin/sw_vers", &["-productVersion"]).unwrap_or_default(),
                chip: run("/usr/sbin/sysctl", &["-n", "machdep.cpu.brand_string"]).unwrap_or_else(|| "Apple silicon".into()),
                memory_gb: gigabytes(memory),
            }
        } else {
            let version = run("cmd", &["/C", "ver"]).map(|v| windows_version(&v)).unwrap_or_default();
            let memory = run("powershell", &["-NoProfile", "-NonInteractive", "-Command", "(Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory"])
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(0);
            Machine { os_version: version, chip: std::env::var("PROCESSOR_IDENTIFIER").unwrap_or_default(), memory_gb: gigabytes(memory) }
        }
    })
}

pub fn gigabytes(bytes: u64) -> u32 {
    ((bytes as f64) / 1_073_741_824.0).round() as u32
}

/// "Microsoft Windows [Version 10.0.22631.4317]" gives "10.0.22631.4317".
pub fn windows_version(ver: &str) -> String {
    ver.split("Version").nth(1).map(|v| v.trim().trim_end_matches(']').trim().to_string()).unwrap_or_else(|| ver.trim().to_string())
}

/// Maps the engine's Apple Intelligence state to the UI's three values.
pub fn apple_intelligence_label(state: Option<&str>) -> &'static str {
    if !cfg!(target_os = "macos") {
        return "unsupported";
    }
    match state {
        Some("available") => "available",
        Some("unsupported") => "unsupported",
        _ => "disabled",
    }
}

#[tauri::command]
pub async fn system_info(app: AppHandle, state: State<'_, AppState>) -> Res<SystemInfo> {
    let machine = tauri::async_runtime::spawn_blocking(|| {
        let m = machine();
        (m.os_version.clone(), m.chip.clone(), m.memory_gb)
    })
    .await
    .map_err(|e| e.to_string())?;
    let intelligence = match state.engine.refresh_llm_status().await {
        Some(a) => Some(a),
        None => state.engine.apple_intelligence(),
    };
    Ok(SystemInfo {
        platform: if cfg!(target_os = "windows") { "windows" } else { "macos" },
        app_version: app.package_info().version.to_string(),
        mac_os: machine.0,
        chip: machine.1,
        memory_gb: machine.2,
        apple_intelligence: apple_intelligence_label(intelligence.as_deref()),
        offline: state.offline(),
        full_name: crate::context::own_name(),
    })
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionStatus {
    pub microphone: PermissionState,
    pub accessibility: PermissionState,
    pub input_monitoring: PermissionState,
    pub automation: PermissionState,
    /// "do-nothing" | "emoji" | "input-source" | "dictation" | "unknown"
    pub globe_key_action: &'static str,
}

pub fn globe_label(action: GlobeKeyAction) -> &'static str {
    match action {
        GlobeKeyAction::DoNothing | GlobeKeyAction::NotApplicable => "do-nothing",
        GlobeKeyAction::Emoji => "emoji",
        GlobeKeyAction::InputSource => "input-source",
        GlobeKeyAction::Dictation => "dictation",
        GlobeKeyAction::Unknown => "unknown",
    }
}

async fn microphone_state(state: &AppState) -> PermissionState {
    if state.engine.is_available()
        && let Ok(v) = state.engine.request("permissions.microphone", json!({}), Duration::from_secs(3)).await
        && let Some(s) = v.get("status").and_then(Value::as_str)
    {
        return crate::engine::microphone_state(s);
    }
    tauri::async_runtime::spawn_blocking(|| platform::permission_state(PermissionKind::Microphone)).await.unwrap_or(PermissionState::NotDetermined)
}

pub async fn permission_status(state: &AppState) -> PermissionStatus {
    let microphone = microphone_state(state).await;
    let rest = tauri::async_runtime::spawn_blocking(|| {
        (
            platform::permission_state(PermissionKind::Accessibility),
            platform::permission_state(PermissionKind::InputMonitoring),
            platform::permission_state(PermissionKind::Automation),
            globe_label(platform::globe_key_action()),
        )
    })
    .await;
    let (accessibility, input_monitoring, automation, globe) =
        rest.unwrap_or((PermissionState::NotDetermined, PermissionState::NotDetermined, PermissionState::NotDetermined, "unknown"));
    PermissionStatus { microphone, accessibility, input_monitoring, automation, globe_key_action: globe }
}

/// Sends the current permissions to every window.
pub fn emit_permissions(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let Some(state) = app.try_state::<AppState>() else { return };
        let status = permission_status(&state).await;
        let _ = app.emit("permissions", &status);
    });
}

/// Watches permissions for a minute after the user is sent to System
/// Settings, and reports each change.
fn watch_permissions(app: AppHandle) {
    static WATCHING: AtomicBool = AtomicBool::new(false);
    if WATCHING.swap(true, Ordering::SeqCst) {
        return;
    }
    tauri::async_runtime::spawn(async move {
        let mut last: Option<PermissionStatus> = None;
        for _ in 0..60 {
            let Some(state) = app.try_state::<AppState>() else { break };
            let status = permission_status(&state).await;
            if last.as_ref() != Some(&status) {
                let _ = app.emit("permissions", &status);
                last = Some(status);
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        WATCHING.store(false, Ordering::SeqCst);
    });
}

#[tauri::command]
pub async fn system_permissions(state: State<'_, AppState>) -> Res<PermissionStatus> {
    Ok(permission_status(&state).await)
}

#[tauri::command]
pub async fn system_request_permission(app: AppHandle, state: State<'_, AppState>, kind: PermissionKind) -> Res<PermissionState> {
    let result = if kind == PermissionKind::Microphone && state.engine.is_available() {
        // The engine asks for the microphone; macOS attributes it to FlowShip. Waits for the person's answer.
        match state.engine.request("permissions.requestMicrophone", json!({}), Duration::from_secs(120)).await {
            Ok(v) => crate::engine::microphone_state(v.get("status").and_then(Value::as_str).unwrap_or("denied")),
            Err(e) => return Err(e.to_string()),
        }
    } else {
        tauri::async_runtime::spawn_blocking(move || platform::request_permission(kind)).await.map_err(|e| e.to_string())?
    };
    emit_permissions(app.clone());
    watch_permissions(app);
    Ok(result)
}

pub fn settings_pane(pane: &str) -> Option<SettingsPane> {
    match pane {
        "microphone" => Some(SettingsPane::Microphone),
        "accessibility" => Some(SettingsPane::Accessibility),
        "inputMonitoring" | "input-monitoring" => Some(SettingsPane::InputMonitoring),
        "automation" => Some(SettingsPane::Automation),
        "keyboard" => Some(SettingsPane::Keyboard),
        "speechAndDictation" | "speech-and-dictation" => Some(SettingsPane::SpeechAndDictation),
        _ => None,
    }
}

#[tauri::command]
pub async fn system_open_settings_pane(app: AppHandle, pane: String) -> Res<()> {
    let pane = settings_pane(&pane).ok_or_else(|| "Unknown settings page.".to_string())?;
    tauri::async_runtime::spawn_blocking(move || platform::open_settings_pane(pane)).await.map_err(|e| e.to_string())?.map_err(|e| e.to_string())?;
    watch_permissions(app);
    Ok(())
}

/// Sets macOS "Press Globe key to" to Do Nothing in one step (the person
/// pressed the button for it), checks it by reading it back, and sends the
/// new status to every window.
#[tauri::command]
pub async fn system_fix_globe_key(app: AppHandle, state: State<'_, AppState>) -> Res<PermissionStatus> {
    let action = tauri::async_runtime::spawn_blocking(platform::fix_globe_key).await.map_err(|e| e.to_string())?.map_err(|e| e.to_string())?;
    log::info!("Globe key set to {}", globe_label(action));
    let status = permission_status(&state).await;
    let _ = app.emit("permissions", &status);
    Ok(status)
}

#[tauri::command]
pub async fn system_complete_onboarding(app: AppHandle, state: State<'_, AppState>) -> Res<()> {
    state.db.kv_set(ONBOARDING_KEY, "true")?;
    crate::ui::finish_onboarding(&app);
    Ok(())
}

#[tauri::command]
pub async fn system_onboarding_done(state: State<'_, AppState>) -> Res<bool> {
    Ok(onboarding_done(&state))
}

pub fn onboarding_done(state: &AppState) -> bool {
    state.db.kv_get(ONBOARDING_KEY).ok().flatten().as_deref() == Some("true")
}

/* ----------------------------------------------------------------- models */

#[tauri::command]
pub async fn models_list(state: State<'_, AppState>) -> Res<Vec<ModelInfo>> {
    let info = state.engine.info();
    let locales = info.as_ref().and_then(|i| i.get("speech")).and_then(|s| s.get("installedLocales")).and_then(Value::as_array).map(Vec::len);
    let intelligence = state.engine.apple_intelligence();
    Ok(state.models.list(locales, intelligence.as_deref(), &crate::settings::system_languages()))
}

#[tauri::command]
pub async fn models_download(app: AppHandle, state: State<'_, AppState>, id: String) -> Res<()> {
    state.models.download(&app, &id)
}

#[tauri::command]
pub async fn models_cancel(state: State<'_, AppState>, id: String) -> Res<()> {
    state.models.cancel(&id);
    Ok(())
}

#[tauri::command]
pub async fn models_remove(app: AppHandle, state: State<'_, AppState>, id: String) -> Res<()> {
    state.models.remove(&id)?;
    // The chosen speech engine stays chosen: dictation offers to download it
    // again instead of switching to another engine on its own (D74).
    state.speech.unload(&id);
    let _ = app.emit("model-progress", json!({ "id": id, "progress": 0.0, "status": "available" }));
    Ok(())
}

/* ---------------------------------------------------------------- updates */

#[tauri::command]
pub async fn updates_status(state: State<'_, AppState>) -> Res<UpdateStatus> {
    Ok(state.updates.status())
}

#[tauri::command]
pub async fn updates_check(app: AppHandle) -> Res<UpdateStatus> {
    Ok(crate::updater::check(&app).await)
}

#[tauri::command]
pub async fn updates_install(app: AppHandle) -> Res<()> {
    crate::updater::install(&app).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_info_uses_the_bridge_field_names() {
        let info = SystemInfo {
            platform: "macos",
            app_version: "0.1.0".into(),
            mac_os: "27.2".into(),
            chip: "Apple M3".into(),
            memory_gb: 16,
            apple_intelligence: "available",
            offline: false,
            full_name: None,
        };
        let v = serde_json::to_value(info).unwrap();
        assert_eq!(v, json!({ "platform": "macos", "appVersion": "0.1.0", "macOS": "27.2", "chip": "Apple M3", "memoryGb": 16, "appleIntelligence": "available", "offline": false }));
    }

    #[test]
    fn permission_status_uses_the_bridge_values() {
        let s = PermissionStatus {
            microphone: PermissionState::NotDetermined,
            accessibility: PermissionState::Granted,
            input_monitoring: PermissionState::Denied,
            automation: PermissionState::Restricted,
            globe_key_action: globe_label(GlobeKeyAction::NotApplicable),
        };
        assert_eq!(
            serde_json::to_value(s).unwrap(),
            json!({ "microphone": "not-determined", "accessibility": "granted", "inputMonitoring": "denied", "automation": "restricted", "globeKeyAction": "do-nothing" })
        );
    }

    #[test]
    fn helpers() {
        assert_eq!(gigabytes(17_179_869_184), 16);
        assert_eq!(windows_version("Microsoft Windows [Version 10.0.22631.4317]"), "10.0.22631.4317");
        assert_eq!(settings_pane("inputMonitoring"), Some(SettingsPane::InputMonitoring));
        assert_eq!(settings_pane("keyboard"), Some(SettingsPane::Keyboard));
        assert_eq!(settings_pane("nope"), None);
        if cfg!(target_os = "macos") {
            assert_eq!(apple_intelligence_label(Some("notEnabled")), "disabled");
            assert_eq!(apple_intelligence_label(Some("available")), "available");
        }
        let kind: PermissionKind = serde_json::from_value(json!("inputMonitoring")).unwrap();
        assert_eq!(kind, PermissionKind::InputMonitoring);
    }
}
