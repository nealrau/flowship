//! Device setup: from a device's specifications and the user's preference to models and settings (ideas 10 and 11). Owner: builder-device.
//! See docs/flow-upgrade/contracts.md. Standard library only, like the rest of this crate.
//!
//! Three inputs make a profile: the specifications (`Specs`: system, chip,
//! memory, cores, graphics, video memory, power source, free disk), the user's
//! preference (`Preference`: quality, balanced, battery) and what language the
//! speech model must cover (`SpeechNeed`). The profile (`Profile`) says which
//! models run, how big a context the language model keeps and how big one
//! request may be, which voice speaks, what loads at launch, when idle models
//! close, how much the interface animates, how the wake listener should run,
//! and how many Buddies may work at once.
//!
//! The rule of every profile: nothing is switched off. A lighter device gets
//! lighter models and settings, never a missing function. `Profile::functions`
//! checks each function against what the product has (a speech model that
//! covers the language, a voice engine that exists on the system, weights that
//! fit in memory, a wake listener, Buddies), and the tests run it for every
//! device fixture and every preference.
//!
//! Before the user has chosen, `unchosen` gives the profile FlowShip had before
//! this setup existed (D73, D74, D80, D86): upgrading changes nothing until the
//! user chooses.
//!
//! A request is never refused for the profile's size limit (`request_max`). A
//! request over it is run alone: the worker lets go of the kept context, runs the
//! request in a context made for it, up to the worker's own limit of 16,384
//! tokens, and takes the kept context back. The memory of that moment is
//! `long_peak_mb`, held to a share of its own (`long_budget_mb`), because a
//! lighter device holds more for those few seconds than its everyday share, and
//! is slower with a long text, but the function works.
//!
//! Where a number is measured, the comment names the decision or the
//! benchmark (D74, D73, D80, D86, docs/benchmarks.md). Where it is an
//! estimate, the comment says "estimate". The estimates are: the app's own
//! memory (with its web views), the wake listener's memory, the small model's
//! cost per context token (scaled from the measured large one), the memory of
//! speech weights that the system maps but the process does not count, how
//! long each preference lets models idle (except where D73 and D80 measured
//! one), the memory shares, and every timing of the gated wake listener.

use std::time::Duration;

/// The operating system.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum System {
    MacOs,
    Windows,
}

/// The graphics the models can use. Only the first two run a language model
/// at a useful speed (llama.cpp on Metal or on a discrete GPU).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Graphics {
    /// Apple silicon: the GPU shares the memory (Metal).
    Apple,
    /// A discrete graphics card.
    Dedicated,
    /// Graphics built into the processor.
    Integrated,
    /// No graphics adapter the models can use.
    None,
}

impl Graphics {
    /// The models can run on the graphics rather than on the processor alone.
    pub fn runs_models(self) -> bool {
        matches!(self, Graphics::Apple | Graphics::Dedicated)
    }

    /// The best of the adapter names Windows lists (`Win32_VideoController`).
    /// A name that is not recognised counts as integrated graphics; a basic
    /// display driver or no adapter at all counts as none. "Radeon RX 7600" is
    /// a card, "Radeon RX Vega 10 Graphics" and "Radeon 780M Graphics" are
    /// chips built into the processor.
    pub fn from_adapters(names: &[&str]) -> Graphics {
        let mut best = Graphics::None;
        for name in names {
            let n = name.to_ascii_lowercase().replace("(tm)", "").replace("(r)", "");
            let found = if n.contains("basic render") || n.contains("basic display") || n.contains("remote") || n.contains("hyper-v") || n.contains("virtual") {
                Graphics::None
            } else if n.contains("nvidia")
                || n.contains("geforce")
                || n.contains(" rtx")
                || n.contains(" gtx")
                || n.contains("quadro")
                || n.split("radeon rx ").nth(1).is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
                || n.contains("radeon pro")
                || n.split("arc a").nth(1).is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
            {
                Graphics::Dedicated
            } else {
                Graphics::Integrated
            };
            best = match (best, found) {
                (Graphics::Dedicated, _) | (_, Graphics::Dedicated) => Graphics::Dedicated,
                (Graphics::Integrated, _) | (_, Graphics::Integrated) => Graphics::Integrated,
                _ => Graphics::None,
            };
        }
        best
    }
}

