//! Speech, language, and voice models: the open speech models FlowShip
//! dictates with (Sounder, Sounder Europe and Sounder World, each with the
//! Silero voice gate), the built-in Apple models (macOS), Flow's on-device
//! language model (Helm or Tiller), and Flow's voices (Hailer), downloaded
//! into `models/` by the setup's one pass (`device::install`). Our names come
//! from brand.json (L42); each is shown with the open model it runs on.
//!
//! Downloads go over https only (`secure_client`, the policy FlowShip's own
//! updates use too), stream into `<file>.part`, hash as they go, resume after an
//! interruption, and are renamed into place only when the SHA-256 matches the
//! value pinned in the list (`device/deps.rs`). A file is then trusted only while
//! its size and modification time are the ones recorded when its hash matched
//! (`file_ready`). Progress goes out as "model-progress" events.

use crate::settings;
use serde::Serialize;
// Model files are hashed with sha2 0.11, which uses the chip's SHA instructions: the download's running hash, the check of
// a file on the disk (`hash_file`) and the record's HMAC. Same digests as sha2 0.10, which the rest of the app keeps (L50).
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Source {
    BuiltIntoMacos,
    Download,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Status {
    Ready,
    Available,
    Downloading,
    Unsupported,
}

/// Matches `ModelInfo` in bridge/types.ts.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelInfo {
    pub id: String,
    /// "speech" | "language" | "voice"
    pub kind: &'static str,
    /// Our name for it (brand.json, L42), such as "Sounder".
    pub name: String,
    /// "Runs on Parakeet TDT 0.6B v2, an open model (0.6 billion parameters).": the real model, always shown under ours.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub runs_on: Option<String>,
    pub source: Source,
    pub size_bytes: u64,
    pub languages: String,
    pub license: String,
    pub status: Status,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub progress: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recommended: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProgressEvent {
    pub id: String,
    pub progress: f64,
    pub status: Status,
}

/// One pinned file of a downloadable model.
#[derive(Debug)]
pub struct ModelFile {
    /// Where it goes inside the models folder.
    pub path: &'static str,
    pub url: &'static str,
    pub size_bytes: u64,
    pub sha256: &'static str,
}

/// A model FlowShip can download: one or more pinned files. Its first file
/// is the main one (the path `ready_path` returns).
pub struct Download {
    pub id: &'static str,
    pub files: &'static [ModelFile],
}

impl Download {
    pub fn size_bytes(&self) -> u64 {
        self.files.iter().map(|f| f.size_bytes).sum()
    }
}

pub use crate::device::deps::{DOWNLOADS, VAD_PATH};

/// An open speech model as the model list shows it.
pub struct SpeechModel {
    pub id: &'static str,
    /// The open model's own name, for the credits and the pinned list ("Parakeet TDT 0.6B v2").
    pub real: &'static str,
    pub languages: &'static str,
    pub license: &'static str,
    /// What it is for.
    pub role: &'static str,
    /// Who made it and what was changed: CC-BY-4.0 asks for both, and the MIT
    /// models get the same courtesy. NOTICE has the full credits.
    pub credit: &'static str,
}

pub const SPEECH_MODELS: &[SpeechModel] = &[
    SpeechModel {
        id: settings::PARAKEET_V2,
        real: "Parakeet TDT 0.6B v2",
        languages: "English",
        license: "CC-BY-4.0",
        role: "Best for English: the most accurate on names and fast enough to feel instant.",
        credit: "By NVIDIA under CC-BY-4.0, converted to GGUF and quantized by handy-computer.",
    },
    SpeechModel {
        id: settings::PARAKEET_V3,
        real: "Parakeet TDT 0.6B v3",
        languages: "25 European languages",
        license: "CC-BY-4.0",
        role: "Best for the 25 European languages, English included.",
        credit: "By NVIDIA under CC-BY-4.0, converted to GGUF and quantized by handy-computer.",
    },
    SpeechModel {
        id: settings::WHISPER_TURBO,
        real: "Whisper large-v3-turbo",
        languages: "About 100 languages",
        license: "MIT",
        role: "Best for the languages the other two do not cover, about 100 in all.",
        credit: "By OpenAI under MIT, converted to GGUF and quantized by handy-computer.",
    },
];

pub fn speech_model(id: &str) -> Option<&'static SpeechModel> {
    SPEECH_MODELS.iter().find(|m| m.id == id)
}

impl SpeechModel {
    /// Our name for it (brand.json): "Sounder", "Sounder Europe", "Sounder World".
    pub fn name(&self) -> &'static str {
        crate::brand::shown(self.id, self.real)
    }
}

pub fn download_spec(id: &str) -> Option<&'static Download> {
    DOWNLOADS.iter().find(|d| d.id == id)
}

/// Whether this build can use a downloadable model at all.
pub(crate) fn supported(id: &str) -> bool {
    match id {
        crate::voice::VOICE_MODEL_ID => crate::voice::PHONON_RUNTIME,
        crate::llm::QWEN3_4B | crate::llm::QWEN3_1_7B => crate::llm::available(),
        _ => speech_model(id).is_some() && cfg!(feature = "open-asr"),
    }
}

const QWEN_CREDIT: &str = "By Alibaba's Qwen team under Apache-2.0, quantized to GGUF by Unsloth.";

/// Why the large model is not recommended below 12 GB (D80), and what the person notices if they choose it anyway. It
/// still runs when chosen (`llm::resolve`): the choice stays theirs.
const LARGE_ON_A_SMALL_MAC: &str = "It needs 12 GB of memory, so it is not recommended on this Mac. With it, Flow answers more slowly, and other apps can slow down while it works.";

/// The note of a language model that is downloaded but is not the one in use. Below 12 GB the large model is not
/// recommended, and the note says why; the small one, and the large one on a Mac that has the memory, stand in only
/// while the one in use is not downloaded.
fn other_model_note(id: &str, size_word: &str, large_ok: bool) -> String {
    if id == crate::llm::QWEN3_4B && !large_ok {
        format!("Downloaded earlier: a {size_word} parameter open model. {LARGE_ON_A_SMALL_MAC} You can remove it to free the space. {QWEN_CREDIT}")
    } else {
        format!("Downloaded earlier: a {size_word} parameter open model. It runs only while the one above is not downloaded. You can remove it to free the space. {QWEN_CREDIT}")
    }
}

pub(crate) fn unsupported_note(id: &str) -> String {
    if id == crate::voice::VOICE_MODEL_ID {
        crate::voice::phonon_note()
    } else if id == crate::llm::QWEN3_4B || id == crate::llm::QWEN3_1_7B {
        language_model_note(cfg!(target_os = "windows"))
    } else {
        "This build of FlowShip does not include open speech models.".into()
    }
}

/// Why Flow's own language model cannot be downloaded on this system.
fn language_model_note(windows: bool) -> String {
    let flow = crate::brand::assistant_name();
    if windows {
        format!("{flow}'s on-device language model does not run on Windows yet, so dictation is not polished here.")
    } else {
        format!("This build of FlowShip cannot run {flow}'s on-device language model.")
    }
}

/// The main file when every file of the model is downloaded and unchanged since its hash matched (`file_ready`). A
/// file that changed is checked again in the background, and until then the model counts as missing.
pub fn ready_path(models_dir: &Path, id: &str) -> Option<PathBuf> {
    let spec = download_spec(id)?;
    // Every file is looked at (no stop at the first one), so the checks the model needs all start at once.
    let ready = spec.files.iter().filter(|f| !file_ready(models_dir, f)).count() == 0;
    ready.then(|| models_dir.join(spec.files[0].path))
}

struct Running {
    cancel: Arc<AtomicBool>,
    progress: f64,
}

pub struct Models {
    dir: PathBuf,
    running: Mutex<HashMap<String, Running>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    match m.lock() {
        Ok(g) => g,
        Err(poisoned) => poisoned.into_inner(),
    }
}

impl Models {
    pub fn new(dir: PathBuf) -> Models {
        Models { dir, running: Mutex::new(HashMap::new()) }
    }

    /// Every model for this system with its current status.
    /// `speech_locales`: Apple speech locales installed (None when unknown).
    /// `apple_intelligence`: the engine's availability string (None when unknown).
    /// `system_languages`: the system's preferred languages, which pick the
    /// recommended speech model (D74).
    pub fn list(&self, speech_locales: Option<usize>, apple_intelligence: Option<&str>, system_languages: &[String]) -> Vec<ModelInfo> {
        let mut out = Vec::new();
        let recommended = settings::speech_engine_for(system_languages);
        for model in SPEECH_MODELS {
            let Some(spec) = download_spec(model.id) else { continue };
            let (status, running) = self.status_of(spec);
            out.push(ModelInfo {
                id: model.id.into(),
                kind: "speech",
                name: model.name().into(),
                runs_on: crate::brand::runs_on_line(model.id),
                source: Source::Download,
                size_bytes: spec.size_bytes(),
                languages: model.languages.into(),
                license: model.license.into(),
                status,
                progress: running,
                recommended: (model.id == recommended).then_some(true),
                note: Some(if status == Status::Unsupported { unsupported_note(spec.id) } else { format!("{} {}", model.role, model.credit) }),
            });
        }
        // Apple's built-in speech recognizer is not offered: the open models are
        // more accurate, and each one below runs smoothly on every Mac FlowShip
        // supports (user request: only the best model for each use case).
        let _ = speech_locales;
        // Flow's own language model, the one sized for this Mac (D80); Apple's is no longer offered.
        let _ = apple_intelligence;
        // The one in use (or about to be), then any other that is on disk, so every downloaded model can be seen and removed.
        out.extend(self.language_models(crate::llm::active_model(), crate::llm::model_for_this_mac() == crate::llm::QWEN3_4B));
        if let Some(spec) = download_spec(crate::voice::VOICE_MODEL_ID) {
            let (status, running) = self.status_of(spec);
            out.push(ModelInfo {
                id: spec.id.into(),
                kind: "voice",
                name: crate::brand::shown(spec.id, "Phonon 31M voices").into(),
                runs_on: crate::brand::runs_on_line(spec.id),
                source: Source::Download,
                size_bytes: spec.size_bytes(),
                languages: "English (US and UK)".into(),
                license: "Apache-2.0".into(),
                status,
                progress: running,
                recommended: Some(true),
                note: Some(match status {
                    Status::Unsupported => unsupported_note(spec.id),
                    _ => "Five voices for Agent replies: Hadley, Preston, Hugh, Bryony, and Zoey. Runs on your Mac. Until it is here, Flow uses the Mac voice.".into(),
                }),
            });
        }
        out
    }

