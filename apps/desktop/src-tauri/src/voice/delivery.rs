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
//!
//! On top of that each sentence has a tone (`flowship_core::spoken::Tone`),
//! which moves these by a little (`TONES`), as much as Expressiveness allows:
//! none at the calm end, half as much again at the lively one. A plain
//! sentence is exactly what the sliders say.

use crate::settings::voices::{EXPRESSIVENESS, VoiceTuning};
use flowship_core::spoken::{self, Span, Tone};
use serde_json::{Value, json};

/// What the flat end, the middle and the lively end of Expressiveness ask for.
const TEMPERATURE: [f64; 3] = [0.1, 0.3, 0.7];
const RANGE: [f64; 3] = [0.35, 1.0, 1.8];
const DYNAMICS: [f64; 3] = [0.7, 1.0, 1.4];

/// What a tone changes at the middle of Expressiveness, and the quiet after its sentence.
struct Shade {
    /// Added to the model's temperature.
    temperature: f64,
    /// Semitones.
    pitch: f64,
    /// Multiples of the melody, the loudness moves and the pace.
    range: f64,
    dynamics: f64,
    pace: f64,
    /// Multiple of the pauses between clauses.
    pauses: f64,
    /// Milliseconds as heard, before the next sentence.
    after: f64,
}

fn shade(tone: Tone) -> Shade {
    let (temperature, pitch, range, dynamics, pace, pauses, after) = match tone {
        Tone::Plain => (0.0, 0.0, 1.0, 1.0, 1.0, 1.0, 180.0),
        Tone::Warm => (0.0, 0.3, 1.12, 1.05, 1.0, 1.0, 170.0),
        Tone::Calm => (-0.05, -0.4, 0.82, 0.9, 0.93, 1.2, 260.0),
        Tone::Curious => (0.0, 0.5, 1.2, 1.05, 1.0, 1.0, 220.0),
        Tone::Teaching => (0.0, 0.0, 1.1, 1.12, 0.95, 1.3, 260.0),
        Tone::Bright => (0.05, 0.6, 1.25, 1.12, 1.03, 1.0, 160.0),
    };
    Shade { temperature, pitch, range, dynamics, pace, pauses, after }
}

/// How much of a tone is used: none at the calm end of Expressiveness, all of it in the middle.
fn strength(expressiveness: f64) -> f64 {
    let e = EXPRESSIVENESS.keep(expressiveness);
    if e <= 0.5 { e * 2.0 } else { 1.0 + (e - 0.5) }
}

/// The quiet after part of a sentence (it ended at a comma), as heard, in milliseconds.
const AFTER_PART: f64 = 70.0;

/// One sentence of a reply, ready for the voice.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// The words to say.
    pub text: String,
    /// Where they came from, in UTF-16 units of the whole shown reply.
    pub spans: Vec<Span>,
    pub tone: Tone,
    pub delivery: Delivery,
}

impl Line {
    /// The sentences of `shown`, each in `tone` or the one its words ask for. `model` is true for a Phonon voice.
    pub fn of(shown: &str, tone: Option<Tone>, tuning: &VoiceTuning, model: bool) -> Vec<Line> {
        let sentences = spoken::sentences(shown);
        let last = sentences.len().saturating_sub(1);
        let mut out: Vec<Line> = Vec::new();
        for (i, (start, sentence)) in sentences.into_iter().enumerate() {
            let tone = tone.unwrap_or_else(|| spoken::tone_of(sentence));
            let said = spoken::say_in_tone(sentence, tone, model);
            // A face or a rule alone has nothing to say.
            if !said.text.chars().any(char::is_alphanumeric) {
                continue;
            }
            let mut delivery = Delivery::of(tuning, tone);
            if i == last && sentence.ends_with([',', ';', ':']) {
                delivery.after_ms *= AFTER_PART / shade(tone).after;
            }
            let spans = said.spans.iter().map(|s| Span { shown: [s.shown[0] + start, s.shown[1] + start], said: s.said }).collect();
            out.push(Line { text: said.text, spans, tone, delivery });
        }
        out
    }
}

