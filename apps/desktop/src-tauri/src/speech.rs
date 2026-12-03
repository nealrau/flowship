//! Where dictated words come from. Dictation calls `Speech` and does not care
//! which recognizer runs:
//!
//! * `Backend::Open` (feature `open-asr`, the default everywhere, D74): an
//!   open model (Parakeet v2 or v3, or Whisper large-v3-turbo) run by
//!   transcribe-cpp with Metal on macOS. On macOS the Swift engine records in
//!   "record-only" mode and the saved WAV is transcribed here; on Windows audio
//!   is captured with cpal. The model loads when FlowShip starts (and again on
//!   key-down if it is not loaded), is warmed up once so the GPU kernels are
//!   ready, and stays loaded with one session kept open: dropping it would give
//!   back only 30 to 50 MB (docs/benchmarks.md), so there is no idle unload.
//!   Before the model runs, the Silero voice-activity gate skips recordings
//!   with no speech and trims silence from both ends.
//! * `Backend::Apple` (macOS): the Swift engine records and runs Apple's
//!   on-device speech, streaming partial words. Only when the person chooses
//!   it in Settings: nothing switches to it on its own. When the open model is
//!   missing or does not load, dictation says so and offers Download or Retry.
//!
//! Live signals (mic is recording, level, partial words) go to a `SpeechSink`.

use crate::engine::{Engine, EngineError, EngineEvent};
use crate::settings;
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backend {
    Apple,
    /// An open model, by its id in `models::SPEECH_MODELS`.
    Open(&'static str),
}

#[derive(Clone, Debug)]
pub enum SpeechEvent {
    /// Samples are flowing: the microphone is really live.
    Recording,
    /// Smoothed level 0..1, about 30 per second.
    Level(f32),
    /// Volatile words heard so far.
    Partial(String),
    /// Something went wrong mid-recording (device lost, engine stopped).
    Problem(String),
}

pub type SpeechSink = Arc<dyn Fn(SpeechEvent) + Send + Sync>;

#[derive(Clone, Debug)]
pub struct StartOptions {
    /// "auto" or a BCP 47 locale.
    pub locale: String,
    /// Names from context and dictionary terms: Apple's contextual strings, an
    /// open model's vocabulary (where the model supports it).
    pub contextual_strings: Vec<String>,
    pub partials: bool,
    /// Interface sounds are on: wake the engine's sound output with the microphone.
    pub sounds: bool,
}

/// A running recording.
#[derive(Clone, Debug)]
pub struct Recording {
    pub id: String,
    pub backend: Backend,
    pub locale: String,
    pub contextual_strings: Vec<String>,
    pub started: Instant,
}

#[derive(Clone, Debug, Default)]
pub struct Transcript {
    pub text: String,
    pub audio_path: Option<PathBuf>,
    pub duration_ms: u64,
    pub locale: String,
    /// From the stop request to the text.
    pub latency_ms: u64,
    /// Where an open model's time went, for the log and benchmarks.
    pub timing: Option<Timing>,
}

/// The parts of an open model's stop-to-text time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Timing {
    /// The recorder stopping and closing the file.
    pub recorder_ms: u64,
    /// Reading the file.
    pub read_ms: u64,
    /// The voice-activity gate.
    pub gate_ms: u64,
    /// The model (0 when the gate found no speech).
    pub model_ms: u64,
    /// Audio the model was given after trimming.
    pub kept_ms: u64,
}

#[derive(Clone, Debug, thiserror::Error)]
pub enum SpeechError {
    /// A calm message for the bubble.
    #[error("{0}")]
    User(String),
    /// Recognition failed; the audio is kept for a retry when possible.
    #[error("{message}")]
    Recognition { message: String, audio_path: Option<PathBuf> },
    /// The chosen open model is not downloaded: the bubble offers Download.
    #[error("{name} is not downloaded yet.")]
    ModelMissing { id: &'static str, name: &'static str },
    /// The chosen open model is here but did not load: the bubble offers
    /// Retry, which loads it again and finishes the recording if there is one.
    #[error("{name} did not start. Try again, or download it again in FlowShip settings.")]
    ModelFailed { id: &'static str, name: &'static str, reason: String, audio_path: Option<PathBuf> },
}

const START_TIMEOUT: Duration = Duration::from_secs(10);
const STOP_TIMEOUT: Duration = Duration::from_secs(30);
const FILE_TIMEOUT: Duration = Duration::from_secs(180);

/// Turns an engine error into a message a person can act on.
pub fn user_message(e: &EngineError) -> String {
    let text = match e.code() {
        "permission_not_determined" => "FlowShip needs microphone access. Open FlowShip to allow it.",
        "permission_denied" => "Microphone access is off. Turn it on in System Settings, Privacy and Security, Microphone.",
        "locale_not_installed" => "Speech for this language is not installed yet. Choose the language again in FlowShip settings.",
        "locale_unsupported" => "Apple speech does not support this language. Choose another language or an open speech model.",
        "device_not_found" | "no_input_device" => "No microphone was found.",
        "audio_engine_error" | "device_lost" => "The microphone could not start.",
        "audio_file_error" | "file_not_found" => "The recording could not be saved or read.",
        "busy" => "FlowShip is still finishing the last recording.",
        "speech_timeout" => "Speech recognition took too long this time.",
        "speech_error" => "Speech recognition did not work this time.",
        "unknown_session" => "That recording had already ended.",
        "timeout" => "The speech engine did not answer in time.",
        "exited" => "The speech engine stopped. It restarts on its own.",
        "unavailable" => return e.to_string(),
        _ => "Something went wrong with speech recognition.",
    };
    text.to_string()
}

#[derive(Default)]
struct Track {
    active: Option<String>,
    /// Sessions that reported "recording" before their start request returned.
    early: VecDeque<String>,
}

pub struct Speech {
    engine: Engine,
    models_dir: PathBuf,
    #[cfg_attr(not(all(target_os = "windows", feature = "open-asr")), allow(dead_code))]
    audio_dir: PathBuf,
    track: Mutex<Track>,
    sink: SpeechSink,
    #[cfg(feature = "open-asr")]
    open: open_asr::OpenAsr,
    #[cfg(all(target_os = "windows", feature = "open-asr"))]
    capture: Mutex<Option<(String, win_capture::Capture)>>,
    /// Tests only: the Swift engine reads this WAV at 1x speed instead of the microphone.
    #[cfg(test)]
    test_input: Mutex<Option<PathBuf>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    match m.lock() {
        Ok(g) => g,
        Err(poisoned) => poisoned.into_inner(),
    }
}

/// ISO language code for transcribe-cpp: "en-US" gives "en"; "auto" gives None.
#[cfg_attr(not(feature = "open-asr"), allow(dead_code))]
pub fn language_code(locale: &str) -> Option<String> {
    let l = locale.trim();
    if l.is_empty() || l.eq_ignore_ascii_case("auto") {
        return None;
    }
    l.split(['-', '_']).next().map(|s| s.to_ascii_lowercase()).filter(|s| !s.is_empty())
}

