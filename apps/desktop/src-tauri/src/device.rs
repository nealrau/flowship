//! This device and what suits it (ideas 10 and 11). Owner: builder-device.
//!
//! Contract (docs/flow-upgrade/contracts.md): other areas ask these questions
//! instead of reading the hardware themselves. The rules live in
//! `flowship_core::device`; the user's answer is `Settings::device.preference`.
//!
//! This module reads the computer (`current_specs`, `fresh_specs`), turns it and
//! the preference into a profile (`profile`), moves the settings a profile
//! decides (`apply`: the speech model, Flow's language model, Flow's voice),
//! and hands the rest to the parts that use it (`tune`: the language model's
//! context and idle time, the voice worker's idle time). Everything else a
//! profile says (wake listening, Buddies, animation, warm-up) is read from the
//! profile by whoever needs it, so it follows the preference at once.
//!
//! Until the user chooses, nothing changes: `profile` is the profile FlowShip had
//! before this setup (`rules::unchosen`) and `tuning_for` is the old tuning.
//!
//! A model the user picked by hand is never overwritten: `Settings::device.applied`
//! remembers what this module chose, and a setting that no longer holds that
//! value was changed by the user. Reading the computer never runs on the main
//! thread at launch, every command has a timeout, and it fails soft.

use crate::settings::device::Preference;
use crate::settings::{self, Settings};
use crate::state::AppState;
use flowship_core::device as rules;
use serde_json::{Value, json};
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, State};

pub mod deps;
pub mod install;

#[cfg(test)]
mod tests;

/// The power source and the free disk space change while FlowShip runs; what is read stays good this long.
const SPECS_TTL: Duration = Duration::from_secs(300);

/* ------------------------------------------------------------- specifications */

/// This computer, read at most every five minutes (the chip, memory, cores
/// and graphics are read once for the whole run). The first call may take a few
/// seconds if the system is slow; no caller on the main thread at launch uses it.
pub fn current_specs() -> rules::Specs {
    {
        let cache = lock(&CACHE);
        if let Some((at, specs)) = cache.as_ref()
            && at.elapsed() < SPECS_TTL
        {
            return specs.clone();
        }
    }
    fresh_specs()
}

/// This computer, read now.
pub fn fresh_specs() -> rules::Specs {
    let specs = read_specs();
    *lock(&CACHE) = Some((Instant::now(), specs.clone()));
    specs
}

static CACHE: Mutex<Option<(Instant, rules::Specs)>> = Mutex::new(None);

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn read_specs() -> rules::Specs {
    let machine = crate::commands::machine();
    let (graphics, video_memory_gb) = graphics();
    specs_from(machine, graphics, video_memory_gb, read_power(), read_free_disk_gb())
}

fn specs_from(machine: &crate::commands::Machine, graphics: rules::Graphics, video_memory_gb: u32, power: rules::Power, free_disk_gb: u32) -> rules::Specs {
    rules::Specs {
        system: if cfg!(target_os = "windows") { rules::System::Windows } else { rules::System::MacOs },
        chip: machine.chip.clone(),
        memory_gb: machine.memory_gb,
        cores: machine.cores,
        graphics,
        video_memory_gb,
        power,
        free_disk_gb,
    }
}

/// The graphics and the memory of the discrete card, read once. Apple silicon shares its memory with the
/// GPU and runs the models through Metal (an Intel Mac is not supported and counts as integrated). On
/// Windows the adapters come from DXGI with each card's own memory (`windows_reader`, W37); when that
/// fails, the graphics count as integrated, the careful guess (the small model).
fn graphics() -> (rules::Graphics, u32) {
    static GRAPHICS: OnceLock<(rules::Graphics, u32)> = OnceLock::new();
    *GRAPHICS.get_or_init(|| {
        if cfg!(target_os = "macos") {
            (if cfg!(target_arch = "aarch64") { rules::Graphics::Apple } else { rules::Graphics::Integrated }, 0)
        } else {
            windows_reader::adapters().map(|t| parse_adapters(&t)).unwrap_or((rules::Graphics::Integrated, 0))
        }
    })
}

