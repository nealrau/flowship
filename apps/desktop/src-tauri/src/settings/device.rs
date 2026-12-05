//! Settings for the device setup (ideas 10 and 11; docs/flow-upgrade/contracts.md). Owner: builder-device.
//! Mirrors `apps/desktop/src/bridge/areas/device.ts` (camelCase JSON, same defaults).

use serde::{Deserialize, Serialize};

/// How the user wants this computer to perform while FlowShip runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Preference {
    /// The best models this device can run.
    Quality,
    /// Good models, with room left for other apps.
    Balanced,
    /// The lightest setup: longest battery, least memory.
    Battery,
}

impl Preference {
    pub fn core(self) -> flowship_core::device::Preference {
        match self {
            Preference::Quality => flowship_core::device::Preference::Quality,
            Preference::Balanced => flowship_core::device::Preference::Balanced,
            Preference::Battery => flowship_core::device::Preference::Battery,
        }
    }

    pub fn from_core(p: flowship_core::device::Preference) -> Preference {
        match p {
            flowship_core::device::Preference::Quality => Preference::Quality,
            flowship_core::device::Preference::Balanced => Preference::Balanced,
            flowship_core::device::Preference::Battery => Preference::Battery,
        }
    }
}

/// The models and settings the device setup last chose. A setting whose value
/// is no longer the one chosen here was changed by the user, and the setup
/// leaves it alone from then on (`crate::device::apply`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Applied {
    pub speech_engine: Option<String>,
    pub polish_model: Option<String>,
    pub agent_voice: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DeviceSettings {
    /// None until the setup asked. `crate::device` applies it.
    pub preference: Option<Preference>,
    pub applied: Applied,
    /// The setup's one pass was offered to a person who updated from a version without it (`device::install::offer`),
    /// or ran in the setup itself. False in settings saved before the pass existed.
    pub pass_offered: bool,
}

impl DeviceSettings {
    /// Drops empty strings the UI could send.
    pub fn normalized(mut self) -> Self {
        for value in [&mut self.applied.speech_engine, &mut self.applied.polish_model, &mut self.applied.agent_voice] {
            if value.as_deref().is_some_and(|v| v.trim().is_empty()) {
                *value = None;
            }
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_is_unanswered() {
        let v = serde_json::to_value(DeviceSettings::default()).unwrap();
        assert_eq!(v, serde_json::json!({ "preference": null, "applied": { "speechEngine": null, "polishModel": null, "agentVoice": null }, "passOffered": false }));
    }

    #[test]
    fn preferences_use_the_ids_of_the_interface() {
        for (p, id) in [(Preference::Quality, "quality"), (Preference::Balanced, "balanced"), (Preference::Battery, "battery")] {
            assert_eq!(serde_json::to_value(p).unwrap(), serde_json::json!(id));
            assert_eq!(p.core().id(), id);
            assert_eq!(Preference::from_core(p.core()), p);
        }
    }

    #[test]
    fn old_settings_without_the_field_load() {
        let d: DeviceSettings = serde_json::from_str("{}").unwrap();
        assert_eq!(d, DeviceSettings::default());
        let d: DeviceSettings = serde_json::from_str(r#"{"preference":"battery"}"#).unwrap();
        assert_eq!(d.preference, Some(Preference::Battery));
    }

    #[test]
    fn empty_applied_values_are_dropped() {
        let d = DeviceSettings { preference: None, applied: Applied { speech_engine: Some("  ".into()), ..Applied::default() }, pass_offered: false }.normalized();
        assert_eq!(d.applied.speech_engine, None);
    }
}