/// The message when the dictation language is one the chosen model does not know.
#[cfg_attr(not(feature = "open-asr"), allow(dead_code))]
fn language_message(model: &str, language: &str) -> String {
    let suggested = crate::models::speech_model(settings::speech_engine_for(&[language.to_string()])).map(|m| m.name).unwrap_or("another model");
    format!("{model} does not understand the language set in FlowShip settings ({language}). Choose {suggested} there, or set the language to Automatic.")
}

/// A quarter second kept around the speech, so no word edge is clipped.
#[cfg_attr(not(feature = "open-asr"), allow(dead_code))]
const TRIM_MARGIN: usize = 4_000;

/// Speech segments (in samples, in time order) to the part of a recording the
/// model should hear: from the first to the last segment with a margin on each
/// side, pauses in between kept. None when there is no speech.
#[cfg_attr(not(feature = "open-asr"), allow(dead_code))]
fn trim(segments: impl IntoIterator<Item = (i64, i64)>, len: usize) -> Option<(usize, usize)> {
    let mut range: Option<(usize, usize)> = None;
    for (start, end) in segments {
        let (start, end) = (start.clamp(0, len as i64) as usize, end.clamp(0, len as i64) as usize);
        if end <= start {
            continue;
        }
        range = Some(match range {
            None => (start, end),
            Some((s, e)) => (s.min(start), e.max(end)),
        });
    }
    range.map(|(s, e)| (s.saturating_sub(TRIM_MARGIN), (e + TRIM_MARGIN).min(len)))
}

/// The fallback gate when the voice-activity model is not available: 20 ms
/// frames louder than about -50 dBFS count as speech, and at least 60 ms of
/// them are needed.
#[cfg_attr(not(feature = "open-asr"), allow(dead_code))]
fn level_range(samples: &[f32]) -> Option<(usize, usize)> {
    const FRAME: usize = 320;
    const LOUD: f32 = 0.003_16;
    let loud: Vec<(i64, i64)> = samples
        .chunks(FRAME)
        .enumerate()
        .filter(|(_, frame)| (frame.iter().map(|s| s * s).sum::<f32>() / frame.len() as f32).sqrt() > LOUD)
        .map(|(i, frame)| ((i * FRAME) as i64, (i * FRAME + frame.len()) as i64))
        .collect();
    if loud.len() < 3 {
        return None;
    }
    trim(loud, samples.len())
}

/// The backend for a speech engine id, given what is on disk and whether its
/// model failed to load last time.
fn pick_backend(engine_id: &str, models_dir: &Path, failure: Option<String>) -> Result<Backend, SpeechError> {
    if engine_id == settings::APPLE_SPEECH {
        return if cfg!(target_os = "macos") {
            Ok(Backend::Apple)
        } else {
            Err(SpeechError::User("Apple speech is only on macOS. Choose a speech model in FlowShip settings.".into()))
        };
    }
    let Some(model) = crate::models::speech_model(engine_id) else {
        return Err(SpeechError::User("Choose a speech model in FlowShip settings.".into()));
    };
    if !cfg!(feature = "open-asr") {
        return Err(SpeechError::User("This build of FlowShip does not include open speech models.".into()));
    }
    if crate::models::ready_path(models_dir, model.id).is_none() {
        return Err(SpeechError::ModelMissing { id: model.id, name: model.name });
    }
    if let Some(reason) = failure {
        return Err(SpeechError::ModelFailed { id: model.id, name: model.name, reason, audio_path: None });
    }
    Ok(Backend::Open(model.id))
}

impl Speech {
    pub fn new(engine: Engine, models_dir: PathBuf, audio_dir: PathBuf, sink: SpeechSink) -> Arc<Speech> {
        let speech = Arc::new(Speech {
            engine,
            models_dir,
            audio_dir,
            track: Mutex::new(Track::default()),
            sink,
            #[cfg(feature = "open-asr")]
            open: open_asr::OpenAsr::default(),
            #[cfg(all(target_os = "windows", feature = "open-asr"))]
            capture: Mutex::new(None),
            #[cfg(test)]
            test_input: Mutex::new(None),
        });
        let pump = speech.clone();
        tauri::async_runtime::spawn(async move { pump.pump_engine_events().await });
        speech
    }

    /// The recognizer for the `speechEngine` setting. Never a different one:
    /// a missing or broken open model is an error the bubble can act on.
    pub fn backend_for(&self, engine_id: &str) -> Result<Backend, SpeechError> {
        #[cfg(feature = "open-asr")]
        let failure = crate::models::speech_model(engine_id).and_then(|m| self.open.failure(m.id));
        #[cfg(not(feature = "open-asr"))]
        let failure = None;
        pick_backend(engine_id, &self.models_dir, failure)
    }

    /// Gets the chosen recognizer ready ahead of the first dictation: loads and
    /// warms up an open model (in the background), or wakes Apple speech.
    pub fn prewarm(&self, engine_id: &str, locale: &str, llm: bool) {
        let backend = self.backend_for(engine_id);
        let apple = matches!(backend, Ok(Backend::Apple));
        if cfg!(target_os = "macos") {
            let mut params = json!({ "speech": apple, "llm": llm, "sounds": true });
            if apple {
                params["locale"] = json!(locale);
                params["transcriber"] = json!("hybrid");
            }
            self.engine.fire("prewarm", params, Duration::from_secs(60));
        }
        match backend {
            Ok(Backend::Open(id)) => self.load_in_background(id),
            // Apple speech chosen: an open model in memory has nothing to do.
            Ok(Backend::Apple) => self.unload_all(),
            Err(_) => {}
        }
    }

    /// Starts loading an open model on a blocking thread unless it is loaded
    /// or already loading. Key-down calls it too, so a model that is not
    /// loaded yet is ready by key-up.
    fn load_in_background(&self, id: &'static str) {
        #[cfg(feature = "open-asr")]
        {
            let Some(path) = crate::models::ready_path(&self.models_dir, id) else { return };
            if !self.open.needs_load(id) {
                return;
            }
            let open = self.open.clone();
            let gate = self.models_dir.join(crate::models::VAD_PATH);
            tauri::async_runtime::spawn_blocking(move || {
                if let Err(e) = open.load(id, &path, &gate) {
                    log::warn!("the speech model {id} did not load: {e}");
                }
            });
        }
        #[cfg(not(feature = "open-asr"))]
        let _ = id;
    }

