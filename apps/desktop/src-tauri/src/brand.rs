//! Names and update channels from the repository's `brand.json`, so renaming
//! the app stays a one-file change. The file is embedded at compile time.

use serde::Deserialize;
use std::sync::OnceLock;

const BRAND_JSON: &str = include_str!("../../../../brand.json");

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Brand {
    pub name: String,
    /// The assistant's name ("Flow").
    #[serde(default = "default_assistant")]
    pub assistant_name: String,
    pub channels: Channels,
}

fn default_assistant() -> String {
    "Flow".into()
}

#[derive(Clone, Debug, Deserialize)]
pub struct Channels {
    pub stable: Channel,
    pub dev: Channel,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Channel {
    pub manifest: String,
}

impl Brand {
    fn fallback() -> Brand {
        Brand {
            name: "FlowShip".into(),
            assistant_name: default_assistant(),
            channels: Channels {
                stable: Channel { manifest: "https://github.com/nealrau/flowship/releases/latest/download/latest.json".into() },
                dev: Channel { manifest: "https://github.com/nealrau/flowship/releases/download/dev-channel/latest.json".into() },
            },
        }
    }

    /// Update manifest URL for a channel id ("stable" or "dev").
    pub fn manifest_for(&self, channel: &str) -> &str {
        if channel.eq_ignore_ascii_case("dev") { &self.channels.dev.manifest } else { &self.channels.stable.manifest }
    }
}

pub fn brand() -> &'static Brand {
    static BRAND: OnceLock<Brand> = OnceLock::new();
    BRAND.get_or_init(|| serde_json::from_str(BRAND_JSON).unwrap_or_else(|_| Brand::fallback()))
}

pub fn app_name() -> &'static str {
    &brand().name
}

pub fn assistant_name() -> &'static str {
    &brand().assistant_name
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brand_json_parses() {
        let b: Brand = serde_json::from_str(BRAND_JSON).expect("brand.json must parse");
        assert!(!b.name.is_empty());
        assert!(b.channels.stable.manifest.starts_with("https://"));
        assert!(b.manifest_for("dev").contains("dev"));
        assert_eq!(b.manifest_for("stable"), b.channels.stable.manifest);
    }
}