/// "Name|bytes" lines to the best graphics and the memory, in GB, of the biggest discrete card. A name may
/// come twice (the system's list and the driver's key); the larger figure is kept.
pub fn parse_adapters(text: &str) -> (rules::Graphics, u32) {
    let mut adapters: Vec<(String, u64)> = Vec::new();
    for line in text.lines() {
        let Some((name, bytes)) = line.rsplit_once('|') else { continue };
        let (name, bytes) = (name.trim(), bytes.trim().parse::<u64>().unwrap_or(0));
        if name.is_empty() {
            continue;
        }
        match adapters.iter_mut().find(|(n, _)| n == name) {
            Some((_, b)) => *b = (*b).max(bytes),
            None => adapters.push((name.to_string(), bytes)),
        }
    }
    let names: Vec<&str> = adapters.iter().map(|(n, _)| n.as_str()).collect();
    let graphics = rules::Graphics::from_adapters(&names);
    let video = adapters.iter().filter(|(n, _)| rules::Graphics::from_adapters(&[n.as_str()]) == rules::Graphics::Dedicated).map(|(_, b)| *b).max().unwrap_or(0);
    (graphics, (video / 1_073_741_824) as u32)
}

fn read_power() -> rules::Power {
    if cfg!(target_os = "macos") {
        crate::commands::run("/usr/bin/pmset", &["-g", "batt"]).map(|t| rules::Power::from_pmset(&t)).unwrap_or(rules::Power::Unknown)
    } else {
        // Windows: the system's power status (W37; not verified on hardware, the pure part is tested on the Mac).
        windows_reader::power()
    }
}

/// Free space, in GB, on the disk that holds the models (the user's own disk).
fn read_free_disk_gb() -> u32 {
    if cfg!(target_os = "macos") {
        let home = std::env::var("HOME").unwrap_or_else(|_| "/".into());
        crate::commands::run("/bin/df", &["-k", "-P", &home]).and_then(|t| free_disk_gb_from_df(&t)).unwrap_or(0)
    } else {
        // Windows: the disk of %LOCALAPPDATA%, where FlowShip keeps its models (W23, W37).
        windows_reader::free_disk_gb()
    }
}

/// The Windows reader (builder-windows, W37): Win32 calls in `platform::windows::hardware`. On macOS the
/// branches above never call it; this stand-in only lets them compile.
#[cfg(target_os = "windows")]
use crate::platform::windows::hardware as windows_reader;
#[cfg(not(target_os = "windows"))]
mod windows_reader {
    pub fn adapters() -> Option<String> {
        None
    }
    pub fn power() -> super::rules::Power {
        super::rules::Power::Unknown
    }
    pub fn free_disk_gb() -> u32 {
        0
    }
}

/// Free space, in bytes, on the disk that holds the models; None when it cannot be read.
pub(crate) fn read_free_bytes() -> Option<u64> {
    if cfg!(target_os = "macos") {
        let home = std::env::var("HOME").unwrap_or_else(|_| "/".into());
        crate::commands::run("/bin/df", &["-k", "-P", &home]).and_then(|t| free_bytes_from_df(&t))
    } else {
        let command = "(Get-PSDrive -Name $env:SystemDrive.TrimEnd(':')).Free";
        crate::commands::run("powershell", &["-NoProfile", "-NonInteractive", "-Command", command]).and_then(|t| t.trim().parse::<u64>().ok())
    }
}

/// The Available column of `df -k -P`, in bytes.
pub fn free_bytes_from_df(text: &str) -> Option<u64> {
    let kilobytes: u64 = text.lines().nth(1)?.split_whitespace().nth(3)?.parse().ok()?;
    Some(kilobytes * 1024)
}

/// What the network costs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Connection {
    Unmetered,
    /// The system says data is counted or capped (Windows: a fixed or variable cost).
    Metered,
    /// Not known. macOS keeps this in the Network framework, which the app does not read yet.
    Unknown,
}