    /// Loads an open model again after it failed (the bubble's Retry). Waits
    /// for the load and the warm-up.
    pub async fn reload(&self, id: &'static str) -> Result<(), SpeechError> {
        let name = crate::models::speech_model(id).map(|m| m.name).unwrap_or(id);
        let Some(path) = crate::models::ready_path(&self.models_dir, id) else {
            return Err(SpeechError::ModelMissing { id, name });
        };
        #[cfg(feature = "open-asr")]
        {
            let open = self.open.clone();
            let gate = self.models_dir.join(crate::models::VAD_PATH);
            open.forget_failure(id);
            tauri::async_runtime::spawn_blocking(move || open.load(id, &path, &gate))
                .await
                .map_err(|_| SpeechError::ModelFailed { id, name, reason: "the load stopped".into(), audio_path: None })?
                .map_err(|reason| SpeechError::ModelFailed { id, name, reason, audio_path: None })
        }
        #[cfg(not(feature = "open-asr"))]
        {
            let _ = path;
            Err(SpeechError::User("This build of FlowShip does not include open speech models.".into()))
        }
    }

    /// Lets go of an open model (it was removed, or another engine was chosen).
    pub fn unload(&self, id: &str) {
        #[cfg(feature = "open-asr")]
        {
            let open = self.open.clone();
            let id = id.to_string();
            tauri::async_runtime::spawn_blocking(move || open.unload(Some(&id)));
        }
        #[cfg(not(feature = "open-asr"))]
        let _ = id;
    }

    /// Frees the open model now, waiting for a recognition in progress. At
    /// quit: ggml's Metal device asserts during process exit if a model still
    /// holds GPU buffers then.
    pub fn shutdown(&self) {
        #[cfg(feature = "open-asr")]
        self.open.unload(None);
    }

    fn unload_all(&self) {
        #[cfg(feature = "open-asr")]
        {
            let open = self.open.clone();
            tauri::async_runtime::spawn_blocking(move || open.unload(None));
        }
    }

    /// Tests only: the next recordings read this WAV instead of the microphone.
    #[cfg(test)]
    #[cfg_attr(not(feature = "open-asr"), allow(dead_code))]
    pub fn set_test_input(&self, path: Option<PathBuf>) {
        *lock(&self.test_input) = path;
    }

    pub async fn start(&self, backend: Backend, opts: StartOptions) -> Result<Recording, SpeechError> {
        let id = match backend {
            Backend::Apple => self.start_engine(&opts, "apple").await?,
            Backend::Open(model) => {
                // Key-down: if the model is not loaded (a new download, a switch), it loads while the person speaks.
                self.load_in_background(model);
                self.start_open(&opts).await?
            }
        };
        let early = {
            let mut track = lock(&self.track);
            track.active = Some(id.clone());
            let early = track.early.iter().any(|e| *e == id);
            track.early.retain(|e| *e != id);
            early
        };
        if early {
            (self.sink)(SpeechEvent::Recording);
        }
        Ok(Recording { id, backend, locale: opts.locale, contextual_strings: opts.contextual_strings, started: Instant::now() })
    }

    async fn start_engine(&self, opts: &StartOptions, engine: &str) -> Result<String, SpeechError> {
        if opts.sounds {
            // FlowShip plays start, stop, and cancel itself (so a quick tap stays silent); wake the
            // engine's sound output now so the start sound is not late. Requests run concurrently.
            self.engine.fire("prewarm", json!({ "speech": false, "llm": false, "sounds": true }), Duration::from_secs(5));
        }
        #[allow(unused_mut)]
        let mut params = json!({
            "locale": opts.locale,
            "contextualStrings": if engine == "apple" { opts.contextual_strings.clone() } else { Vec::new() },
            "partials": opts.partials && engine == "apple",
            "sounds": false,
            "engine": engine,
            "transcriber": "hybrid",
        });
        #[cfg(test)]
        if let Some(path) = lock(&self.test_input).clone() {
            params["testInputPath"] = json!(path.to_string_lossy());
        }
        let mut attempt = self.engine.request("audio.start", params.clone(), START_TIMEOUT).await;
        if matches!(&attempt, Err(e) if e.code() == "busy") {
            // A recording FlowShip lost track of (for example after a reset): end it and try once more.
            log::warn!("engine reported a recording in progress; cancelling it");
            let _ = self.engine.request("audio.cancel", json!({}), Duration::from_secs(5)).await;
            attempt = self.engine.request("audio.start", params, START_TIMEOUT).await;
        }
        let result = attempt.map_err(|e| SpeechError::User(user_message(&e)))?;
        result
            .get("sessionId")
            .and_then(Value::as_str)
            .map(str::to_string)
            .ok_or_else(|| SpeechError::User("The speech engine gave an unexpected answer.".into()))
    }

    #[cfg(all(target_os = "windows", feature = "open-asr"))]
    async fn start_open(&self, _opts: &StartOptions) -> Result<String, SpeechError> {
        let sink = self.sink.clone();
        let capture = tauri::async_runtime::spawn_blocking(move || win_capture::Capture::start(sink))
            .await
            .map_err(|_| SpeechError::User("The microphone could not start.".into()))?
            .map_err(SpeechError::User)?;
        let id = uuid::Uuid::new_v4().to_string();
        *lock(&self.capture) = Some((id.clone(), capture));
        Ok(id)
    }

    #[cfg(not(all(target_os = "windows", feature = "open-asr")))]
    async fn start_open(&self, opts: &StartOptions) -> Result<String, SpeechError> {
        // macOS: the engine records, FlowShip transcribes the saved file.
        self.start_engine(opts, "record-only").await
    }

    fn clear_active(&self, id: &str) {
        let mut track = lock(&self.track);
        if track.active.as_deref() == Some(id) {
            track.active = None;
        }
    }

    pub async fn stop(&self, rec: &Recording) -> Result<Transcript, SpeechError> {
        let out = match rec.backend {
            Backend::Apple => self.stop_apple(rec).await,
            Backend::Open(model) => self.stop_open(rec, model).await,
        };
        self.clear_active(&rec.id);
        out
    }

    async fn stop_apple(&self, rec: &Recording) -> Result<Transcript, SpeechError> {
        match self.engine.request("audio.stop", json!({ "sessionId": rec.id }), STOP_TIMEOUT).await {
            Ok(v) => Ok(transcript_from(&v, &rec.locale)),
            Err(e) => {
                let audio_path = e.data().and_then(|d| d.get("audioPath")).and_then(Value::as_str).map(PathBuf::from);
                log::warn!("speech recognition failed: {}", e.code());
                Err(SpeechError::Recognition { message: user_message(&e), audio_path })
            }
        }
    }

    #[cfg(all(target_os = "windows", feature = "open-asr"))]
    async fn stop_open(&self, rec: &Recording, model: &'static str) -> Result<Transcript, SpeechError> {
        let started = Instant::now();
        let samples = self.finish_capture(&rec.id).await?;
        let recorder_ms = started.elapsed().as_millis() as u64;
        let path = self.audio_dir.join(format!("{}.wav", rec.id));
        let write_path = path.clone();
        let to_write = samples.clone();
        let saved = tauri::async_runtime::spawn_blocking(move || crate::audio::write_wav(&write_path, &to_write)).await;
        let audio_path = matches!(saved, Ok(Ok(()))).then_some(path);
        let duration_ms = crate::audio::duration_ms(samples.len());
        let mut out = self.run_open_model(model, samples, &rec.locale, &rec.contextual_strings, audio_path.clone()).await?;
        if let Some(t) = out.timing.as_mut() {
            t.recorder_ms = recorder_ms;
        }
        out.audio_path = audio_path;
        out.duration_ms = duration_ms;
        out.latency_ms = started.elapsed().as_millis() as u64;
        Ok(out)
    }

