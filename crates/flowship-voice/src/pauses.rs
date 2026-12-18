//! The quiet parts of a reply (docs/voices.md). The model leaves a stretch of
//! silence before and after every reply, and its pauses between clauses are
//! its own. This takes the silence off both ends, so sound starts sooner and
//! sentences can follow each other at a chosen distance, makes the pauses in
//! between longer when asked, and adds the pause that follows the sentence.
//!
//! The model hands its first pieces over with gaps of up to about 130 ms
//! between them, so a reply that started on the first sound would stutter.
//! `START_SECONDS` of audio is gathered first, and the model's own opening
//! silence counts toward it: sound starts as early as it safely can.

use serde_json::Value;

/// Quieter than this (about -48 dB of full scale) is silence.
const SILENCE: f32 = 0.004;
/// Loudness is looked at over stretches this long.
const BLOCK_SECONDS: f64 = 0.005;
/// Kept of the silence before the first sound and after the last, so no soft edge is cut.
const LEAD_SECONDS: f64 = 0.015;
const TAIL_SECONDS: f64 = 0.060;
/// Silence inside a reply this long is a pause between clauses; shorter is part of a word.
const CLAUSE_SECONDS: f64 = 0.070;
/// No pause grows by more than this.
const MAX_ADDED_SECONDS: f64 = 0.250;
/// Audio gathered before the first piece goes out, opening silence included. The least that never ran
/// dry in 360 recorded replies on a busy Mac; 120 ms ran dry in 21 of them (docs/voices.md).
const START_SECONDS: f64 = 0.180;

/// What a request asks for. Without any of it the audio passes through as made.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pauses {
    /// Take the silence off both ends.
    pub trim: bool,
    /// How long the pauses between clauses last: 1 as made, 1.3 a third longer.
    pub stretch: f32,
    /// Silence after the last sound, in milliseconds.
    pub after_ms: f32,
}

impl Pauses {
    /// Reads `trim`, `pauses` and `pauseAfterMs` from a request's params.
    pub fn from_params(params: &Value) -> Pauses {
        let number = |key: &str| params.get(key).and_then(Value::as_f64).filter(|v| v.is_finite()).map(|v| v as f32);
        Pauses {
            trim: params.get("trim").and_then(Value::as_bool).unwrap_or(false),
            stretch: number("pauses").unwrap_or(1.0).clamp(1.0, 2.0),
            after_ms: number("pauseAfterMs").unwrap_or(0.0).clamp(0.0, 2_000.0),
        }
    }

    fn as_made(&self) -> bool {
        !self.trim && self.stretch <= 1.0 && self.after_ms <= 0.0
    }
}

/// Works on one reply. Feed it the pieces in order, then `finish`.
pub struct Pacer {
    pauses: Pauses,
    rate: f64,
    block: usize,
    /// Audio not looked at yet, less than one block.
    rest: Vec<f32>,
    /// Silence since the last sound, not sent yet.
    quiet: Vec<f32>,
    /// Audio ready to go out, held until enough has gathered to start.
    ready: Vec<f32>,
    /// The silence the reply opened with, until it starts.
    opening: Vec<f32>,
    heard: bool,
    started: bool,
}

impl Pacer {
    pub fn new(pauses: Pauses, sample_rate: u32) -> Pacer {
        let rate = f64::from(sample_rate);
        Pacer { pauses, rate, block: ((rate * BLOCK_SECONDS) as usize).max(1), rest: Vec::new(), quiet: Vec::new(), ready: Vec::new(), opening: Vec::new(), heard: false, started: false }
    }

    fn samples(&self, seconds: f64) -> usize {
        (seconds * self.rate) as usize
    }

    /// Takes the next piece and returns what is ready to play.
    pub fn push(&mut self, pcm: &[f32]) -> Vec<f32> {
        if self.pauses.as_made() {
            return pcm.to_vec();
        }
        self.rest.extend_from_slice(pcm);
        let whole = self.rest.len() - self.rest.len() % self.block;
        let blocks: Vec<f32> = self.rest.drain(..whole).collect();
        for block in blocks.chunks(self.block) {
            self.take(block);
        }
        if !self.started {
            let enough = self.samples(START_SECONDS);
            if self.ready.is_empty() || self.ready.len() + self.opening.len() < enough {
                return Vec::new();
            }
            self.open(enough);
        }
        std::mem::take(&mut self.ready)
    }

    /// The reply starts: as much of its opening silence as makes `enough` audio, and never less than a soft edge needs.
    fn open(&mut self, enough: usize) {
        self.started = true;
        let opening = std::mem::take(&mut self.opening);
        let keep = enough.saturating_sub(self.ready.len()).max(self.samples(LEAD_SECONDS)).min(opening.len());
        self.ready.splice(0..0, opening[opening.len() - keep..].iter().copied());
    }

