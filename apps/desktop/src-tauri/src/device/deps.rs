//! Every dependency FlowShip downloads or needs at run time, in one list (idea 11, the owner's rule: everything is
//! fetched by the install, in one pass). Owner: builder-device.
//!
//! Each entry says what it is, where it comes from, its size and SHA-256 (pinned files), which profiles need it, and
//! whether it ships inside the app, is downloaded by FlowShip into the models folder, or is fetched by the installer.
//! `DOWNLOADS` (the pinned files the one download engine in `models.rs` fetches) is defined here too, so a new
//! download cannot be added anywhere else: a source check over every download call site in the code fails when one
//! appears without an entry here (`tests::deps_list_names_every_download_call_site`).
//!
//! What a profile needs is `Profile::downloads` (flowship-core) with the person's own picks (`needed`). The setup's
//! pass (`super::install`) fetches all of it at once; after it, nothing starts a download by itself, except one.
//!
//! The one exception, named here and not a list entry: FlowShip's own updates (idea 15, `updater/engine.rs`). The
//! updater checks every six hours and downloads a new version of the app in the background; only installing it waits
//! for the person. It is the app itself, not something the app needs to run, so it is not in `LIST`; the source check
//! allows it by name (`APP_UPDATES`) and nothing else outside the list.

use crate::models::{Download, ModelFile};
use crate::settings::{self, Settings};
use flowship_core::device::{self as rules, Function, System};

/// Silero VAD v6.2 (MIT, Silero Team) in GGUF for transcribe.cpp: the
/// voice-activity gate that keeps silence from becoming text and trims it from
/// the ends of each recording. Every open speech model downloads it alongside
/// its own file (one copy on disk, shared). 1.2 MB.
/// Source: https://huggingface.co/handy-computer/silero-vad-v6.2-gguf
pub(crate) const SILERO_VAD: ModelFile = ModelFile {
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
pub(crate) const PARAKEET_V2_FILES: &[ModelFile] = &[
    ModelFile {
        path: "parakeet-tdt-0.6b-v2-Q4_K_M.gguf",
        url: "https://huggingface.co/handy-computer/parakeet-tdt-0.6b-v2-gguf/resolve/58239cf6d0ecb0af921e7936c1e5e0a8dba91dbb/parakeet-tdt-0.6b-v2-Q4_K_M.gguf",
        size_bytes: 475_491_840,
        sha256: "4853f9653f641d376e6f7de65d73c7a34a73677704a606727bf51acc83f999f3",
    },
    SILERO_VAD,
];

pub(crate) const PARAKEET_V3_FILES: &[ModelFile] = &[
    ModelFile {
        path: "parakeet-tdt-0.6b-v3-Q4_K_M.gguf",
        url: "https://huggingface.co/handy-computer/parakeet-tdt-0.6b-v3-gguf/resolve/d8d8c32cb2017c57e5307767343e97870f8a7f53/parakeet-tdt-0.6b-v3-Q4_K_M.gguf",
        size_bytes: 485_425_504,
        sha256: "b68557be1e3c40207fd7c4bd9d63f1d3316b963f15325bfb0cc16a8bb0ffd181",
    },
    SILERO_VAD,
];

pub(crate) const WHISPER_TURBO_FILES: &[ModelFile] = &[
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
pub(crate) const QWEN3_4B_FILES: &[ModelFile] = &[ModelFile {
    path: "Qwen3-4B-Instruct-2507-Q4_K_M.gguf",
    url: "https://huggingface.co/unsloth/Qwen3-4B-Instruct-2507-GGUF/resolve/a06e946bb6b655725eafa393f4a9745d460374c9/Qwen3-4B-Instruct-2507-Q4_K_M.gguf",
    size_bytes: 2_497_281_120,
    sha256: "3605803b982cb64aead44f6c1b2ae36e3acdb41d8e46c8a94c6533bc4c67e597",
}];

pub(crate) const QWEN3_1_7B_FILES: &[ModelFile] = &[ModelFile {
    path: "Qwen3-1.7B-Q4_K_M.gguf",
    url: "https://huggingface.co/unsloth/Qwen3-1.7B-GGUF/resolve/d7f544eead698dbd1f15126ef60b45a1e1933222/Qwen3-1.7B-Q4_K_M.gguf",
    size_bytes: 1_107_409_472,
    sha256: "b139949c5bd74937ad8ed8c8cf3d9ffb1e99c866c823204dc42c0d91fa181897",
}];

/// Phonon 31M English (Apache-2.0) and the five stock voices from
/// gradium/phonon-voices (Apache-2.0), both pinned to a revision (D70). The
/// LFS hashes match Hugging Face's metadata; tokenizer.json and config.json
/// were hashed from a download of the same revision.
pub(crate) const PHONON_FILES: &[ModelFile] = &[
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

/* ------------------------------------------------------------------ the list */

/// Where a dependency comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// Downloaded by FlowShip into the models folder: pinned by size and SHA-256, fetched by the setup's pass.
    Download,
    /// Inside the app (`externalBin` in tauri.<system>.conf.json): installed with the app, never fetched.
    Bundled,
    /// Fetched by the installer itself, before FlowShip first runs.
    Installer,
    /// Never fetched by FlowShip: the code that could is not used, or the person adds it elsewhere.
    Never,
}

impl Origin {
    pub fn id(self) -> &'static str {
        match self {
            Origin::Download => "download",
            Origin::Bundled => "bundled",
            Origin::Installer => "installer",
            Origin::Never => "never",
        }
    }
}

/// Which profiles need a dependency.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NeededBy {
    /// Every profile on the systems it lists.
    Every,
    /// A profile whose speech model it is (the one for the person's language, or their own pick).
    Speech(rules::SpeechModel),
    /// A profile whose language model it is (macOS: the worker does not run on Windows yet).
    Language(rules::LanguageModel),
    /// A profile that speaks with the Phonon voices (not Battery on a Mac, and not when the Mac voice was picked).
    Phonon,
    /// No profile.
    None,
}

