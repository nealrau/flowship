//! What Flow hears when it listens to the Mac's own sound (the `hear` tool).
//!
//! The app captures the Mac's audio output in memory (ScreenCaptureKit, in
//! the Swift engine) and hands the samples here as 16 kHz mono. This module
//! turns them into a short, exact text for the model:
//!
//! * tones as notes: pitch per moment by YIN (50 Hz to 4 kHz), cut into notes
//!   at gaps, at a new attack and at a change of pitch, refined on the
//!   spectrum, named as note and octave with cents from A4 = 440 Hz, with a
//!   confidence; the interval between one tone and the next, by name; notes
//!   that sound together found by harmonic sums and named as a chord by its
//!   pitch classes (chroma templates); a rough tempo when the notes keep a beat;
//! * other sounds by their shape ("a click", "a steady tone near A4", "a sound
//!   that starts sharply and fades") and loudness over time;
//! * silence, said plainly.
//!
//! Speech is written down by the app with its own speech model on the Mac;
//! this module says whether the sound looks like speech and formats the words.
//! Nothing here keeps or sends audio: it reads the samples once and returns
//! text, never samples, under `MAX_CHARS` (about 400 tokens).

use std::f32::consts::PI;
use std::fmt::Write as _;

/// The rate the engine delivers and the speech model hears.
pub const RATE: u32 = 16_000;
/// The text the model gets stays under this many characters (about 400 tokens).
pub const MAX_CHARS: usize = 1600;
/// Lowest and highest pitch the tone reader looks for.
pub const MIN_HZ: f32 = 50.0;
pub const MAX_HZ: f32 = 4000.0;
/// A clip whose loudest moment is below this (dBFS, RMS over 10 ms) is silence.
pub const SILENT_DB: f32 = -65.0;
/// A moment counts as sounding when it is within this many dB of the loudest.
const RANGE_DB: f32 = 40.0;
/// 10 ms between analysis frames.
const HOP: usize = 160;
/// YIN's integration window, 32 ms.
const WIN: usize = 512;
/// YIN's dip threshold (the paper's 0.1 to 0.15).
const YIN_DIP: f32 = 0.15;
/// A frame's pitch counts when its clarity (1 minus YIN's aperiodicity) is at least this.
const VOICED: f32 = 0.75;
/// The most tones, chords and sounds listed before "and N more".
const MAX_ITEMS: usize = 16;
/// The most characters of written speech.
const MAX_WORDS_CHARS: usize = 900;

/// What the model asked to listen for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Want {
    /// Decide from the sound: tones, speech, or other sounds.
    Auto,
    Music,
    Speech,
    Sound,
}

impl Want {
    pub fn parse(what: Option<&str>) -> Want {
        match what.map(|w| w.trim().to_ascii_lowercase()).as_deref() {
            Some("music" | "tone" | "tones" | "notes" | "note" | "pitch") => Want::Music,
            Some("speech" | "voice" | "words") => Want::Speech,
            Some("sound" | "sounds" | "noise") => Want::Sound,
            _ => Want::Auto,
        }
    }
}

/* ------------------------------------------------------------ pitch */

/// One pitch reading: the frequency and how clearly periodic the sound was (0 to 1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pitch {
    pub hz: f32,
    pub clarity: f32,
}

/// The pitch of one frame by YIN (de Cheveigné and Kawahara, 2002): the
/// cumulative mean normalized difference, its first dip under the threshold
/// (or its lowest point), and a parabola through the dip. Needs `WIN` samples
/// plus one period of the lowest pitch; returns None for silence or a frame
/// too short.
pub fn yin(x: &[f32], rate: u32) -> Option<Pitch> {
    let rate = rate as f32;
    let tau_min = ((rate / MAX_HZ).floor() as usize).max(2);
    let tau_max = (rate / MIN_HZ).ceil() as usize;
    let w = WIN.min(x.len().saturating_sub(tau_max));
    if w < WIN / 2 {
        return None;
    }
    let energy: f32 = x[..w].iter().map(|s| s * s).sum();
    if energy <= 1e-10 {
        return None;
    }
    let mut d = vec![0f32; tau_max + 1];
    for (tau, slot) in d.iter_mut().enumerate().skip(1) {
        let mut sum = 0f32;
        for j in 0..w {
            let diff = x[j] - x[j + tau];
            sum += diff * diff;
        }
        *slot = sum;
    }
    let mut cmnd = vec![1f32; tau_max + 1];
    let mut running = 0f32;
    for tau in 1..=tau_max {
        running += d[tau];
        cmnd[tau] = if running > 0.0 { d[tau] * tau as f32 / running } else { 1.0 };
    }
    let mut pick = None;
    let mut tau = tau_min;
    while tau <= tau_max {
        if cmnd[tau] < YIN_DIP {
            while tau < tau_max && cmnd[tau + 1] < cmnd[tau] {
                tau += 1;
            }
            pick = Some(tau);
            break;
        }
        tau += 1;
    }
    let tau = pick.unwrap_or_else(|| (tau_min..=tau_max).min_by(|a, b| cmnd[*a].total_cmp(&cmnd[*b])).unwrap_or(tau_min));
    let shift = if tau > 1 && tau < tau_max {
        let (a, b, c) = (cmnd[tau - 1], cmnd[tau], cmnd[tau + 1]);
        let denom = a - 2.0 * b + c;
        if denom > 0.0 { (0.5 * (a - c) / denom).clamp(-0.5, 0.5) } else { 0.0 }
    } else {
        0.0
    };
    let mut period = tau as f32 + shift;
    let mut clarity = (1.0 - cmnd[tau]).clamp(0.0, 1.0);
    // High notes: a period of a few samples falls between whole lags, where
    // the dips are shallow and the first clear one is two or three periods
    // long. Lags between samples (a windowed sinc) settle it: the shortest
    // whole fraction of the period that repeats as well is the period, read
    // to a hundredth of a sample.
    if period < FINE_LAG {
        let ratio = |lag: f32| diff_at(x, w, lag) / (2.0 * energy);
        let shortest = rate / (MAX_HZ * 1.03);
        let mut fine = settle(period, &ratio);
        for k in [4.0, 3.0, 2.0] {
            let part = fine / k;
            if part >= shortest && ratio(part) < 0.1 {
                fine = settle(part, &ratio);
                break;
            }
        }
        period = fine;
        clarity = (1.0 - 2.0 * ratio(fine)).clamp(0.0, 1.0);
    }
    let hz = rate / period;
    (MIN_HZ * 0.97..=MAX_HZ * 1.03).contains(&hz).then_some(Pitch { hz, clarity })
}

/// Below this lag (samples, about 670 Hz at 16 kHz) YIN's whole-sample lags are refined between samples.
const FINE_LAG: f32 = 24.0;

/// YIN's difference at a lag between samples: the frame against itself read
/// `lag` samples later through a 16-tap Hann windowed sinc.
fn diff_at(x: &[f32], w: usize, lag: f32) -> f32 {
    let base = lag.floor() as isize;
    let frac = lag - base as f32;
    let taps: Vec<(isize, f32)> = (-7..=8)
        .map(|k: isize| {
            let t = k as f32 - frac;
            let sinc = if t.abs() < 1e-6 { 1.0 } else { (PI * t).sin() / (PI * t) };
            (k, sinc * (0.5 + 0.5 * (PI * t / 8.0).cos()))
        })
        .collect();
    let mut sum = 0f32;
    for (j, xj) in x.iter().enumerate().take(w) {
        let mut later = 0f32;
        for &(k, tap) in &taps {
            let at = j as isize + base + k;
            if at >= 0 && (at as usize) < x.len() {
                later += x[at as usize] * tap;
            }
        }
        let diff = xj - later;
        sum += diff * diff;
    }
    sum
}

