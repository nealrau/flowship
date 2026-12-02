//! Small audio helpers shared by the open-model speech path: WAV reading and
//! writing (16 kHz mono 16-bit PCM, the engine's format), a level meter that
//! matches the Swift engine's, and a simple resampler for captured audio.

use std::io::{Read, Write};
use std::path::Path;

pub const SAMPLE_RATE: u32 = 16_000;

/// The microphone level for the bubble: RMS in dBFS mapped from -60..0 to 0..1,
/// smoothed (fast rise, slow fall), one value per ~33 ms window. Same formula as
/// the engine's `LevelMeter`.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
#[derive(Clone, Debug)]
pub struct LevelMeter {
    window: usize,
    sum_squares: f64,
    count: usize,
    smoothed: f64,
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
impl LevelMeter {
    pub fn new(sample_rate: u32) -> LevelMeter {
        LevelMeter { window: (sample_rate / 30).max(1) as usize, sum_squares: 0.0, count: 0, smoothed: 0.0 }
    }

    pub fn feed(&mut self, samples: &[f32], mut emit: impl FnMut(f32)) {
        for &s in samples {
            self.sum_squares += f64::from(s) * f64::from(s);
            self.count += 1;
            if self.count == self.window {
                let rms = (self.sum_squares / self.count as f64).sqrt();
                let db = 20.0 * rms.max(1e-9).log10();
                let level = ((db + 60.0) / 60.0).clamp(0.0, 1.0);
                let k = if level > self.smoothed { 0.6 } else { 0.25 };
                self.smoothed += (level - self.smoothed) * k;
                emit(self.smoothed as f32);
                self.sum_squares = 0.0;
                self.count = 0;
            }
        }
    }
}

/// True when a buffer carries real signal rather than digital silence.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub fn has_signal(samples: &[f32]) -> bool {
    samples.iter().any(|s| s.abs() > 1e-7)
}

/// Mixes interleaved frames down to mono.
pub fn downmix(interleaved: &[f32], channels: usize) -> Vec<f32> {
    if channels <= 1 {
        return interleaved.to_vec();
    }
    interleaved.chunks(channels).map(|frame| frame.iter().sum::<f32>() / frame.len() as f32).collect()
}

/// Streaming resampler to 16 kHz: a box filter about one output sample wide
/// (to limit aliasing when downsampling), then linear interpolation.
#[derive(Clone, Debug)]
pub struct Resampler {
    step: f64,
    pos: f64,
    history: Vec<f32>,
    taps: usize,
}

impl Resampler {
    pub fn new(input_rate: u32) -> Resampler {
        let step = f64::from(input_rate.max(1)) / f64::from(SAMPLE_RATE);
        let taps = step.floor().max(1.0) as usize;
        Resampler { step, pos: 0.0, history: Vec::new(), taps }
    }

    pub fn process(&mut self, mono: &[f32]) -> Vec<f32> {
        if (self.step - 1.0).abs() < f64::EPSILON {
            return mono.to_vec();
        }
        // Smooth: each sample becomes the mean of the last `taps` input samples.
        let mut smoothed = Vec::with_capacity(mono.len());
        for &s in mono {
            self.history.push(s);
            if self.history.len() > self.taps {
                self.history.remove(0);
            }
            smoothed.push(self.history.iter().sum::<f32>() / self.history.len() as f32);
        }
        let mut out = Vec::with_capacity((mono.len() as f64 / self.step) as usize + 1);
        while self.pos + 1.0 < smoothed.len() as f64 {
            let i = self.pos.floor() as usize;
            let frac = (self.pos - i as f64) as f32;
            out.push(smoothed[i] * (1.0 - frac) + smoothed[i + 1] * frac);
            self.pos += self.step;
        }
        self.pos -= smoothed.len() as f64;
        if self.pos < 0.0 {
            self.pos = 0.0;
        }
        out
    }
}

/// Writes 16 kHz mono 16-bit PCM.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub fn write_wav(path: &Path, samples: &[f32]) -> std::io::Result<()> {
    let data_bytes = (samples.len() * 2) as u32;
    let mut bytes = Vec::with_capacity(44 + samples.len() * 2);
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes()); // PCM
    bytes.extend_from_slice(&1u16.to_le_bytes()); // mono
    bytes.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    bytes.extend_from_slice(&(SAMPLE_RATE * 2).to_le_bytes());
    bytes.extend_from_slice(&2u16.to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data_bytes.to_le_bytes());
    for &s in samples {
        let v = (s.clamp(-1.0, 1.0) * 32767.0).round() as i16;
        bytes.extend_from_slice(&v.to_le_bytes());
    }
    let mut file = std::fs::File::create(path)?;
    file.write_all(&bytes)?;
    file.sync_all()
}

