//! In-app updates: check quietly, download in the background, offer "Reload to
//! update" in the window and the menu bar menu, and relaunch into the new
//! version in one step. If the new version does not start, the old one comes back.
//!
//! The rules live in `flowship_core::{update, updates}` (which version replaces
//! which, which manifest to trust, how a download retries and resumes, when a
//! new version counts as started). The pieces here do the work:
//!
//! * `engine`: reads the manifest, downloads with resume and backoff, verifies
//!   the signature. No window, no Tauri; tested against a local server.
//! * `bundle` and `rollback` (macOS): unpack beside the app, check, swap in one
//!   step, keep the old version, and a watchdog that puts it back on failure.
//! * `installer` and `windows` (Windows, builder-windows W42): the verified
//!   installer is held, started per user in passive mode, and FlowShip quits; the
//!   installer starts it again. Windows cannot go back by itself yet.
//! * this file: the status the window shows, the schedule (launch, every six
//!   hours, on demand, when the network comes back), and the install click.
//!
//! Channels come from brand.json: Stable reads the latest release's manifest;
//! Dev reads the rolling dev-channel manifest and the Stable one and takes the
//! newest. Switching Dev to Stable installs the newest stable build even when its
//! number is lower.

mod engine;
mod store;
mod verify;

#[cfg(target_os = "macos")]
mod bundle;
#[cfg(any(target_os = "windows", test))]
mod installer;
#[cfg(target_os = "macos")]
mod rollback;
#[cfg(test)]
pub(crate) mod test_server;
#[cfg(target_os = "windows")]
mod windows;

use crate::settings::UpdateChannel;
use crate::state::AppState;
use engine::{Engine, Install};
use flowship_core::update::{Offer, Refusal, Verdict};
use flowship_core::updates::{self, Activity, Apply, Failure, Safe, Trigger};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};
#[cfg(not(target_os = "windows"))]
use tauri_plugin_updater::UpdaterExt;
use verify::Binding;

/// How soon after launch the first check runs, so startup is not slowed down.
const FIRST_CHECK_DELAY: Duration = Duration::from_secs(20);
/// How often the schedule looks at the clock. A check runs only when `updates::check_is_due` says so.
const TICK: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum UpdateState {
    Idle,
    Checking,
    /// Part of the bridge type; FlowShip downloads right away, so it goes straight to Downloading.
    #[allow(dead_code)]
    Available,
    Downloading,
    Ready,
    Error,
    UpToDate,
}

/// A version that did not start and was replaced by the one before it.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RolledBack {
    pub version: String,
    pub restored: String,
}

/// Matches `UpdateStatus` in bridge/types.ts.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateStatus {
    pub state: UpdateState,
    pub channel: UpdateChannel,
    pub current_version: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub progress: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// When the last check reached the server, in milliseconds since 1970.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_checked_at: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rolled_back: Option<RolledBack>,
}

#[derive(Clone)]
struct Ready {
    offer: Offer,
    package: PathBuf,
    channel: UpdateChannel,
}

pub struct Updates {
    status: Mutex<UpdateStatus>,
    ready: Mutex<Option<Ready>>,
    busy: AtomicBool,
    installing: AtomicBool,
    /// When the person was last warned that Flow is running a task; a second press soon after goes ahead.
    warned_at: Mutex<Option<Instant>>,
    /// Bumped when the channel changes so a check for the old channel is ignored.
    generation: AtomicU64,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    match m.lock() {
        Ok(g) => g,
        Err(poisoned) => poisoned.into_inner(),
    }
}

impl Updates {
    pub fn new(current_version: String, channel: UpdateChannel) -> Updates {
        Updates {
            status: Mutex::new(UpdateStatus {
                state: UpdateState::Idle,
                channel,
                current_version,
                version: None,
                notes: None,
                progress: None,
                message: None,
                last_checked_at: None,
                rolled_back: None,
            }),
            ready: Mutex::new(None),
            busy: AtomicBool::new(false),
            installing: AtomicBool::new(false),
            warned_at: Mutex::new(None),
            generation: AtomicU64::new(0),
        }
    }

    pub fn status(&self) -> UpdateStatus {
        lock(&self.status).clone()
    }

    fn set(&self, app: &AppHandle, f: impl FnOnce(&mut UpdateStatus)) -> UpdateStatus {
        let status = {
            let mut s = lock(&self.status);
            f(&mut s);
            s.clone()
        };
        let _ = app.emit("update", &status);
        status
    }
}

/* ------------------------------------------------------------ the setup */

fn data_dir(state: &AppState) -> PathBuf {
    state.paths.data.join("updates")
}

fn cache_dir(state: &AppState) -> PathBuf {
    state.paths.cache.join("updates")
}

/// Tauri's names for this computer.
fn os_arch() -> (&'static str, &'static str) {
    let os = if cfg!(target_os = "macos") {
        "darwin"
    } else if cfg!(target_os = "windows") {
        "windows"
    } else {
        "linux"
    };
    let arch = if cfg!(target_arch = "aarch64") { "aarch64" } else { "x86_64" };
    (os, arch)
}

/// The bundle kind in the manifest's platform keys (`darwin-aarch64-app`, `windows-x86_64-nsis`).
/// On Windows the NSIS installer's own entry comes first, then the plain `windows-x86_64` one (W42).
fn installer() -> Option<&'static str> {
    if cfg!(target_os = "macos") {
        Some("app")
    } else if cfg!(target_os = "windows") {
        Some("nsis")
    } else {
        None
    }
}

/// The manifests a channel reads, in order. Dev also reads Stable, so it is never held below the newest stable release.
fn manifests_for(channel: UpdateChannel) -> Vec<String> {
    let brand = crate::brand::brand();
    match channel {
        UpdateChannel::Stable => vec![brand.manifest_for("stable").to_string()],
        UpdateChannel::Dev => vec![brand.manifest_for("dev").to_string(), brand.manifest_for("stable").to_string()],
    }
}