/// The lag near `start` (within 0.6 of a sample) where `cost` is lowest, by golden section.
fn settle(start: f32, cost: &impl Fn(f32) -> f32) -> f32 {
    let golden = 0.618_034f32;
    let (mut lo, mut hi) = ((start - 0.6).max(1.0), start + 0.6);
    let mut a = hi - golden * (hi - lo);
    let mut b = lo + golden * (hi - lo);
    let (mut fa, mut fb) = (cost(a), cost(b));
    for _ in 0..18 {
        if fa < fb {
            hi = b;
            b = a;
            fb = fa;
            a = hi - golden * (hi - lo);
            fa = cost(a);
        } else {
            lo = a;
            a = b;
            fa = fb;
            b = lo + golden * (hi - lo);
            fb = cost(b);
        }
    }
    (lo + hi) / 2.0
}

/// MIDI note number (fractional) of a frequency, A4 = 440 Hz = 69.
pub fn midi_of(hz: f32) -> f32 {
    69.0 + 12.0 * (hz / 440.0).log2()
}

const NAMES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];

/// A frequency as the nearest note (A4 = 440 Hz) and how far from it, in cents.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteName {
    /// "C4", "F#5".
    pub name: String,
    pub midi: i32,
    /// -50 to +50.
    pub cents: i32,
}

pub fn note_name(hz: f32) -> NoteName {
    let m = midi_of(hz);
    let midi = m.round() as i32;
    let cents = ((m - midi as f32) * 100.0).round() as i32;
    NoteName { name: format!("{}{}", NAMES[midi.rem_euclid(12) as usize], midi.div_euclid(12) - 1), midi, cents }
}

/// The name of an interval of `semitones` (its size; the direction is said apart).
pub fn interval_name(semitones: i32) -> String {
    const SIMPLE: [&str; 13] = [
        "unison",
        "minor second",
        "major second",
        "minor third",
        "major third",
        "perfect fourth",
        "tritone",
        "perfect fifth",
        "minor sixth",
        "major sixth",
        "minor seventh",
        "major seventh",
        "octave",
    ];
    let n = semitones.unsigned_abs() as usize;
    match n {
        0..=12 => SIMPLE[n].to_string(),
        24 => "two octaves".to_string(),
        13..=23 => format!("an octave and a {}", SIMPLE[n - 12]),
        _ => format!("{n} semitones"),
    }
}

/// "up 4 semitones (major third)", "down 1 semitone (minor second)", "the same note (unison)".
pub fn step_words(semitones: i32) -> String {
    let n = semitones.unsigned_abs();
    let name = interval_name(semitones);
    match semitones {
        0 => "the same note (unison)".to_string(),
        s => format!("{} {n} semitone{} ({name})", if s > 0 { "up" } else { "down" }, if n == 1 { "" } else { "s" }),
    }
}

/* ------------------------------------------------------------ spectrum */

/// In place radix-2 FFT; `re.len()` is a power of two.
fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let step = -2.0 * std::f64::consts::PI / len as f64;
        let half = len / 2;
        let twiddles: Vec<(f32, f32)> = (0..half).map(|k| ((step * k as f64).cos() as f32, (step * k as f64).sin() as f32)).collect();
        for start in (0..n).step_by(len) {
            for (k, &(c, s)) in twiddles.iter().enumerate() {
                let (a, b) = (start + k, start + k + half);
                let (vr, vi) = (re[b] * c - im[b] * s, re[b] * s + im[b] * c);
                re[b] = re[a] - vr;
                im[b] = im[a] - vi;
                re[a] += vr;
                im[a] += vi;
            }
        }
        len <<= 1;
    }
}

fn hann(n: usize) -> Vec<f32> {
    (0..n).map(|i| 0.5 - 0.5 * (2.0 * PI * i as f32 / n as f32).cos()).collect()
}

/// The average magnitude spectrum of `x` in Hann windowed frames of `frame`
/// samples (half overlapping), each zero padded to `size`. Bin k is k * rate / size Hz.
fn spectrum(x: &[f32], frame: usize, size: usize) -> Vec<f32> {
    let frame = frame.min(size).min(x.len().max(1));
    let window = hann(frame);
    let mut power = vec![0f32; size / 2];
    let mut count = 0;
    let mut start = 0;
    loop {
        let end = (start + frame).min(x.len());
        let mut re = vec![0f32; size];
        let mut im = vec![0f32; size];
        for (i, s) in x[start..end].iter().enumerate() {
            re[i] = s * window[i];
        }
        fft(&mut re, &mut im);
        for (k, p) in power.iter_mut().enumerate() {
            *p += re[k] * re[k] + im[k] * im[k];
        }
        count += 1;
        if end >= x.len() {
            break;
        }
        start += frame / 2;
        if start + frame / 2 >= x.len() {
            break;
        }
    }
    power.iter().map(|p| (p / count as f32).sqrt()).collect()
}

/// The peak of `mag` near `bin`, placed between bins by a parabola through the log magnitudes.
fn peak_at(mag: &[f32], k: usize) -> f32 {
    if k == 0 || k + 1 >= mag.len() {
        return k as f32;
    }
    let (a, b, c) = (mag[k - 1].max(1e-12).ln(), mag[k].max(1e-12).ln(), mag[k + 1].max(1e-12).ln());
    let denom = a - 2.0 * b + c;
    if denom < 0.0 { k as f32 + (0.5 * (a - c) / denom).clamp(-0.5, 0.5) } else { k as f32 }
}

/// A finer pitch for a steady tone, from the spectrum of up to a second of it:
/// the peak near the YIN estimate, when it is there and agrees within a third
/// of a semitone. A tone without its fundamental keeps the YIN estimate.
fn refine(x: &[f32], rate: u32, hz: f32) -> Option<f32> {
    let take = x.len().min(16_384);
    if take < 1024 {
        return None;
    }
    let mid = &x[(x.len() - take) / 2..][..take];
    let size = (take.next_power_of_two() * 2).clamp(8192, 32_768);
    let mag = spectrum(mid, take, size);
    let bin_hz = rate as f32 / size as f32;
    let lo = ((hz * 0.97) / bin_hz).floor().max(1.0) as usize;
    let hi = (((hz * 1.03) / bin_hz).ceil() as usize).min(mag.len().saturating_sub(2));
    if lo >= hi {
        return None;
    }
    let k = (lo..=hi).max_by(|a, b| mag[*a].total_cmp(&mag[*b]))?;
    let top = mag.iter().copied().fold(0f32, f32::max);
    if mag[k] < 0.05 * top || mag[k] < mag[k - 1] || mag[k] < mag[k + 1] {
        return None;
    }
    let found = peak_at(&mag, k) * bin_hz;
    ((midi_of(found) - midi_of(hz)).abs() < 0.33).then_some(found)
}