    #[cfg(not(all(target_os = "windows", feature = "open-asr")))]
    async fn stop_open(&self, rec: &Recording, model: &'static str) -> Result<Transcript, SpeechError> {
        let started = Instant::now();
        let recorded = self.stop_apple(rec).await?;
        let recorder_ms = started.elapsed().as_millis() as u64;
        let Some(path) = recorded.audio_path.clone() else {
            return Err(SpeechError::User("The recording was not saved.".into()));
        };
        let mut out = self.transcribe_open_file(model, &path, &rec.locale, &rec.contextual_strings).await?;
        if let Some(t) = out.timing.as_mut() {
            t.recorder_ms = recorder_ms;
        }
        out.latency_ms = started.elapsed().as_millis() as u64;
        out.duration_ms = recorded.duration_ms.max(out.duration_ms);
        if let Some(t) = out.timing {
            log::info!(
                "{model}: {} ms of audio, text {} ms after the stop (recorder {} ms, read {} ms, gate {} ms, model {} ms on {} ms kept)",
                out.duration_ms,
                out.latency_ms,
                t.recorder_ms,
                t.read_ms,
                t.gate_ms,
                t.model_ms,
                t.kept_ms
            );
        }
        Ok(out)
    }

    /// Stops and discards a recording. Returns the saved audio, if any, for undo.
    pub async fn cancel(&self, rec: &Recording) -> Option<PathBuf> {
        let out = self.cancel_inner(rec).await;
        self.clear_active(&rec.id);
        out
    }

    #[cfg(all(target_os = "windows", feature = "open-asr"))]
    async fn cancel_inner(&self, rec: &Recording) -> Option<PathBuf> {
        if matches!(rec.backend, Backend::Open(_)) {
            let samples = self.finish_capture(&rec.id).await.ok()?;
            let path = self.audio_dir.join(format!("{}.wav", rec.id));
            let write_path = path.clone();
            return match tauri::async_runtime::spawn_blocking(move || crate::audio::write_wav(&write_path, &samples)).await {
                Ok(Ok(())) => Some(path),
                _ => None,
            };
        }
        self.cancel_engine(rec).await
    }

    #[cfg(not(all(target_os = "windows", feature = "open-asr")))]
    async fn cancel_inner(&self, rec: &Recording) -> Option<PathBuf> {
        self.cancel_engine(rec).await
    }

    async fn cancel_engine(&self, rec: &Recording) -> Option<PathBuf> {
        match self.engine.request("audio.cancel", json!({ "sessionId": rec.id }), Duration::from_secs(5)).await {
            Ok(v) => v.get("audioPath").and_then(Value::as_str).map(PathBuf::from),
            Err(e) => {
                log::debug!("cancel failed: {}", e.code());
                None
            }
        }
    }

    /// Transcribes saved audio (undo after cancel, retry after a failure).
    pub async fn transcribe_file(&self, backend: Backend, path: &Path, locale: &str, contextual_strings: &[String]) -> Result<Transcript, SpeechError> {
        match backend {
            Backend::Apple => {
                let params = json!({ "path": path.to_string_lossy(), "locale": locale, "contextualStrings": contextual_strings });
                match self.engine.request("transcribe.file", params, FILE_TIMEOUT).await {
                    Ok(v) => {
                        let mut t = transcript_from(&v, locale);
                        t.audio_path = Some(path.to_path_buf());
                        Ok(t)
                    }
                    Err(e) => Err(SpeechError::Recognition { message: user_message(&e), audio_path: Some(path.to_path_buf()) }),
                }
            }
            Backend::Open(model) => self.transcribe_open_file(model, path, locale, contextual_strings).await,
        }
    }

    async fn transcribe_open_file(&self, model: &'static str, path: &Path, locale: &str, vocabulary: &[String]) -> Result<Transcript, SpeechError> {
        let read_path = path.to_path_buf();
        let read_started = Instant::now();
        let samples = tauri::async_runtime::spawn_blocking(move || crate::audio::read_wav(&read_path))
            .await
            .map_err(|_| SpeechError::User("The recording could not be read.".into()))?
            .map_err(|message| SpeechError::Recognition { message, audio_path: Some(path.to_path_buf()) })?;
        let read_ms = read_started.elapsed().as_millis() as u64;
        let duration_ms = crate::audio::duration_ms(samples.len());
        let mut out = self.run_open_model(model, samples, locale, vocabulary, Some(path.to_path_buf())).await?;
        if let Some(t) = out.timing.as_mut() {
            t.read_ms = read_ms;
        }
        out.audio_path = Some(path.to_path_buf());
        out.duration_ms = duration_ms;
        out.locale = locale.to_string();
        Ok(out)
    }

    #[cfg(feature = "open-asr")]
    async fn run_open_model(&self, model: &'static str, samples: Vec<f32>, locale: &str, vocabulary: &[String], audio_path: Option<PathBuf>) -> Result<Transcript, SpeechError> {
        let name = crate::models::speech_model(model).map(|m| m.name).unwrap_or(model);
        let Some(model_path) = crate::models::ready_path(&self.models_dir, model) else {
            return Err(SpeechError::ModelMissing { id: model, name });
        };
        let open = self.open.clone();
        let gate = self.models_dir.join(crate::models::VAD_PATH);
        let language = language_code(locale);
        let terms = vocabulary.to_vec();
        let asked = language.clone();
        let result = tauri::async_runtime::spawn_blocking(move || open.transcribe(model, &model_path, &gate, &samples, language, &terms))
            .await
            .map_err(|_| SpeechError::Recognition { message: "Speech recognition stopped unexpectedly.".into(), audio_path: audio_path.clone() })?;
        match result {
            Ok(out) => Ok(Transcript {
                text: out.text,
                locale: locale.to_string(),
                timing: Some(Timing { gate_ms: out.gate_ms, model_ms: out.model_ms, kept_ms: out.kept_ms, ..Timing::default() }),
                ..Transcript::default()
            }),
            Err(open_asr::OpenError::Load(reason)) => {
                log::warn!("the speech model {model} did not load: {reason}");
                Err(SpeechError::ModelFailed { id: model, name, reason, audio_path })
            }
            Err(open_asr::OpenError::Language) => Err(SpeechError::User(language_message(name, &asked.unwrap_or_default()))),
            Err(open_asr::OpenError::Run(reason)) => {
                log::warn!("the speech model {model} failed: {reason}");
                Err(SpeechError::Recognition { message: "Speech recognition did not work this time.".into(), audio_path })
            }
        }
    }

