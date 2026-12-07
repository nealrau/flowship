//! Shapes a reply's audio as it is made: pitch, how far the melody and the
//! loudness move (expressiveness), and volume (docs/voices.md).
//!
//! Phonon 31M has no pitch or style input, so these act on the audio it makes:
//!
//! - Pitch: the audio is read a little faster or slower (a windowed-sinc
//!   resampler), which moves the pitch and changes the length by the same
//!   factor. FlowShip plays it at the matching rate, so the pace stays as set.
//! - Range: the voice's own melody is measured as it comes (its pitch every
//!   10 ms) and pushed away from, or pulled toward, the voice's middle pitch
//!   by reading faster where the voice rises and slower where it falls. Below
//!   1 the voice gets flatter, above 1 livelier. The syllables it lifts get
//!   slightly shorter, the ones it lowers slightly longer.
//! - Dynamics: the same for loudness. Voiced sound louder or quieter than the
//!   voice's usual level is moved further from it (above 1) or closer (below 1).
//! - Gain: plain volume, last. A soft limit keeps shaped audio inside full scale.
//!
//! Nothing here waits for the whole reply. The melody needs 24 ms of audio
//! ahead of the point it shapes, less than the 80 ms the model makes at a
//! time, so the first piece of a reply still goes out with the model's first
//! piece. With every control neutral the audio passes through untouched.

use serde_json::Value;
use std::f64::consts::PI;

/// Each side of the resampler's kernel, in input samples.
const HALF_TAPS: isize = 12;
/// The pitch is measured this often, over a window this long.
const HOP_SECONDS: f64 = 0.010;
const WINDOW_SECONDS: f64 = 0.048;
/// The pitch is measured on audio brought down to about this rate.
const ANALYSIS_RATE: f64 = 8_000.0;
/// Voices sit well inside this range.
const MIN_HZ: f64 = 70.0;
const MAX_HZ: f64 = 420.0;
/// How alike two neighbouring periods must be for sound to count as voiced.
const VOICED: f64 = 0.6;
/// Quieter than this (about -50 dB of full scale) is a pause.
const SILENCE: f64 = 0.003;
/// How far the melody may be moved at any moment, in semitones.
const MAX_SHIFT: f32 = 3.5;
/// How far a measured pitch may sit from the middle and still count (a wrong octave does not).
const MAX_DEVIATION: f32 = 11.0;
/// How far the loudness may be moved at any moment, in decibels.
const MAX_LEVEL: f32 = 5.0;
/// The controls glide to each new value over about this long.
const GLIDE_SECONDS: f64 = 0.025;
/// A middle pitch given by the caller counts like this many measurements.
const PRIOR_FRAMES: f64 = 200.0;
/// The middle pitch and the usual level follow at most this many recent measurements.
const MEMORY_FRAMES: f64 = 400.0;
/// Shaped audio above this is eased toward full scale instead of clipping.
const KNEE: f32 = 0.8;

/// How a reply should sound beyond the voice itself. Neutral by default.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    /// Semitones up or down.
    pub pitch: f32,
    /// How far the melody moves: 1 as made, less flatter, more livelier.
    pub range: f32,
    /// How far the loudness moves: 1 as made.
    pub dynamics: f32,
    /// Volume: 1 as made.
    pub gain: f32,
    /// The voice's middle pitch in Hz, when the caller knows it.
    pub center: Option<f32>,
}

impl Default for Shape {
    fn default() -> Self {
        Shape { pitch: 0.0, range: 1.0, dynamics: 1.0, gain: 1.0, center: None }
    }
}

impl Shape {
    /// Reads `pitch`, `range`, `dynamics`, `gain` and `center` from a request's
    /// params. Anything missing or not a number stays neutral; values are kept in range.
    pub fn from_params(params: &Value) -> Shape {
        let number = |key: &str| params.get(key).and_then(Value::as_f64).filter(|v| v.is_finite()).map(|v| v as f32);
        Shape {
            pitch: number("pitch").unwrap_or(0.0).clamp(-6.0, 6.0),
            range: number("range").unwrap_or(1.0).clamp(0.0, 2.5),
            dynamics: number("dynamics").unwrap_or(1.0).clamp(0.5, 2.0),
            gain: number("gain").unwrap_or(1.0).clamp(0.0, 2.0),
            center: number("center").filter(|hz| (MIN_HZ..=MAX_HZ).contains(&f64::from(*hz))),
        }
    }

