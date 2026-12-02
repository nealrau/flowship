//! Where dictated words come from. Dictation calls `Speech` and does not care
//! which recognizer runs:
//!
//! * `Backend::Apple` (macOS): the Swift engine records and runs Apple's
//!   on-device speech, streaming partial words.
//! * `Backend::OpenModel` (feature `open-asr`): an open model (Parakeet) run by
//!   transcribe-cpp. On macOS the engine records in "record-only" mode and the
//!   saved WAV is transcribed here; on Windows audio is captured with cpal.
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
    OpenModel,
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
    pub latency_ms: u64,
}

#[derive(Clone, Debug, thiserror::Error)]
pub enum SpeechError {
    /// A calm message for the bubble.
    #[error("{0}")]
    User(String),
    /// Recognition failed; the audio is kept for a retry when possible.
    #[error("{message}")]
    Recognition { message: String, audio_path: Option<PathBuf> },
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
        "locale_unsupported" => "Apple speech does not support this language. Choose another language or the Parakeet model.",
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
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    match m.lock() {
        Ok(g) => g,
        Err(poisoned) => poisoned.into_inner(),
    }
}

/// ISO language code for transcribe-cpp: "en-US" gives "en"; "auto" gives None.
pub fn language_code(locale: &str) -> Option<String> {
    let l = locale.trim();
    if l.is_empty() || l.eq_ignore_ascii_case("auto") {
        return None;
    }
    l.split(['-', '_']).next().map(|s| s.to_ascii_lowercase()).filter(|s| !s.is_empty())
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
        });
        let pump = speech.clone();
        tauri::async_runtime::spawn(async move { pump.pump_engine_events().await });
        speech
    }

    /// Picks the backend for the `speechEngine` setting, falling back to what is installed.
    pub fn backend_for(&self, engine_id: &str) -> Result<Backend, SpeechError> {
        let open_ready = cfg!(feature = "open-asr") && crate::models::ready_path(&self.models_dir, settings::PARAKEET).is_some();
        let apple = cfg!(target_os = "macos");
        if engine_id == settings::PARAKEET && open_ready {
            return Ok(Backend::OpenModel);
        }
        if apple {
            if engine_id == settings::PARAKEET {
                log::info!("the open speech model is not ready; using Apple speech");
            }
            return Ok(Backend::Apple);
        }
        if open_ready {
            return Ok(Backend::OpenModel);
        }
        Err(SpeechError::User("Download a speech model in FlowShip settings first.".into()))
    }

    /// Loads the selected model ahead of the first dictation.
    pub fn prewarm(&self, engine_id: &str, locale: &str, llm: bool) {
        match self.backend_for(engine_id) {
            Ok(Backend::Apple) => {
                self.engine.fire(
                    "prewarm",
                    json!({ "speech": true, "llm": llm, "sounds": true, "locale": locale, "transcriber": "hybrid" }),
                    Duration::from_secs(60),
                );
            }
            Ok(Backend::OpenModel) => {
                #[cfg(feature = "open-asr")]
                if let Some(path) = crate::models::ready_path(&self.models_dir, settings::PARAKEET) {
                    let open = self.open.clone();
                    tauri::async_runtime::spawn_blocking(move || open.prewarm(&path));
                }
                if cfg!(target_os = "macos") {
                    self.engine.fire("prewarm", json!({ "speech": false, "llm": llm, "sounds": true }), Duration::from_secs(60));
                }
            }
            Err(_) => {}
        }
    }

    pub async fn start(&self, backend: Backend, opts: StartOptions) -> Result<Recording, SpeechError> {
        let id = match backend {
            Backend::Apple => self.start_engine(&opts, "apple").await?,
            Backend::OpenModel => self.start_open(&opts).await?,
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
        let params = json!({
            "locale": opts.locale,
            "contextualStrings": if engine == "apple" { opts.contextual_strings.clone() } else { Vec::new() },
            "partials": opts.partials && engine == "apple",
            "sounds": false,
            "engine": engine,
            "transcriber": "hybrid",
        });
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
            Backend::OpenModel => self.stop_open(rec).await,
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
    async fn stop_open(&self, rec: &Recording) -> Result<Transcript, SpeechError> {
        let samples = self.finish_capture(&rec.id).await?;
        let path = self.audio_dir.join(format!("{}.wav", rec.id));
        let write_path = path.clone();
        let to_write = samples.clone();
        let saved = tauri::async_runtime::spawn_blocking(move || crate::audio::write_wav(&write_path, &to_write)).await;
        let audio_path = matches!(saved, Ok(Ok(()))).then_some(path);
        let duration_ms = crate::audio::duration_ms(samples.len());
        let started = Instant::now();
        let text = self.run_open_model(samples, &rec.locale).await.map_err(|message| SpeechError::Recognition { message, audio_path: audio_path.clone() })?;
        Ok(Transcript { text, audio_path, duration_ms, locale: rec.locale.clone(), latency_ms: started.elapsed().as_millis() as u64 })
    }

    #[cfg(not(all(target_os = "windows", feature = "open-asr")))]
    async fn stop_open(&self, rec: &Recording) -> Result<Transcript, SpeechError> {
        let recorded = self.stop_apple(rec).await?;
        let Some(path) = recorded.audio_path.clone() else {
            return Err(SpeechError::User("The recording was not saved.".into()));
        };
        let started = Instant::now();
        let mut out = self.transcribe_open_file(&path, &rec.locale).await?;
        out.latency_ms = started.elapsed().as_millis() as u64;
        out.duration_ms = recorded.duration_ms.max(out.duration_ms);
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
        if rec.backend == Backend::OpenModel {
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
            Backend::OpenModel => self.transcribe_open_file(path, locale).await,
        }
    }

    async fn transcribe_open_file(&self, path: &Path, locale: &str) -> Result<Transcript, SpeechError> {
        let read_path = path.to_path_buf();
        let samples = tauri::async_runtime::spawn_blocking(move || crate::audio::read_wav(&read_path))
            .await
            .map_err(|_| SpeechError::User("The recording could not be read.".into()))?
            .map_err(|message| SpeechError::Recognition { message, audio_path: Some(path.to_path_buf()) })?;
        let duration_ms = crate::audio::duration_ms(samples.len());
        let text = self.run_open_model(samples, locale).await.map_err(|message| SpeechError::Recognition { message, audio_path: Some(path.to_path_buf()) })?;
        Ok(Transcript { text, audio_path: Some(path.to_path_buf()), duration_ms, locale: locale.to_string(), latency_ms: 0 })
    }

    #[cfg(feature = "open-asr")]
    async fn run_open_model(&self, samples: Vec<f32>, locale: &str) -> Result<String, String> {
        let Some(model_path) = crate::models::ready_path(&self.models_dir, settings::PARAKEET) else {
            return Err("The open speech model is not downloaded.".into());
        };
        let open = self.open.clone();
        let language = language_code(locale);
        tauri::async_runtime::spawn_blocking(move || open.transcribe(&model_path, &samples, language))
            .await
            .map_err(|_| "Speech recognition stopped unexpectedly.".to_string())?
    }

    #[cfg(not(feature = "open-asr"))]
    async fn run_open_model(&self, _samples: Vec<f32>, _locale: &str) -> Result<String, String> {
        Err("This build of FlowShip does not include open speech models.".into())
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
    }
}

/* ------------------------------------------------------------ open models */

#[cfg(feature = "open-asr")]
mod open_asr {
    use std::path::{Path, PathBuf};
    use std::sync::{Arc, Mutex};

    /// Keeps the last loaded model in memory (memory-mapped weights) so each
    /// dictation only pays for a session, not a model load.
    #[derive(Clone, Default)]
    pub struct OpenAsr {
        cache: Arc<Mutex<Option<(PathBuf, transcribe_cpp::Model)>>>,
    }

    impl OpenAsr {
        fn model(&self, path: &Path) -> Result<transcribe_cpp::Model, String> {
            let mut cache = match self.cache.lock() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            if let Some((p, m)) = cache.as_ref()
                && p == path
            {
                return Ok(m.clone());
            }
            let started = std::time::Instant::now();
            let model = transcribe_cpp::Model::load(path).map_err(|e| format!("The speech model could not be loaded: {e}"))?;
            log::info!("open speech model loaded in {} ms", started.elapsed().as_millis());
            *cache = Some((path.to_path_buf(), model.clone()));
            Ok(model)
        }

        pub fn prewarm(&self, path: &Path) {
            if let Err(e) = self.model(path) {
                log::warn!("{e}");
            }
        }

        pub fn transcribe(&self, path: &Path, samples: &[f32], language: Option<String>) -> Result<String, String> {
            if samples.is_empty() {
                return Ok(String::new());
            }
            let model = self.model(path)?;
            let mut session = model.session().map_err(|e| format!("The speech model could not start: {e}"))?;
            let options = transcribe_cpp::RunOptions { language, ..Default::default() };
            let out = session.run(samples, &options).map_err(|e| format!("Speech recognition failed: {e}"))?;
            Ok(out.text.trim().to_string())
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
        let empty = transcript_from(&json!({}), "auto");
        assert_eq!(empty.locale, "auto");
    }

    #[test]
    fn engine_errors_become_plain_messages() {
        let e = EngineError::Remote { code: "permission_denied".into(), message: "x".into(), data: None };
        assert!(user_message(&e).starts_with("Microphone access is off"));
        assert!(!user_message(&EngineError::Timeout).contains('\u{2014}'));
    }
}