    /// The end of the reply: its last sound, and the pause after it.
    pub fn finish(&mut self) -> Vec<f32> {
        if self.pauses.as_made() {
            return Vec::new();
        }
        let rest = std::mem::take(&mut self.rest);
        if !rest.is_empty() {
            self.take(&rest);
        }
        if !self.started {
            self.open(0);
        }
        let mut quiet = std::mem::take(&mut self.quiet);
        if self.pauses.trim {
            quiet.truncate(self.samples(TAIL_SECONDS));
        }
        // Whatever is left fades out, so the cut makes no click.
        let n = quiet.len().max(1) as f32;
        self.ready.extend(quiet.iter().enumerate().map(|(i, s)| s * (1.0 - i as f32 / n)));
        if self.heard {
            let after = self.samples(f64::from(self.pauses.after_ms) / 1000.0);
            self.ready.extend(std::iter::repeat_n(0.0, after));
        }
        std::mem::take(&mut self.ready)
    }

    fn take(&mut self, block: &[f32]) {
        let level = (block.iter().map(|s| s * s).sum::<f32>() / block.len() as f32).sqrt();
        if level < SILENCE {
            self.quiet.extend_from_slice(block);
            return;
        }
        let quiet = std::mem::take(&mut self.quiet);
        if !self.heard && self.pauses.trim {
            self.opening = quiet;
        } else {
            self.ready.extend_from_slice(&quiet);
            if self.heard && quiet.len() >= self.samples(CLAUSE_SECONDS) {
                // The pause's own quiet, backwards, so the room sounds the same.
                let added = ((quiet.len() as f32 * (self.pauses.stretch - 1.0)) as usize).min(self.samples(MAX_ADDED_SECONDS));
                self.ready.extend(quiet.iter().rev().cycle().take(added));
            }
        }
        self.heard = true;
        self.ready.extend_from_slice(block);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const RATE: u32 = 24_000;

    fn tone(ms: usize) -> Vec<f32> {
        (0..ms * 24).map(|i| 0.3 * (i as f32 * 0.05).sin()).collect()
    }

    fn quiet(ms: usize) -> Vec<f32> {
        vec![0.0001; ms * 24]
    }

    fn run(pauses: Pauses, audio: &[f32]) -> (Vec<f32>, usize) {
        let mut pacer = Pacer::new(pauses, RATE);
        let mut out = Vec::new();
        let mut first = 0;
        for piece in audio.chunks(1920) {
            let made = pacer.push(piece);
            if first == 0 {
                first = made.len();
            }
            out.extend(made);
        }
        out.extend(pacer.finish());
        (out, first)
    }

    #[test]
    fn without_a_request_the_audio_is_untouched() {
        let audio = [quiet(200), tone(300), quiet(200)].concat();
        assert_eq!(run(Pauses::from_params(&json!({})), &audio).0, audio);
    }

    #[test]
    fn the_silence_around_a_reply_goes_and_its_pause_is_exact() {
        let audio = [quiet(200), tone(300), quiet(200)].concat();
        let (out, first) = run(Pauses { trim: true, stretch: 1.0, after_ms: 100.0 }, &audio);
        // The third piece brings the first 40 ms of sound: 140 ms of silence goes with it to make 180.
        let ms = out.len() / 24;
        assert!((595..=610).contains(&ms), "{ms}");
        assert_eq!(first, 180 * 24, "the first piece is enough to start on");
        assert!(out[..135 * 24].iter().all(|s| s.abs() < 0.01) && out[145 * 24..150 * 24].iter().any(|s| s.abs() > 0.1));
        // Sound from the very start needs none of it.
        let (loud, _) = run(Pauses { trim: true, stretch: 1.0, after_ms: 0.0 }, &[quiet(20), tone(300)].concat());
        assert!((310..=325).contains(&(loud.len() / 24)), "{}", loud.len() / 24);
        // A reply with no sound in it makes no pause either.
        assert!(run(Pauses { trim: true, stretch: 1.0, after_ms: 100.0 }, &quiet(50)).0.len() <= 60 * 24);
    }

    #[test]
    fn pauses_between_clauses_grow_and_short_gaps_do_not() {
        let audio = [tone(200), quiet(200), tone(200), quiet(40), tone(200)].concat();
        let length = |stretch: f32| run(Pauses { trim: false, stretch, after_ms: 0.0 }, &audio).0.len() / 24;
        assert_eq!(length(1.0), 840);
        let longer = length(1.5);
        assert!((930..=945).contains(&longer), "{longer}");
        // Never by more than a quarter of a second.
        let long = [tone(200), quiet(900), tone(200)].concat();
        assert!(run(Pauses { trim: false, stretch: 2.0, after_ms: 0.0 }, &long).0.len() / 24 <= 1_555);
    }

    #[test]
    fn a_short_reply_is_sent_whole() {
        let (out, _) = run(Pauses { trim: true, stretch: 1.0, after_ms: 0.0 }, &[quiet(80), tone(60), quiet(80)].concat());
        // Less than it would wait for: a soft edge, the sound, and the soft end.
        assert!((130..=140).contains(&(out.len() / 24)), "{}", out.len() / 24);
    }
}
