//! Settings: mirrors the `Settings` type in `apps/desktop/src/bridge/types.ts`
//! field for field (camelCase JSON), with the same defaults as the browser
//! mock. Stored as `settings.json` in the data folder and saved atomically
//! (write to a temporary file, then rename).

use flowship_core::{Cleanup, StyleCategory, Tone};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::RwLock;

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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CommandModifier {
    Control,
    Option,
    Off,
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
        Styles { personal: StyleTone::Casual, work: StyleTone::Formal, email: StyleTone::Formal, other: StyleTone::Casual }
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
/// shows each step. Ninja: work stays in the background where the system
/// allows. Neither mode moves the user's real cursor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AgentExecution {
    #[default]
    Watch,
    Ninja,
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
        RiskRules {
            read: RuleChoice::Allow,
            change: RuleChoice::Ask,
            install: RuleChoice::Ask,
            delete: RuleChoice::Ask,
            send: RuleChoice::Ask,
            spend: RuleChoice::Ask,
            settings: RuleChoice::Ask,
        }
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
pub const PARAKEET: &str = "parakeet-tdt-0.6b-v3";
pub const APPLE_FOUNDATION: &str = "apple-foundation";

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
    pub check_for_updates: bool,
    pub update_channel: UpdateChannel,
    pub agent_execution: AgentExecution,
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
    /// A voice id from `voice_list`.
    pub agent_voice: String,
    /// 0.8 to 1.2; 1 is the voice's natural pace.
    pub voice_pace: f64,
}

/// The default voice (D70).
pub const DEFAULT_VOICE: &str = "phonon-hadley";

fn default_agent_folders() -> Vec<String> {
    ["~/Desktop", "~/Documents", "~/Downloads"].iter().map(|f| f.to_string()).collect()
}

impl Default for Settings {
    fn default() -> Self {
        let windows = cfg!(target_os = "windows");
        Settings {
            push_key: if windows { PushKey::CtrlWin } else { PushKey::Fn },
            hands_free: HandsFree::default(),
            command_modifier: CommandModifier::Control,
            sounds: true,
            sound_volume: 0.6,
            bubble: BubbleMode::WhileDictating,
            cleanup: CleanupLevel::Light,
            backtrack: true,
            spoken_formatting: true,
            smart_mode: true,
            prompt_mode: true,
            learn_corrections: true,
            styles: Styles::default(),
            language: "auto".into(),
            // Windows has no Apple speech; the open model is its only engine.
            speech_engine: if windows { PARAKEET.into() } else { APPLE_SPEECH.into() },
            polish_model: if windows { "off".into() } else { APPLE_FOUNDATION.into() },
            history_retention_days: 30,
            launch_at_login: true,
            theme: Theme::System,
            check_for_updates: true,
            update_channel: UpdateChannel::Stable,
            agent_execution: AgentExecution::Watch,
            agent_permission: AgentPermission::Auto,
            agent_custom_rules: AgentCustomRules::default(),
            agent_folders: default_agent_folders(),
            agent_remote_model: false,
            mcp_enabled: false,
            mcp_permission: AgentPermission::Auto,
            speak_replies: true,
            agent_voice: DEFAULT_VOICE.into(),
            voice_pace: 1.0,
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
        if self.speech_engine.trim().is_empty() {
            self.speech_engine = Settings::default().speech_engine;
        }
        if self.polish_model.trim().is_empty() {
            self.polish_model = "off".into();
        }
        if !self.voice_pace.is_finite() {
            self.voice_pace = 1.0;
        }
        self.voice_pace = self.voice_pace.clamp(0.8, 1.2);
        if self.agent_voice.trim().is_empty() {
            self.agent_voice = DEFAULT_VOICE.into();
        }
        self.agent_folders = self.agent_folders.iter().map(|f| f.trim().to_string()).filter(|f| !f.is_empty()).collect();
        self
    }

    pub fn polish_enabled(&self) -> bool {
        self.polish_model != "off"
    }
}

/// Merges a JSON patch (a partial `Settings` from the UI) into a full settings
/// value. Objects merge key by key; anything else replaces. `null` leaves the
/// field unchanged.
pub fn merge_patch(base: &Settings, patch: &serde_json::Value) -> Result<Settings, String> {
    let mut value = serde_json::to_value(base).map_err(|e| e.to_string())?;
    merge_json(&mut value, patch);
    let merged: Settings = serde_json::from_value(value).map_err(|e| format!("Those settings are not valid: {e}"))?;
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
        assert_eq!(v["cleanup"], json!("light"));
        assert_eq!(v["handsFree"], json!({ "doubleTap": true, "withSpace": true }));
        assert_eq!(v["commandModifier"], json!("control"));
        assert_eq!(v["soundVolume"], json!(0.6));
        assert_eq!(v["bubble"], json!("while-dictating"));
        assert_eq!(v["styles"], json!({ "personal": "casual", "work": "formal", "email": "formal", "other": "casual" }));
        assert_eq!(v["language"], json!("auto"));
        assert_eq!(v["historyRetentionDays"], json!(30));
        assert_eq!(v["launchAtLogin"], json!(true));
        assert_eq!(v["theme"], json!("system"));
        assert_eq!(v["checkForUpdates"], json!(true));
        assert_eq!(v["agentExecution"], json!("watch"));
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
        assert_eq!(v["voicePace"], json!(1.0));
        if cfg!(target_os = "windows") {
            assert_eq!(v["pushKey"], json!("ctrl-win"));
        } else {
            assert_eq!(v["pushKey"], json!("fn"));
            assert_eq!(v["speechEngine"], json!("apple-speech"));
            assert_eq!(v["polishModel"], json!("apple-foundation"));
        }
    }