/// The Stable update key: the one in tauri.conf.json, which the updater plugin reads too.
fn stable_key(app: &AppHandle) -> Option<String> {
    app.config().plugins.0.get("updater")?.get("pubkey")?.as_str().map(str::to_string)
}

fn build_engine(app: &AppHandle, state: &AppState, channel: UpdateChannel) -> Result<Engine, String> {
    let stable_key = stable_key(app).ok_or("The app has no update key.")?;
    let client = engine::client().map_err(|e| format!("The update client could not start: {e}"))?;
    let (os, arch) = os_arch();
    let memory = store::load_memory(&data_dir(state));
    Ok(Engine {
        client,
        cache: cache_dir(state),
        install: Install {
            current_version: state.updates.status().current_version,
            channel: channel.core(),
            os: os.into(),
            arch: arch.into(),
            installer: installer().map(str::to_string),
            stable_key,
            dev_key: crate::brand::brand().dev_update_key().map(str::to_string),
            known_bad: memory.known_bad,
            addresses: crate::models::Addresses::Https,
        },
        manifest_backoff: updates::MANIFEST_BACKOFF,
        download_backoff: updates::DOWNLOAD_BACKOFF,
        binding: Binding::Required,
    })
}

/* ------------------------------------------------------------ checking */

/// Checks now, as if the person asked: errors come back in plain words. Returns the status after the check (and download, if any).
pub async fn check(app: &AppHandle) -> UpdateStatus {
    check_with(app, Trigger::Manual).await
}

pub async fn check_with(app: &AppHandle, trigger: Trigger) -> UpdateStatus {
    let Some(state) = app.try_state::<AppState>() else {
        return UpdateStatus {
            state: UpdateState::Idle,
            channel: UpdateChannel::Stable,
            current_version: app.package_info().version.to_string(),
            version: None,
            notes: None,
            progress: None,
            message: None,
            last_checked_at: None,
            rolled_back: None,
        };
    };
    let updates = &state.updates;
    if updates.busy.swap(true, Ordering::SeqCst) {
        return updates.status();
    }
    let status = run_check(app, &state, trigger).await;
    updates.busy.store(false, Ordering::SeqCst);
    status
}

async fn run_check(app: &AppHandle, state: &AppState, trigger: Trigger) -> UpdateStatus {
    let updates = &state.updates;
    let channel = state.settings.get().update_channel;
    let generation = updates.generation.load(Ordering::SeqCst);
    if lock(&updates.ready).as_ref().is_some_and(|r| r.channel == channel) {
        return updates.status();
    }
    updates.set(app, |s| {
        s.state = UpdateState::Checking;
        s.channel = channel;
        s.message = None;
        s.progress = None;
    });

    let engine = match build_engine(app, state, channel) {
        Ok(e) => e,
        Err(why) => {
            log::warn!("updater could not start: {why}");
            return fail(app, state, Failure::NotInstalled, trigger, Some("Updates are not available in this build."));
        }
    };
    let verdict = match engine.check(&manifests_for(channel)).await {
        Ok(v) => v,
        Err(failure) => return fail(app, state, failure, trigger, None),
    };
    if updates.generation.load(Ordering::SeqCst) != generation {
        return updates.status();
    }
    record(app, state, true);
    state.set_offline(false);
    let offer = match verdict {
        Verdict::UpToDate => {
            drop_ready(app, state);
            return updates.set(app, |s| {
                s.state = UpdateState::UpToDate;
                s.version = None;
                s.notes = None;
            });
        }
        Verdict::Refused(refusal) => return refused(app, state, refusal, trigger),
        Verdict::Offer(offer) => offer,
    };

    log::info!("update {} found on the {} channel; downloading", offer.version, channel.id());
    updates.set(app, |s| {
        s.state = UpdateState::Downloading;
        s.version = Some(offer.version.clone());
        s.notes = offer.notes.clone();
        s.progress = Some(0.0);
    });
    let mut last_emit = Instant::now();
    let progress_app = app.clone();
    let mut progress = |got: u64, total: Option<u64>| {
        if last_emit.elapsed() < Duration::from_millis(250) {
            return;
        }
        last_emit = Instant::now();
        if let (Some(total), Some(state)) = (total, progress_app.try_state::<AppState>()) {
            let fraction = (got as f64 / total.max(1) as f64).min(0.99);
            state.updates.set(&progress_app, |s| s.progress = Some(fraction));
        }
    };
    let package = match engine.fetch_package(&offer, &mut progress).await {
        Ok(p) => p,
        Err(failure) => return fail(app, state, failure, trigger, None),
    };
    if updates.generation.load(Ordering::SeqCst) != generation {
        return updates.status();
    }
    engine.tidy(Some(&offer));
    *lock(&updates.ready) = Some(Ready { offer, package, channel });
    crate::tray::set_update_ready(app, true);
    updates.set(app, |s| {
        s.state = UpdateState::Ready;
        s.progress = Some(1.0);
    })
}

fn drop_ready(app: &AppHandle, state: &AppState) {
    if lock(&state.updates.ready).take().is_some() {
        crate::tray::set_update_ready(app, false);
    }
}

/// Remembers when the server was last reached (or how many tries in a row failed), for the schedule and for the window.
fn record(app: &AppHandle, state: &AppState, ok: bool) {
    let dir = data_dir(state);
    let mut memory = store::load_memory(&dir);
    let now = store::now_secs();
    memory.record(now, ok);
    store::save_memory(&dir, &memory);
    if ok {
        state.updates.set(app, |s| s.last_checked_at = Some(now * 1000));
    }
}