    #[cfg(not(feature = "open-asr"))]
    async fn run_open_model(&self, _model: &'static str, _samples: Vec<f32>, _locale: &str, _vocabulary: &[String], _audio_path: Option<PathBuf>) -> Result<Transcript, SpeechError> {
        Err(SpeechError::User("This build of FlowShip does not include open speech models.".into()))
    }

    #[cfg(all(target_os = "windows", feature = "open-asr"))]
    async fn finish_capture(&self, id: &str) -> Result<Vec<f32>, SpeechError> {
        let capture = {
            let mut slot = lock(&self.capture);
            match slot.take() {
                Some((cid, c)) if cid == id => Some(c),
                other => {
                    *slot = other;
                    None
                }
            }
        };
        let Some(capture) = capture else {
            return Err(SpeechError::User("That recording had already ended.".into()));
        };
        tauri::async_runtime::spawn_blocking(move || capture.finish()).await.map_err(|_| SpeechError::User("The recording could not be finished.".into()))
    }

    /// Forwards engine events for the active recording to the sink.
    async fn pump_engine_events(self: Arc<Self>) {
        let mut rx = self.engine.subscribe();
        loop {
            let event = match rx.recv().await {
                Ok(e) => e,
                Err(tokio::sync::broadcast::error::RecvError::Lagged(n)) => {
                    log::debug!("speech events lagged by {n}");
                    continue;
                }
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            };
            self.route(event);
        }
    }

    fn route(&self, event: EngineEvent) {
        let session = event.data.get("sessionId").and_then(Value::as_str).map(str::to_string);
        let is_active = {
            let mut track = lock(&self.track);
            let active = session.is_some() && track.active == session;
            if !active
                && event.name == "recording"
                && let Some(id) = session.clone()
            {
                track.early.push_back(id);
                while track.early.len() > 8 {
                    track.early.pop_front();
                }
            }
            if event.name == "engine-exited" && track.active.is_some() {
                track.active = None;
                drop(track);
                (self.sink)(SpeechEvent::Problem("The speech engine stopped. It restarts on its own.".into()));
                return;
            }
            active
        };
        if !is_active {
            return;
        }
        match event.name.as_str() {
            "recording" => (self.sink)(SpeechEvent::Recording),
            "level" => {
                let level = event.data.get("rms").and_then(Value::as_f64).unwrap_or(0.0);
                (self.sink)(SpeechEvent::Level(level.clamp(0.0, 1.0) as f32));
            }
            "partial" => {
                if let Some(text) = event.data.get("text").and_then(Value::as_str) {
                    (self.sink)(SpeechEvent::Partial(text.to_string()));
                }
            }
            "sessionError" => {
                let code = event.data.get("code").and_then(Value::as_str).unwrap_or("error");
                log::warn!("recording problem: {code}");
                (self.sink)(SpeechEvent::Problem("The microphone went away. Stop or cancel to keep what was recorded.".into()));
            }
            _ => {}
        }
    }
}

fn transcript_from(v: &Value, fallback_locale: &str) -> Transcript {
    Transcript {
        text: v.get("text").and_then(Value::as_str).unwrap_or_default().trim().to_string(),
        audio_path: v.get("audioPath").and_then(Value::as_str).map(PathBuf::from),
        duration_ms: v.get("durationMs").and_then(Value::as_u64).unwrap_or(0),
        locale: v.get("locale").and_then(Value::as_str).map(str::to_string).unwrap_or_else(|| fallback_locale.to_string()),
        latency_ms: v.get("latencyMs").and_then(Value::as_u64).unwrap_or(0),
        timing: None,
    }
}

/* ------------------------------------------------------------ open models */

