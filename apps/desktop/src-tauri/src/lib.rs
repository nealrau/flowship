//! FlowShip's app core (Tauri v2): menu bar app, dictation runtime, storage,
//! the Swift engine sidecar, models, updates, and every command the UI calls.
//! See docs/architecture.md for threads, the event flow, and data on disk.

mod account;
mod agent;
mod approvals;
mod audio;
mod audio_check;
mod brand;
mod bubble;
mod code;
mod commands;
mod companion;
mod context;
mod converse;
mod course_test;
mod db;
mod device;
mod dictation;
mod disclosure;
mod emergency;
mod engine;
mod escape;
mod fade_test;
mod interview;
mod keys;
mod kill;
mod knowledge;
mod latency_test;
mod layers;
mod lesson;
mod listen;
mod llm;
mod logging;
mod mcp;
mod models;
mod motion_test;
mod net;
mod notch;
mod paths;
mod perception_test;
mod platform;
mod ready;
mod refine;
mod restricted;
mod schedule;
mod scribe;
mod settings;
mod speech;
mod state;
mod stats;
mod transition_test;
mod tray;
mod ui;
mod uia;
mod updater;
mod vault;
mod voice;
mod wake;

use crate::bubble::Bubble;
use crate::dictation::DictationHandle;
use crate::speech::{SpeechEvent, SpeechSink};
use crate::state::AppState;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, RunEvent};

/// How often history retention and the audio cache are enforced while running.
const MAINTENANCE_EVERY: Duration = Duration::from_secs(24 * 60 * 60);

