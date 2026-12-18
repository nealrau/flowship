//! Settings: mirrors the `Settings` type in `apps/desktop/src/bridge/types.ts`
//! field for field (camelCase JSON), with the same defaults as the browser
//! mock. Stored as `settings.json` in the data folder and saved atomically
//! (write to a temporary file, then rename).

use flowship_core::{Cleanup, StyleCategory, Tone};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::RwLock;

// Flow upgrade areas: one file and one `Settings` field per area, so areas
// change apart (docs/flow-upgrade/contracts.md).
pub mod abilities;
pub mod browser;
pub mod buddies;
pub mod device;
pub mod emergency;
pub mod ghost;
pub mod hear;
pub mod plan;
pub mod privacy;
pub mod providers;
pub mod triggers;
pub mod updates;
pub mod voices;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PushKey {
    Fn,
    RightOption,
    RightCommand,
    F19,
    CtrlWin,
}

impl PushKey {
    pub fn trigger(self) -> crate::platform::Trigger {
        use crate::platform::Trigger;
        match self {
            PushKey::Fn => Trigger::Fn,
            PushKey::RightOption => Trigger::RightOption,
            PushKey::RightCommand => Trigger::RightCommand,
            PushKey::F19 => Trigger::F19,
            PushKey::CtrlWin => Trigger::CtrlWin,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HandsFree {
    pub double_tap: bool,
    pub with_space: bool,
}

impl Default for HandsFree {
    fn default() -> Self {
        HandsFree { double_tap: true, with_space: true }
    }
}

/// The modifier held with the trigger for a voice edit of the selection.
/// Control is Agent mode unless voice edits are set to it (Step 1:
/// `flowship_core::bindings::modifier_function`). On Windows, Control
/// stands for Alt, and Option is not offered.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CommandModifier {
    Control,
    Option,
    Off,
}

impl CommandModifier {
    pub fn voice_edit_key(self) -> flowship_core::bindings::VoiceEditKey {
        use flowship_core::bindings::VoiceEditKey;
        match self {
            CommandModifier::Control => VoiceEditKey::Primary,
            CommandModifier::Option => VoiceEditKey::Secondary,
            CommandModifier::Off => VoiceEditKey::Off,
        }
    }
}

/// The voice edit key of a fresh install: fn + Option on a Mac, so fn +
/// Control is Agent mode. Windows keeps Alt for voice edits until its own
/// keys are set (Step 10).
fn default_command_modifier() -> CommandModifier {
    if cfg!(target_os = "windows") { CommandModifier::Control } else { CommandModifier::Option }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BubbleMode {
    Always,
    WhileDictating,
    Never,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CleanupLevel {
    None,
    Light,
    Medium,
}

/// Where Prompt Mode's prompt is shaped. Settings shows two choices, On device and Cloud; `Auto` is the value until
/// the person picks one, and means Cloud when a provider key or Premium is set up, else On device.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PromptRefinement {
    #[default]
    Auto,
    /// FlowShip's own rules lay the prompt out on this Mac, at once; nothing leaves it.
    OnDevice,
    /// The words of that one dictation go to the provider of the person's key (or Premium), which shapes them
    /// within about 2.5 s; the rules' prompt is used when it is slower, unreachable, or its answer is refused.
    Cloud,
}

impl PromptRefinement {
    /// True when Prompt Mode's words go to a cloud model, given whether a key or Premium is set up.
    pub fn cloud(self, provider_ready: bool) -> bool {
        match self {
            PromptRefinement::Auto | PromptRefinement::Cloud => provider_ready,
            PromptRefinement::OnDevice => false,
        }
    }
}

impl CleanupLevel {
    pub fn core(self) -> Cleanup {
        match self {
            CleanupLevel::None => Cleanup::None,
            CleanupLevel::Light => Cleanup::Light,
            CleanupLevel::Medium => Cleanup::Medium,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum StyleTone {
    Formal,
    Casual,
    VeryCasual,
    Excited,
}

impl StyleTone {
    pub fn core(self) -> Tone {
        match self {
            StyleTone::Formal => Tone::Formal,
            StyleTone::Casual => Tone::Casual,
            StyleTone::VeryCasual => Tone::VeryCasual,
            StyleTone::Excited => Tone::Excited,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            StyleTone::Formal => "formal",
            StyleTone::Casual => "casual",
            StyleTone::VeryCasual => "very-casual",
            StyleTone::Excited => "excited",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Styles {
    pub personal: StyleTone,
    pub work: StyleTone,
    pub email: StyleTone,
    pub other: StyleTone,
}

impl Default for Styles {
    fn default() -> Self {
        // Everywhere but personal messages, sentences keep their periods.
        Styles { personal: StyleTone::Casual, work: StyleTone::Formal, email: StyleTone::Formal, other: StyleTone::Formal }
    }
}

impl Styles {
    /// The user's tone for a style category; `None` for categories that get no style (code, terminals, AI chat).
    pub fn for_category(&self, category: StyleCategory) -> Option<StyleTone> {
        match category {
            StyleCategory::Personal => Some(self.personal),
            StyleCategory::Work => Some(self.work),
            StyleCategory::Email => Some(self.email),
            StyleCategory::Other => Some(self.other),
            StyleCategory::None => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Theme {
    System,
    Light,
    Dark,
}

/// How Agent runs a plan (D66). Watch: apps come forward and Flow's cursor
/// shows each step. Ghost: work stays in the background where the system
/// allows. Neither mode moves the user's real cursor. Ghost was called Ninja
/// before: settings that still say "ninja" load as Ghost (alias) and are
/// saved as "ghost".
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AgentExecution {
    #[default]
    Watch,
    #[serde(alias = "ninja")]
    Ghost,
}

/// How fast Flow works on a screen task (`flowship_core::goal::Pace`): Fast
/// is the speed Flow always had; Deliberate is a pace the person can follow
/// (a slower cursor, a short look at each new page, one action at a time). A
/// request can ask for another pace for one task, or say "from now on" to
/// change this setting.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AgentPace {
    #[default]
    Fast,
    Balanced,
    Deliberate,
}

impl AgentPace {
    pub fn id(self) -> &'static str {
        match self {
            AgentPace::Fast => "fast",
            AgentPace::Balanced => "balanced",
            AgentPace::Deliberate => "deliberate",
        }
    }
}

/// When Agent pauses for the user's OK (`flowship_core::permissions`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AgentPermission {
    Manual,
    #[default]
    Auto,
    Rogue,
    Custom,
}

impl AgentPermission {
    pub fn core(self) -> flowship_core::permissions::PermissionMode {
        use flowship_core::permissions::PermissionMode;
        match self {
            AgentPermission::Manual => PermissionMode::Manual,
            AgentPermission::Auto => PermissionMode::Auto,
            AgentPermission::Rogue => PermissionMode::Rogue,
            AgentPermission::Custom => PermissionMode::Custom,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RuleChoice {
    #[default]
    Ask,
    Allow,
}

impl RuleChoice {
    fn core(self) -> flowship_core::permissions::Rule {
        match self {
            RuleChoice::Ask => flowship_core::permissions::Rule::Ask,
            RuleChoice::Allow => flowship_core::permissions::Rule::Allow,
        }
    }
}

/// Custom mode's rule for each kind of step.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RiskRules {
    pub read: RuleChoice,
    pub change: RuleChoice,
    pub install: RuleChoice,
    pub delete: RuleChoice,
    pub send: RuleChoice,
    pub spend: RuleChoice,
    pub settings: RuleChoice,
}

impl Default for RiskRules {
    fn default() -> Self {
        RiskRules { read: RuleChoice::Allow, change: RuleChoice::Ask, install: RuleChoice::Ask, delete: RuleChoice::Ask, send: RuleChoice::Ask, spend: RuleChoice::Ask, settings: RuleChoice::Ask }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AgentCustomRules {
    pub by_risk: RiskRules,
    pub trusted_folders: Vec<String>,
    pub trusted_sites: Vec<String>,
    pub always_ask_tools: Vec<String>,
}

impl AgentCustomRules {
    pub fn core(&self) -> flowship_core::permissions::CustomRules {
        let r = &self.by_risk;
        flowship_core::permissions::CustomRules {
            read: r.read.core(),
            change: r.change.core(),
            install: r.install.core(),
            delete: r.delete.core(),
            send: r.send.core(),
            spend: r.spend.core(),
            settings: r.settings.core(),
            trusted_folders: self.trusted_folders.clone(),
            trusted_sites: self.trusted_sites.clone(),
            always_ask_tools: self.always_ask_tools.clone(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum UpdateChannel {
    Stable,
    Dev,
}

impl UpdateChannel {
    pub fn id(self) -> &'static str {
        match self {
            UpdateChannel::Stable => "stable",
            UpdateChannel::Dev => "dev",
        }
    }

    pub fn core(self) -> flowship_core::update::Channel {
        match self {
            UpdateChannel::Stable => flowship_core::update::Channel::Stable,
            UpdateChannel::Dev => flowship_core::update::Channel::Dev,
        }
    }
}

/// Model ids, shared with `models.rs`.
pub const APPLE_SPEECH: &str = "apple-speech";
/// NVIDIA Parakeet TDT 0.6B v2: English, the default for English (D74).
pub const PARAKEET_V2: &str = "parakeet-tdt-0.6b-v2";
/// NVIDIA Parakeet TDT 0.6B v3: 25 European languages.
pub const PARAKEET_V3: &str = "parakeet-tdt-0.6b-v3";
/// OpenAI Whisper large-v3-turbo: about 100 languages, for the rest.
pub const WHISPER_TURBO: &str = "whisper-large-v3-turbo";
/// Apple's on-device model, the polish model before D80; settings that still name it move to Flow's own.
pub const APPLE_FOUNDATION: &str = "apple-foundation";

/// The languages Parakeet TDT 0.6B v3 understands (ISO 639-1, its model card).
pub const PARAKEET_V3_LANGUAGES: &[&str] = &["bg", "hr", "cs", "da", "nl", "en", "et", "fi", "fr", "de", "el", "hu", "it", "lv", "lt", "mt", "pl", "pt", "ro", "ru", "sk", "sl", "es", "sv", "uk"];

/// The open speech model FlowShip picks for a person whose system languages
/// are these, most preferred first (D74). English: Parakeet v2, or v3 when
/// another of v3's languages is also listed, since v3 covers English too. One
/// of v3's 25 languages first: v3. Anything else: Whisper large-v3-turbo.
pub fn speech_engine_for(languages: &[String]) -> &'static str {
    let codes: Vec<String> = languages.iter().filter_map(|l| primary_language(l)).collect();
    match codes.first().map(String::as_str) {
        None | Some("en") => {
            let european = codes.iter().any(|c| c != "en" && PARAKEET_V3_LANGUAGES.contains(&c.as_str()));
            if european { PARAKEET_V3 } else { PARAKEET_V2 }
        }
        Some(code) if PARAKEET_V3_LANGUAGES.contains(&code) => PARAKEET_V3,
        Some(_) => WHISPER_TURBO,
    }
}

/// "en-US" and "en_GB" give "en"; "zh-Hant-TW" gives "zh".
fn primary_language(locale: &str) -> Option<String> {
    let code = locale.trim().split(['-', '_']).next()?.to_ascii_lowercase();
    (code.len() >= 2 && code.chars().all(|c| c.is_ascii_alphabetic())).then_some(code)
}

/// The system's preferred languages, most preferred first ("en-US", "fr-FR").
pub fn system_languages() -> Vec<String> {
    #[cfg(target_os = "macos")]
    {
        use core_foundation::array::{CFArray, CFArrayRef};
        use core_foundation::base::TCFType;
        use core_foundation::string::CFString;
        #[link(name = "CoreFoundation", kind = "framework")]
        unsafe extern "C" {
            fn CFLocaleCopyPreferredLanguages() -> CFArrayRef;
        }
        let array = unsafe { CFLocaleCopyPreferredLanguages() };
        if array.is_null() {
            return Vec::new();
        }
        // The Copy rule: this function owns the array it was given.
        let array: CFArray<CFString> = unsafe { CFArray::wrap_under_create_rule(array) };
        array.iter().map(|s| s.to_string()).collect()
    }
    #[cfg(target_os = "windows")]
    {
        // LOCALE_NAME_MAX_LENGTH is 85 characters, the terminating zero included.
        let mut name = [0u16; 85];
        let len = unsafe { windows::Win32::Globalization::GetUserDefaultLocaleName(&mut name) };
        if len <= 1 {
            return Vec::new();
        }
        vec![String::from_utf16_lossy(&name[..len as usize - 1])]
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        std::env::var("LANG").map(|l| vec![l]).unwrap_or_default()
    }
}

/// Whether `id` names a speech model this system can run.
pub fn is_speech_engine(id: &str) -> bool {
    matches!(id, PARAKEET_V2 | PARAKEET_V3 | WHISPER_TURBO) || (id == APPLE_SPEECH && cfg!(target_os = "macos"))
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub push_key: PushKey,
    pub hands_free: HandsFree,
    pub command_modifier: CommandModifier,
    pub sounds: bool,
    /// 0..1
    pub sound_volume: f64,
    pub bubble: BubbleMode,
    pub cleanup: CleanupLevel,
    pub backtrack: bool,
    pub spoken_formatting: bool,
    /// Names from context, app-aware style, and Prompt Mode in AI chat apps.
    pub smart_mode: bool,
    /// Prompt Mode inside Smart mode.
    pub prompt_mode: bool,
    /// Where Prompt Mode shapes the prompt: on this Mac or with the person's cloud provider.
    pub prompt_refinement: PromptRefinement,
    pub learn_corrections: bool,
    pub styles: Styles,
    /// "auto" or a BCP 47 locale such as "en-US".
    pub language: String,
    /// A speech model id from `models.rs`.
    pub speech_engine: String,
    /// A language model id from `models.rs`, or "off".
    pub polish_model: String,
    /// 0 keeps history forever.
    pub history_retention_days: u32,
    pub launch_at_login: bool,
    pub theme: Theme,
    /// What FlowShip calls the person in greetings. Starts as the first name
    /// of the Mac account; whatever they set later is kept, empty included.
    pub display_name: String,
    pub check_for_updates: bool,
    pub update_channel: UpdateChannel,
    pub agent_execution: AgentExecution,
    /// Flow's pace on screen tasks (Settings > Flow > Behavior). Fast by default.
    pub agent_pace: AgentPace,
    pub agent_permission: AgentPermission,
    pub agent_custom_rules: AgentCustomRules,
    /// Folders Agent's file tools may touch (D71). `~` is the home folder.
    pub agent_folders: Vec<String>,
    /// Agent plans with the provider of a saved Code key (Anthropic first)
    /// instead of the on-device model. Off by default; it leaves the device.
    pub agent_remote_model: bool,
    /// Let other agents (Claude Code, Codex, any MCP client) use Flow (D72). Off by default.
    pub mcp_enabled: bool,
    /// Permission mode for what other agents ask Flow to do; Custom uses `agent_custom_rules`.
    pub mcp_permission: AgentPermission,
    /// Agent says its replies out loud (D68); they are always shown too.
    pub speak_replies: bool,
    /// While Flow works on a task it keeps listening: what the person says is a
    /// note to the task, and "stop", "wait" and "go on" act at once
    /// (`crate::converse`). The speech stays on this Mac. On by default.
    pub agent_listen_during_tasks: bool,
    /// Flow says a short word on how a task is going at a few moments (a new
    /// app, now and then what it is doing). Off by default.
    pub agent_spoken_progress: bool,
    /// A voice id from `voice_list`.
    pub agent_voice: String,
    /// The chosen voice's pace, 0.8 to 1.6 (1 is its natural pace; 1.2 by default: at 1,
    /// Flow sounded slow). Each voice's own tuning is in `voices`; this copy of the
    /// chosen voice's pace is what earlier builds read.
    pub voice_pace: f64,
    /// The pace was looked at since the default became 1.2; settings saved by
    /// earlier builds hold the old default of 1 and are moved up once.
    #[serde(default)]
    pub voice_pace_v2: bool,
    /// Cleanup was looked at since Medium became the default (D80, with Flow's
    /// own model fixing grammar and punctuation); Light from earlier builds moves up once.
    #[serde(default)]
    pub cleanup_v2: bool,
    /// The keys were looked at since Agent mode became fn + Control (Step 1).
    /// Settings saved by earlier builds move once: voice edits from Control
    /// to Option (a Mac), and the old default fn + A for Flow goes.
    #[serde(default)]
    pub agent_keys_v1: bool,
    /// What Flow may learn from this Mac (D83).
    pub context: ContextSettings,
    /// Saying the wake word while dictating hands what follows to Flow (D85).
    pub wake_enabled: bool,
    /// "Hey Flow" unless the user chose their own words.
    pub wake_word: String,
    /// Obvious mode: a plain, harmless request ("play some Christmas music")
    /// runs from a fixed recipe instead of being planned by a model
    /// (docs/obvious-mode.md). On unless the user turns it off.
    pub obvious_mode: bool,
    /// Smart parsing: a request said while dictating without the wake word
    /// ("open Safari") goes to Flow, and Flow asks when it could be either.
    pub smart_requests: bool,
    /// Trigger keys and the wake word (idea 1). A settings file from before
    /// chords reads `upgraded()`, so the upgrade changes no key.
    #[serde(default = "triggers::TriggerSettings::upgraded")]
    pub triggers: triggers::TriggerSettings,
    /// Ghost mode, its indicator and the approval queue (ideas 3 and 4).
    pub ghost: ghost::GhostSettings,
    /// Provider behavior and automatic model selection (ideas 5 and 6).
    pub providers: providers::ProviderSettings,
    /// Flow Buddies (idea 7).
    pub buddies: buddies::BuddySettings,
    /// The account and the Free and Premium tiers (idea 8).
    pub plan: plan::PlanSettings,
    /// The device setup (ideas 10 and 11).
    pub device: device::DeviceSettings,
    /// Personal data and what may go to a cloud model (idea 14).
    pub privacy: privacy::PrivacySettings,
    /// The Chrome extension and MCP setup (ideas 12 and 13).
    pub browser: browser::BrowserSettings,
    /// Flow hearing the Mac's own sound during a task (the `hear` tool).
    pub hear: hear::HearSettings,
    /// Updates and the Dev and Stable channels (idea 15).
    pub updates: updates::UpdateSettings,
    /// How each of Flow's voices is tuned (docs/voices.md). A settings file from
    /// before tunings reads `from_before()`, and its one pace goes to every voice.
    #[serde(default = "voices::VoiceSettings::from_before")]
    pub voices: voices::VoiceSettings,
    /// Flow can draw on the screen and search the web (agent/draw.rs, agent/web.rs). Both on by default.
    pub abilities: abilities::AbilitySettings,
    /// The emergency stop's key and count (emergency.rs).
    pub emergency: emergency::EmergencySettings,
}

/// The wake word everyone starts with: "Hey" and the assistant's name (D85).
pub fn default_wake_word() -> String {
    format!("Hey {}", crate::brand::assistant_name())
}

/// Longest wake word kept.
const MAX_WAKE: usize = 40;

/// What Flow may learn from this Mac (D83). Nothing is read until the user
/// allows it; each source can be turned off on its own, which forgets what
/// it found.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ContextSettings {
    /// The user allowed Flow to learn names and words from this Mac.
    pub allowed: bool,
    /// The user answered the question (Allow or Not now), so Home stops asking.
    pub asked: bool,
    /// Names of people in Contacts.
    pub contacts: bool,
    /// Names of installed apps.
    pub apps: bool,
    /// Names of folders, and names in file names, in the approved folders and
    /// project folders (never what is inside a file).
    pub folders: bool,
    /// Names of sites, from browser history.
    pub browser: bool,
    /// Apps, sites, and names that come up while the user dictates.
    pub dictation: bool,
    /// Names the user's Agent requests mention.
    pub tasks: bool,
}

impl Default for ContextSettings {
    fn default() -> Self {
        ContextSettings { allowed: false, asked: false, contacts: true, apps: true, folders: true, browser: true, dictation: true, tasks: true }
    }
}

/// The default voice (D70).
pub const DEFAULT_VOICE: &str = "phonon-hadley";

/// Longest display name kept.
const MAX_NAME: usize = 60;

/// The first word of the Mac account's full name (NSFullUserName), for the
/// greeting; empty when there is none or off macOS.
pub fn account_first_name() -> String {
    #[cfg(target_os = "macos")]
    {
        use objc2::rc::Retained;
        use objc2_foundation::NSString;
        #[link(name = "Foundation", kind = "framework")]
        unsafe extern "C" {
            fn NSFullUserName() -> *mut NSString;
        }
        let full = objc2::rc::autoreleasepool(|_| {
            // SAFETY: NSFullUserName returns an autoreleased NSString (or nil),
            // retained here before the pool drains.
            let name: Option<Retained<NSString>> = unsafe { Retained::retain_autoreleased(NSFullUserName()) };
            name.map(|n| n.to_string()).unwrap_or_default()
        });
        first_name(&full)
    }
    #[cfg(target_os = "windows")]
    {
        // The account's display name (idea 9).
        crate::platform::windows::own_full_name().map(|full| first_name(&full)).unwrap_or_default()
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        String::new()
    }
}

/// "Ada Lovelace" gives "Ada".
fn first_name(full: &str) -> String {
    full.split_whitespace().next().unwrap_or_default().chars().take(MAX_NAME).collect()
}

fn default_agent_folders() -> Vec<String> {
    ["~/Desktop", "~/Documents", "~/Downloads"].iter().map(|f| f.to_string()).collect()
}

impl Default for Settings {
    fn default() -> Self {
        let windows = cfg!(target_os = "windows");
        Settings {
            push_key: if windows { PushKey::CtrlWin } else { PushKey::Fn },
            hands_free: HandsFree::default(),
            command_modifier: default_command_modifier(),
            sounds: true,
            sound_volume: 0.6,
            bubble: BubbleMode::WhileDictating,
            cleanup: CleanupLevel::Medium,
            backtrack: true,
            spoken_formatting: true,
            smart_mode: true,
            prompt_mode: true,
            prompt_refinement: PromptRefinement::Auto,
            learn_corrections: true,
            styles: Styles::default(),
            language: "auto".into(),
            // An open model everywhere, picked by the system language (D74). Apple
            // speech stays a choice in Settings on macOS; nothing switches to it.
            speech_engine: speech_engine_for(&system_languages()).into(),
            // Flow's own on-device model, the size that suits this Mac (D80).
            // Flow's on-device model does not run on Windows yet (idea 9): its
            // worker is built without llama.cpp there, so polish stays off.
            polish_model: if windows { "off".into() } else { crate::llm::model_for_this_mac().into() },
            history_retention_days: 30,
            launch_at_login: true,
            theme: Theme::System,
            display_name: account_first_name(),
            check_for_updates: true,
            update_channel: UpdateChannel::Stable,
            agent_execution: AgentExecution::Watch,
            agent_pace: AgentPace::Fast,
            agent_permission: AgentPermission::Auto,
            agent_custom_rules: AgentCustomRules::default(),
            agent_folders: default_agent_folders(),
            agent_remote_model: false,
            mcp_enabled: false,
            mcp_permission: AgentPermission::Auto,
            speak_replies: true,
            agent_listen_during_tasks: true,
            agent_spoken_progress: false,
            agent_voice: DEFAULT_VOICE.into(),
            voice_pace: 1.2,
            voice_pace_v2: true,
            cleanup_v2: true,
            agent_keys_v1: true,
            context: ContextSettings::default(),
            wake_enabled: true,
            wake_word: default_wake_word(),
            obvious_mode: true,
            smart_requests: true,
            triggers: Default::default(),
            ghost: Default::default(),
            providers: Default::default(),
            buddies: Default::default(),
            plan: Default::default(),
            device: Default::default(),
            privacy: Default::default(),
            browser: Default::default(),
            hear: Default::default(),
            updates: Default::default(),
            voices: Default::default(),
            abilities: Default::default(),
            emergency: Default::default(),
        }
    }
}

impl Settings {
    /// Clamps values the UI could send out of range.
    pub fn normalized(mut self) -> Settings {
        if !self.sound_volume.is_finite() {
            self.sound_volume = 0.6;
        }
        self.sound_volume = self.sound_volume.clamp(0.0, 1.0);
        self.history_retention_days = self.history_retention_days.min(3650);
        if self.language.trim().is_empty() {
            self.language = "auto".into();
        }
        if !is_speech_engine(self.speech_engine.trim()) {
            self.speech_engine = speech_engine_for(&system_languages()).into();
        }
        self.polish_model = polish_model_for(&self.polish_model, crate::llm::RUNS_HERE);
        if !self.voice_pace.is_finite() {
            self.voice_pace = 1.2;
        }
        if !self.voice_pace_v2 {
            if (self.voice_pace - 1.0).abs() < f64::EPSILON {
                self.voice_pace = 1.2;
            }
            self.voice_pace_v2 = true;
        }
        self.voice_pace = self.voice_pace.clamp(0.8, 1.6);
        if !self.cleanup_v2 {
            if self.cleanup == CleanupLevel::Light {
                self.cleanup = CleanupLevel::Medium;
            }
            self.cleanup_v2 = true;
        }
        if !self.agent_keys_v1 {
            // Control was the voice edit key by default; it is Agent mode now (Step 1).
            if self.command_modifier == CommandModifier::Control && !cfg!(target_os = "windows") {
                self.command_modifier = CommandModifier::Option;
            }
            self.triggers.bindings = triggers::to_settings(&flowship_core::bindings::without_old_agent_default(&self.triggers.list()));
            self.agent_keys_v1 = true;
        }
        if self.agent_voice.trim().is_empty() {
            self.agent_voice = DEFAULT_VOICE.into();
        }
        self.display_name = self.display_name.trim().chars().take(MAX_NAME).collect();
        self.wake_word = self.wake_word.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(MAX_WAKE).collect();
        if !self.wake_word.chars().any(char::is_alphanumeric) {
            self.wake_word = default_wake_word();
        }
        self.agent_folders = self.agent_folders.iter().map(|f| f.trim().to_string()).filter(|f| !f.is_empty()).collect();
        self.triggers = self.triggers.normalized();
        self.emergency = self.emergency.normalized(self.push_key);
        self.ghost = self.ghost.normalized();
        self.providers = self.providers.normalized();
        self.buddies = self.buddies.normalized();
        self.plan = self.plan.normalized();
        self.device = self.device.normalized();
        self.privacy = self.privacy.normalized();
        self.browser = self.browser.normalized();
        self.abilities = self.abilities.normalized();
        self.hear = self.hear.normalized();
        self.updates = self.updates.normalized();
        self.voices = self.voices.normalized(self.voice_pace, &crate::voice::voice_ids());
        self.voice_pace = self.voices.tuning(&self.agent_voice).pace;
        self
    }

    pub fn polish_enabled(&self) -> bool {
        self.polish_model != "off"
    }
}

/// The language model setting as this system can use it. Where Flow's model
/// does not run (`runs_here` false: Windows, idea 9), every saved value is
/// "off", so Settings never shows a model that never polishes. Elsewhere an
/// empty value is "off", and Apple's model (no longer offered, D80) or an
/// unknown value becomes Flow's own model for this Mac.
fn polish_model_for(saved: &str, runs_here: bool) -> String {
    if !runs_here || saved.trim().is_empty() {
        return "off".into();
    }
    if saved == APPLE_FOUNDATION || (saved != "off" && saved != crate::llm::QWEN3_4B && saved != crate::llm::QWEN3_1_7B) {
        return crate::llm::model_for_this_mac().into();
    }
    saved.into()
}

/// Merges a JSON patch (a partial `Settings` from the UI) into a full settings
/// value. Objects merge key by key; anything else replaces. `null` leaves the
/// field unchanged.
pub fn merge_patch(base: &Settings, patch: &serde_json::Value) -> Result<Settings, String> {
    let mut value = serde_json::to_value(base).map_err(|e| e.to_string())?;
    merge_json(&mut value, patch);
    let mut merged: Settings = serde_json::from_value(value).map_err(|e| format!("Those settings are not valid: {e}"))?;
    // A pace sent the old way (one for all voices) sets the chosen voice's pace.
    if patch.get("voices").is_none()
        && let Some(pace) = patch.get("voicePace").and_then(serde_json::Value::as_f64)
    {
        let voice = merged.agent_voice.clone();
        merged.voices.set_pace(&voice, pace);
    }
    Ok(merged.normalized())
}

fn merge_json(target: &mut serde_json::Value, patch: &serde_json::Value) {
    match (target, patch) {
        (serde_json::Value::Object(t), serde_json::Value::Object(p)) => {
            for (k, v) in p {
                if v.is_null() {
                    continue;
                }
                match t.get_mut(k) {
                    Some(existing) if existing.is_object() && v.is_object() => merge_json(existing, v),
                    _ => {
                        t.insert(k.clone(), v.clone());
                    }
                }
            }
        }
        (t, p) if !p.is_null() => *t = p.clone(),
        _ => {}
    }
}

/// The live settings plus where they are saved.
pub struct SettingsStore {
    path: PathBuf,
    current: RwLock<Settings>,
}

impl SettingsStore {
    /// Loads settings, falling back to defaults. A file that cannot be parsed is
    /// kept next to the original as `settings.json.bad` and replaced with defaults.
    pub fn load(path: PathBuf) -> SettingsStore {
        let settings = match std::fs::read_to_string(&path) {
            Ok(text) => match serde_json::from_str::<Settings>(&text) {
                Ok(s) => s.normalized(),
                Err(e) => {
                    log::warn!("settings.json could not be read ({e}); using defaults");
                    let _ = std::fs::rename(&path, path.with_extension("json.bad"));
                    Settings::default()
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Settings::default(),
            Err(e) => {
                log::warn!("settings.json could not be opened ({e}); using defaults");
                Settings::default()
            }
        };
        let store = SettingsStore { path, current: RwLock::new(settings) };
        if !store.path.exists()
            && let Err(e) = store.save()
        {
            log::warn!("could not write default settings: {e}");
        }
        store
    }

    pub fn get(&self) -> Settings {
        match self.current.read() {
            Ok(s) => s.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    /// Applies a patch, saves, and returns (previous, new).
    pub fn apply_patch(&self, patch: &serde_json::Value) -> Result<(Settings, Settings), String> {
        let previous = self.get();
        let next = merge_patch(&previous, patch)?;
        self.replace(next.clone())?;
        Ok((previous, next))
    }

    pub fn replace(&self, next: Settings) -> Result<(), String> {
        match self.current.write() {
            Ok(mut s) => *s = next,
            Err(poisoned) => *poisoned.into_inner() = next,
        }
        self.save()
    }

    pub fn save(&self) -> Result<(), String> {
        let text = serde_json::to_string_pretty(&self.get()).map_err(|e| e.to_string())?;
        write_atomic(&self.path, text.as_bytes()).map_err(|e| format!("Could not save settings: {e}"))
    }
}

/// The key-value flag that records the one-time move below.
pub const OPEN_SPEECH_MOVED: &str = "speech.open-default";

/// Apple speech was the default speech engine on macOS until D74. Settings
/// saved then name it whether or not the person ever chose it, so once, at the
/// first start of a build with the open default, `apple-speech` becomes the
/// open model for the system language. Choosing Apple speech in Settings
/// afterwards sticks: the flag keeps this from running again. Returns the new
/// engine when it moved.
pub fn move_to_open_speech(store: &SettingsStore, done: bool, languages: &[String]) -> Option<&'static str> {
    if done || store.get().speech_engine != APPLE_SPEECH {
        return None;
    }
    let engine = speech_engine_for(languages);
    match store.apply_patch(&serde_json::json!({ "speechEngine": engine })) {
        Ok(_) => Some(engine),
        Err(e) => {
            log::warn!("could not move the speech engine to the open model: {e}");
            None
        }
    }
}

/// Writes a file so readers never see a half-written version.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension(format!("tmp-{}", std::process::id()));
    {
        let mut file = std::fs::File::create(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
    }
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn defaults_match_the_mock() {
        let s = Settings::default();
        let v = serde_json::to_value(&s).unwrap();
        assert_eq!(v["smartMode"], json!(true));
        assert_eq!(v["promptMode"], json!(true));
        assert_eq!(v["updateChannel"], json!("stable"));
        assert_eq!(v["cleanup"], json!("medium"));
        assert_eq!(v["handsFree"], json!({ "doubleTap": true, "withSpace": true }));
        // fn + Control is Agent mode (Step 1); voice edits are fn + Option on a Mac, Alt on Windows.
        assert_eq!(v["commandModifier"], if cfg!(target_os = "windows") { json!("control") } else { json!("option") });
        assert_eq!(v["soundVolume"], json!(0.6));
        assert_eq!(v["bubble"], json!("while-dictating"));
        assert_eq!(v["styles"], json!({ "personal": "casual", "work": "formal", "email": "formal", "other": "formal" }));
        assert_eq!(v["language"], json!("auto"));
        assert_eq!(v["historyRetentionDays"], json!(30));
        assert_eq!(v["launchAtLogin"], json!(true));
        assert_eq!(v["theme"], json!("system"));
        assert_eq!(v["checkForUpdates"], json!(true));
        assert_eq!(v["agentExecution"], json!("watch"));
        assert_eq!(v["agentPace"], json!("fast"));
        assert_eq!(v["agentPermission"], json!("auto"));
        assert_eq!(
            v["agentCustomRules"],
            json!({
                "byRisk": { "read": "allow", "change": "ask", "install": "ask", "delete": "ask", "send": "ask", "spend": "ask", "settings": "ask" },
                "trustedFolders": [], "trustedSites": [], "alwaysAskTools": []
            })
        );
        assert_eq!(v["agentFolders"], json!(["~/Desktop", "~/Documents", "~/Downloads"]));
        assert_eq!(v["agentRemoteModel"], json!(false));
        assert_eq!(v["mcpEnabled"], json!(false));
        assert_eq!(v["mcpPermission"], json!("auto"));
        assert_eq!(v["speakReplies"], json!(true));
        assert_eq!(v["agentVoice"], json!("phonon-hadley"));
        assert_eq!(v["voicePace"], json!(1.2));
        assert_eq!((v["wakeEnabled"].clone(), v["wakeWord"].clone()), (json!(true), json!("Hey Flow")));
        assert_eq!(v["obviousMode"], json!(true));
        assert_eq!(v["context"], json!({ "allowed": false, "asked": false, "contacts": true, "apps": true, "folders": true, "browser": true, "dictation": true, "tasks": true }));
        if cfg!(target_os = "windows") {
            assert_eq!(v["pushKey"], json!("ctrl-win"));
            assert_eq!(v["polishModel"], json!("off"));
        } else {
            assert_eq!(v["pushKey"], json!("fn"));
            assert_eq!(v["polishModel"], json!(crate::llm::model_for_this_mac()));
        }
        // An open model on every system, never Apple speech (D74).
        assert_eq!(v["speechEngine"], json!(speech_engine_for(&system_languages())));
        assert_ne!(v["speechEngine"], json!(APPLE_SPEECH));
        if cfg!(target_os = "macos") {
            assert!(!system_languages().is_empty(), "macOS always lists at least one language");
        }
    }

    #[test]
    fn every_ts_field_is_present() {
        let v = serde_json::to_value(Settings::default()).unwrap();
        let fields = [
            "pushKey",
            "handsFree",
            "commandModifier",
            "sounds",
            "soundVolume",
            "bubble",
            "cleanup",
            "backtrack",
            "spokenFormatting",
            "smartMode",
            "promptMode",
            "promptRefinement",
            "learnCorrections",
            "styles",
            "language",
            "speechEngine",
            "polishModel",
            "historyRetentionDays",
            "launchAtLogin",
            "theme",
            "displayName",
            "checkForUpdates",
            "updateChannel",
            "agentExecution",
            "agentPace",
            "agentPermission",
            "agentCustomRules",
            "agentFolders",
            "agentRemoteModel",
            "mcpEnabled",
            "mcpPermission",
            "speakReplies",
            "agentListenDuringTasks",
            "agentSpokenProgress",
            "agentVoice",
            "voicePace",
            "voicePaceV2",
            "cleanupV2",
            "agentKeysV1",
            "context",
            "wakeEnabled",
            "wakeWord",
            "obviousMode",
            "smartRequests",
            // One nested value per Flow upgrade area (bridge/areas/*.ts).
            "triggers",
            "ghost",
            "providers",
            "buddies",
            "plan",
            "device",
            "privacy",
            "browser",
            "hear",
            "updates",
            "voices",
            "abilities",
            "emergency",
        ];
        let obj = v.as_object().unwrap();
        assert_eq!(obj.len(), fields.len());
        for f in fields {
            assert!(obj.contains_key(f), "missing {f}");
        }
    }

    #[test]
    fn push_keys_use_the_ui_names() {
        assert_eq!(serde_json::to_value(PushKey::RightOption).unwrap(), json!("right-option"));
        assert_eq!(serde_json::to_value(PushKey::F19).unwrap(), json!("f19"));
        assert_eq!(serde_json::to_value(PushKey::CtrlWin).unwrap(), json!("ctrl-win"));
        assert_eq!(serde_json::to_value(StyleTone::VeryCasual).unwrap(), json!("very-casual"));
    }

    #[test]
    fn patches_merge_and_clamp() {
        let base = Settings::default();
        let next = merge_patch(&base, &json!({ "soundVolume": 4.0, "styles": { "work": "casual" }, "updateChannel": "dev", "language": null })).unwrap();
        assert_eq!(next.sound_volume, 1.0);
        assert_eq!(next.styles.work, StyleTone::Casual);
        assert_eq!(next.styles.email, StyleTone::Formal);
        assert_eq!(next.update_channel, UpdateChannel::Dev);
        assert_eq!(next.language, "auto");
        assert!(merge_patch(&base, &json!({ "cleanup": "loud" })).is_err());
    }

    #[test]
    fn missing_fields_take_defaults() {
        let s: Settings = serde_json::from_str(r#"{ "sounds": false, "futureField": 1 }"#).unwrap();
        assert!(!s.sounds);
        assert!(s.smart_mode);
        assert_eq!(s.hands_free, HandsFree::default());
    }

    #[test]
    fn saves_and_loads_atomically() {
        let dir = std::env::temp_dir().join(format!("flowship-settings-{}", uuid::Uuid::new_v4()));
        let path = dir.join("settings.json");
        let store = SettingsStore::load(path.clone());
        assert!(path.exists());
        store.apply_patch(&json!({ "sounds": false })).unwrap();
        let again = SettingsStore::load(path.clone());
        assert!(!again.get().sounds);
        std::fs::write(&path, "{ not json").unwrap();
        let recovered = SettingsStore::load(path.clone());
        assert!(recovered.get().sounds);
        assert!(dir.join("settings.json.bad").exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn styles_map_categories() {
        let s = Styles::default();
        assert_eq!(s.for_category(StyleCategory::Work), Some(StyleTone::Formal));
        assert_eq!(s.for_category(StyleCategory::None), None);
    }

    #[test]
    fn a_settings_file_from_before_tunings_gives_its_pace_to_every_voice() {
        // As 0.2.0 and earlier wrote it: one pace, no `voices`.
        let mut old = serde_json::to_value(Settings::default()).unwrap();
        old["voicePace"] = json!(1.45);
        old["agentVoice"] = json!("phonon-zoey");
        old.as_object_mut().unwrap().remove("voices");
        let s = serde_json::from_value::<Settings>(old.clone()).unwrap().normalized();
        assert!(s.voices.pace_carried);
        for id in crate::voice::voice_ids() {
            assert_eq!(s.voices.tuning(id), voices::VoiceTuning { pace: 1.45, ..Default::default() }, "{id}");
        }
        assert_eq!(s.voice_pace, 1.45);
        // Saved and loaded again, nothing moves.
        let again = serde_json::from_value::<Settings>(serde_json::to_value(&s).unwrap()).unwrap().normalized();
        assert_eq!(again, s);

        // Older still: the first default of 1 moves up to 1.2 before it is carried.
        old["voicePace"] = json!(1.0);
        old.as_object_mut().unwrap().remove("voicePaceV2");
        let s = serde_json::from_value::<Settings>(old).unwrap().normalized();
        assert_eq!(s.voice_pace, 1.2);
        assert_eq!(s.voices.tuning("phonon-zoey"), voices::VoiceTuning::default());
    }

    #[test]
    fn each_voice_keeps_its_own_tuning() {
        let base = Settings::default();
        let tuned = merge_patch(&base, &json!({ "voices": { "tuning": { "phonon-zoey": { "pace": 1.5, "pitch": 2, "expressiveness": 0.9, "volume": 0.6 } } } })).unwrap();
        let tuned = merge_patch(&tuned, &json!({ "voices": { "tuning": { "phonon-hugh": { "pitch": -1.5 } } } })).unwrap();
        assert_eq!(tuned.voices.tuning("phonon-zoey"), voices::VoiceTuning { pace: 1.5, pitch: 2.0, expressiveness: 0.9, volume: 0.6 });
        assert_eq!(tuned.voices.tuning("phonon-hugh"), voices::VoiceTuning { pitch: -1.5, ..Default::default() });
        assert_eq!(tuned.voices.tuning("phonon-hadley"), voices::VoiceTuning::default());
        // One control of one voice changes alone.
        let quieter = merge_patch(&tuned, &json!({ "voices": { "tuning": { "phonon-zoey": { "volume": 0.3 } } } })).unwrap();
        assert_eq!(quieter.voices.tuning("phonon-zoey"), voices::VoiceTuning { pace: 1.5, pitch: 2.0, expressiveness: 0.9, volume: 0.3 });
        // The old pace field follows the chosen voice.
        assert_eq!(tuned.voice_pace, 1.2);
        let zoey = merge_patch(&tuned, &json!({ "agentVoice": "phonon-zoey" })).unwrap();
        assert_eq!(zoey.voice_pace, 1.5);
        // And a pace sent the old way sets the chosen voice's pace only.
        let slower = merge_patch(&zoey, &json!({ "voicePace": 0.9 })).unwrap();
        assert_eq!(slower.voices.tuning("phonon-zoey").pace, 0.9);
        assert_eq!(slower.voices.tuning("phonon-hadley").pace, 1.2);
    }

    #[test]
    fn an_old_default_pace_moves_up_once() {
        let mut old = serde_json::to_value(Settings::default()).unwrap();
        old["voicePace"] = json!(1.0);
        old.as_object_mut().unwrap().remove("voicePaceV2");
        let s: Settings = serde_json::from_value(old).unwrap();
        let s = s.normalized();
        assert_eq!((s.voice_pace, s.voice_pace_v2), (1.2, true));
        // Chosen afterwards, 1 stays 1.
        let mut chosen = s.clone();
        chosen.voices.set_pace(&chosen.agent_voice.clone(), 1.0);
        assert_eq!(chosen.normalized().voice_pace, 1.0);
    }

    #[test]
    fn old_settings_move_to_flows_model_and_medium_cleanup_once() {
        let mut old = serde_json::to_value(Settings::default()).unwrap();
        old["cleanup"] = json!("light");
        old["polishModel"] = json!("apple-foundation");
        old.as_object_mut().unwrap().remove("cleanupV2");
        let s: Settings = serde_json::from_value(old).unwrap();
        let s = s.normalized();
        assert_eq!((s.cleanup, s.cleanup_v2), (CleanupLevel::Medium, true));
        // Off where Flow's model does not run (Windows, idea 9).
        assert_eq!(s.polish_model, if crate::llm::RUNS_HERE { crate::llm::model_for_this_mac() } else { "off" });
        // Chosen afterwards, Light and Off stay.
        let chosen = Settings { cleanup: CleanupLevel::Light, polish_model: "off".into(), ..s };
        let kept = chosen.normalized();
        assert_eq!((kept.cleanup, kept.polish_model.as_str()), (CleanupLevel::Light, "off"));
    }

    #[test]
    fn language_model_setting_is_off_where_flows_model_does_not_run() {
        // Windows (idea 9): a saved model, Apple's, or an unknown value all read as off.
        for saved in [crate::llm::QWEN3_4B, crate::llm::QWEN3_1_7B, APPLE_FOUNDATION, "a-model-from-elsewhere", "", "off"] {
            assert_eq!(polish_model_for(saved, false), "off", "saved {saved:?}");
        }
        // Where it runs: a chosen model and off stay; Apple's and unknown values become Flow's.
        assert_eq!(polish_model_for(crate::llm::QWEN3_1_7B, true), crate::llm::QWEN3_1_7B);
        assert_eq!(polish_model_for(crate::llm::QWEN3_4B, true), crate::llm::QWEN3_4B);
        assert_eq!(polish_model_for("off", true), "off");
        assert_eq!(polish_model_for("  ", true), "off");
        assert_eq!(polish_model_for(APPLE_FOUNDATION, true), crate::llm::model_for_this_mac());
        assert_eq!(polish_model_for("a-model-from-elsewhere", true), crate::llm::model_for_this_mac());
        // This system's own rule, through normalized().
        let saved = Settings { polish_model: crate::llm::QWEN3_4B.into(), ..Settings::default() }.normalized();
        assert_eq!(saved.polish_model, if crate::llm::RUNS_HERE { crate::llm::QWEN3_4B } else { "off" });
        assert_eq!(saved.polish_enabled(), crate::llm::RUNS_HERE);
    }

    #[test]
    fn agent_permissions_patch_and_map_to_the_core() {
        use flowship_core::permissions::{PermissionMode, Rule};
        let base = Settings::default();
        let next = merge_patch(
            &base,
            &json!({
                "agentExecution": "ghost",
                "agentPermission": "custom",
                "agentCustomRules": { "byRisk": { "change": "allow" }, "trustedSites": ["apple.com"], "alwaysAskTools": ["shell.run"] }
            }),
        )
        .unwrap();
        assert_eq!(next.agent_execution, AgentExecution::Ghost);
        assert_eq!(next.agent_permission.core(), PermissionMode::Custom);
        let rules = next.agent_custom_rules.core();
        assert_eq!((rules.read, rules.change, rules.delete), (Rule::Allow, Rule::Allow, Rule::Ask), "a partial patch keeps the other rules");
        assert_eq!(rules.trusted_sites, vec!["apple.com".to_string()]);
        assert_eq!(rules.always_ask_tools, vec!["shell.run".to_string()]);
        assert!(rules.trusted_folders.is_empty());
        assert_eq!(AgentCustomRules::default().core(), flowship_core::permissions::CustomRules::default());
        for (id, mode) in [("manual", PermissionMode::Manual), ("auto", PermissionMode::Auto), ("rogue", PermissionMode::Rogue)] {
            let s = merge_patch(&base, &json!({ "agentPermission": id })).unwrap();
            assert_eq!(s.agent_permission.core(), mode);
            assert_eq!(serde_json::to_value(s.agent_permission).unwrap(), json!(id));
        }
        assert!(merge_patch(&base, &json!({ "agentPermission": "yolo" })).is_err());
    }

    #[test]
    fn old_ninja_execution_loads_as_ghost_and_saves_as_ghost() {
        // Settings files from before the rename say "ninja" (alias).
        let old: Settings = serde_json::from_str(r#"{ "agentExecution": "ninja" }"#).unwrap();
        assert_eq!(old.agent_execution, AgentExecution::Ghost);
        assert_eq!(serde_json::to_value(&old).unwrap()["agentExecution"], json!("ghost"));
        // The new name loads and is written back as itself.
        let new: Settings = serde_json::from_str(r#"{ "agentExecution": "ghost" }"#).unwrap();
        assert_eq!(new.agent_execution, AgentExecution::Ghost);
        assert_eq!(serde_json::to_value(AgentExecution::Ghost).unwrap(), json!("ghost"));
        assert_eq!(serde_json::to_value(AgentExecution::Watch).unwrap(), json!("watch"));
        // A patch that still sends the old name (alias) lands on Ghost too.
        let patched = merge_patch(&Settings::default(), &json!({ "agentExecution": "ninja" })).unwrap();
        assert_eq!(patched.agent_execution, AgentExecution::Ghost);
    }

    #[test]
    fn other_agents_are_off_until_turned_on() {
        use flowship_core::permissions::PermissionMode;
        let base = Settings::default();
        assert!(!base.mcp_enabled);
        assert_eq!(base.mcp_permission.core(), PermissionMode::Auto);
        let next = merge_patch(&base, &json!({ "mcpEnabled": true, "mcpPermission": "manual" })).unwrap();
        assert!(next.mcp_enabled);
        assert_eq!(next.mcp_permission.core(), PermissionMode::Manual);
        assert_eq!(next.agent_permission.core(), PermissionMode::Auto, "Flow's own mode is separate");
        assert!(merge_patch(&base, &json!({ "mcpPermission": "yolo" })).is_err());
        assert!(merge_patch(&base, &json!({ "mcpEnabled": "yes" })).is_err());
    }

    #[test]
    fn lessons_and_web_search_are_on_and_old_settings_keep_them_on() {
        let base = Settings::default();
        assert!(base.abilities.lessons && base.abilities.web_search);
        // Settings saved before the area existed read as both on.
        let mut old = serde_json::to_value(Settings::default()).unwrap();
        old.as_object_mut().unwrap().remove("abilities");
        let read = serde_json::from_value::<Settings>(old).unwrap();
        assert!(read.abilities.lessons && read.abilities.web_search);
        // One switch off leaves the other as it was.
        let next = merge_patch(&base, &json!({ "abilities": { "lessons": false } })).unwrap();
        assert!(!next.abilities.lessons && next.abilities.web_search);
        assert!(merge_patch(&base, &json!({ "abilities": { "webSearch": "yes" } })).is_err());
    }

    #[test]
    fn the_remote_model_for_agent_is_off_until_turned_on() {
        let base = Settings::default();
        assert!(!base.agent_remote_model);
        let next = merge_patch(&base, &json!({ "agentRemoteModel": true })).unwrap();
        assert!(next.agent_remote_model);
        assert!(merge_patch(&base, &json!({ "agentRemoteModel": "on" })).is_err());
        // Settings saved before the field existed read as off.
        let mut old = serde_json::to_value(Settings::default()).unwrap();
        old.as_object_mut().unwrap().remove("agentRemoteModel");
        assert!(!serde_json::from_value::<Settings>(old).unwrap().agent_remote_model);
    }

    #[test]
    fn the_display_name_starts_as_the_account_first_name_and_then_is_the_persons() {
        assert_eq!(first_name("Ada Lovelace"), "Ada");
        assert_eq!(first_name("  Grace  Brewster Hopper "), "Grace");
        assert_eq!(first_name(""), "");
        let base = Settings::default();
        assert_eq!(base.display_name, account_first_name());
        if cfg!(target_os = "macos") {
            assert!(!base.display_name.contains(' '), "one word: {:?}", base.display_name);
        }
        // Whatever the person sets is kept, an empty name included (no name in greetings).
        assert_eq!(merge_patch(&base, &json!({ "displayName": "Sam" })).unwrap().display_name, "Sam");
        assert_eq!(merge_patch(&base, &json!({ "displayName": "  Sam  " })).unwrap().display_name, "Sam");
        let cleared = merge_patch(&base, &json!({ "displayName": "" })).unwrap();
        assert_eq!(cleared.display_name, "");
        let saved: Settings = serde_json::from_value(serde_json::to_value(&cleared).unwrap()).unwrap();
        assert_eq!(saved.normalized().display_name, "", "an empty name stays empty after a restart");
        assert_eq!(merge_patch(&base, &json!({ "displayName": "x".repeat(200) })).unwrap().display_name.len(), 60);
        // Settings from before the field existed get the account's first name.
        let mut old = serde_json::to_value(Settings::default()).unwrap();
        old.as_object_mut().unwrap().remove("displayName");
        assert_eq!(serde_json::from_value::<Settings>(old).unwrap().display_name, account_first_name());
    }

    #[test]
    fn the_open_speech_model_follows_the_system_language() {
        let langs = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(speech_engine_for(&langs(&["en-US"])), PARAKEET_V2);
        assert_eq!(speech_engine_for(&langs(&["en-GB", "en"])), PARAKEET_V2);
        assert_eq!(speech_engine_for(&[]), PARAKEET_V2, "unknown means English");
        // Another of v3's languages next to English: v3, which covers both.
        assert_eq!(speech_engine_for(&langs(&["en-US", "de-DE"])), PARAKEET_V3);
        assert_eq!(speech_engine_for(&langs(&["en-US", "ja-JP"])), PARAKEET_V2);
        for first in ["fr-FR", "es-419", "pt_BR", "uk-UA", "mt"] {
            assert_eq!(speech_engine_for(&langs(&[first, "en-US"])), PARAKEET_V3, "{first}");
        }
        for first in ["ja-JP", "zh-Hant-TW", "hi-IN", "ko", "tr-TR"] {
            assert_eq!(speech_engine_for(&langs(&[first, "en-US"])), WHISPER_TURBO, "{first}");
        }
        assert_eq!(PARAKEET_V3_LANGUAGES.len(), 25);
    }

    #[test]
    fn unknown_or_unavailable_speech_engines_are_replaced() {
        let base = Settings::default();
        let picked = speech_engine_for(&system_languages());
        assert_eq!(merge_patch(&base, &json!({ "speechEngine": "" })).unwrap().speech_engine, picked);
        assert_eq!(merge_patch(&base, &json!({ "speechEngine": "parakeet-tdt-9b" })).unwrap().speech_engine, picked);
        for id in [PARAKEET_V2, PARAKEET_V3, WHISPER_TURBO] {
            assert_eq!(merge_patch(&base, &json!({ "speechEngine": id })).unwrap().speech_engine, id);
        }
        // Apple speech is a choice on macOS only.
        let apple = merge_patch(&base, &json!({ "speechEngine": APPLE_SPEECH })).unwrap().speech_engine;
        assert_eq!(apple, if cfg!(target_os = "macos") { APPLE_SPEECH } else { picked });
    }

    #[test]
    fn the_old_apple_default_moves_to_the_open_model_once() {
        let dir = std::env::temp_dir().join(format!("flowship-settings-{}", uuid::Uuid::new_v4()));
        let path = dir.join("settings.json");
        std::fs::create_dir_all(&dir).unwrap();
        // Settings saved by an earlier build, with Apple speech as the default.
        let mut old = serde_json::to_value(Settings::default()).unwrap();
        old["speechEngine"] = json!(APPLE_SPEECH);
        std::fs::write(&path, old.to_string()).unwrap();
        let store = SettingsStore::load(path.clone());
        if cfg!(target_os = "macos") {
            let fr = vec!["fr-FR".to_string()];
            assert_eq!(move_to_open_speech(&store, false, &fr), Some(PARAKEET_V3));
            assert_eq!(SettingsStore::load(path.clone()).get().speech_engine, PARAKEET_V3, "saved");
            // Choosing Apple speech by hand later sticks.
            store.apply_patch(&json!({ "speechEngine": APPLE_SPEECH })).unwrap();
            assert_eq!(move_to_open_speech(&store, true, &fr), None);
            assert_eq!(store.get().speech_engine, APPLE_SPEECH);
        }
        // Nothing to do for a person already on an open model.
        store.apply_patch(&json!({ "speechEngine": PARAKEET_V2 })).unwrap();
        assert_eq!(move_to_open_speech(&store, false, &[]), None);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn voice_and_folders_patch_and_clamp() {
        let base = Settings::default();
        let next = merge_patch(&base, &json!({ "voicePace": 3.0, "speakReplies": false, "agentVoice": "phonon-zoey", "agentFolders": ["~/Projects", " ", "/Volumes/Work"] })).unwrap();
        assert_eq!(next.voice_pace, 1.6);
        assert!(!next.speak_replies);
        assert_eq!(next.agent_voice, "phonon-zoey");
        assert_eq!(next.agent_folders, vec!["~/Projects".to_string(), "/Volumes/Work".to_string()], "blank entries are dropped");
        assert_eq!(merge_patch(&base, &json!({ "voicePace": 0.1 })).unwrap().voice_pace, 0.8);
        assert_eq!(merge_patch(&base, &json!({ "agentVoice": "" })).unwrap().agent_voice, DEFAULT_VOICE);
        let old: Settings = serde_json::from_str(r#"{ "sounds": true }"#).unwrap();
        assert_eq!(old.agent_folders.len(), 3, "settings saved before folders existed get the defaults");
        assert!(old.speak_replies);
    }

    #[test]
    fn listening_during_tasks_is_on_and_spoken_progress_off_by_default() {
        let base = Settings::default();
        assert!(base.agent_listen_during_tasks && !base.agent_spoken_progress);
        let old: Settings = serde_json::from_str(r#"{ "sounds": true }"#).unwrap();
        assert!(old.agent_listen_during_tasks && !old.agent_spoken_progress, "settings saved before these get the defaults");
        let next = merge_patch(&base, &json!({ "agentListenDuringTasks": false, "agentSpokenProgress": true })).unwrap();
        assert!(!next.agent_listen_during_tasks && next.agent_spoken_progress);
        let json = serde_json::to_value(&base).unwrap();
        assert_eq!((json["agentListenDuringTasks"].clone(), json["agentSpokenProgress"].clone()), (json!(true), json!(false)));
    }
}