/// Where the computer gets its power right now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Power {
    Plugged,
    Battery,
    Unknown,
}

impl Power {
    /// From `pmset -g batt`: "Now drawing from 'Battery Power'" or "'AC Power'".
    pub fn from_pmset(text: &str) -> Power {
        let first = text.lines().next().unwrap_or("");
        if first.contains("Battery Power") {
            Power::Battery
        } else if first.contains("AC Power") {
            Power::Plugged
        } else {
            Power::Unknown
        }
    }

    /// From Windows' `PowerLineStatus`: "Online" (plugged in) or "Offline" (on battery).
    pub fn from_line_status(text: &str) -> Power {
        match text.trim().to_ascii_lowercase().as_str() {
            "online" => Power::Plugged,
            "offline" => Power::Battery,
            _ => Power::Unknown,
        }
    }
}

/// What FlowShip read about this computer. Zero means "could not read".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Specs {
    pub system: System,
    /// "Apple M6", "Apple A18 Pro", "Intel(R) Core(TM) i7".
    pub chip: String,
    pub memory_gb: u32,
    /// Logical cores.
    pub cores: u32,
    pub graphics: Graphics,
    /// Memory on a discrete graphics card, in GB (0 when unknown or when the graphics share the main memory).
    pub video_memory_gb: u32,
    pub power: Power,
    /// Free space where the models are kept.
    pub free_disk_gb: u32,
}

/// Memory assumed when it could not be read (D80: unknown memory gets the better model).
const ASSUMED_MEMORY_GB: u32 = 16;
/// Free disk left after the downloads, so the computer is not filled to the brim.
const DISK_MARGIN_MB: u32 = 2_048;
/// D80: below this much memory the smaller language model runs.
pub const LARGE_MODEL_GB: u32 = 12;
/// A graphics card needs this much memory of its own for the small language model and its context (estimate).
const SMALL_MODEL_VIDEO_GB: u32 = 2;
/// And this much for the large one: 2.4 GB of weights and a context (estimate).
const LARGE_MODEL_VIDEO_GB: u32 = 4;

impl Specs {
    pub fn memory_mb(&self) -> u32 {
        (if self.memory_gb == 0 { ASSUMED_MEMORY_GB } else { self.memory_gb }) * 1024
    }

    /// Less memory than the large language model needs (D80).
    pub fn is_small(&self) -> bool {
        self.memory_mb() < LARGE_MODEL_GB * 1024
    }

    /// The small language model runs on the graphics, not the processor alone.
    pub fn gpu_runs_small_model(&self) -> bool {
        match self.graphics {
            Graphics::Apple => true,
            Graphics::Dedicated => self.video_memory_gb == 0 || self.video_memory_gb >= SMALL_MODEL_VIDEO_GB,
            _ => false,
        }
    }

    /// The large language model runs on the graphics.
    pub fn gpu_runs_large_model(&self) -> bool {
        match self.graphics {
            Graphics::Apple => true,
            Graphics::Dedicated => self.video_memory_gb == 0 || self.video_memory_gb >= LARGE_MODEL_VIDEO_GB,
            _ => false,
        }
    }
}

/// How the user wants this computer to perform while FlowShip runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preference {
    /// The best this device can run, with models kept ready and loaded longer.
    Quality,
    /// Good models with room left for other apps.
    Balanced,
    /// The lightest setup: least memory and power.
    Battery,
}

impl Preference {
    pub const ALL: [Preference; 3] = [Preference::Quality, Preference::Balanced, Preference::Battery];

    /// The id the settings file and the interface use.
    pub fn id(self) -> &'static str {
        match self {
            Preference::Quality => "quality",
            Preference::Balanced => "balanced",
            Preference::Battery => "battery",
        }
    }

    pub fn from_id(id: &str) -> Option<Preference> {
        Preference::ALL.into_iter().find(|p| p.id() == id)
    }

    /// The share of the computer's memory FlowShip's models may fill with
    /// everything loaded at once: half, two fifths, about a third (estimates;
    /// the rest is for the system and the user's other apps).
    fn budget_percent(self) -> u32 {
        match self {
            Preference::Quality => 50,
            Preference::Balanced => 40,
            Preference::Battery => 35,
        }
    }
}

