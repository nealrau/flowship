//! The setup's one pass (idea 11, the owner's rule: everything is fetched by the install). Owner: builder-device.
//!
//! After the device choice, the setup fetches everything the chosen profile needs that is not on the disk yet
//! (`deps::needed`), in one pass: the total said first and the free space checked before anything starts, several
//! files at once, every file verified by size and SHA-256, a dropped connection resumed, a wrong file refused and
//! fetched again, and a file that still fails leaves the others installed and names the function that waits for it.
//! It uses the one download engine (`models::fetch_file`).
//!
//! After the pass nothing starts a download by itself, except FlowShip's own updates (idea 15; `deps::APP_UPDATES`): a function whose file is missing says so and offers the one
//! button, which runs this same pass for what is missing. Changing the device choice runs it for the difference. A
//! person who updates from a version without the pass sees it once, only if something their profile needs is missing.
//! The model list's Download runs this pass for that one model (`start_only`), and its Cancel stops that model alone
//! (each item has its own stop; the pass goes on and reports it as not finished). When a choice is saved or a pass
//! ends, what a stopped download left for a model the plan no longer needs is removed (`tidy`). A file that changed on
//! the disk since its hash matched is hashed again before it counts (`models::file_ready`), and one that fails is
//! listed as changed, to download again.

use super::deps::{self, Dependency};
use crate::models::{DOWNLOADS, DownloadError, ModelFile};
use crate::settings::Settings;
use crate::state::AppState;
use flowship_core::device::Function;
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, State};

/// Room kept free on the disk after the pass, for the system and the person's own files.
pub const SPACE_MARGIN_BYTES: u64 = 1_073_741_824;
/// Files fetched at the same time. The model host serves several connections; more would not be faster.
const PARALLEL: usize = 3;
/// Tries for one file: a dropped connection resumes, a wrong file starts again.
const ATTEMPTS: u32 = 4;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/* ---------------------------------------------------------------- the plan */

/// One download of the pass: a model and its pinned files.
#[derive(Clone, Debug)]
pub struct Item {
    pub id: &'static str,
    pub name: &'static str,
    pub function: Function,
    pub files: &'static [ModelFile],
    /// This model's own Stop: the model list's Cancel sets it (`claim`), and only this model stops; the pass goes on.
    pub stop: Arc<AtomicBool>,
}

impl Item {
    pub fn size_bytes(&self) -> u64 {
        self.files.iter().map(|f| f.size_bytes).sum()
    }
}

/// The items for these downloads, in the order given.
pub fn items(needed: &[(&'static str, Function)]) -> Vec<Item> {
    needed
        .iter()
        .filter_map(|(id, function)| {
            let spec = DOWNLOADS.iter().find(|d| d.id == *id)?;
            Some(Item { id: spec.id, name: deps::find(id).map_or(spec.id, |d| d.shown()), function: *function, files: spec.files, stop: Arc::default() })
        })
        .collect()
}

/// The file is on the disk and unchanged since its hash matched (`models::file_ready`; a changed one is checked again).
fn complete(dir: &Path, file: &'static ModelFile) -> bool {
    crate::models::file_ready(dir, file)
}

fn part_len(dir: &Path, file: &ModelFile) -> u64 {
    std::fs::metadata(crate::models::part_path(&dir.join(file.path))).map(|m| m.len()).unwrap_or(0).min(file.size_bytes)
}

/// Hashes now, on this thread, every file of `items` that is at its size but not verified (changed since its hash
/// matched, or downloaded by an older FlowShip), so the pass and its plan see what is really there: a file that passes
/// counts as installed, one that fails is moved aside and fetched again.
pub fn settle(dir: &Path, items: &[Item]) {
    for item in items {
        for file in item.files {
            if crate::models::on_disk(dir, file) == crate::models::OnDisk::Unchecked {
                crate::models::verify_now(dir, file);
            }
        }
    }
}

/// The files of `items` still to fetch, each once (the voice gate is shared by the speech models).
fn files_to_fetch(dir: &Path, items: &[Item]) -> Vec<&'static ModelFile> {
    let mut out: Vec<&'static ModelFile> = Vec::new();
    for item in items {
        for file in item.files {
            if !complete(dir, file) && !out.iter().any(|f| f.path == file.path) {
                out.push(file);
            }
        }
    }
    out
}

/// What the pass still has to fetch, in bytes: the files not complete, less what a `.part` already holds.
pub fn bytes_to_fetch(dir: &Path, items: &[Item]) -> u64 {
    files_to_fetch(dir, items).iter().map(|f| f.size_bytes - part_len(dir, f)).sum()
}

/// Each model's bytes on the disk: its complete files, and what `have` says of the ones arriving.
fn item_bytes(dir: &Path, items: &[Item], have: &HashMap<&'static str, u64>) -> Vec<ItemBytes> {
    items
        .iter()
        .map(|i| ItemBytes {
            id: i.id.to_string(),
            done_bytes: i.files.iter().map(|f| if complete(dir, f) { f.size_bytes } else { have.get(f.path).copied().unwrap_or(0).min(f.size_bytes) }).sum(),
            total_bytes: i.size_bytes(),
        })
        .collect()
}

/// The words for the function that waits for a download.
pub fn waits(function: Function) -> &'static str {
    match function {
        Function::Dictation => "Dictation waits for it.",
        Function::OnDeviceModel => "Medium cleanup, voice edits and Agent without a key wait for it.",
        Function::SpokenReplies => "Spoken replies wait for it.",
        Function::WakeWord => "The wake word waits for it.",
        Function::Buddies => "Buddies wait for it.",
    }
}