pub fn run() {
    // `--layers`: print what the window server shows and exit, before anything starts or touches the running app.
    if let Some(code) = layers::from_args(&std::env::args().collect::<Vec<_>>()) {
        std::process::exit(code);
    }
    // `--fade-test N`: hand the Agent-mode fade test to the running app, print its frame timing, and exit.
    if let Some(code) = fade_test::from_args(&std::env::args().collect::<Vec<_>>()) {
        std::process::exit(code);
    }
    // `--audio-check`: hand the audio check to the running app (it has the microphone), print what every device did, and exit.
    if let Some(code) = audio_check::from_args(&std::env::args().collect::<Vec<_>>()) {
        std::process::exit(code);
    }
    // `--lesson-check <folder>`: writes real lessons and times them, with no window.
    if let Some(code) = lesson::check::from_args(&std::env::args().collect::<Vec<_>>()) {
        std::process::exit(code);
    }
    // `--latency-test [runs]`: how long a person waits when they ask to be taught something.
    if let Some(code) = latency_test::from_args(&std::env::args().collect::<Vec<_>>()) {
        std::process::exit(code);
    }
    // `--transition-test`: a pretend task starts and ends on the running app; everything must come up and go.
    if let Some(code) = transition_test::from_args(&std::env::args().collect::<Vec<_>>()) {
        std::process::exit(code);
    }
    // `--motion-test`: moves the real pointer through a few targets and reports how evenly and exactly it moved.
    if let Some(code) = motion_test::from_args(&std::env::args().collect::<Vec<_>>()) {
        std::process::exit(code);
    }
    // `--perception-test`: the compact screen state against the old outline (fixtures here), then scripted tasks on the running app.
    if let Some(code) = perception_test::from_args(&std::env::args().collect::<Vec<_>>()) {
        std::process::exit(code);
    }
    // `--course [page]`: the interaction course on the running app (course_test.rs).
    if let Some(code) = course_test::from_args(&std::env::args().collect::<Vec<_>>()) {
        std::process::exit(code);
    }
    // `--hear-test`: play two known tones while listening to the Mac, print what `hear` reports, and exit.
    if let Some(code) = agent::hear::test_from_args(&std::env::args().collect::<Vec<_>>()) {
        std::process::exit(code);
    }
    let paths = paths::Paths::detect();
    if let Err(e) = paths.ensure() {
        eprintln!("FlowShip could not create its folders: {e}");
    }
    // Before anything that can wait or hang: after an update, tell the watchdog which process is the new version.
    updater::report_start(&paths.data);
    logging::init(&paths.logs());
    log::info!("{} {} starting", brand::app_name(), env!("CARGO_PKG_VERSION"));

    let builder = tauri::Builder::default()
        // Must be first: a second launch focuses the running app instead.
        // `--notch <state>` or `--companion <what>` on a second launch shows that state (notch.rs, companion.rs), and
        // `--fade-test-run` runs the fade test (fade_test.rs); any other launch opens the window.
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            if !notch::demo_from_args(app, &args)
                && !companion::demo_from_args(app, &args)
                && !fade_test::start_from_args(app, &args, false)
                && !perception_test::start_from_args(app, &args, false)
                && !motion_test::start_from_args(app, &args, false)
                && !audio_check::start_from_args(app, &args)
                && !course_test::start_from_args(app, &args, false)
                && !transition_test::start_from_args(app, &args)
                && !latency_test::start_from_args(app, &args, false)
            {
                ui::reopen(app);
            }
        }))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_autostart::init(tauri_plugin_autostart::MacosLauncher::LaunchAgent, None));
    #[cfg(target_os = "macos")]
    let builder = builder.plugin(tauri_nspanel::init()).on_web_content_process_terminate(ui::page_ended);

    let app = builder
        .setup(move |app| setup(app, paths))
        .invoke_handler(tauri::generate_handler![
            commands::dictation_start,
            commands::dictation_stop,
            commands::dictation_cancel,
            commands::dictation_snapshot,
            commands::dictation_process,
            commands::dictation_undo,
            commands::dictation_action,
            commands::dictation_copy_last,
            commands::history_list,
            commands::history_remove,
            commands::history_clear,
            commands::history_copy,
            commands::dictionary_list,
            commands::dictionary_upsert,
            commands::dictionary_remove,
            commands::snippets_list,
            commands::snippets_upsert,
            commands::snippets_remove,
            commands::settings_get,
            commands::settings_set,
            commands::system_info,
            device::install::device_install_plan,
            device::install::device_install_start,
            device::install::device_install_status,
            device::install::device_install_cancel,
            device::install::device_install_offer,
            device::device_info,
            device::device_set_preference,
            commands::system_permissions,
            commands::system_request_permission,
            commands::system_open_settings_pane,
            commands::system_fix_globe_key,
            commands::system_complete_onboarding,
            commands::system_onboarding_done,
            bubble::bubble_hits,
            interview::interview_status,
            interview::interview_next,
            interview::interview_answer,
            interview::interview_skip,
            interview::interview_reset,
            listen::listen_mic_state,
            disclosure::privacy_data_map,
            vault::vault_key_problems,
            vault::vault_held_keys,
            vault::vault_retry_held_keys,
            listen::listen_availability,
            commands::system_restart_for_permission,
            commands::system_onboarding_resume,
            commands::system_onboarding_remember,
            commands::models_list,
            commands::models_download,
            commands::models_cancel,
            commands::models_remove,
            commands::updates_status,
            commands::updates_check,
            commands::updates_install,
            updater::updates_network_back,
            updater::updates_dismiss_notice,
            agent::agent_plan,
            agent::agent_approve,
            agent::agent_deny,
            agent::agent_run,
            agent::agent_stop,
            agent::task::agent_task_answer,
            agent::task::agent_task_note,
            kill::kill_switch,
            emergency::emergency_stop,
            emergency::emergency_practice,
            emergency::emergency_state,
            restricted::access_report,
            restricted::restricted_now,
            restricted::restricted_support,
            kill::continuation_pending,
            kill::continuation_continue,
            kill::continuation_discard,
            converse::converse_state,
            converse::converse_mute,
            converse::converse_resume,
            agent::ask::agent_ask_answer,
            agent::ask::agent_ask_seen,
            agent::ask::agent_ask_now,
            schedule::schedule_list,
            schedule::schedule_read,
            schedule::schedule_add,
            schedule::schedule_set,
            schedule::schedule_remove,
            schedule::schedule_run,
            schedule::schedule_lid,
            lesson::lesson_ready,
            lesson::lesson_start,
            lesson::lesson_ask,
            lesson::lesson_stop,
            lesson::lesson_say,
            lesson::lesson_quiet,
            lesson::lesson_set_voice,
            lesson::lesson_mark,
            agent::web::agent_open_source,
            knowledge::context_status,
            knowledge::context_scan,
            knowledge::context_list,
            knowledge::context_remove,
            knowledge::context_restore,
            knowledge::context_open_privacy,
            agent::agent_overlay_hits,
            agent::agent_overlay_notch,
            agent::agent_open_note,
            agent::agent_note_begin,
            agent::agent_note_end,
            agent::agent_log,
            agent::agent_undo,
            approvals::approvals_list,
            approvals::approvals_answer,
            approvals::approvals_seen,
            approvals::approvals_fit,
            agent::ghost_use_app_now,
            notch::notch_surface,
            notch::notch_motion,
            notch::notch_region,
            notch::notch_ready,
            notch::notch_idle,
            notch::notch_trace,
            notch::notch_settings,
            companion::companion_state,
            companion::companion_now,
            fade_test::fade_test_report,
            motion_test::motion_test_report,
            notch::notch_typing,
            notch::notch_open,
            notch::notch_ask,
            stats::stats_get,
            stats::stats_reset,
            voice::voice_list,
            voice::voice_preview,
            voice::voice_speak,
            voice::voice_stop,
            mcp::mcp_clients,
            mcp::mcp_set_client,
            mcp::mcp_forget,
            mcp::mcp_stop,
            mcp::mcp_server_path,
            mcp::connect::mcp_connect,
            mcp::connect::mcp_disconnect,
            mcp::connect::mcp_connections,
            mcp::browser::browser_chrome_status,
            mcp::browser::browser_chrome_connect,
            mcp::browser::browser_chrome_disconnect,
            mcp::browser::browser_chrome_allow_unpacked,
            keys::code_keys,
            keys::code_save_key,
            keys::code_remove_key,
            keys::code_models,
            keys::code_use_key,
            keys::code_set_model,
            code::picks::providers_choices,
            code::picks::providers_let_flow_choose,
            code::picks::providers_refresh,
            code::code_shape_task,
            code::code_start,
            code::code_respond,
            code::code_stop,
            code::code_pick_project,
            account::plan_status,
            account::plan_refresh,
            account::plan_sign_in,
            account::plan_sign_out,
            account::plan_checkout,
            account::plan_manage,
            account::plan_photo,
            account::plan_set_username,
        ])
        .build(tauri::generate_context!());

    match app {
        Ok(app) => app.run(on_run_event),
        Err(e) => {
            log::error!("FlowShip could not start: {e}");
            eprintln!("FlowShip could not start: {e}");
            std::process::exit(1);
        }
    }
}