#[cfg(feature = "open-asr")]
mod open_asr {
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex, MutexGuard};
    use std::time::Instant;
    use transcribe_cpp::{Feature, Model, RunOptions, Session, TimestampKind, VadOptions, VadSession};

    /// The model in memory: one session kept open for every dictation (a new
    /// one each time would repeat set-up work), and the voice-activity gate.
    /// Sessions keep their model alive.
    struct Loaded {
        id: &'static str,
        path: PathBuf,
        session: Session,
        gate: Option<VadSession>,
        vocabulary: bool,
        languages: Vec<String>,
    }

    /// Loads, keeps, and runs one open model at a time. The slot is held while
    /// a model loads or runs, so a dictation that ends during a load waits for
    /// it; the small locks beside it answer questions without waiting.
    #[derive(Clone, Default)]
    pub struct OpenAsr {
        slot: Arc<Mutex<Option<Loaded>>>,
        loaded: Arc<Mutex<Option<&'static str>>>,
        failed: Arc<Mutex<Option<(&'static str, String)>>>,
        loading: Arc<AtomicBool>,
    }

    pub enum OpenError {
        /// The model did not load.
        Load(String),
        /// The dictation language is not one the model knows.
        Language,
        /// Recognition failed.
        Run(String),
    }

    pub struct Output {
        pub text: String,
        pub gate_ms: u64,
        pub model_ms: u64,
        pub kept_ms: u64,
    }

    fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
        match m.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        }
    }

    impl OpenAsr {
        /// Why `id` failed to load last time, if it did.
        pub fn failure(&self, id: &str) -> Option<String> {
            lock(&self.failed).as_ref().filter(|(f, _)| *f == id).map(|(_, reason)| reason.clone())
        }

        pub fn forget_failure(&self, id: &str) {
            let mut failed = lock(&self.failed);
            if failed.as_ref().is_some_and(|(f, _)| *f == id) {
                *failed = None;
            }
        }

        /// True when `id` is neither loaded nor loading.
        pub fn needs_load(&self, id: &str) -> bool {
            *lock(&self.loaded) != Some(id) && !self.loading.load(Ordering::SeqCst)
        }

        /// Loads `id` and warms it up unless it is loaded already. Blocking.
        pub fn load(&self, id: &'static str, path: &Path, gate: &Path) -> Result<(), String> {
            self.loading.store(true, Ordering::SeqCst);
            let mut slot = lock(&self.slot);
            let result = self.load_into(&mut slot, id, path, gate);
            self.loading.store(false, Ordering::SeqCst);
            result
        }

        /// Lets go of the model in memory (only `id`'s, when one is named).
        pub fn unload(&self, id: Option<&str>) {
            let mut slot = lock(&self.slot);
            if slot.as_ref().is_some_and(|l| id.is_none_or(|id| l.id == id)) {
                *slot = None;
                *lock(&self.loaded) = None;
                log::info!("open speech model unloaded");
            }
        }

        fn load_into(&self, slot: &mut Option<Loaded>, id: &'static str, path: &Path, gate_path: &Path) -> Result<(), String> {
            if slot.as_ref().is_some_and(|l| l.id == id && l.path == path) {
                return Ok(());
            }
            // One model in memory: the one it replaces goes first.
            *slot = None;
            *lock(&self.loaded) = None;
            let started = Instant::now();
            let model = match Model::load(path) {
                Ok(m) => m,
                Err(e) => {
                    let reason = e.to_string();
                    *lock(&self.failed) = Some((id, reason.clone()));
                    return Err(reason);
                }
            };
            let mut session = match model.session() {
                Ok(s) => s,
                Err(e) => {
                    let reason = e.to_string();
                    *lock(&self.failed) = Some((id, reason.clone()));
                    return Err(reason);
                }
            };
            let gate = match Model::load(gate_path).and_then(|m| m.vad_session()) {
                Ok(g) => Some(g),
                Err(e) => {
                    log::warn!("the voice-activity gate did not load ({e}); using the level gate");
                    None
                }
            };
            let loaded_ms = started.elapsed().as_millis();
            let warm = Instant::now();
            warm_up(&mut session);
            log::info!(
                "{id} loaded in {loaded_ms} ms and warmed up in {} ms on {}",
                warm.elapsed().as_millis(),
                model.backend()
            );
            *slot = Some(Loaded {
                id,
                path: path.to_path_buf(),
                vocabulary: model.supports(Feature::Vocabulary),
                languages: model.capabilities().map(|c| c.languages).unwrap_or_default(),
                session,
                gate,
            });
            *lock(&self.loaded) = Some(id);
            *lock(&self.failed) = None;
            Ok(())
        }

        /// Gates, trims, and transcribes one recording (16 kHz mono). Loads the
        /// model first if it is not loaded.
        pub fn transcribe(
            &self,
            id: &'static str,
            path: &Path,
            gate_path: &Path,
            samples: &[f32],
            language: Option<String>,
            vocabulary: &[String],
        ) -> Result<Output, OpenError> {
            let mut slot = lock(&self.slot);
            self.load_into(&mut slot, id, path, gate_path).map_err(OpenError::Load)?;
            let Some(loaded) = slot.as_mut() else { return Err(OpenError::Load("the model went away".into())) };
            if let Some(code) = &language
                && !loaded.languages.is_empty()
                && !loaded.languages.iter().any(|l| l == code)
            {
                return Err(OpenError::Language);
            }
            let gate_started = Instant::now();
            let range = if samples.is_empty() {
                None
            } else {
                match loaded.gate.as_mut() {
                    Some(gate) => {
                        // Silero's own defaults, with shorter speech allowed so a one-word "yes" counts.
                        let options = VadOptions { threshold: 0.5, min_speech_ms: 90, min_silence_ms: 100, speech_pad_ms: 30, ..Default::default() };
                        match gate.run(samples, &options) {
                            Ok(r) => super::trim(r.segments.iter().map(|s| (s.start_sample, s.end_sample)), samples.len()),
                            Err(e) => {
                                log::warn!("the voice-activity gate failed ({e}); using the level gate");
                                super::level_range(samples)
                            }
                        }
                    }
                    None => super::level_range(samples),
                }
            };
            let gate_ms = gate_started.elapsed().as_millis() as u64;
            let Some((start, end)) = range else {
                // No speech: nothing for the model to hear, so it cannot make words up.
                return Ok(Output { text: String::new(), gate_ms, model_ms: 0, kept_ms: 0 });
            };
            let options = RunOptions {
                language,
                vocabulary: if loaded.vocabulary { vocabulary.to_vec() } else { Vec::new() },
                timestamps: TimestampKind::None,
                ..Default::default()
            };
            let model_started = Instant::now();
            let out = loaded.session.run(&samples[start..end], &options).map_err(|e| OpenError::Run(e.to_string()))?;
            Ok(Output {
                text: out.text.trim().to_string(),
                gate_ms,
                model_ms: model_started.elapsed().as_millis() as u64,
                kept_ms: crate::audio::duration_ms(end - start),
            })
        }
    }

    /// Runs a fresh model once on a short and a longer clip of quiet noise, so
    /// the GPU kernels a dictation needs are built before the first one (that
    /// first build took seconds in docs/benchmarks.md).
    fn warm_up(session: &mut Session) {
        let mut seed = 0x9e37_79b9_u32;
        for seconds in [1usize, 8] {
            let clip: Vec<f32> = (0..seconds * 16_000)
                .map(|_| {
                    seed ^= seed << 13;
                    seed ^= seed >> 17;
                    seed ^= seed << 5;
                    (seed as f32 / u32::MAX as f32 - 0.5) * 0.002
                })
                .collect();
            let _ = session.run(&clip, &RunOptions { timestamps: TimestampKind::None, ..Default::default() });
        }
    }
}

/* -------------------------------------------------------- windows capture */

#[cfg(all(target_os = "windows", feature = "open-asr"))]
mod win_capture {
    use super::{SpeechEvent, SpeechSink};
    use crate::audio::{LevelMeter, Resampler, SAMPLE_RATE, downmix, has_signal};
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    /// Microphone capture on its own thread (the cpal stream stays on the
    /// thread that built it). Samples are kept as 16 kHz mono f32.
    pub struct Capture {
        stop: Arc<AtomicBool>,
        samples: Arc<Mutex<Vec<f32>>>,
        thread: Option<std::thread::JoinHandle<()>>,
    }

    struct Processor {
        channels: usize,
        resampler: Resampler,
        meter: LevelMeter,
        live: bool,
        samples: Arc<Mutex<Vec<f32>>>,
        sink: SpeechSink,
    }

    impl Processor {
        fn feed(&mut self, interleaved: &[f32]) {
            let mono = downmix(interleaved, self.channels);
            if !self.live {
                if !has_signal(&mono) {
                    return;
                }
                self.live = true;
                (self.sink)(SpeechEvent::Recording);
            }
            let chunk = self.resampler.process(&mono);
            let sink = self.sink.clone();
            self.meter.feed(&chunk, |level| sink(SpeechEvent::Level(level)));
            if let Ok(mut all) = self.samples.lock() {
                all.extend_from_slice(&chunk);
            }
        }
    }

