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
    fn privacy_settings_default_to_asking() {
        let old: PrivacySettings = serde_json::from_str("{}").unwrap();
        assert_eq!(old.cloud_names, CloudNames::Ask);
        assert_eq!(serde_json::to_value(PrivacySettings { cloud_names: CloudNames::Never }).unwrap(), serde_json::json!({ "cloudNames": "never" }));
    }
}
