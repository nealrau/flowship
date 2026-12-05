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
    /// FlowShip's names for the models it runs (L42), each with the real model's name.
    #[serde(default)]
    pub models: std::collections::BTreeMap<String, ModelName>,
}

/// One model's name as the person sees it (L42): ours, and the real model's under it.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelName {
    /// Our name, such as "Sounder". Empty for the "premiumRoute" entry, which names companies, not a model.
    #[serde(default)]
    pub name: String,
    /// The real model it runs on, such as "Parakeet TDT 0.6B v2" or, for Premium, "Claude Sonnet 5.5".
    #[serde(default)]
    pub runs_on: Option<String>,
    /// Who made the real model ("NVIDIA", "Anthropic"). None of them is FlowShip.
    #[serde(default)]
    pub maker: Option<String>,
    /// Its size in words, such as "0.6 billion parameters".
    #[serde(default)]
    pub size: Option<String>,
    /// The model's id on this device (the app's model list and downloads).
    #[serde(default)]
    pub local: Option<String>,
    /// The id the Premium service lists.
    #[serde(default)]
    pub id: Option<String>,
    /// For the "premiumRoute" entry: every way a Premium request can go, company by company (L51).
    #[serde(default)]
    pub routes: Vec<RoutePath>,
}

/// One way a Premium request can go: from FlowShip's service to the models' maker.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct RoutePath {
    #[serde(default)]
    pub route: Vec<RouteStop>,
}

/// One company on Premium's route.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct RouteStop {
    pub company: String,
    /// How it is named in a sentence ("FlowShip's service"), when not the company alone.
    #[serde(default)]
    pub what: Option<String>,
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
    /// The public update key that signs this channel's prereleases (base64 of a minisign `.pub` file). Absent until
    /// the owner has made the Dev key; the Stable key is `plugins.updater.pubkey` in tauri.conf.json.
    #[serde(default)]
    pub pubkey: Option<String>,
}

impl Brand {
    fn fallback() -> Brand {
        Brand {
            name: "FlowShip".into(),
            assistant_name: default_assistant(),
            channels: Channels {
                stable: Channel { manifest: "https://github.com/nealrau/flowship/releases/latest/download/latest.json".into(), pubkey: None },
                dev: Channel { manifest: "https://github.com/nealrau/flowship/releases/download/dev-channel/latest.json".into(), pubkey: None },
            },
            models: Default::default(),
        }
    }

    /// The public key that signs dev builds, when the owner has set it in brand.json.
    pub fn dev_update_key(&self) -> Option<&str> {
        self.channels.dev.pubkey.as_deref().map(str::trim).filter(|k| !k.is_empty())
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

/// A model by its key in brand.json ("sounder", "helm", "flagship").
pub fn model(key: &str) -> Option<&'static ModelName> {
    brand().models.get(key)
}

/// The model this device runs under this id (`parakeet-tdt-0.6b-v2`, `qwen3-1.7b`).
pub fn local_model(id: &str) -> Option<&'static ModelName> {
    brand().models.values().find(|m| m.local.as_deref() == Some(id))
}