    impl Capture {
        pub fn start(sink: SpeechSink) -> Result<Capture, String> {
            let stop = Arc::new(AtomicBool::new(false));
            let samples = Arc::new(Mutex::new(Vec::<f32>::new()));
            let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<(), String>>();
            let thread_stop = stop.clone();
            let thread_samples = samples.clone();
            let thread = std::thread::Builder::new()
                .name("flowship-capture".into())
                .spawn(move || {
                    let host = cpal::default_host();
                    let Some(device) = host.default_input_device() else {
                        let _ = ready_tx.send(Err("No microphone was found.".into()));
                        return;
                    };
                    let supported = match device.default_input_config() {
                        Ok(c) => c,
                        Err(e) => {
                            let _ = ready_tx.send(Err(format!("The microphone could not start: {e}")));
                            return;
                        }
                    };
                    let config = supported.config();
                    let processor = Arc::new(Mutex::new(Processor {
                        channels: usize::from(config.channels.max(1)),
                        resampler: Resampler::new(config.sample_rate.0),
                        meter: LevelMeter::new(SAMPLE_RATE),
                        live: false,
                        samples: thread_samples,
                        sink,
                    }));
                    let on_error = |e: cpal::StreamError| log::warn!("microphone stream error: {e}");
                    let p = processor.clone();
                    let stream = match supported.sample_format() {
                        cpal::SampleFormat::F32 => device.build_input_stream(
                            &config,
                            move |data: &[f32], _: &cpal::InputCallbackInfo| {
                                if let Ok(mut p) = p.lock() {
                                    p.feed(data);
                                }
                            },
                            on_error,
                            None,
                        ),
                        cpal::SampleFormat::I16 => device.build_input_stream(
                            &config,
                            move |data: &[i16], _: &cpal::InputCallbackInfo| {
                                let converted: Vec<f32> = data.iter().map(|s| f32::from(*s) / 32768.0).collect();
                                if let Ok(mut p) = p.lock() {
                                    p.feed(&converted);
                                }
                            },
                            on_error,
                            None,
                        ),
                        cpal::SampleFormat::U16 => device.build_input_stream(
                            &config,
                            move |data: &[u16], _: &cpal::InputCallbackInfo| {
                                let converted: Vec<f32> = data.iter().map(|s| (f32::from(*s) - 32768.0) / 32768.0).collect();
                                if let Ok(mut p) = p.lock() {
                                    p.feed(&converted);
                                }
                            },
                            on_error,
                            None,
                        ),
                        other => {
                            let _ = ready_tx.send(Err(format!("The microphone uses an unsupported format ({other:?}).")));
                            return;
                        }
                    };
                    let stream = match stream {
                        Ok(s) => s,
                        Err(e) => {
                            let _ = ready_tx.send(Err(format!("The microphone could not start: {e}")));
                            return;
                        }
                    };
                    if let Err(e) = stream.play() {
                        let _ = ready_tx.send(Err(format!("The microphone could not start: {e}")));
                        return;
                    }
                    let _ = ready_tx.send(Ok(()));
                    while !thread_stop.load(Ordering::SeqCst) {
                        std::thread::sleep(Duration::from_millis(20));
                    }
                    drop(stream);
                })
                .map_err(|e| format!("The microphone could not start: {e}"))?;
            match ready_rx.recv_timeout(Duration::from_secs(5)) {
                Ok(Ok(())) => Ok(Capture { stop, samples, thread: Some(thread) }),
                Ok(Err(e)) => {
                    let _ = thread.join();
                    Err(e)
                }
                Err(_) => {
                    stop.store(true, Ordering::SeqCst);
                    Err("The microphone did not start in time.".into())
                }
            }
        }

        /// Stops capture and returns everything recorded.
        pub fn finish(mut self) -> Vec<f32> {
            self.stop.store(true, Ordering::SeqCst);
            if let Some(t) = self.thread.take() {
                let _ = t.join();
            }
            match self.samples.lock() {
                Ok(mut s) => std::mem::take(&mut *s),
                Err(poisoned) => std::mem::take(&mut *poisoned.into_inner()),
            }
        }
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_codes_for_open_models() {
        assert_eq!(language_code("auto"), None);
        assert_eq!(language_code("en-US"), Some("en".into()));
        assert_eq!(language_code("pt_BR"), Some("pt".into()));
        assert_eq!(language_code(""), None);
    }

    #[test]
    fn transcripts_read_engine_results() {
        let t = transcript_from(&json!({ "text": " hello there ", "audioPath": "/a.wav", "durationMs": 1500, "locale": "en-US", "latencyMs": 80 }), "auto");
        assert_eq!(t.text, "hello there");
        assert_eq!(t.audio_path, Some(PathBuf::from("/a.wav")));
        assert_eq!(t.duration_ms, 1500);
        assert_eq!(t.locale, "en-US");
        assert_eq!(t.timing, None);
        let empty = transcript_from(&json!({}), "auto");
        assert_eq!(empty.locale, "auto");
    }

    #[test]
    fn engine_errors_become_plain_messages() {
        let e = EngineError::Remote { code: "permission_denied".into(), message: "x".into(), data: None };
        assert!(user_message(&e).starts_with("Microphone access is off"));
        assert!(!user_message(&EngineError::Timeout).contains('\u{2014}'));
    }