fn setup(app: &mut tauri::App, paths: paths::Paths) -> Result<(), Box<dyn std::error::Error>> {
    // In the Dock as well as the menu bar: the Dock shows FlowShip is open, and a click on it opens the window
    // (RunEvent::Reopen). The overlays are panels that never activate, so this takes no focus from anyone.
    #[cfg(target_os = "macos")]
    app.set_activation_policy(tauri::ActivationPolicy::Regular);

    let handle = app.handle().clone();
    let settings = Arc::new(settings::SettingsStore::load(paths.settings_file()));
    let current = settings.get();

    let (db, db_read) = match db::Db::open(&paths.database()) {
        Ok(db) => (db, true),
        Err(e) => {
            log::error!("the database could not be opened ({e}); history is kept in memory for this session");
            (db::Db::open_in_memory()?, false)
        }
    };
    let db = Arc::new(db);
    // Before anything opens the keychain: which saved keys exist, so only their old items are asked for.
    let saved_keys: Option<Vec<String>> = if db_read { db.keys_list().ok().map(|keys| keys.into_iter().map(|k| k.provider).collect()) } else { None };
    vault::at_startup(saved_keys.as_deref(), paths.database().parent().unwrap_or(std::path::Path::new(".")));
    // The Kill Switch's continuation record: where it goes, and one older than 24 hours is deleted now.
    kill::at_launch(&paths.data);
    maintenance(&db, &paths, current.history_retention_days);
    // Settings from before D74 name Apple speech as the old default: once, move them to the open model.
    let moved = db.kv_get(settings::OPEN_SPEECH_MOVED).ok().flatten().is_some();
    if let Some(engine) = settings::move_to_open_speech(&settings, moved, &settings::system_languages()) {
        log::info!("speech engine moved from Apple speech to {engine} (D74)");
    }
    if !moved && let Err(e) = db.kv_set(settings::OPEN_SPEECH_MOVED, "true") {
        log::warn!("could not record the speech engine move: {e}");
    }
    let current = settings.get();

    let engine = engine::Engine::start(paths.audio());
    let bubble = Arc::new(Bubble::new(handle.clone(), current.bubble));
    bubble.set_live(current.triggers.live_transcript);
    let (dictation, dictation_rx) = dictation::channel();
    let sink = speech_sink(handle.clone(), bubble.clone(), dictation.clone());
    let speech = speech::Speech::new(engine.clone(), paths.models(), paths.audio(), sink);
    let models = Arc::new(models::Models::new(paths.models()));
    let updates = updater::Updates::new(app.package_info().version.to_string(), current.update_channel);
    app.manage(agent::AgentState::new(handle.clone(), db.clone(), settings.clone()));
    app.manage(code::CodeState::default());
    app.manage(agent::TaskAnswers::default());
    app.manage(agent::TaskNotes::default());
    app.manage(voice::VoiceState::default());
    app.manage(notch::NotchState::default());
    app.manage(companion::CompanionState::default());
    app.manage(fade_test::FadeTestState::default());
    app.manage(motion_test::MotionTestState::default());
    app.manage(uia::UiaState::new(handle.clone()));
    let mcp = mcp::McpState::new(handle.clone());
    mcp.sync(current.mcp_enabled);
    mcp.sync_chrome(current.browser.chrome_enabled, current.browser.allow_unpacked);
    app.manage(mcp);
    // What Flow knows from this Mac (D83); nothing is read until the user allows it.
    let knowledge = knowledge::Knowledge::new(handle.clone(), db.clone(), settings.clone(), paths.cache.join("context"));
    app.manage(knowledge.clone());
    app.manage(AppState::new(paths, settings, db, engine, speech.clone(), bubble, dictation.clone(), models, updates, knowledge.clone()));
    // The emergency stop's own thread, before anything that could hang, and the watch for what macOS allows.
    emergency::start(&handle);
    restricted::start(&handle);
    if current.context.allowed {
        std::thread::spawn(|| {
            knowledge::lexicon();
        });
    }
    knowledge.start_background();

    if let Err(e) = ui::create_bubble(&handle) {
        log::warn!("the bubble window could not be created: {e}");
    }
    // The notch surface at the top of the main display (macOS); `--notch <state>` on this launch is shown once it is up.
    notch::start(&handle);
    let first_args: Vec<String> = std::env::args().collect();
    // `--fade-test-run` on the launch that started FlowShip: the test runs once the windows are up.
    fade_test::start_from_args(&handle, &first_args, true);
    perception_test::start_from_args(&handle, &first_args, true);
    motion_test::start_from_args(&handle, &first_args, true);
    audio_check::start_from_args(&handle, &first_args);
    course_test::start_from_args(&handle, &first_args, true);
    transition_test::start_from_args(&handle, &first_args);
    latency_test::start_from_args(&handle, &first_args, true);
    if notch::parse_demo(&first_args).is_some() {
        let demo = handle.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_millis(1500)).await;
            notch::demo_from_args(&demo, &first_args);
        });
    }
    if let Err(e) = tray::create(&handle) {
        log::warn!("the menu bar icon could not be created: {e}");
    }
    dictation::spawn(handle.clone(), dictation_rx, dictation);

    if !commands::onboarding_done(&app.state::<AppState>()) {
        ui::show_onboarding(&handle);
    }

    // Load the speech model now so the first dictation is quick.
    speech.prewarm(&current.speech_engine, &current.language, current.polish_enabled());
    // The device setup (ideas 10 and 11): on a thread of its own, the workers follow the saved performance
    // choice, and Flow's own model (D80) loads in its worker when the profile says to, so the first Medium cleanup is quick.
    device::start(handle.clone());
    // The updater asks Agent whether Flow is in the middle of something before it installs by itself.
    updater::set_flow_task_probe(agent::flow_task);
    updater::start_background(handle.clone());
    // Dev builds would register target/debug as the login item; only release builds sync it.
    if !cfg!(debug_assertions) {
        sync_launch_at_login(&handle, current.launch_at_login);
    }
    // Everything up in the background, in order, with one "ready in N ms" line (ready.rs).
    ready::start(&handle);
    // Scheduled sessions (docs/schedule.md): due ones run from now on.
    schedule::start(&handle);
    start_maintenance(handle);
    Ok(())
}

