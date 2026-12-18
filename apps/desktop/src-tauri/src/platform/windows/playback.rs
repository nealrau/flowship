//! Audio output on Windows (idea 9; not verified on hardware): interface
//! sounds and Flow's streamed Phonon voice, through one cpal (WASAPI) output
//! stream. This is the Windows side of what the Swift helper's SoundPlayer
//! and streamed voice do on macOS.
//!
//! - The stream starts on first use on the "flowship-playback" thread and
//!   stops after 20 s of silence, so it does not keep the audio device awake.
//! - A new sound interrupts one still playing; the voice plays beside it.
//! - The voice arrives in chunks (16-bit PCM at the worker's rate). Each chunk
//!   is time-stretched to the user's pace without changing pitch (WSOLA, the
//!   job AVAudioUnitTimePitch does on macOS), resampled to the device rate,
//!   and queued. `voiceStart` is sent when its first sample plays and
//!   `voiceDone` when the last queued sample has played after `final`.
//! - A reply begun with `after` waits behind the one playing and follows it
//!   with no gap. A chunk may change the pace from there on. A stop drops
//!   everything that waits.
//! - The output callback never blocks: it skips a period (silence) when the
//!   queue is busy.
//! - cpal ends the stream after any error. A lost device (headphones
//!   unplugged) ends the reply as stopped; any other error opens the output
//!   again and the reply plays on (`stop_for`).

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

use super::dsp::{Linear, Stretch};

/// Sends an engine event (`voiceStart`, `voiceDone`, `voiceStopped`) with the reply's id.
pub(crate) type Emit = Arc<dyn Fn(&'static str, &str) + Send + Sync>;

const IDLE_STOP: Duration = Duration::from_secs(20);

struct Sound {
    samples: Vec<f32>,
    position: usize,
    gain: f32,
}

struct Voice {
    id: String,
    /// The rate its audio comes at, for a new time stretch when the pace changes.
    rate: u32,
    queue: VecDeque<f32>,
    /// Taken out while a chunk is processed outside the lock.
    stretch: Option<Stretch>,
    resample: Option<Linear>,
    final_queued: bool,
    started: bool,
    emit: Emit,
}

#[derive(Default)]
struct Mixer {
    device_rate: u32,
    sound: Option<Sound>,
    voice: Option<Voice>,
    /// Replies that follow the one playing, in order.
    waiting: VecDeque<Voice>,
    last_active: Option<Instant>,
}

static MIXER: Mutex<Mixer> = Mutex::new(Mixer { device_rate: 0, sound: None, voice: None, waiting: VecDeque::new(), last_active: None });
static RUNNING: AtomicBool = AtomicBool::new(false);

impl Mixer {
    /// The reply `id`, playing or waiting.
    fn reply(&mut self, id: &str) -> Option<&mut Voice> {
        self.voice.iter_mut().chain(self.waiting.iter_mut()).find(|v| v.id == id)
    }

    /// Takes out every reply, the one playing first.
    fn take_replies(&mut self) -> Vec<Voice> {
        self.voice.take().into_iter().chain(self.waiting.drain(..)).collect()
    }
}

fn lock() -> MutexGuard<'static, Mixer> {
    MIXER.lock().unwrap_or_else(|p| p.into_inner())
}

/// The stream is playing.
const PLAYING: u8 = 0;
/// The stream stopped for another reason: reopen the output, keep the reply.
const REOPEN: u8 = 1;
/// The output device went away (headphones unplugged): end the reply.
const DEVICE_LOST: u8 = 2;
/// Reopening the output after errors stops after this many tries per stream.
const MAX_REOPENS: u32 = 3;

/// What a stream error means. cpal 0.16's WASAPI backend ends the stream
/// after every error it reports (each error path in host/wasapi/stream.rs
/// breaks its run loop), so the stream is gone either way. Only a lost device
/// ends the reply; for any other error the output is opened again.
fn stop_for(error: &cpal::StreamError) -> u8 {
    match error {
        cpal::StreamError::DeviceNotAvailable => DEVICE_LOST,
        _ => REOPEN,
    }
}

/// Opens the default output device and starts a stream on it. Errors the
/// stream reports later land in `stop` (the worst one wins).
fn open_output(stop: &Arc<AtomicU8>) -> Result<(cpal::Stream, u32), String> {
    let host = cpal::default_host();
    let device = host.default_output_device().ok_or("No speaker or headphones were found.")?;
    let supported = device.default_output_config().map_err(|e| format!("Audio output could not start: {e}"))?;
    let config = supported.config();
    let channels = usize::from(config.channels.max(1));
    let rate = config.sample_rate.0;
    let stop = stop.clone();
    let on_error = move |e: cpal::StreamError| {
        log::warn!("audio output error: {e}");
        stop.fetch_max(stop_for(&e), Ordering::SeqCst);
    };
    let stream = match supported.sample_format() {
        cpal::SampleFormat::F32 => device.build_output_stream(&config, move |out: &mut [f32], _: &cpal::OutputCallbackInfo| fill(out, channels, |v| v), on_error, None),
        cpal::SampleFormat::I16 => device.build_output_stream(&config, move |out: &mut [i16], _: &cpal::OutputCallbackInfo| fill(out, channels, |v| (v * 32767.0) as i16), on_error, None),
        cpal::SampleFormat::I32 => {
            device.build_output_stream(&config, move |out: &mut [i32], _: &cpal::OutputCallbackInfo| fill(out, channels, |v| (f64::from(v) * 2_147_483_647.0) as i32), on_error, None)
        }
        other => return Err(format!("The audio output uses an unsupported format ({other:?}).")),
    };
    let stream = stream.map_err(|e| e.to_string()).and_then(|s| s.play().map(|()| s).map_err(|e| e.to_string())).map_err(|e| format!("Audio output could not start: {e}"))?;
    Ok((stream, rate))
}