/// The network's cost, read when the pass starts. Never blocks for long: PowerShell has a timeout.
pub(crate) fn read_connection() -> Connection {
    if cfg!(target_os = "windows") {
        let script = "[void][Windows.Networking.Connectivity.NetworkInformation,Windows.Networking.Connectivity,ContentType=WindowsRuntime]; \
            $p=[Windows.Networking.Connectivity.NetworkInformation]::GetInternetConnectionProfile(); if ($p) { $p.GetConnectionCost().NetworkCostType }";
        crate::commands::run("powershell", &["-NoProfile", "-NonInteractive", "-Command", script]).map(|t| connection_from_cost(&t)).unwrap_or(Connection::Unknown)
    } else {
        Connection::Unknown
    }
}

/// Windows' `NetworkCostType`: Unrestricted, Fixed, Variable or Unknown.
pub fn connection_from_cost(text: &str) -> Connection {
    match text.trim() {
        "Unrestricted" => Connection::Unmetered,
        "Fixed" | "Variable" => Connection::Metered,
        _ => Connection::Unknown,
    }
}

/// The Available column of `df -k -P`, in GB: "Filesystem 1024-blocks Used Available Capacity Mounted on".
pub fn free_disk_gb_from_df(text: &str) -> Option<u32> {
    let kilobytes: u64 = text.lines().nth(1)?.split_whitespace().nth(3)?.parse().ok()?;
    Some((kilobytes / 1_048_576) as u32)
}

/* ------------------------------------------------------------------- profile */

/// The language the speech model has to cover: the chosen language, or the system's.
fn languages_of(settings: &Settings) -> Vec<String> {
    if settings.language == "auto" || settings.language.trim().is_empty() { settings::system_languages() } else { vec![settings.language.clone()] }
}

/// The need of the speech model the user has now (a hand pick counts), else of the one that suits their language.
fn need_now(settings: &Settings) -> rules::SpeechNeed {
    rules::SpeechModel::from_id(&settings.speech_engine).map(rules::SpeechModel::need).unwrap_or_else(|| need_by_language(settings))
}

/// The need of the speech model that suits the user's language (D74).
fn need_by_language(settings: &Settings) -> rules::SpeechNeed {
    rules::SpeechModel::from_id(settings::speech_engine_for(&languages_of(settings))).map(rules::SpeechModel::need).unwrap_or(rules::SpeechNeed::English)
}

/// The profile for these settings on `specs`: the chosen preference's, or the one FlowShip had before the setup until the user chooses.
pub fn profile_on(specs: &rules::Specs, settings: &Settings) -> rules::Profile {
    match settings.device.preference {
        Some(p) => rules::profile(specs, p.core(), need_now(settings)),
        None => rules::unchosen(specs, need_now(settings)),
    }
}

/// The profile for these settings on this computer.
pub fn profile(settings: &Settings) -> rules::Profile {
    profile_on(&current_specs(), settings)
}

/// Whether this device, with the user's preference, has room for the
/// always-on wake word listener (idea 1). Every profile keeps it on: a lighter
/// one runs it gated (`wake_listening`), so this is true unless a profile ever
/// switches the listener off, which the rules forbid and their tests check.
/// The listener asks it before it can be turned on (`listen::can_listen`).
pub fn allows_wake_listening(settings: &Settings) -> bool {
    profile(settings).wake != rules::WakeListening::Off
}

/// How the wake listener should run on this device: continuously, or gated by the voice gate (idea 1).
/// The listener reads it for every piece it hears (`listen.rs`, `Control::listening`; check 10.4).
pub fn wake_listening(settings: &Settings) -> rules::WakeListening {
    profile(settings).wake
}

/// How many Buddies may work at the same time on this device (idea 7). The Buddies step of a task reads it
/// (`agent/task.rs`, `call_buddies`; check 10.4).
/// How often live words of the open speech model may run while the person speaks (L45, idea 18):
/// about every half second on the faster profiles, never on Longest battery or a small computer.
/// Dictation reads it when a recording starts (`dictation::begin`).
pub fn live_words_every(settings: &Settings) -> Option<u64> {
    flowship_core::live::live_every(&profile(settings))
}

pub fn buddy_limit(settings: &Settings) -> usize {
    profile(settings).buddy_limit
}

/* --------------------------------------------------------------------- apply */

/// What `apply` moved, in the words the interface shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Moved {
    pub changed: Vec<&'static str>,
    /// Chosen by hand (or before the setup existed), so left as it is.
    pub kept: Vec<&'static str>,
}