    /// Flow's language models: `active`, the one in use or about to be, and the other one when it is on the
    /// disk, so every downloaded model can be seen and removed. `large_ok`: this Mac may run the large model (D80).
    fn language_models(&self, active: &str, large_ok: bool) -> Vec<ModelInfo> {
        let mut out = Vec::new();
        let other = if active == crate::llm::QWEN3_4B { crate::llm::QWEN3_1_7B } else { crate::llm::QWEN3_4B };
        // The large model chosen by hand on a Mac below 12 GB runs, but the small one is the one marked as best.
        let large_by_choice = active == crate::llm::QWEN3_4B && !large_ok;
        let best = if large_by_choice { crate::llm::QWEN3_1_7B } else { active };
        for candidate in [active, other] {
            let Some(spec) = download_spec(candidate) else { continue };
            let (status, running) = self.status_of(spec);
            // The other one is listed when its files are on the disk, whether or not this build can run it.
            if candidate != active && ready_path(&self.dir, candidate).is_none() {
                continue;
            }
            let (name, size_word) =
                if candidate == crate::llm::QWEN3_4B { (crate::brand::shown(candidate, "Qwen3 4B Instruct"), "4 billion") } else { (crate::brand::shown(candidate, "Qwen3 1.7B"), "1.7 billion") };
            out.push(ModelInfo {
                id: candidate.into(),
                kind: "language",
                name: name.into(),
                runs_on: crate::brand::runs_on_line(candidate),
                source: Source::Download,
                size_bytes: spec.size_bytes(),
                languages: "English and about 100 more".into(),
                license: "Apache-2.0".into(),
                status,
                progress: running,
                recommended: (candidate == best).then_some(true),
                note: Some(match status {
                    Status::Unsupported => "This build of FlowShip cannot run it.".into(),
                    _ if candidate == active && large_by_choice => format!("Your choice: a {size_word} parameter open model. {LARGE_ON_A_SMALL_MAC} {QWEN_CREDIT}"),
                    _ if candidate == active => format!(
                        "Best for this Mac: a {size_word} parameter open model that runs on its GPU. It fixes grammar and punctuation in dictation, edits text by voice, and plans Agent requests, all on device. {QWEN_CREDIT}"
                    ),
                    _ => other_model_note(candidate, size_word, large_ok),
                }),
            });
        }
        out
    }

    /// How far a running download is (0..1), if it is running.
    pub fn progress(&self, id: &str) -> Option<f64> {
        lock(&self.running).get(id).map(|r| r.progress)
    }

    fn status_of(&self, spec: &Download) -> (Status, Option<f64>) {
        let running = lock(&self.running).get(spec.id).map(|r| r.progress);
        let status = if !supported(spec.id) {
            Status::Unsupported
        } else if running.is_some() {
            Status::Downloading
        } else if ready_path(&self.dir, spec.id).is_some() {
            Status::Ready
        } else {
            Status::Available
        };
        (status, running)
    }

    /// The model list's Cancel: stops this one model in the pass that fetches it (its own flag, `install::claim`) and
    /// lets go of it at once, so its row is no longer shown as downloading; the pass goes on with the rest and reports
    /// this one as not finished.
    pub fn cancel(&self, id: &str) {
        if let Some(r) = lock(&self.running).remove(id) {
            r.cancel.store(true, Ordering::SeqCst);
        }
    }

    pub fn remove(&self, id: &str) -> Result<(), String> {
        let Some(spec) = download_spec(id) else {
            return Err("Built-in models are part of the system and cannot be removed.".into());
        };
        self.cancel(id);
        for file in spec.files {
            // The voice-activity gate is shared: it stays while another speech model that uses it is here.
            let shared = DOWNLOADS.iter().any(|d| d.id != id && d.files.iter().any(|f| f.path == file.path) && ready_path(&self.dir, d.id).is_some());
            if shared {
                continue;
            }
            let path = self.dir.join(file.path);
            for path in [path.clone(), part_path(&path), changed_copy(&path)] {
                match std::fs::remove_file(&path) {
                    Ok(()) => {}
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(e) => return Err(format!("Could not delete the model: {e}")),
                }
            }
            forget(&self.dir, file);
            // Folders the model made go too, once they are empty.
            let mut dir = path.parent();
            while let Some(d) = dir.filter(|d| *d != self.dir.as_path() && d.starts_with(&self.dir)) {
                if std::fs::remove_dir(d).is_err() {
                    break;
                }
                dir = d.parent();
            }
        }
        if id == crate::voice::VOICE_MODEL_ID {
            crate::voice::model_changed();
        }
        // Removed: a download of it the person had started from the list is no longer kept.
        crate::device::install::no_longer_asked(&self.dir, id);
        Ok(())
    }

    /// Marks `id` as downloading (with how far it is), or as not downloading, so the model list and a second
    /// request for it agree with whoever is fetching it (the setup's pass, or a button). Returns false when it
    /// was already marked: someone else is fetching it.
    pub(crate) fn mark(&self, id: &str, running: Option<(f64, Arc<AtomicBool>)>) -> bool {
        let mut map = lock(&self.running);
        match running {
            Some((progress, cancel)) => {
                if map.contains_key(id) {
                    return false;
                }
                map.insert(id.to_string(), Running { cancel, progress });
                true
            }
            None => map.remove(id).is_some(),
        }
    }

    pub(crate) fn set_progress(&self, id: &str, progress: f64) {
        if let Some(r) = lock(&self.running).get_mut(id) {
            r.progress = progress;
        }
    }
}

/// A model is on the disk and verified: the list says so, and the parts that use it pick it up.
pub(crate) fn downloaded(app: &AppHandle, id: &str) {
    log::info!("model {id} downloaded and verified");
    if id == crate::voice::VOICE_MODEL_ID {
        crate::voice::model_changed();
    }
    set_offline(app, false);
    emit(app, id, 1.0, Status::Ready);
    // The chosen speech model just arrived: load it now, so the next dictation is quick.
    if let Some(state) = app.try_state::<crate::state::AppState>() {
        let s = state.settings.get();
        if s.speech_engine == id {
            state.speech.prewarm(&s.speech_engine, &s.language, false);
        }
    }
}

/// Why a model of the list is not fetched on this system (the words builder-windows wrote for the setup).
pub(crate) fn not_here_note(id: &str) -> String {
    if id == crate::llm::QWEN3_4B || id == crate::llm::QWEN3_1_7B { language_model_note(true) } else { unsupported_note(id) }
}

/// The HTTP client every download of the list uses: https only (`secure_client`).
pub(crate) fn client(version: &str) -> Result<reqwest::Client, DownloadError> {
    secure_client(format!("FlowShip/{version}"), Addresses::Https).connect_timeout(Duration::from_secs(20)).build().map_err(|e| DownloadError::Network(e.to_string()))
}

/// Redirects one download may follow. GitHub and the model host send one or two.
pub(crate) const MOST_REDIRECTS: usize = 8;

/// Where a download may go. The app always uses `Https`. Plain http to this computer (127.0.0.1, localhost, ::1)
/// exists only in test builds, where a local server stands in for the model host and the release server, so in the
/// app a redirect from a real host can never make FlowShip send a request to a service on this computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Addresses {
    Https,
    #[cfg(test)]
    ThisComputerToo,
}

impl Addresses {
    /// Plain http to this computer is allowed: only the tests' variant says yes.
    pub(crate) fn this_computer(self) -> bool {
        match self {
            Addresses::Https => false,
            #[cfg(test)]
            Addresses::ThisComputerToo => true,
        }
    }

    /// The rule for every address a download goes to, the first one and each redirect.
    pub(crate) fn allow(self, url: &str) -> bool {
        flowship_core::update::is_trusted_url(url, self.this_computer())
    }
}

/// The one transport policy for every file FlowShip downloads: the files of the dependency list (`client` here) and
/// FlowShip's own updates (`updater::engine::client`). Both clients are built by this function, with `Addresses::Https`
/// in the app. Every redirect must go to `https` again, and at most `MOST_REDIRECTS` are followed; a redirect elsewhere
/// is handed back unfollowed, which is not a success. A redirect policy only sees redirects, so the first address is
/// held to the same rule where the request is made (`fetch_file` here, the offer's check in `flowship_core::update`
/// for the updater).
pub(crate) fn secure_client(user_agent: String, addresses: Addresses) -> reqwest::ClientBuilder {
    crate::net::builder().user_agent(user_agent).redirect(redirect_policy(addresses))
}

/// The redirect half of `secure_client`.
pub(crate) fn redirect_policy(addresses: Addresses) -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(move |attempt| {
        if attempt.previous().len() >= MOST_REDIRECTS {
            attempt.error("too many redirects")
        } else if addresses.allow(attempt.url().as_str()) {
            attempt.follow()
        } else {
            // Not https: hand back the redirect itself, which is not a success, so nothing is fetched.
            attempt.stop()
        }
    })
}

/* ---------------------------------------------- a model file stays what was verified */

// A model is parsed inside FlowShip, which holds microphone and accessibility access, and the models folder can be
// written by any program the person runs. So a file counts as ready only while it is the file whose SHA-256 matched.
// When the hash matches, its stamp is recorded: size, modification time, and on macOS the change time and the inode,
// which a program running as the person cannot set back (writing the file, or renaming another one over it, moves
// them). The record (`RECORD`, in the models folder) is signed with a key kept in the vault, so a program that rewrites
// it gains nothing: a record whose signature does not verify is no record. While a file's stamp is the recorded one it
// is not hashed again (hashing 3 GB at every use would cost seconds); otherwise it is hashed again in the background,
// one file at a time in the whole app, and counts as missing until that passes. A file that fails is moved aside
// (`<file>.changed`), never used, and the plan offers it again.
//
// The key is read from the vault only as it is already open this launch (`vault::model_record_key`): never a keychain
// read of its own, so never a prompt at launch, and never a wait for the vault's lock, which a keychain prompt can hold
// for as long as it shows (a dictation must never wait behind it). Once this launch has the key it keeps it
// (`KNOWN_KEY`), so later checks never touch the vault. When the vault is not open (no saved API keys, so nothing reads
// it) or busy, the record cannot be checked: it is not trusted and not rewritten, the files are hashed in the
// background, and a file hashed in this launch is trusted for the rest of it (`TRUSTED_NOW`, in memory, out of other
// programs' reach). On Windows the record is unsigned and taken as written until the Windows vault is wired to it
// (`SIGNED`; a later round).

/// What identifies a file on the disk at the moment its SHA-256 matched.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, serde::Deserialize)]
struct Stamp {
    size: u64,
    /// Nanoseconds since 1970; 0 where the system does not say.
    modified: u64,
    /// The inode's change time, nanoseconds since 1970 (Unix); 0 on Windows.
    changed: u64,
    /// The inode number (Unix); 0 on Windows.
    inode: u64,
}

impl Stamp {
    fn of(meta: &std::fs::Metadata) -> Stamp {
        let modified = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| u64::try_from(d.as_nanos()).unwrap_or(u64::MAX));
        #[cfg(unix)]
        let (changed, inode) = {
            use std::os::unix::fs::MetadataExt;
            ((meta.ctime().max(0) as u64).saturating_mul(1_000_000_000).saturating_add(meta.ctime_nsec().max(0) as u64), meta.ino())
        };
        #[cfg(not(unix))]
        let (changed, inode) = (0, 0);
        Stamp { size: meta.len(), modified, changed, inode }
    }

    fn at(path: &Path) -> Option<Stamp> {
        std::fs::metadata(path).ok().map(|m| Stamp::of(&m))
    }
}

/// The record of verified files, in the models folder.
const RECORD: &str = ".verified.json";
/// The record's shape. A record of another version (the unsigned one of the first round) is no record.
const RECORD_VERSION: u32 = 2;
/// This build signs the record (macOS). Windows does not yet: see above.
const SIGNED: bool = cfg!(not(windows));
static RECORD_WRITE: Mutex<()> = Mutex::new(());

type Files = std::collections::BTreeMap<String, Stamp>;