pub struct Dependency {
    pub id: &'static str,
    /// For a model, the open model's own name (the pinned list keeps it); the person sees `shown()`.
    pub name: &'static str,
    /// What it is for, and the function that waits without it.
    pub role: &'static str,
    pub function: Option<Function>,
    pub origin: Origin,
    /// Where it comes from.
    pub from: &'static str,
    /// The pinned files of a download, each with its size and SHA-256. Empty for the rest.
    pub files: &'static [ModelFile],
    pub systems: &'static [System],
    pub needed_by: NeededBy,
}

impl Dependency {
    /// The name the person sees: ours for a model (brand.json, L42), the plain name for the rest.
    pub fn shown(&self) -> &'static str {
        crate::brand::shown(self.id, self.name)
    }

    /// "Runs on Parakeet TDT 0.6B v2, an open model (0.6 billion parameters).", for a model.
    pub fn runs_on(&self) -> Option<String> {
        crate::brand::runs_on_line(self.id)
    }

    pub fn size_bytes(&self) -> u64 {
        self.files.iter().map(|f| f.size_bytes).sum()
    }

    pub fn on(&self, system: System) -> bool {
        self.systems.contains(&system)
    }
}

const BOTH: &[System] = &[System::MacOs, System::Windows];
const MAC: &[System] = &[System::MacOs];
const WINDOWS: &[System] = &[System::Windows];