/// The output is gone: the sound and the reply end, and the reply is reported
/// as stopped. The next sound or reply opens the default device again.
fn end_output() {
    let mut mixer = lock();
    mixer.sound = None;
    let lost = mixer.take_replies();
    mixer.device_rate = 0;
    RUNNING.store(false, Ordering::SeqCst);
    drop(mixer);
    for voice in lost {
        (voice.emit)("voiceStopped", &voice.id);
    }
}

/// Starts the output stream if needed and returns the device's sample rate.
fn ensure_output() -> Result<u32, String> {
    if RUNNING.load(Ordering::SeqCst) {
        let rate = lock().device_rate;
        if rate > 0 {
            return Ok(rate);
        }
    }
    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<u32, String>>();
    RUNNING.store(true, Ordering::SeqCst);
    std::thread::Builder::new()
        .name("flowship-playback".into())
        .spawn(move || {
            let stop = Arc::new(AtomicU8::new(PLAYING));
            let (stream, rate) = match open_output(&stop) {
                Ok(opened) => opened,
                Err(e) => {
                    RUNNING.store(false, Ordering::SeqCst);
                    let _ = ready_tx.send(Err(e));
                    return;
                }
            };
            let mut stream = Some(stream);
            {
                let mut mixer = lock();
                mixer.device_rate = rate;
                mixer.last_active = Some(Instant::now());
            }
            let _ = ready_tx.send(Ok(rate));
            let mut reopens = 0u32;
            loop {
                std::thread::sleep(Duration::from_millis(250));
                match stop.swap(PLAYING, Ordering::SeqCst) {
                    // Headphones unplugged mid-reply: the reply ends as stopped,
                    // and the next sound or reply opens the new default device.
                    DEVICE_LOST => {
                        stream = None;
                        end_output();
                        break;
                    }
                    // Another error also ended the stream: open the output again
                    // and play on. Queued samples are at the old rate, so a
                    // device that now runs at another rate ends the reply.
                    REOPEN => {
                        stream = None;
                        reopens += 1;
                        let again = if reopens <= MAX_REOPENS { open_output(&stop).ok() } else { None };
                        match again {
                            Some((opened, same)) if same == rate => {
                                log::info!("audio output opened again after an error");
                                stream = Some(opened);
                            }
                            _ => {
                                end_output();
                                break;
                            }
                        }
                    }
                    _ => {}
                }
                let mut mixer = lock();
                let busy = mixer.sound.is_some() || mixer.voice.is_some();
                if busy {
                    mixer.last_active = Some(Instant::now());
                } else if mixer.last_active.is_none_or(|t| t.elapsed() >= IDLE_STOP) {
                    mixer.device_rate = 0;
                    RUNNING.store(false, Ordering::SeqCst);
                    break;
                }
            }
            drop(stream);
        })
        .map_err(|e| format!("Audio output could not start: {e}"))?;
    match ready_rx.recv_timeout(Duration::from_secs(3)) {
        Ok(result) => result,
        Err(_) => Err("Audio output did not start in time.".into()),
    }
}