#[derive(Serialize, serde::Deserialize)]
struct Record {
    version: u32,
    files: Files,
    #[serde(default)]
    signature: Option<String>,
}

/// The key that signs the record, as the vault holds it this launch (never read for this alone). `make`: create it when
/// the open vault lacks it, only where the record is signed (after a hash, on a background thread).
fn record_key(make: bool) -> Option<Vec<u8>> {
    if !SIGNED {
        return None;
    }
    #[cfg(test)]
    if let Some(source) = KEY_SOURCE.with(|s| s.borrow().clone()) {
        return source(make).and_then(|text| hex::decode(text).ok());
    }
    if let Some(key) = KNOWN_KEY.get() {
        return Some(key.clone());
    }
    // Never waits: while the vault is not open, or busy behind a keychain prompt, this is None and the file is hashed.
    let key = crate::vault::model_record_key(make).and_then(|text| hex::decode(text).ok())?;
    Some(KNOWN_KEY.get_or_init(|| key).clone())
}

/// The record's key, once this launch has had it: later checks never touch the vault again.
static KNOWN_KEY: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();

#[cfg(test)]
type KeySource = std::sync::Arc<dyn Fn(bool) -> Option<String>>;

#[cfg(test)]
thread_local! {
    /// Tests: where this thread's record key comes from instead of the shared stand-in (a vault that is not open).
    static KEY_SOURCE: std::cell::RefCell<Option<KeySource>> = const { std::cell::RefCell::new(None) };
}

/// Tests: runs `f` with this thread's record key taken from `source`.
#[cfg(test)]
pub(crate) fn with_record_key_from<R>(source: impl Fn(bool) -> Option<String> + 'static, f: impl FnOnce() -> R) -> R {
    KEY_SOURCE.with(|s| *s.borrow_mut() = Some(std::sync::Arc::new(source)));
    let result = f();
    KEY_SOURCE.with(|s| *s.borrow_mut() = None);
    result
}

/// HMAC-SHA256 (RFC 2104) of `message` under `key`.
fn hmac_sha256(key: &[u8], message: &[u8]) -> [u8; 32] {
    const BLOCK: usize = 64;
    let mut padded = [0u8; BLOCK];
    if key.len() > BLOCK {
        padded[..32].copy_from_slice(&Sha256::digest(key));
    } else {
        padded[..key.len()].copy_from_slice(key);
    }
    let mut inner = Sha256::new();
    inner.update(padded.map(|b| b ^ 0x36));
    inner.update(message);
    let mut outer = Sha256::new();
    outer.update(padded.map(|b| b ^ 0x5c));
    outer.update(inner.finalize());
    outer.finalize().into()
}

fn signature_of(files: &Files, key: &[u8]) -> String {
    hex::encode(hmac_sha256(key, &serde_json::to_vec(&(RECORD_VERSION, files)).unwrap_or_default()))
}