/// What `apply` needs to know about this build and this computer.
pub struct Context<'a> {
    pub specs: &'a rules::Specs,
    /// This build ships Flow's language model worker (not on Windows yet).
    pub llm_available: bool,
    /// The language model a fresh install gets: the one for this Mac's memory (D80).
    pub polish_default: &'a str,
    /// The first time the setup applies, on a fresh install (the interview is not done), the values a
    /// fresh install starts with are the setup's to move. After an upgrade nothing is: the user may have chosen them.
    pub owns_defaults: bool,
}

/// Moves the three settings a profile decides to the profile's choice, except
/// where the user chose by hand: the speech model, Flow's language model, and
/// Flow's voice. Returns the new settings and what moved. With no preference
/// yet, nothing moves.
pub fn apply(settings: &Settings, context: &Context) -> (Settings, Moved) {
    let mut moved = Moved::default();
    let Some(preference) = settings.device.preference else { return (settings.clone(), moved) };
    let default_speech = settings::speech_engine_for(&languages_of(settings));
    let profile = rules::profile(context.specs, preference.core(), need_by_language(settings));
    let mut next = settings.clone();
    let owns = context.owns_defaults;

    let same = |a: &str, b: &str| a == b;
    choose(&mut next.speech_engine, &mut next.device.applied.speech_engine, owns.then_some(default_speech), profile.speech.id(), "the speech model", same, &mut moved);
    if context.llm_available {
        choose(&mut next.polish_model, &mut next.device.applied.polish_model, owns.then_some(context.polish_default), profile.language.id(), "Flow's on-device model", same, &mut moved);
    }
    // A voice the user picked is no conflict while it is made the way the profile says: any of the five Phonon voices is Phonon.
    let voice = if profile.voice == rules::VoiceEngine::System { crate::voice::APPLE_VOICE } else { settings::DEFAULT_VOICE };
    let same_engine = |a: &str, b: &str| (a == crate::voice::APPLE_VOICE) == (b == crate::voice::APPLE_VOICE);
    choose(&mut next.agent_voice, &mut next.device.applied.agent_voice, owns.then_some(settings::DEFAULT_VOICE), voice, "Flow's voice", same_engine, &mut moved);
    (next, moved)
}

/// Sets `current` to `target` when `current` is what this module chose last. Before it chose anything,
/// `fresh_default` is the value a fresh install starts with (None after an upgrade: nothing is the setup's yet).
/// A value the user chose that `agrees` with the target is not reported as kept.
fn choose(current: &mut String, applied: &mut Option<String>, fresh_default: Option<&str>, target: &str, what: &'static str, agrees: impl Fn(&str, &str) -> bool, moved: &mut Moved) {
    let ours = match applied.as_deref() {
        Some(chosen) => current.as_str() == chosen,
        None => fresh_default == Some(current.as_str()),
    };
    if !ours {
        if !agrees(current, target) {
            moved.kept.push(what);
        }
        return;
    }
    if current != target {
        *current = target.to_string();
        moved.changed.push(what);
    }
    *applied = Some(target.to_string());
}

/// The settings patch from `before` to `after`: only what `apply` can move.
fn patch_between(before: &Settings, after: &Settings) -> Value {
    let mut patch = serde_json::Map::new();
    if before.speech_engine != after.speech_engine {
        patch.insert("speechEngine".into(), json!(after.speech_engine));
    }
    if before.polish_model != after.polish_model {
        patch.insert("polishModel".into(), json!(after.polish_model));
    }
    if before.agent_voice != after.agent_voice {
        patch.insert("agentVoice".into(), json!(after.agent_voice));
    }
    if before.device != after.device {
        patch.insert("device".into(), serde_json::to_value(&after.device).unwrap_or(Value::Null));
    }
    Value::Object(patch)
}

/* ------------------------------------------------------------ what it drives */

/// What the language model's worker and the voice worker are told for these settings on `specs`. Until the
/// user chooses it is the old tuning (D80, D86, D73), whatever the computer.
pub fn tuning_for(specs: &rules::Specs, settings: &Settings) -> (crate::llm::Tuning, Duration) {
    let profile = profile_on(specs, settings);
    if !profile.chosen {
        return (crate::llm::Tuning::DEFAULT, profile.voice_idle);
    }
    let mut tuning = crate::llm::Tuning::of(&profile);
    // A model the user picked by hand wins over the profile's; "off" leaves the Mac's own.
    tuning.model = settings.polish_enabled().then(|| crate::llm::known_model(&settings.polish_model));
    (tuning, profile.voice_idle)
}