/// Fills one output period from the mixer (silence when it is busy).
fn fill<T: Copy>(out: &mut [T], channels: usize, convert: impl Fn(f32) -> T) {
    let mut events: Vec<(&'static str, String, Emit)> = Vec::new();
    match MIXER.try_lock() {
        Ok(mut mixer) => {
            for frame in out.chunks_mut(channels) {
                let mut v = 0.0f32;
                if let Some(sound) = mixer.sound.as_mut() {
                    if let Some(s) = sound.samples.get(sound.position) {
                        v += s * sound.gain;
                        sound.position += 1;
                    } else {
                        mixer.sound = None;
                    }
                }
                if let Some(voice) = mixer.voice.as_mut() {
                    if let Some(s) = voice.queue.pop_front() {
                        if !voice.started {
                            voice.started = true;
                            events.push(("voiceStart", voice.id.clone(), voice.emit.clone()));
                        }
                        v += s;
                    } else if voice.final_queued {
                        events.push(("voiceDone", voice.id.clone(), voice.emit.clone()));
                        mixer.voice = mixer.waiting.pop_front();
                    }
                }
                let v = convert(v.clamp(-1.0, 1.0));
                frame.iter_mut().for_each(|slot| *slot = v);
            }
        }
        Err(_) => {
            let silent = convert(0.0);
            out.iter_mut().for_each(|slot| *slot = silent);
        }
    }
    for (name, id, emit) in events {
        emit(name, &id);
    }
}

/// Plays a sound (interrupting one still playing).
pub(crate) fn play_sound(samples: &[f32], rate: u32, gain: f32) -> Result<(), String> {
    let device_rate = ensure_output()?;
    let samples = Linear::new(rate, device_rate).process(samples);
    let mut mixer = lock();
    mixer.sound = Some(Sound { samples, position: 0, gain });
    mixer.last_active = Some(Instant::now());
    Ok(())
}

/// Starts a streamed reply. It stops (and reports) any reply still playing, or, with `after`,
/// waits behind it and follows it with no gap.
pub(crate) fn voice_begin(id: &str, rate: u32, pace: f64, after: bool, emit: Emit) -> Result<(), String> {
    if !(8_000..=96_000).contains(&rate) {
        return Err("sampleRate must be between 8000 and 96000.".into());
    }
    let device_rate = ensure_output()?;
    let mut mixer = lock();
    let behind = after && mixer.voice.is_some();
    if !behind {
        for old in mixer.take_replies() {
            (old.emit)("voiceStopped", &old.id);
        }
    }
    let voice = Voice {
        id: id.to_string(),
        rate,
        queue: VecDeque::new(),
        stretch: Some(Stretch::new(rate, pace.clamp(0.5, 2.0))),
        resample: Some(Linear::new(rate, device_rate)),
        final_queued: false,
        started: false,
        emit,
    };
    if behind {
        mixer.waiting.push_back(voice);
    } else {
        mixer.voice = Some(voice);
    }
    mixer.last_active = Some(Instant::now());
    Ok(())
}

/// Queues one piece of the reply, at `pace` from here on when it is given. Err(()) when that reply was stopped or replaced.
/// The time stretch runs outside the mixer lock, so the output callback never
/// waits for it (a wait there is a gap of silence and a click).
pub(crate) fn voice_chunk(id: &str, samples: &[f32], pace: Option<f64>, is_final: bool) -> Result<(), ()> {
    let (mut stretch, mut resample, rate) = {
        let mut mixer = lock();
        let Some(voice) = mixer.reply(id) else { return Err(()) };
        match (voice.stretch.take(), voice.resample.take()) {
            (Some(s), Some(r)) => (s, r, voice.rate),
            // Another chunk of this reply is being processed: chunks come one at a time.
            _ => return Err(()),
        }
    };
    let mut stretched = Vec::new();
    if let Some(pace) = pace {
        // What was held of the old pace goes out first.
        stretched.extend(stretch.finish());
        stretch = Stretch::new(rate, pace.clamp(0.5, 2.0));
    }
    stretched.extend(stretch.process(samples));
    if is_final {
        stretched.extend(stretch.finish());
    }
    let out = resample.process(&stretched);
    let mut mixer = lock();
    // Stopped or replaced while processing: drop the audio.
    let Some(voice) = mixer.reply(id) else { return Err(()) };
    voice.stretch = Some(stretch);
    voice.resample = Some(resample);
    voice.queue.extend(out);
    voice.final_queued |= is_final;
    mixer.last_active = Some(Instant::now());
    Ok(())
}

/// Plays one of the interface sounds by name at `volume` (0 to 1).
pub(crate) fn play_named(name: &str, volume: f64) -> Result<(), String> {
    let samples = super::sounds::samples(name).ok_or_else(|| format!("Unknown sound \"{name}\". Use one of: {}.", super::sounds::NAMES.join(", ")))?;
    play_sound(samples, super::sounds::RATE as u32, volume.clamp(0.0, 1.0) as f32)
}

/// Stops the reply and all that wait behind it, at once, and reports each as stopped.
pub(crate) fn voice_stop() {
    let stopped = lock().take_replies();
    for voice in stopped {
        (voice.emit)("voiceStopped", &voice.id);
    }
}

pub(crate) use super::dsp::pcm16;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_lost_device_ends_the_reply() {
        assert_eq!(stop_for(&cpal::StreamError::DeviceNotAvailable), DEVICE_LOST);
        let other = cpal::StreamError::BackendSpecific { err: cpal::BackendSpecificError { description: "AUDCLNT_E_SERVICE_NOT_RUNNING".into() } };
        assert_eq!(stop_for(&other), REOPEN);
        // A lost device wins over another error reported in the same period.
        let stop = AtomicU8::new(PLAYING);
        stop.fetch_max(REOPEN, Ordering::SeqCst);
        stop.fetch_max(DEVICE_LOST, Ordering::SeqCst);
        stop.fetch_max(REOPEN, Ordering::SeqCst);
        assert_eq!(stop.load(Ordering::SeqCst), DEVICE_LOST);
    }
}
