//! Where a screen task's time goes (Agent speed): model turns (time to the
//! first byte, the whole turn, tokens in and out, how many came from the
//! cache), time acting, time reading the screen, and time waiting by kind
//! (for the screen to change, for the person, for Premium's pacing).
//! Numbers only, never content. One plain line goes to the task's feed at
//! the end; the full record goes to the log.

use serde::Serialize;
use std::time::Duration;

/// One model turn, as measured by its conversation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct TurnTiming {
    /// From sending the request to the first byte of the reply.
    #[serde(serialize_with = "millis")]
    pub first_byte: Duration,
    /// The whole turn, pacing waits included.
    #[serde(serialize_with = "millis")]
    pub total: Duration,
    /// Time inside the turn spent waiting out Premium's pacing.
    #[serde(serialize_with = "millis")]
    pub paced: Duration,
}

fn millis<S: serde::Serializer>(d: &Duration, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_u64(d.as_millis() as u64)
}

/// What a task waited for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wait {
    /// The screen to change or settle after an action, or a `wait` call.
    Screen,
    /// The person: a permission question, `wait_for_user`, a note being written.
    Person,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct TurnRecord {
    #[serde(flatten)]
    pub timing: TurnTiming,
    /// "fast" or "strong".
    pub tier: &'static str,
    pub tokens_in: u64,
    pub tokens_out: u64,
    pub cached: u64,
    pub calls: usize,
}

/// The whole task's record.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Timing {
    pub turns: Vec<TurnRecord>,
    #[serde(serialize_with = "millis")]
    pub acting: Duration,
    #[serde(serialize_with = "millis")]
    pub reading: Duration,
    #[serde(serialize_with = "millis")]
    pub waiting_screen: Duration,
    #[serde(serialize_with = "millis")]
    pub waiting_person: Duration,
    #[serde(serialize_with = "millis")]
    pub waiting_pacing: Duration,
    /// Changes between the fast and the strong model.
    pub switches: u32,
    /// Each action's step latency, in order: from the end of the action before
    /// it (or the task's start) to its own end, model time included.
    pub steps_ms: Vec<u64>,
    /// Live-view pictures sent with turns.
    pub pictures: u32,
    /// Agent speed, from the request being sent (typed or heard): the set-up before the first model
    /// request, the first byte of the first reply, and the first action that changes something.
    pub setup_ms: Option<u64>,
    pub first_byte_ms: Option<u64>,
    pub first_action_ms: Option<u64>,
}

impl Timing {
    pub fn turn(&mut self, timing: TurnTiming, tier: &'static str, usage: super::events::Usage, calls: usize) {
        self.waiting_pacing += timing.paced;
        self.turns.push(TurnRecord { timing, tier, tokens_in: usage.input_tokens, tokens_out: usage.output_tokens, cached: usage.cache_read_tokens, calls });
    }

    pub fn wait(&mut self, kind: Wait, took: Duration) {
        match kind {
            Wait::Screen => self.waiting_screen += took,
            Wait::Person => self.waiting_person += took,
        }
    }

    /// One action ended, `took` after the one before it (or the task's start).
    pub fn step(&mut self, took: Duration) {
        self.steps_ms.push(took.as_millis() as u64);
    }

    /// Actions a minute over the whole task.
    pub fn actions_per_minute(&self, total: Duration) -> f64 {
        let minutes = total.as_secs_f64() / 60.0;
        if minutes <= 0.0 { 0.0 } else { self.steps_ms.len() as f64 / minutes }
    }

    /// The median step latency, or None before the first action.
    pub fn median_step(&self) -> Option<Duration> {
        let mut sorted = self.steps_ms.clone();
        sorted.sort_unstable();
        let n = sorted.len();
        match n {
            0 => None,
            _ if n % 2 == 1 => Some(Duration::from_millis(sorted[n / 2])),
            _ => Some(Duration::from_millis((sorted[n / 2 - 1] + sorted[n / 2]) / 2)),
        }
    }

    /// The pace line for the log: "pace: 12 actions in 40.0 s, 18.0 a minute, median step 2100 ms".
    pub fn pace(&self, total: Duration) -> String {
        let median = self.median_step().map_or_else(|| "none".to_string(), |d| format!("{} ms", d.as_millis()));
        format!("pace: {} actions in {:.1} s, {:.1} a minute, median step {median}", self.steps_ms.len(), total.as_secs_f64(), self.actions_per_minute(total))
    }

    /// "latency: set-up 92 ms, first byte 1470 ms, first action none", for the log (the first spoken
    /// words have their own line, from the voice).
    pub fn latency(&self) -> String {
        let ms = |v: Option<u64>| v.map_or_else(|| "none".to_string(), |ms| format!("{ms} ms"));
        format!("latency from the request: set-up {}, first byte {}, first action {}", ms(self.setup_ms), ms(self.first_byte_ms), ms(self.first_action_ms))
    }

    /// Time the models spent on the task: every turn, less its pacing.
    pub fn thinking(&self) -> Duration {
        self.turns.iter().map(|t| t.timing.total.saturating_sub(t.timing.paced)).sum()
    }