/// The preference to suggest first. No usable graphics means the processor
/// does the model work, so battery; plenty of memory and graphics means quality.
pub fn recommended_preference(specs: &Specs) -> Preference {
    if !specs.gpu_runs_small_model() {
        Preference::Battery
    } else if specs.memory_gb >= 24 {
        Preference::Quality
    } else {
        Preference::Balanced
    }
}

/// What language the speech model has to understand (from the system's languages, D74).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpeechNeed {
    English,
    /// One of the 25 languages Parakeet v3 covers.
    European,
    /// Any other language: only Whisper covers it.
    Other,
}

/// The open speech models (docs/benchmarks.md).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpeechModel {
    ParakeetV2,
    ParakeetV3,
    WhisperTurbo,
}

impl SpeechModel {
    /// The id in `models.rs`.
    pub fn id(self) -> &'static str {
        match self {
            SpeechModel::ParakeetV2 => "parakeet-tdt-0.6b-v2",
            SpeechModel::ParakeetV3 => "parakeet-tdt-0.6b-v3",
            SpeechModel::WhisperTurbo => "whisper-large-v3-turbo",
        }
    }

    /// The model for an id of `models.rs`.
    pub fn from_id(id: &str) -> Option<SpeechModel> {
        [SpeechModel::ParakeetV2, SpeechModel::ParakeetV3, SpeechModel::WhisperTurbo].into_iter().find(|m| m.id() == id)
    }

    /// The language this model can transcribe (its model card): v2 English only, v3 English and the
    /// 25 European languages, Whisper about 100.
    pub fn covers(self, need: SpeechNeed) -> bool {
        match self {
            SpeechModel::ParakeetV2 => need == SpeechNeed::English,
            SpeechModel::ParakeetV3 => need != SpeechNeed::Other,
            SpeechModel::WhisperTurbo => true,
        }
    }

    /// The need this model is the one for.
    pub fn need(self) -> SpeechNeed {
        match self {
            SpeechModel::ParakeetV2 => SpeechNeed::English,
            SpeechModel::ParakeetV3 => SpeechNeed::European,
            SpeechModel::WhisperTurbo => SpeechNeed::Other,
        }
    }

    /// The download in MB: the model file (475, 485 and 536 million bytes,
    /// D74) and the 1.2 MB voice gate.
    pub fn download_mb(self) -> u32 {
        match self {
            SpeechModel::ParakeetV2 => 455,
            SpeechModel::ParakeetV3 => 464,
            SpeechModel::WhisperTurbo => 513,
        }
    }

    /// Memory while loaded, in MB. Measured on Metal: the footprint after
    /// loading peaks at 174, 233 and 187 MB (docs/benchmarks.md). The
    /// estimate adds the model file, because the system maps the weights and
    /// the process does not count them but the computer still holds them.
    pub fn loaded_mb(self) -> u32 {
        let measured = match self {
            SpeechModel::ParakeetV2 => 174,
            SpeechModel::ParakeetV3 => 233,
            SpeechModel::WhisperTurbo => 187,
        };
        measured + self.download_mb()
    }
}

/// The speech model for a language (D74): Parakeet v2 for English, v3 for the
/// 25 European languages, Whisper for the rest. The profile never trades
/// accuracy for memory here: no lighter open model is pinned, and the three
/// differ by under 70 MB.
pub fn speech_model_for(need: SpeechNeed) -> SpeechModel {
    match need {
        SpeechNeed::English => SpeechModel::ParakeetV2,
        SpeechNeed::European => SpeechModel::ParakeetV3,
        SpeechNeed::Other => SpeechModel::WhisperTurbo,
    }
}

/// Flow's own language model (D80).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LanguageModel {
    /// Qwen3 1.7B, 1.1 GB.
    Qwen3Small,
    /// Qwen3 4B Instruct 2507, 2.5 GB.
    Qwen3Large,
}

