//! How Flow's pointer moves, the same for the real pointer (uia/pointer.rs,
//! Watch mode) and Flow's cursor on the overlay (cursor-motion.ts): like a
//! skilled hand on a mouse. Standard library only, like the rest of this crate.
//!
//! - Time by Fitts's law: `T = a + b * log2(1 + D / W)`, with `W` the target's
//!   width, so a short hop to a big button is quick (about 90 to 140 ms) and a
//!   move across the screen to a small one takes longer (about 250 to 350 ms).
//! - Path: the minimum-jerk curve of a reaching hand (it speeds up and
//!   settles), bowing slightly to one side, as `cursor-motion.ts` always drew.
//! - A long move overshoots by 1 to 3 points and settles back; the last point
//!   is always exactly the target.
//! - A new target mid-move starts from where the pointer is, at the speed it
//!   has (`Move::plan` with `v0`): no stop, no jump.
//!
//! `motion_vectors.json` holds sampled points of a few moves; this file's tests
//! and `cursor-motion.test.ts` both check them, so the two can never drift.

/// How fast Flow moves, as Skydive names them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Speed {
    Deliberate,
    #[default]
    Balanced,
    Fast,
}

impl Speed {
    pub fn parse(s: &str) -> Speed {
        match s {
            "deliberate" => Speed::Deliberate,
            "fast" => Speed::Fast,
            _ => Speed::Balanced,
        }
    }

    fn factor(self) -> f64 {
        match self {
            Speed::Deliberate => 1.6,
            Speed::Balanced => 1.0,
            Speed::Fast => 0.7,
        }
    }
}

/// Fitts's law constants at Balanced speed, in milliseconds.
pub const FITTS_A: f64 = 46.0;
pub const FITTS_B: f64 = 42.0;
/// A target of unknown size counts as this wide, in points.
pub const DEFAULT_WIDTH: f64 = 24.0;
/// Moves at least this long overshoot a little and settle back.
pub const OVERSHOOT_FROM: f64 = 600.0;
/// The share of a long move's time spent reaching past the target; the rest settles back.
const REACH: f64 = 0.86;

/// How long a move takes, in milliseconds.
pub fn fitts_ms(distance: f64, width: f64, speed: Speed) -> f64 {
    let w = if width.is_finite() && width >= 1.0 { width } else { DEFAULT_WIDTH };
    let d = if distance.is_finite() { distance.max(0.0) } else { 0.0 };
    if d < 0.5 {
        return 0.0;
    }
    (FITTS_A + FITTS_B * (1.0 + d / w).log2()) * speed.factor()
}

/// The minimum-jerk position profile: 0 at 0, 1 at 1, with no speed or acceleration at either end.
pub fn min_jerk(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * t * (10.0 - 15.0 * t + 6.0 * t * t)
}

/// The share of a start velocity still showing at `t` (1 per unit time at 0, gone with no acceleration at 1).
fn carry(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t - 6.0 * t.powi(3) + 8.0 * t.powi(4) - 3.0 * t.powi(5)
}

/// How far past the target a long move reaches, in points (0 for a short one).
pub fn overshoot(distance: f64) -> f64 {
    if distance < OVERSHOOT_FROM { 0.0 } else { (1.0 + (distance - OVERSHOOT_FROM) / 600.0).min(3.0) }
}

/// One move: from a point to a target over `ms`, starting at `v0` (points a millisecond).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Move {
    pub from: (f64, f64),
    pub to: (f64, f64),
    pub ms: f64,
    pub v0: (f64, f64),
}

impl Move {
    /// A move to a target `width` points wide, at `speed`, starting at velocity `v0`.
    pub fn plan(from: (f64, f64), to: (f64, f64), width: f64, speed: Speed, v0: (f64, f64)) -> Move {
        let d = ((to.0 - from.0).powi(2) + (to.1 - from.1).powi(2)).sqrt();
        Move { from, to, ms: fitts_ms(d, width, speed), v0 }
    }