/// Bytes in the plain units the screens use.
pub fn size_words(bytes: u64) -> String {
    let gb = bytes as f64 / 1_000_000_000.0;
    if gb >= 1.0 { format!("{gb:.1} GB") } else { format!("{} MB", (bytes as f64 / 1_000_000.0).round().max(1.0) as u64) }
}

/// The message when the disk has too little room: how much is needed and how much there is.
pub fn space_problem(needed: u64, free: Option<u64>) -> Option<String> {
    let free = free?;
    (free < needed.saturating_add(SPACE_MARGIN_BYTES)).then(|| {
        format!(
            "This needs {} of free space, and {} more to leave room for your files. The disk has {}. Free some space, then try again.",
            size_words(needed),
            size_words(SPACE_MARGIN_BYTES),
            size_words(free)
        )
    })
}

/* ---------------------------------------------------------------- the state */

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Phase {
    /// Nothing has run.
    Idle,
    Running,
    /// Everything is on the disk.
    Done,
    /// Some files could not be fetched; the rest are installed.
    Failed,
    /// Nothing could be reached.
    Offline,
    /// The connection is metered and the person has not said to go ahead.
    Metered,
    /// Too little free space; nothing was fetched.
    NoSpace,
    Cancelled,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Waiting {
    pub id: String,
    pub name: String,
    /// The function that waits, in words.
    pub waits: String,
    pub reason: String,
}

/// What the pass is doing, for the one progress view. `InstallStatus` in bridge/areas/device.ts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub phase: Phase,
    /// Everything this pass fetches, in bytes.
    pub total_bytes: u64,
    pub done_bytes: u64,
    /// The names being fetched now.
    pub now: Vec<String>,
    /// The names still to finish.
    pub left: Vec<String>,
    /// The ids that are on the disk.
    pub installed: Vec<String>,
    pub elapsed_ms: u64,
    pub failed: Vec<Waiting>,
    /// Plain words for a pass that could not start or did not finish.
    pub message: Option<String>,
    /// How far each model of the pass is, so the model list's rows show the pass's own progress.
    pub items: Vec<ItemBytes>,
}

/// One model's bytes in the pass.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemBytes {
    pub id: String,
    pub done_bytes: u64,
    pub total_bytes: u64,
}

impl Status {
    pub fn idle() -> Status {
        Status { phase: Phase::Idle, total_bytes: 0, done_bytes: 0, now: Vec::new(), left: Vec::new(), installed: Vec::new(), elapsed_ms: 0, failed: Vec::new(), message: None, items: Vec::new() }
    }
}

