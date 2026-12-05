//! FlowShip's interface sounds on Windows (idea 9; not verified on hardware),
//! synthesized in code exactly like the Swift engine's `SoundRecipes`
//! (apps/desktop/engine/Sources/flowship-engine/Audio/Sounds.swift), which
//! mirrors packages/ui/src/sound/recipes.ts: band-limited square or triangle
//! waves, a stepped envelope per note, notes in sequence, and one lowpass
//! biquad for square waves. Rendered once at 48 kHz and played by
//! `playback::play_named` (a new sound interrupts one still playing).
//! Standard library only, so check 9.1 also runs these tests on the build Mac.

use std::collections::HashMap;
use std::sync::OnceLock;

/// Sample rate the sounds are rendered at.
pub(crate) const RATE: f64 = 48_000.0;

#[derive(Clone, Copy)]
enum Wave {
    Square,
    Triangle,
}

struct Note {
    hz: f64,
    ms: f64,
    gap_ms: f64,
}

struct Recipe {
    wave: Wave,
    gain: f64,
    lowpass_hz: Option<f64>,
    notes: Vec<Note>,
}

const F3: f64 = 174.61;
const A3: f64 = 220.0;
const E5: f64 = 659.25;
const G5: f64 = 783.99;
const C6: f64 = 1046.5;
const E6: f64 = 1318.51;
const G6: f64 = 1567.98;

const fn note(hz: f64, ms: f64) -> Note {
    Note { hz, ms, gap_ms: 0.0 }
}

/// The six sounds the app plays, as in Sounds.swift.
pub(crate) const NAMES: [&str; 6] = ["start", "stop", "lock", "cancel", "error", "done"];

fn recipe(name: &str) -> Option<Recipe> {
    Some(match name {
        "start" => Recipe { wave: Wave::Square, gain: 0.07, lowpass_hz: Some(2600.0), notes: vec![note(G5, 45.0), note(C6, 75.0)] },
        "stop" => Recipe { wave: Wave::Square, gain: 0.07, lowpass_hz: Some(2600.0), notes: vec![note(C6, 45.0), note(G5, 70.0)] },
        "lock" => Recipe { wave: Wave::Triangle, gain: 0.08, lowpass_hz: None, notes: vec![note(C6, 35.0), note(E6, 35.0), note(G6, 60.0)] },
        "cancel" => Recipe { wave: Wave::Triangle, gain: 0.10, lowpass_hz: None, notes: vec![Note { hz: E5, ms: 25.0, gap_ms: 45.0 }, note(E5, 25.0)] },
        "error" => Recipe { wave: Wave::Triangle, gain: 0.16, lowpass_hz: None, notes: vec![note(A3, 90.0), note(F3, 120.0)] },
        "done" => Recipe { wave: Wave::Square, gain: 0.035, lowpass_hz: Some(3200.0), notes: vec![note(E6, 30.0)] },
        _ => return None,
    })
}

/// The stepped envelope: 60 % at 0 ms, 100 % at 2 ms; then 60, 30, 10 and 0 %
/// at 24, 16, 8 and 0 ms before the note ends, never earlier than 4 ms in.
fn envelope(duration: f64) -> Vec<(f64, f64)> {
    let mut events: Vec<(usize, f64, f64)> = vec![(0, 0.0, 0.0), (1, 0.0, 0.6), (2, 0.002, 1.0)];
    for (i, (before, level)) in [(0.024, 0.6), (0.016, 0.3), (0.008, 0.1), (0.0, 0.0)].into_iter().enumerate() {
        events.push((3 + i, (duration - before).max(0.004), level));
    }
    events.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
    events.into_iter().map(|(_, t, l)| (t, l)).collect()
}

/// Fourier partials of Web Audio's oscillators below Nyquist.
fn harmonics(wave: Wave, hz: f64, rate: f64) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    let mut n = 1u32;
    while f64::from(n) * hz < rate / 2.0 {
        let nf = f64::from(n);
        let b = match wave {
            Wave::Square => 4.0 / (std::f64::consts::PI * nf) / 1.17898,
            Wave::Triangle => {
                let sign = if (n / 2).is_multiple_of(2) { 1.0 } else { -1.0 };
                sign * 8.0 / (std::f64::consts::PI * std::f64::consts::PI * nf * nf)
            }
        };
        out.push((nf, b));
        n += 2;
    }
    out
}