    /// True when the melody and loudness are left as made, so no pitch is measured.
    fn keeps_contour(&self) -> bool {
        (self.range - 1.0).abs() < 1e-3 && (self.dynamics - 1.0).abs() < 1e-3
    }

    /// True when only the volume changes, if anything.
    fn only_gain(&self) -> bool {
        self.pitch.abs() < 1e-3 && self.keeps_contour()
    }
}

/// What one measurement asks of the audio around it.
#[derive(Clone, Copy, Default)]
struct Control {
    /// Semitones to move the melody by here.
    shift: f32,
    /// Decibels to move the loudness by here.
    level: f32,
}

/// Shapes one reply. Feed it the model's pieces in order, then `finish`.
pub struct Shaper {
    shape: Shape,
    sample_rate: f64,
    /// Samples between pitch measurements, and in one measurement's window.
    hop: usize,
    window: usize,
    /// How many input samples make one analysis sample.
    decimate: usize,
    /// Audio not yet finished with; `input[0]` is sample `base` of the reply.
    input: Vec<f32>,
    base: usize,
    /// Every sample received so far.
    total: usize,
    /// One per measurement; measurement `i` is centred on sample `i * hop`.
    controls: Vec<Control>,
    /// The voice's middle pitch (log2 Hz) and usual level (dB), with how many measurements each rests on.
    center: f64,
    center_frames: f64,
    usual_level: f64,
    level_frames: f64,
    /// Where the next output sample is read from, and the controls as they glide.
    position: f64,
    shift: f32,
    level: f32,
    glide: f32,
    scratch: Vec<f64>,
}

impl Shaper {
    pub fn new(shape: Shape, sample_rate: u32) -> Shaper {
        let rate = f64::from(sample_rate.max(8_000));
        let decimate = (rate / ANALYSIS_RATE).round().max(1.0) as usize;
        let hop = (rate * HOP_SECONDS).round() as usize;
        let window = ((rate * WINDOW_SECONDS).round() as usize / (2 * decimate)) * 2 * decimate;
        Shaper {
            shape,
            sample_rate: rate,
            hop,
            window,
            decimate,
            input: Vec::new(),
            base: 0,
            total: 0,
            controls: Vec::new(),
            center: shape.center.map_or(0.0, |hz| f64::from(hz).log2()),
            center_frames: if shape.center.is_some() { PRIOR_FRAMES } else { 0.0 },
            usual_level: 0.0,
            level_frames: 0.0,
            position: 0.0,
            shift: 0.0,
            level: 0.0,
            glide: (1.0 - (-1.0 / (GLIDE_SECONDS * rate)).exp()) as f32,
            scratch: Vec::new(),
        }
    }

    /// Takes the next piece of the reply and returns what is ready to play.
    pub fn push(&mut self, pcm: &[f32]) -> Vec<f32> {
        if self.shape.only_gain() {
            return self.volume_only(pcm);
        }
        self.input.extend_from_slice(pcm);
        self.total += pcm.len();
        self.render(false)
    }

    /// The rest of the reply, once the model has made its last piece.
    pub fn finish(&mut self) -> Vec<f32> {
        if self.shape.only_gain() {
            return Vec::new();
        }
        self.render(true)
    }

    fn volume_only(&self, pcm: &[f32]) -> Vec<f32> {
        if (self.shape.gain - 1.0).abs() < 1e-6 {
            return pcm.to_vec();
        }
        pcm.iter().map(|s| s * self.shape.gain).collect()
    }

    fn sample(&self, index: isize) -> f32 {
        match usize::try_from(index) {
            Ok(i) if i >= self.base => self.input.get(i - self.base).copied().unwrap_or(0.0),
            _ => 0.0,
        }
    }