impl LanguageModel {
    /// The id in `models.rs` and in the `polishModel` setting.
    pub fn id(self) -> &'static str {
        match self {
            LanguageModel::Qwen3Small => "qwen3-1.7b",
            LanguageModel::Qwen3Large => "qwen3-4b-instruct-2507",
        }
    }

    /// The download in MB (1,107 and 2,497 million bytes).
    pub fn download_mb(self) -> u32 {
        match self {
            LanguageModel::Qwen3Small => 1_056,
            LanguageModel::Qwen3Large => 2_382,
        }
    }

    /// Cost of one token of context, in KB. The large model's 158 KB is measured
    /// (D86: a 2,048-token context took the worker from 130 to 446 MB, working
    /// buffers included). The small model's 123 KB is an estimate: its keys and
    /// values are 112 KB per token (28 layers, 8 heads of 128, 16 bits), against
    /// the large one's 144, and the same working buffers are added.
    pub fn kv_kb_per_token(self) -> u32 {
        match self {
            LanguageModel::Qwen3Small => 123,
            LanguageModel::Qwen3Large => 158,
        }
    }

    /// The worker's own footprint with the model loaded and no context (D86: 130 MB).
    const RUNTIME_MB: u32 = 130;

    /// The weights and the worker, in MB. The weights count in full for the same
    /// reason as the speech model's.
    pub fn base_mb(self) -> u32 {
        self.download_mb() + Self::RUNTIME_MB
    }

    /// The memory of a context of `tokens`, in MB.
    pub fn context_mb(self, tokens: u32) -> u32 {
        (u64::from(tokens) * u64::from(self.kv_kb_per_token()) / 1024) as u32
    }
}

/// The language model Flow had before the setup existed: the large one for 12 GB or more, or when memory is unknown (D80).
pub fn language_model_by_memory(specs: &Specs) -> LanguageModel {
    if specs.memory_gb == 0 || specs.memory_gb >= LARGE_MODEL_GB { LanguageModel::Qwen3Large } else { LanguageModel::Qwen3Small }
}

/// How Flow's voice is made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VoiceEngine {
    /// The Phonon 31M voices in a worker of their own (D70, D73): five voices, 66 MB download.
    Phonon,
    /// The system's own voice: nothing to download, no memory in the app. FlowShip
    /// uses it on macOS (the Swift helper); the Windows voice is not wired yet.
    System,
}

impl VoiceEngine {
    /// The worker's memory after a few replies in a few voices, in MB (D73: 315 to 336).
    pub fn loaded_mb(self) -> u32 {
        match self {
            VoiceEngine::Phonon => 340,
            VoiceEngine::System => 0,
        }
    }

    pub fn download_mb(self) -> u32 {
        match self {
            VoiceEngine::Phonon => 66,
            VoiceEngine::System => 0,
        }
    }

    /// This engine exists on the system.
    pub fn exists_on(self, system: System) -> bool {
        match self {
            VoiceEngine::Phonon => true,
            VoiceEngine::System => system == System::MacOs,
        }
    }
}

/// How much the interface moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Animation {
    Full,
    /// Everything stands still (the page's `data-motion="off"` switch).
    Reduced,
}

/// How the always-on wake listener should run (idea 1). It is on in every profile.
/// The listener follows it for every piece it hears: the app reads it through
/// `crate::device::wake_listening`, and the rule is `listen::recognizer_may_start`
/// (check 10.4). On every device the recognizer runs once per utterance, after the
/// speaker stopped (0.7 s of quiet, `listen::END_SILENCE_MS`), and never on audio the
/// voice gate called quiet; the two ways differ in when it may start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WakeListening {
    /// The recognizer starts on any speech the voice gate hears, however short, and on
    /// every piece when no voice gate model is loaded.
    Continuous,
    /// The voice gate must hear 0.3 s of speech before the recognizer starts
    /// (`listen::GATE_MIN_SPEECH_MS`), so a click or a cough does not start it, and the
    /// recognizer never runs without a gate: when the gate model is not loaded, a plain
    /// loudness gate decides (`listen::loud_ranges`). It is not running while nobody
    /// talks, which is where the saving is (the numbers are estimates).
    Gated,
    /// Never produced by a profile; it is here so a profile that switched the
    /// listener off would be caught by `Profile::functions`.
    Off,
}

/// What a profile keeps working. Every one is on in every profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Function {
    Dictation,
    /// Medium cleanup, voice edits and Agent planning without a key (the on-device model).
    OnDeviceModel,
    SpokenReplies,
    WakeWord,
    Buddies,
}

impl Function {
    pub const ALL: [Function; 5] = [Function::Dictation, Function::OnDeviceModel, Function::SpokenReplies, Function::WakeWord, Function::Buddies];
}