/// Reads the computer, and then the settings, and works out what the workers are told. The settings are read
/// after the computer, at the moment of tuning, so a read that takes seconds (a slow `pmset`, PowerShell on a cold
/// Windows) can never apply settings that were current before it began.
fn tuning_at_the_moment(read_specs: impl FnOnce() -> rules::Specs, read_settings: impl FnOnce() -> Settings) -> (rules::Specs, Settings, crate::llm::Tuning, Duration) {
    let specs = read_specs();
    let settings = read_settings();
    let (tuning, voice_idle) = tuning_for(&specs, &settings);
    (specs, settings, tuning, voice_idle)
}

/// One tuning at a time: the one that runs last has read the settings last.
static RETUNE: Mutex<()> = Mutex::new(());

/// Tunes the workers to the settings as they are now. Returns the computer and the settings it used.
fn retune(app: &AppHandle) -> (rules::Specs, Settings) {
    let _one_at_a_time = lock(&RETUNE);
    let (specs, settings, tuning, voice_idle) = tuning_at_the_moment(current_specs, || app.state::<AppState>().settings.get());
    crate::llm::tune(tuning);
    crate::voice::set_worker_idle(voice_idle);
    (specs, settings)
}

/// Launch: on a thread of its own, reads the computer, tunes the workers to the saved choice as it is when the read
/// ends, and loads Flow's model when the profile says to. Never holds up the launch or the settings.
pub fn start(app: AppHandle) {
    std::thread::spawn(move || {
        let (specs, settings) = retune(&app);
        let models_dir = app.state::<AppState>().paths.models();
        // A model file of the settings that is not verified (changed since its hash matched, downloaded by an older
        // FlowShip, or no record this launch) is hashed now, on this thread, one at a time, the speech model first.
        let language = if settings.device.preference.is_some() && settings.polish_enabled() { crate::llm::known_model(&settings.polish_model) } else { crate::llm::model_for_this_mac() };
        crate::models::check_at_launch(&app, &models_dir, &[settings.speech_engine.as_str(), language, crate::voice::VOICE_MODEL_ID]);
        if settings.polish_enabled() && settings.cleanup == settings::CleanupLevel::Medium && profile_on(&specs, &settings).warm_language_at_launch {
            // Flow's model is warmed once its check is done (it, or the smaller one that stands in), never skipped
            // because it was still being checked when the launch looked.
            let stand_in = if language == crate::llm::QWEN3_4B { crate::llm::QWEN3_1_7B } else { crate::llm::QWEN3_4B };
            let on_disk = |id: &str| crate::models::download_spec(id).map_or(&[][..], |d| d.files).iter().any(|f| models_dir.join(f.path).exists());
            let model = if on_disk(language) { language } else { stand_in };
            let files: Vec<&'static crate::models::ModelFile> = crate::models::download_spec(model).map_or(&[][..], |d| d.files).iter().collect();
            let dir = models_dir.clone();
            crate::models::when_checked(&dir, &files, move || {
                tauri::async_runtime::spawn(async move { crate::llm::warm(&models_dir).await });
            });
        }
    });
}

/// A settings change: tunes again (to the settings as they are when the computer has been read, which may be newer
/// than `next`), and tells the windows when the animation level moved. On a thread of its own.
pub fn settings_changed(app: &AppHandle, previous: &Settings, next: &Settings) {
    let relevant = previous.device != next.device || previous.polish_model != next.polish_model || previous.language != next.language || previous.speech_engine != next.speech_engine;
    if !relevant {
        return;
    }
    let (app, previous) = (app.clone(), previous.clone());
    std::thread::spawn(move || {
        let (specs, now) = retune(&app);
        let (before, after) = (profile_on(&specs, &previous).animation, profile_on(&specs, &now).animation);
        if before != after {
            let _ = app.emit("device-profile", json!({ "animation": animation_id(after) }));
        }
    });
}