/// The server answered, but its manifest was not trusted. Quiet unless the person asked.
fn refused(app: &AppHandle, state: &AppState, refusal: Refusal, trigger: Trigger) -> UpdateStatus {
    log::warn!("update manifest refused: {refusal:?}");
    let message = updates::user_message(&Failure::Refused(refusal), trigger.is_manual());
    set_after_failure(app, state, message)
}

fn fail(app: &AppHandle, state: &AppState, failure: Failure, trigger: Trigger, custom: Option<&str>) -> UpdateStatus {
    log::info!("update {:?} did not work: {failure:?}", trigger);
    let network = matches!(failure, Failure::Offline | Failure::Unreachable | Failure::NotPublished | Failure::RanOutOfTries);
    if network {
        state.set_offline(matches!(failure, Failure::Offline));
        record(app, state, false);
    }
    let message = updates::user_message(&failure, trigger.is_manual()).map(|m| custom.map(str::to_string).unwrap_or(m));
    set_after_failure(app, state, message)
}

fn set_after_failure(app: &AppHandle, state: &AppState, message: Option<String>) -> UpdateStatus {
    state.updates.set(app, |s| {
        s.progress = None;
        match message {
            Some(m) => {
                s.state = UpdateState::Error;
                s.message = Some(m);
            }
            // Nobody asked, so nothing is said: the window shows what it showed before.
            None => {
                s.state = UpdateState::Idle;
                s.message = None;
            }
        }
    })
}

/* ------------------------------------------------------------ installing */

/// Whether Flow is running a task on the screen right now. This module cannot see that: the app connects the answer
/// (`set_flow_task_probe`). Until it is connected the answer is unknown, which an automatic install would treat as busy
/// and a click the person makes does not.
pub type FlowTaskProbe = fn(&AppHandle) -> Option<bool>;

static FLOW_TASK_PROBE: OnceLock<FlowTaskProbe> = OnceLock::new();

/// Connected in `lib.rs` to `agent::flow_task`: a run is going, a heard request is in its pause, planning or
/// run, a Ghost run holds an element, or something waits for the person.
pub fn set_flow_task_probe(probe: FlowTaskProbe) {
    let _ = FLOW_TASK_PROBE.set(probe);
}

/// How long after a warning a second press goes ahead.
const WARNING_VALID_FOR: Duration = Duration::from_secs(60);

/// What FlowShip is doing right now, as the install rules need it.
fn activity_now(app: &AppHandle, state: &AppState) -> Activity {
    Activity { dictating: state.bubble.snapshot().state.is_recording(), flow_task: FLOW_TASK_PROBE.get().and_then(|probe| probe(app)) }
}

/// May the click that asked to install go ahead? Never over a live dictation; while Flow runs a task the first
/// click gets a clear warning and the second, within a minute, goes ahead. `Ok(true)`: the person was warned and
/// pressed again, so they chose to go ahead whatever Flow is doing.
fn decide_install(app: &AppHandle, state: &AppState) -> Result<bool, String> {
    let chose = warned_recently(&state.updates.warned_at);
    install_gate(&activity_now(app, state), &state.updates.warned_at).map(|()| chose)
}

fn warned_recently(warned_at: &Mutex<Option<Instant>>) -> bool {
    lock(warned_at).is_some_and(|at| at.elapsed() < WARNING_VALID_FOR)
}

/// The last look, right before the step that cannot be taken back (the swap on the Mac, the plugin's install,
/// the installer on Windows). Reading, verifying and unpacking the update take seconds, and Flow may have started
/// something since the first look said it was free. Then the install gives up, with the warning a click during a
/// task gets, and the next press within a minute goes ahead. A person who was warned and pressed again (`chose`)
/// is not asked a second time, but a dictation that started meanwhile still stops the install.
fn last_look(activity: &Activity, chose: bool, warned_at: &Mutex<Option<Instant>>) -> Result<(), String> {
    match updates::safe_to_apply(activity, Apply::Clicked, chose) {
        Safe::Now => Ok(()),
        Safe::AskFirst(warning) => {
            *lock(warned_at) = Some(Instant::now());
            Err(warning)
        }
        Safe::Wait(why) => Err(why),
    }
}

/// `last_look` with the app's own answers.
fn look_again(app: &AppHandle, chose: bool) -> Result<(), String> {
    let state = app.try_state::<AppState>().ok_or("FlowShip is still starting.")?;
    last_look(&activity_now(app, &state), chose, &state.updates.warned_at)
}

/// The decision itself, apart from where the answers come from, so it is tested with made-up answers.
fn install_gate(activity: &Activity, warned_at: &Mutex<Option<Instant>>) -> Result<(), String> {
    let warned = warned_recently(warned_at);
    match updates::safe_to_apply(activity, Apply::Clicked, warned) {
        Safe::Now => {
            *lock(warned_at) = None;
            Ok(())
        }
        Safe::AskFirst(warning) => {
            *lock(warned_at) = Some(Instant::now());
            Err(warning)
        }
        Safe::Wait(why) => Err(why),
    }
}

/// Installs the downloaded update and relaunches. The new version replaces the old one in one step or not at all,
/// and if it does not start the old one is put back (macOS). On Windows the installer replaces FlowShip and starts
/// it again; it cannot put the old one back by itself (W42).
pub async fn install(app: &AppHandle) -> Result<(), String> {
    let state = app.try_state::<AppState>().ok_or("FlowShip is still starting.")?;
    if state.updates.installing.swap(true, Ordering::SeqCst) {
        return Err("The update is already being installed.".into());
    }
    let result = install_now(app, &state).await;
    state.updates.installing.store(false, Ordering::SeqCst);
    if let Err(message) = &result {
        // The update stays ready: the person can try again. The reason is shown with it.
        state.updates.set(app, |s| s.message = Some(message.clone()));
    }
    result
}

