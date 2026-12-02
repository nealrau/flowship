//! In-app updates, like Claude Desktop: check quietly at launch and every six
//! hours, download in the background, then offer "Update FlowShip" in the
//! window and the menu bar menu. One click installs and relaunches.
//!
//! Channels come from brand.json (stable: master releases; dev: the rolling
//! dev-channel manifest). `flowship_core::update::should_offer` decides which
//! versions to offer, including going back to Stable from a dev build even
//! when the stable version number is lower.

use crate::settings::UpdateChannel;
use crate::state::AppState;
use serde::Serialize;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_updater::UpdaterExt;

const FIRST_CHECK_DELAY: Duration = Duration::from_secs(20);
const CHECK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);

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
}

struct Ready {
    update: tauri_plugin_updater::Update,
    bytes: Vec<u8>,
    channel: UpdateChannel,
}

pub struct Updates {
    status: Mutex<UpdateStatus>,
    ready: Mutex<Option<Ready>>,
    busy: AtomicBool,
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
            status: Mutex::new(UpdateStatus { state: UpdateState::Idle, channel, current_version, version: None, notes: None, progress: None, message: None }),
            ready: Mutex::new(None),
            busy: AtomicBool::new(false),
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

/// Checks now; returns the status after the check (and download, if any).
pub async fn check(app: &AppHandle) -> UpdateStatus {
    let Some(state) = app.try_state::<AppState>() else {
        return UpdateStatus {
            state: UpdateState::Idle,
            channel: UpdateChannel::Stable,
            current_version: app.package_info().version.to_string(),
            version: None,
            notes: None,
            progress: None,
            message: None,
        };
    };
    let updates = &state.updates;
    if updates.busy.swap(true, Ordering::SeqCst) {
        return updates.status();
    }
    let status = run_check(app, &state).await;
    updates.busy.store(false, Ordering::SeqCst);
    status
}

async fn run_check(app: &AppHandle, state: &AppState) -> UpdateStatus {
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

    let manifest = crate::brand::brand().manifest_for(channel.id()).to_string();
    let Ok(url) = manifest.parse::<tauri::Url>() else {
        return fail(app, state, "The update address is not valid.");
    };
    let core_channel = channel.core();
    let updater = app.updater_builder().endpoints(vec![url]).and_then(|b| {
        b.version_comparator(move |current, remote| flowship_core::update::should_offer(&current.to_string(), &remote.version.to_string(), core_channel))
            .build()
    });
    let updater = match updater {
        Ok(u) => u,
        Err(e) => {
            log::warn!("updater could not start: {e}");
            return fail(app, state, "Updates are not available in this build.");
        }
    };
    let found = match updater.check().await {
        Ok(found) => found,
        Err(e) => {
            log::warn!("update check failed: {e}");
            if is_network(&e) {
                state.set_offline(true);
            }
            return fail(app, state, "Could not check for updates. FlowShip will try again later.");
        }
    };
    state.set_offline(false);
    let Some(update) = found else {
        return updates.set(app, |s| {
            s.state = UpdateState::UpToDate;
            s.version = None;
            s.notes = None;
        });
    };
    if updates.generation.load(Ordering::SeqCst) != generation {
        return updates.status();
    }
    log::info!("update {} found on the {} channel; downloading", update.version, channel.id());
    let version = update.version.clone();
    let notes = update.body.clone().filter(|b| !b.trim().is_empty());
    updates.set(app, |s| {
        s.state = UpdateState::Downloading;
        s.version = Some(version.clone());
        s.notes = notes.clone();
        s.progress = Some(0.0);
    });

    let mut received: u64 = 0;
    let mut last_emit = Instant::now();
    let progress_app = app.clone();
    let bytes = update
        .download(
            |chunk, total| {
                received += chunk as u64;
                if last_emit.elapsed() < Duration::from_millis(250) {
                    return;
                }
                last_emit = Instant::now();
                if let (Some(total), Some(state)) = (total, progress_app.try_state::<AppState>()) {
                    let progress = (received as f64 / total.max(1) as f64).min(0.99);
                    state.updates.set(&progress_app, |s| s.progress = Some(progress));
                }
            },
            || {},
        )
        .await;
    let bytes = match bytes {
        Ok(b) => b,
        Err(e) => {
            log::warn!("update download failed: {e}");
            if is_network(&e) {
                state.set_offline(true);
            }
            return fail(app, state, "The update could not be downloaded. FlowShip will try again later.");
        }
    };
    if updates.generation.load(Ordering::SeqCst) != generation {
        return updates.status();
    }
    *lock(&updates.ready) = Some(Ready { update, bytes, channel });
    crate::tray::set_update_ready(app, true);
    updates.set(app, |s| {
        s.state = UpdateState::Ready;
        s.progress = Some(1.0);
    })
}

fn is_network(e: &tauri_plugin_updater::Error) -> bool {
    match e {
        tauri_plugin_updater::Error::Reqwest(r) => r.is_connect() || r.is_timeout(),
        tauri_plugin_updater::Error::Network(_) => true,
        _ => false,
    }
}

fn fail(app: &AppHandle, state: &AppState, message: &str) -> UpdateStatus {
    state.updates.set(app, |s| {
        s.state = UpdateState::Error;
        s.progress = None;
        s.message = Some(message.to_string());
    })
}

/// Installs the downloaded update and relaunches. On Windows the installer
/// closes FlowShip itself.
pub async fn install(app: &AppHandle) -> Result<(), String> {
    let state = app.try_state::<AppState>().ok_or("FlowShip is still starting.")?;
    let ready = lock(&state.updates.ready).take();
    let Some(ready) = ready else {
        return Err("No update is ready to install yet.".into());
    };
    log::info!("installing update {}", ready.update.version);
    let Ready { update, bytes, .. } = ready;
    let installed = tauri::async_runtime::spawn_blocking(move || update.install(&bytes)).await;
    match installed {
        Ok(Ok(())) => {
            state.engine.shutdown();
            app.restart();
        }
        Ok(Err(e)) => {
            log::warn!("update install failed: {e}");
            crate::tray::set_update_ready(app, false);
            fail(app, &state, "The update could not be installed. FlowShip will download it again.");
            Err("The update could not be installed.".into())
        }
        Err(_) => Err("The update could not be installed.".into()),
    }
}

pub fn install_in_background(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        if let Err(e) = install(&app).await {
            log::info!("{e}");
        }
    });
}