/// How the pass reaches the files: the client, the address rule (https only in the app), and a stand-in server's
/// address in the tests.
pub struct Fetch {
    pub client: reqwest::Client,
    pub addresses: crate::models::Addresses,
    pub base: Option<String>,
    /// Wait between tries of one file.
    pub backoff: Duration,
}

pub const OFFLINE: &str = "FlowShip cannot reach the internet. Connect, then try again, or continue and get these later in Settings, Performance.";

/// The words of a failed file.
fn reason(e: &DownloadError) -> String {
    match e {
        DownloadError::Network(_) => "The connection dropped and did not come back.".into(),
        DownloadError::Mismatch(_) => "The file that arrived was not the right one.".into(),
        DownloadError::Io(_) => "It could not be written to the disk.".into(),
        DownloadError::Cancelled => "Stopped.".into(),
        DownloadError::Refused(_) => "Its address was not a secure (https) one, so nothing was fetched.".into(),
    }
}

/// Runs the pass over `items` into `dir`. `report` gets the state as it changes (at most five times a second, and at
/// every file's start and end). Returns the last state.
pub async fn run(dir: &Path, items: &[Item], fetch: &Fetch, free_bytes: Option<u64>, cancel: Arc<AtomicBool>, report: &(dyn Fn(&Status) + Send + Sync)) -> Status {
    let started = Instant::now();
    // A file at its size that is not verified is hashed first, so it is fetched only when it really changed.
    if items.iter().any(|i| i.files.iter().any(|f| crate::models::on_disk(dir, f) == crate::models::OnDisk::Unchecked)) {
        let (owned_dir, owned_items) = (dir.to_path_buf(), items.to_vec());
        let _ = tauri::async_runtime::spawn_blocking(move || settle(&owned_dir, &owned_items)).await;
    }
    let files = files_to_fetch(dir, items);
    let total: u64 = files.iter().map(|f| f.size_bytes).sum();
    let names_of = |pred: &dyn Fn(&Item) -> bool| items.iter().filter(|i| pred(i)).map(|i| i.name.to_string()).collect::<Vec<_>>();
    let mut status = Status { total_bytes: total, left: names_of(&|i| i.files.iter().any(|f| !complete(dir, f))), ..Status::idle() };
    status.installed = items.iter().filter(|i| i.files.iter().all(|f| complete(dir, f))).map(|i| i.id.to_string()).collect();

    if let Some(problem) = space_problem(bytes_to_fetch(dir, items), free_bytes) {
        status.phase = Phase::NoSpace;
        status.message = Some(problem);
        report(&status);
        return status;
    }
    if files.is_empty() {
        status.phase = Phase::Done;
        report(&status);
        return status;
    }
    status.phase = Phase::Running;
    report(&status);

    // Bytes on the disk per file, the files in flight, and each file's last failure.
    let have: Mutex<HashMap<&'static str, u64>> = Mutex::new(files.iter().map(|f| (f.path, part_len(dir, f))).collect());
    let flying: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
    let errors: Mutex<HashMap<&'static str, DownloadError>> = Mutex::new(HashMap::new());
    let last_report = Mutex::new(Instant::now());
    let shared = Mutex::new(status);

    let snapshot = |force: bool| {
        let mut last = lock(&last_report);
        if !force && last.elapsed() < Duration::from_millis(200) {
            return;
        }
        *last = Instant::now();
        let flying = lock(&flying).clone();
        let mut s = lock(&shared);
        s.done_bytes = lock(&have).values().sum::<u64>().min(s.total_bytes);
        s.now = items.iter().filter(|i| i.files.iter().any(|f| flying.contains(&f.path))).map(|i| i.name.to_string()).collect();
        s.left = items.iter().filter(|i| i.files.iter().any(|f| !complete(dir, f))).map(|i| i.name.to_string()).collect();
        s.installed = items.iter().filter(|i| i.files.iter().all(|f| complete(dir, f))).map(|i| i.id.to_string()).collect();
        s.items = item_bytes(dir, items, &lock(&have));
        s.elapsed_ms = started.elapsed().as_millis() as u64;
        report(&s);
    };
    // A file stops when the pass stops, or when every model that needs it was cancelled in the model list.
    let stopped = |path: &str| cancel.load(Ordering::SeqCst) || items.iter().filter(|i| i.files.iter().any(|f| f.path == path)).all(|i| i.stop.load(Ordering::SeqCst));

    use futures_util::StreamExt;
    futures_util::stream::iter(files.iter().copied())
        .for_each_concurrent(PARALLEL, |file| {
            let (have, flying, errors, stopped, snapshot) = (&have, &flying, &errors, &stopped, &snapshot);
            async move {
                lock(flying).push(file.path);
                snapshot(true);
                let url = crate::models::address(file, fetch.base.as_deref());
                let stop = || stopped(file.path);
                for attempt in 0..ATTEMPTS {
                    if stop() {
                        lock(errors).insert(file.path, DownloadError::Cancelled);
                        break;
                    }
                    let mut progress = |bytes: u64| {
                        lock(have).insert(file.path, bytes);
                        snapshot(false);
                    };
                    match crate::models::fetch_file(&fetch.client, fetch.addresses, &url, dir, file, &stop, &mut progress).await {
                        Ok(()) => {
                            lock(have).insert(file.path, file.size_bytes);
                            lock(errors).remove(file.path);
                            break;
                        }
                        Err(e) => {
                            log::warn!("install: {} try {} failed: {e}", file.path, attempt + 1);
                            // Stopped, or an address that is not https: trying again would not change it.
                            let last = matches!(e, DownloadError::Cancelled | DownloadError::Refused(_));
                            if matches!(e, DownloadError::Mismatch(_)) {
                                lock(have).insert(file.path, 0);
                            }
                            lock(errors).insert(file.path, e);
                            if last {
                                break;
                            }
                            if attempt + 1 < ATTEMPTS {
                                tokio::time::sleep(fetch.backoff * (attempt + 1)).await;
                            }
                        }
                    }
                }
                lock(flying).retain(|p| *p != file.path);
                snapshot(true);
            }
        })
        .await;

    let errors = std::mem::take(&mut *lock(&errors));
    let mut status = lock(&shared).clone();
    status.items = item_bytes(dir, items, &lock(&have));
    status.failed = items
        .iter()
        .filter(|i| i.files.iter().any(|f| !complete(dir, f)))
        .map(|i| {
            let why = i.files.iter().find_map(|f| errors.get(f.path)).map_or_else(|| "It did not finish.".to_string(), reason);
            Waiting { id: i.id.to_string(), name: i.name.to_string(), waits: waits(i.function).to_string(), reason: why }
        })
        .collect();
    status.now.clear();
    status.elapsed_ms = started.elapsed().as_millis() as u64;
    // Not one byte arrived and every failure was the connection: the computer is offline.
    let nothing_arrived = !files.iter().any(|f| complete(dir, f)) && files.iter().all(|f| part_len(dir, f) == 0);
    status.phase = if cancel.load(Ordering::SeqCst) {
        Phase::Cancelled
    } else if status.failed.is_empty() {
        Phase::Done
    } else if nothing_arrived && errors.values().all(|e| matches!(e, DownloadError::Network(_))) {
        status.message = Some(OFFLINE.into());
        Phase::Offline
    } else {
        Phase::Failed
    };
    report(&status);
    status
}