fn animation_id(a: rules::Animation) -> &'static str {
    match a {
        rules::Animation::Full => "full",
        rules::Animation::Reduced => "reduced",
    }
}

/* ------------------------------------------------------------- to the screen */

fn specs_json(s: &rules::Specs) -> Value {
    json!({
        "system": if s.system == rules::System::Windows { "windows" } else { "macos" },
        "chip": s.chip,
        "memoryGb": s.memory_gb,
        "cores": s.cores,
        "graphics": match s.graphics {
            rules::Graphics::Apple => "apple",
            rules::Graphics::Dedicated => "dedicated",
            rules::Graphics::Integrated => "integrated",
            rules::Graphics::None => "none",
        },
        "videoMemoryGb": s.video_memory_gb,
        "power": match s.power {
            rules::Power::Plugged => "plugged",
            rules::Power::Battery => "battery",
            rules::Power::Unknown => "unknown",
        },
        "freeDiskGb": s.free_disk_gb,
    })
}

/// Our name for Flow's language model (brand.json): Helm for the large one, Tiller for the small one.
fn language_model_name_of(id: &str) -> &'static str {
    if id == crate::llm::QWEN3_4B { crate::brand::shown(id, "Qwen3 4B Instruct") } else { crate::brand::shown(crate::llm::QWEN3_1_7B, "Qwen3 1.7B") }
}

/// The models a profile uses: the speech model, Flow's language model (None when the user turned it off), and
/// whether the Phonon voices are needed. For the profile in use these are the models the settings name, which is what
/// runs, a model the user picked by hand included (`apply` leaves it alone); for a profile shown as a choice, the profile's own.
pub(crate) struct Needs {
    speech: rules::SpeechModel,
    language: Option<&'static str>,
    phonon: bool,
}

pub(crate) fn needs(profile: &rules::Profile, own: Option<&Settings>) -> Needs {
    let Some(s) = own else { return Needs { speech: profile.speech, language: Some(profile.language.id()), phonon: profile.voice == rules::VoiceEngine::Phonon } };
    Needs {
        speech: rules::SpeechModel::from_id(&s.speech_engine).unwrap_or(profile.speech),
        // Polish set to Off needs no language model, chosen or not. Before the user chooses, the model is the Mac's own,
        // whatever `polishModel` says (`running_model_for`); after, the one the settings name.
        language: s.polish_enabled().then(|| if s.device.preference.is_none() { profile.language.id() } else { crate::llm::known_model(&s.polish_model) }),
        phonon: profile.voice == rules::VoiceEngine::Phonon && s.agent_voice != crate::voice::APPLE_VOICE,
    }
}

/// The models these needs call for that this build can run and that are not in `models_dir` yet.
fn missing(needs: &Needs, models_dir: &Path) -> Vec<Value> {
    let mut ids = vec![(needs.speech.id(), crate::models::speech_model(needs.speech.id()).map(|m| m.name()).unwrap_or("Speech model"))];
    if let Some(language) = needs.language {
        ids.push((language, language_model_name_of(language)));
    }
    if needs.phonon {
        ids.push((crate::voice::VOICE_MODEL_ID, crate::brand::shown(crate::voice::VOICE_MODEL_ID, "Phonon 31M voices")));
    }
    ids.into_iter()
        .filter(|(id, _)| crate::models::supported(id) && crate::models::ready_path(models_dir, id).is_none())
        .filter_map(|(id, name)| crate::models::download_spec(id).map(|spec| json!({ "id": id, "name": name, "runsOn": crate::brand::runs_on_line(id), "sizeBytes": spec.size_bytes() })))
        .collect()
}

/// Flow's language model runs on the system these specs describe: on macOS, not on Windows yet (W16, W30).
/// Keyed to the specs, which always describe the system FlowShip runs on, so the screen's figures for a
/// Windows PC leave the model out on every build and in every test (builder-windows, W38).
pub fn language_model_runs(specs: &rules::Specs) -> bool {
    specs.system == rules::System::MacOs
}

