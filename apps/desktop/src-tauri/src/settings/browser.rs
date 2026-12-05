//! Settings for the Chrome extension and MCP setup (ideas 12 and 13) (docs/flow-upgrade/contracts.md). Owner: builder-browser.
//! Mirrors `apps/desktop/src/bridge/areas/browser.ts` (camelCase JSON, same defaults).

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BrowserSettings {
    /// The person clicked Connect Chrome: FlowShip registered its native messaging host with
    /// Chrome and listens for the extension. Off until then, and off again after Disconnect.
    pub chrome_enabled: bool,
    /// The developer switch: an unpacked copy of the extension (made with the key in the repository) may
    /// connect although the Web Store version exists. Off, and only meaningful for people who build it.
    pub allow_unpacked: bool,
}

impl BrowserSettings {
    /// Clamps values the UI could send out of range.
    pub fn normalized(self) -> Self {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chrome_is_off_by_default_and_reads_old_files() {
        assert!(!BrowserSettings::default().chrome_enabled);
        let old: BrowserSettings = serde_json::from_str("{}").unwrap();
        assert!(!old.chrome_enabled);
        let on: BrowserSettings = serde_json::from_str(r#"{"chromeEnabled": true}"#).unwrap();
        assert!(on.chrome_enabled);
        assert_eq!(serde_json::to_value(BrowserSettings::default()).unwrap(), serde_json::json!({ "chromeEnabled": false, "allowUnpacked": false }));
    }
}
