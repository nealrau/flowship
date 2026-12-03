//! Speech, language, and voice models: the open speech models FlowShip
//! dictates with (Parakeet v2 and v3, Whisper large-v3-turbo, each with the
//! Silero voice-activity gate), the built-in Apple models (macOS), and Flow's
//! voices, downloaded on request into `models/`.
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
    /// "speech" | "language" | "voice"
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

/// One pinned file of a downloadable model.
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

/// Silero VAD v6.2 (MIT, Silero Team) in GGUF for transcribe.cpp: the
/// voice-activity gate that keeps silence from becoming text and trims it from
/// the ends of each recording. Every open speech model downloads it alongside
/// its own file (one copy on disk, shared). 1.2 MB.
/// Source: https://huggingface.co/handy-computer/silero-vad-v6.2-gguf
const SILERO_VAD: ModelFile = ModelFile {
    path: "silero-vad-v6.2-F32.gguf",
    url: "https://huggingface.co/handy-computer/silero-vad-v6.2-gguf/resolve/a9b2d61c20ae4ddf3644edb34969e8185a485448/silero-vad-v6.2-F32.gguf",
    size_bytes: 1_241_056,
    sha256: "0d871a800c420fdd5d1b17a3aea4296d1c39608f0ff4a9295eb76457eb1c88e6",
};

/// Where the voice-activity gate lives inside the models folder.
#[cfg_attr(not(feature = "open-asr"), allow(dead_code))]
pub const VAD_PATH: &str = SILERO_VAD.path;

/// The open speech models, in GGUF for transcribe.cpp, Q4_K_M (within 0.03
/// WER points of Q8_0 on LibriSpeech per the converter's tables, at two
/// thirds of the size). Each is pinned to a repository revision so the size
/// and hash cannot drift. Sources:
/// https://huggingface.co/handy-computer/parakeet-tdt-0.6b-v2-gguf (CC-BY-4.0, NVIDIA)
/// https://huggingface.co/handy-computer/parakeet-tdt-0.6b-v3-gguf (CC-BY-4.0, NVIDIA)
/// https://huggingface.co/handy-computer/whisper-large-v3-turbo-gguf (MIT, OpenAI)
const PARAKEET_V2_FILES: &[ModelFile] = &[
    ModelFile {
        path: "parakeet-tdt-0.6b-v2-Q4_K_M.gguf",
        url: "https://huggingface.co/handy-computer/parakeet-tdt-0.6b-v2-gguf/resolve/58239cf6d0ecb0af921e7936c1e5e0a8dba91dbb/parakeet-tdt-0.6b-v2-Q4_K_M.gguf",
        size_bytes: 475_491_840,
        sha256: "4853f9653f641d376e6f7de65d73c7a34a73677704a606727bf51acc83f999f3",
    },
    SILERO_VAD,
];

const PARAKEET_V3_FILES: &[ModelFile] = &[
    ModelFile {
        path: "parakeet-tdt-0.6b-v3-Q4_K_M.gguf",
        url: "https://huggingface.co/handy-computer/parakeet-tdt-0.6b-v3-gguf/resolve/d8d8c32cb2017c57e5307767343e97870f8a7f53/parakeet-tdt-0.6b-v3-Q4_K_M.gguf",
        size_bytes: 485_425_504,
        sha256: "b68557be1e3c40207fd7c4bd9d63f1d3316b963f15325bfb0cc16a8bb0ffd181",
    },
    SILERO_VAD,
];

const WHISPER_TURBO_FILES: &[ModelFile] = &[
    ModelFile {
        path: "whisper-large-v3-turbo-Q4_K_M.gguf",
        url: "https://huggingface.co/handy-computer/whisper-large-v3-turbo-gguf/resolve/18ada752005f5fddef499256f9a458d0b37a203a/whisper-large-v3-turbo-Q4_K_M.gguf",
        size_bytes: 536_069_696,
        sha256: "c6e172d0074f0fa9440b88247854b50643cd4bb58b8515c797bbed16d858c7df",
    },
    SILERO_VAD,
];

/// Flow's own language model (D80), one per memory tier, pinned to a
/// revision: Qwen3 4B Instruct 2507 and Qwen3 1.7B (Apache-2.0, Alibaba's Qwen
/// team), quantized to GGUF Q4_K_M by Unsloth.
/// https://huggingface.co/unsloth/Qwen3-4B-Instruct-2507-GGUF
/// https://huggingface.co/unsloth/Qwen3-1.7B-GGUF
const QWEN3_4B_FILES: &[ModelFile] = &[ModelFile {
    path: "Qwen3-4B-Instruct-2507-Q4_K_M.gguf",
    url: "https://huggingface.co/unsloth/Qwen3-4B-Instruct-2507-GGUF/resolve/a06e946bb6b655725eafa393f4a9745d460374c9/Qwen3-4B-Instruct-2507-Q4_K_M.gguf",
    size_bytes: 2_497_281_120,
    sha256: "3605803b982cb64aead44f6c1b2ae36e3acdb41d8e46c8a94c6533bc4c67e597",
}];