    fn render(&mut self, last: bool) -> Vec<f32> {
        let follow = !self.shape.keeps_contour();
        if follow {
            self.measure(last);
        }
        // Read up to where the melody is known and the kernel has its samples.
        let known = if last || !follow { self.total as f64 } else { (self.controls.len() as f64 - 0.5) * self.hop as f64 };
        let end = if last { self.total as f64 } else { known.min(self.total as f64 - (HALF_TAPS + 1) as f64) };
        let mut out = Vec::with_capacity(((end - self.position).max(0.0) * 1.2) as usize + 8);
        while self.position < end {
            let target = if follow { self.controls.get((self.position / self.hop as f64).round() as usize).copied().unwrap_or_default() } else { Control::default() };
            self.shift += self.glide * (target.shift - self.shift);
            self.level += self.glide * (target.level - self.level);
            let ratio = 2f64.powf(f64::from(self.shape.pitch + self.shift) / 12.0);
            let value = self.read(self.position, (1.0 / ratio).min(1.0));
            out.push(soft_limit(value * self.shape.gain * 10f32.powf(self.level / 20.0)));
            self.position += ratio;
        }
        self.forget_played();
        out
    }

    /// The reply at a point between samples: a windowed sinc, narrowed to
    /// `cutoff` (of the full band) when reading faster than the audio was made.
    fn read(&self, position: f64, cutoff: f64) -> f32 {
        let whole = position.floor();
        let first = whole - (HALF_TAPS - 1) as f64;
        // Distance from the read point to the first tap, then one sample less each tap.
        let start = position - first;
        let (step_sin, step_cos) = (-PI * cutoff).sin_cos();
        let (mut sin, mut cos) = (PI * cutoff * start).sin_cos();
        let (window_step_sin, window_step_cos) = (-PI / HALF_TAPS as f64).sin_cos();
        let (mut window_sin, mut window_cos) = (PI * start / HALF_TAPS as f64).sin_cos();
        let (mut sum, mut weight) = (0.0f64, 0.0f64);
        for tap in 0..(2 * HALF_TAPS) {
            let distance = start - tap as f64;
            let sinc = if distance.abs() < 1e-9 { cutoff } else { sin / (PI * distance) };
            let h = sinc * (0.5 + 0.5 * window_cos);
            sum += h * f64::from(self.sample(first as isize + tap));
            weight += h;
            (sin, cos) = (sin * step_cos + cos * step_sin, cos * step_cos - sin * step_sin);
            (window_sin, window_cos) = (window_sin * window_step_cos + window_cos * window_step_sin, window_cos * window_step_cos - window_sin * window_step_sin);
        }
        if weight.abs() < 1e-9 { 0.0 } else { (sum / weight) as f32 }
    }

    /// Measures every moment whose window is complete (all that is left, on the last call).
    fn measure(&mut self, last: bool) {
        loop {
            let center = self.controls.len() * self.hop;
            let complete = center + self.window / 2 <= self.total;
            if !(complete || (last && center < self.total + self.hop)) {
                break;
            }
            let control = self.measure_at(center);
            self.controls.push(control);
        }
    }

    fn measure_at(&mut self, center: usize) -> Control {
        let previous = self.controls.last().copied().unwrap_or_default();
        // Between voiced sounds the last change fades instead of jumping back.
        let fading = Control { shift: previous.shift * 0.9, level: previous.level * 0.9 };
        let Some((hz, level)) = self.pitch_at(center) else { return fading };

        let pitch = hz.log2();
        if self.center_frames < 1.0 {
            self.center = pitch;
        }
        let semitones = (12.0 * (pitch - self.center)) as f32;
        if semitones.abs() > MAX_DEVIATION {
            return fading;
        }
        self.center_frames = (self.center_frames + 1.0).min(MEMORY_FRAMES);
        self.center += (pitch - self.center) / self.center_frames;
        self.level_frames = (self.level_frames + 1.0).min(MEMORY_FRAMES);
        self.usual_level += (level - self.usual_level) / self.level_frames;
        Control { shift: ((self.shape.range - 1.0) * semitones).clamp(-MAX_SHIFT, MAX_SHIFT), level: ((self.shape.dynamics - 1.0) * (level - self.usual_level) as f32).clamp(-MAX_LEVEL, MAX_LEVEL) }
    }