/* ------------------------------------------------------- the update case */

/// Whether to show the pass to a person who updated from a version without it: once, and only when something their
/// profile needs is missing. Returns (show it, remember that it was offered).
pub fn offer(onboarding_done: bool, offered_before: bool, missing: usize) -> (bool, bool) {
    if !onboarding_done || offered_before {
        // A new install gets the pass in the setup itself; an offer already made is not made again.
        return (false, false);
    }
    (missing > 0, true)
}

/* ------------------------------------------------------ the app around it */

static STATUS: Mutex<Option<Status>> = Mutex::new(None);
static CANCEL: Mutex<Option<Arc<AtomicBool>>> = Mutex::new(None);
/// The files of the pass that runs now: a sweep never touches them.
static PASS_FILES: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
/// One start at a time, so two buttons pressed at once never start two passes.
static STARTING: Mutex<()> = Mutex::new(());

pub fn status_now() -> Status {
    lock(&STATUS).clone().unwrap_or_else(Status::idle)
}

fn running() -> bool {
    lock(&STATUS).as_ref().is_some_and(|s| s.phase == Phase::Running)
}

/// What the settings in use need on this computer, by item.
fn needed_items(settings: &Settings, specs: &flowship_core::device::Specs) -> Vec<Item> {
    let profile = super::profile_on(specs, settings);
    items(&deps::needed(&profile, settings, specs.system))
}