    /// Where the pointer is `elapsed` milliseconds in; exactly the target from the end on.
    pub fn at(&self, elapsed: f64) -> (f64, f64) {
        if self.ms <= 0.0 || elapsed >= self.ms {
            return self.to;
        }
        point(self.from, self.to, (elapsed / self.ms).max(0.0), (self.v0.0 * self.ms, self.v0.1 * self.ms))
    }

    /// The velocity `elapsed` milliseconds in, in points a millisecond (for a new target mid-move).
    pub fn velocity(&self, elapsed: f64) -> (f64, f64) {
        if self.ms <= 0.0 || elapsed >= self.ms {
            return (0.0, 0.0);
        }
        let h = 0.5;
        let (a, b) = (self.at((elapsed - h).max(0.0)), self.at(elapsed + h));
        let span = (elapsed + h).min(self.ms) - (elapsed - h).max(0.0);
        ((b.0 - a.0) / span, (b.1 - a.1) / span)
    }
}

/// The point at `t` (0 to 1) of a move from `from` to `to`, with a start velocity term `carry0`
/// (the start velocity times the move's duration, in points). The shared math: cursor-motion.ts has the same.
pub fn point(from: (f64, f64), to: (f64, f64), t: f64, carry0: (f64, f64)) -> (f64, f64) {
    if t >= 1.0 {
        return to;
    }
    let t = t.max(0.0);
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let d = (dx * dx + dy * dy).sqrt();
    if d < 0.5 {
        return (to.0 + carry0.0 * carry(t), to.1 + carry0.1 * carry(t));
    }
    let (ux, uy) = (dx / d, dy / d);
    let over = overshoot(d);
    // The reach: to the target, or just past it on a long move, on a slight bow.
    let (reach_to, reach_t) = if over > 0.0 { ((to.0 + ux * over, to.1 + uy * over), (t / REACH).min(1.0)) } else { (to, t) };
    let s = min_jerk(reach_t);
    let bow = (36.0_f64).min(d * 0.06) * if dx >= 0.0 { -1.0 } else { 1.0 } * (std::f64::consts::PI * s).sin();
    let (nx, ny) = (-uy, ux);
    let mut x = from.0 + (reach_to.0 - from.0) * s + nx * bow + carry0.0 * carry(t);
    let mut y = from.1 + (reach_to.1 - from.1) * s + ny * bow + carry0.1 * carry(t);
    if over > 0.0 && t > REACH {
        // Settle back onto the target.
        let back = min_jerk((t - REACH) / (1.0 - REACH));
        x -= ux * over * back;
        y -= uy * over * back;
    }
    (x, y)
}

/// The wheel events of one scroll, in lines: a quick start that eases off, like a flick.
/// They add up to `lines` exactly; each is at least one line.
pub fn momentum(lines: i32) -> Vec<i32> {
    let total = lines.unsigned_abs() as i32;
    if total == 0 {
        return Vec::new();
    }
    let sign = lines.signum();
    let parts = total.min(5) as usize;
    let weights = [0.34, 0.26, 0.19, 0.13, 0.08];
    let used: f64 = weights[..parts].iter().sum();
    let mut out: Vec<i32> = weights[..parts].iter().map(|w| ((total as f64) * w / used).floor().max(1.0) as i32).collect();
    let mut left = total - out.iter().sum::<i32>();
    let mut i = 0;
    while left != 0 {
        let k = i % parts;
        if left > 0 {
            out[k] += 1;
            left -= 1;
        } else if out[k] > 1 {
            out[k] -= 1;
            left += 1;
        }
        i += 1;
    }
    out.into_iter().map(|n| n * sign).collect()
}

/// The shared vectors, as `cursor-motion.test.ts` reads them.
pub const VECTORS: &str = include_str!("motion_vectors.json");

#[cfg(test)]
mod tests {
    use super::*;

    fn dist(a: (f64, f64), b: (f64, f64)) -> f64 {
        ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt()
    }