    /// The pitch (Hz) and level (dB) around sample `center`, or None for a pause or unvoiced sound.
    fn pitch_at(&mut self, center: usize) -> Option<(f64, f64)> {
        let rate = self.sample_rate / self.decimate as f64;
        let n = self.window / self.decimate;
        let start = center as isize - (self.window / 2) as isize;
        let mut frame = std::mem::take(&mut self.scratch);
        frame.clear();
        for i in 0..n {
            let at = start + (i * self.decimate) as isize;
            frame.push((0..self.decimate as isize).map(|k| f64::from(self.sample(at + k))).sum::<f64>() / self.decimate as f64);
        }
        let mean = frame.iter().sum::<f64>() / n as f64;
        frame.iter_mut().for_each(|s| *s -= mean);
        let found = pitch_of(&frame, rate);
        self.scratch = frame;
        found
    }

    /// Drops audio that is behind both the read point and the next measurement.
    fn forget_played(&mut self) {
        let needed = (self.position as usize).saturating_sub(HALF_TAPS as usize + 1).min((self.controls.len() * self.hop).saturating_sub(self.window / 2 + 1));
        let spare = needed.saturating_sub(self.base);
        if spare > self.sample_rate as usize {
            self.input.drain(..spare);
            self.base += spare;
        }
    }
}

/// The pitch and level of one frame: how well the frame matches itself one
/// period later, for every period a voice can have. The shortest period among
/// the best matches wins, so a voice is not heard an octave too low.
fn pitch_of(frame: &[f64], rate: f64) -> Option<(f64, f64)> {
    let shortest = (rate / MAX_HZ).floor() as usize;
    let longest = ((rate / MIN_HZ).ceil() as usize).min(frame.len() / 2);
    let span = frame.len() - longest;
    let head: f64 = frame[..span].iter().map(|s| s * s).sum();
    let rms = (head / span as f64).sqrt();
    if rms < SILENCE || shortest < 2 || longest <= shortest + 2 {
        return None;
    }
    // One lag either side, so a peak at the edge of the range can be told from a slope.
    let lags: Vec<f64> = ((shortest - 1)..=(longest + 1).min(frame.len() - span))
        .map(|lag| {
            let (mut cross, mut tail) = (0.0, 0.0);
            for i in 0..span {
                cross += frame[i] * frame[i + lag];
                tail += frame[i + lag] * frame[i + lag];
            }
            if tail <= 0.0 { 0.0 } else { cross / (head * tail).sqrt() }
        })
        .collect();
    let peaks: Vec<usize> = (1..lags.len() - 1).filter(|&i| lags[i] >= lags[i - 1] && lags[i] > lags[i + 1]).collect();
    let best = peaks.iter().map(|&i| lags[i]).fold(0.0, f64::max);
    if best < VOICED {
        return None;
    }
    let i = *peaks.iter().find(|&&i| lags[i] >= 0.9 * best)?;
    // A parabola through the peak and its neighbours places it between lags.
    let (a, b, c) = (lags[i - 1], lags[i], lags[i + 1]);
    let bend = a - 2.0 * b + c;
    let offset = if bend.abs() < 1e-12 { 0.0 } else { (0.5 * (a - c) / bend).clamp(-0.5, 0.5) };
    let period = (shortest - 1 + i) as f64 + offset;
    Some((rate / period, 20.0 * rms.log10()))
}