const QWEN3_1_7B_FILES: &[ModelFile] = &[ModelFile {
    path: "Qwen3-1.7B-Q4_K_M.gguf",
    url: "https://huggingface.co/unsloth/Qwen3-1.7B-GGUF/resolve/d7f544eead698dbd1f15126ef60b45a1e1933222/Qwen3-1.7B-Q4_K_M.gguf",
    size_bytes: 1_107_409_472,
    sha256: "b139949c5bd74937ad8ed8c8cf3d9ffb1e99c866c823204dc42c0d91fa181897",
}];

/// An open speech model as the model list shows it.
pub struct SpeechModel {
    pub id: &'static str,
    pub name: &'static str,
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
        name: "Parakeet TDT 0.6B v2",
        languages: "English",
        license: "CC-BY-4.0",
        role: "Best for English: the most accurate on names and fast enough to feel instant.",
        credit: "By NVIDIA under CC-BY-4.0, converted to GGUF and quantized by handy-computer.",
    },
    SpeechModel {
        id: settings::PARAKEET_V3,
        name: "Parakeet TDT 0.6B v3",
        languages: "25 European languages",
        license: "CC-BY-4.0",
        role: "Best for the 25 European languages, English included.",
        credit: "By NVIDIA under CC-BY-4.0, converted to GGUF and quantized by handy-computer.",
    },
    SpeechModel {
        id: settings::WHISPER_TURBO,
        name: "Whisper large-v3-turbo",
        languages: "About 100 languages",
        license: "MIT",
        role: "Best for the languages Parakeet does not cover, about 100 in all.",
        credit: "By OpenAI under MIT, converted to GGUF and quantized by handy-computer.",
    },
];

pub fn speech_model(id: &str) -> Option<&'static SpeechModel> {
    SPEECH_MODELS.iter().find(|m| m.id == id)
}

/// Phonon 31M English (Apache-2.0) and the five stock voices from
/// gradium/phonon-voices (Apache-2.0), both pinned to a revision (D70). The
/// LFS hashes match Hugging Face's metadata; tokenizer.json and config.json
/// were hashed from a download of the same revision.
const PHONON_FILES: &[ModelFile] = &[
    ModelFile {
        path: "phonon-31m-en/model.q8.gguf",
        url: "https://huggingface.co/gradium/phonon-31m-en/resolve/8f7a37c94a4c58b04c8287300c53f11d2e208eae/model.q8.gguf",
        size_bytes: 64_512_352,
        sha256: "a7d9aad2cd6dc66473f24a08bc6d2939030ef4d751ef82349361fbef3272dbae",
    },
    ModelFile {
        path: "phonon-31m-en/tokenizer.json",
        url: "https://huggingface.co/gradium/phonon-31m-en/resolve/8f7a37c94a4c58b04c8287300c53f11d2e208eae/tokenizer.json",
        size_bytes: 277_967,
        sha256: "691a00068fa7b989f2f3e5ae5daa2d1a5bb319f2d5360deafcfb19a8bb6e7936",
    },
    ModelFile {
        path: "phonon-31m-en/config.json",
        url: "https://huggingface.co/gradium/phonon-31m-en/resolve/8f7a37c94a4c58b04c8287300c53f11d2e208eae/config.json",
        size_bytes: 4_634,
        sha256: "b5d0f88353638370d94035b7d73d7d6577c0554d78f8d7ecfd40490aae39ae85",
    },
    ModelFile {
        path: "phonon-31m-en/voices/hadley.safetensors",
        url: "https://huggingface.co/gradium/phonon-voices/resolve/0ee17205f254b5abc43b266c8a0f215565c352f7/voices/bXwrkHhURL1VFJdG.safetensors",
        size_bytes: 256_136,
        sha256: "a879938aa9a2df0a8220bdadef88137929f71e887bd91e7db205bd5fa11661d2",
    },
    ModelFile {
        path: "phonon-31m-en/voices/preston.safetensors",
        url: "https://huggingface.co/gradium/phonon-voices/resolve/0ee17205f254b5abc43b266c8a0f215565c352f7/voices/qIxlZ7Ei8KvWlyQH.safetensors",
        size_bytes: 256_136,
        sha256: "6e04b84d3ae8751b22bca0a4f63936f9cb648f4f2182b2d0788071ea1c0b68a1",
    },
    ModelFile {
        path: "phonon-31m-en/voices/hugh.safetensors",
        url: "https://huggingface.co/gradium/phonon-voices/resolve/0ee17205f254b5abc43b266c8a0f215565c352f7/voices/YyKcxPG7iIgS3jsK.safetensors",
        size_bytes: 256_136,
        sha256: "3169d74b47a54d1eb15e4c243f56393abe9fe90c7e1c308ecf96ee67618b152a",
    },
    ModelFile {
        path: "phonon-31m-en/voices/bryony.safetensors",
        url: "https://huggingface.co/gradium/phonon-voices/resolve/0ee17205f254b5abc43b266c8a0f215565c352f7/voices/gfP44RlHwr2kEwk7.safetensors",
        size_bytes: 256_136,
        sha256: "bcc207a73b7885e45b49ab633d3377a10158292e3a7cef9cd6764ad107f1cb9b",
    },
    ModelFile {
        path: "phonon-31m-en/voices/zoey.safetensors",
        url: "https://huggingface.co/gradium/phonon-voices/resolve/0ee17205f254b5abc43b266c8a0f215565c352f7/voices/NbpkqMVS3CJeq2j8.safetensors",
        size_bytes: 256_136,
        sha256: "97c7f8c253413574406ab80dd23f49c3ebb2517163b00a9bf86b9c4cf43e7e23",
    },
];