/// Web Audio's BiquadFilterNode lowpass (Audio EQ Cookbook, Q in dB).
fn lowpass(x: &mut [f64], cutoff: f64, q_db: f64, rate: f64) {
    let w0 = 2.0 * std::f64::consts::PI * cutoff / rate;
    let alpha = w0.sin() / (2.0 * 10f64.powf(q_db / 20.0));
    let cosw = w0.cos();
    let a0 = 1.0 + alpha;
    let (b0, b1, b2) = ((1.0 - cosw) / 2.0 / a0, (1.0 - cosw) / a0, (1.0 - cosw) / 2.0 / a0);
    let (a1, a2) = (-2.0 * cosw / a0, (1.0 - alpha) / a0);
    let (mut x1, mut x2, mut y1, mut y2) = (0.0, 0.0, 0.0, 0.0);
    for v in x.iter_mut() {
        let x0 = *v;
        let y0 = b0 * x0 + b1 * x1 + b2 * x2 - a1 * y1 - a2 * y2;
        x2 = x1;
        x1 = x0;
        y2 = y1;
        y1 = y0;
        *v = y0;
    }
}

fn render(recipe: &Recipe, rate: f64) -> Vec<f32> {
    let total_ms: f64 = recipe.notes.iter().map(|n| n.ms + n.gap_ms).sum::<f64>() + 12.0;
    let mut out = vec![0.0f64; (total_ms / 1000.0 * rate).ceil() as usize];
    let mut start = 0.0;
    for note in &recipe.notes {
        let duration = note.ms / 1000.0;
        let first = (start * rate).round() as usize;
        let count = (duration * rate).round() as usize;
        let env = envelope(duration);
        let partials = harmonics(recipe.wave, note.hz, rate);
        for i in 0..count {
            let Some(slot) = out.get_mut(first + i) else { break };
            let t = i as f64 / rate;
            let level = env.iter().rev().find(|(time, _)| *time <= t).map_or(0.0, |(_, l)| *l);
            if level == 0.0 {
                continue;
            }
            let phase = 2.0 * std::f64::consts::PI * note.hz * t;
            let v: f64 = partials.iter().map(|(n, b)| b * (n * phase).sin()).sum();
            *slot += v * level * recipe.gain;
        }
        start += duration + note.gap_ms / 1000.0;
    }
    if let Some(cutoff) = recipe.lowpass_hz {
        lowpass(&mut out, cutoff, 0.5, rate);
    }
    out.into_iter().map(|v| v as f32).collect()
}

/// The rendered sound, made once per name.
pub(crate) fn samples(name: &str) -> Option<&'static [f32]> {
    static RENDERED: OnceLock<HashMap<&'static str, Vec<f32>>> = OnceLock::new();
    let all = RENDERED.get_or_init(|| NAMES.iter().filter_map(|n| recipe(n).map(|r| (*n, render(&r, RATE)))).collect());
    all.get(name).map(Vec::as_slice)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sound_renders_short_and_quiet() {
        for name in NAMES {
            let s = samples(name).unwrap();
            let ms = s.len() as f64 / RATE * 1000.0;
            assert!(ms > 30.0 && ms < 400.0, "{name}: {ms} ms");
            let peak = s.iter().fold(0.0f32, |m, v| m.max(v.abs()));
            assert!(peak > 0.005 && peak < 0.3, "{name}: peak {peak}");
        }
        assert!(samples("nope").is_none());
    }

    #[test]
    fn envelope_starts_and_ends_silent() {
        let env = envelope(0.045);
        assert_eq!(env.first(), Some(&(0.0, 0.0)));
        assert_eq!(env.last().map(|e| e.1), Some(0.0));
        // A very short note never releases before 4 ms.
        assert!(envelope(0.003).iter().skip(3).all(|(t, _)| *t >= 0.004));
    }
}