/// Leaves ordinary audio alone and eases anything above the knee toward full scale.
fn soft_limit(sample: f32) -> f32 {
    let size = sample.abs();
    if size <= KNEE {
        return sample;
    }
    let room = 1.0 - KNEE;
    (KNEE + room * ((size - KNEE) / room).tanh()).copysign(sample)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const RATE: u32 = 24_000;

    /// A voice-like tone (a fundamental and four overtones) whose pitch follows `hz`.
    fn voice(seconds: f64, hz: impl Fn(f64) -> f64, level: impl Fn(f64) -> f64) -> Vec<f32> {
        let mut phase = 0.0f64;
        (0..(seconds * f64::from(RATE)) as usize)
            .map(|i| {
                let t = i as f64 / f64::from(RATE);
                phase += 2.0 * PI * hz(t) / f64::from(RATE);
                let wave: f64 = (1..=5).map(|k| (phase * f64::from(k)).sin() / f64::from(k)).sum();
                (0.2 * level(t) * wave) as f32
            })
            .collect()
    }

    fn shaped(shape: Shape, audio: &[f32], piece: usize) -> Vec<f32> {
        let mut shaper = Shaper::new(shape, RATE);
        let mut out = Vec::new();
        for chunk in audio.chunks(piece) {
            out.extend(shaper.push(chunk));
        }
        out.extend(shaper.finish());
        out
    }

    /// The pitch of `audio` every 10 ms, in Hz, where it is voiced.
    fn melody(audio: &[f32]) -> Vec<f64> {
        let mut probe = Shaper::new(Shape { range: 1.5, ..Shape::default() }, RATE);
        probe.input = audio.to_vec();
        probe.total = audio.len();
        (3..audio.len() / probe.hop - 3).filter_map(|i| probe.pitch_at(i * probe.hop).map(|(hz, _)| hz)).collect()
    }

    fn spread(values: &[f64]) -> f64 {
        let logs: Vec<f64> = values.iter().map(|v| 12.0 * v.log2()).collect();
        let mean = logs.iter().sum::<f64>() / logs.len() as f64;
        (logs.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / logs.len() as f64).sqrt()
    }

    fn median(values: &[f64]) -> f64 {
        let mut sorted = values.to_vec();
        sorted.sort_by(f64::total_cmp);
        sorted[sorted.len() / 2]
    }

    fn rms(audio: &[f32]) -> f64 {
        (audio.iter().map(|s| f64::from(*s).powi(2)).sum::<f64>() / audio.len() as f64).sqrt()
    }

    #[test]
    fn params_stay_in_range_and_default_to_neutral() {
        assert_eq!(Shape::from_params(&json!({ "text": "hi", "voice": "hadley" })), Shape::default());
        assert_eq!(Shape::from_params(&Value::Null), Shape::default());
        let shape = Shape::from_params(&json!({ "pitch": 40, "range": -3, "dynamics": "loud", "gain": 9, "center": 180 }));
        assert_eq!(shape, Shape { pitch: 6.0, range: 0.0, dynamics: 1.0, gain: 2.0, center: Some(180.0) });
        // A middle pitch no voice has is ignored.
        assert_eq!(Shape::from_params(&json!({ "center": 4000 })).center, None);
    }

    #[test]
    fn neutral_audio_passes_through_untouched() {
        let audio = voice(0.5, |_| 180.0, |_| 1.0);
        assert_eq!(shaped(Shape::default(), &audio, 1920), audio);
        let quiet = shaped(Shape { gain: 0.5, ..Shape::default() }, &audio, 1920);
        assert_eq!(quiet.len(), audio.len());
        assert!((rms(&quiet) / rms(&audio) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn the_pitch_of_a_voice_is_measured() {
        for hz in [90.0, 126.0, 180.0, 240.0, 330.0] {
            let found = median(&melody(&voice(0.5, |_| hz, |_| 1.0)));
            assert!((found / hz - 1.0).abs() < 0.01, "{hz} Hz was measured as {found:.1} Hz");
        }
        // Noise and silence have no pitch.
        let mut seed = 7u32;
        let noise: Vec<f32> = (0..12_000)
            .map(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (seed >> 8) as f32 / 8_388_608.0 - 1.0
            })
            .map(|s| s * 0.2)
            .collect();
        assert!(melody(&noise).len() < 3);
        assert!(melody(&vec![0.0; 12_000]).is_empty());
    }

    #[test]
    fn pitch_moves_the_voice_and_its_length_by_the_same_factor() {
        let audio = voice(1.0, |_| 180.0, |_| 1.0);
        for (semitones, factor) in [(3.0f32, 1.189_207), (-3.0, 0.840_896)] {
            let out = shaped(Shape { pitch: semitones, ..Shape::default() }, &audio, 1920);
            let found = median(&melody(&out));
            assert!((found / (180.0 * factor) - 1.0).abs() < 0.01, "{semitones} semitones gave {found:.1} Hz");
            let length = out.len() as f64 / audio.len() as f64;
            assert!((length * factor - 1.0).abs() < 0.005, "{semitones} semitones gave {length:.3} of the length");
            assert!((rms(&out) / rms(&audio) - 1.0).abs() < 0.05);
        }
    }

    #[test]
    fn range_widens_or_flattens_the_melody() {
        // A melody that swings three semitones either side of 180 Hz, twice a second.
        let swing = |t: f64| 180.0 * 2f64.powf(3.0 * (2.0 * PI * 2.0 * t).sin() / 12.0);
        let audio = voice(2.0, swing, |_| 1.0);
        let made = spread(&melody(&audio));
        let lively = spread(&melody(&shaped(Shape { range: 1.8, center: Some(180.0), ..Shape::default() }, &audio, 1920)));
        let flat = spread(&melody(&shaped(Shape { range: 0.35, center: Some(180.0), ..Shape::default() }, &audio, 1920)));
        assert!((made - 2.12).abs() < 0.15, "the test melody spreads {made:.2} semitones");
        assert!(lively > made * 1.5, "lively {lively:.2} against {made:.2}");
        assert!(flat < made * 0.55, "flat {flat:.2} against {made:.2}");
        // The middle stays where it was, and so does the length, within a few percent.
        let out = shaped(Shape { range: 1.8, center: Some(180.0), ..Shape::default() }, &audio, 1920);
        assert!((median(&melody(&out)) / 180.0 - 1.0).abs() < 0.06);
        assert!((out.len() as f64 / audio.len() as f64 - 1.0).abs() < 0.05);
    }

    #[test]
    fn dynamics_move_loud_and_quiet_further_apart() {
        // Half a second at full level, half a second 6 dB down, and again.
        let level = |t: f64| if ((t * 2.0) as usize).is_multiple_of(2) { 1.0 } else { 0.5 };
        let audio = voice(2.0, |_| 180.0, level);
        let contrast = |audio: &[f32]| {
            let n = audio.len() / 4;
            20.0 * (rms(&audio[n / 4..n * 3 / 4]) / rms(&audio[n + n / 4..n + n * 3 / 4])).log10()
        };
        let made = contrast(&audio);
        let lively = contrast(&shaped(Shape { dynamics: 1.4, ..Shape::default() }, &audio, 1920));
        let flat = contrast(&shaped(Shape { dynamics: 0.7, ..Shape::default() }, &audio, 1920));
        assert!((made - 6.0).abs() < 0.2);
        assert!(lively > made + 1.5, "lively {lively:.1} dB against {made:.1} dB");
        assert!(flat < made - 1.0, "flat {flat:.1} dB against {made:.1} dB");
    }

    #[test]
    fn the_result_does_not_depend_on_how_the_audio_arrives() {
        let swing = |t: f64| 150.0 * 2f64.powf(4.0 * (2.0 * PI * 1.5 * t).sin() / 12.0);
        let audio = voice(1.5, swing, |t| 0.6 + 0.4 * (2.0 * PI * 3.0 * t).sin().abs());
        let shape = Shape { pitch: -2.0, range: 1.6, dynamics: 1.3, gain: 0.8, center: Some(150.0) };
        let whole = shaped(shape, &audio, audio.len());
        assert_eq!(shaped(shape, &audio, 1920), whole);
        assert_eq!(shaped(shape, &audio, 777), whole);
    }

    #[test]
    fn the_first_piece_goes_out_with_the_first_piece_made() {
        let audio = voice(0.5, |_| 180.0, |_| 1.0);
        let mut shaper = Shaper::new(Shape { pitch: 2.0, range: 1.8, dynamics: 1.4, gain: 1.0, center: Some(180.0) }, RATE);
        let first = shaper.push(&audio[..1920]);
        // 80 ms in, at least 40 ms out: only the 24 ms the melody looks ahead (and one measurement) is held back.
        assert!(first.len() >= 960, "{} samples came out of the first 1920", first.len());
    }

    #[test]
    fn shaped_audio_never_leaves_full_scale() {
        let audio: Vec<f32> = voice(1.0, |_| 180.0, |_| 1.0).iter().map(|s| s * 6.0).collect();
        let out = shaped(Shape { pitch: 1.0, dynamics: 1.4, ..Shape::default() }, &audio, 1920);
        assert!(out.iter().all(|s| s.abs() <= 1.0));
        assert_eq!(soft_limit(0.5), 0.5);
        assert_eq!(soft_limit(-0.8), -0.8);
        assert!(soft_limit(3.0) <= 1.0 && soft_limit(3.0) > 0.99);
    }
}