/// Reads a PCM WAV (16-bit integer or 32-bit float, any channel count and
/// rate) and returns 16 kHz mono samples.
pub fn read_wav(path: &Path) -> Result<Vec<f32>, String> {
    let mut bytes = Vec::new();
    std::fs::File::open(path).and_then(|mut f| f.read_to_end(&mut bytes)).map_err(|e| format!("could not read the recording: {e}"))?;
    decode_wav(&bytes)
}

pub fn decode_wav(bytes: &[u8]) -> Result<Vec<f32>, String> {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("the recording is not a WAV file".into());
    }
    let u16_at = |i: usize| u16::from_le_bytes([bytes[i], bytes[i + 1]]);
    let u32_at = |i: usize| u32::from_le_bytes([bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]);
    let mut pos = 12;
    let mut format: Option<(u16, u16, u32, u16)> = None;
    let mut data: Option<&[u8]> = None;
    while pos + 8 <= bytes.len() {
        let id = &bytes[pos..pos + 4];
        let size = u32_at(pos + 4) as usize;
        let start = pos + 8;
        // A writer that stopped early can leave a size larger than the file; read what exists.
        let end = start.saturating_add(size).min(bytes.len());
        if id == b"fmt " && end - start >= 16 {
            format = Some((u16_at(start), u16_at(start + 2), u32_at(start + 4), u16_at(start + 14)));
        } else if id == b"data" {
            data = Some(&bytes[start..end]);
        }
        pos = start.saturating_add(size + (size & 1));
    }
    let (kind, channels, rate, bits) = format.ok_or("the recording has no format chunk")?;
    let data = data.ok_or("the recording has no audio data")?;
    let channels = channels.max(1) as usize;
    let interleaved: Vec<f32> = match (kind, bits) {
        (1, 16) | (0xFFFE, 16) => data.as_chunks::<2>().0.iter().map(|c| f32::from(i16::from_le_bytes(*c)) / 32768.0).collect(),
        (3, 32) | (0xFFFE, 32) => data.as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes(*c)).collect(),
        _ => return Err(format!("unsupported WAV encoding (format {kind}, {bits} bits)")),
    };
    let mono = downmix(&interleaved, channels);
    if rate == SAMPLE_RATE {
        Ok(mono)
    } else {
        Ok(Resampler::new(rate).process(&mono))
    }
}

/// Length of 16 kHz samples in milliseconds.
pub fn duration_ms(samples: usize) -> u64 {
    samples as u64 * 1000 / u64::from(SAMPLE_RATE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wav_round_trip() {
        let path = std::env::temp_dir().join(format!("flowship-{}.wav", uuid::Uuid::new_v4()));
        let samples: Vec<f32> = (0..1600).map(|i| ((i as f32) / 20.0).sin() * 0.5).collect();
        write_wav(&path, &samples).unwrap();
        let back = read_wav(&path).unwrap();
        assert_eq!(back.len(), samples.len());
        assert!(samples.iter().zip(&back).all(|(a, b)| (a - b).abs() < 1e-3));
        assert_eq!(duration_ms(back.len()), 100);
        std::fs::remove_file(&path).ok();
        assert!(decode_wav(b"nope").is_err());
    }

    #[test]
    fn level_meter_matches_the_engine_scale() {
        let mut meter = LevelMeter::new(16_000);
        let mut levels = Vec::new();
        meter.feed(&vec![0.0; 533 * 2], |l| levels.push(l));
        assert_eq!(levels, vec![0.0, 0.0]);
        let mut loud = LevelMeter::new(16_000);
        let mut out = Vec::new();
        loud.feed(&vec![0.5; 533 * 10], |l| out.push(l));
        let last = *out.last().unwrap();
        assert!(last > 0.85 && last <= 1.0, "{last}");
    }

    #[test]
    fn resamples_and_downmixes() {
        let mut r = Resampler::new(48_000);
        let out = r.process(&vec![0.25; 4800]);
        assert!((out.len() as i64 - 1600).abs() <= 2, "{}", out.len());
        assert!(out.iter().all(|s| (s - 0.25).abs() < 1e-4));
        assert_eq!(downmix(&[1.0, 0.0, 0.5, 0.5], 2), vec![0.5, 0.5]);
        assert!(has_signal(&[0.0, 0.01]));
        assert!(!has_signal(&[0.0, 0.0]));
    }
}
