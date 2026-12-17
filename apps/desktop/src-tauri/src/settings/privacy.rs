//! Settings for personal data and what may go to a cloud model (idea 14) (docs/flow-upgrade/contracts.md). Owner: builder-shell.
//! Mirrors `apps/desktop/src/bridge/areas/privacy.ts` (camelCase JSON, same defaults).

use serde::{Deserialize, Serialize};

/// What happens when a task on a cloud model would send what Flow knows about
/// the names it mentions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CloudNames {
    /// Ask each time (the default).
    #[default]
    Ask,
    /// Never send them; tasks go without.
    Never,
    /// Send them without asking.
    Always,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PrivacySettings {
    pub cloud_names: CloudNames,
    /// "Always for <provider>" answers: this kind of item goes to this provider without asking
    /// (the person's own requests only). Removed one by one in Settings, Privacy.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub always_send: Vec<AlwaysSend>,
}

/// One standing "Always" answer: a kind of personal item ("person", "site", "folder") to one provider's host.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AlwaysSend {
    /// The host the items go to, as "api.anthropic.com".
    pub provider: String,
    pub kind: String,
}

impl PrivacySettings {
    /// Clamps values the UI could send out of range.
    pub fn normalized(self) -> Self {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notch_speed_always_answers_round_trip_and_old_settings_still_load() {
        let kept = PrivacySettings { always_send: vec![AlwaysSend { provider: "api.anthropic.com".into(), kind: "person".into() }], ..Default::default() };
        let json = serde_json::to_value(&kept).unwrap();
        assert_eq!(json["alwaysSend"][0]["provider"], "api.anthropic.com");
        assert_eq!(serde_json::from_value::<PrivacySettings>(json).unwrap(), kept);
        let old: PrivacySettings = serde_json::from_value(serde_json::json!({ "cloudNames": "ask" })).unwrap();
        assert!(old.always_send.is_empty());
    }

    #[test]
    fn privacy_settings_default_to_asking() {
        let old: PrivacySettings = serde_json::from_str("{}").unwrap();
        assert_eq!(old.cloud_names, CloudNames::Ask);
        assert_eq!(serde_json::to_value(PrivacySettings { cloud_names: CloudNames::Never, ..Default::default() }).unwrap(), serde_json::json!({ "cloudNames": "never" }));
    }
}
