//! Live words from an open speech model while the person speaks (L45, idea 18).
//!
//! The same loaded model transcribes the speech so far again and again in the
//! background; the words go to the popup as the recognizer's live words. They
//! are provisional: the final transcription at release stays the only source
//! of the inserted text. Three parts, all free of the model so they can be
//! tested with a clock and a stand-in:
//!
//! * `live_every`: the pace, from the device profile (none on Longest battery
//!   and on small or processor-only computers).
//! * `Scheduler` and `plan`: when a pass runs and on which audio. A pass works
//!   on the current stretch of speech (since the last pause the voice gate
//!   found), at most `MAX_PIECE_MS` per model run, and the words of closed
//!   stretches are kept as they were, so the cost per pass stays flat.
//! * `ModelGate`: one model, one lock, and the final pass first. A live pass
//!   only ever takes the lock when it is free and nobody waits for it; a final
//!   request asks a running live pass to stop and takes the lock next, so it
//!   waits at most for the rest of one live model run.

use crate::device::{Preference, Profile, WakeListening};

use std::sync::{Mutex, MutexGuard, TryLockError};

/// Audio is 16 kHz mono.
pub const SAMPLE_RATE: usize = 16_000;
/// A live pass about every half second while there is new speech: often enough
/// that words follow the voice, rare enough that the model is idle most of the time.
pub const LIVE_EVERY_MS: u64 = 500;
/// The most audio one live model run takes (estimate from docs/benchmarks.md: Parakeet
/// takes about 45 ms on 1.9 s including the gate, so about 35 to 40 ms on 1.5 s). This is
/// the bound on how long the final pass can wait when the model cannot stop mid-run.
pub const MAX_PIECE_MS: u64 = 1_500;
/// Silence after speech that ends a stretch.
pub const PAUSE_MS: u64 = 300;

pub const fn samples(ms: u64) -> usize {
    (ms as usize) * SAMPLE_RATE / 1000
}

/* ------------------------------------------------------------------ pace */

/// How often a live pass may run with this profile, in ms; None for no live
/// passes at all (the words then appear when the person stops). Off on
/// Longest battery, where the models run on the processor alone, and on a
/// small computer (the profile gates the wake listener there): the profile
/// asks for less work.
pub fn live_every(profile: &Profile) -> Option<u64> {
    if profile.preference == Preference::Battery || profile.processor_only || profile.wake == WakeListening::Gated { None } else { Some(LIVE_EVERY_MS) }
}

/// The pace for one recording: the profile's, only with the live transcript
/// on, and never for a password field (no word of it may reach the screen).
pub fn pace_for(profile_every: Option<u64>, live_transcript: bool, secure: bool) -> Option<u64> {
    if secure || !live_transcript { None } else { profile_every }
}

/* ------------------------------------------------------------- scheduler */

/// When a live pass runs: only after speech began, at the pace, never two at
/// once, never with nothing new, never after the recording stopped.
#[derive(Clone, Debug)]
pub struct Scheduler {
    every: Option<u64>,
    speech: bool,
    running: bool,
    stopped: bool,
    last_start: Option<u64>,
    /// Samples available when the last pass started.
    covered: usize,
}

impl Scheduler {
    pub fn new(every: Option<u64>) -> Scheduler {
        Scheduler { every, speech: false, running: false, stopped: false, last_start: None, covered: 0 }
    }

    /// The level gate heard speech: passes may begin.
    pub fn heard_speech(&mut self) {
        self.speech = true;
    }

    pub fn may_start(&self, now_ms: u64, available: usize) -> bool {
        let Some(every) = self.every else { return false };
        if self.stopped || self.running || !self.speech || available <= self.covered {
            return false;
        }
        self.last_start.is_none_or(|t| now_ms >= t + every)
    }

    pub fn start(&mut self, now_ms: u64, available: usize) {
        self.running = true;
        self.last_start = Some(now_ms);
        self.covered = available;
    }

    pub fn finish(&mut self) {
        self.running = false;
    }