pub const DOWNLOADS: &[Download] = &[
    Download { id: settings::PARAKEET_V2, files: PARAKEET_V2_FILES },
    Download { id: settings::PARAKEET_V3, files: PARAKEET_V3_FILES },
    Download { id: settings::WHISPER_TURBO, files: WHISPER_TURBO_FILES },
    Download { id: crate::voice::VOICE_MODEL_ID, files: PHONON_FILES },
    Download { id: crate::llm::QWEN3_4B, files: QWEN3_4B_FILES },
    Download { id: crate::llm::QWEN3_1_7B, files: QWEN3_1_7B_FILES },
];

pub fn download_spec(id: &str) -> Option<&'static Download> {
    DOWNLOADS.iter().find(|d| d.id == id)
}

/// Whether this build can use a downloadable model at all.
fn supported(id: &str) -> bool {
    match id {
        crate::voice::VOICE_MODEL_ID => crate::voice::PHONON_RUNTIME,
        crate::llm::QWEN3_4B | crate::llm::QWEN3_1_7B => crate::llm::available(),
        _ => speech_model(id).is_some() && cfg!(feature = "open-asr"),
    }
}

fn unsupported_note(id: &str) -> String {
    if id == crate::voice::VOICE_MODEL_ID {
        crate::voice::PHONON_NOTE.into()
    } else {
        "This build of FlowShip does not include open speech models.".into()
    }
}