/// Notes sounding together, by harmonic sums over the spectrum's peaks: the
/// peak whose harmonics add up to the most is a note; its harmonics are then
/// explained, and the next note must stand on its own fundamental. Returns
/// (Hz, salience) strongest first. Octaves of a note already found are not
/// told apart from its harmonics.
fn notes_together(mag: &[f32], bin_hz: f32) -> Vec<(f32, f32)> {
    let band = |hz: f32| (MIN_HZ..=MAX_HZ).contains(&hz);
    let top = mag.iter().enumerate().filter(|(k, _)| band(*k as f32 * bin_hz)).map(|(_, m)| *m).fold(0f32, f32::max);
    if top <= 0.0 {
        return Vec::new();
    }
    let mut peaks: Vec<(f32, f32)> =
        (1..mag.len() - 1).filter(|&k| band(k as f32 * bin_hz) && mag[k] >= 0.05 * top && mag[k] > mag[k - 1] && mag[k] >= mag[k + 1]).map(|k| (peak_at(mag, k) * bin_hz, mag[k])).collect();
    peaks.sort_by(|a, b| b.1.total_cmp(&a.1));
    peaks.truncate(40);
    let mut explained = vec![false; peaks.len()];
    let near = |f: f32, target: f32| (f / target - 1.0).abs() < 0.03;
    let mut found: Vec<(f32, f32)> = Vec::new();
    while found.len() < 5 {
        let salience = |c: f32, explained: &[bool]| -> f32 {
            (1..=10)
                .map(|h| {
                    let target = c * h as f32;
                    peaks.iter().enumerate().filter(|(_, p)| near(p.0, target)).map(|(i, p)| if explained[i] { p.1 * 0.5 } else { p.1 }).fold(0f32, f32::max) / (h as f32).sqrt()
                })
                .sum()
        };
        let best = peaks
            .iter()
            .enumerate()
            .filter(|(i, p)| !explained[*i] && (60.0..=2100.0).contains(&p.0) && p.1 >= 0.1 * top)
            .map(|(_, p)| (p.0, salience(p.0, &explained)))
            .max_by(|a, b| a.1.total_cmp(&b.1));
        let Some((hz, sal)) = best else { break };
        if found.first().is_some_and(|first| sal < 0.3 * first.1) {
            break;
        }
        for (i, p) in peaks.iter().enumerate() {
            if (1..=10).any(|h| near(p.0, hz * h as f32)) {
                explained[i] = true;
            }
        }
        found.push((hz, sal));
    }
    found
}

/// How noise-like a spectrum is: the geometric over the arithmetic mean of its power (0 tonal, 1 white noise).
fn flatness(mag: &[f32], bin_hz: f32) -> f32 {
    let band: Vec<f32> = mag.iter().enumerate().filter(|(k, _)| (100.0..=6000.0).contains(&(*k as f32 * bin_hz))).map(|(_, m)| m * m + 1e-12).collect();
    if band.is_empty() {
        return 0.0;
    }
    let geo = (band.iter().map(|p| p.ln()).sum::<f32>() / band.len() as f32).exp();
    let arith = band.iter().sum::<f32>() / band.len() as f32;
    (geo / arith).clamp(0.0, 1.0)
}

/* ------------------------------------------------------------ chords */

const CHORDS: [(&str, &[i32]); 13] = [
    ("major", &[0, 4, 7]),
    ("minor", &[0, 3, 7]),
    ("diminished", &[0, 3, 6]),
    ("augmented", &[0, 4, 8]),
    ("sus2", &[0, 2, 7]),
    ("sus4", &[0, 5, 7]),
    ("dominant seventh", &[0, 4, 7, 10]),
    ("major seventh", &[0, 4, 7, 11]),
    ("minor seventh", &[0, 3, 7, 10]),
    ("half-diminished seventh", &[0, 3, 6, 10]),
    ("diminished seventh", &[0, 3, 6, 9]),
    ("minor major seventh", &[0, 3, 7, 11]),
    ("augmented seventh", &[0, 4, 8, 10]),
];

/// The chord three or more notes make, by their pitch classes against chord
/// templates (cosine of the chroma vectors), with how well they fit. A bass
/// note other than the root is named ("C major, E in the bass").
pub fn chord_name(notes: &[(f32, f32)]) -> Option<(String, f32)> {
    if notes.len() < 3 {
        return None;
    }
    let mut chroma = [0f32; 12];
    for (hz, weight) in notes {
        chroma[note_name(*hz).midi.rem_euclid(12) as usize] += weight.max(0.0).sqrt();
    }
    let norm = chroma.iter().map(|c| c * c).sum::<f32>().sqrt();
    if norm <= 0.0 {
        return None;
    }
    let mut best: Option<(usize, usize, f32)> = None;
    for root in 0..12 {
        for (t, (_, shape)) in CHORDS.iter().enumerate() {
            let mut dot = 0.0;
            for step in shape.iter() {
                dot += chroma[(root + *step as usize) % 12];
            }
            let fit = dot / (norm * (shape.len() as f32).sqrt());
            if best.is_none_or(|b| fit > b.2 + 1e-4) {
                best = Some((root, t, fit));
            }
        }
    }
    let (root, t, fit) = best?;
    let bass = notes.iter().map(|n| n.0).fold(f32::MAX, f32::min);
    let bass_class = note_name(bass).midi.rem_euclid(12) as usize;
    let mut name = format!("{} {}", NAMES[root], CHORDS[t].0);
    if bass_class != root {
        let _ = write!(name, ", {} in the bass", NAMES[bass_class]);
    }
    Some((name, fit))
}

/* ------------------------------------------------------------ analysis */

/// A tone, or notes sounding together, between two times (seconds from the start).
#[derive(Clone, Debug, PartialEq)]
pub struct Heard {
    pub start: f32,
    pub end: f32,
    /// One frequency for a tone; several, low to high, for notes together.
    pub notes: Vec<f32>,
    /// For three or more notes: the chord they make.
    pub chord: Option<String>,
    /// 0 to 1.
    pub confidence: f32,
    /// A tone whose pitch slides: from and to (Hz).
    pub slide: Option<(f32, f32)>,
}

/// A sound that is not a steady tone: its time, its loudness and its shape in words.
#[derive(Clone, Debug, PartialEq)]
pub struct Sound {
    pub start: f32,
    pub end: f32,
    pub peak_db: f32,
    pub words: String,
}

/// Everything read from one clip.
#[derive(Clone, Debug, PartialEq)]
pub struct Analysis {
    pub seconds: f32,
    /// The loudest moment (RMS over 10 ms), dBFS.
    pub peak_db: f32,
    pub silent: bool,
    /// Tones and notes together, in time order.
    pub heard: Vec<Heard>,
    /// Every stretch of sound, by shape.
    pub sounds: Vec<Sound>,
    /// Loudness per slice of `slice` seconds; None where silent.
    pub loudness: Vec<Option<f32>>,
    pub slice: f32,
    /// The sound has the voicing and moving pitch of speech.
    pub speech_like: bool,
    /// Where something sounds (seconds).
    pub regions: Vec<(f32, f32)>,
    /// Seconds between note starts, when they keep a beat.
    pub beat: Option<f32>,
}

struct Frame {
    db: f32,
    pitch: Option<Pitch>,
}

fn db_of(x: &[f32]) -> f32 {
    if x.is_empty() {
        return -120.0;
    }
    let rms = (x.iter().map(|s| s * s).sum::<f32>() / x.len() as f32).sqrt();
    20.0 * rms.max(1e-6).log10()
}

fn median(v: &mut [f32]) -> f32 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(f32::total_cmp);
    let n = v.len();
    if n % 2 == 1 { v[n / 2] } else { (v[n / 2 - 1] + v[n / 2]) / 2.0 }
}