/// Our name for a model on this device, or `fallback` for anything brand.json does not name.
pub fn shown(id: &str, fallback: &'static str) -> &'static str {
    local_model(id).map_or(fallback, |m| m.name.as_str())
}

/// The line under our name: "Runs on Parakeet TDT 0.6B v2, an open model (0.6 billion parameters)."
pub fn runs_on_line(id: &str) -> Option<String> {
    let m = local_model(id)?;
    let real = m.runs_on.as_deref()?;
    Some(match m.size.as_deref() {
        Some(size) => format!("Runs on {real}, an open model ({size})."),
        None => format!("Runs on {real}, an open model."),
    })
}

/// Our name with the real one in brackets, for logs and lines that name a model once: "Sounder (Parakeet TDT 0.6B v2)".
pub fn with_real(id: &str, fallback: &'static str) -> String {
    match local_model(id) {
        Some(ModelName { name, runs_on: Some(real), .. }) => format!("{name} ({real})"),
        Some(m) => m.name.clone(),
        None => fallback.to_string(),
    }
}

/// The Premium service's model ids: the strong one (Flagship) and the fast one (Clipper).
pub fn premium_ids() -> (&'static str, &'static str) {
    let id = |key: &str, fallback: &'static str| model(key).and_then(|m| m.id.as_deref()).unwrap_or(fallback);
    (id("flagship", "flow-flagship"), id("clipper", "flow-clipper"))
}

/// Where a Premium request goes, from brand.json's routes (L51), in the words of
/// packages/ui/src/lib/premium-route.ts (premiumRouteWords): "through FlowShip's service to Anthropic
/// (directly or through OpenRouter) or to OpenAI". Every company on every route.
pub fn premium_route_words() -> String {
    let routes = model("premiumRoute").map(|m| m.routes.as_slice()).unwrap_or_default();
    let name = |s: &RouteStop| s.what.clone().unwrap_or_else(|| s.company.clone());
    let start = routes.first().and_then(|r| r.route.first()).map(name).unwrap_or_else(|| "FlowShip's service".to_string());
    let or = |items: &[String]| match items {
        [] => String::new(),
        [one] => one.clone(),
        [a, b] => format!("{a} or {b}"),
        [rest @ .., end] => format!("{} or {end}", rest.join(", ")),
    };
    // Each maker once, with the companies in between on each route to it ("" when direct).
    let mut makers: Vec<(String, Vec<String>)> = Vec::new();
    for r in routes {
        let Some((last, rest)) = r.route.split_last() else { continue };
        let between = rest.iter().skip(1).map(name).collect::<Vec<_>>().join(" and ");
        match makers.iter_mut().find(|(m, _)| *m == last.company) {
            Some((_, list)) => list.push(between),
            None => makers.push((last.company.clone(), vec![between])),
        }
    }
    if let [(maker, between)] = makers.as_slice()
        && between.iter().all(|b| !b.is_empty())
    {
        return format!("through {start} and {} to {maker}", or(between));
    }
    let ways: Vec<String> = makers
        .iter()
        .map(|(maker, between)| {
            let through: Vec<String> = between.iter().filter(|b| !b.is_empty()).cloned().collect();
            if through.is_empty() {
                format!("to {maker}")
            } else if through.len() == between.len() {
                format!("through {} to {maker}", or(&through))
            } else {
                format!("to {maker} (directly or through {})", or(&through))
            }
        })
        .collect();
    format!("through {start} {}", ways.join(" or "))
}

/// Our name for a Premium model id ("Flagship" for "flow-flagship"), or the id itself for any other model.
pub fn premium_name(id: &str) -> &str {
    brand().models.values().find(|m| m.id.as_deref() == Some(id)).map_or(id, |m| m.name.as_str())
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

    /// Idea 17: every model the app runs has our name and its real name in brand.json.
    #[test]
    fn names_every_model_once_in_brand_json() {
        for (key, name, real, local) in [
            ("sounder", "Sounder", "Parakeet TDT 0.6B v2", crate::settings::PARAKEET_V2),
            ("sounderEurope", "Sounder Europe", "Parakeet TDT 0.6B v3", crate::settings::PARAKEET_V3),
            ("sounderWorld", "Sounder World", "Whisper large-v3-turbo", crate::settings::WHISPER_TURBO),
            ("helm", "Helm", "Qwen3 4B Instruct", crate::llm::QWEN3_4B),
            ("tiller", "Tiller", "Qwen3 1.7B", crate::llm::QWEN3_1_7B),
            ("hailer", "Hailer", "Phonon 31M voices", crate::voice::VOICE_MODEL_ID),
        ] {
            let m = model(key).expect(key);
            assert_eq!((m.name.as_str(), m.runs_on.as_deref(), m.local.as_deref()), (name, Some(real), Some(local)), "{key}");
            assert_eq!(shown(local, "x"), name);
            assert!(runs_on_line(local).unwrap().starts_with(&format!("Runs on {real}, an open model")));
            assert_eq!(with_real(local, "x"), format!("{name} ({real})"));
        }
        assert_eq!(premium_ids(), ("flow-flagship", "flow-clipper"));
        assert_eq!(premium_route_words(), "through FlowShip's service to Anthropic (directly or through OpenRouter) or to OpenAI");
        for key in ["flagship", "clipper"] {
            let m = model(key).unwrap();
            assert_eq!((m.runs_on.is_some(), m.maker.as_deref()), (true, Some("Anthropic or OpenAI")), "{key} names its real models and makers");
        }
        assert_eq!((premium_name("flow-flagship"), premium_name("flow-clipper"), premium_name("claude-opus-5-5")), ("Flagship", "Clipper", "claude-opus-5-5"));
        assert_eq!((model("flagship").unwrap().name.as_str(), model("clipper").unwrap().name.as_str()), ("Flagship", "Clipper"));
        assert_eq!(shown("something-else", "Speech model"), "Speech model");
    }

    /// Idea 17, check 17.2: the model list, the dependency list and the
    /// download pass, the dictation and voice-edit bubbles, and the Premium
    /// pace line show our names; the real one stays in the "Runs on" line and
    /// in the pinned list.
    #[test]
    fn model_names_in_lists_bubbles_and_lines() {
        use crate::{device::deps, llm, settings, voice};
        let speech: Vec<&str> = crate::models::SPEECH_MODELS.iter().map(|m| m.name()).collect();
        assert_eq!(speech, ["Sounder", "Sounder Europe", "Sounder World"]);
        assert_eq!(runs_on_line(settings::PARAKEET_V2).as_deref(), Some("Runs on Parakeet TDT 0.6B v2, an open model (0.6 billion parameters)."));
        for id in [settings::PARAKEET_V2, settings::PARAKEET_V3, settings::WHISPER_TURBO, llm::QWEN3_4B, llm::QWEN3_1_7B, voice::VOICE_MODEL_ID] {
            let d = deps::find(id).expect(id);
            assert_eq!(d.shown(), local_model(id).unwrap().name, "{id}");
            assert_eq!(d.runs_on(), runs_on_line(id), "{id}");
            assert!(d.runs_on().unwrap().contains(d.name), "the pinned list keeps the real name: {id}");
        }
        let missing = crate::speech::SpeechError::ModelMissing { id: settings::PARAKEET_V2, name: crate::models::SPEECH_MODELS[0].name() };
        assert_eq!(missing.to_string(), "Sounder is not downloaded yet.");
        assert_eq!(crate::dictation::being_checked("Sounder"), "Sounder is being checked on this computer. Try again in a moment.");
        assert_eq!(crate::dictation::voice_edit_missing(llm::QWEN3_1_7B), "Voice edits need Tiller, Flow's on-device model, and it is not on this computer yet.");
        assert!(voice::phonon_note().contains("does not include Hailer,"), "{}", voice::phonon_note());
        assert_eq!(flowship_core::plan::pace_line(0.2, false, premium_name(premium_ids().1)).as_deref(), Some("Flow is using Clipper, its fast model, until the allowance refills."));
    }

    /// Idea 17, check 17.4: the credits still name every open model by its
    /// own name and licence, with our name beside it (NOTICE, and the notes
    /// the model list shows).
    #[test]
    fn credits_name_every_open_model_and_licence() {
        let notice = include_str!("../../../../NOTICE").split_whitespace().collect::<Vec<_>>().join(" ");
        for (key, licence) in [("sounder", "CC-BY-4.0"), ("sounderEurope", "CC-BY-4.0"), ("sounderWorld", "MIT License"), ("helm", "Apache-2.0"), ("tiller", "Apache-2.0"), ("hailer", "Apache-2.0")] {
            let m = model(key).expect(key);
            let real = m.runs_on.as_deref().unwrap();
            // "Phonon 31M voices" is credited as "Phonon 31M English and its voices".
            let credited = real.trim_end_matches(" voices");
            let at = notice.find(credited).unwrap_or_else(|| panic!("NOTICE credits {real}"));
            let part = &notice[at..notice[at..].find(" ---").map_or(notice.len(), |e| at + e)];
            assert!(part.contains(&format!("({}", m.name)), "NOTICE puts {} beside {real}", m.name);
            assert!(part.contains(licence), "NOTICE gives {real}'s licence ({licence})");
        }
        for m in crate::models::SPEECH_MODELS {
            assert!(m.credit.contains(m.license), "{} is credited with its licence", m.real);
        }
    }
}