/// The main file when every file of the model is downloaded (sizes checked;
/// hashes were checked on download).
pub fn ready_path(models_dir: &Path, id: &str) -> Option<PathBuf> {
    let spec = download_spec(id)?;
    let complete = spec.files.iter().all(|f| std::fs::metadata(models_dir.join(f.path)).map(|m| m.len() == f.size_bytes).unwrap_or(false));
    complete.then(|| models_dir.join(spec.files[0].path))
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
                name: model.name.into(),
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
        let flow_model = crate::llm::model_for_this_mac();
        if let Some(spec) = download_spec(flow_model) {
            let (status, running) = self.status_of(spec);
            let (name, size_word) = if flow_model == crate::llm::QWEN3_4B { ("Qwen3 4B Instruct", "4 billion") } else { ("Qwen3 1.7B", "1.7 billion") };
            out.push(ModelInfo {
                id: flow_model.into(),
                kind: "language",
                name: format!("{} on-device model ({name})", crate::brand::assistant_name()),
                source: Source::Download,
                size_bytes: spec.size_bytes(),
                languages: "English and about 100 more".into(),
                license: "Apache-2.0".into(),
                status,
                progress: running,
                recommended: Some(true),
                note: Some(match status {
                    Status::Unsupported => "This build of FlowShip cannot run it.".into(),
                    _ => format!(
                        "Best for this Mac: a {size_word} parameter open model that runs on its GPU. It fixes grammar and punctuation in dictation, edits text by voice, and plans Agent requests, all on device. By Alibaba's Qwen team under Apache-2.0, quantized to GGUF by Unsloth."
                    ),
                }),
            });
        }
        if let Some(spec) = download_spec(crate::voice::VOICE_MODEL_ID) {
            let (status, running) = self.status_of(spec);
            out.push(ModelInfo {
                id: spec.id.into(),
                kind: "voice",
                name: "Phonon 31M voices".into(),
                source: Source::Download,
                size_bytes: spec.size_bytes(),
                languages: "English (US and UK)".into(),
                license: "Apache-2.0".into(),
                status,
                progress: running,
                recommended: Some(true),
                note: Some(match status {
                    Status::Unsupported => unsupported_note(spec.id),
                    _ => "Five voices for Agent replies: Hadley, Preston, Hugh, Bryony, and Zoey. Runs on your Mac. Until it is here, Flow uses the Mac voice."
                        .into(),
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

    /// Starts a download in the background. Progress arrives as events.
    pub fn download(self: &Arc<Self>, app: &AppHandle, id: &str) -> Result<(), String> {
        let Some(spec) = download_spec(id) else {
            return Err("That model is built in. There is nothing to download.".into());
        };
        if !supported(id) {
            return Err(unsupported_note(id));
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
                    if spec.id == crate::voice::VOICE_MODEL_ID {
                        crate::voice::model_changed();
                    }
                    set_offline(&app, false);
                    emit(&app, spec.id, 1.0, Status::Ready);
                    // The chosen speech model just arrived: load it now, so the next dictation is quick.
                    if let Some(state) = app.try_state::<crate::state::AppState>() {
                        let s = state.settings.get();
                        if s.speech_engine == spec.id {
                            state.speech.prewarm(&s.speech_engine, &s.language, false);
                        }
                    }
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
        for file in spec.files {
            // The voice-activity gate is shared: it stays while another speech model that uses it is here.
            let shared = DOWNLOADS
                .iter()
                .any(|d| d.id != id && d.files.iter().any(|f| f.path == file.path) && ready_path(&self.dir, d.id).is_some());
            if shared {
                continue;
            }
            let path = self.dir.join(file.path);
            for path in [path.clone(), part_path(&path)] {
                match std::fs::remove_file(&path) {
                    Ok(()) => {}
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(e) => return Err(format!("Could not delete the model: {e}")),
                }
            }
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
        Ok(())
    }

    /// Downloads every file of the model that is not already complete. Progress
    /// covers all files together.
    async fn run_download(&self, app: &AppHandle, spec: &'static Download, cancel: Arc<AtomicBool>) -> Result<(), DownloadError> {
        let version = app.package_info().version.to_string();
        let client = reqwest::Client::builder()
            .user_agent(format!("FlowShip/{version}"))
            .connect_timeout(Duration::from_secs(20))
            .build()
            .map_err(|e| DownloadError::Network(e.to_string()))?;
        let total = spec.size_bytes().max(1) as f64;
        let mut done_before: u64 = 0;
        for file in spec.files {
            let final_path = self.dir.join(file.path);
            let complete = tokio::fs::metadata(&final_path).await.map(|m| m.len() == file.size_bytes).unwrap_or(false);
            if !complete {
                self.download_file(app, &client, spec.id, file, done_before, total, &cancel).await?;
            }
            done_before += file.size_bytes;
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    async fn download_file(
        &self,
        app: &AppHandle,
        client: &reqwest::Client,
        id: &'static str,
        spec: &'static ModelFile,
        done_before: u64,
        total: f64,
        cancel: &AtomicBool,
    ) -> Result<(), DownloadError> {
        use futures_util::StreamExt;
        use tokio::io::AsyncWriteExt;

        let final_path = self.dir.join(spec.path);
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
                let progress = ((done_before + have) as f64 / total).min(0.999);
                if let Some(r) = lock(&self.running).get_mut(id) {
                    r.progress = progress;
                }
                emit(app, id, progress, Status::Downloading);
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

/// Where a file downloads to before it is verified: `<file>.part` beside it.
fn part_path(path: &Path) -> PathBuf {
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
        std::fs::File::create(dir.join(PARAKEET_V2_FILES[0].path)).unwrap().set_len(PARAKEET_V2_FILES[0].size_bytes).unwrap();
        assert!(ready_path(&dir, settings::PARAKEET_V2).is_none());
        std::fs::File::create(dir.join(VAD_PATH)).unwrap().set_len(SILERO_VAD.size_bytes).unwrap();
        assert_eq!(ready_path(&dir, settings::PARAKEET_V2), Some(dir.join("parakeet-tdt-0.6b-v2-Q4_K_M.gguf")));
        // Every Phonon file but one, at full size: still not ready.
        for f in &PHONON_FILES[..7] {
            let path = dir.join(f.path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::File::create(&path).unwrap().set_len(f.size_bytes).unwrap();
        }
        assert!(ready_path(&dir, crate::voice::VOICE_MODEL_ID).is_none());
        let last = dir.join(PHONON_FILES[7].path);
        std::fs::File::create(&last).unwrap().set_len(PHONON_FILES[7].size_bytes).unwrap();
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
        let fill = |f: &ModelFile| std::fs::File::create(dir.join(f.path)).unwrap().set_len(f.size_bytes).unwrap();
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