/// Live speech signals: the mic is live (to the dictation thread), levels
/// (about 30 per second, to every window), partial words (to the bubble).
fn speech_sink(app: AppHandle, bubble: Arc<Bubble>, dictation: DictationHandle) -> SpeechSink {
    let last_level: Mutex<Option<Instant>> = Mutex::new(None);
    Arc::new(move |event| match event {
        SpeechEvent::Recording => dictation.mic_live(),
        SpeechEvent::Level(level) => {
            let Ok(mut last) = last_level.lock() else { return };
            if last.is_some_and(|t| t.elapsed() < Duration::from_millis(30)) {
                return;
            }
            *last = Some(Instant::now());
            drop(last);
            let _ = app.emit("level", level);
        }
        SpeechEvent::Partial(text) => {
            // The wake word in the live words switches a dictation to Agent mode (Step 1).
            dictation.live_words(text.clone());
            bubble.set_partial(text);
        }
        SpeechEvent::Problem(message) => bubble.set_message(message),
    })
}

/// Enforces history retention and deletes recordings older than 14 days.
fn maintenance(db: &db::Db, paths: &paths::Paths, retention_days: u32) {
    match db.history_purge(retention_days) {
        Ok(0) => {}
        Ok(n) => log::info!("removed {n} history entries past the retention period"),
        Err(e) => log::warn!("history cleanup failed: {e}"),
    }
    let removed = paths::sweep_old_files(&paths.audio(), paths::AUDIO_MAX_AGE);
    if removed > 0 {
        log::info!("removed {removed} saved recordings older than 14 days");
    }
}