    /// The key went up (or the recording ended): no pass starts again.
    pub fn stop(&mut self) {
        self.stopped = true;
    }

    pub fn is_stopped(&self) -> bool {
        self.stopped
    }
}

/* -------------------------------------------------------------- stretches */

/// What one live pass transcribes, in absolute sample positions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PassPlan {
    /// A stretch that ended (at a pause, or at the length cap): transcribed once, its words kept.
    pub close: Option<(usize, usize)>,
    /// Where the open stretch begins after this pass.
    pub next_start: usize,
    /// The open stretch so far, transcribed on every pass.
    pub current: Option<(usize, usize)>,
}

/// Plans one pass over the open audio `[start, available)`, given the voice
/// gate's speech segments in it (relative to `start`). A stretch closes at the
/// end of speech followed by `PAUSE_MS` of silence, or at `MAX_PIECE_MS` when
/// the person does not pause; every range is at most `MAX_PIECE_MS` long.
pub fn plan(start: usize, available: usize, segments: &[(usize, usize)]) -> PassPlan {
    let len = available.saturating_sub(start);
    let cap = samples(MAX_PIECE_MS);
    let pause = samples(PAUSE_MS);
    let speech: Vec<(usize, usize)> = segments.iter().map(|&(a, b)| (a.min(len), b.min(len))).filter(|(a, b)| b > a).collect();
    let Some(&(first, _)) = speech.first() else {
        // No speech: drop what is older than a pause, so the open audio stays short.
        let next = if len > pause { start + len - pause } else { start };
        return PassPlan { close: None, next_start: next, current: None };
    };
    // The last end of speech, within the cap, followed by a pause (before the next speech or the end of the audio).
    let mut close_at = None;
    for (i, &(_, end)) in speech.iter().enumerate() {
        if end - first > cap {
            break;
        }
        let next = speech.get(i + 1).map_or(len, |s| s.0);
        if next - end >= pause {
            close_at = Some(end);
        }
    }
    if close_at.is_none() && len - first > cap {
        close_at = Some(first + cap);
    }
    match close_at {
        Some(end) => {
            let rest = speech.iter().map(|&(a, b)| (a.max(end), b)).find(|(a, b)| b > a);
            let current = rest.map(|(a, _)| (start + a, start + len.min(a + cap)));
            PassPlan { close: Some((start + first, start + end)), next_start: start + end, current }
        }
        None => PassPlan { close: None, next_start: start, current: Some((start + first, start + len.min(first + cap))) },
    }
}

/// The live words: the kept words of closed stretches, then the open stretch's.
pub fn live_text(closed: &[String], current: &str) -> String {
    closed.iter().map(String::as_str).chain(std::iter::once(current)).map(str::trim).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ")
}

/* ------------------------------------------------------------------ gate */

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Holder {
    Nobody,
    Live,
    Final,
}

#[derive(Debug)]
struct GateState {
    holder: Holder,
    /// Final requests waiting for the lock.
    waiting: usize,
}

/// The model's one lock, with the final pass first. `abort(true)` asks a
/// running live pass to stop (the model's cancel flag, polled between its
/// decode steps); `abort(false)` clears it before a run. Only a live pass is
/// ever asked to stop: a final request behind another final just waits.
pub struct ModelGate<T> {
    inner: Mutex<T>,
    state: Mutex<GateState>,
    abort: Box<dyn Fn(bool) + Send + Sync>,
}

/// The lock on the model, held by a final or a live pass.
pub struct GateGuard<'a, T> {
    guard: Option<MutexGuard<'a, T>>,
    gate: &'a ModelGate<T>,
}

impl<T> std::ops::Deref for GateGuard<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        self.guard.as_deref().expect("held until dropped")
    }
}

impl<T> std::ops::DerefMut for GateGuard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        self.guard.as_deref_mut().expect("held until dropped")
    }
}

impl<T> Drop for GateGuard<'_, T> {
    fn drop(&mut self) {
        // The holder is cleared under the state lock before the model's lock goes, so a final that
        // arrives in between never takes a final for a live pass.
        let mut state = self.gate.state();
        state.holder = Holder::Nobody;
        self.guard = None;
    }
}