/// The smallest kept context that holds the polish instructions (about 700
/// tokens, D86), the answer's room and a short dictation.
pub const MIN_CONTEXT_TOKENS: u32 = 1_024;
/// The largest context one request may take (the worker's own limit, `flowship_llm::MAX_REQUEST_TOKENS`; a test keeps them equal).
pub const MAX_REQUEST_TOKENS: u32 = 16_384;
/// The share of the computer's memory FlowShip's models may fill, in percent, while a request over the
/// profile's limit runs alone (the kept context is let go first). It lasts as long as that request,
/// a few seconds to a minute; the system and the user's other apps keep the other 40 percent (estimate).
const LONG_BUDGET_PERCENT: u32 = 60;
/// Fewest Buddies any profile allows, so a lighter device still has them.
pub const MIN_BUDDIES: usize = 2;
/// Most Buddies any profile allows.
pub const MAX_BUDDIES: usize = 5;

/// Memory FlowShip itself holds besides its models, in MB: its own process and
/// the web views of its windows (estimate: a web view process of an app like
/// this takes 50 to 260 MB here, and FlowShip has a main window, a bubble and an
/// overlay; not measured on FlowShip, which was not running when this was written).
const APP_MB: u32 = 400;
/// The wake listener: microphone buffers and the voice gate (estimate; the speech
/// model it uses is the one dictation already loaded).
const WAKE_MB: u32 = 30;

/// What a device and a preference make.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Profile {
    pub preference: Preference,
    /// The user chose this preference. False for the profile FlowShip had before the setup (`unchosen`).
    pub chosen: bool,
    pub speech: SpeechModel,
    pub language: LanguageModel,
    /// The language model's kept context: the tokens it starts with and the most it grows to.
    pub context_start: u32,
    pub context_max: u32,
    /// The most tokens a request may take beside the kept context (or in its place, when `release_kept`).
    /// A request over it is not refused: it runs alone, up to `MAX_REQUEST_TOKENS` (`long_peak_mb`).
    pub request_max: u32,
    /// The kept context is let go while a request with a context of its own runs, so the two never sit in memory together.
    pub release_kept: bool,
    pub voice: VoiceEngine,
    /// Load the speech model and warm up its GPU kernels at launch, so the first dictation is not slow.
    pub warm_speech_at_launch: bool,
    /// Load the language model at launch (otherwise on first use).
    pub warm_language_at_launch: bool,
    /// The language model's worker closes after this long without a request (D80: five minutes for balanced).
    pub language_idle: Duration,
    /// The voice worker closes after this long without a reply (D73: 90 s for balanced).
    pub voice_idle: Duration,
    /// The speech model is never unloaded when idle: dropping it gives back 30 to 50 MB
    /// and the next load takes 30 ms, so it is not worth a stall (D74).
    pub speech_idle: Option<Duration>,
    pub animation: Animation,
    pub wake: WakeListening,
    pub buddy_limit: usize,
    /// The models run on the processor alone.
    pub processor_only: bool,
    /// What the three models and the voice download, in MB.
    pub download_mb: u32,
    /// Memory with every model loaded at once, in MB, with a request of `request_max` tokens running beside the kept context.
    pub peak_mb: u32,
    /// Memory left after the idle closings, in MB: the app, the speech model and the wake listener.
    pub resting_mb: u32,
    /// What this device and preference allow for `peak_mb`.
    pub budget_mb: u32,
    /// Memory with every model loaded and a request of the worker's own limit (`MAX_REQUEST_TOKENS`) running alone, the kept context let go.
    pub long_peak_mb: u32,
    /// What this device allows for `long_peak_mb`: `LONG_BUDGET_PERCENT` of its memory.
    pub long_budget_mb: u32,
    /// `peak_mb` is within `budget_mb` and `long_peak_mb` within `long_budget_mb`. False only on a device below
    /// the minimum FlowShip is built for, and for `unchosen` on a small one.
    pub fits: bool,
}

/// What each part of a profile holds in memory with everything loaded, in MB.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MemoryParts {
    pub app: u32,
    pub speech: u32,
    /// The language model's weights and worker.
    pub language: u32,
    /// The kept context at its largest.
    pub kept: u32,
    /// The context of a request that does not use the kept one, at its largest.
    pub request: u32,
    pub voice: u32,
    pub wake: u32,
}

impl MemoryParts {
    pub fn total(&self) -> u32 {
        self.app + self.speech + self.language + self.kept + self.request + self.voice + self.wake
    }
}