    #[test]
    fn motion_time_follows_fitts_law() {
        let hop = fitts_ms(60.0, 30.0, Speed::Balanced);
        assert!((90.0..=140.0).contains(&hop), "a short hop: {hop:.0} ms");
        let across = fitts_ms(1500.0, 24.0, Speed::Balanced);
        assert!((250.0..=350.0).contains(&across), "across the screen: {across:.0} ms");
        assert!(fitts_ms(800.0, 8.0, Speed::Balanced) > fitts_ms(800.0, 200.0, Speed::Balanced), "a small target takes longer");
        assert!(fitts_ms(800.0, 24.0, Speed::Fast) < fitts_ms(800.0, 24.0, Speed::Balanced));
        assert!(fitts_ms(800.0, 24.0, Speed::Deliberate) > fitts_ms(800.0, 24.0, Speed::Balanced));
        assert_eq!(fitts_ms(0.0, 24.0, Speed::Balanced), 0.0);
        assert_eq!(fitts_ms(100.0, f64::NAN, Speed::Balanced), fitts_ms(100.0, DEFAULT_WIDTH, Speed::Balanced));
        assert_eq!(Speed::parse("fast"), Speed::Fast);
        assert_eq!(Speed::parse("anything"), Speed::Balanced);
    }

    #[test]
    fn motion_starts_where_it_is_and_ends_exactly_on_the_target() {
        for (from, to) in [((100.0, 700.0), (1300.0, 120.0)), ((10.0, 10.0), (40.0, 18.5)), ((500.0, 500.0), (502.0, 500.0))] {
            let m = Move::plan(from, to, 24.0, Speed::Balanced, (0.0, 0.0));
            assert!(dist(m.at(0.0), from) < 1e-9);
            assert_eq!(m.at(m.ms), to, "exact, never rounded");
            assert_eq!(m.at(m.ms + 50.0), to);
        }
    }

    #[test]
    fn motion_a_long_move_overshoots_a_little_and_settles() {
        let (from, to) = ((0.0, 400.0), (1400.0, 400.0));
        let m = Move::plan(from, to, 24.0, Speed::Balanced, (0.0, 0.0));
        let furthest = (0..=1000).map(|i| m.at(m.ms * i as f64 / 1000.0).0).fold(f64::MIN, f64::max);
        let past = furthest - to.0;
        assert!((1.0..=3.0 + 1e-9).contains(&past), "past the target by {past:.2} points");
        let short = Move::plan((0.0, 0.0), (200.0, 0.0), 24.0, Speed::Balanced, (0.0, 0.0));
        let furthest = (0..=1000).map(|i| short.at(short.ms * i as f64 / 1000.0).0).fold(f64::MIN, f64::max);
        assert!(furthest <= 200.0 + 1e-9, "a short move never overshoots");
    }

    #[test]
    fn motion_never_jumps_at_120_hz() {
        let m = Move::plan((20.0, 900.0), (1700.0, 30.0), 24.0, Speed::Balanced, (0.0, 0.0));
        let frame = 1000.0 / 120.0;
        let mut last = m.from;
        let mut biggest: f64 = 0.0;
        let mut t = frame;
        while t < m.ms + frame {
            let p = m.at(t);
            biggest = biggest.max(dist(p, last));
            last = p;
            t += frame;
        }
        assert!(biggest < 0.12 * dist(m.from, m.to), "the biggest step is {biggest:.0} points");
    }

    #[test]
    fn motion_a_new_target_mid_move_keeps_the_speed_it_has() {
        let first = Move::plan((0.0, 0.0), (800.0, 0.0), 24.0, Speed::Balanced, (0.0, 0.0));
        let mid = first.ms / 2.0;
        let (here, speed) = (first.at(mid), first.velocity(mid));
        assert!(speed.0 > 1.0, "it was moving fast: {speed:?}");
        let next = Move::plan(here, (400.0, 500.0), 24.0, Speed::Balanced, speed);
        assert!(dist(next.at(0.0), here) < 1e-9, "no jump");
        let v = next.velocity(0.5);
        assert!((v.0 - speed.0).abs() < 0.25 * speed.0, "no stop: {v:?} against {speed:?}");
        assert_eq!(next.at(next.ms), (400.0, 500.0));
    }

