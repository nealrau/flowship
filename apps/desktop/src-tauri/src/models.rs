//! Speech and language models: the built-in Apple models (macOS) and the open
//! Parakeet model for transcribe-cpp, downloaded on request into `models/`.
//!
//! Downloads stream into `<file>.part`, hash as they go, resume after an
//! interruption, and are renamed into place only when the SHA-256 matches the
//! value pinned below. Progress goes out as "model-progress" events.

use crate::settings;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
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
    /// "speech" | "language"
    pub kind: &'static str,
    pub name: String,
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

/// A model FlowShip can download.
pub struct Download {
    pub id: &'static str,
    pub file_name: &'static str,
    pub url: &'static str,
    pub size_bytes: u64,
    pub sha256: &'static str,
}

/// Parakeet TDT 0.6B v3 in GGUF for transcribe.cpp, Q4_K_M (CC-BY-4.0, NVIDIA).
/// Pinned to a repository revision so the size and hash cannot drift.
/// Source: https://huggingface.co/handy-computer/parakeet-tdt-0.6b-v3-gguf
pub const DOWNLOADS: &[Download] = &[Download {
    id: settings::PARAKEET,
    file_name: "parakeet-tdt-0.6b-v3-Q4_K_M.gguf",
    url: "https://huggingface.co/handy-computer/parakeet-tdt-0.6b-v3-gguf/resolve/d8d8c32cb2017c57e5307767343e97870f8a7f53/parakeet-tdt-0.6b-v3-Q4_K_M.gguf",
    size_bytes: 485_425_504,
    sha256: "b68557be1e3c40207fd7c4bd9d63f1d3316b963f15325bfb0cc16a8bb0ffd181",
}];

pub fn download_spec(id: &str) -> Option<&'static Download> {
    DOWNLOADS.iter().find(|d| d.id == id)
}