fn parts(speech: SpeechModel, language: LanguageModel, context_max: u32, request_max: u32, release_kept: bool, voice: VoiceEngine) -> MemoryParts {
    // With the kept context released, the two share the room of the larger one.
    let (kept, request) = if release_kept { (language.context_mb(context_max.max(request_max)), 0) } else { (language.context_mb(context_max), language.context_mb(request_max)) };
    MemoryParts { app: APP_MB, speech: speech.loaded_mb(), language: language.base_mb(), kept, request, voice: voice.loaded_mb(), wake: WAKE_MB }
}

/// The memory with every model loaded and one request of `tokens` running alone, the kept context let go.
fn alone_mb(speech: SpeechModel, language: LanguageModel, voice: VoiceEngine, tokens: u32) -> u32 {
    APP_MB + speech.loaded_mb() + language.base_mb() + language.context_mb(tokens) + voice.loaded_mb() + WAKE_MB
}

impl Profile {
    /// What FlowShip keeps working under this profile on `specs` for a user who speaks `need`, each with
    /// whether it works. Each is checked against what the product has, not against the profile's own values.
    pub fn functions(&self, specs: &Specs, need: SpeechNeed) -> [(Function, bool); 5] {
        let weights_mb = self.speech.loaded_mb() + self.language.base_mb();
        [
            // A speech model that understands the language the user speaks.
            (Function::Dictation, self.speech.covers(need)),
            // The model fits in memory with room for the system, the kept context holds the polish
            // instructions, and the worker stays open long enough to answer.
            (
                Function::OnDeviceModel,
                weights_mb < specs.memory_mb()
                    && self.context_start >= MIN_CONTEXT_TOKENS
                    && self.context_max >= self.context_start
                    && self.request_max >= self.context_max
                    && !self.language_idle.is_zero(),
            ),
            // The voice engine exists on this system.
            (Function::SpokenReplies, self.voice.exists_on(specs.system)),
            (Function::WakeWord, self.wake != WakeListening::Off),
            (Function::Buddies, self.buddy_limit >= MIN_BUDDIES),
        ]
    }

    /// Every function works.
    pub fn keeps_every_function(&self, specs: &Specs, need: SpeechNeed) -> bool {
        self.functions(specs, need).iter().all(|(_, on)| *on)
    }

    /// The memory of each part with everything loaded.
    pub fn memory_parts(&self) -> MemoryParts {
        parts(self.speech, self.language, self.context_max, self.request_max, self.release_kept, self.voice)
    }

    /// The memory with every model loaded while a request of `tokens` runs: beside the kept context (or in its
    /// place, on a light device) up to `request_max`, alone above it.
    pub fn request_mb(&self, tokens: u32) -> u32 {
        if tokens > self.request_max {
            alone_mb(self.speech, self.language, self.voice, tokens)
        } else {
            parts(self.speech, self.language, self.context_max, tokens, self.release_kept, self.voice).total()
        }
    }

    /// What the device allows for `request_mb(tokens)`: the everyday share up to `request_max`, the long one above it.
    pub fn budget_for(&self, tokens: u32) -> u32 {
        if tokens > self.request_max { self.long_budget_mb } else { self.budget_mb }
    }

    /// What this profile downloads on `system`, by the id in `models.rs`, each with the function that waits for it:
    /// the speech model (its voice gate comes with it), Flow's language model where it runs (macOS: the Windows
    /// worker does not exist yet), and the Phonon voices when they are the voice. The system voice and the helper
    /// programs come with the system and the app. The setup fetches all of these in one pass (idea 11).
    pub fn downloads(&self, system: System) -> Vec<(&'static str, Function)> {
        let mut out = vec![(self.speech.id(), Function::Dictation)];
        if system == System::MacOs {
            out.push((self.language.id(), Function::OnDeviceModel));
        }
        if self.voice == VoiceEngine::Phonon {
            out.push((VOICE_MODEL_ID, Function::SpokenReplies));
        }
        out
    }

    /// `functions`, with every function that waits for a download that is not on the disk yet (`on_disk` says which
    /// ids are) reported as not working. After the setup's pass, nothing is.
    pub fn functions_with(&self, specs: &Specs, need: SpeechNeed, on_disk: &dyn Fn(&str) -> bool) -> [(Function, bool); 5] {
        let waiting: Vec<Function> = self.downloads(specs.system).into_iter().filter(|(id, _)| !on_disk(id)).map(|(_, f)| f).collect();
        let mut out = self.functions(specs, need);
        for (function, on) in &mut out {
            // The wake word listens with the dictation model.
            let needs = if *function == Function::WakeWord { Function::Dictation } else { *function };
            if waiting.contains(&needs) {
                *on = false;
            }
        }
        out
    }
}