/// One line of the plan: an entry of the list, with its own size (a speech model and its voice gate are two lines). A
/// file that failed its hash after it was installed is `changed`: changed on disk, to download again.
fn entry_json(d: &Dependency, dir: &Path, running: bool) -> Value {
    let on_disk = d.files.iter().all(|f| complete(dir, f));
    let changed = d.files.iter().any(|f| crate::models::changed_copy(&dir.join(f.path)).exists());
    json!({
        "id": d.id,
        "name": d.shown(),
        "runsOn": d.runs_on(),
        "role": d.role,
        "origin": d.origin.id(),
        "from": d.from,
        "sizeBytes": d.size_bytes(),
        "status": if on_disk { "installed" } else if running { "downloading" } else if changed { "changed" } else { "missing" },
        "waits": d.function.map(waits),
    })
}

/// The entries of the list that `items` fetch, each once, in order.
pub fn entries(items: &[Item]) -> Vec<&'static Dependency> {
    let mut out: Vec<&'static Dependency> = Vec::new();
    for item in items {
        for d in deps::LIST.iter().filter(|d| !d.files.is_empty() && d.files.iter().all(|f| item.files.iter().any(|x| x.path == f.path))) {
            if !out.iter().any(|e| e.id == d.id) {
                out.push(d);
            }
        }
    }
    out
}

/// `InstallPlan` in bridge/areas/device.ts: what the settings in use need, what is installed and what is missing with
/// the sizes, the total still to fetch, the free space, and what does not run on this system. The commands `settle`
/// first, so a file that is being checked is shown as it really is.
pub fn plan_json(settings: &Settings, specs: &flowship_core::device::Specs, dir: &Path, free_bytes: Option<u64>) -> Value {
    let items = needed_items(settings, specs);
    let running = status_now().phase == Phase::Running;
    let needed: Vec<Value> = entries(&items).into_iter().map(|d| entry_json(d, dir, running)).collect();
    let total = bytes_to_fetch(dir, &items);
    let not_here: Vec<Value> = deps::LIST
        .iter()
        .filter(|d| d.origin == deps::Origin::Download && !d.on(specs.system) && !d.files.is_empty())
        .filter(|d| matches!(d.needed_by, deps::NeededBy::Language(_)))
        .take(1)
        .map(|d| json!({ "id": d.id, "note": crate::models::not_here_note(d.id) }))
        .collect();
    json!({
        "items": needed,
        "totalBytes": total,
        "freeBytes": free_bytes,
        "spaceProblem": space_problem(total, free_bytes),
        "notHere": not_here,
        "bundled": deps::LIST.iter().filter(|d| d.origin == deps::Origin::Bundled && d.on(specs.system)).map(|d| json!({ "id": d.id, "name": d.name, "origin": d.origin.id(), "from": d.from })).collect::<Vec<_>>(),
    })
}

/// Starts the pass for what the settings in use need and is missing, unless one is running. `allow_metered`: the
/// person said to go ahead on a metered connection. Returns the state at once; progress comes as "install-progress".
pub fn start(app: &AppHandle, allow_metered: bool) -> Status {
    let _one = lock(&STARTING);
    if running() {
        return status_now();
    }
    let state = app.state::<AppState>();
    let items = needed_items(&state.settings.get(), &super::current_specs());
    begin(app, items, allow_metered, true)
}

