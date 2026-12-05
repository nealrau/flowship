//! Pure audio processing for Windows playback (idea 9): 16-bit PCM decoding,
//! a streaming linear resampler, and a streaming WSOLA time stretch. Standard
//! library only, so check 9.1 also runs these tests on the build Mac.

/// 16-bit little-endian PCM as samples.
pub(crate) fn pcm16(bytes: &[u8]) -> Vec<f32> {
    bytes.as_chunks::<2>().0.iter().map(|b| f32::from(i16::from_le_bytes(*b)) / 32768.0).collect()
}

/// Streaming linear resampler that keeps its phase across chunks.
pub(crate) struct Linear {
    step: f64,
    position: f64,
    previous: Option<f32>,
}

impl Linear {
    pub(crate) fn new(from: u32, to: u32) -> Linear {
        Linear { step: f64::from(from.max(1)) / f64::from(to.max(1)), position: 0.0, previous: None }
    }

    pub(crate) fn process(&mut self, input: &[f32]) -> Vec<f32> {
        if (self.step - 1.0).abs() < 1e-9 {
            return input.to_vec();
        }
        let mut buffer = Vec::with_capacity(input.len() + 1);
        buffer.extend(self.previous);
        buffer.extend_from_slice(input);
        let mut out = Vec::with_capacity((input.len() as f64 / self.step) as usize + 2);
        while self.position + 1.0 < buffer.len() as f64 {
            let i = self.position.floor() as usize;
            let frac = (self.position - i as f64) as f32;
            out.push(buffer[i] * (1.0 - frac) + buffer[i + 1] * frac);
            self.position += self.step;
        }
        if let Some(last) = buffer.last() {
            self.position -= (buffer.len() - 1) as f64;
            self.previous = Some(*last);
        }
        out
    }
}

/// Streaming WSOLA time stretch: plays `speed` times faster at the same pitch.
pub(crate) struct Stretch {
    speed: f64,
    frame: usize,
    hop: usize,
    tolerance: usize,
    window: Vec<f32>,
    input: Vec<f32>,
    /// Nominal start of the next analysis frame, in `input` coordinates.
    next: f64,
    /// Where the previous chosen frame naturally continues.
    natural: Option<usize>,
    overlap: Vec<f32>,
}

impl Stretch {
    pub(crate) fn new(rate: u32, speed: f64) -> Stretch {
        let frame = ((f64::from(rate) * 0.03) as usize).max(64) & !1;
        let hop = frame / 2;
        let window = (0..frame).map(|i| (0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / frame as f64).cos()) as f32).collect();
        Stretch { speed, frame, hop, tolerance: frame / 4, window, input: Vec::new(), next: 0.0, natural: None, overlap: vec![0.0; hop] }
    }

    fn bypass(&self) -> bool {
        (self.speed - 1.0).abs() < 0.01
    }

    pub(crate) fn process(&mut self, input: &[f32]) -> Vec<f32> {
        if self.bypass() {
            return input.to_vec();
        }
        self.input.extend_from_slice(input);
        let mut out = Vec::new();
        loop {
            let nominal = self.next.round() as usize;
            let (low, high) = match self.natural {
                Some(_) => (nominal.saturating_sub(self.tolerance), nominal + self.tolerance),
                None => (nominal, nominal),
            };
            if high + self.frame > self.input.len() || self.natural.is_some_and(|n| n + self.hop > self.input.len()) {
                break;
            }
            let start = match self.natural {
                Some(natural) => {
                    let reference = &self.input[natural..natural + self.hop];
                    let mut best = (f32::MIN, low);
                    for s in low..=high {
                        let score: f32 = self.input[s..s + self.hop].iter().zip(reference).map(|(a, b)| a * b).sum();
                        if score > best.0 {
                            best = (score, s);
                        }
                    }
                    best.1
                }
                None => nominal,
            };
            let frame = &self.input[start..start + self.frame];
            for i in 0..self.hop {
                out.push(self.overlap[i] + frame[i] * self.window[i]);
            }
            for i in 0..self.hop {
                self.overlap[i] = frame[self.hop + i] * self.window[self.hop + i];
            }
            self.natural = Some(start + self.hop);
            self.next += self.hop as f64 * self.speed;
        }
        // Drop input no later frame can reach.
        let keep_from = (self.next.floor() as usize).saturating_sub(self.tolerance).min(self.natural.unwrap_or(0));
        if keep_from > 0 && keep_from <= self.input.len() {
            self.input.drain(..keep_from);
            self.next -= keep_from as f64;
            self.natural = self.natural.map(|n| n - keep_from);
        }
        out
    }

    /// The rest of the audio after the last chunk.
    pub(crate) fn finish(&mut self) -> Vec<f32> {
        if self.bypass() {
            return Vec::new();
        }
        let mut out = self.process(&vec![0.0; self.frame + self.tolerance * 2]);
        out.extend(std::mem::take(&mut self.overlap));
        self.overlap = vec![0.0; self.hop];
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(rate: u32, hz: f64, seconds: f64) -> Vec<f32> {
        (0..(f64::from(rate) * seconds) as usize).map(|i| (2.0 * std::f64::consts::PI * hz * i as f64 / f64::from(rate)).sin() as f32 * 0.5).collect()
    }

    #[test]
    fn resampling_keeps_length_ratio_across_chunks() {
        let input = tone(24_000, 440.0, 1.0);
        let mut r = Linear::new(24_000, 48_000);
        let out: Vec<f32> = input.chunks(1000).flat_map(|c| r.process(c)).collect();
        assert!((out.len() as i64 - 48_000).abs() < 4, "{}", out.len());
        let mut same = Linear::new(48_000, 48_000);
        assert_eq!(same.process(&[0.1, 0.2]), vec![0.1, 0.2]);
    }

    #[test]
    fn stretch_shortens_by_the_pace_and_keeps_level() {
        let input = tone(24_000, 220.0, 2.0);
        let mut s = Stretch::new(24_000, 1.25);
        let mut out: Vec<f32> = input.chunks(2400).flat_map(|c| s.process(c)).collect();
        out.extend(s.finish());
        let expected = input.len() as f64 / 1.25;
        assert!((out.len() as f64 - expected).abs() < expected * 0.05, "{} vs {expected}", out.len());
        // The middle keeps the tone's level (no gaps, no doubling).
        let middle = &out[out.len() / 4..out.len() / 2];
        let rms = (middle.iter().map(|v| v * v).sum::<f32>() / middle.len() as f32).sqrt();
        assert!((rms - 0.3535).abs() < 0.05, "rms {rms}");
    }

    #[test]
    fn pace_one_passes_through() {
        let mut s = Stretch::new(24_000, 1.0);
        assert_eq!(s.process(&[0.5, -0.5]), vec![0.5, -0.5]);
        assert!(s.finish().is_empty());
    }

    #[test]
    fn pcm_decoding() {
        assert_eq!(pcm16(&[0x00, 0x80, 0xff, 0x7f, 0x00]), vec![-1.0, 32767.0 / 32768.0]);
    }
}