/// How a Phonon voice is asked to say one sentence.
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
    /// How long the pauses between clauses last; 1 as the model makes them.
    pub pauses: f64,
    /// Quiet after the sentence, in milliseconds of the audio as made (the player's pace shortens it).
    pub after_ms: f64,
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
    pub fn of(tuning: &VoiceTuning, tone: Tone) -> Delivery {
        let tuning = tuning.normalized();
        let (shade, k) = (shade(tone), strength(tuning.expressiveness));
        let times = |multiple: f64| 1.0 + (multiple - 1.0) * k;
        let pitch = tuning.pitch + shade.pitch * k;
        let pace = tuning.pace * times(shade.pace);
        Delivery {
            temperature: (along(TEMPERATURE, tuning.expressiveness) + shade.temperature * k).max(0.0),
            pitch,
            range: along(RANGE, tuning.expressiveness) * times(shade.range),
            dynamics: along(DYNAMICS, tuning.expressiveness) * times(shade.dynamics),
            gain: tuning.volume,
            rate: pace / pitch_factor(pitch),
            pauses: times(shade.pauses),
            after_ms: shade.after * pace,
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
            "trim": true,
            "pauses": self.pauses,
            "pauseAfterMs": self.after_ms,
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
    /// The Mac voice says a whole reply one way, so `tone` is the one all of it shares.
    pub fn of(tuning: &VoiceTuning, tone: Tone) -> MacDelivery {
        let tuning = tuning.normalized();
        let (shade, k) = (shade(tone), strength(tuning.expressiveness));
        MacDelivery { rate: tuning.pace * (1.0 + (shade.pace - 1.0) * k), pitch: pitch_factor(tuning.pitch + shade.pitch * k), volume: tuning.volume }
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
        let d = Delivery::of(&VoiceTuning::default(), Tone::Plain);
        assert_eq!(d, Delivery { temperature: 0.3, pitch: 0.0, range: 1.0, dynamics: 1.0, gain: 1.0, rate: 1.2, pauses: 1.0, after_ms: 216.0 });
        assert_eq!(MacDelivery::of(&VoiceTuning::default(), Tone::Plain), MacDelivery { rate: 1.2, pitch: 1.0, volume: 1.0 });
    }

    #[test]
    fn expressiveness_runs_from_flat_to_lively() {
        let at = |expressiveness: f64| Delivery::of(&VoiceTuning { expressiveness, ..VoiceTuning::default() }, Tone::Plain);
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
        let up = Delivery::of(&VoiceTuning { pitch: 3.0, pace: 1.0, ..VoiceTuning::default() }, Tone::Plain);
        assert!(near(up.rate * 2f64.powf(3.0 / 12.0), 1.0));
        let down = Delivery::of(&VoiceTuning { pitch: -3.0, pace: 1.6, ..VoiceTuning::default() }, Tone::Plain);
        assert!(near(down.rate * 2f64.powf(-3.0 / 12.0), 1.6));
        // The player takes rates from 0.5 to 2: every pace and pitch fits.
        assert!(down.rate < 2.0 && Delivery::of(&VoiceTuning { pitch: 3.0, pace: 0.8, ..VoiceTuning::default() }, Tone::Plain).rate > 0.5);
        // The Mac voice takes the same pitch as a multiplier and keeps its rate.
        let mac = MacDelivery::of(&VoiceTuning { pitch: -3.0, pace: 1.6, volume: 0.4, ..VoiceTuning::default() }, Tone::Plain);
        assert!(near(mac.pitch, 2f64.powf(-0.25)) && near(mac.rate, 1.6) && near(mac.volume, 0.4));
    }

    #[test]
    fn the_worker_is_asked_in_its_own_words() {
        let d = Delivery::of(&VoiceTuning { pace: 1.0, pitch: -2.0, expressiveness: 1.0, volume: 0.5 }, Tone::Plain);
        let params = d.speak_params("Hello.", "preston", Some(126.0));
        assert_eq!(
            params,
            json!({ "text": "Hello.", "voice": "preston", "temperature": 0.7, "pitch": -2.0, "range": 1.8, "dynamics": 1.4, "gain": 0.5, "center": 126.0, "trim": true, "pauses": 1.0, "pauseAfterMs": 180.0 })
        );
        assert!(d.speak_params("Hello.", "preston", None).get("center").is_none());
    }

    #[test]
    fn each_tone_moves_the_voice_its_own_way_and_only_a_little() {
        let of = |tone| Delivery::of(&VoiceTuning::default(), tone);
        let plain = of(Tone::Plain);
        let pace = |d: Delivery| d.rate * pitch_factor(d.pitch);
        assert!(of(Tone::Calm).pitch < plain.pitch && pace(of(Tone::Calm)) < pace(plain) && of(Tone::Calm).range < 1.0);
        assert!(of(Tone::Bright).pitch > of(Tone::Warm).pitch && of(Tone::Bright).range > of(Tone::Warm).range && pace(of(Tone::Bright)) > pace(plain));
        assert!(of(Tone::Curious).pitch > plain.pitch);
        assert!(of(Tone::Teaching).pauses > 1.0 && pace(of(Tone::Teaching)) < pace(plain) && of(Tone::Teaching).after_ms > plain.after_ms);
        for tone in [Tone::Warm, Tone::Calm, Tone::Curious, Tone::Teaching, Tone::Bright] {
            let d = Delivery::of(&VoiceTuning { expressiveness: 1.0, ..VoiceTuning::default() }, tone);
            assert!(d.pitch.abs() <= 1.0 && (0.88..=1.06).contains(&(pace(d) / 1.2)) && d.range <= 2.5 && d.dynamics <= 2.0, "{tone:?}");
            // The calm end of Expressiveness has no tones, only their pauses.
            let flat = VoiceTuning { expressiveness: 0.0, ..VoiceTuning::default() };
            let (a, b) = (Delivery::of(&flat, tone), Delivery::of(&flat, Tone::Plain));
            assert_eq!((a.pitch, a.range, a.rate, a.temperature), (b.pitch, b.range, b.rate, b.temperature), "{tone:?}");
        }
    }

    #[test]
    fn a_reply_is_said_sentence_by_sentence() {
        let lines = Line::of("All done. I couldn't open 2 files.", None, &VoiceTuning::default(), true);
        assert_eq!(lines.iter().map(|l| (l.text.as_str(), l.tone)).collect::<Vec<_>>(), vec![("All done.", Tone::Warm), ("I couldn't open two files.", Tone::Calm)]);
        // "two" belongs to the "2" at its place in the whole reply.
        assert_eq!(lines[1].spans[3], Span { shown: [26, 27], said: [16, 19] });
        assert!(Line::of("It is called x.", Some(Tone::Teaching), &VoiceTuning::default(), true).iter().all(|l| l.tone == Tone::Teaching));
        assert!(Line::of("\u{1F600}", None, &VoiceTuning::default(), true).is_empty());
        // Part of a sentence is followed by a breath, not by a full stop's pause.
        let part = &Line::of("When the file opens,", None, &VoiceTuning::default(), true)[0];
        assert!(near(part.delivery.after_ms, AFTER_PART * 1.2));
    }
}