const fn one(files: &'static [ModelFile]) -> &'static [ModelFile] {
    std::slice::from_ref(&files[0])
}

pub const LIST: &[Dependency] = &[
    Dependency {
        id: settings::PARAKEET_V2,
        name: "Parakeet TDT 0.6B v2",
        role: "Hears dictation in English.",
        function: Some(Function::Dictation),
        origin: Origin::Download,
        from: "huggingface.co/handy-computer/parakeet-tdt-0.6b-v2-gguf, pinned revision",
        files: one(PARAKEET_V2_FILES),
        systems: BOTH,
        needed_by: NeededBy::Speech(rules::SpeechModel::ParakeetV2),
    },
    Dependency {
        id: settings::PARAKEET_V3,
        name: "Parakeet TDT 0.6B v3",
        role: "Hears dictation in 25 European languages.",
        function: Some(Function::Dictation),
        origin: Origin::Download,
        from: "huggingface.co/handy-computer/parakeet-tdt-0.6b-v3-gguf, pinned revision",
        files: one(PARAKEET_V3_FILES),
        systems: BOTH,
        needed_by: NeededBy::Speech(rules::SpeechModel::ParakeetV3),
    },
    Dependency {
        id: settings::WHISPER_TURBO,
        name: "Whisper large-v3-turbo",
        role: "Hears dictation in about 100 languages.",
        function: Some(Function::Dictation),
        origin: Origin::Download,
        from: "huggingface.co/handy-computer/whisper-large-v3-turbo-gguf, pinned revision",
        files: one(WHISPER_TURBO_FILES),
        systems: BOTH,
        needed_by: NeededBy::Speech(rules::SpeechModel::WhisperTurbo),
    },
    Dependency {
        id: "silero-vad-v6.2",
        name: "Silero voice gate",
        role: "Keeps silence from becoming text. Fetched with each speech model, one copy shared.",
        function: Some(Function::Dictation),
        origin: Origin::Download,
        from: "huggingface.co/handy-computer/silero-vad-v6.2-gguf, pinned revision",
        files: std::slice::from_ref(&SILERO_VAD),
        systems: BOTH,
        needed_by: NeededBy::Every,
    },
    Dependency {
        id: crate::llm::QWEN3_4B,
        name: "Qwen3 4B Instruct",
        role: "Flow's on-device model for 12 GB or more: Medium cleanup, voice edits and Agent without a key.",
        function: Some(Function::OnDeviceModel),
        origin: Origin::Download,
        from: "huggingface.co/unsloth/Qwen3-4B-Instruct-2507-GGUF, pinned revision",
        files: QWEN3_4B_FILES,
        systems: MAC,
        needed_by: NeededBy::Language(rules::LanguageModel::Qwen3Large),
    },
    Dependency {
        id: crate::llm::QWEN3_1_7B,
        name: "Qwen3 1.7B",
        role: "Flow's on-device model for less memory or the battery choice.",
        function: Some(Function::OnDeviceModel),
        origin: Origin::Download,
        from: "huggingface.co/unsloth/Qwen3-1.7B-GGUF, pinned revision",
        files: QWEN3_1_7B_FILES,
        systems: MAC,
        needed_by: NeededBy::Language(rules::LanguageModel::Qwen3Small),
    },
    Dependency {
        id: crate::voice::VOICE_MODEL_ID,
        name: "Phonon 31M voices",
        role: "Flow's five voices for spoken replies.",
        function: Some(Function::SpokenReplies),
        origin: Origin::Download,
        from: "huggingface.co/gradium/phonon-31m-en and gradium/phonon-voices, pinned revisions",
        files: PHONON_FILES,
        systems: BOTH,
        needed_by: NeededBy::Phonon,
    },
    Dependency {
        id: "flowship-engine",
        name: "Speech and system helper",
        role: "The Mac voice, permissions and Apple's frameworks.",
        function: None,
        origin: Origin::Bundled,
        from: "Inside the app: Contents/MacOS/flowship-engine",
        files: &[],
        systems: MAC,
        needed_by: NeededBy::Every,
    },
    Dependency {
        id: "flowship-voice",
        name: "Voice worker",
        role: "Runs Flow's voices in a process of its own.",
        function: Some(Function::SpokenReplies),
        origin: Origin::Bundled,
        from: "Inside the app, beside FlowShip",
        files: &[],
        systems: BOTH,
        needed_by: NeededBy::Every,
    },
    Dependency {
        id: "flowship-mcp",
        name: "Flow MCP and Chrome host",
        role: "Connects Claude, Codex and the Chrome extension to Flow.",
        function: None,
        origin: Origin::Bundled,
        from: "Inside the app, beside FlowShip",
        files: &[],
        systems: BOTH,
        needed_by: NeededBy::Every,
    },
    Dependency {
        id: "flowship-llm",
        name: "Language model worker",
        role: "Runs Flow's on-device model. Windows ships it too, built without the model, which does not run there yet.",
        function: Some(Function::OnDeviceModel),
        origin: Origin::Bundled,
        from: "Inside the app, beside FlowShip",
        files: &[],
        systems: BOTH,
        needed_by: NeededBy::Every,
    },
    Dependency {
        id: "webview2",
        name: "Microsoft Edge WebView2",
        role: "Draws FlowShip's windows on Windows. Most PCs have it; the installer fetches it when one does not.",
        function: None,
        origin: Origin::Installer,
        from: "The Windows installer (webviewInstallMode downloadBootstrapper)",
        files: &[],
        systems: WINDOWS,
        needed_by: NeededBy::Every,
    },
    Dependency {
        id: "apple-speech-assets",
        name: "Apple speech assets",
        role: "The helper can install them (speech.install), and FlowShip never asks it to: dictation uses the open models.",
        function: None,
        origin: Origin::Never,
        from: "Apple, through AssetInventory",
        files: &[],
        systems: MAC,
        needed_by: NeededBy::None,
    },
    Dependency {
        id: "flowship-chrome-extension",
        name: "FlowShip for Chrome",
        role: "Optional. The person adds it in Chrome from the Chrome Web Store; FlowShip fetches nothing for it.",
        function: None,
        origin: Origin::Never,
        from: "The Chrome Web Store",
        files: &[],
        systems: BOTH,
        needed_by: NeededBy::None,
    },
];

pub fn find(id: &str) -> Option<&'static Dependency> {
    LIST.iter().find(|d| d.id == id)
}