/// What the screen says a profile holds and downloads. Where the language model does not run, its weights,
/// contexts and download are left out: they are never loaded or fetched there (W38).
fn shown_figures(profile: &rules::Profile, llm: bool) -> (u32, u32, u32, bool) {
    if llm {
        return (profile.peak_mb, profile.long_peak_mb, profile.download_mb, profile.fits);
    }
    let parts = profile.memory_parts();
    let peak = parts.app + parts.speech + parts.voice + parts.wake;
    (peak, peak, profile.download_mb.saturating_sub(profile.language.download_mb()), peak <= profile.budget_mb && peak <= profile.long_budget_mb)
}

/// One profile for the screen. `own` is given for the profile in use: its language model and downloads are
/// the ones the settings name, so a model the user kept by hand is what the screen shows and says. `llm` is
/// false where Flow's language model does not run (`language_model_runs`).
fn profile_json(profile: &rules::Profile, models_dir: &Path, own: Option<&Settings>, llm: bool) -> Value {
    let mut needs = needs(profile, own);
    let speech = needs.speech;
    let language = needs.language.unwrap_or(profile.language.id());
    if !llm {
        // Never asked to download where it cannot run.
        needs.language = None;
    }
    let (peak_mb, long_peak_mb, download_mb, fits) = shown_figures(profile, llm);
    json!({
        "preference": profile.preference.id(),
        "chosen": profile.chosen,
        "speechModel": { "id": speech.id(), "name": crate::models::speech_model(speech.id()).map(|m| m.name()).unwrap_or("Speech model"), "runsOn": crate::brand::runs_on_line(speech.id()) },
        "languageModel": { "id": language, "name": language_model_name_of(language), "runsOn": crate::brand::runs_on_line(language) },
        "voice": if profile.voice == rules::VoiceEngine::Phonon { "phonon" } else { "system" },
        "contextStart": profile.context_start,
        "contextMax": profile.context_max,
        "requestMax": profile.request_max,
        "warmLanguageAtLaunch": profile.warm_language_at_launch,
        "languageIdleSeconds": profile.language_idle.as_secs(),
        "voiceIdleSeconds": profile.voice_idle.as_secs(),
        "animation": animation_id(profile.animation),
        "wake": if profile.wake == rules::WakeListening::Gated { "gated" } else { "continuous" },
        "buddyLimit": profile.buddy_limit,
        "processorOnly": profile.processor_only,
        "downloadMb": download_mb,
        "missing": missing(&needs, models_dir),
        "peakMb": peak_mb,
        "budgetMb": profile.budget_mb,
        "longPeakMb": long_peak_mb,
        "longBudgetMb": profile.long_budget_mb,
        "restingMb": profile.resting_mb,
        "fits": fits,
    })
}

/// `DeviceInfo` in bridge/areas/device.ts. `running` is the language model Flow runs now (None when none
/// is downloaded) and `downloading` the ids of the models being downloaded: what the screen says matches them.
pub fn info_json(specs: &rules::Specs, settings: &Settings, models_dir: &Path, running: Option<&str>, downloading: &[&str]) -> Value {
    let need = need_now(settings);
    let llm = language_model_runs(specs);
    let profiles: Vec<Value> = rules::Preference::ALL.iter().map(|p| profile_json(&rules::profile(specs, *p, need), models_dir, None, llm)).collect();
    json!({
        "specs": specs_json(specs),
        "preference": settings.device.preference.map(|p| p.core().id()),
        "recommended": rules::recommended_preference(specs).id(),
        "languageModelRuns": llm,
        "profiles": profiles,
        "current": profile_json(&profile_on(specs, settings), models_dir, Some(settings), llm),
        "running": running.map(|id| json!({ "id": id, "name": language_model_name_of(id), "runsOn": crate::brand::runs_on_line(id) })),
        "downloading": downloading,
    })
}

/// What is downloading now among the models a profile can need.
fn downloading_now(state: &AppState) -> Vec<&'static str> {
    crate::models::DOWNLOADS.iter().map(|d| d.id).filter(|id| state.models.progress(id).is_some()).collect()
}