impl<T: Default> Default for ModelGate<T> {
    fn default() -> Self {
        ModelGate::new(T::default())
    }
}

fn locked<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    match m.lock() {
        Ok(g) => g,
        Err(poisoned) => poisoned.into_inner(),
    }
}

impl<T> ModelGate<T> {
    pub fn new(value: T) -> ModelGate<T> {
        ModelGate::with_abort(value, |_| {})
    }

    pub fn with_abort(value: T, abort: impl Fn(bool) + Send + Sync + 'static) -> ModelGate<T> {
        ModelGate { inner: Mutex::new(value), state: Mutex::new(GateState { holder: Holder::Nobody, waiting: 0 }), abort: Box::new(abort) }
    }

    fn state(&self) -> MutexGuard<'_, GateState> {
        locked(&self.state)
    }

    /// The final pass (and every other use of the model): stops a running
    /// live pass and takes the lock next.
    pub fn lock(&self) -> GateGuard<'_, T> {
        {
            let mut state = self.state();
            state.waiting += 1;
            if state.holder == Holder::Live {
                (self.abort)(true);
            }
        }
        let guard = locked(&self.inner);
        let mut state = self.state();
        state.waiting -= 1;
        state.holder = Holder::Final;
        // A stop asked of the live pass before is spent: clear it for this run.
        (self.abort)(false);
        drop(state);
        GateGuard { guard: Some(guard), gate: self }
    }

    /// A live pass: the lock only when it is free and no final waits for it.
    pub fn try_live(&self) -> Option<GateGuard<'_, T>> {
        if self.final_waiting() {
            return None;
        }
        let guard = match self.inner.try_lock() {
            Ok(g) => g,
            Err(TryLockError::Poisoned(p)) => p.into_inner(),
            Err(TryLockError::WouldBlock) => return None,
        };
        let mut state = self.state();
        if state.waiting > 0 {
            return None;
        }
        state.holder = Holder::Live;
        (self.abort)(false);
        drop(state);
        Some(GateGuard { guard: Some(guard), gate: self })
    }

    /// A final pass waits for the lock: a live pass stops between its runs.
    pub fn final_waiting(&self) -> bool {
        self.state().waiting > 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::{Power, fixtures, profile};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};

    fn profile_for(chip: &str, memory_gb: u32, cores: u32, preference: Preference) -> Profile {
        let specs = fixtures::mac(chip, memory_gb, cores, Power::Plugged);
        profile(&specs, preference, crate::device::SpeechNeed::English)
    }

    #[test]
    fn live_pace_follows_the_profile() {
        assert_eq!(live_every(&profile_for("Apple M3", 16, 8, Preference::Quality)), Some(LIVE_EVERY_MS));
        assert_eq!(live_every(&profile_for("Apple M3", 16, 8, Preference::Balanced)), Some(LIVE_EVERY_MS));
        assert_eq!(live_every(&profile_for("Apple M3", 16, 8, Preference::Battery)), None, "Longest battery");
        assert_eq!(live_every(&profile_for("Apple A18 Pro", 8, 6, Preference::Balanced)), None, "a small computer");
        assert_eq!(LIVE_EVERY_MS, 500);
    }

    #[test]
    fn live_scheduler_starts_only_after_speech_at_the_pace_never_overlapping() {
        let mut s = Scheduler::new(Some(500));
        assert!(!s.may_start(0, 16_000), "no speech yet");
        s.heard_speech();
        assert!(s.may_start(0, 16_000));
        s.start(0, 16_000);
        assert!(!s.may_start(600, 24_000), "never two at once");
        s.finish();
        assert!(!s.may_start(400, 24_000), "at the pace");
        assert!(s.may_start(500, 24_000));
        s.start(500, 24_000);
        s.finish();
        assert!(!s.may_start(1_200, 24_000), "nothing new");
        assert!(s.may_start(1_200, 24_001));
        s.stop();
        assert!(!s.may_start(5_000, 99_000), "stopped at release");
        assert!(s.is_stopped());
    }

    #[test]
    fn live_scheduler_never_starts_for_a_password_field_or_with_the_setting_off() {
        assert_eq!(pace_for(Some(500), true, false), Some(500));
        assert_eq!(pace_for(Some(500), true, true), None, "a password field at the start");
        assert_eq!(pace_for(Some(500), false, false), None, "the live transcript is off");
        assert_eq!(pace_for(None, true, false), None, "the profile says off");
        let mut s = Scheduler::new(pace_for(Some(500), true, true));
        s.heard_speech();
        assert!(!s.may_start(10_000, 160_000));
        // The focus moved into a password field during the recording: no pass starts again.
        let mut s = Scheduler::new(Some(500));
        s.heard_speech();
        assert!(s.may_start(0, 16_000));
        s.stop();
        assert!(!s.may_start(1_000, 32_000));
    }

    #[test]
    fn live_scheduler_never_starts_when_the_profile_says_off() {
        let mut s = Scheduler::new(None);
        s.heard_speech();
        for t in (0..10_000).step_by(100) {
            assert!(!s.may_start(t, t as usize * 16 + 1));
        }
    }

    #[test]
    fn live_plan_keeps_every_run_within_the_cap() {
        let cap = samples(MAX_PIECE_MS);
        // Ten seconds without a pause: the stretch closes at the cap, the rest goes on.
        let p = plan(0, samples(10_000), &[(0, samples(10_000))]);
        assert_eq!(p.close, Some((0, cap)));
        assert_eq!(p.next_start, cap);
        let (a, b) = p.current.unwrap();
        assert!(b - a <= cap);
        // Speech, a pause, more speech: the first part closes at the pause.
        let p = plan(1_000, 1_000 + samples(2_000), &[(0, samples(800)), (samples(1_300), samples(2_000))]);
        assert_eq!(p.close, Some((1_000, 1_000 + samples(800))));
        assert_eq!(p.next_start, 1_000 + samples(800));
        assert_eq!(p.current, Some((1_000 + samples(1_300), 1_000 + samples(2_000))));
        // Still speaking, no pause yet: the open stretch only.
        let p = plan(0, samples(1_000), &[(samples(100), samples(1_000))]);
        assert_eq!(p, PassPlan { close: None, next_start: 0, current: Some((samples(100), samples(1_000))) });
        // Silence only: nothing to run, and the open audio stays short.
        let p = plan(0, samples(3_000), &[]);
        assert_eq!(p.close, None);
        assert_eq!(p.current, None);
        assert_eq!(p.next_start, samples(3_000) - samples(PAUSE_MS));
    }

    #[test]
    fn live_plan_cost_stays_flat_on_a_long_dictation() {
        // Two minutes spoken in 2 s phrases with short pauses: no pass ever looks at more than the cap per run.
        let mut start = 0usize;
        let mut closed = 0;
        for second in 1..=120u64 {
            let available = samples(second * 1000);
            let phrase = |k: u64| (samples(k * 2_000), samples(k * 2_000 + 1_700));
            let segs: Vec<(usize, usize)> =
                (0..=second / 2).map(phrase).map(|(a, b)| (a.max(start).min(available), b.min(available))).filter(|(a, b)| b > a).map(|(a, b)| (a - start, b - start)).collect();
            let p = plan(start, available, &segs);
            for (a, b) in p.close.into_iter().chain(p.current) {
                assert!(b - a <= samples(MAX_PIECE_MS), "second {second}: {} samples", b - a);
            }
            if p.close.is_some() {
                closed += 1;
            }
            start = p.next_start;
            assert!(available - start <= samples(MAX_PIECE_MS + 2_000), "second {second}: the open audio stays short");
        }
        assert!(closed > 20, "stretches close as the person goes: {closed}");
    }

    #[test]
    fn live_text_keeps_closed_stretches_as_they_were() {
        let closed = vec!["Send the draft".to_string(), "to Marcus".to_string()];
        assert_eq!(live_text(&closed, " tonight "), "Send the draft to Marcus tonight");
        assert_eq!(live_text(&closed, ""), "Send the draft to Marcus");
        assert_eq!(live_text(&[], ""), "");
    }

    /// A stand-in model run of `total` in steps of `step`; with `honors`, it stops between steps when asked.
    fn stand_in(abort: &AtomicBool, total: Duration, step: Duration, honors: bool) -> bool {
        let started = Instant::now();
        while started.elapsed() < total {
            if honors && abort.load(Ordering::SeqCst) {
                return false;
            }
            std::thread::sleep(step);
        }
        true
    }

    fn gate() -> (Arc<ModelGate<u32>>, Arc<AtomicBool>) {
        let flag = Arc::new(AtomicBool::new(false));
        let f = flag.clone();
        (Arc::new(ModelGate::with_abort(0, move |on| f.store(on, Ordering::SeqCst))), flag)
    }

    /// How long a final request waits while a live pass of `total` runs; printed for the report.
    fn final_wait(total: Duration, honors: bool) -> Duration {
        let (gate, flag) = gate();
        let (g, f) = (gate.clone(), flag.clone());
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        let live = std::thread::spawn(move || {
            let guard = g.try_live().expect("the lock is free");
            ready_tx.send(()).unwrap();
            let done = stand_in(&f, total, Duration::from_millis(2), honors);
            drop(guard);
            done
        });
        ready_rx.recv_timeout(Duration::from_secs(5)).expect("the live pass started");
        std::thread::sleep(Duration::from_millis(5));
        let asked = Instant::now();
        let guard = gate.lock();
        let waited = asked.elapsed();
        // While the final holds the lock, no live pass starts.
        assert!(gate.try_live().is_none());
        assert!(!flag.load(Ordering::SeqCst), "the flag is clear for the final's own run");
        drop(guard);
        let _ = live.join();
        waited
    }

    #[test]
    fn live_final_pass_goes_first_and_waits_little() {
        // A model that stops between its steps: the final waits about one step.
        let cooperative = final_wait(Duration::from_millis(40), true);
        println!("final pass wait with a stand-in that honours the stop: {} ms", cooperative.as_millis());
        assert!(cooperative < Duration::from_millis(30), "{cooperative:?}");
        // A model that cannot stop: the final waits for the rest of one capped run, never longer.
        let uncooperative = final_wait(Duration::from_millis(40), false);
        println!("final pass wait with a stand-in that runs 40 ms to the end: {} ms", uncooperative.as_millis());
        assert!(uncooperative < Duration::from_millis(40 + 30), "{uncooperative:?}");
    }

    #[test]
    fn live_pass_never_starts_while_a_final_waits_or_runs() {
        let (gate, _) = gate();
        let held = gate.lock();
        assert!(gate.try_live().is_none(), "the final holds the model");
        drop(held);
        assert!(gate.try_live().is_some(), "free again");
        // A final waiting behind a live pass: no second live pass slips in before it.
        let (g2, _) = self::gate();
        let live = g2.try_live().unwrap();
        let g3 = g2.clone();
        let final_pass = std::thread::spawn(move || {
            let _g = g3.lock();
        });
        let deadline = Instant::now() + Duration::from_secs(5);
        while !g2.final_waiting() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(g2.final_waiting());
        drop(live);
        assert!(g2.try_live().is_none() || !g2.final_waiting());
        final_pass.join().unwrap();
    }

    #[test]
    fn live_a_final_behind_another_final_never_stops_it() {
        let (gate, flag) = gate();
        let first = gate.lock();
        let g = gate.clone();
        let second = std::thread::spawn(move || {
            let _g = g.lock();
        });
        let deadline = Instant::now() + Duration::from_secs(5);
        while !gate.final_waiting() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(gate.final_waiting());
        assert!(!flag.load(Ordering::SeqCst), "the running final is never asked to stop");
        drop(first);
        second.join().unwrap();
    }
}