/// The model file when it is fully downloaded (size checked; the hash was checked on download).
pub fn ready_path(models_dir: &Path, id: &str) -> Option<PathBuf> {
    let spec = download_spec(id)?;
    let path = models_dir.join(spec.file_name);
    let len = std::fs::metadata(&path).ok()?.len();
    (len == spec.size_bytes).then_some(path)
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
    pub fn list(&self, speech_locales: Option<usize>, apple_intelligence: Option<&str>) -> Vec<ModelInfo> {
        let mut out = Vec::new();
        let macos = cfg!(target_os = "macos");
        if macos {
            let status = match speech_locales {
                Some(0) => Status::Available,
                _ => Status::Ready,
            };
            out.push(ModelInfo {
                id: settings::APPLE_SPEECH.into(),
                kind: "speech",
                name: "Apple on-device speech".into(),
                source: Source::BuiltIntoMacos,
                size_bytes: 0,
                languages: "40+ locales, installed per language by macOS".into(),
                license: "Part of macOS".into(),
                status,
                progress: None,
                recommended: Some(true),
                note: Some(match status {
                    Status::Available => "Built into macOS. Choose a language to install its speech files.".into(),
                    _ => "Already on your Mac. Nothing to download.".into(),
                }),
            });
        }
        for spec in DOWNLOADS {
            let running = lock(&self.running).get(spec.id).map(|r| r.progress);
            let status = if !cfg!(feature = "open-asr") {
                Status::Unsupported
            } else if running.is_some() {
                Status::Downloading
            } else if ready_path(&self.dir, spec.id).is_some() {
                Status::Ready
            } else {
                Status::Available
            };
            out.push(ModelInfo {
                id: spec.id.into(),
                kind: "speech",
                name: "Parakeet TDT 0.6B v3".into(),
                source: Source::Download,
                size_bytes: spec.size_bytes,
                languages: "25 European languages".into(),
                license: "CC-BY-4.0".into(),
                status,
                progress: running,
                recommended: (!macos).then_some(true),
                note: Some(if status == Status::Unsupported {
                    "This build of FlowShip does not include open speech models.".into()
                } else {
                    "Open model. Use it if Apple speech is unavailable or you prefer open weights.".into()
                }),
            });
        }
        if macos {
            let status = match apple_intelligence {
                Some("available") => Status::Ready,
                Some("unsupported") => Status::Unsupported,
                _ => Status::Available,
            };
            out.push(ModelInfo {
                id: settings::APPLE_FOUNDATION.into(),
                kind: "language",
                name: "Apple on-device language model".into(),
                source: Source::BuiltIntoMacos,
                size_bytes: 0,
                languages: "Apple Intelligence languages".into(),
                license: "Part of macOS".into(),
                status,
                progress: None,
                recommended: Some(true),
                note: Some(match status {
                    Status::Ready => "Used for polish, voice edits, and Agent. Requires Apple Intelligence.".into(),
                    Status::Unsupported => "This Mac does not support Apple Intelligence.".into(),
                    _ => "Turn on Apple Intelligence in System Settings to use it.".into(),
                }),
            });
        }
        out
    }

    /// Starts a download in the background. Progress arrives as events.
    pub fn download(self: &Arc<Self>, app: &AppHandle, id: &str) -> Result<(), String> {
        let Some(spec) = download_spec(id) else {
            return Err("That model is built in. There is nothing to download.".into());
        };
        if !cfg!(feature = "open-asr") {
            return Err("This build of FlowShip does not include open speech models.".into());
        }
        if ready_path(&self.dir, id).is_some() {
            emit(app, id, 1.0, Status::Ready);
            return Ok(());
        }
        let cancel = Arc::new(AtomicBool::new(false));
        {
            let mut running = lock(&self.running);
            if running.contains_key(id) {
                return Ok(());
            }
            running.insert(id.to_string(), Running { cancel: cancel.clone(), progress: 0.0 });
        }
        emit(app, id, 0.0, Status::Downloading);
        let models = self.clone();
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            let result = models.run_download(&app, spec, cancel.clone()).await;
            lock(&models.running).remove(spec.id);
            match result {
                Ok(()) => {
                    log::info!("model {} downloaded and verified", spec.id);
                    set_offline(&app, false);
                    emit(&app, spec.id, 1.0, Status::Ready);
                }
                Err(DownloadError::Cancelled) => emit(&app, spec.id, 0.0, Status::Available),
                Err(e) => {
                    log::warn!("model {} download failed: {e}", spec.id);
                    if matches!(e, DownloadError::Network(_)) {
                        set_offline(&app, true);
                    }
                    emit(&app, spec.id, 0.0, Status::Available);
                }
            }
        });
        Ok(())
    }

    pub fn cancel(&self, id: &str) {
        if let Some(r) = lock(&self.running).get(id) {
            r.cancel.store(true, Ordering::SeqCst);
        }
    }

    pub fn remove(&self, id: &str) -> Result<(), String> {
        let Some(spec) = download_spec(id) else {
            return Err("Built-in models are part of the system and cannot be removed.".into());
        };
        self.cancel(id);
        for path in [self.dir.join(spec.file_name), self.dir.join(format!("{}.part", spec.file_name))] {
            match std::fs::remove_file(&path) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(format!("Could not delete the model: {e}")),
            }
        }
        Ok(())
    }

    async fn run_download(&self, app: &AppHandle, spec: &'static Download, cancel: Arc<AtomicBool>) -> Result<(), DownloadError> {
        use futures_util::StreamExt;
        use tokio::io::AsyncWriteExt;

        tokio::fs::create_dir_all(&self.dir).await.map_err(DownloadError::Io)?;
        let final_path = self.dir.join(spec.file_name);
        let part = self.dir.join(format!("{}.part", spec.file_name));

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

        let version = app.package_info().version.to_string();
        let client = reqwest::Client::builder()
            .user_agent(format!("FlowShip/{version}"))
            .connect_timeout(Duration::from_secs(20))
            .build()
            .map_err(|e| DownloadError::Network(e.to_string()))?;
        let mut request = client.get(spec.url);
        if have > 0 {
            request = request.header(reqwest::header::RANGE, format!("bytes={have}-"));
        }
        let response = request.send().await.map_err(|e| DownloadError::Network(e.to_string()))?;
        let response = response.error_for_status().map_err(|e| DownloadError::Network(e.to_string()))?;
        let resumed = have > 0 && response.status() == reqwest::StatusCode::PARTIAL_CONTENT;
        if !resumed {
            hasher = Sha256::new();
            have = 0;
        }
        let mut file = tokio::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .append(resumed)
            .truncate(!resumed)
            .open(&part)
            .await
            .map_err(DownloadError::Io)?;

        let total = spec.size_bytes.max(1) as f64;
        let mut last_emit = Instant::now();
        let mut stream = response.bytes_stream();
        while let Some(chunk) = stream.next().await {
            if cancel.load(Ordering::SeqCst) {
                drop(file);
                let _ = tokio::fs::remove_file(&part).await;
                return Err(DownloadError::Cancelled);
            }
            let chunk = chunk.map_err(|e| DownloadError::Network(e.to_string()))?;
            file.write_all(&chunk).await.map_err(DownloadError::Io)?;
            hasher.update(&chunk);
            have += chunk.len() as u64;
            if have > spec.size_bytes {
                drop(file);
                let _ = tokio::fs::remove_file(&part).await;
                return Err(DownloadError::Mismatch("the file is larger than expected".into()));
            }
            if last_emit.elapsed() >= Duration::from_millis(200) {
                last_emit = Instant::now();
                let progress = (have as f64 / total).min(0.999);
                if let Some(r) = lock(&self.running).get_mut(spec.id) {
                    r.progress = progress;
                }
                emit(app, spec.id, progress, Status::Downloading);
            }
        }
        file.flush().await.map_err(DownloadError::Io)?;
        file.sync_all().await.map_err(DownloadError::Io)?;
        drop(file);

        let digest = hex::encode(hasher.finalize());
        if have != spec.size_bytes || !digest.eq_ignore_ascii_case(spec.sha256) {
            let _ = tokio::fs::remove_file(&part).await;
            return Err(DownloadError::Mismatch(format!("expected {} bytes and the pinned SHA-256, got {have} bytes", spec.size_bytes)));
        }
        tokio::fs::rename(&part, &final_path).await.map_err(DownloadError::Io)?;
        Ok(())
    }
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
enum DownloadError {
    #[error("cancelled")]
    Cancelled,
    #[error("network: {0}")]
    Network(String),
    #[error("file: {0}")]
    Io(std::io::Error),
    #[error("verification failed: {0}")]
    Mismatch(String),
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