fn say(failure: Failure) -> String {
    updates::user_message(&failure, true).unwrap_or_default()
}

async fn install_now(app: &AppHandle, state: &AppState) -> Result<(), String> {
    let Some(ready) = lock(&state.updates.ready).clone() else {
        return Err("No update is ready to install yet.".into());
    };
    let chose = decide_install(app, state)?;
    let engine = build_engine(app, state, ready.channel)?;
    let key = engine.install.key_for(ready.offer.signer).ok_or_else(|| say(Failure::Damaged))?.to_string();
    // Read once. These bytes are verified, and these same bytes are what gets unpacked or handed to the installer.
    let bytes = match tokio::fs::read(&ready.package).await {
        Ok(b) => b,
        Err(e) => {
            log::warn!("the downloaded update could not be read: {e}");
            drop_ready(app, state);
            return Err(say(Failure::Damaged));
        }
    };
    let (signature, version) = (ready.offer.signature.clone(), ready.offer.version.clone());
    let verify = {
        let (key, signature, version) = (key.clone(), signature.clone(), version.clone());
        move |b: &[u8]| verify::verify_bytes(b, &signature, &key, &version, Binding::Required)
    };
    log::info!("installing update {version}");

    #[cfg(target_os = "macos")]
    {
        use rollback::{Apply as Plan, ApplyError};
        let exe = std::env::current_exe().map_err(|_| say(Failure::NotInstalled))?;
        let Some(installed) = bundle::bundle_of(&exe) else {
            return Err(say(Failure::NotInstalled));
        };
        let (id, from, dir) = (app.config().identifier.clone(), state.updates.status().current_version, data_dir(state));
        let (apply_bytes, apply_version) = (bytes.clone(), version.clone());
        // The last look runs inside the install, after the new version is unpacked and right before the swap.
        let (looker, said) = (app.clone(), std::sync::Arc::new(Mutex::new(None::<String>)));
        let why_not = said.clone();
        let applied = tauri::async_runtime::spawn_blocking(move || {
            let watch = rollback::Watch::default();
            let go = || match look_again(&looker, chose) {
                Ok(()) => true,
                Err(why) => {
                    *lock(&why_not) = Some(why);
                    false
                }
            };
            rollback::apply_if(
                &Plan { bytes: &apply_bytes, app: &installed, bundle_id: &id, version: &apply_version, from: &from, dir: &dir, watch: &watch, now_secs: store::now_secs() },
                &verify,
                &go,
            )
        })
        .await
        .map_err(|_| say(Failure::InstallFailed))?;
        match applied {
            Ok(()) => {
                state.engine.shutdown();
                app.restart();
            }
            // Flow started something while the update was unpacked: nothing was changed, and the update stays ready.
            Err(ApplyError::NotNow) => {
                log::info!("the update was not installed: FlowShip became busy while it was prepared");
                return Err(lock(&said).take().unwrap_or_else(|| "FlowShip became busy, so the update was not installed. Press Reload to update again.".into()));
            }
            Err(ApplyError::Damaged) => {
                let _ = std::fs::remove_file(&ready.package);
                drop_ready(app, state);
                return Err(say(Failure::Damaged));
            }
            Err(ApplyError::NotThisApp(why)) => {
                // It verifies but is not this app at this version. Drop it and never try this version again,
                // or the same file would be fetched every six hours.
                log::warn!("the update package is not usable: {why}");
                let _ = std::fs::remove_file(&ready.package);
                drop_ready(app, state);
                remember_bad(state, &version);
                return Err(say(Failure::NotThisApp));
            }
            Err(ApplyError::ReadOnly) => return Err(say(Failure::ReadOnly)),
            Err(ApplyError::Failed(why)) => {
                log::warn!("update not installed: {why}");
                return Err(say(Failure::InstallFailed));
            }
            // The folder is not ours to change (installed by an administrator): the updater plugin can ask for a password.
            Err(ApplyError::NeedsPrivileges) => log::info!("the app folder needs privileges; using the updater plugin"),
        }
    }
    #[cfg(not(target_os = "macos"))]
    if let Err(e) = verify(&bytes) {
        log::warn!("the downloaded update does not pass its check: {e}");
        let _ = std::fs::remove_file(&ready.package);
        drop_ready(app, state);
        return Err(say(Failure::Damaged));
    }
    // Windows: these verified bytes are the installer FlowShip starts itself (builder-windows, W42).
    #[cfg(target_os = "windows")]
    return run_windows_installer(app, state, &ready, bytes, chose).await;
    #[cfg(not(target_os = "windows"))]
    install_with_plugin(app, state, &ready, &key, bytes, chose).await.map_err(|e| {
        log::warn!("update install failed: {e}");
        say(Failure::InstallFailed)
    })
}