/// The id of the Phonon voices in `models.rs`.
pub const VOICE_MODEL_ID: &str = "phonon-31m-en";

/// The profile FlowShip had before the setup existed: the language model by memory (D80), a kept
/// context of 2,048 growing to 4,096 (D86), five minutes for the model and 90 seconds for the voice
/// (D80, D73), both loaded at launch, requests up to the worker's own limit, full animation,
/// the wake listener as it is, and three Buddies. Used until the user chooses, so an upgrade changes nothing.
pub fn unchosen(specs: &Specs, need: SpeechNeed) -> Profile {
    let speech = speech_model_for(need);
    let language = language_model_by_memory(specs);
    let voice = VoiceEngine::Phonon;
    let (context_start, context_max, request_max) = (2_048, 4_096, MAX_REQUEST_TOKENS);
    let preference = Preference::Balanced;
    let budget_mb = specs.memory_mb() * preference.budget_percent() / 100;
    let long_budget_mb = specs.memory_mb() * LONG_BUDGET_PERCENT / 100;
    let peak_mb = parts(speech, language, context_max, request_max, false, voice).total();
    let long_peak_mb = alone_mb(speech, language, voice, MAX_REQUEST_TOKENS);
    Profile {
        preference,
        chosen: false,
        speech,
        language,
        context_start,
        context_max,
        request_max,
        release_kept: false,
        voice,
        warm_speech_at_launch: true,
        warm_language_at_launch: true,
        language_idle: Duration::from_secs(300),
        voice_idle: Duration::from_secs(90),
        speech_idle: None,
        animation: Animation::Full,
        wake: WakeListening::Continuous,
        buddy_limit: 3,
        processor_only: !specs.gpu_runs_small_model(),
        download_mb: speech.download_mb() + language.download_mb() + voice.download_mb(),
        peak_mb,
        resting_mb: APP_MB + speech.loaded_mb() + WAKE_MB,
        budget_mb,
        long_peak_mb,
        long_budget_mb,
        fits: peak_mb <= budget_mb && long_peak_mb <= long_budget_mb,
    }
}