    #[test]
    fn pinned_downloads_are_complete() {
        for d in DOWNLOADS {
            assert!(d.url.starts_with("https://huggingface.co/"));
            assert!(d.url.ends_with(d.file_name));
            assert_eq!(d.sha256.len(), 64);
            assert!(d.sha256.chars().all(|c| c.is_ascii_hexdigit()));
            assert!(d.size_bytes > 100_000_000);
        }
    }

    #[test]
    fn readiness_checks_the_size() {
        let dir = std::env::temp_dir().join(format!("flowship-models-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(ready_path(&dir, settings::PARAKEET).is_none());
        std::fs::write(dir.join(DOWNLOADS[0].file_name), b"short").unwrap();
        assert!(ready_path(&dir, settings::PARAKEET).is_none());
        assert!(ready_path(&dir, settings::APPLE_SPEECH).is_none());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn list_matches_the_bridge_shape() {
        let models = Models::new(std::env::temp_dir().join("flowship-no-models"));
        let list = models.list(Some(3), Some("available"));
        let parakeet = list.iter().find(|m| m.id == settings::PARAKEET).unwrap();
        let v = serde_json::to_value(parakeet).unwrap();
        assert_eq!(v["source"], "download");
        assert_eq!(v["sizeBytes"], 485_425_504u64);
        if cfg!(feature = "open-asr") {
            assert_eq!(v["status"], "available");
        }
        if cfg!(target_os = "macos") {
            let apple = list.iter().find(|m| m.id == settings::APPLE_SPEECH).unwrap();
            assert_eq!(serde_json::to_value(apple).unwrap()["source"], "built-into-macos");
            assert_eq!(list.len(), 3);
        }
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