    #[test]
    fn motion_a_scroll_is_a_flick_that_adds_up() {
        assert_eq!(momentum(0), Vec::<i32>::new());
        assert_eq!(momentum(1), vec![1]);
        for n in [2, 3, 5, 7, 12, 50, -9] {
            let parts = momentum(n);
            assert_eq!(parts.iter().sum::<i32>(), n, "{n}: {parts:?}");
            assert!(parts.windows(2).all(|w| w[0].abs() >= w[1].abs()), "it eases off: {parts:?}");
            assert!(parts.iter().all(|p| p.signum() == n.signum()));
        }
    }

    /// The vectors cursor-motion.test.ts checks too.
    #[test]
    fn motion_shared_vectors_hold() {
        let text = VECTORS;
        let cases: Vec<&str> = text.split("\"name\"").skip(1).collect();
        assert!(cases.len() >= 4, "the vectors file holds the moves");
        // A small reader for this one file's shape, so the crate needs no JSON library.
        let numbers = |s: &str| -> Vec<f64> {
            s.split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-' || c == 'e')).filter(|p| !p.is_empty() && *p != "-" && *p != "e").filter_map(|p| p.parse().ok()).collect()
        };
        for case in cases {
            let body = case.split("\"samples\"").collect::<Vec<_>>();
            let head = numbers(body[0]);
            // from x y, to x y, width, carry x y
            let (from, to, width, carry0) = ((head[0], head[1]), (head[2], head[3]), head[4], (head[5], head[6]));
            let d = ((to.0 - from.0).powi(2) + (to.1 - from.1).powi(2)).sqrt();
            let ms_expected = head[7];
            assert!((fitts_ms(d, width, Speed::Balanced) - ms_expected).abs() < 1e-6, "ms");
            for sample in numbers(body[1]).chunks(3) {
                let (t, x, y) = (sample[0], sample[1], sample[2]);
                let p = point(from, to, t, carry0);
                assert!((p.0 - x).abs() < 1e-6 && (p.1 - y).abs() < 1e-6, "t {t}: {p:?} against ({x}, {y})");
            }
        }
    }

    /// Writes motion_vectors.json from this file's math (run once when the math changes, with --ignored).
    #[test]
    #[ignore]
    fn motion_write_vectors() {
        let cases = [
            ("short hop", (100.0, 100.0), (160.0, 120.0), 30.0, (0.0, 0.0)),
            ("across the screen", (40.0, 900.0), (1660.0, 60.0), 24.0, (0.0, 0.0)),
            ("leftward small target", (1200.0, 300.0), (300.0, 360.0), 8.0, (0.0, 0.0)),
            ("retarget with speed", (400.0, 0.0), (400.0, 500.0), 24.0, (300.0, 0.0)),
        ];
        let mut out = String::from("[\n");
        for (i, (name, from, to, width, carry0)) in cases.iter().enumerate() {
            let d = f64::hypot(to.0 - from.0, to.1 - from.1);
            let samples: Vec<String> = [0.0, 0.1, 0.25, 0.5, 0.75, 0.86, 0.9, 0.95, 1.0]
                .iter()
                .map(|t| {
                    let p = point(*from, *to, *t, *carry0);
                    format!("[{t}, {:.9}, {:.9}]", p.0, p.1)
                })
                .collect();
            out.push_str(&format!(
                "  {{ \"name\": \"{name}\", \"from\": [{}, {}], \"to\": [{}, {}], \"width\": {width}, \"carry\": [{}, {}], \"ms\": {:.9}, \"samples\": [{}] }}{}\n",
                from.0,
                from.1,
                to.0,
                to.1,
                carry0.0,
                carry0.1,
                fitts_ms(d, *width, Speed::Balanced),
                samples.join(", "),
                if i + 1 < cases.len() { "," } else { "" }
            ));
        }
        out.push_str("]\n");
        std::fs::write(concat!(env!("CARGO_MANIFEST_DIR"), "/src/motion_vectors.json"), out).unwrap();
    }
}