    #[test]
    fn the_chosen_engine_is_used_or_the_reason_is_given() {
        let dir = std::env::temp_dir().join(format!("flowship-speech-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        // Not downloaded: a clear error the bubble offers Download for, never another engine.
        match pick_backend(settings::PARAKEET_V2, &dir, None) {
            Err(SpeechError::ModelMissing { id, name }) if cfg!(feature = "open-asr") => {
                assert_eq!((id, name), (settings::PARAKEET_V2, "Parakeet TDT 0.6B v2"));
            }
            Err(SpeechError::User(m)) if !cfg!(feature = "open-asr") => assert!(m.contains("does not include")),
            other => panic!("{other:?}"),
        }
        assert_eq!(SpeechError::ModelMissing { id: settings::PARAKEET_V2, name: "Parakeet TDT 0.6B v2" }.to_string(), "Parakeet TDT 0.6B v2 is not downloaded yet.");
        // Downloaded (both files at full size): the open model.
        for f in crate::models::download_spec(settings::PARAKEET_V2).unwrap().files {
            std::fs::File::create(dir.join(f.path)).unwrap().set_len(f.size_bytes).unwrap();
        }
        if cfg!(feature = "open-asr") {
            assert_eq!(pick_backend(settings::PARAKEET_V2, &dir, None).unwrap(), Backend::Open(settings::PARAKEET_V2));
            // A model that did not load: Retry, not a switch.
            match pick_backend(settings::PARAKEET_V2, &dir, Some("bad file".into())) {
                Err(e @ SpeechError::ModelFailed { .. }) => assert!(e.to_string().starts_with("Parakeet TDT 0.6B v2 did not start.")),
                other => panic!("{other:?}"),
            }
        }
        // Apple speech only when chosen, and only on macOS.
        let apple = pick_backend(settings::APPLE_SPEECH, &dir, None);
        if cfg!(target_os = "macos") {
            assert_eq!(apple.unwrap(), Backend::Apple);
        } else {
            assert!(matches!(apple, Err(SpeechError::User(_))));
        }
        assert!(matches!(pick_backend("parakeet-9000", &dir, None), Err(SpeechError::User(_))));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn trimming_keeps_the_speech_and_a_margin() {
        assert_eq!(trim(Vec::new(), 32_000), None, "no speech");
        // One word in the middle of 4 s: a quarter second kept on each side.
        assert_eq!(trim(vec![(20_000, 30_000)], 64_000), Some((16_000, 34_000)));
        // Pauses between words stay; the margins stop at the ends of the recording.
        assert_eq!(trim(vec![(1_000, 5_000), (40_000, 62_000)], 64_000), Some((0, 64_000)));
        // Out-of-range or empty segments from the gate are ignored.
        assert_eq!(trim(vec![(-50, -10), (9_000, 9_000), (10_000, 12_000)], 16_000), Some((6_000, 16_000)));
    }

    #[test]
    fn the_level_gate_skips_silence_and_quiet_noise() {
        assert_eq!(level_range(&[]), None);
        assert_eq!(level_range(&vec![0.0; 32_000]), None, "digital silence");
        let quiet: Vec<f32> = (0..32_000).map(|i| if i % 2 == 0 { 0.001 } else { -0.001 }).collect();
        assert_eq!(level_range(&quiet), None, "-60 dBFS hiss");
        // Half a second of something loud after one second of silence.
        let mut clip = vec![0.0f32; 16_000];
        clip.extend((0..8_000).map(|i| (i as f32 * 0.05).sin() * 0.2));
        clip.extend(vec![0.0f32; 16_000]);
        assert_eq!(level_range(&clip), Some((12_000, 28_000)));
        // A click shorter than 60 ms is not speech.
        let mut click = vec![0.0f32; 16_000];
        click[8_000..8_400].iter_mut().for_each(|s| *s = 0.5);
        assert_eq!(level_range(&click), None);
    }

    #[test]
    fn language_mismatch_names_a_model_that_knows_the_language() {
        let m = language_message("Parakeet TDT 0.6B v2", "de");
        assert!(m.contains("(de)") && m.contains("Parakeet TDT 0.6B v3"), "{m}");
        assert!(language_message("Parakeet TDT 0.6B v3", "ja").contains("Whisper large-v3-turbo"));
    }

    /// Key release to text through FlowShip's real path for an open model: the
    /// Swift engine records a clip at 1x speed in place of the microphone (its
    /// test feed, FLOWSHIP_ENGINE_TEST_INPUT=1), the stop goes out the way Fn
    /// key-up sends it, and the model turns the saved file into text. Clips of
    /// about 2 s and 10 s are made with `say` (no sound plays). Needs a built
    /// engine (FLOWSHIP_ENGINE_PATH, or the dev build in binaries/) and the
    /// model in FlowShip's models folder (or FLOWSHIP_MODELS_DIR);
    /// FLOWSHIP_TEST_MODEL picks the model (Parakeet v2 by default).
    /// `cargo test -p flowship open_model_key_release_to_text -- --ignored --nocapture`
    #[cfg(all(target_os = "macos", feature = "open-asr"))]
    #[test]
    #[ignore]
    fn open_model_key_release_to_text() {
        // SAFETY: set before any thread of this test starts the engine.
        unsafe { std::env::set_var("FLOWSHIP_ENGINE_TEST_INPUT", "1") };
        let models_dir = std::env::var_os("FLOWSHIP_MODELS_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(std::env::var("HOME").unwrap()).join("Library/Application Support/FlowShip/models"));
        let model = match std::env::var("FLOWSHIP_TEST_MODEL").as_deref() {
            Ok("parakeet-tdt-0.6b-v3") => settings::PARAKEET_V3,
            Ok("whisper-large-v3-turbo") => settings::WHISPER_TURBO,
            _ => settings::PARAKEET_V2,
        };
        assert!(crate::models::ready_path(&models_dir, model).is_some(), "download {model} first");
        let dir = std::env::temp_dir().join(format!("flowship-latency-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let say = |name: &str, text: &str| -> (PathBuf, f64) {
            let aiff = dir.join(format!("{name}.aiff"));
            let wav = dir.join(format!("{name}.wav"));
            assert!(std::process::Command::new("say").args(["-v", "Samantha", "-o"]).arg(&aiff).arg(text).status().unwrap().success());
            assert!(
                std::process::Command::new("afconvert")
                    .args(["--no-filler", "-f", "WAVE", "-d", "LEI16@16000", "-c", "1"])
                    .arg(&aiff)
                    .arg(&wav)
                    .status()
                    .unwrap()
                    .success()
            );
            let secs = crate::audio::read_wav(&wav).unwrap().len() as f64 / 16_000.0;
            (wav, secs)
        };
        let clips = [
            say("short", "Send the draft to Marcus tonight."),
            say(
                "long",
                "Hi Priya, thanks for the notes from Tuesday. Could you move the design review to Friday afternoon and send the updated slides to the whole team? I will book the big room on the third floor for all of us.",
            ),
        ];
        let work = dir.clone();
        tauri::async_runtime::block_on(async move {
            let dir = work;
            let engine = Engine::start(dir.clone());
            let sink: SpeechSink = Arc::new(|_| {});
            let speech = Speech::new(engine.clone(), models_dir.clone(), dir.clone(), sink);
            let options = || StartOptions { locale: "auto".into(), contextual_strings: vec!["Priya".into(), "Marcus".into()], partials: false, sounds: false };
            // What FlowShip does at start: load and warm up the chosen model.
            let t = Instant::now();
            speech.reload(model).await.expect("the model loads");
            println!("{model}: loaded and warmed up in {} ms", t.elapsed().as_millis());
            for (path, secs) in &clips {
                speech.set_test_input(Some(path.clone()));
                let mut times = Vec::new();
                for i in 0..6 {
                    let rec = speech.start(Backend::Open(model), options()).await.expect("recording starts");
                    // Release about a tenth of a second after the last word, as people do.
                    tokio::time::sleep(Duration::from_secs_f64(*secs) + Duration::from_millis(120)).await;
                    let t = Instant::now();
                    let out = speech.stop(&rec).await.expect("text");
                    let ms = t.elapsed().as_secs_f64() * 1000.0;
                    let timing = out.timing.unwrap_or_default();
                    println!(
                        "{secs:.1} s clip, dictation {}: key release to text {ms:.0} ms (recorder {} ms, read {} ms, gate {} ms, model {} ms on {} ms kept): {}",
                        i + 1,
                        timing.recorder_ms,
                        timing.read_ms,
                        timing.gate_ms,
                        timing.model_ms,
                        timing.kept_ms,
                        out.text
                    );
                    assert!(!out.text.is_empty(), "the model heard the clip");
                    if let Some(p) = out.audio_path {
                        let _ = std::fs::remove_file(p);
                    }
                    times.push(ms);
                }
                let warm = &times[1..];
                println!(
                    "{secs:.1} s clip: first {:.0} ms; warm mean {:.0} ms, max {:.0} ms",
                    times[0],
                    warm.iter().sum::<f64>() / warm.len() as f64,
                    warm.iter().cloned().fold(0.0, f64::max)
                );
            }
            // A model that is not loaded when the key goes down (just downloaded, or just chosen): it loads while the person speaks.
            speech.open.unload(None);
            let (path, secs) = &clips[0];
            speech.set_test_input(Some(path.clone()));
            let rec = speech.start(Backend::Open(model), options()).await.unwrap();
            tokio::time::sleep(Duration::from_secs_f64(*secs) + Duration::from_millis(120)).await;
            let t = Instant::now();
            let out = speech.stop(&rec).await.unwrap();
            println!("{secs:.1} s clip with the model loading from key-down: key release to text {} ms: {}", t.elapsed().as_millis(), out.text);
            engine.shutdown();
            speech.shutdown();
        });
        std::fs::remove_dir_all(&dir).ok();
    }
}