/// Windows: starts the verified installer (per user, passive, FlowShip started again when it is done) and quits.
/// A package that verifies but is not a Windows program is dropped and its version remembered, as on the Mac for a
/// package that is not this app. Windows cannot go back by itself if the new version does not start (W42).
#[cfg(target_os = "windows")]
async fn run_windows_installer(app: &AppHandle, state: &AppState, ready: &Ready, bytes: Vec<u8>, chose: bool) -> Result<(), String> {
    let version = ready.offer.version.clone();
    if !installer::is_windows_program(&bytes) {
        log::warn!("the update package for {version} is not a Windows program");
        let _ = std::fs::remove_file(&ready.package);
        drop_ready(app, state);
        remember_bad(state, &version);
        return Err(say(Failure::NotThisApp));
    }
    let app_dir = std::env::current_exe().ok().and_then(|exe| exe.parent().map(std::path::Path::to_path_buf)).ok_or_else(|| say(Failure::NotInstalled))?;
    // The last look, before anything of the running app is stopped for the installer.
    look_again(app, chose)?;
    // The voice worker runs from the app's folder: it stops first, so the installer can replace it.
    crate::voice::shutdown();
    let (dir, target) = (cache_dir(state), ready.offer.target.clone());
    let started = tauri::async_runtime::spawn_blocking(move || windows::start(&dir, &app_dir, &version, &target, &bytes)).await.map_err(|_| say(Failure::InstallFailed))?;
    if let Err(why) = started {
        log::warn!("update not installed: {why}");
        return Err(say(Failure::InstallFailed));
    }
    log::info!("the installer started; FlowShip quits so it can be replaced");
    app.exit(0);
    Ok(())
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn remember_bad(state: &AppState, version: &str) {
    store::mark_bad(&data_dir(state), version);
}

/// The rules the plugin's answer must meet before its install runs (not on Windows, which runs its installer itself, W42): the same version in full (so an older signed
/// installer cannot be labelled as the new one, and a dev build cannot be labelled as the release), the same signature
/// and the same address as what was announced and downloaded. Apart from the plugin so it is tested without one.
#[cfg(any(not(target_os = "windows"), test))]
fn plugin_agrees(version: &str, signature: &str, url: &str, offer: &Offer) -> Result<(), String> {
    let same_version = match (flowship_core::update::Version::parse(version), flowship_core::update::Version::parse(&offer.version)) {
        (Some(a), Some(b)) => a == b,
        _ => false,
    };
    if !same_version || signature != offer.signature || url != offer.url {
        return Err("The release changed since it was downloaded, so it was not installed.".into());
    }
    Ok(())
}

/// The updater plugin's own install: used on a Mac whose app folder needs an administrator (Windows starts its
/// installer itself, W42).
/// The bytes were already verified here with the rules of every install path (the right key for the build, the
/// signature bound to the exact version). The plugin is asked for the same release again and must agree with what
/// was announced, so an older signed installer cannot be passed off as the new version.
#[cfg(not(target_os = "windows"))]
async fn install_with_plugin(app: &AppHandle, state: &AppState, ready: &Ready, key: &str, bytes: Vec<u8>, chose: bool) -> Result<(), String> {
    let wanted = flowship_core::update::Version::parse(&ready.offer.version).ok_or("The version is not readable.")?;
    let mut found = None;
    for manifest in manifests_for(ready.channel) {
        let url: tauri::Url = manifest.parse().map_err(|_| "The update address is not valid.".to_string())?;
        let wanted = wanted.clone();
        let updater = app
            .updater_builder()
            .endpoints(vec![url])
            .and_then(|b| b.pubkey(key).version_comparator(move |_current, remote| flowship_core::update::Version::parse(&remote.version.to_string()).is_some_and(|v| v == wanted)).build())
            .map_err(|e| e.to_string())?;
        if let Ok(Some(update)) = updater.check().await {
            found = Some(update);
            break;
        }
    }
    let update = found.ok_or("The release is no longer listed.")?;
    plugin_agrees(&update.version, &update.signature, update.download_url.as_str(), &ready.offer)?;
    // The last look: the plugin was asked over the network, which took a moment.
    look_again(app, chose)?;
    let installed = tauri::async_runtime::spawn_blocking(move || update.install(&bytes)).await.map_err(|e| e.to_string())?;
    installed.map_err(|e| e.to_string())?;
    state.engine.shutdown();
    app.restart();
}

pub fn install_in_background(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        if let Err(e) = install(&app).await {
            log::info!("{e}");
            // From the menu bar there may be no window to show the reason in: open it.
            crate::ui::show_main(&app);
        }
    });
}

/// Checks without blocking. `manual`: the user asked from the menu, so show the window too.
pub fn check_in_background(app: AppHandle, manual: bool) {
    if manual {
        crate::ui::show_main(&app);
    }
    tauri::async_runtime::spawn(async move {
        check_with(&app, if manual { Trigger::Manual } else { Trigger::Timer }).await;
    });
}

/// The user switched Stable and Dev: forget a download for the other channel and check again.
pub fn channel_changed(app: &AppHandle) {
    let Some(state) = app.try_state::<AppState>() else { return };
    let channel = state.settings.get().update_channel;
    state.updates.generation.fetch_add(1, Ordering::SeqCst);
    let stale = lock(&state.updates.ready).as_ref().is_some_and(|r| r.channel != channel);
    if stale {
        *lock(&state.updates.ready) = None;
        crate::tray::set_update_ready(app, false);
    }
    state.updates.set(app, |s| {
        s.state = UpdateState::Idle;
        s.channel = channel;
        s.version = None;
        s.notes = None;
        s.progress = None;
        s.message = None;
    });
    // A check already running for the old channel finishes first; queue a fresh one after it.
    // The person just switched, so a failure is told plainly.
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        for _ in 0..60 {
            let busy = app.try_state::<AppState>().is_some_and(|s| s.updates.busy.load(Ordering::SeqCst));
            if !busy {
                break;
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        check_with(&app, Trigger::Manual).await;
    });
}

/* ------------------------------------------------------------ the schedule */

/// Is the update host reachable? A plain connection, no request: used only while offline, to notice the network coming back.
fn reachable() -> bool {
    use std::net::{TcpStream, ToSocketAddrs};
    let manifest = crate::brand::brand().manifest_for("stable").to_string();
    let Some(host) = manifest.parse::<tauri::Url>().ok().and_then(|u| u.host_str().map(str::to_string)) else { return false };
    let Ok(mut addrs) = (host.as_str(), 443).to_socket_addrs() else { return false };
    addrs.any(|a| TcpStream::connect_timeout(&a, Duration::from_secs(3)).is_ok())
}

