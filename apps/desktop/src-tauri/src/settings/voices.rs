//! Settings for Flow's voices (docs/voices.md): how each voice is tuned.
//! Mirrors `apps/desktop/src/bridge/areas/voices.ts` (camelCase JSON, same defaults).
//! Which voice speaks stays in `Settings::agent_voice`, and whether replies are
//! spoken in `Settings::speak_replies`.
//!
//! Every voice keeps its own tuning, so switching voices brings back how that
//! voice was set. A settings file from before tunings holds one pace for all
//! voices (`Settings::voice_pace`); it reads `from_before()`, and the first
//! `normalized` gives that pace to every voice, once.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The lowest, highest and default value of one control.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limits {
    pub min: f64,
    pub max: f64,
    pub default: f64,
}

impl Limits {
    /// `value` inside the limits; the default when it is not a number.
    pub fn keep(&self, value: f64) -> f64 {
        if value.is_finite() { value.clamp(self.min, self.max) } else { self.default }
    }
}

/// 1 is the voice's natural pace. 1.2 by default: at 1, Flow sounded slow.
pub const PACE: Limits = Limits { min: 0.8, max: 1.6, default: 1.2 };
/// Semitones below or above the voice's own pitch.
pub const PITCH: Limits = Limits { min: -3.0, max: 3.0, default: 0.0 };
/// 0 is flat and calm, 1 lively and expressive; the middle is the voice as the model makes it.
pub const EXPRESSIVENESS: Limits = Limits { min: 0.0, max: 1.0, default: 0.5 };
/// A share of full volume.
pub const VOLUME: Limits = Limits { min: 0.1, max: 1.0, default: 1.0 };

/// How one voice is set. `VoiceTuning` in bridge/areas/voices.ts.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct VoiceTuning {
    pub pace: f64,
    pub pitch: f64,
    pub expressiveness: f64,
    pub volume: f64,
}

impl Default for VoiceTuning {
    fn default() -> Self {
        VoiceTuning { pace: PACE.default, pitch: PITCH.default, expressiveness: EXPRESSIVENESS.default, volume: VOLUME.default }
    }
}

impl VoiceTuning {
    /// Every value inside its limits.
    pub fn normalized(self) -> Self {
        VoiceTuning { pace: PACE.keep(self.pace), pitch: PITCH.keep(self.pitch), expressiveness: EXPRESSIVENESS.keep(self.expressiveness), volume: VOLUME.keep(self.volume) }
    }
}

/// Longest voice id kept, and the most voices a tuning is kept for.
const MAX_ID: usize = 64;
const MAX_VOICES: usize = 32;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct VoiceSettings {
    /// Voice id to its tuning. A voice without one uses the defaults.
    pub tuning: BTreeMap<String, VoiceTuning>,
    /// The one pace of earlier builds was given to every voice.
    pub pace_carried: bool,
}

impl Default for VoiceSettings {
    fn default() -> Self {
        VoiceSettings { tuning: BTreeMap::new(), pace_carried: true }
    }
}

impl VoiceSettings {
    /// What a settings file from before tunings reads: nothing carried over yet.
    pub fn from_before() -> Self {
        VoiceSettings { tuning: BTreeMap::new(), pace_carried: false }
    }

    /// Carries the old single pace to every voice in `voices` once, and keeps
    /// every tuning inside its limits.
    pub fn normalized(mut self, old_pace: f64, voices: &[&str]) -> Self {
        if !self.pace_carried {
            let pace = PACE.keep(old_pace);
            if (pace - PACE.default).abs() > f64::EPSILON {
                for id in voices {
                    self.tuning.entry((*id).to_string()).or_default().pace = pace;
                }
            }
            self.pace_carried = true;
        }
        self.tuning =
            self.tuning.into_iter().map(|(id, tuning)| (id.trim().to_string(), tuning.normalized())).filter(|(id, _)| !id.is_empty() && id.chars().count() <= MAX_ID).take(MAX_VOICES).collect();
        self
    }

    /// How `voice_id` is set.
    pub fn tuning(&self, voice_id: &str) -> VoiceTuning {
        self.tuning.get(voice_id).copied().unwrap_or_default()
    }

    /// Sets one voice's pace and leaves the rest of its tuning.
    pub fn set_pace(&mut self, voice_id: &str, pace: f64) {
        self.tuning.entry(voice_id.to_string()).or_default().pace = PACE.keep(pace);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const VOICES: &[&str] = &["phonon-hadley", "phonon-zoey", "apple-system"];

    #[test]
    fn defaults_match_the_interface() {
        assert_eq!(serde_json::to_value(VoiceSettings::default()).unwrap(), json!({ "tuning": {}, "paceCarried": true }));
        assert_eq!(serde_json::to_value(VoiceTuning::default()).unwrap(), json!({ "pace": 1.2, "pitch": 0.0, "expressiveness": 0.5, "volume": 1.0 }));
        assert_eq!(VoiceSettings::default().tuning("phonon-hugh"), VoiceTuning::default());
    }

    #[test]
    fn the_old_pace_goes_to_every_voice_once() {
        let moved = VoiceSettings::from_before().normalized(1.45, VOICES);
        assert!(moved.pace_carried);
        for id in VOICES {
            assert_eq!(moved.tuning(id), VoiceTuning { pace: 1.45, ..VoiceTuning::default() });
        }
        // A second pass with another pace changes nothing: it was carried already.
        assert_eq!(moved.clone().normalized(0.9, VOICES), moved);
        // The default pace needs no entries, and a pace that is not a number becomes it.
        assert!(VoiceSettings::from_before().normalized(1.2, VOICES).tuning.is_empty());
        assert!(VoiceSettings::from_before().normalized(f64::NAN, VOICES).tuning.is_empty());
        // Out of range, it is brought in.
        assert_eq!(VoiceSettings::from_before().normalized(9.0, VOICES).tuning("phonon-zoey").pace, 1.6);
    }

    #[test]
    fn tunings_stay_inside_their_limits() {
        let saved: VoiceSettings = serde_json::from_value(json!({
            "tuning": {
                "phonon-zoey": { "pace": 3, "pitch": -40, "expressiveness": 7, "volume": 0 },
                "phonon-hugh": { "pitch": 1.5 },
                "  ": { "pace": 1 },
            },
            "paceCarried": true,
        }))
        .unwrap();
        let kept = saved.normalized(1.2, VOICES);
        assert_eq!(kept.tuning("phonon-zoey"), VoiceTuning { pace: 1.6, pitch: -3.0, expressiveness: 1.0, volume: 0.1 });
        // A partial tuning keeps the defaults for the rest.
        assert_eq!(kept.tuning("phonon-hugh"), VoiceTuning { pitch: 1.5, ..VoiceTuning::default() });
        assert_eq!(kept.tuning.len(), 2);
        let mut one = kept.clone();
        one.set_pace("phonon-hugh", 0.2);
        assert_eq!(one.tuning("phonon-hugh"), VoiceTuning { pace: 0.8, pitch: 1.5, ..VoiceTuning::default() });
        assert_eq!(one.tuning("phonon-zoey"), kept.tuning("phonon-zoey"));
    }
}