/// Reads one clip of 16 kHz mono samples. `want` makes the tone reader strict
/// (Auto: a tone must hold its pitch for 120 ms, so vowels in speech are not
/// called tones) or lenient (Music).
pub fn analyze(samples: &[f32], rate: u32, want: Want) -> Analysis {
    let seconds = samples.len() as f32 / rate as f32;
    let hop_s = HOP as f32 / rate as f32;
    let count = samples.len().div_ceil(HOP);
    let mut frames: Vec<Frame> = (0..count).map(|i| Frame { db: db_of(&samples[i * HOP..(i * HOP + HOP).min(samples.len())]), pitch: None }).collect();
    let peak_db = frames.iter().map(|f| f.db).fold(-120.0, f32::max);
    let (slice, loudness) = loudness_over_time(&frames, seconds, hop_s);
    let silent = peak_db < SILENT_DB;
    let mut analysis = Analysis { seconds, peak_db, silent, heard: Vec::new(), sounds: Vec::new(), loudness, slice, speech_like: false, regions: Vec::new(), beat: None };
    if silent {
        return analysis;
    }
    let floor = SILENT_DB.max(peak_db - RANGE_DB);
    let tau_max = (rate as f32 / MIN_HZ).ceil() as usize;
    for (i, frame) in frames.iter_mut().enumerate() {
        if frame.db > floor {
            let start = i * HOP;
            let end = (start + WIN + tau_max + 1).min(samples.len());
            frame.pitch = yin(&samples[start..end], rate);
        }
    }
    let active: Vec<bool> = frames.iter().map(|f| f.db > floor).collect();
    // Stretches of sound: gaps of 20 ms or less are bridged.
    let runs = runs_of(&active, 2);
    analysis.regions = runs.iter().map(|&(a, b)| (a as f32 * hop_s, ((b + 1) as f32 * hop_s).min(seconds))).collect();
    let strict = want == Want::Auto;
    let mut heard = Vec::new();
    let mut onsets = Vec::new();
    for &(a, b) in &runs {
        for (s, e, struck) in split_notes(&frames, a, b) {
            onsets.push(s as f32 * hop_s);
            if let Some(h) = read_note(samples, rate, &frames, s, e, strict) {
                heard.push((h, struck));
            }
        }
    }
    analysis.heard = merge_same(heard);
    // Every stretch of sound by its shape, with short gaps (150 ms) bridged.
    analysis.sounds = runs_of(&active, 15).into_iter().map(|(a, b)| describe_sound(samples, rate, &frames, a, b)).collect();
    analysis.speech_like = speech_like(&frames, &runs, &analysis.heard, hop_s);
    analysis.beat = beat(&onsets);
    analysis
}

/// Runs of true, with gaps of up to `bridge` false frames joined.
fn runs_of(active: &[bool], bridge: usize) -> Vec<(usize, usize)> {
    let mut runs: Vec<(usize, usize)> = Vec::new();
    for (i, on) in active.iter().enumerate() {
        if !on {
            continue;
        }
        match runs.last_mut() {
            Some(last) if i - last.1 <= bridge + 1 => last.1 = i,
            _ => runs.push((i, i)),
        }
    }
    runs
}

/// Cuts a stretch of sound into notes: at a new attack (the level jumps 9 dB
/// within 30 ms) and where a clear pitch moves more than half a
/// semitone and holds there for 50 ms.
/// Each note says whether it began at a new attack.
fn split_notes(frames: &[Frame], a: usize, b: usize) -> Vec<(usize, usize, bool)> {
    let clear = |i: usize| frames[i].pitch.filter(|p| p.clarity >= 0.85).map(|p| midi_of(p.hz));
    let mut cuts = vec![a];
    let mut struck = vec![a];
    let mut reference: Option<f32> = None;
    let mut i = a;
    while i <= b {
        let last = *cuts.last().unwrap_or(&a);
        let long_enough = i >= last + 5;
        // A new attack.
        if long_enough && i >= a + 3 && frames[i].db - frames[i - 3].db > 9.0 {
            cuts.push(i);
            struck.push(i);
            reference = None;
            i += 1;
            continue;
        }
        if let Some(m) = clear(i) {
            match reference {
                None => reference = Some(m),
                Some(r) if (m - r).abs() > 0.5 && long_enough && i + 4 <= b => {
                    let ahead: Vec<f32> = (i..i + 5).filter_map(clear).collect();
                    let steady = ahead.len() == 5 && ahead.iter().all(|x| (x - m).abs() < 0.5);
                    if steady {
                        cuts.push(i);
                        reference = Some(m);
                        i += 5;
                        continue;
                    }
                }
                Some(r) => reference = Some(r + (m - r) * 0.2),
            }
        }
        i += 1;
    }
    let mut notes = Vec::new();
    for (k, &start) in cuts.iter().enumerate() {
        let end = cuts.get(k + 1).map_or(b, |next| next - 1);
        if end >= start {
            notes.push((start, end, struck.contains(&start)));
        }
    }
    notes
}

/// One note's reading: a tone, notes together, or nothing tonal.
fn read_note(samples: &[f32], rate: u32, frames: &[Frame], a: usize, b: usize, strict: bool) -> Option<Heard> {
    let hop_s = HOP as f32 / rate as f32;
    let len = b + 1 - a;
    let (min_frames, max_spread) = if strict { (12, 25.0) } else { (5, 60.0) };
    if len < min_frames {
        return None;
    }
    // Leave out the attack and the release, where the pitch is not settled.
    let edge = if len >= 12 { 2 } else { 0 };
    let inner = (a + edge)..=(b - edge);
    let total = inner.clone().count().max(1);
    let voiced: Vec<Pitch> = inner.clone().filter_map(|i| frames[i].pitch).filter(|p| p.clarity >= VOICED).collect();
    let share = voiced.len() as f32 / total as f32;
    let (start, end) = (a as f32 * hop_s, ((b + 1) as f32 * hop_s).min(samples.len() as f32 / rate as f32));
    let span = &samples[(a * HOP).min(samples.len())..((b + 1) * HOP + HOP).min(samples.len())];
    // Notes together, read on the spectrum.
    let size = if span.len() >= 4096 { 4096 } else { 2048 };
    let mag = spectrum(span, size, 4096);
    let bin_hz = rate as f32 / 4096.0;
    let together = notes_together(&mag, bin_hz);
    if together.len() >= 2 {
        let mut notes: Vec<(f32, f32)> = together.clone();
        notes.sort_by(|x, y| x.0.total_cmp(&y.0));
        let strongest = together[0].1;
        let weakest = together.iter().map(|n| n.1).fold(f32::MAX, f32::min);
        let mut confidence = (0.55 + 0.45 * (weakest / strongest).min(1.0)).min(0.95);
        let chord = chord_name(&notes).map(|(name, fit)| {
            confidence *= fit;
            name
        });
        // A clear single pitch with weak partners is one tone, not a chord.
        let mut clarities: Vec<f32> = voiced.iter().map(|p| p.clarity).collect();
        let clarity = median(&mut clarities);
        if !(share >= 0.8 && clarity >= 0.95 && weakest < 0.45 * strongest) {
            return Some(Heard { start, end, notes: notes.iter().map(|n| n.0).collect(), chord, confidence, slide: None });
        }
    }
    if share < 0.6 || voiced.len() < min_frames.min(total) {
        return None;
    }
    let mut midis: Vec<f32> = voiced.iter().map(|p| midi_of(p.hz)).collect();
    let mut clarities: Vec<f32> = voiced.iter().map(|p| p.clarity).collect();
    let quarter = (midis.len() / 4).max(1);
    let (mut head, mut tail) = (midis[..quarter].to_vec(), midis[midis.len() - quarter..].to_vec());
    let (from, to) = (median(&mut head), median(&mut tail));
    let center = median(&mut midis.clone());
    let spread = {
        let mut dev: Vec<f32> = midis.iter().map(|m| (m - center).abs() * 100.0).collect();
        median(&mut dev)
    };
    let clarity = median(&mut clarities);
    if (to - from).abs() >= 1.0 && spread > 30.0 {
        if strict {
            return None;
        }
        let hz = |m: f32| 440.0 * 2f32.powf((m - 69.0) / 12.0);
        return Some(Heard { start, end, notes: vec![hz(center)], chord: None, confidence: (clarity * share).min(0.7), slide: Some((hz(from), hz(to))) });
    }
    if spread > max_spread {
        return None;
    }
    midis.sort_by(f32::total_cmp);
    let estimate = 440.0 * 2f32.powf((center - 69.0) / 12.0);
    let hz = refine(span, rate, estimate).unwrap_or(estimate);
    let mut confidence = clarity * share.sqrt();
    if spread > 20.0 {
        confidence *= (20.0 / spread).sqrt();
    }
    Some(Heard { start, end, notes: vec![hz], chord: None, confidence: confidence.clamp(0.0, 1.0), slide: None })
}