/// The model list's Download: this same pass, for that one model. The row showed its size, so a metered connection does
/// not stop it (as before; the setup's total is what waits for "Download anyway"). While a pass runs, a model that is
/// part of it follows that pass, and another one waits: the answer says so in words.
pub fn start_only(app: &AppHandle, id: &str) -> Result<Status, String> {
    let _one = lock(&STARTING);
    let dependency = deps::find(id).filter(|d| d.origin == deps::Origin::Download).ok_or("That model is built in. There is nothing to download.")?;
    if !crate::models::supported(id) {
        return Err(crate::models::unsupported_note(id));
    }
    if running() {
        if app.state::<AppState>().models.progress(id).is_some() {
            return Ok(status_now());
        }
        return Err("FlowShip is downloading something else. Download this one when that finishes.".into());
    }
    Ok(begin(app, items(&[(dependency.id, dependency.function.unwrap_or(Function::Dictation))]), true, false))
}

/// Runs the pass over `items`. `whole`: the setup's pass for everything the settings need (it marks the offer made
/// after an update as done); false for one model of the list.
fn begin(app: &AppHandle, items: Vec<Item>, allow_metered: bool, whole: bool) -> Status {
    let state = app.state::<AppState>();
    let dir = state.paths.models();
    let to_fetch = bytes_to_fetch(&dir, &items);
    if to_fetch > 0 && !allow_metered && super::read_connection() == super::Connection::Metered {
        let status = Status {
            phase: Phase::Metered,
            total_bytes: to_fetch,
            message: Some(format!("This connection is metered. The setup needs {}. Download now anyway, or later on another network from Settings, Performance.", size_words(to_fetch))),
            left: items.iter().map(|i| i.name.to_string()).collect(),
            ..Status::idle()
        };
        *lock(&STATUS) = Some(status.clone());
        let _ = app.emit("install-progress", &status);
        return status;
    }
    // The pass has run for this person: the offer made after an update is not made on top of it.
    if whole
        && !state.settings.get().device.pass_offered
        && let Err(e) = state.settings.apply_patch(&json!({ "device": { "passOffered": true } }))
    {
        log::warn!("install: could not save that the pass ran: {e}");
    }
    // A download the person started from the list keeps what arrived until it is installed or removed (`tidy`).
    if !whole {
        for item in &items {
            asked_for(&dir, item.id);
        }
    }
    let cancel = Arc::new(AtomicBool::new(false));
    *lock(&CANCEL) = Some(cancel.clone());
    *lock(&PASS_FILES) = items.iter().flat_map(|i| i.files.iter().map(|f| f.path)).collect();
    let first = Status { phase: Phase::Running, total_bytes: to_fetch, left: items.iter().map(|i| i.name.to_string()).collect(), ..Status::idle() };
    *lock(&STATUS) = Some(first.clone());
    // The model list shows these as downloading, with the pass's progress, and its Cancel stops one of them alone.
    let claimed = claim(&state.models, &items);
    for id in &claimed {
        let _ = app.emit("model-progress", json!({ "id": id, "progress": 0.0, "status": "downloading" }));
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let version = app.package_info().version.to_string();
        let mut status = match crate::models::client(&version) {
            Ok(client) => {
                let fetch = Fetch { client, addresses: crate::models::Addresses::Https, base: None, backoff: Duration::from_secs(2) };
                let models = app.state::<AppState>().models.clone();
                let report = |s: &Status| {
                    *lock(&STATUS) = Some(s.clone());
                    // Each row of the model list follows its own model in this pass.
                    for item in &s.items {
                        if models.progress(&item.id).is_some() && item.done_bytes < item.total_bytes {
                            let progress = (item.done_bytes as f64 / item.total_bytes.max(1) as f64).min(0.999);
                            models.set_progress(&item.id, progress);
                            let _ = app.emit("model-progress", json!({ "id": item.id, "progress": progress, "status": "downloading" }));
                        }
                    }
                    let _ = app.emit("install-progress", s);
                };
                run(&dir, &items, &fetch, super::read_free_bytes(), cancel, &report).await
            }
            Err(e) => Status { phase: Phase::Failed, message: Some(format!("The download could not start: {e}")), ..Status::idle() },
        };
        let state = app.state::<AppState>();
        for id in &claimed {
            state.models.mark(id, None);
        }
        lock(&PASS_FILES).clear();
        // What the plan no longer needs leaves nothing behind. When that took what a Stop kept, the words say so.
        let swept = tidy(&dir, &state.settings.get(), &super::current_specs());
        let kept_nothing = items.iter().flat_map(|i| i.files).any(|f| swept.contains(&crate::models::part_path(&dir.join(f.path))));
        if status.phase == Phase::Cancelled && kept_nothing {
            status.message = Some(STOPPED_NOT_KEPT.into());
        }
        for id in &status.installed {
            no_longer_asked(&dir, id);
            if let Some(spec) = DOWNLOADS.iter().find(|d| d.id == id) {
                crate::models::downloaded(&app, spec.id);
            }
        }
        for w in &status.failed {
            let _ = app.emit("model-progress", json!({ "id": w.id, "progress": 0.0, "status": "available" }));
        }
        state.set_offline(status.phase == Phase::Offline);
        *lock(&STATUS) = Some(status.clone());
        let _ = app.emit("install-progress", &status);
    });
    first
}