    #[test]
    fn every_ts_field_is_present() {
        let v = serde_json::to_value(Settings::default()).unwrap();
        let fields = [
            "pushKey", "handsFree", "commandModifier", "sounds", "soundVolume", "bubble", "cleanup", "backtrack", "spokenFormatting", "smartMode",
            "promptMode", "learnCorrections", "styles", "language", "speechEngine", "polishModel", "historyRetentionDays", "launchAtLogin", "theme",
            "checkForUpdates", "updateChannel", "agentExecution", "agentPermission", "agentCustomRules", "agentFolders", "agentRemoteModel",
            "mcpEnabled", "mcpPermission", "speakReplies", "agentVoice", "voicePace",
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
    fn agent_permissions_patch_and_map_to_the_core() {
        use flowship_core::permissions::{PermissionMode, Rule};
        let base = Settings::default();
        let next = merge_patch(
            &base,
            &json!({
                "agentExecution": "ninja",
                "agentPermission": "custom",
                "agentCustomRules": { "byRisk": { "change": "allow" }, "trustedSites": ["apple.com"], "alwaysAskTools": ["shell.run"] }
            }),
        )
        .unwrap();
        assert_eq!(next.agent_execution, AgentExecution::Ninja);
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
    fn voice_and_folders_patch_and_clamp() {
        let base = Settings::default();
        let next = merge_patch(&base, &json!({ "voicePace": 3.0, "speakReplies": false, "agentVoice": "phonon-zoey", "agentFolders": ["~/Projects", " ", "/Volumes/Work"] })).unwrap();
        assert_eq!(next.voice_pace, 1.2);
        assert!(!next.speak_replies);
        assert_eq!(next.agent_voice, "phonon-zoey");
        assert_eq!(next.agent_folders, vec!["~/Projects".to_string(), "/Volumes/Work".to_string()], "blank entries are dropped");
        assert_eq!(merge_patch(&base, &json!({ "voicePace": 0.1 })).unwrap().voice_pace, 0.8);
        assert_eq!(merge_patch(&base, &json!({ "agentVoice": "" })).unwrap().agent_voice, DEFAULT_VOICE);
        let old: Settings = serde_json::from_str(r#"{ "sounds": true }"#).unwrap();
        assert_eq!(old.agent_folders.len(), 3, "settings saved before folders existed get the defaults");
        assert!(old.speak_replies);
    }
}
