//! Names from the repository's `brand.json`, embedded at compile time, so a
//! rename stays a one-file change (the app reads the same file in `brand.rs`).

use serde::Deserialize;
use std::sync::OnceLock;

const BRAND_JSON: &str = include_str!("../../../brand.json");

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Brand {
    /// The app: "FlowShip". Also the name of its data folder.
    pub name: String,
    /// The assistant: "Flow".
    pub assistant_name: String,
}

impl Brand {
    fn fallback() -> Brand {
        Brand {
            name: "FlowShip".into(),
            assistant_name: "Flow".into(),
        }
    }
}

pub fn brand() -> &'static Brand {
    static BRAND: OnceLock<Brand> = OnceLock::new();
    BRAND.get_or_init(|| serde_json::from_str(BRAND_JSON).unwrap_or_else(|_| Brand::fallback()))
}

/// "FlowShip".
pub fn app_name() -> &'static str {
    &brand().name
}

/// "Flow".
pub fn assistant_name() -> &'static str {
    &brand().assistant_name
}

/// The MCP server name clients show and prefix tools with: "flow".
pub fn server_name() -> &'static str {
    static NAME: OnceLock<String> = OnceLock::new();
    NAME.get_or_init(|| assistant_name().to_lowercase())
}

/// Fills `{app}` and `{flow}` in a template with the brand's names.
pub fn fill(template: &str) -> String {
    template
        .replace("{app}", app_name())
        .replace("{flow}", assistant_name())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brand_json_parses() {
        let b: Brand = serde_json::from_str(BRAND_JSON).expect("brand.json must parse");
        assert!(!b.name.is_empty() && !b.assistant_name.is_empty());
        assert_eq!(server_name(), b.assistant_name.to_lowercase());
        assert_eq!(
            fill("{flow} in {app}"),
            format!("{} in {}", b.assistant_name, b.name)
        );
    }
}