fn allowed(app: &AppHandle) -> bool {
    app.try_state::<AppState>().is_some_and(|s| s.settings.get().check_for_updates)
}

/// Checks at launch (after a short delay), when the clock says one is due (every six hours, sooner after a failure),
/// and when the network comes back after a failed check. Also settles what the last update did.
pub fn start_background(app: AppHandle) {
    startup(&app);
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(FIRST_CHECK_DELAY).await;
        let mut first = true;
        loop {
            if allowed(&app)
                && let Some(state) = app.try_state::<AppState>()
            {
                let memory = store::load_memory(&data_dir(&state));
                let due = memory.is_due(store::now_secs());
                if first || due {
                    check_with(&app, if first { Trigger::Launch } else { Trigger::Timer }).await;
                } else if state.offline() && tauri::async_runtime::spawn_blocking(reachable).await.unwrap_or(false) {
                    check_with(&app, Trigger::NetworkBack).await;
                }
                first = false;
            }
            tokio::time::sleep(TICK).await;
        }
    });
}

/// The window saw the network come back (the browser's `online` event). Checks if the last check did not work.
pub fn network_back(app: &AppHandle) {
    let Some(state) = app.try_state::<AppState>() else { return };
    if !allowed(app) {
        return;
    }
    let memory = store::load_memory(&data_dir(&state));
    if memory.failures == 0 && memory.last_ok_secs.is_some() {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        check_with(&app, Trigger::NetworkBack).await;
    });
}

#[tauri::command]
pub async fn updates_network_back(app: AppHandle) -> Result<(), String> {
    network_back(&app);
    Ok(())
}

/// The window has shown the "went back to the previous version" notice.
#[tauri::command]
pub async fn updates_dismiss_notice(app: AppHandle) -> Result<(), String> {
    if let Some(state) = app.try_state::<AppState>() {
        state.updates.set(&app, |s| s.rolled_back = None);
    }
    Ok(())
}

/// The first call of `run`, before logging, plugins, the database and everything else: if this launch is the new
/// version right after an update, record its process id so the watchdog can stop exactly this process if it hangs.
pub fn report_start(data_dir: &std::path::Path) {
    #[cfg(target_os = "macos")]
    rollback::report_start(&data_dir.join("updates"), std::process::id());
    #[cfg(not(target_os = "macos"))]
    let _ = data_dir;
}

/// FlowShip is really quitting (a menu Quit, or anything else that passes an exit code): the process is about to end,
/// and a version that got as far as being healthy has started well, so it is confirmed now. The run loop calls this
/// only for a request that carries an exit code and before the process is told to exit. It is not called when the last
/// window closes and FlowShip stays in the menu bar: that leaves the process running, and the updater's own timer
/// confirms the version a few seconds later (confirming at the window close could delete the old copy just before a
/// crash that follows).
pub fn exit_requested() {
    #[cfg(target_os = "macos")]
    rollback::confirm_if_healthy();
}

/// At launch: if this run follows an update, say it started (and confirm after it has run a few seconds, or on a
/// normal exit), or report that the previous version was put back. Also clears downloads that are no longer needed.
fn startup(app: &AppHandle) {
    let Some(state) = app.try_state::<AppState>() else { return };
    let dir = data_dir(&state);
    let running = state.updates.status().current_version;
    #[cfg(target_os = "macos")]
    {
        use flowship_core::updates::Startup;
        match rollback::begin(&dir, &running, std::process::id()) {
            Startup::Confirm { after } => {
                rollback::confirm_on_exit(&dir);
                let app = app.clone();
                tauri::async_runtime::spawn(async move { confirm_when_healthy(app, after).await });
            }
            Startup::RolledBack { failed, restored, reason } => {
                log::warn!("version {failed} did not start; went back to {restored} ({})", reason.unwrap_or_default());
                rollback::acknowledge_rollback(&dir, &failed);
                state.updates.set(app, |s| s.rolled_back = Some(RolledBack { version: failed, restored }));
            }
            Startup::Superseded => {
                // This is the version that was rolled back, still starting from files that were replaced.
                log::warn!("this version was rolled back while it was starting; leaving");
                // The restored version handed over to this one and exited: start it again (once) as this one leaves.
                rollback::leave_superseded(&dir, rollback::open_after_exit);
                std::process::exit(0);
            }
            Startup::Nothing | Startup::Discard => {}
        }
    }
    // Windows: helpers set aside for the last install are removed, or put back if it did not finish (W42).
    #[cfg(target_os = "windows")]
    if let Some(app_dir) = std::env::current_exe().ok().and_then(|exe| exe.parent().map(std::path::Path::to_path_buf)) {
        windows::tidy_helpers(&app_dir);
    }
    // Packages for this version or older are not needed any more; a newer one stays so it can be used or resumed.
    engine::tidy_stale(&cache_dir(&state), &running);
    let _ = &dir;
}