/// Neighbouring readings of the same notes with no gap between them are one
/// (a chord whose pitch reading wavered is not cut in pieces), unless the
/// second began at a new attack (the same note played again).
fn merge_same(heard: Vec<(Heard, bool)>) -> Vec<Heard> {
    let mut out: Vec<Heard> = Vec::new();
    for (h, struck) in heard {
        if let Some(last) = out.last_mut() {
            let same = !struck
                && last.slide.is_none()
                && h.slide.is_none()
                && last.notes.len() == h.notes.len()
                && last.notes.iter().zip(&h.notes).all(|(x, y)| note_name(*x).midi == note_name(*y).midi)
                && h.start - last.end < 0.015;
            if same {
                last.end = h.end;
                last.confidence = last.confidence.max(h.confidence);
                continue;
            }
        }
        out.push(h);
    }
    out
}

/// One stretch of sound in words: how long, how it starts and ends, and whether it is a tone or noise.
fn describe_sound(samples: &[f32], rate: u32, frames: &[Frame], a: usize, b: usize) -> Sound {
    let hop_s = HOP as f32 / rate as f32;
    let start = a as f32 * hop_s;
    let end = ((b + 1) as f32 * hop_s).min(samples.len() as f32 / rate as f32);
    let dur = end - start;
    let levels: Vec<f32> = frames[a..=b].iter().map(|f| f.db).collect();
    let peak_db = levels.iter().copied().fold(-120.0, f32::max);
    let peak_at = levels.iter().position(|l| *l >= peak_db).unwrap_or(0) as f32 / levels.len() as f32;
    let held = levels.iter().filter(|l| **l >= peak_db - 6.0).count() as f32 / levels.len() as f32;
    let tail = levels[levels.len().saturating_sub(3)..].iter().copied().fold(-120.0, f32::max);
    let mut pitches: Vec<f32> = frames[a..=b].iter().filter_map(|f| f.pitch).filter(|p| p.clarity >= VOICED).map(|p| midi_of(p.hz)).collect();
    let tonal = pitches.len() as f32 >= 0.6 * levels.len() as f32;
    let span = &samples[(a * HOP).min(samples.len())..((b + 1) * HOP + HOP).min(samples.len())];
    let size = if span.len() >= 4096 { 4096 } else { 2048 };
    let noisy = !tonal && flatness(&spectrum(span, size, 4096), rate as f32 / 4096.0) > 0.25;
    let what = if tonal {
        let m = median(&mut pitches);
        format!("tone near {}", note_name(440.0 * 2f32.powf((m - 69.0) / 12.0)).name)
    } else if noisy {
        "noise".to_string()
    } else {
        "sound".to_string()
    };
    let words = if dur < 0.08 {
        if tonal { format!("a short beep ({what})") } else { "a click".to_string() }
    } else if held >= 0.6 {
        format!("a steady {what}")
    } else if peak_at < 0.3 && tail < peak_db - 12.0 {
        format!("a {what} that starts sharply and fades")
    } else if peak_at > 0.7 {
        format!("a {what} that grows louder")
    } else {
        format!("a {what} that rises and falls")
    };
    Sound { start, end, peak_db, words }
}

/// Loudness in up to 12 equal slices of the clip (None where silent).
fn loudness_over_time(frames: &[Frame], seconds: f32, hop_s: f32) -> (f32, Vec<Option<f32>>) {
    if frames.is_empty() || seconds <= 0.0 {
        return (0.0, Vec::new());
    }
    let steps = ((seconds / 0.25).ceil() as usize).clamp(1, 12);
    let slice = seconds / steps as f32;
    let values = (0..steps)
        .map(|s| {
            let (from, to) = (s as f32 * slice, (s + 1) as f32 * slice);
            let loudest = frames.iter().enumerate().filter(|(i, _)| {
                let t = *i as f32 * hop_s;
                t >= from && t < to
            });
            let db = loudest.map(|(_, f)| f.db).fold(-120.0, f32::max);
            (db >= SILENT_DB).then_some(db)
        })
        .collect();
    (slice, values)
}

/// Speech: voicing that comes and goes a few times a second, with a pitch that keeps moving and few held tones.
fn speech_like(frames: &[Frame], runs: &[(usize, usize)], heard: &[Heard], hop_s: f32) -> bool {
    let active: Vec<usize> = runs.iter().flat_map(|&(a, b)| a..=b).collect();
    if active.len() as f32 * hop_s < 0.4 {
        return false;
    }
    let voiced = |i: usize| frames[i].pitch.is_some_and(|p| p.clarity >= VOICED);
    let share = active.iter().filter(|i| voiced(**i)).count() as f32 / active.len() as f32;
    let switches = active.windows(2).filter(|w| w[1] == w[0] + 1 && voiced(w[0]) != voiced(w[1])).count() as f32;
    let per_second = switches / (active.len() as f32 * hop_s);
    let held: f32 = heard.iter().filter(|h| h.notes.len() == 1 && h.slide.is_none()).map(|h| h.end - h.start).sum();
    let held_share = held / (active.len() as f32 * hop_s);
    (0.2..=0.92).contains(&share) && per_second >= 2.0 && held_share < 0.5
}

/// The time between note starts when they keep a beat (spread under a quarter), at least four starts.
fn beat(onsets: &[f32]) -> Option<f32> {
    if onsets.len() < 4 {
        return None;
    }
    let mut gaps: Vec<f32> = onsets.windows(2).map(|w| w[1] - w[0]).filter(|g| *g > 0.08).collect();
    if gaps.len() < 3 {
        return None;
    }
    let mid = median(&mut gaps.clone());
    let mean = gaps.iter().sum::<f32>() / gaps.len() as f32;
    let sd = (gaps.iter().map(|g| (g - mean).powi(2)).sum::<f32>() / gaps.len() as f32).sqrt();
    gaps.clear();
    (sd / mean < 0.25 && mid > 0.15 && mid < 2.0).then_some(mid)
}

/* ------------------------------------------------------------ the text */

/// What the speech model wrote, with times (seconds from the start).
#[derive(Clone, Debug, PartialEq)]
pub struct Words {
    pub start: f32,
    pub end: f32,
    pub text: String,
}

/// The speech part of a report, as the app found it.
#[derive(Clone, Debug, PartialEq)]
pub enum Speech {
    /// Not looked for (music or sound asked, or nothing like speech in Auto).
    NotLooked,
    /// Looked for, and none heard.
    None,
    Words(Vec<Words>),
    /// Speech at these times, but no speech model is ready to write it down.
    NoModel(Vec<(f32, f32)>),
    /// Speech at these times; writing it down failed.
    Failed(Vec<(f32, f32)>),
}

/// The whole report for the model.
pub struct Report<'a> {
    /// How the report starts, from the app: "Heard 4.0 s of the Mac's sound".
    pub lead: &'a str,
    pub want: Want,
    pub analysis: &'a Analysis,
    pub speech: Speech,
}

fn confidence_word(c: f32) -> &'static str {
    if c >= 0.85 {
        "confident"
    } else if c >= 0.6 {
        "fairly sure"
    } else {
        "unsure"
    }
}

fn hz_text(hz: f32) -> String {
    if hz >= 100.0 { format!("{} Hz", hz.round() as i32) } else { format!("{:.1} Hz", hz) }
}

/// "0.20-1.10 s", one decimal for clips of ten seconds or more.
fn span_text(a: f32, b: f32, long: bool) -> String {
    if long { format!("{a:.1}-{b:.1} s") } else { format!("{a:.2}-{b:.2} s") }
}

fn note_text(hz: f32) -> String {
    let n = note_name(hz);
    format!("{} ({}, {:+} cents)", n.name, hz_text(hz), n.cents)
}