/// The language model Flow runs now for these settings, if one is downloaded: what the worker will load.
/// Before the user chooses it is the Mac's own (D80), whatever `polishModel` says; after, the chosen one, with the
/// smaller model standing in while it downloads (`llm::resolve`).
pub fn running_model_for(settings: &Settings, models_dir: &Path) -> Option<&'static str> {
    let chosen = if settings.device.preference.is_some() && settings.polish_enabled() { crate::llm::known_model(&settings.polish_model) } else { crate::llm::model_for_this_mac() };
    crate::llm::resolve(models_dir, chosen, crate::llm::model_for_this_mac() == crate::llm::QWEN3_4B).map(|(id, _)| id)
}

/// Reads this computer and says what each preference means on it. Never hangs: every command that reads
/// the hardware has a timeout, and what could not be read comes back as unknown.
#[tauri::command]
pub async fn device_info(state: State<'_, AppState>) -> Result<Value, String> {
    let specs = tauri::async_runtime::spawn_blocking(fresh_specs).await.map_err(|e| e.to_string())?;
    let models_dir = state.paths.models();
    Ok(info_json(&specs, &state.settings.get(), &models_dir, running_model_for(&state.settings.get(), &models_dir), &downloading_now(&state)))
}

/// Whether a change of the device choice starts the setup's pass: only when the caller asked for it (a button that
/// said how much) and the choice needs files that are not here.
fn starts_pass(download: Option<bool>, missing: usize) -> bool {
    download.unwrap_or(false) && missing > 0
}

/// Saves the user's answer and applies it; the models and settings it decides move now, except any the user chose by hand.
/// What the choice needs that is not on this computer is fetched by the setup's one pass, and only when the caller
/// says so (`download: true`, from a button that said how much); without the flag nothing downloads. `DeviceChange` in
/// bridge/areas/device.ts.
#[tauri::command]
pub async fn device_set_preference(app: AppHandle, state: State<'_, AppState>, preference: String, download: Option<bool>) -> Result<Value, String> {
    let chosen = rules::Preference::from_id(&preference).ok_or("That is not one of the three choices.")?;
    let specs = tauri::async_runtime::spawn_blocking(fresh_specs).await.map_err(|e| e.to_string())?;
    let before = state.settings.get();
    let mut with = before.clone();
    with.device.preference = Some(Preference::from_core(chosen));
    let owns_defaults = before.device.applied == settings::device::Applied::default() && !crate::commands::onboarding_done(&state);
    let polish_default = crate::llm::model_for_this_mac();
    let (after, moved) = apply(&with, &Context { specs: &specs, llm_available: crate::llm::available(), polish_default, owns_defaults });
    crate::commands::settings_set(app.clone(), state.clone(), patch_between(&before, &after)).await?;

    // What the choice needs and is not on the disk is fetched by the setup's one pass, the same one the setup runs, for
    // the difference only, and only from a button that said how much (no flag, or `download: false`, saves the choice alone).
    let now = state.settings.get();
    let models_dir = state.paths.models();
    // A stopped download of a model this choice no longer needs leaves nothing on the disk.
    let (dir2, now2, specs2) = (models_dir.clone(), now.clone(), specs.clone());
    tauri::async_runtime::spawn_blocking(move || install::tidy(&dir2, &now2, &specs2)).await.map_err(|e| e.to_string())?;
    let profile = profile_on(&specs, &now);
    let missing = deps::missing(&deps::needed(&profile, &now, specs.system), &models_dir);
    let pass = if starts_pass(download, missing.len()) {
        let app2 = app.clone();
        Some(tauri::async_runtime::spawn_blocking(move || install::start(&app2, false)).await.map_err(|e| e.to_string())?)
    } else {
        None
    };
    let started: Vec<&str> = if pass.as_ref().is_some_and(|p| p.phase == install::Phase::Running) { missing.iter().map(|(id, _)| *id).collect() } else { Vec::new() };
    if profile.warm_language_at_launch && now.polish_enabled() && now.cleanup == settings::CleanupLevel::Medium && !moved.changed.is_empty() {
        let dir = models_dir.clone();
        tauri::async_runtime::spawn(async move { crate::llm::warm(&dir).await });
    }
    let running = running_model_for(&now, &models_dir);
    Ok(json!({
        "info": info_json(&specs, &now, &models_dir, running, &downloading_now(&state)),
        "changed": moved.changed,
        "kept": moved.kept,
        "downloading": started,
        "install": pass,
    }))
}