/// After Stop, when what had arrived was for a model the settings no longer use, so it was not kept.
pub const STOPPED_NOT_KEPT: &str = "Stopped. What had arrived was removed, because your settings do not use it.";

/// Marks the items as downloading in the model list, each with its own Stop, so the list's rows show the pass and the
/// list's Cancel stops that one model while the pass goes on. Returns the ids claimed (one being fetched already is not).
pub(crate) fn claim(models: &crate::models::Models, items: &[Item]) -> Vec<&'static str> {
    items.iter().filter(|i| models.mark(i.id, Some((0.0, i.stop.clone())))).map(|i| i.id).collect()
}

/// Removes what a stopped or failed download left for a file the plan no longer needs: its `.part`, and the copy moved
/// aside when it changed on the disk. `keep`: what the settings in use need; `busy`: files a pass is fetching now, never
/// touched. Returns what was removed.
pub(crate) fn sweep(dir: &Path, keep: &[Item], busy: &[&str]) -> Vec<std::path::PathBuf> {
    let mut removed = Vec::new();
    let mut seen: Vec<&str> = Vec::new();
    for file in DOWNLOADS.iter().flat_map(|d| d.files) {
        if seen.contains(&file.path) || busy.contains(&file.path) || keep.iter().any(|i| i.files.iter().any(|f| f.path == file.path)) {
            continue;
        }
        seen.push(file.path);
        let path = dir.join(file.path);
        for leftover in [crate::models::part_path(&path), crate::models::changed_copy(&path)] {
            if std::fs::remove_file(&leftover).is_ok() {
                // The file's name only: the folder's path holds the user's name.
                log::info!("install: removed {}, which the plan no longer needs", leftover.file_name().map(|n| n.to_string_lossy()).unwrap_or_default());
                removed.push(leftover);
            }
        }
    }
    removed
}

/// The models the person started downloading from the model list, by id, in the models folder: what a stop left of
/// them stays until the model is installed or removed, so the next Download resumes instead of starting over.
const ASKED: &str = ".asked.json";
static ASKED_WRITE: Mutex<()> = Mutex::new(());

pub(crate) fn asked(dir: &Path) -> Vec<String> {
    std::fs::read(dir.join(ASKED)).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
}

fn change_asked(dir: &Path, change: impl FnOnce(&mut Vec<String>)) {
    let _one_at_a_time = lock(&ASKED_WRITE);
    let mut ids = asked(dir);
    let before = ids.clone();
    change(&mut ids);
    if ids != before && std::fs::create_dir_all(dir).and_then(|()| std::fs::write(dir.join(ASKED), serde_json::to_vec(&ids).unwrap_or_default())).is_err() {
        log::warn!("install: could not save which downloads the person started");
    }
}