    /// The line for the task's feed: "Done in 14 s: 9 s thinking in 5 turns, 3 s acting".
    pub fn line(&self, total: Duration, ok: bool) -> String {
        let s = |d: Duration| {
            let secs = d.as_secs_f64();
            if secs < 10.0 { format!("{:.1} s", secs) } else { format!("{} s", secs.round() as u64) }
        };
        let turns = self.turns.len();
        let mut parts = vec![format!("{} thinking in {turns} {}", s(self.thinking()), if turns == 1 { "turn" } else { "turns" }), format!("{} acting", s(self.acting + self.reading))];
        for (took, what) in [(self.waiting_screen, "waiting for the screen"), (self.waiting_person, "waiting for you"), (self.waiting_pacing, "pacing")] {
            if took >= Duration::from_millis(100) {
                parts.push(format!("{} {what}", s(took)));
            }
        }
        format!("{} in {}: {}.", if ok { "Done" } else { "Ended" }, s(total), parts.join(", "))
    }

    /// The full record for the log, as one line of JSON (numbers only).
    pub fn record(&self, total: Duration) -> String {
        let mut v = serde_json::to_value(self).unwrap_or_default();
        v["total"] = serde_json::json!(total.as_millis() as u64);
        v["thinking"] = serde_json::json!(self.thinking().as_millis() as u64);
        v.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::code::events::Usage;

    #[test]
    fn skydive_speed_pace_counts_actions_a_minute_and_the_median_step() {
        let mut t = Timing::default();
        assert_eq!(t.median_step(), None);
        assert_eq!(t.pace(Duration::from_secs(10)), "pace: 0 actions in 10.0 s, 0.0 a minute, median step none");
        for ms in [900, 300, 2_000, 400, 500] {
            t.step(Duration::from_millis(ms));
        }
        assert_eq!(t.median_step(), Some(Duration::from_millis(500)));
        assert!((t.actions_per_minute(Duration::from_secs(30)) - 10.0).abs() < 1e-9);
        assert_eq!(t.pace(Duration::from_secs(30)), "pace: 5 actions in 30.0 s, 10.0 a minute, median step 500 ms");
        t.step(Duration::from_millis(700));
        assert_eq!(t.median_step(), Some(Duration::from_millis(600)), "an even count takes the middle two");
        assert_eq!(t.actions_per_minute(Duration::ZERO), 0.0);
        let record: serde_json::Value = serde_json::from_str(&t.record(Duration::from_secs(30))).unwrap();
        assert_eq!(record["steps_ms"].as_array().map(Vec::len), Some(6), "numbers only, in the log record");
    }

    #[test]
    fn speed_timing_line_and_record_hold_numbers_only() {
        let mut t = Timing::default();
        let turn = |ms: u64, paced: u64| TurnTiming { first_byte: Duration::from_millis(ms / 3), total: Duration::from_millis(ms), paced: Duration::from_millis(paced) };
        for (ms, paced) in [(2_000, 0), (1_500, 0), (2_500, 1_000), (2_000, 0), (2_000, 0)] {
            t.turn(turn(ms, paced), "fast", Usage { input_tokens: 4_000, output_tokens: 80, cache_read_tokens: 3_500, cache_write_tokens: 0 }, 1);
        }
        t.acting = Duration::from_millis(2_400);
        t.reading = Duration::from_millis(600);
        t.wait(Wait::Screen, Duration::from_millis(900));
        assert_eq!(t.thinking(), Duration::from_secs(9));
        assert_eq!(t.line(Duration::from_secs(14), true), "Done in 14 s: 9.0 s thinking in 5 turns, 3.0 s acting, 0.9 s waiting for the screen, 1.0 s pacing.");
        let record: serde_json::Value = serde_json::from_str(&t.record(Duration::from_secs(14))).unwrap();
        assert_eq!(record["turns"].as_array().unwrap().len(), 5);
        assert_eq!((record["turns"][2]["total"].as_u64(), record["turns"][2]["paced"].as_u64(), record["turns"][0]["cached"].as_u64()), (Some(2_500), Some(1_000), Some(3_500)));
        assert_eq!((record["total"].as_u64(), record["thinking"].as_u64(), record["waiting_screen"].as_u64()), (Some(14_000), Some(9_000), Some(900)));
    }

    #[test]
    fn speed_latency_from_the_request_is_one_line_of_numbers() {
        let mut t = Timing::default();
        assert_eq!(t.latency(), "latency from the request: set-up none, first byte none, first action none");
        t.setup_ms = Some(92);
        t.first_byte_ms = Some(1_470);
        assert_eq!(t.latency(), "latency from the request: set-up 92 ms, first byte 1470 ms, first action none");
        t.first_action_ms = Some(2_100);
        let record: serde_json::Value = serde_json::from_str(&t.record(Duration::from_secs(3))).unwrap();
        assert_eq!((record["setup_ms"].as_u64(), record["first_byte_ms"].as_u64(), record["first_action_ms"].as_u64()), (Some(92), Some(1_470), Some(2_100)));
    }
}