/// The report as compact text, under `MAX_CHARS`.
pub fn describe(report: &Report) -> String {
    let a = report.analysis;
    let long = a.seconds >= 10.0;
    let mut out = String::new();
    if a.silent {
        let _ = write!(
            out,
            "{}: silence. Nothing played (the loudest moment was {:.0} dBFS). If a sound should have played, start it (then can press its Play button just after listening starts) and listen again.",
            report.lead,
            a.peak_db.max(-120.0)
        );
        return cap(out, MAX_CHARS);
    }
    let _ = write!(out, "{}. Loudest {:.0} dBFS.", report.lead, a.peak_db);
    let speech_found = matches!(report.speech, Speech::Words(_) | Speech::NoModel(_) | Speech::Failed(_));
    let tones_wanted = match report.want {
        Want::Music => true,
        Want::Auto => !a.heard.is_empty(),
        Want::Speech | Want::Sound => false,
    };
    let mut unsure = false;
    if tones_wanted {
        if a.heard.is_empty() {
            out.push_str(" No steady tones.");
        } else {
            out.push_str(" Tones:");
            for (i, h) in a.heard.iter().take(MAX_ITEMS).enumerate() {
                unsure |= h.confidence < 0.6;
                let when = span_text(h.start, h.end, long);
                let edge = match (h.start < 0.03, h.end > a.seconds - 0.03) {
                    (true, true) => ", sounding the whole time",
                    (true, false) => ", already sounding at the start",
                    (false, true) => ", still sounding at the end",
                    _ => "",
                };
                let what = match (&h.slide, h.notes.as_slice(), &h.chord) {
                    (Some((from, to)), _, _) => format!("a slide from {} to {}", note_name(*from).name, note_name(*to).name),
                    (None, [hz], _) => note_text(*hz),
                    (None, [low, high], _) => {
                        let gap = note_name(*high).midi - note_name(*low).midi;
                        format!("{} and {} together ({})", note_text(*low), note_text(*high), interval_name(gap))
                    }
                    (None, notes, chord) => {
                        let names: Vec<String> = notes.iter().map(|n| note_name(*n).name).collect();
                        match chord {
                            Some(c) => format!("chord {c} ({})", names.join(" ")),
                            None => format!("notes {} together", names.join(" ")),
                        }
                    }
                };
                let _ = write!(out, " {}) {when} {what}, {}{edge};", i + 1, confidence_word(h.confidence));
            }
            if a.heard.len() > MAX_ITEMS {
                let _ = write!(out, " and {} more;", a.heard.len() - MAX_ITEMS);
            }
            out.pop();
            out.push('.');
            // The steps between one single tone and the next.
            let steps: Vec<String> = a
                .heard
                .windows(2)
                .enumerate()
                .take(MAX_ITEMS - 1)
                .filter(|(_, w)| w[0].notes.len() == 1 && w[1].notes.len() == 1 && w[0].slide.is_none() && w[1].slide.is_none())
                .map(|(i, w)| (i, note_name(w[1].notes[0]).midi - note_name(w[0].notes[0]).midi))
                .map(|(i, s)| format!("{} to {}: {}", i + 1, i + 2, step_words(s)))
                .collect();
            if steps.len() == 1 && a.heard.len() == 2 {
                let _ = write!(out, " From tone 1 to tone 2: {}.", steps[0].split_once(": ").map_or("", |x| x.1));
            } else if !steps.is_empty() {
                let _ = write!(out, " Steps: {}.", steps.join("; "));
            }
            if let Some(beat) = a.beat {
                let _ = write!(out, " Notes start about every {beat:.2} s (about {} beats a minute).", (60.0 / beat).round() as i32);
            }
        }
    }
    match &report.speech {
        Speech::NotLooked => {}
        Speech::None => out.push_str(" No speech."),
        Speech::Words(words) => {
            let mut text = String::from(" Speech:");
            for w in words {
                let _ = write!(text, " {} \"{}\";", span_text(w.start, w.end, long), w.text.trim());
            }
            text.pop();
            text.push('.');
            if text.chars().count() > MAX_WORDS_CHARS {
                text = format!("{}...\" (cut).", text.chars().take(MAX_WORDS_CHARS).collect::<String>().trim_end());
            }
            out.push_str(&text);
        }
        Speech::NoModel(times) => {
            let (from, to) = (times.first().map_or(0.0, |t| t.0), times.last().map_or(a.seconds, |t| t.1));
            let _ = write!(out, " Speech from {from:.1} to {to:.1} s, but no speech model is ready on this Mac to write it down (the person can download one in FlowShip's settings).");
        }
        Speech::Failed(times) => {
            let (from, to) = (times.first().map_or(0.0, |t| t.0), times.last().map_or(a.seconds, |t| t.1));
            let _ = write!(out, " Speech from {from:.1} to {to:.1} s; writing it down did not work this time.");
        }
    }
    let sounds_wanted = match report.want {
        Want::Sound => true,
        Want::Music => a.heard.is_empty(),
        Want::Speech => !speech_found,
        Want::Auto => a.heard.is_empty() && !speech_found,
    };
    if sounds_wanted {
        out.push_str(" Sounds:");
        for (i, s) in a.sounds.iter().take(MAX_ITEMS).enumerate() {
            let _ = write!(out, " {}) {} {}, {:.0} dBFS;", i + 1, span_text(s.start, s.end, long), s.words, s.peak_db);
        }
        if a.sounds.len() > MAX_ITEMS {
            let _ = write!(out, " and {} more;", a.sounds.len() - MAX_ITEMS);
        }
        out.pop();
        out.push('.');
        if a.loudness.len() > 1 {
            let levels: Vec<String> = a.loudness.iter().map(|l| l.map_or("-".to_string(), |db| format!("{db:.0}"))).collect();
            let _ = write!(out, " Loudness every {:.2} s (dBFS, - is silence): {}.", a.slice, levels.join(" "));
        }
    }
    if unsure {
        out.push_str(" Unsure readings may be wrong: listen again if it matters.");
    }
    cap(out, MAX_CHARS)
}

/// At most `max` characters, cut at a word with "..." when longer.
pub fn cap(text: String, max: usize) -> String {
    if text.chars().count() <= max {
        return text;
    }
    let cut: String = text.chars().take(max.saturating_sub(4)).collect();
    let at = cut.rfind(' ').unwrap_or(cut.len());
    format!("{} ...", &cut[..at])
}

/* ------------------------------------------------------------ the samples */