/// The person started `id` from the model list.
pub(crate) fn asked_for(dir: &Path, id: &str) {
    change_asked(dir, |ids| {
        if !ids.iter().any(|i| i == id) {
            ids.push(id.to_string());
        }
    });
}

/// `id` is installed, or the person removed it: what is left of it is no longer kept for them.
pub(crate) fn no_longer_asked(dir: &Path, id: &str) {
    change_asked(dir, |ids| ids.retain(|i| i != id));
}

/// The sweep for the settings in use, leaving alone the files of a pass that runs and the downloads the person started
/// from the list. Called when a choice is saved and when a pass ends.
pub(crate) fn tidy(dir: &Path, settings: &Settings, specs: &flowship_core::device::Specs) -> Vec<std::path::PathBuf> {
    let busy = lock(&PASS_FILES).clone();
    let mut keep = needed_items(settings, specs);
    let started: Vec<(&'static str, Function)> = asked(dir).iter().filter_map(|id| deps::find(id)).map(|d| (d.id, d.function.unwrap_or(Function::Dictation))).collect();
    keep.extend(items(&started));
    sweep(dir, &keep, &busy)
}

/* ------------------------------------------------------------- commands */

/// `bridge.device.install.plan()`.
#[tauri::command]
pub async fn device_install_plan(state: State<'_, AppState>) -> Result<Value, String> {
    let specs = tauri::async_runtime::spawn_blocking(super::current_specs).await.map_err(|e| e.to_string())?;
    let free = tauri::async_runtime::spawn_blocking(super::read_free_bytes).await.map_err(|e| e.to_string())?;
    let (settings, dir) = (state.settings.get(), state.paths.models());
    let (s2, specs2, dir2) = (settings.clone(), specs.clone(), dir.clone());
    tauri::async_runtime::spawn_blocking(move || settle(&dir2, &needed_items(&s2, &specs2))).await.map_err(|e| e.to_string())?;
    Ok(plan_json(&settings, &specs, &dir, free))
}

/// `bridge.device.install.start()`: the pass for what is missing.
#[tauri::command(rename_all = "camelCase")]
pub async fn device_install_start(app: AppHandle, allow_metered: Option<bool>) -> Result<Status, String> {
    let app2 = app.clone();
    tauri::async_runtime::spawn_blocking(move || start(&app2, allow_metered.unwrap_or(false))).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn device_install_status() -> Result<Status, String> {
    Ok(status_now())
}

#[tauri::command]
pub async fn device_install_cancel() -> Result<(), String> {
    if let Some(cancel) = lock(&CANCEL).as_ref() {
        cancel.store(true, Ordering::SeqCst);
    }
    Ok(())
}

/// `bridge.device.install.offer()`: after an update, the plan when the pass should be shown once, else null.
#[tauri::command]
pub async fn device_install_offer(app: AppHandle, state: State<'_, AppState>) -> Result<Value, String> {
    let settings = state.settings.get();
    let specs = tauri::async_runtime::spawn_blocking(super::current_specs).await.map_err(|e| e.to_string())?;
    let dir = state.paths.models();
    let (s2, specs2, dir2) = (settings.clone(), specs.clone(), dir.clone());
    tauri::async_runtime::spawn_blocking(move || settle(&dir2, &needed_items(&s2, &specs2))).await.map_err(|e| e.to_string())?;
    let missing = bytes_to_fetch(&dir, &needed_items(&settings, &specs));
    let (show, remember) = offer(crate::commands::onboarding_done(&state), settings.device.pass_offered, usize::from(missing > 0));
    if remember {
        let mut device = settings.device.clone();
        device.pass_offered = true;
        crate::commands::settings_set(app, state.clone(), json!({ "device": device })).await?;
    }
    if !show {
        return Ok(Value::Null);
    }
    let free = tauri::async_runtime::spawn_blocking(super::read_free_bytes).await.map_err(|e| e.to_string())?;
    Ok(plan_json(&state.settings.get(), &specs, &dir, free))
}

#[cfg(test)]
mod tests;