/// Checks without blocking. `manual`: the user asked from the menu, so show the window too.
pub fn check_in_background(app: AppHandle, manual: bool) {
    if manual {
        crate::ui::show_main(&app);
    }
    tauri::async_runtime::spawn(async move {
        check(&app).await;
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
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        for _ in 0..60 {
            let busy = app.try_state::<AppState>().is_some_and(|s| s.updates.busy.load(Ordering::SeqCst));
            if !busy {
                break;
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        check(&app).await;
    });
}

/// Checks at launch (after a short delay) and every six hours while allowed.
pub fn start_background(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(FIRST_CHECK_DELAY).await;
        loop {
            let allowed = app.try_state::<AppState>().is_some_and(|s| s.settings.get().check_for_updates);
            if allowed {
                check(&app).await;
            }
            tokio::time::sleep(CHECK_EVERY).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn status_serializes_like_the_bridge() {
        let s = UpdateStatus {
            state: UpdateState::UpToDate,
            channel: UpdateChannel::Dev,
            current_version: "0.1.0".into(),
            version: None,
            notes: None,
            progress: Some(1.0),
            message: None,
        };
        assert_eq!(serde_json::to_value(&s).unwrap(), json!({ "state": "up-to-date", "channel": "dev", "currentVersion": "0.1.0", "progress": 1.0 }));
    }
}