/// Samples from the engine's answer: 16-bit little-endian PCM in standard base64.
pub fn samples_from_base64(text: &str) -> Vec<f32> {
    let mut table = [255u8; 256];
    for (i, c) in b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/".iter().enumerate() {
        table[*c as usize] = i as u8;
    }
    let mut bytes = Vec::with_capacity(text.len() / 4 * 3);
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in text.bytes() {
        let v = table[c as usize];
        if v == 255 {
            continue;
        }
        acc = (acc << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            bytes.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    bytes.as_chunks::<2>().0.iter().map(|b| f32::from(i16::from_le_bytes(*b)) / 32768.0).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const C4: f32 = 261.6256;
    const E4: f32 = 329.6276;
    const G4: f32 = 391.9954;
    const A4: f32 = 440.0;

    /// A tone of `hz` at `amp` for `secs`, with soft 5 ms ends.
    fn tone(hz: f32, secs: f32, amp: f32, harmonics: &[f32]) -> Vec<f32> {
        let n = (secs * RATE as f32) as usize;
        let ramp = (0.005 * RATE as f32) as usize;
        (0..n)
            .map(|i| {
                let t = i as f32 / RATE as f32;
                let mut s = (2.0 * PI * hz * t).sin();
                for (k, h) in harmonics.iter().enumerate() {
                    s += h * (2.0 * PI * hz * (k as f32 + 2.0) * t).sin();
                }
                let env = (i.min(n - 1 - i) as f32 / ramp as f32).min(1.0);
                amp * s * env / (1.0 + harmonics.iter().sum::<f32>())
            })
            .collect()
    }

    fn silence(secs: f32) -> Vec<f32> {
        vec![0.0; (secs * RATE as f32) as usize]
    }

    /// Repeatable white noise in -amp..amp.
    fn add_noise(x: &mut [f32], amp: f32) {
        let mut seed = 0x2545_f491_u32;
        for s in x.iter_mut() {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            *s += (seed as f32 / u32::MAX as f32 * 2.0 - 1.0) * amp;
        }
    }

    fn cents_off(found: f32, truth: f32) -> f32 {
        (1200.0 * (found / truth).log2()).abs()
    }

    #[test]
    fn yin_finds_pure_and_harmonic_tones_within_a_few_cents() {
        for hz in [C4, E4, A4, 55.0, 110.0, 1046.5, 3520.0] {
            let x = tone(hz, 0.2, 0.5, &[]);
            let p = yin(&x[800..], RATE).expect("a pitch");
            let limit = if hz > 2000.0 { 25.0 } else { 5.0 };
            assert!(cents_off(p.hz, hz) < limit, "{hz} Hz read as {} Hz", p.hz);
            assert!(p.clarity > 0.9, "{hz}: clarity {}", p.clarity);
        }
        // Harmonics (a brighter, instrument-like tone) keep the fundamental, not an octave above.
        for hz in [C4, E4, A4] {
            let x = tone(hz, 0.2, 0.5, &[0.8, 0.6, 0.4, 0.3]);
            let p = yin(&x[800..], RATE).expect("a pitch");
            assert!(cents_off(p.hz, hz) < 5.0, "{hz} Hz with harmonics read as {} Hz", p.hz);
        }
    }

    #[test]
    fn yin_holds_up_with_noise_and_finds_nothing_in_silence() {
        for hz in [C4, E4, A4] {
            let mut x = tone(hz, 0.2, 0.5, &[0.5]);
            add_noise(&mut x, 0.1);
            let p = yin(&x[800..], RATE).expect("a pitch through the noise");
            assert!(cents_off(p.hz, hz) < 10.0, "{hz} Hz in noise read as {} Hz", p.hz);
        }
        assert_eq!(yin(&silence(0.1), RATE), None);
        assert_eq!(yin(&[0.1; 100], RATE), None, "too short to read");
    }

    #[test]
    fn notes_are_named_with_octave_and_cents_from_a440() {
        assert_eq!(note_name(440.0), NoteName { name: "A4".into(), midi: 69, cents: 0 });
        assert_eq!(note_name(C4), NoteName { name: "C4".into(), midi: 60, cents: 0 });
        assert_eq!(note_name(262.0).cents, 2);
        assert_eq!(note_name(329.6276 * 2f32.powf(-5.0 / 1200.0)), NoteName { name: "E4".into(), midi: 64, cents: -5 });
        assert_eq!(note_name(466.16).name, "A#4");
        assert_eq!(note_name(27.5).name, "A0");
        assert_eq!(note_name(4186.0).name, "C8");
        // A quarter tone rounds to the nearer note and says so in cents.
        let between = 440.0 * 2f32.powf(0.49 / 12.0);
        assert_eq!((note_name(between).name.as_str(), note_name(between).cents), ("A4", 49));
        assert_eq!(note_name(B3_JUST_BELOW_C4).name, "B3");
    }
    const B3_JUST_BELOW_C4: f32 = 254.0;

    #[test]
    fn intervals_are_named_by_size_and_direction() {
        assert_eq!(interval_name(4), "major third");
        assert_eq!(interval_name(-3), "minor third");
        assert_eq!(interval_name(7), "perfect fifth");
        assert_eq!(interval_name(6), "tritone");
        assert_eq!(interval_name(12), "octave");
        assert_eq!(interval_name(16), "an octave and a major third");
        assert_eq!(interval_name(24), "two octaves");
        assert_eq!(interval_name(31), "31 semitones");
        assert_eq!(step_words(4), "up 4 semitones (major third)");
        assert_eq!(step_words(-1), "down 1 semitone (minor second)");
        assert_eq!(step_words(0), "the same note (unison)");
    }

    #[test]
    fn two_tones_with_a_gap_are_two_notes_at_the_right_times_and_pitches() {
        let mut x = silence(0.2);
        x.extend(tone(C4, 0.9, 0.4, &[0.5, 0.3]));
        x.extend(silence(0.3));
        x.extend(tone(E4, 0.9, 0.4, &[0.5, 0.3]));
        x.extend(silence(0.5));
        for want in [Want::Auto, Want::Music] {
            let a = analyze(&x, RATE, want);
            assert!(!a.silent);
            assert_eq!(a.heard.len(), 2, "{want:?}: {:?}", a.heard);
            let (one, two) = (&a.heard[0], &a.heard[1]);
            assert!((one.start - 0.2).abs() < 0.04 && (one.end - 1.1).abs() < 0.04, "tone 1 at {}-{}", one.start, one.end);
            assert!((two.start - 1.4).abs() < 0.04 && (two.end - 2.3).abs() < 0.04, "tone 2 at {}-{}", two.start, two.end);
            assert!(cents_off(one.notes[0], C4) < 3.0 && cents_off(two.notes[0], E4) < 3.0, "{:?}", a.heard);
            assert!(one.confidence >= 0.85 && two.confidence >= 0.85);
        }
    }

    #[test]
    fn tones_back_to_back_and_a_repeated_note_are_cut_apart() {
        // C4 straight into A4, no gap: cut where the pitch moves.
        let mut x = tone(C4, 0.5, 0.4, &[]);
        x.extend(tone(A4, 0.5, 0.4, &[]));
        let a = analyze(&x, RATE, Want::Music);
        let names: Vec<String> = a.heard.iter().map(|h| note_name(h.notes[0]).name).collect();
        assert_eq!(names, ["C4", "A4"], "{:?}", a.heard);
        // The same note struck twice: cut at the second attack.
        let mut y = tone(E4, 0.4, 0.05, &[]);
        y.extend(tone(E4, 0.4, 0.5, &[]));
        let b = analyze(&y, RATE, Want::Music);
        assert_eq!(b.heard.len(), 2, "{:?}", b.heard);
    }

    #[test]
    fn silence_and_near_silence_are_said_plainly() {
        let a = analyze(&silence(2.0), RATE, Want::Auto);
        assert!(a.silent && a.heard.is_empty() && a.sounds.is_empty());
        let mut hiss = silence(2.0);
        add_noise(&mut hiss, 0.0002);
        assert!(analyze(&hiss, RATE, Want::Auto).silent, "a faint hiss far under -65 dBFS is silence");
        let text = describe(&Report { lead: "Heard 2.0 s of the Mac's sound", want: Want::Auto, analysis: &a, speech: Speech::NotLooked });
        assert!(text.starts_with("Heard 2.0 s of the Mac's sound: silence."), "{text}");
        assert!(text.contains("listen again"));
        assert!(analyze(&[], RATE, Want::Auto).silent, "no samples at all");
    }

    #[test]
    fn tones_in_noise_are_still_read() {
        let mut x = silence(0.2);
        x.extend(tone(A4, 0.8, 0.4, &[0.4]));
        x.extend(silence(0.3));
        add_noise(&mut x, 0.02);
        let a = analyze(&x, RATE, Want::Auto);
        assert_eq!(a.heard.len(), 1, "{:?}", a.heard);
        assert!(cents_off(a.heard[0].notes[0], A4) < 5.0);
    }

    #[test]
    fn notes_together_are_named_as_a_chord() {
        let n = (0.8 * RATE as f32) as usize;
        let mut x: Vec<f32> = vec![0.0; n];
        for hz in [C4, E4, G4] {
            for (s, v) in x.iter_mut().zip(tone(hz, 0.8, 0.25, &[0.4, 0.2])) {
                *s += v;
            }
        }
        let a = analyze(&x, RATE, Want::Music);
        assert_eq!(a.heard.len(), 1, "{:?}", a.heard);
        let h = &a.heard[0];
        let names: Vec<String> = h.notes.iter().map(|n| note_name(*n).name).collect();
        assert_eq!(names, ["C4", "E4", "G4"]);
        assert_eq!(h.chord.as_deref(), Some("C major"));
        let (name, fit) = chord_name(&[(E4, 1.0), (G4, 1.0), (C4 * 2.0, 1.0)]).unwrap();
        assert_eq!(name, "C major, E in the bass");
        assert!(fit > 0.99);
        assert_eq!(chord_name(&[(A4 / 2.0, 1.0), (C4, 1.0), (E4, 1.0)]).unwrap().0, "A minor");
        assert_eq!(chord_name(&[(C4, 1.0), (E4, 1.0)]), None, "two notes are an interval, not a chord");
    }

    #[test]
    fn other_sounds_are_described_by_shape() {
        // A click: 10 ms of noise.
        let mut x = silence(0.3);
        let mut click = vec![0.0; 160];
        add_noise(&mut click, 0.8);
        x.extend(click);
        x.extend(silence(0.5));
        // A sharp hit that fades: noise with a falling envelope.
        let mut hit: Vec<f32> = vec![0.0; 8000];
        add_noise(&mut hit, 0.6);
        for (i, s) in hit.iter_mut().enumerate() {
            *s *= (-(i as f32) / 1200.0).exp();
        }
        x.extend(hit);
        x.extend(silence(0.5));
        let a = analyze(&x, RATE, Want::Sound);
        assert_eq!(a.sounds.len(), 2, "{:?}", a.sounds);
        assert_eq!(a.sounds[0].words, "a click");
        assert!(a.sounds[1].words.contains("starts sharply and fades"), "{:?}", a.sounds[1]);
        assert!(a.loudness.iter().any(Option::is_none) && a.loudness.iter().any(Option::is_some));
        // A steady tone is a tone near its note.
        let mut y = silence(0.2);
        y.extend(tone(A4, 1.0, 0.3, &[]));
        let b = analyze(&y, RATE, Want::Sound);
        assert_eq!(b.sounds.len(), 1);
        assert_eq!(b.sounds[0].words, "a steady tone near A4");
    }

    #[test]
    fn a_steady_beat_gives_a_rough_tempo() {
        let mut x = Vec::new();
        for hz in [C4, E4, G4, C4 * 2.0, G4, E4] {
            x.extend(tone(hz, 0.3, 0.4, &[]));
            x.extend(silence(0.2));
        }
        let a = analyze(&x, RATE, Want::Music);
        assert_eq!(a.heard.len(), 6, "{:?}", a.heard);
        let beat = a.beat.expect("a beat");
        assert!((beat - 0.5).abs() < 0.03, "{beat}");
    }

    #[test]
    fn the_report_reads_like_the_example_and_names_the_step() {
        let mut x = silence(0.2);
        x.extend(tone(C4 * 2f32.powf(2.0 / 1200.0), 0.9, 0.4, &[0.5]));
        x.extend(silence(0.3));
        x.extend(tone(E4 * 2f32.powf(-5.0 / 1200.0), 0.9, 0.4, &[0.5]));
        x.extend(silence(0.8));
        let a = analyze(&x, RATE, Want::Auto);
        let text = describe(&Report { lead: "Heard 3.1 s of the Mac's sound", want: Want::Auto, analysis: &a, speech: Speech::NotLooked });
        assert!(text.starts_with("Heard 3.1 s of the Mac's sound. Loudest"), "{text}");
        assert!(text.contains("1) 0.20-1.10 s C4 (262 Hz, +2 cents), confident;"), "{text}");
        assert!(text.contains("2) 1.40-2.30 s E4 (329 Hz, -5 cents), confident."), "{text}");
        assert!(text.contains("From tone 1 to tone 2: up 4 semitones (major third)."), "{text}");
        assert!(!text.contains("Sounds:"), "tones found: no sound list: {text}");
        assert!(!text.contains(char::from_u32(0x2014).unwrap()), "no em dashes");
    }

    #[test]
    fn the_report_carries_speech_and_says_when_it_cannot_write_it() {
        let mut x = silence(0.2);
        let mut hum = tone(150.0, 1.0, 0.3, &[0.5]);
        add_noise(&mut hum, 0.05);
        x.extend(hum);
        let a = analyze(&x, RATE, Want::Speech);
        let words = Speech::Words(vec![Words { start: 0.2, end: 1.2, text: "Listen to the reference note.".into() }]);
        let text = describe(&Report { lead: "Heard 1.2 s of the Mac's sound", want: Want::Speech, analysis: &a, speech: words });
        assert!(text.contains("Speech: 0.20-1.20 s \"Listen to the reference note.\""), "{text}");
        assert!(!text.contains("Tones:"), "speech asked: no tone list: {text}");
        let none = describe(&Report { lead: "Heard 1.2 s of the Mac's sound", want: Want::Speech, analysis: &a, speech: Speech::NoModel(vec![(0.2, 1.2)]) });
        assert!(none.contains("no speech model is ready on this Mac"), "{none}");
    }

    #[test]
    fn the_report_stays_under_its_cap_however_much_it_heard() {
        // Thirty seconds of short notes, and a long transcript.
        let mut x = Vec::new();
        let scale = [C4, 293.66, E4, 349.23, G4, A4, 493.88];
        for i in 0..60 {
            x.extend(tone(scale[i % 7], 0.3, 0.4, &[0.3]));
            x.extend(silence(0.2));
        }
        let a = analyze(&x, RATE, Want::Music);
        assert!(a.heard.len() > MAX_ITEMS, "{}", a.heard.len());
        let words = Speech::Words((0..40).map(|i| Words { start: i as f32 * 0.7, end: i as f32 * 0.7 + 0.6, text: "a fairly long sentence spoken in the video".into() }).collect());
        let text = describe(&Report { lead: "Heard 30.0 s of the Mac's sound", want: Want::Music, analysis: &a, speech: words });
        assert!(text.chars().count() <= MAX_CHARS, "{} characters", text.chars().count());
        assert!(text.contains("more;") || text.contains("more."), "says how many more: {text}");
        assert!(text.len() / 4 < 420, "about 400 tokens at most");
        assert_eq!(cap("one two three".into(), 9), "one ...");
        assert_eq!(cap("short".into(), 9), "short");
    }

    #[test]
    fn the_engines_samples_decode_from_base64_pcm16() {
        // 0, 16384 (0.5), -32768 (-1.0), little-endian.
        let bytes: [u8; 6] = [0x00, 0x00, 0x00, 0x40, 0x00, 0x80];
        let coded = "AAAAQACA";
        assert_eq!(coded.len(), bytes.len() / 3 * 4);
        assert_eq!(samples_from_base64(coded), vec![0.0, 0.5, -1.0]);
        assert!(samples_from_base64("").is_empty());
    }

    #[test]
    fn want_reads_what_the_model_asked() {
        assert_eq!(Want::parse(Some("music")), Want::Music);
        assert_eq!(Want::parse(Some(" Speech ")), Want::Speech);
        assert_eq!(Want::parse(Some("sound")), Want::Sound);
        assert_eq!(Want::parse(Some("auto")), Want::Auto);
        assert_eq!(Want::parse(None), Want::Auto);
        assert_eq!(Want::parse(Some("whatever")), Want::Auto);
    }
}