fn start_maintenance(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(MAINTENANCE_EVERY).await;
            let Some(state) = app.try_state::<AppState>() else { continue };
            let days = state.settings.get().history_retention_days;
            maintenance(&state.db, &state.paths, days);
        }
    });
}

fn sync_launch_at_login(app: &AppHandle, wanted: bool) {
    use tauri_plugin_autostart::ManagerExt;
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let launcher = app.autolaunch();
        match launcher.is_enabled() {
            Ok(enabled) if enabled == wanted => {}
            Ok(_) => {
                let result = if wanted { launcher.enable() } else { launcher.disable() };
                if let Err(e) = result {
                    log::warn!("could not update launch at login: {e}");
                }
            }
            Err(e) => log::warn!("could not read launch at login: {e}"),
        }
    });
}

fn on_run_event(app: &AppHandle, event: RunEvent) {
    match event {
        // Closing the last window keeps FlowShip in the menu bar; Quit passes an exit code. Only a real quit (an exit
        // code) tells the updater: the process is ending, so a new version that started well is confirmed now. A window
        // close leaves FlowShip running, and the updater's own timer confirms it a few seconds later.
        RunEvent::ExitRequested { code, api, .. } => {
            if code.is_some() {
                updater::exit_requested();
            } else {
                api.prevent_exit();
            }
        }
        // A click on the Dock icon while FlowShip runs.
        #[cfg(target_os = "macos")]
        RunEvent::Reopen { .. } => ui::reopen(app),
        RunEvent::Exit => {
            if let Some(state) = app.try_state::<AppState>() {
                state.engine.shutdown();
                // Before the process exits: ggml's Metal device asserts at exit if a model still holds GPU buffers.
                state.speech.shutdown();
            }
            voice::shutdown();
            if let Some(mcp) = app.try_state::<mcp::McpState>() {
                mcp.shutdown();
            }
            log::info!("FlowShip quit");
        }
        _ => {}
    }
}