/// The profile for a device, a preference, and the language the speech model must cover.
pub fn profile(specs: &Specs, preference: Preference, need: SpeechNeed) -> Profile {
    let small = specs.is_small();
    let gpu = specs.gpu_runs_small_model();

    // The language model: the large one needs memory (D80) and graphics that hold it, and the user not asking for the lightest.
    let mut language = if !small && specs.gpu_runs_large_model() && preference != Preference::Battery { LanguageModel::Qwen3Large } else { LanguageModel::Qwen3Small };
    // A small device, or the lightest preference, keeps a smaller context: less to hold, a longer wait only for very long dictations.
    let light = small || preference == Preference::Battery;
    let (mut context_start, mut context_max) = if light { (1_536, 3_072) } else { (2_048, 4_096) };
    // A light device lets go of the kept context while a request with other instructions runs; another one
    // does so only when it must to fit.
    let mut release_kept = light;
    let mut request_max = MAX_REQUEST_TOKENS;
    // The voice: the system's own for the lightest preference, where FlowShip can use it.
    let mut voice = if preference == Preference::Battery && specs.system == System::MacOs { VoiceEngine::System } else { VoiceEngine::Phonon };

    let budget_mb = specs.memory_mb() * preference.budget_percent() / 100;
    let long_budget_mb = specs.memory_mb() * LONG_BUDGET_PERCENT / 100;
    let speech = speech_model_for(need);
    let disk_ok = |downloads: u32| specs.free_disk_gb == 0 || downloads + DISK_MARGIN_MB <= specs.free_disk_gb.saturating_mul(1024);
    let downloads = |language: LanguageModel, voice: VoiceEngine| speech.download_mb() + language.download_mb() + voice.download_mb();

    // Too much for the memory or the disk: lighten step by step, never switching anything off. The
    // size a request may take beside the kept context comes down first, as far as 8,192 tokens; then the
    // kept context is let go while a request runs; then that size may come down to the kept context's
    // own; then the kept context, the voice, the model, and the kept context once more. A longer request
    // is never refused, so the size never goes below what the everyday share asks; the long request's
    // own memory (alone, the kept context let go) only the voice and the model change.
    let lower = |request_max: u32, floor: u32| [12_288, 8_192, 6_144, 4_096, 3_072, 2_048, 1_536].into_iter().find(|&r| r < request_max && r >= floor);
    let mut steps = [Step::ReleaseKept, Step::SmallerContext, Step::SystemVoice, Step::SmallerModel, Step::SmallestContext].into_iter();
    let mut releasing = release_kept;
    loop {
        let total = parts(speech, language, context_max, request_max, release_kept, voice).total();
        let long_total = alone_mb(speech, language, voice, MAX_REQUEST_TOKENS);
        if total <= budget_mb && long_total <= long_budget_mb && disk_ok(downloads(language, voice)) {
            break;
        }
        if let Some(r) = lower(request_max, if releasing { context_max } else { context_max.max(8_192) }) {
            request_max = r;
            continue;
        }
        let Some(step) = steps.next() else { break };
        match step {
            Step::ReleaseKept => {
                release_kept = true;
                releasing = true;
            }
            Step::SmallerContext => {
                if context_max > 3_072 {
                    (context_start, context_max) = (1_536, 3_072);
                }
            }
            Step::SystemVoice => {
                if specs.system == System::MacOs {
                    voice = VoiceEngine::System;
                }
            }
            Step::SmallerModel => language = LanguageModel::Qwen3Small,
            Step::SmallestContext => (context_start, context_max) = (MIN_CONTEXT_TOKENS, 2_048),
        }
    }
    let peak_mb = parts(speech, language, context_max, request_max, release_kept, voice).total();
    let long_peak_mb = alone_mb(speech, language, voice, MAX_REQUEST_TOKENS);

    // Idle times: the measured ones where there are (D73, D80), a shorter and a longer one around them as estimates.
    let (mut language_idle, voice_idle) = match preference {
        Preference::Quality => (Duration::from_secs(900), Duration::from_secs(300)),
        Preference::Balanced => (Duration::from_secs(300), Duration::from_secs(90)),
        Preference::Battery => (Duration::from_secs(120), Duration::from_secs(30)),
    };
    if small && preference != Preference::Battery {
        language_idle = language_idle.min(Duration::from_secs(180));
    }

    let wake = if light || !gpu { WakeListening::Gated } else { WakeListening::Continuous };
    let animation = if preference == Preference::Battery || !gpu { Animation::Reduced } else { Animation::Full };

    let mut buddy_limit = if specs.memory_mb() < LARGE_MODEL_GB * 1024 {
        2
    } else if specs.memory_mb() < 24 * 1024 {
        3
    } else {
        4
    };
    if specs.cores != 0 && specs.cores < 6 {
        buddy_limit = MIN_BUDDIES;
    }
    if preference == Preference::Battery {
        buddy_limit = buddy_limit.min(MIN_BUDDIES);
    }
    if preference == Preference::Quality && specs.memory_gb >= 16 && specs.cores >= 8 {
        buddy_limit += 1;
    }
    let buddy_limit = buddy_limit.clamp(MIN_BUDDIES, MAX_BUDDIES);

    Profile {
        preference,
        chosen: true,
        speech,
        language,
        context_start,
        context_max,
        request_max,
        release_kept,
        voice,
        warm_speech_at_launch: true,
        warm_language_at_launch: preference != Preference::Battery,
        language_idle,
        voice_idle,
        speech_idle: None,
        animation,
        wake,
        buddy_limit,
        processor_only: !gpu,
        download_mb: downloads(language, voice),
        peak_mb,
        resting_mb: APP_MB + speech.loaded_mb() + WAKE_MB,
        budget_mb,
        long_peak_mb,
        long_budget_mb,
        fits: peak_mb <= budget_mb && long_peak_mb <= long_budget_mb,
    }
}

/// How a profile that does not fit is lightened, after the request size, in order.
#[derive(Clone, Copy)]
enum Step {
    ReleaseKept,
    SmallerContext,
    SystemVoice,
    SmallerModel,
    SmallestContext,
}

pub mod fixtures;

#[cfg(test)]
mod tests;