/// The new version has started. Once its main thread answers and the speech engine is up it is healthy, and from then
/// on a normal exit confirms it. After it has run a few seconds it confirms, which stops the watchdog and deletes the
/// kept old version.
#[cfg(target_os = "macos")]
async fn confirm_when_healthy(app: AppHandle, after: Duration) {
    tokio::time::sleep(Duration::from_secs(1)).await;
    let (tx, rx) = tokio::sync::oneshot::channel();
    if app
        .run_on_main_thread(move || {
            let _ = tx.send(());
        })
        .is_err()
    {
        return;
    }
    if tokio::time::timeout(Duration::from_secs(10), rx).await.is_err() {
        log::warn!("the main thread did not answer; the update is not confirmed");
        return;
    }
    let Some(state) = app.try_state::<AppState>() else { return };
    if !state.engine.is_available() {
        log::warn!("the speech engine did not start; the update is not confirmed");
        return;
    }
    rollback::mark_healthy();
    tokio::time::sleep(after.saturating_sub(Duration::from_secs(1))).await;
    if rollback::confirm(&data_dir(&state)) {
        log::info!("the update started and is confirmed");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn updater_status_serializes_like_the_bridge() {
        let s = UpdateStatus {
            state: UpdateState::UpToDate,
            channel: UpdateChannel::Dev,
            current_version: "0.1.0".into(),
            version: None,
            notes: None,
            progress: Some(1.0),
            message: None,
            last_checked_at: Some(1_700_000_000_000),
            rolled_back: None,
        };
        assert_eq!(serde_json::to_value(&s).unwrap(), json!({ "state": "up-to-date", "channel": "dev", "currentVersion": "0.1.0", "progress": 1.0, "lastCheckedAt": 1_700_000_000_000u64 }));
        let back = UpdateStatus { rolled_back: Some(RolledBack { version: "0.1.3".into(), restored: "0.1.2".into() }), last_checked_at: None, progress: None, ..s };
        assert_eq!(serde_json::to_value(&back).unwrap()["rolledBack"], json!({ "version": "0.1.3", "restored": "0.1.2" }));
    }

    #[test]
    fn updater_a_click_during_a_flow_task_is_warned_first_and_goes_ahead_on_the_second_press() {
        let warned = Mutex::new(None);
        let task = Activity { dictating: false, flow_task: Some(true) };
        let first = install_gate(&task, &warned).unwrap_err();
        assert!(first.contains("stops it"), "{first}");
        assert_eq!(install_gate(&task, &warned), Ok(()), "pressed again right away: go ahead");
        // The warning is used up: the next task asks again.
        assert!(install_gate(&task, &warned).is_err());
        // Nothing connected yet (unknown) is treated like a task that may be running: warned first, then ahead.
        let unknown = Activity { dictating: false, flow_task: None };
        let warned_once = Mutex::new(None);
        assert!(install_gate(&unknown, &warned_once).unwrap_err().contains("may be working"));
        assert_eq!(install_gate(&unknown, &warned_once), Ok(()));
        let dictating = Activity { dictating: true, flow_task: None };
        assert!(install_gate(&dictating, &Mutex::new(Some(Instant::now()))).unwrap_err().contains("dictating"));
        // An old warning does not count.
        let stale = Mutex::new(Instant::now().checked_sub(WARNING_VALID_FOR + Duration::from_secs(1)));
        assert!(install_gate(&task, &stale).is_err());
    }

    /// The race the review found: Flow was free when the install began and started something while the update was
    /// read, verified and unpacked. The last look, right before the step that cannot be taken back, gives up.
    #[test]
    fn updater_an_install_that_began_while_flow_was_free_gives_up_when_flow_became_busy_meanwhile() {
        let free = Activity { dictating: false, flow_task: Some(false) };
        let task = Activity { dictating: false, flow_task: Some(true) };
        let warned = Mutex::new(None);
        // The first look: free, so the install begins, and the person was not warned.
        assert!(!warned_recently(&warned));
        assert_eq!(install_gate(&free, &warned), Ok(()));
        // Still free at the last look: it goes ahead.
        assert_eq!(last_look(&free, false, &warned), Ok(()));
        // Flow started a task meanwhile: the install gives up with the warning a click during a task gets.
        let why = last_look(&task, false, &warned).unwrap_err();
        assert!(why.contains("Flow is working on a task") && why.contains("again"), "{why}");
        // That counts as the warning: the next press goes ahead at the first look, and at the last one too.
        assert!(warned_recently(&warned));
        assert_eq!(install_gate(&task, &warned), Ok(()));
        assert_eq!(last_look(&task, true, &warned), Ok(()), "the person chose to go ahead: not asked twice");
        // A dictation that started meanwhile stops it, also for a person who chose to go ahead.
        let dictating = Activity { dictating: true, flow_task: Some(false) };
        for chose in [false, true] {
            assert!(last_look(&dictating, chose, &warned).unwrap_err().contains("dictating"));
        }
        // Nothing can say (the probe is not connected): treated as busy, as at the first look.
        let unknown = Activity { dictating: false, flow_task: None };
        assert!(last_look(&unknown, false, &Mutex::new(None)).unwrap_err().contains("may be working"));

        // Every way to install takes the last look right before its own step that cannot be taken back.
        let code: String = include_str!("updater.rs").split("#[cfg(test)]\nmod tests").next().unwrap_or_default().lines().filter(|l| !l.trim_start().starts_with("//")).collect::<Vec<_>>().join(" ");
        let code: String = code.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(code.contains("let chose = decide_install(app, state)?;"));
        assert!(code.contains("let go = || match look_again(&looker, chose) {"));
        assert!(code.contains("rollback::apply_if(") && code.contains("&verify, &go,") && !code.contains("rollback::apply("), "the Mac install looks again before the swap");
        let at = |needle: &str| code.find(needle).unwrap_or_else(|| panic!("updater.rs no longer has: {needle}"));
        assert!(at("look_again(app, chose)?; let installed = tauri::async_runtime::spawn_blocking(move || update.install(&bytes))") > 0, "the plugin install");
        assert!(at("look_again(app, chose)?; crate::voice::shutdown();") < at("windows::start(&dir, &app_dir, &version, &target, &bytes)"), "the Windows installer");
        assert_eq!(code.matches("fn activity_now(").count(), 1);
        assert!(code.contains("last_look(&activity_now(app, &state), chose, &state.updates.warned_at)"), "the same answers as the first look");
    }

    fn offer(version: &str, signature: &str, url: &str) -> Offer {
        Offer { version: version.into(), notes: None, target: "windows-x86_64".into(), url: url.into(), signature: signature.into(), signer: flowship_core::update::Signer::Stable }
    }

    #[test]
    fn updater_the_plugin_install_path_applies_the_same_version_rules() {
        let wanted = offer("0.2.5", "sig-a", "https://github.com/o/r/releases/download/v0.2.5/FlowShip-setup.exe");
        let agrees = |v: &str, sig: &str, url: &str| plugin_agrees(v, sig, url, &wanted);
        assert_eq!(agrees("0.2.5", "sig-a", &wanted.url), Ok(()));
        assert_eq!(agrees("v0.2.5", "sig-a", &wanted.url), Ok(()), "a leading v is the same version");
        // An older signed installer labelled as the new version: the plugin reads its real version.
        assert!(agrees("0.2.1", "sig-a", &wanted.url).is_err());
        // A dev build passed off as the release, or the other way round: the prerelease part counts.
        assert!(agrees("0.2.5-dev.9", "sig-a", &wanted.url).is_err());
        assert!(plugin_agrees("0.2.5", "sig-a", &wanted.url, &offer("0.2.5-dev.9", "sig-a", &wanted.url)).is_err());
        // A different signature or address than the one that was verified and downloaded.
        assert!(agrees("0.2.5", "sig-b", &wanted.url).is_err());
        assert!(agrees("0.2.5", "sig-a", "https://example.com/other.exe").is_err());
        assert!(agrees("soon", "sig-a", &wanted.url).is_err());
    }

    /// The body of `fn name` in lib.rs: from its signature to the next top-level item.
    fn lib_fn(name: &str) -> String {
        let lib = include_str!("lib.rs");
        let start = lib.find(&format!("fn {name}(")).unwrap_or_else(|| panic!("lib.rs has no fn {name}"));
        let rest = &lib[start..];
        let end = rest[1..].find("\n}\n").map(|i| i + 1).unwrap_or(rest.len());
        rest[..end].to_string()
    }

    #[test]
    fn updater_the_start_report_comes_before_anything_that_can_wait() {
        // The whole point of recording the process id at once is that nothing slow or stuck runs before it. Moving the
        // call down would pass every other test, so its place in `run` is pinned here.
        let run = lib_fn("run");
        let at = |needle: &str| run.find(needle).unwrap_or_else(|| panic!("`{needle}` is not in run()"));
        let report = at("updater::report_start(");
        for later in ["logging::init(", "tauri::Builder::default()", ".plugin(", ".setup(", "app.run("] {
            if run.contains(later) {
                assert!(report < at(later), "updater::report_start must come before {later}");
            }
        }
        assert!(report < at("log::info!"), "before the first log line");
    }

    #[test]
    fn updater_only_a_real_quit_tells_the_updater_and_before_the_process_is_told_to_exit() {
        let handler = lib_fn("on_run_event");
        let call = handler.find("updater::exit_requested()").expect("the run loop tells the updater about a real quit");
        let arm = handler.find("RunEvent::ExitRequested").expect("the exit request arm");
        let exit_arm = handler.find("RunEvent::Exit =>").expect("the exit arm");
        assert!(arm < call, "the call is inside the exit request arm");
        // Inside the branch that has an exit code, and nowhere else: no closing brace between the condition and the call.
        let condition = handler[..call].rfind("if code.is_some()").expect("the call sits in a branch that checks for an exit code");
        assert!(arm < condition, "the condition is in the exit request arm");
        assert!(!handler[condition..call].contains('}'), "the call is directly inside `if code.is_some()`, not after it");
        // The window-close case still keeps FlowShip running, and never reaches the updater.
        let prevent = handler.find("prevent_exit()").expect("closing the last window still keeps FlowShip in the menu bar");
        let else_at = handler[call..].find("else").map(|i| i + call).expect("the other case is an else branch");
        assert!(else_at < prevent, "prevent_exit belongs to the else branch, the case with no exit code");
        // Before the process is told to exit and shuts things down.
        assert!(call < exit_arm, "before the exit arm runs");
        assert!(!handler[..call].contains("app.exit(") && !handler[..call].contains("process::exit("), "nothing has already told the process to exit");
    }

    #[test]
    fn updater_the_superseded_arm_asks_for_the_restart_before_the_process_exits() {
        let source = include_str!("updater.rs");
        let arm = source.find("Startup::Superseded =>").expect("the superseded arm");
        let rest = &source[arm..];
        let leave = rest.find("rollback::leave_superseded(&dir, rollback::open_after_exit)").expect("the restart decision is taken in the superseded arm");
        let exit = rest.find("std::process::exit(0)").expect("and then the process leaves");
        assert!(leave < exit, "the restored version is started before this one exits");
    }

    #[test]
    fn updater_dev_reads_two_manifests_and_stable_one() {
        assert_eq!(manifests_for(UpdateChannel::Stable).len(), 1);
        let dev = manifests_for(UpdateChannel::Dev);
        assert_eq!(dev.len(), 2);
        assert!(dev[0].contains("dev-channel"), "{dev:?}");
        assert_eq!(dev[1], manifests_for(UpdateChannel::Stable)[0]);
        // Every address is one the rules would trust.
        for url in dev {
            assert!(flowship_core::update::is_trusted_url(&url, false), "{url}");
        }
    }

    #[test]
    fn updater_the_app_has_one_update_key_and_the_core_rules_can_read_it() {
        let config: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let key = config["plugins"]["updater"]["pubkey"].as_str().unwrap();
        assert!(flowship_core::update::public_key_id(key).is_ok(), "the key in tauri.conf.json must be readable");
        assert!(minisign_verify::PublicKey::decode(&String::from_utf8(flowship_core::update::base64_decode(key).unwrap()).unwrap()).is_ok());
    }
}