/// Every place in the code that can fetch a file, and why it may. The source check fails on any other.
#[cfg_attr(not(test), allow(dead_code))]
pub const DOWNLOAD_SITES: &[(&str, &str)] = &[
    ("apps/desktop/src-tauri/src/device/deps.rs", "This list: the pinned addresses of every download."),
    ("apps/desktop/src-tauri/src/models.rs", "The one download engine: fetches the files of this list, and nothing else."),
    ("apps/desktop/engine/Sources/flowship-engine/Speech/SpeechCatalog.swift", "Apple speech assets: never asked for (`apple-speech-assets`)."),
];

/// The one place outside the list that downloads, by name: FlowShip's own updates (idea 15). Not a dependency: a new
/// version of the app, downloaded in the background, installed only when the person says so.
#[cfg_attr(not(test), allow(dead_code))]
pub const APP_UPDATES: (&str, &str) = ("apps/desktop/src-tauri/src/updater/engine.rs", "FlowShip's own updates: a new version of the app, not a dependency.");

/// What the profile in use downloads on `system`, the person's own picks counted (`crate::device::needs`): the ids
/// of `DOWNLOADS`, each with the function that waits for it. A model this build cannot run is left out.
pub fn needed(profile: &rules::Profile, settings: &Settings, system: System) -> Vec<(&'static str, Function)> {
    let needs = super::needs(profile, Some(settings));
    let mut out = vec![(needs.speech.id(), Function::Dictation)];
    if let Some(language) = needs.language
        && find(language).is_some_and(|d| d.on(system))
    {
        out.push((language, Function::OnDeviceModel));
    }
    if needs.phonon {
        out.push((crate::voice::VOICE_MODEL_ID, Function::SpokenReplies));
    }
    out.retain(|(id, _)| crate::models::supported(id));
    out
}

/// The downloads of `needed` that are not complete in `models_dir`.
pub fn missing(needed: &[(&'static str, Function)], models_dir: &std::path::Path) -> Vec<(&'static str, Function)> {
    needed.iter().copied().filter(|(id, _)| crate::models::ready_path(models_dir, id).is_none()).collect()
}

#[cfg(test)]
mod tests;