/// Compares two signatures in a time that does not depend on where they differ.
fn same_signature(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// The files a record vouches for: every one when its signature verifies under `key`, none when it does not or when a
/// build that signs has no key. A build that does not sign (Windows, for now) takes the record as written.
fn vouched(bytes: &[u8], key: Option<&[u8]>, signed: bool) -> Files {
    let Ok(record) = serde_json::from_slice::<Record>(bytes) else { return Files::new() };
    if record.version != RECORD_VERSION {
        return Files::new();
    }
    if !signed {
        return record.files;
    }
    match (key, record.signature.as_deref()) {
        (Some(key), Some(signature)) if same_signature(signature, &signature_of(&record.files, key)) => record.files,
        _ => Files::new(),
    }
}

fn read_record(dir: &Path, key: Option<&[u8]>) -> Files {
    std::fs::read(dir.join(RECORD)).map(|bytes| vouched(&bytes, key, SIGNED)).unwrap_or_default()
}

/// Changes the record, one change at a time, signed and written whole, then renamed into place. Without the key a
/// signing build leaves the record as it is: an unsigned one would not be read, and its other entries stay good.
fn change_record(dir: &Path, change: impl FnOnce(&mut Files)) {
    // The key first, outside the record's lock: making it is a keychain write.
    let key = record_key(true);
    let _one_at_a_time = lock(&RECORD_WRITE);
    if SIGNED && key.is_none() {
        return;
    }
    let mut files = read_record(dir, key.as_deref());
    // What this launch verified goes in too, now that it can be signed: a launch whose vault opened only after its checks
    // keeps them for the next launch.
    for (path, stamp) in lock(&TRUSTED_NOW).iter() {
        if let Ok(relative) = path.strip_prefix(dir) {
            files.insert(relative.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/"), *stamp);
        }
    }
    change(&mut files);
    let signature = key.as_deref().map(|k| signature_of(&files, k));
    let record = Record { version: RECORD_VERSION, files, signature };
    let temporary = dir.join(format!("{RECORD}.tmp"));
    let written = serde_json::to_vec(&record).ok().is_some_and(|bytes| std::fs::write(&temporary, bytes).is_ok());
    if !written || std::fs::rename(&temporary, dir.join(RECORD)).is_err() {
        // Not the folder: its path holds the user's name.
        log::warn!("models: could not save the record of verified files");
    }
}

/// Files whose hash matched in this launch, with the stamp they had: trusted for the rest of the launch.
static TRUSTED_NOW: Mutex<Vec<(PathBuf, Stamp)>> = Mutex::new(Vec::new());

fn trust_now(path: &Path, stamp: Stamp) {
    let mut trusted = lock(&TRUSTED_NOW);
    trusted.retain(|(p, _)| p != path);
    trusted.push((path.to_path_buf(), stamp));
}

fn forget(dir: &Path, file: &ModelFile) {
    let path = dir.join(file.path);
    lock(&TRUSTED_NOW).retain(|(p, _)| p != &path);
    change_record(dir, |r| {
        r.remove(file.path);
    });
}

/// Tests: a new launch, for the files of `dir`: only the signed record vouches for them now.
#[cfg(test)]
pub(crate) fn forget_this_launch(dir: &Path) {
    lock(&TRUSTED_NOW).retain(|(p, _)| !p.starts_with(dir));
}

/// Records `file` as verified, with its stamp now. Called right after its SHA-256 matched.
pub(crate) fn record_verified(dir: &Path, file: &ModelFile) {
    if let Some(stamp) = Stamp::at(&dir.join(file.path)) {
        trust_now(&dir.join(file.path), stamp);
        change_record(dir, |r| {
            r.insert(file.path.to_string(), stamp);
        });
    }
}

/// What is known about a file at its final name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OnDisk {
    /// Not there, or not at its pinned size.
    Missing,
    /// Its stamp is the one it had when its hash matched (in this launch, or in the signed record).
    Verified,
    /// At its size, but changed since its hash matched, or not vouched for: its hash is checked before it counts.
    Unchecked,
}

pub(crate) fn on_disk(dir: &Path, file: &ModelFile) -> OnDisk {
    let path = dir.join(file.path);
    let Some(stamp) = Stamp::at(&path) else { return OnDisk::Missing };
    if stamp.size != file.size_bytes || lock(&FAILED).contains(&(path.clone(), stamp)) {
        OnDisk::Missing
    } else if lock(&TRUSTED_NOW).contains(&(path, stamp)) || read_record(dir, record_key(false).as_deref()).get(file.path) == Some(&stamp) {
        OnDisk::Verified
    } else {
        OnDisk::Unchecked
    }
}

/// Whether `file` can be used now: verified and unchanged since. A file at its size that is not is queued for its hash
/// (one at a time), and counts as missing until that passes: the answer never waits for a hash, so dictation never does.
pub(crate) fn file_ready(dir: &Path, file: &'static ModelFile) -> bool {
    match on_disk(dir, file) {
        OnDisk::Verified => true,
        OnDisk::Missing => false,
        OnDisk::Unchecked => {
            check_in_background(dir, file);
            false
        }
    }
}

/// A file of this model is waiting for its hash: the model counts as missing until that ends, and says so.
pub(crate) fn checking(models_dir: &Path, id: &str) -> bool {
    download_spec(id).is_some_and(|spec| spec.files.iter().any(|f| lock(&CHECKING).contains(&models_dir.join(f.path)) || on_disk(models_dir, f) == OnDisk::Unchecked))
}

/// Files being hashed now, by their full path, and the signal that one ended.
static CHECKING: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
static CHECKED: std::sync::Condvar = std::sync::Condvar::new();
/// One hash at a time in the whole app: the background queue, the pass and the launch all take it.
static HASHING: Mutex<()> = Mutex::new(());
/// Files waiting for a check in the background, and whether its one worker runs.
static QUEUE: Mutex<Vec<(PathBuf, &'static ModelFile)>> = Mutex::new(Vec::new());
static QUEUE_WORKER: Mutex<bool> = Mutex::new(false);
/// Paths in the models folder checked before the others that wait: the speech model in use.
static FIRST: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Tests: every file hashed by a check, by its full path, once per hash.
#[cfg(test)]
static HASHED: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

#[cfg(test)]
pub(crate) fn hashes_of(path: &Path) -> usize {
    lock(&HASHED).iter().filter(|p| p.as_path() == path).count()
}

/// Tests: when each file was queued (false) and when its hash started (true), in order.
#[cfg(test)]
static EVENTS: Mutex<Vec<(bool, PathBuf)>> = Mutex::new(Vec::new());

/// Tests: the queue's worker does not pick while this is set (the list has not finished asking).
#[cfg(test)]
static HOLD_QUEUE: AtomicBool = AtomicBool::new(false);

/// Tests: how many hashes run now, and the most that ever ran at once in this process.
#[cfg(test)]
static HASHING_NOW: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
#[cfg(test)]
pub(crate) static MOST_HASHING_AT_ONCE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

#[cfg(test)]
struct HashingNow;

#[cfg(test)]
impl HashingNow {
    fn start() -> HashingNow {
        let now = HASHING_NOW.fetch_add(1, Ordering::SeqCst) + 1;
        MOST_HASHING_AT_ONCE.fetch_max(now, Ordering::SeqCst);
        HashingNow
    }
}

#[cfg(test)]
impl Drop for HashingNow {
    fn drop(&mut self) {
        HASHING_NOW.fetch_sub(1, Ordering::SeqCst);
    }
}

/// The files the queue checks before the others that wait (paths in the models folder): the speech model in use.
pub(crate) fn check_first(paths: &[&str]) {
    *lock(&FIRST) = paths.iter().map(|p| p.to_string()).collect();
}

/// Runs `then` once the files of `files` that are on the disk have had their check (waiting for one running or queued,
/// hashing now if none has started). For the launch's warm-up of Flow's model: right after an update the model may
/// still be checked, and a warm-up that looked once would skip it for the whole launch. Returns whether all are verified.
pub(crate) fn when_checked(dir: &Path, files: &[&'static ModelFile], then: impl FnOnce()) -> bool {
    let mut verified = true;
    for file in files {
        verified &= verify_now(dir, file);
    }
    then();
    verified
}

/// Queues `file` for its check. One worker takes the queue one file at a time, the speech model in use first.
fn check_in_background(dir: &Path, file: &'static ModelFile) {
    let path = dir.join(file.path);
    if lock(&CHECKING).contains(&path) {
        return;
    }
    let mut queue = lock(&QUEUE);
    if queue.iter().any(|(d, f)| d.join(f.path) == path) {
        return;
    }
    queue.push((dir.to_path_buf(), file));
    #[cfg(test)]
    lock(&EVENTS).push((false, path.clone()));
    let mut runs = lock(&QUEUE_WORKER);
    if *runs {
        return;
    }
    *runs = true;
    drop(runs);
    drop(queue);
    std::thread::spawn(|| {
        loop {
            let (dir, file) = {
                let mut queue = lock(&QUEUE);
                // Tests: held under the queue's lock, so nothing queued while the hold is on can be picked early.
                #[cfg(test)]
                if HOLD_QUEUE.load(Ordering::SeqCst) {
                    drop(queue);
                    std::thread::sleep(Duration::from_millis(1));
                    continue;
                }
                if queue.is_empty() {
                    *lock(&QUEUE_WORKER) = false;
                    return;
                }
                let first = lock(&FIRST).clone();
                let next = queue.iter().position(|(_, f)| first.iter().any(|p| p == f.path)).unwrap_or(0);
                queue.remove(next)
            };
            let verified = verify_now(&dir, file);
            tell_the_windows(&dir, file, verified);
        }
    });
}

/// Checks `file` now, on this thread (a thread of the pass, or of the launch): waits for a check of it that is already
/// running, then hashes it if it still needs it. True when it is verified.
pub(crate) fn verify_now(dir: &Path, file: &ModelFile) -> bool {
    let path = dir.join(file.path);
    {
        let mut checking = lock(&CHECKING);
        while checking.contains(&path) {
            checking = CHECKED.wait(checking).unwrap_or_else(|p| p.into_inner());
        }
        match on_disk(dir, file) {
            OnDisk::Verified => return true,
            OnDisk::Missing => return false,
            OnDisk::Unchecked => checking.push(path.clone()),
        }
    }
    let verified = check(dir, file, &path);
    done_checking(&path);
    verified
}

fn done_checking(path: &Path) {
    lock(&CHECKING).retain(|p| p != path);
    CHECKED.notify_all();
}

/// Hashes the file at `path`, one hash at a time in the whole app. A match is trusted for this launch and recorded with
/// the stamp it had while it was read; a mismatch is moved aside.
fn check(dir: &Path, file: &ModelFile, path: &Path) -> bool {
    let (before, matched) = {
        let _one_hash_at_a_time = lock(&HASHING);
        let Some(before) = Stamp::at(path) else { return false };
        if before.size != file.size_bytes {
            return false;
        }
        #[cfg(test)]
        lock(&HASHED).push(path.to_path_buf());
        #[cfg(test)]
        lock(&EVENTS).push((true, path.to_path_buf()));
        #[cfg(test)]
        let _counted = HashingNow::start();
        let hashed = hash_file(path);
        if Stamp::at(path) != Some(before) {
            // It changed while it was read: the next use checks it again.
            return false;
        }
        (before, hashed.map(|(hasher, len)| len == file.size_bytes && hex::encode(hasher.finalize()).eq_ignore_ascii_case(file.sha256)))
    };
    // The hashing lock is let go of before the record is written, so the next file's check never waits for the record.
    match matched {
        Ok(true) => {
            trust_now(path, before);
            change_record(dir, |r| {
                r.insert(file.path.to_string(), before);
            });
            true
        }
        Ok(false) => {
            set_aside(dir, file, path);
            false
        }
        Err(e) => {
            log::warn!("models: could not read {} to check it: {e}", file.path);
            false
        }
    }
}

/// A file that failed its hash: moved to `<file>.changed`, so nothing loads it, and forgotten by the record. The plan
/// lists it as changed on the disk, to download again; the copy goes when the file is downloaded again or removed.
fn set_aside(dir: &Path, file: &ModelFile, path: &Path) {
    log::warn!("models: {} changed on the disk since its hash matched; moved aside, to download again", file.path);
    let aside = changed_copy(path);
    let _ = std::fs::remove_file(&aside);
    if std::fs::rename(path, &aside).is_err()
        && std::fs::remove_file(path).is_err()
        && let Some(stamp) = Stamp::at(path)
    {
        // Windows keeps a file that is in use: it stays missing, and is not hashed again until it changes.
        lock(&FAILED).push((path.to_path_buf(), stamp));
    }
    forget(dir, file);
}

/// Files that failed their hash and could not be moved aside, with the stamp they failed with.
static FAILED: Mutex<Vec<(PathBuf, Stamp)>> = Mutex::new(Vec::new());

/// Where a file that failed its check is moved: `<file>.changed` beside it.
pub(crate) fn changed_copy(path: &Path) -> PathBuf {
    let mut name = path.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    name.push(".changed");
    path.with_file_name(name)
}

/// The app, once it runs, so a check that ends in the background can tell the windows.
static APP: std::sync::OnceLock<AppHandle> = std::sync::OnceLock::new();

/// At launch: remembers the app for the checks, then checks the files of the models the settings use that are not
/// verified (after an update, or when the record cannot be read this launch), in the order given (the speech model in
/// use first), one at a time, on this thread. Other downloaded models are checked when something asks for them.
pub(crate) fn check_at_launch(app: &AppHandle, dir: &Path, ids: &[&str]) {
    let _ = APP.set(app.clone());
    let mut files: Vec<&'static ModelFile> = Vec::new();
    for id in ids {
        for file in download_spec(id).map_or(&[][..], |d| d.files) {
            if !files.iter().any(|f| f.path == file.path) {
                files.push(file);
            }
        }
    }
    if let Some(speech) = ids.first().and_then(|id| download_spec(id)) {
        check_first(&speech.files.iter().map(|f| f.path).collect::<Vec<_>>());
    }
    check_files_now(dir, &files);
}

/// The launch's checks: each of `files` that is not vouched for is hashed now, in this order, on this thread. Asks the
/// vault nothing beyond what it holds open (`record_key`): with the vault closed, the files hashed here are trusted in
/// memory for the launch.
fn check_files_now(dir: &Path, files: &[&'static ModelFile]) {
    for file in files {
        if on_disk(dir, file) == OnDisk::Unchecked {
            let verified = verify_now(dir, file);
            tell_the_windows(dir, file, verified);
        }
    }
}

/// After a check: the model list and the plan follow (a model became ready, or changed and is to download again).
fn tell_the_windows(dir: &Path, file: &ModelFile, verified: bool) {
    let Some(app) = APP.get() else { return };
    let state = app.try_state::<crate::state::AppState>();
    let set_aside = !verified && changed_copy(&dir.join(file.path)).exists();
    for spec in DOWNLOADS.iter().filter(|d| d.files.iter().any(|f| f.path == file.path)) {
        // A model that failed its check is let go of where it was loaded, so nothing keeps using what was there.
        if set_aside {
            if spec.id == crate::voice::VOICE_MODEL_ID {
                crate::voice::model_changed();
            } else if let Some(state) = &state {
                state.speech.unload(spec.id);
            }
        }
        if state.as_ref().is_some_and(|s| s.models.progress(spec.id).is_some()) {
            continue;
        }
        let ready = verified && ready_path(dir, spec.id).is_some();
        emit(app, spec.id, if ready { 1.0 } else { 0.0 }, if ready { Status::Ready } else { Status::Available });
    }
}

/// Where a pinned file is fetched from: its own address, or the same path under `base` (a stand-in server in the
/// tests). A test never reaches the real network: with no stand-in, the address is one nothing listens on.
pub(crate) fn address(file: &ModelFile, base: Option<&str>) -> String {
    #[cfg(test)]
    let base = base.map(str::to_string).or_else(|| lock(&TEST_MIRROR).clone()).or_else(|| Some("http://127.0.0.1:9".to_string()));
    match base {
        Some(base) => format!("{}/{}", base.trim_end_matches('/'), file.path),
        None => file.url.to_string(),
    }
}

/// Tests: the stand-in server every download without a base of its own goes to.
#[cfg(test)]
pub(crate) static TEST_MIRROR: Mutex<Option<String>> = Mutex::new(None);

/// Requests for a pinned file sent so far by this process (each attempt counts once).
pub(crate) static FETCHES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Fetches one pinned file into `dir`: into `<file>.part` first, hashing as it goes, resuming a `.part` that is
/// there, and renamed into place only when the size and the SHA-256 match, then recorded as verified. `addresses` is the
/// rule for the first address and every redirect (`Addresses::Https` in the app; the client's redirect policy is built
/// with the same one, `secure_client`). `progress` gets
/// the bytes of this file on the disk so far; `stop` says when to stop (the pass's Stop, or this file's Cancel in the
/// model list). The one download engine: the setup's pass calls it, and the model list's buttons run that pass.
pub(crate) async fn fetch_file(
    client: &reqwest::Client,
    addresses: Addresses,
    url: &str,
    dir: &Path,
    spec: &ModelFile,
    stop: &(dyn Fn() -> bool + Sync),
    progress: &mut (dyn FnMut(u64) + Send),
) -> Result<(), DownloadError> {
    use futures_util::StreamExt;
    use tokio::io::AsyncWriteExt;

    let final_path = dir.join(spec.path);
    let part = part_path(&final_path);
    if let Some(parent) = final_path.parent() {
        tokio::fs::create_dir_all(parent).await.map_err(DownloadError::Io)?;
    }

    // Resume: hash what is already on disk, then ask for the rest.
    let mut hasher = Sha256::new();
    let mut have: u64 = 0;
    if let Ok(meta) = tokio::fs::metadata(&part).await
        && meta.len() > 0
        && meta.len() < spec.size_bytes
    {
        let part_path = part.clone();
        let hashed = tauri::async_runtime::spawn_blocking(move || hash_file(&part_path)).await;
        if let Ok(Ok((h, len))) = hashed {
            hasher = h;
            have = len;
        }
    }

    // https only (`secure_client`): a plain address is refused before anything is sent.
    if !addresses.allow(url) {
        return Err(DownloadError::Refused(format!("{url} is not an https address")));
    }
    FETCHES.fetch_add(1, Ordering::SeqCst);
    let mut request = client.get(url);
    if have > 0 {
        request = request.header(reqwest::header::RANGE, format!("bytes={have}-"));
    }
    let response = request.send().await.map_err(|e| DownloadError::Network(e.to_string()))?;
    let response = response.error_for_status().map_err(|e| DownloadError::Network(e.to_string()))?;
    // A redirect the policy did not follow (to an address that is not https) comes back as itself: nothing to write.
    if !response.status().is_success() {
        return Err(DownloadError::Refused(format!("the server answered {} and the policy did not follow it", response.status())));
    }
    let resumed = have > 0 && response.status() == reqwest::StatusCode::PARTIAL_CONTENT;
    if !resumed {
        hasher = Sha256::new();
        have = 0;
    }
    let mut file = tokio::fs::OpenOptions::new().create(true).write(true).append(resumed).truncate(!resumed).open(&part).await.map_err(DownloadError::Io)?;
    progress(have);

    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        if stop() {
            // Stopped: what arrived stays in the `.part`, as after a dropped connection, so the next start asks only
            // for the rest. A `.part` is never used as a model: it gets its final name only after the size and the
            // SHA-256 match.
            file.flush().await.map_err(DownloadError::Io)?;
            return Err(DownloadError::Cancelled);
        }
        // A dropped connection keeps what arrived in the `.part`, so the next try resumes from there.
        let chunk = chunk.map_err(|e| DownloadError::Network(e.to_string()))?;
        file.write_all(&chunk).await.map_err(DownloadError::Io)?;
        hasher.update(&chunk);
        have += chunk.len() as u64;
        if have > spec.size_bytes {
            drop(file);
            let _ = tokio::fs::remove_file(&part).await;
            return Err(DownloadError::Mismatch("the file is larger than expected".into()));
        }
        progress(have);
    }
    file.flush().await.map_err(DownloadError::Io)?;
    file.sync_all().await.map_err(DownloadError::Io)?;
    drop(file);

    let digest = hex::encode(hasher.finalize());
    // Fewer bytes than the file has, with no error, is a connection that ended early: they stay for the resume.
    if have < spec.size_bytes {
        return Err(DownloadError::Network(format!("the connection ended after {have} of {} bytes", spec.size_bytes)));
    }
    if have != spec.size_bytes || !digest.eq_ignore_ascii_case(spec.sha256) {
        let _ = tokio::fs::remove_file(&part).await;
        return Err(DownloadError::Mismatch(format!("expected {} bytes and the pinned SHA-256, got {have} bytes", spec.size_bytes)));
    }
    tokio::fs::rename(&part, &final_path).await.map_err(DownloadError::Io)?;
    // The hash matched as the bytes arrived: this file is trusted while its size and modification time stay.
    record_verified(dir, spec);
    let _ = tokio::fs::remove_file(changed_copy(&final_path)).await;
    Ok(())
}

/// Where a file downloads to before it is verified: `<file>.part` beside it.
pub(crate) fn part_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    name.push(".part");
    path.with_file_name(name)
}

fn hash_file(path: &Path) -> std::io::Result<(Sha256, u64)> {
    use std::io::Read;
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    let mut total = 0u64;
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        total += n as u64;
    }
    Ok((hasher, total))
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum DownloadError {
    #[error("cancelled")]
    Cancelled,
    #[error("network: {0}")]
    Network(String),
    #[error("file: {0}")]
    Io(std::io::Error),
    #[error("verification failed: {0}")]
    Mismatch(String),
    /// An address that is not https, or a redirect to one: nothing was fetched, and trying again would not change that.
    #[error("refused: {0}")]
    Refused(String),
}

fn emit(app: &AppHandle, id: &str, progress: f64, status: Status) {
    let _ = app.emit("model-progress", ProgressEvent { id: id.to_string(), progress, status });
}

fn set_offline(app: &AppHandle, offline: bool) {
    if let Some(state) = app.try_state::<crate::state::AppState>() {
        state.set_offline(offline);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::deps::{PARAKEET_V2_FILES, PARAKEET_V3_FILES, PHONON_FILES, SILERO_VAD};
    use std::time::Instant;

    /// A file the download installed: at its pinned size (sparse, nothing is fetched) and recorded as verified, as the
    /// download records each file whose hash matched.
    fn installed(dir: &Path, f: &ModelFile) {
        let path = dir.join(f.path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::File::create(&path).unwrap().set_len(f.size_bytes).unwrap();
        record_verified(dir, f);
    }

    #[test]
    fn a_language_model_that_cannot_run_says_so_not_speech() {
        for windows in [true, false] {
            let note = language_model_note(windows);
            assert!(note.contains("language model") && !note.contains("speech"), "{note}");
        }
        assert!(language_model_note(true).contains("Windows"));
        for id in [crate::llm::QWEN3_4B, crate::llm::QWEN3_1_7B] {
            assert!(!unsupported_note(id).contains("speech models"), "{id}: {}", unsupported_note(id));
        }
        assert!(unsupported_note(settings::PARAKEET_V2).contains("speech models"));
    }

    #[test]
    fn pinned_downloads_are_complete() {
        for d in DOWNLOADS {
            assert!(!d.files.is_empty());
            for f in d.files {
                assert!(f.url.starts_with("https://huggingface.co/"), "{}", f.url);
                // Every file is pinned to a commit, never a branch.
                let revision = f.url.split("/resolve/").nth(1).and_then(|r| r.split('/').next()).unwrap_or("");
                assert!(revision.len() == 40 && revision.chars().all(|c| c.is_ascii_hexdigit()), "{}", f.url);
                assert_eq!(f.sha256.len(), 64);
                assert!(f.sha256.chars().all(|c| c.is_ascii_hexdigit()));
                assert!(f.size_bytes > 0);
                assert!(!f.path.starts_with('/') && !f.path.contains(".."));
            }
        }
        // Each open speech model: its Q4_K_M file plus the shared 1.2 MB voice-activity gate.
        assert_eq!(download_spec(settings::PARAKEET_V2).unwrap().size_bytes(), 475_491_840 + 1_241_056);
        assert_eq!(download_spec(settings::PARAKEET_V3).unwrap().size_bytes(), 485_425_504 + 1_241_056);
        assert_eq!(download_spec(settings::WHISPER_TURBO).unwrap().size_bytes(), 536_069_696 + 1_241_056);
        for m in SPEECH_MODELS {
            let files = download_spec(m.id).unwrap().files;
            assert_eq!(files.last().unwrap().path, VAD_PATH, "{} brings the gate", m.id);
            assert!(m.credit.contains("under") && !m.credit.contains('\u{2014}'), "{}", m.id);
        }
        // The voice model: Q8 weights, tokenizer, config, and five voices (about 66 MB).
        let phonon = download_spec(crate::voice::VOICE_MODEL_ID).unwrap();
        assert_eq!(phonon.files.len(), 8);
        assert_eq!(phonon.size_bytes(), 64_512_352 + 277_967 + 4_634 + 5 * 256_136);
    }

    #[test]
    fn readiness_checks_every_file() {
        let dir = std::env::temp_dir().join(format!("flowship-models-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(ready_path(&dir, settings::PARAKEET_V2).is_none());
        std::fs::write(dir.join(PARAKEET_V2_FILES[0].path), b"short").unwrap();
        assert!(ready_path(&dir, settings::PARAKEET_V2).is_none());
        assert!(ready_path(&dir, settings::APPLE_SPEECH).is_none());
        // The model at full size is not enough: the gate has to be there too.
        installed(&dir, &PARAKEET_V2_FILES[0]);
        assert!(ready_path(&dir, settings::PARAKEET_V2).is_none());
        installed(&dir, &SILERO_VAD);
        assert_eq!(ready_path(&dir, settings::PARAKEET_V2), Some(dir.join("parakeet-tdt-0.6b-v2-Q4_K_M.gguf")));
        // Every Phonon file but one, at full size: still not ready.
        for f in &PHONON_FILES[..7] {
            installed(&dir, f);
        }
        assert!(ready_path(&dir, crate::voice::VOICE_MODEL_ID).is_none());
        let last = dir.join(PHONON_FILES[7].path);
        installed(&dir, &PHONON_FILES[7]);
        assert_eq!(ready_path(&dir, crate::voice::VOICE_MODEL_ID), Some(dir.join("phonon-31m-en/model.q8.gguf")));
        assert_eq!(part_path(&last), dir.join("phonon-31m-en/voices/zoey.safetensors.part"));
        let models = Models::new(dir.clone());
        models.remove(crate::voice::VOICE_MODEL_ID).unwrap();
        assert!(!dir.join("phonon-31m-en").exists(), "the model's folders go too");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_shared_gate_stays_while_another_speech_model_needs_it() {
        let dir = std::env::temp_dir().join(format!("flowship-models-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let fill = |f: &ModelFile| installed(&dir, f);
        fill(&PARAKEET_V2_FILES[0]);
        fill(&PARAKEET_V3_FILES[0]);
        fill(&SILERO_VAD);
        assert!(ready_path(&dir, settings::PARAKEET_V2).is_some() && ready_path(&dir, settings::PARAKEET_V3).is_some());
        let models = Models::new(dir.clone());
        models.remove(settings::PARAKEET_V3).unwrap();
        assert!(!dir.join(PARAKEET_V3_FILES[0].path).exists());
        assert!(dir.join(VAD_PATH).exists(), "v2 still uses the gate");
        assert!(ready_path(&dir, settings::PARAKEET_V2).is_some());
        models.remove(settings::PARAKEET_V2).unwrap();
        assert!(!dir.join(VAD_PATH).exists(), "the last speech model takes the gate with it");
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A folder with empty (sparse) files of the pinned sizes for these models, installed as the download leaves them, so `ready_path` finds them.
    fn dir_with(ids: &[&str]) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("flowship-models-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        for id in ids {
            for file in download_spec(id).unwrap().files {
                installed(&dir, file);
            }
        }
        dir
    }

    #[test]
    fn device_apply_every_downloaded_language_model_is_listed_and_can_be_removed() {
        let (large, small) = (crate::llm::QWEN3_4B, crate::llm::QWEN3_1_7B);
        let dir = dir_with(&[large, small]);
        let models = Models::new(dir.clone());
        // Whichever is in use, and whether or not this Mac may run the large one, both are listed: the one in use first and
        // marked, the other after it, so the person can see both and free the space of either.
        for (active, other, large_ok) in [(small, large, false), (small, large, true), (large, small, true), (large, small, false)] {
            let rows = models.language_models(active, large_ok);
            assert_eq!(rows.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), vec![active, other], "active {active}, large ok {large_ok}");
            // The one in use is marked as best, except the large model chosen on a Mac below 12 GB: there the small one is.
            let marked = if active == large && !large_ok { vec![None, Some(true)] } else { vec![Some(true), None] };
            assert_eq!(rows.iter().map(|m| m.recommended).collect::<Vec<_>>(), marked, "active {active}, large ok {large_ok}");
            assert!(rows.iter().all(|m| m.kind == "language" && m.size_bytes > 0));
        }
        // Removing the one that is not in use leaves the other; its files are gone.
        models.remove(large).unwrap();
        assert!(ready_path(&dir, large).is_none() && ready_path(&dir, small).is_some());
        assert_eq!(models.language_models(small, true).iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), vec![small], "a model that is not on the disk is not listed as an extra");
        // And the one in use can be removed too: it stays listed, to download again.
        models.remove(small).unwrap();
        assert!(ready_path(&dir, small).is_none());
        assert_eq!(models.language_models(small, true).iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), vec![small]);
        std::fs::remove_dir_all(&dir).ok();
        // The listing itself includes the models on the disk, in the same way.
        let both = dir_with(&[large, small]);
        let listed = Models::new(both.clone()).list(None, None, &[]);
        assert_eq!(listed.iter().filter(|m| m.kind == "language").count(), 2, "both downloaded language models are in the list");
        std::fs::remove_dir_all(&both).ok();
    }

    #[test]
    fn device_apply_the_note_of_the_model_not_in_use_says_what_is_true_on_this_mac() {
        let (large, small) = (crate::llm::QWEN3_4B, crate::llm::QWEN3_1_7B);
        // Below 12 GB the large model is not recommended (D80), but the person can still choose it, and then it runs
        // (`llm::resolve` runs the chosen model when it is on the disk). The note says that, what they would notice, and
        // that it can be removed; it never says the model does not run.
        let note = other_model_note(large, "4 billion", false);
        assert!(note.contains("12 GB") && note.contains("not recommended on this Mac") && note.contains("remove it"), "{note}");
        assert!(note.contains("more slowly") && note.contains("other apps"), "what the person will notice: {note}");
        assert!(!note.contains("does not run") && !note.contains("runs only while"), "{note}");
        // On a Mac that may run it, and for the small model anywhere, it stands in while the one in use is not downloaded.
        for (id, large_ok) in [(large, true), (small, true), (small, false)] {
            let note = other_model_note(id, "1.7 billion", large_ok);
            assert!(note.contains("runs only while the one above is not downloaded") && note.contains("remove it"), "{id}: {note}");
            assert!(!note.contains("does not run") && !note.contains("not recommended"), "{id}: {note}");
        }
        // And the listing uses it: on an 8 GB Mac the extra large model's row says it is not recommended.
        let dir = dir_with(&[large, small]);
        let rows = Models::new(dir.clone()).language_models(small, false);
        assert!(rows[1].note.as_deref().unwrap_or_default().contains("not recommended on this Mac") || rows[1].status == Status::Unsupported);
        // When the person chose it on that Mac, its row says so too, and the small model is the one marked as best.
        let rows = Models::new(dir.clone()).language_models(large, false);
        let chosen = rows[0].note.as_deref().unwrap_or_default();
        assert!(rows[0].status == Status::Unsupported || (chosen.contains("not recommended on this Mac") && !chosen.contains("Best for this Mac")), "{chosen}");
        assert_eq!(rows.iter().map(|m| (m.id.as_str(), m.recommended)).collect::<Vec<_>>(), vec![(large, None), (small, Some(true))]);
        std::fs::remove_dir_all(&dir).ok();
        for text in [&other_model_note(large, "4 billion", false), &other_model_note(small, "1.7 billion", true)] {
            assert!(!text.contains('\u{2014}'));
        }
    }

    #[test]
    fn list_matches_the_bridge_shape() {
        let models = Models::new(std::env::temp_dir().join("flowship-no-models"));
        let english = vec!["en-US".to_string()];
        let list = models.list(Some(3), Some("available"), &english);
        let parakeet = list.iter().find(|m| m.id == settings::PARAKEET_V2).unwrap();
        let v = serde_json::to_value(parakeet).unwrap();
        assert_eq!(v["source"], "download");
        assert_eq!(v["sizeBytes"], 475_491_840u64 + 1_241_056);
        assert_eq!(v["license"], "CC-BY-4.0");
        assert_eq!(v["recommended"], true);
        assert!(v["note"].as_str().unwrap().contains("NVIDIA"), "the CC-BY-4.0 credit is shown");
        if cfg!(feature = "open-asr") {
            assert_eq!(v["status"], "available");
        }
        // Exactly one speech model is recommended, and it follows the system language.
        let recommended = |langs: &[&str]| {
            let langs: Vec<String> = langs.iter().map(|l| l.to_string()).collect();
            let list = models.list(Some(3), Some("available"), &langs);
            let picks: Vec<String> = list.iter().filter(|m| m.kind == "speech" && m.recommended == Some(true)).map(|m| m.id.clone()).collect();
            assert_eq!(picks.len(), 1, "{langs:?}");
            picks[0].clone()
        };
        assert_eq!(recommended(&["en-US"]), settings::PARAKEET_V2);
        assert_eq!(recommended(&["de-DE"]), settings::PARAKEET_V3);
        assert_eq!(recommended(&["ja-JP"]), settings::WHISPER_TURBO);
        let whisper = list.iter().find(|m| m.id == settings::WHISPER_TURBO).unwrap();
        assert_eq!((whisper.license.as_str(), whisper.size_bytes), ("MIT", 536_069_696 + 1_241_056));
        // Only the open models are offered for speech: no built-in recognizer, nothing "light".
        assert!(list.iter().all(|m| m.id != settings::APPLE_SPEECH));
        assert!(list.iter().filter(|m| m.kind == "speech").all(|m| m.source == Source::Download && !m.note.as_deref().unwrap_or("").contains("light")));
        if cfg!(target_os = "macos") {
            assert_eq!(list.len(), 5);
        }
        let voice = list.iter().find(|m| m.id == crate::voice::VOICE_MODEL_ID).unwrap();
        let v = serde_json::to_value(voice).unwrap();
        assert_eq!(v["kind"], "voice");
        assert_eq!(v["license"], "Apache-2.0");
        assert_eq!(v["status"], if crate::voice::PHONON_RUNTIME { "available" } else { "unsupported" });
    }

    /* ------------------------------------------- the transport policy (https only) */

    use crate::updater::test_server::{Reply, Server};

    fn block_on<F: std::future::Future>(f: F) -> F::Output {
        tauri::async_runtime::block_on(f)
    }

    /// A pinned file of these bytes at `path`, as the list pins its files: by size and SHA-256.
    fn pinned(path: &'static str, body: &[u8]) -> &'static ModelFile {
        let sha256: &'static str = Box::leak(hex::encode(Sha256::digest(body)).into_boxed_str());
        Box::leak(Box::new(ModelFile { path, url: "", size_bytes: body.len() as u64, sha256 }))
    }

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("flowship-models-{tag}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn port(server: &Server) -> u16 {
        server.base.rsplit(':').next().and_then(|p| p.parse().ok()).unwrap()
    }

    /// A client built the way `builder` builds it, with `name` (a host that is not this computer) pointed at the local
    /// stand-in: a request to `name` reaches the stand-in only if the policy lets it through.
    fn reaching(name: &str, builder: reqwest::ClientBuilder) -> reqwest::Client {
        builder.no_proxy().resolve(name, std::net::SocketAddr::from(([127, 0, 0, 1], 0))).build().unwrap()
    }

    /// Waits up to five seconds for `done`.
    fn wait_until(mut done: impl FnMut() -> bool) -> bool {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(5) {
            if done() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        done()
    }

    #[test]
    fn download_policy_refuses_a_plain_http_address_and_a_redirect_to_one() {
        let body = b"the pinned model file\n".repeat(64);
        let served = body.clone();
        let host = Server::start(move |r, _| Reply::file(&served, r));
        let name = "models.example.test";
        let plain = format!("http://{name}:{}/model.bin", port(&host));
        let file = pinned("model.bin", &body);
        let client = reaching(name, secure_client("FlowShip/test".into(), Addresses::ThisComputerToo));
        let dir = scratch("policy");

        // An http address that is not this computer: refused before anything is sent.
        let direct = block_on(fetch_file(&client, Addresses::ThisComputerToo, &plain, &dir, file, &|| false, &mut |_| {}));
        assert!(direct.is_err(), "{direct:?}");
        assert_eq!(host.requests().len(), 0, "nothing was sent to a plain http address");

        // A redirect from the stand-in to that address: not followed, and nothing is written.
        let to_plain = plain.clone();
        let hop = Server::start(move |_, _| Reply::Full { status: 302, headers: vec![("Location".into(), to_plain.clone())], body: Vec::new() });
        let redirected = block_on(fetch_file(&client, Addresses::ThisComputerToo, &hop.url("/model.bin"), &dir, file, &|| false, &mut |_| {}));
        assert!(redirected.is_err(), "{redirected:?}");
        assert_eq!(host.requests().len(), 0, "the redirect to plain http was not followed");
        assert!(!dir.join("model.bin").exists() && !dir.join("model.bin.part").exists());

        // Endless redirects, even on this computer: refused after a few.
        let looping = Server::start(|r, _| {
            let n: u32 = r.path.trim_start_matches("/hop").parse().unwrap_or(0);
            Reply::Full { status: 302, headers: vec![("Location".into(), format!("/hop{}", n + 1))], body: Vec::new() }
        });
        let endless = block_on(fetch_file(&client, Addresses::ThisComputerToo, &looping.url("/hop0"), &dir, file, &|| false, &mut |_| {}));
        assert!(endless.is_err(), "{endless:?}");
        assert!(looping.requests().len() <= 9, "at most eight redirects are followed: {}", looping.requests().len());

        // Under the tests' rule a redirect to this computer is followed (the stand-in for the model host), and the file
        // arrives whole. The app's rule refuses it (`download_policy_in_the_app_refuses_this_computer_too`).
        let local = host.url("/model.bin");
        let hop_local = Server::start(move |_, _| Reply::Full { status: 302, headers: vec![("Location".into(), local.clone())], body: Vec::new() });
        block_on(fetch_file(&client, Addresses::ThisComputerToo, &hop_local.url("/model.bin"), &dir, file, &|| false, &mut |_| {})).unwrap();
        assert_eq!(std::fs::read(dir.join("model.bin")).unwrap(), body);

        // Without the policy the same redirect to plain http is followed: the checks above can fail.
        std::fs::remove_file(dir.join("model.bin")).unwrap();
        let open = reaching(name, reqwest::Client::builder());
        block_on(fetch_file(&open, Addresses::ThisComputerToo, &hop.url("/model.bin"), &dir, file, &|| false, &mut |_| {})).unwrap();
        assert_eq!(host.hits("/model.bin"), 2, "followed to the plain address");

        // FlowShip's own updates are built by the same function.
        let updater = include_str!("updater/engine.rs");
        assert!(updater.contains("crate::models::secure_client("), "the updater's client uses the one policy");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn download_policy_in_the_app_refuses_this_computer_too() {
        // A service on this computer that a redirect could reach.
        let body = b"a service on this computer\n".repeat(64);
        let served = body.clone();
        let local = Server::start(move |r, _| Reply::file(&served, r));
        let file = pinned("local.bin", &body);
        let dir = scratch("app-policy");
        let app = client("test").unwrap();
        // As the first address: refused before anything is sent.
        let direct = block_on(fetch_file(&app, Addresses::Https, &local.url("/local.bin"), &dir, file, &|| false, &mut |_| {}));
        assert!(direct.is_err(), "{direct:?}");
        assert_eq!(local.requests().len(), 0, "nothing was sent to this computer");
        // As a redirect from a host: handed back unfollowed, for 127.0.0.1, localhost and ::1 alike.
        for target in [local.url("/local.bin"), local.url("/local.bin").replace("127.0.0.1", "localhost"), format!("http://[::1]:{}/local.bin", port(&local))] {
            let to = target.clone();
            let hop = Server::start(move |_, _| Reply::Full { status: 302, headers: vec![("Location".into(), to.clone())], body: Vec::new() });
            let answer = block_on(async { app.get(hop.url("/model.bin")).send().await }).expect("the host answered");
            assert_eq!(answer.status(), 302, "{target}: the redirect is handed back, not followed");
        }
        assert_eq!(local.requests().len(), 0, "nothing reached the service on this computer");
        std::fs::remove_dir_all(&dir).ok();
    }

    /* ------------------------------------------------- a model file stays trusted */

    // The change time and the inode are Unix ideas; on Windows the record stays unsigned for now (see `RECORD`).
    #[cfg(unix)]
    /// The record as a program running as the person could rewrite it: the entry of `path` set to the file's stamp now,
    /// whatever the record's shape, and everything else (a signature included) left as it was.
    fn forge_record(dir: &Path, path: &str) {
        use std::os::unix::fs::MetadataExt;
        let record = dir.join(".verified.json");
        let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(&record).unwrap()).unwrap();
        let meta = std::fs::metadata(dir.join(path)).unwrap();
        let modified = meta.modified().unwrap().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos() as u64;
        let entry = if v.get(path).is_some() { &mut v[path] } else { &mut v["files"][path] };
        entry["size"] = serde_json::json!(meta.len());
        entry["modified"] = serde_json::json!(modified);
        if entry.get("changed").is_some() {
            entry["changed"] = serde_json::json!(meta.ctime() as u64 * 1_000_000_000 + meta.ctime_nsec() as u64);
        }
        if entry.get("inode").is_some() {
            entry["inode"] = serde_json::json!(meta.ino());
        }
        std::fs::write(&record, serde_json::to_vec(&v).unwrap()).unwrap();
    }

    /// Installs `body` as `file` in `dir` from a stand-in, the way the pass does.
    #[cfg(unix)]
    fn install(dir: &Path, file: &'static ModelFile, body: &[u8]) {
        let served = body.to_vec();
        let host = Server::start(move |r, _| Reply::file(&served, r));
        block_on(fetch_file(&reqwest::Client::new(), Addresses::ThisComputerToo, &host.url(&format!("/{}", file.path)), dir, file, &|| false, &mut |_| {})).unwrap();
        assert!(file_ready(dir, file));
    }

    #[cfg(unix)]
    #[test]
    fn trust_a_swapped_file_with_its_times_set_back_is_caught() {
        let body = b"verified weights\n".repeat(300);
        let dir = scratch("swapped");
        let file = pinned("swapped/model.bin", &body);
        let path = dir.join(file.path);
        // Written over in place: other bytes, the same size, the modification time set back to what it was.
        install(&dir, file, &body);
        let modified = std::fs::metadata(&path).unwrap().modified().unwrap();
        std::fs::write(&path, vec![b'x'; body.len()]).unwrap();
        std::fs::File::options().write(true).open(&path).unwrap().set_modified(modified).unwrap();
        assert_eq!(std::fs::metadata(&path).unwrap().modified().unwrap(), modified);
        assert!(!file_ready(&dir, file), "caught although its size and modification time are the recorded ones");
        assert!(wait_until(|| changed_copy(&path).exists()), "and moved aside after its hash failed");
        // Swapped for another file (a new one renamed over it), the same size, the times set back.
        install(&dir, file, &body);
        let modified = std::fs::metadata(&path).unwrap().modified().unwrap();
        let other = dir.join("swapped/other.tmp");
        std::fs::write(&other, vec![b'y'; body.len()]).unwrap();
        std::fs::File::options().write(true).open(&other).unwrap().set_modified(modified).unwrap();
        std::fs::rename(&other, &path).unwrap();
        assert!(!file_ready(&dir, file), "caught: another file under the same name");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[cfg(unix)]
    #[test]
    fn trust_a_rewritten_record_is_refused() {
        let body = b"verified weights\n".repeat(300);
        let dir = scratch("forged");
        let file = pinned("forged/model.bin", &body);
        let path = dir.join(file.path);
        install(&dir, file, &body);
        // Another program writes other bytes and rewrites the record to match them, without FlowShip's key.
        std::fs::write(&path, vec![b'x'; body.len()]).unwrap();
        forge_record(&dir, file.path);
        assert!(!file_ready(&dir, file), "a record FlowShip did not sign is no record");
        assert!(wait_until(|| changed_copy(&path).exists()), "the file is hashed, fails, and is moved aside");
        // A record edited for a file that did not change: at the next launch the file is hashed again once, passes, and
        // the record is signed again.
        install(&dir, file, &body);
        let record = dir.join(".verified.json");
        let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(&record).unwrap()).unwrap();
        v["signature"] = serde_json::json!("00".repeat(32));
        std::fs::write(&record, serde_json::to_vec(&v).unwrap()).unwrap();
        forget_this_launch(&dir);
        let before = hashes_of(&path);
        assert!(!file_ready(&dir, file), "no record now: checked again before it counts");
        assert!(wait_until(|| file_ready(&dir, file)));
        assert_eq!(hashes_of(&path), before + 1);
        // The file is trusted for this launch just before its record is written, so wait for the record itself.
        let signed_again = || {
            let now: Option<serde_json::Value> = std::fs::read(&record).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok());
            now.is_some_and(|now| now["signature"].is_string() && now["signature"] != v["signature"])
        };
        assert!(wait_until(signed_again), "the record is signed again");
        forget_this_launch(&dir);
        assert!(file_ready(&dir, file), "signed again");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn trust_the_record_counts_only_with_its_signature() {
        let stamp = Stamp { size: 10, modified: 20, changed: 30, inode: 40 };
        let files = Files::from([("model.bin".to_string(), stamp)]);
        let key = b"a key of thirty-two bytes, kept in the vault".to_vec();
        let signed = serde_json::to_vec(&Record { version: RECORD_VERSION, files: files.clone(), signature: Some(signature_of(&files, &key)) }).unwrap();
        assert_eq!(vouched(&signed, Some(&key), true), files, "signed with this key: vouched for");
        assert!(vouched(&signed, Some(b"another key"), true).is_empty(), "another key: no record");
        assert!(vouched(&signed, None, true).is_empty(), "no key this launch: no record (hashed again, nothing asked of the keychain)");
        let unsigned = serde_json::to_vec(&Record { version: RECORD_VERSION, files: files.clone(), signature: None }).unwrap();
        assert!(vouched(&unsigned, Some(&key), true).is_empty(), "unsigned: no record");
        assert_eq!(vouched(&unsigned, None, false), files, "a build that does not sign yet (Windows) takes it as written");
        let first_round = serde_json::to_vec(&serde_json::json!({ "model.bin": { "size": 10, "modified": 20 } })).unwrap();
        assert!(vouched(&first_round, Some(&key), true).is_empty(), "the first round's unsigned record is no record");
        // HMAC-SHA256, RFC 4231: case 1 (a 20-byte key), case 2 (4 bytes), and cases 6 and 7, whose 131-byte key is longer
        // than SHA-256's 64-byte block, so it is hashed first (the long-key branch; the app's keys are 32 bytes).
        let rfc4231: [(Vec<u8>, &[u8], &str); 4] = [
            (vec![0x0b; 20], b"Hi There", "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7"),
            (b"Jefe".to_vec(), b"what do ya want for nothing?", "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"),
            (vec![0xaa; 131], b"Test Using Larger Than Block-Size Key - Hash Key First", "60e431591ee0b67f0d8a26aacbf5b77f8e0bc6213728c5140546040f0ee37f54"),
            (
                vec![0xaa; 131],
                b"This is a test using a larger than block-size key and a larger than block-size data. The key needs to be hashed before being used by the HMAC algorithm.",
                "9b09ffa71b942fcb27635fbcd5b0e944bfdc63644f0713938a7f51535c3a35e2",
            ),
        ];
        for (case, (key, message, want)) in [1, 2, 6, 7].into_iter().zip(rfc4231) {
            assert_eq!(hex::encode(hmac_sha256(&key, message)), want, "RFC 4231 case {case}");
        }
    }

    /// `count` model files of distinct bytes in `dir/<tag>/`, on the disk with no record, as after an update.
    fn unrecorded(dir: &Path, tag: &str, count: u8, size: u32) -> Vec<&'static ModelFile> {
        std::fs::create_dir_all(dir.join(tag)).unwrap();
        (0..count)
            .map(|i| {
                let body: Vec<u8> = (0..size).map(|b| (b % 253) as u8 ^ i).collect();
                let path: &'static str = Box::leak(format!("{tag}/{i}.bin").into_boxed_str());
                std::fs::write(dir.join(path), &body).unwrap();
                pinned(path, &body)
            })
            .collect()
    }

    /// The Models list opens: it asks for every model, in its order, and waits until all are checked.
    fn open_the_list(dir: &Path, files: &[&'static ModelFile]) {
        for file in files {
            assert!(!file_ready(dir, file), "not used before its check");
        }
        let start = Instant::now();
        while !files.iter().all(|f| file_ready(dir, f)) && start.elapsed() < Duration::from_secs(60) {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(files.iter().all(|f| file_ready(dir, f)), "every check passed");
    }

    /// Lets the queue's worker pick again when dropped, so a failing test never holds the other tests' checks.
    struct Release;

    impl Drop for Release {
        fn drop(&mut self) {
            HOLD_QUEUE.store(false, Ordering::SeqCst);
        }
    }

    #[test]
    fn trust_checks_run_one_at_a_time_the_speech_model_first() {
        // A Mac that just updated: eight model files on the disk with no record. The speech model in use is the sixth.
        let dir = scratch("queue");
        let files = unrecorded(&dir, "queue", 8, 12_000_000);
        check_first(&[files[5].path]);
        // The list asks for all of them before the worker picks one: the speech model is the first file hashed.
        HOLD_QUEUE.store(true, Ordering::SeqCst);
        let release = Release;
        for file in &files {
            assert!(!file_ready(&dir, file));
        }
        drop(release);
        open_the_list(&dir, &files);
        assert_eq!(MOST_HASHING_AT_ONCE.load(Ordering::SeqCst), 1, "never two hashes at once");
        let order: Vec<PathBuf> = lock(&HASHED).iter().filter(|p| p.starts_with(&dir)).cloned().collect();
        assert_eq!(order.len(), files.len(), "each file hashed once");
        assert_eq!(order[0], dir.join(files[5].path), "the speech model in use is checked first: {order:?}");

        // Without that hold, the worker starts on the first file the moment it is queued, before the list has asked for
        // the speech model: that file, and only a file whose hash started before the speech model was queued, can come
        // before it. Nothing else may.
        let files = unrecorded(&dir, "race", 8, 4_000_000);
        check_first(&[files[5].path]);
        open_the_list(&dir, &files);
        let events: Vec<(bool, PathBuf)> = lock(&EVENTS).iter().filter(|(_, p)| p.starts_with(dir.join("race"))).cloned().collect();
        let speech = dir.join(files[5].path);
        let queued = events.iter().position(|e| *e == (false, speech.clone())).expect("queued");
        let started = events.iter().position(|e| *e == (true, speech.clone())).expect("hashed");
        for (i, (_, path)) in events.iter().enumerate().filter(|(i, (start, _))| *start && *i < started) {
            assert!(i < queued, "{} started before the speech model although the speech model was waiting: {events:?}", path.display());
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn trust_a_launch_with_the_vault_closed_makes_no_vault_read_for_the_record() {
        // A Mac with no saved API keys: nothing opens its vault at launch. Its item (here the in-memory stand-in) holds the
        // record key from a launch when it was open.
        let mut content = crate::vault::Content::default();
        content.secrets.insert(crate::vault::MODEL_RECORD_KEY.into(), "ab".repeat(32));
        let store = crate::vault::Memory::holding(content);
        let vault = std::sync::Arc::new(crate::vault::Vault::new(store.clone(), &[]));
        // The models in use are on the disk and not vouched for (the record cannot be checked without the key).
        let dir = scratch("vault-closed");
        std::fs::create_dir_all(dir.join("closed")).unwrap();
        let files: Vec<&'static ModelFile> = ["closed/speech.gguf", "closed/language.gguf", "closed/later.gguf"]
            .iter()
            .map(|path| {
                let body = format!("{path}\n").repeat(5_000).into_bytes();
                std::fs::write(dir.join(path), &body).unwrap();
                pinned(path, &body)
            })
            .collect();
        let v = vault.clone();
        with_record_key_from(
            move |make| crate::vault::model_record_key_in(&v, make),
            || {
                // The launch's checks: each file hashed once, in order, and trusted in memory for the launch.
                check_files_now(&dir, &files[..2]);
                for file in &files[..2] {
                    assert!(file_ready(&dir, file), "{}", file.path);
                    assert_eq!(hashes_of(&dir.join(file.path)), 1, "{}: hashed once", file.path);
                }
                assert_eq!(store.reads(), 0, "no vault read for the record: no prompt, no second read in the launch");
                // Later in the launch the vault opens for its own reasons (a saved key is used): the one read of the launch.
                vault.open_now().unwrap();
                assert_eq!(store.reads(), 1);
                for file in &files[..2] {
                    assert!(file_ready(&dir, file));
                    assert_eq!(hashes_of(&dir.join(file.path)), 1, "{}: nothing more is hashed", file.path);
                }
                // The next record written now is signed and holds what this launch verified, so the next launch with the vault
                // open trusts all of it without a hash.
                check_files_now(&dir, &files[2..]);
                forget_this_launch(&dir);
                for file in &files {
                    assert!(file_ready(&dir, file), "{}: vouched for by the signed record", file.path);
                    assert_eq!(hashes_of(&dir.join(file.path)), 1, "{}", file.path);
                }
                assert_eq!(store.reads(), 1, "still the one read");
            },
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A keychain that shows a prompt: reading it waits until the person answers, the way macOS holds a read behind a
    /// keychain prompt or a locked keychain's password.
    #[derive(Clone)]
    struct Prompting {
        inner: crate::vault::Memory,
        asked: std::sync::Arc<AtomicBool>,
        answered: std::sync::Arc<(Mutex<bool>, std::sync::Condvar)>,
    }

    impl Prompting {
        fn new(inner: crate::vault::Memory) -> Prompting {
            Prompting { inner, asked: Default::default(), answered: Default::default() }
        }
        fn answer(&self) {
            *self.answered.0.lock().unwrap() = true;
            self.answered.1.notify_all();
        }
        fn is_answered(&self) -> bool {
            *self.answered.0.lock().unwrap()
        }
    }

    impl crate::vault::Store for Prompting {
        fn read_all(&self) -> Result<Option<crate::vault::Content>, String> {
            self.asked.store(true, Ordering::SeqCst);
            let mut answered = self.answered.0.lock().unwrap();
            while !*answered {
                answered = self.answered.1.wait(answered).unwrap();
            }
            drop(answered);
            self.inner.read_all()
        }
        fn write(&self, name: &str, content: &crate::vault::Content) -> Result<(), String> {
            self.inner.write(name, content)
        }
        fn legacy_read(&self, id: &str) -> Result<Option<String>, String> {
            self.inner.legacy_read(id)
        }
        fn legacy_remove(&self, id: &str) -> Result<(), String> {
            self.inner.legacy_remove(id)
        }
    }

    /// Answers the prompt when dropped, so a failing test never leaves a thread waiting.
    struct AnswerWhenDone(Prompting);

    impl Drop for AnswerWhenDone {
        fn drop(&mut self) {
            self.0.answer();
        }
    }

    #[test]
    fn trust_a_keychain_prompt_never_holds_up_a_ready_check() {
        let mut content = crate::vault::Content::default();
        content.secrets.insert(crate::vault::MODEL_RECORD_KEY.into(), "cd".repeat(32));
        let dir = scratch("prompt");
        std::fs::create_dir_all(dir.join("prompt")).unwrap();
        let body = b"speech model weights\n".repeat(4_000);
        let file = pinned("prompt/speech.gguf", &body);
        std::fs::write(dir.join(file.path), &body).unwrap();
        // An earlier launch: the vault was open, the speech model was checked and the record signed with the vault's key.
        let earlier = std::sync::Arc::new(crate::vault::Vault::new(crate::vault::Memory::holding(content.clone()), &[]));
        earlier.open_now().unwrap();
        let e = earlier.clone();
        with_record_key_from(move |make| crate::vault::model_record_key_in(&e, make), || assert!(verify_now(&dir, file)));
        // This launch: nothing hashed yet. The person has saved keys, so the vault is being opened, and macOS shows a
        // keychain prompt that is not answered: the vault's lock is held for as long as it shows.
        forget_this_launch(&dir);
        let keychain = Prompting::new(crate::vault::Memory::holding(content));
        let answer_at_the_end = AnswerWhenDone(keychain.clone());
        let vault = std::sync::Arc::new(crate::vault::Vault::new(keychain.clone(), &[]));
        let opening = {
            let v = vault.clone();
            std::thread::spawn(move || v.open_now())
        };
        assert!(wait_until(|| keychain.asked.load(Ordering::SeqCst)), "the prompt shows");
        // The person presses the talk key before answering: dictation asks whether the speech model is ready. A hang
        // fails here after three seconds instead of freezing the run.
        let (sent, answer) = std::sync::mpsc::channel();
        {
            let (v, d) = (vault.clone(), dir.clone());
            std::thread::spawn(move || {
                let ready = with_record_key_from(move |make| crate::vault::model_record_key_in(&v, make), || file_ready(&d, file));
                let _ = sent.send(ready);
            });
        }
        let ready = answer.recv_timeout(Duration::from_secs(3)).expect("the ready check waited for the keychain prompt");
        assert!(!ready, "without the key the record does not vouch: the model counts as missing (being checked), at once");
        // Its check runs in the background, and the model is ready while the prompt still shows.
        assert!(wait_until(|| file_ready(&dir, file)), "hashed in the background and ready");
        assert!(!keychain.is_answered(), "all of it while the prompt still showed");
        drop(answer_at_the_end);
        opening.join().unwrap().unwrap();
        assert_eq!(keychain.inner.reads(), 1, "the one read of the launch, the vault's own");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn trust_a_warm_up_waits_for_the_check_and_then_runs() {
        // After an update the language model has no record yet: at launch it is still being checked.
        let body = b"language model weights\n".repeat(300);
        let dir = scratch("warm");
        let file = pinned("warm/language.gguf", &body);
        std::fs::create_dir_all(dir.join("warm")).unwrap();
        std::fs::write(dir.join(file.path), &body).unwrap();
        assert!(!file_ready(&dir, file), "being checked");
        let warmed = AtomicBool::new(false);
        when_checked(&dir, &[file], || warmed.store(true, Ordering::SeqCst));
        assert!(warmed.load(Ordering::SeqCst), "warmed once its check passed, not skipped for good");
        assert!(file_ready(&dir, file));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn trust_an_unchanged_file_is_not_hashed_again() {
        let body = b"verified weights\n".repeat(200);
        let served = body.clone();
        let host = Server::start(move |r, _| Reply::file(&served, r));
        let dir = scratch("trust");
        let file = pinned("trusted/model.bin", &body);
        block_on(fetch_file(&reqwest::Client::new(), Addresses::ThisComputerToo, &host.url("/trusted/model.bin"), &dir, file, &|| false, &mut |_| {})).unwrap();
        // The download checked the hash as the bytes arrived and recorded the file: using it again costs no second hash.
        for _ in 0..5 {
            assert!(file_ready(&dir, file));
        }
        assert_eq!(hashes_of(&dir.join(file.path)), 0, "an unchanged file is never hashed again");
        // And after a new launch: the signed record vouches for it (the key comes from the vault's test stand-in).
        forget_this_launch(&dir);
        assert!(file_ready(&dir, file));
        assert_eq!(hashes_of(&dir.join(file.path)), 0, "still not hashed again");

        // A file at its final name that no download of this version recorded (an older FlowShip put it there): it is
        // hashed once, in the background, before it counts, and counts as missing until then.
        let older = pinned("trusted/older.bin", &body);
        std::fs::write(dir.join(older.path), &body).unwrap();
        assert!(!file_ready(&dir, older), "not used before its hash was checked; the answer does not wait for the hash");
        assert!(wait_until(|| file_ready(&dir, older)), "the check in the background passed");
        for _ in 0..3 {
            assert!(file_ready(&dir, older));
        }
        assert_eq!(hashes_of(&dir.join(older.path)), 1, "hashed once, then trusted while unchanged");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn trust_a_file_changed_after_install_is_not_used_and_is_offered_again() {
        let body = b"verified weights\n".repeat(200);
        let served = body.clone();
        let host = Server::start(move |r, _| Reply::file(&served, r));
        let dir = scratch("changed");
        let file = pinned("changed/model.bin", &body);
        let url = host.url("/changed/model.bin");
        block_on(fetch_file(&reqwest::Client::new(), Addresses::ThisComputerToo, &url, &dir, file, &|| false, &mut |_| {})).unwrap();
        assert!(file_ready(&dir, file));

        // Another program writes over it: the same size, other bytes, a later modification time.
        let path = dir.join(file.path);
        std::fs::write(&path, vec![b'x'; body.len()]).unwrap();
        std::fs::File::options().write(true).open(&path).unwrap().set_modified(std::time::SystemTime::now() + Duration::from_secs(5)).unwrap();
        assert!(!file_ready(&dir, file), "a changed file is not used");
        assert!(wait_until(|| changed_copy(&path).exists()), "the file that failed its hash is moved aside");
        assert!(!path.exists() && !file_ready(&dir, file));

        // Fetched again, it is the right file and the copy that was moved aside goes.
        block_on(fetch_file(&reqwest::Client::new(), Addresses::ThisComputerToo, &url, &dir, file, &|| false, &mut |_| {})).unwrap();
        assert!(file_ready(&dir, file));
        assert_eq!(std::fs::read(&path).unwrap(), body);
        assert!(!changed_copy(&path).exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn file_hashing_uses_the_chips_sha256_and_gives_the_same_digests() {
        // L50: model files are hashed with sha2 0.11 (the chip's SHA instructions), the rest of the app keeps sha2 0.10.
        fn the_fast_hasher(_: &sha2::Sha256) {}
        // Known SHA-256 values: the empty input, "abc" (FIPS 180-2) and a million 'a' (FIPS 180-2), plus a file larger
        // than the 1 MB read buffer with an uneven end.
        let uneven: Vec<u8> = (0..3_333_333u32).map(|i| (i % 251) as u8).collect();
        let cases: [(&[u8], Option<&str>); 4] = [
            (b"", Some("e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855")),
            (b"abc", Some("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")),
            (&[b'a'; 1_000_000], Some("cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0")),
            (&uneven, None),
        ];
        let dir = scratch("sha256");
        for (i, (input, known)) in cases.iter().enumerate() {
            let path = dir.join(format!("{i}.bin"));
            std::fs::write(&path, input).unwrap();
            let (hasher, len) = hash_file(&path).unwrap();
            the_fast_hasher(&hasher);
            let new = hex::encode(hasher.finalize());
            // The old code, while both versions are in the tree.
            let old = hex::encode(<sha2::Sha256 as sha2::Digest>::digest(input));
            assert_eq!((len, new.as_str()), (input.len() as u64, old.as_str()), "case {i}: the same digest as sha2 0.10");
            if let Some(known) = known {
                assert_eq!(new, *known, "case {i}: the known SHA-256");
            }
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn hashes_files() {
        let path = std::env::temp_dir().join(format!("flowship-hash-{}", uuid::Uuid::new_v4()));
        std::fs::write(&path, b"abc").unwrap();
        let (h, n) = hash_file(&path).unwrap();
        assert_eq!(n, 3);
        assert_eq!(hex::encode(h.finalize()), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        std::fs::remove_file(&path).ok();
    }
}
