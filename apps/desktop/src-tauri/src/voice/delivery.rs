//! From a voice's tuning (the sliders in Settings) to what is asked of the
//! model, the voice worker and the player (docs/voices.md).
//!
//! - Pace is the player's rate, as before: the reply is made at the voice's
//!   natural pace and played faster or slower without moving its pitch.
//! - Pitch is semitones. For a Phonon voice the worker moves the pitch by
//!   making the audio shorter or longer, and the player's rate makes up for
//!   that, so pitch never changes the pace. The Mac voice takes a multiplier.
//! - Expressiveness, for a Phonon voice, is three things at once: the model's
//!   temperature, how far the worker moves the melody from the voice's middle
//!   pitch (`range`), and how far it moves the loudness (`dynamics`). The
//!   middle of the slider leaves all three as the model makes them. The Mac
//!   voice has no such control.
//! - Volume is a plain gain.

use crate::settings::voices::{EXPRESSIVENESS, VoiceTuning};
use serde_json::{Value, json};

/// What the flat end, the middle and the lively end of Expressiveness ask for.
const TEMPERATURE: [f64; 3] = [0.1, 0.3, 0.7];
const RANGE: [f64; 3] = [0.35, 1.0, 1.8];
const DYNAMICS: [f64; 3] = [0.7, 1.0, 1.4];

/// How a Phonon voice is asked to say one reply.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Delivery {
    /// The model's sampling temperature.
    pub temperature: f64,
    /// Semitones up or down.
    pub pitch: f64,
    /// How far the melody moves; 1 as the model makes it.
    pub range: f64,
    /// How far the loudness moves; 1 as the model makes it.
    pub dynamics: f64,
    /// Volume; 1 as the model makes it.
    pub gain: f64,
    /// The player's rate: the pace, corrected for the length the pitch change adds or removes.
    pub rate: f64,
}

/// A value between `[flat, middle, lively]` for an expressiveness from 0 to 1.
fn along(points: [f64; 3], expressiveness: f64) -> f64 {
    let e = EXPRESSIVENESS.keep(expressiveness);
    if e <= 0.5 { points[0] + (points[1] - points[0]) * (e / 0.5) } else { points[1] + (points[2] - points[1]) * ((e - 0.5) / 0.5) }
}

/// The length factor a pitch change brings: 2^(semitones / 12).
fn pitch_factor(semitones: f64) -> f64 {
    2f64.powf(semitones / 12.0)
}

impl Delivery {
    pub fn of(tuning: &VoiceTuning) -> Delivery {
        let tuning = tuning.normalized();
        Delivery {
            temperature: along(TEMPERATURE, tuning.expressiveness),
            pitch: tuning.pitch,
            range: along(RANGE, tuning.expressiveness),
            dynamics: along(DYNAMICS, tuning.expressiveness),
            gain: tuning.volume,
            rate: tuning.pace / pitch_factor(tuning.pitch),
        }
    }

    /// The worker's `speak` params. `center` is the voice's middle pitch in Hz.
    pub fn speak_params(&self, text: &str, voice: &str, center: Option<f64>) -> Value {
        let mut params = json!({
            "text": text,
            "voice": voice,
            "temperature": self.temperature,
            "pitch": self.pitch,
            "range": self.range,
            "dynamics": self.dynamics,
            "gain": self.gain,
        });
        if let Some(center) = center {
            params["center"] = json!(center);
        }
        params
    }
}

/// How the Mac voice is asked to say one reply: `rate`, `pitch` and `volume` of `voice.speak`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MacDelivery {
    pub rate: f64,
    /// A multiple of the voice's own pitch.
    pub pitch: f64,
    pub volume: f64,
}

impl MacDelivery {
    pub fn of(tuning: &VoiceTuning) -> MacDelivery {
        let tuning = tuning.normalized();
        MacDelivery { rate: tuning.pace, pitch: pitch_factor(tuning.pitch), volume: tuning.volume }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn the_default_tuning_leaves_the_voice_as_the_model_makes_it() {
        let d = Delivery::of(&VoiceTuning::default());
        assert_eq!(d, Delivery { temperature: 0.3, pitch: 0.0, range: 1.0, dynamics: 1.0, gain: 1.0, rate: 1.2 });
        assert_eq!(MacDelivery::of(&VoiceTuning::default()), MacDelivery { rate: 1.2, pitch: 1.0, volume: 1.0 });
    }

    #[test]
    fn expressiveness_runs_from_flat_to_lively() {
        let at = |expressiveness: f64| Delivery::of(&VoiceTuning { expressiveness, ..VoiceTuning::default() });
        let (flat, lively) = (at(0.0), at(1.0));
        assert!(near(flat.temperature, 0.1) && near(flat.range, 0.35) && near(flat.dynamics, 0.7));
        assert!(near(lively.temperature, 0.7) && near(lively.range, 1.8) && near(lively.dynamics, 1.4));
        // Every step toward lively raises all three, with no jump at the middle.
        let steps: Vec<Delivery> = (0..=20).map(|i| at(f64::from(i) / 20.0)).collect();
        for pair in steps.windows(2) {
            assert!(pair[1].temperature > pair[0].temperature && pair[1].range > pair[0].range && pair[1].dynamics > pair[0].dynamics);
        }
        assert!(near(at(0.25).range, 0.675) && near(at(0.75).range, 1.4));
        // It changes nothing else.
        assert!(near(lively.rate, 1.2) && near(lively.gain, 1.0) && near(lively.pitch, 0.0));
        // Out of range or not a number is brought in.
        assert_eq!(at(7.0), lively);
        assert_eq!(at(f64::NAN), at(0.5));
    }

    #[test]
    fn pitch_never_changes_the_pace() {
        // Three semitones up makes the audio 2^(3/12) times shorter; the player slows by the same factor.
        let up = Delivery::of(&VoiceTuning { pitch: 3.0, pace: 1.0, ..VoiceTuning::default() });
        assert!(near(up.rate * 2f64.powf(3.0 / 12.0), 1.0));
        let down = Delivery::of(&VoiceTuning { pitch: -3.0, pace: 1.6, ..VoiceTuning::default() });
        assert!(near(down.rate * 2f64.powf(-3.0 / 12.0), 1.6));
        // The player takes rates from 0.5 to 2: every pace and pitch fits.
        assert!(down.rate < 2.0 && Delivery::of(&VoiceTuning { pitch: 3.0, pace: 0.8, ..VoiceTuning::default() }).rate > 0.5);
        // The Mac voice takes the same pitch as a multiplier and keeps its rate.
        let mac = MacDelivery::of(&VoiceTuning { pitch: -3.0, pace: 1.6, volume: 0.4, ..VoiceTuning::default() });
        assert!(near(mac.pitch, 2f64.powf(-0.25)) && near(mac.rate, 1.6) && near(mac.volume, 0.4));
    }

    #[test]
    fn the_worker_is_asked_in_its_own_words() {
        let d = Delivery::of(&VoiceTuning { pace: 1.0, pitch: -2.0, expressiveness: 1.0, volume: 0.5 });
        let params = d.speak_params("Hello.", "preston", Some(126.0));
        assert_eq!(params, json!({ "text": "Hello.", "voice": "preston", "temperature": 0.7, "pitch": -2.0, "range": 1.8, "dynamics": 1.4, "gain": 0.5, "center": 126.0 }));
        assert!(d.speak_params("Hello.", "preston", None).get("center").is_none());
    }
}
