//! `flowship --layers`: what the window server shows, front to back, and
//! whether FlowShip's overlays are on screen and above every other app.
//!
//! It runs in its own short process and exits before the app starts, so the
//! running FlowShip is not touched: it reads the window list (owner, level,
//! bounds; no titles, no permission needed) and the app in front, prints
//! them, and exits 0 when every FlowShip overlay on screen is at the overlay
//! level and no other app's window is ordered above one of them where they
//! overlap, 1 otherwise. `--layers <seconds>` samples every 40 ms for that
//! long first, to catch a moment (a Space switch, an app entering full
//! screen) when an overlay drops behind or leaves the screen.

use crate::platform::WindowRow;
use std::fmt::Write as _;
use std::time::{Duration, Instant};

/// How often `--layers <seconds>` reads the list.
const SAMPLE: Duration = Duration::from_millis(40);
/// The longest `--layers <seconds>` runs.
const MAX_WATCH: f64 = 60.0;
/// The most rows printed.
const MAX_ROWS: usize = 40;
/// The most bad samples printed.
const MAX_BAD: usize = 8;

/// `--layers` alone: one reading. `--layers <seconds>`: sample that long first.
/// None when the arguments do not ask for the layers.
pub fn parse(args: &[String]) -> Option<Option<f64>> {
    let at = args.iter().position(|a| a == "--layers")?;
    let seconds = args.get(at + 1).and_then(|s| s.parse::<f64>().ok()).filter(|s| s.is_finite() && *s > 0.0).map(|s| s.min(MAX_WATCH));
    Some(seconds)
}

/// Prints the layers when the arguments ask for them, and returns the exit code.
pub fn from_args(args: &[String]) -> Option<i32> {
    let watch = parse(args)?;
    if !cfg!(target_os = "macos") {
        println!("--layers reads the macOS window server; this is not a Mac.");
        return Some(2);
    }
    let app = crate::brand::app_name();
    #[cfg(target_os = "macos")]
    let level = crate::platform::OVERLAY_LEVEL;
    #[cfg(not(target_os = "macos"))]
    let level = 0;
    let display = crate::platform::main_display().unwrap_or_default();
    let mut ok = true;
    if let Some(seconds) = watch {
        let (text, good) = watch_samples(seconds, app, level);
        print!("{text}");
        ok &= good;
    }
    let rows = crate::platform::window_list(true);
    let every = crate::platform::window_list(false);
    let (text, good) = report(&rows, &every, crate::platform::front_app(), app, level, display);
    print!("{text}");
    ok &= good;
    Some(if ok { 0 } else { 1 })
}

/// What one reading says about FlowShip's overlays.
#[derive(Debug, Default, PartialEq)]
pub struct Judgement {
    /// Indexes (front to back) of FlowShip's overlays on screen.
    pub ours: Vec<usize>,
    /// (another app's window, the FlowShip overlay it is ordered above), where they overlap.
    pub covered: Vec<(usize, usize)>,
    /// FlowShip overlays at another level than the overlay level.
    pub wrong_level: Vec<usize>,
}

impl Judgement {
    pub fn good(&self) -> bool {
        !self.ours.is_empty() && self.covered.is_empty() && self.wrong_level.is_empty()
    }
}

/// An overlay is a window of the app above the normal level (the settings
/// window and setup sit at 0). A window of another app counts against it
/// when it is ordered in front of it, overlaps it, is not see-through, and
/// sits at the overlay level or below; windows the system keeps higher on
/// purpose (tooltips, the screen saver, the lock screen) do not count.
pub fn judge(rows: &[WindowRow], app: &str, level: i64) -> Judgement {
    let mut judgement = Judgement::default();
    for (j, ours) in rows.iter().enumerate() {
        if ours.owner != app || ours.layer <= 0 {
            continue;
        }
        judgement.ours.push(j);
        if ours.layer != level {
            judgement.wrong_level.push(j);
        }
        for (i, other) in rows[..j].iter().enumerate() {
            if other.owner != app && other.layer <= level && other.alpha > 0.0 && overlaps(other, ours) {
                judgement.covered.push((i, j));
            }
        }
    }
    judgement
}

fn overlaps(a: &WindowRow, b: &WindowRow) -> bool {
    a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height
}

/// Which surface a FlowShip window is, from where it sits on the main display.
pub fn surface_of(row: &WindowRow, display: (f64, f64, f64, f64)) -> &'static str {
    let (dx, dy, dw, dh) = display;
    let centre = (row.x + row.width / 2.0 - (dx + dw / 2.0)).abs() <= 2.0;
    if row.layer <= 0 {
        "normal-level window (settings, setup or a hidden helper)"
    } else if row.width >= dw - 1.0 && row.height >= dh - 1.0 {
        "agent overlay (ring, Flow's cursor, companion)"
    } else if centre && row.y <= dy + 1.0 {
        "notch"
    } else if row.x + row.width >= dx + dw - 40.0 && row.y < dy + dh / 2.0 {
        "approval queue"
    } else if centre && row.y > dy + dh / 2.0 {
        "dictation bubble"
    } else {
        "overlay"
    }
}

fn row_line(out: &mut String, index: usize, row: &WindowRow, app: &str, display: (f64, f64, f64, f64)) {
    let what = if row.owner == app { format!("  <- {}", surface_of(row, display)) } else { String::new() };
    let _ = writeln!(out, "{index:>3}  {:>6}  {:<24} {:>6}  {:>6.0} {:>6.0} {:>6.0} {:>6.0}{what}", row.layer, truncate(&row.owner, 24), row.pid, row.x, row.y, row.width, row.height);
}

fn truncate(text: &str, chars: usize) -> String {
    text.chars().take(chars).collect()
}

/// The printed reading and whether it passes.
pub fn report(rows: &[WindowRow], every: &[WindowRow], front: Option<(String, i32)>, app: &str, level: i64, display: (f64, f64, f64, f64)) -> (String, bool) {
    let mut out = String::new();
    let judgement = judge(rows, app, level);
    let _ = writeln!(out, "Windows on screen in this Space, front to back (level, app, pid, x, y, width, height in points):");
    for (i, row) in rows.iter().enumerate().filter(|(_, r)| r.layer >= 0).take(MAX_ROWS) {
        row_line(&mut out, i, row, app, display);
    }
    let _ = writeln!(out);
    let _ = writeln!(out, "Every {app} window, shown or hidden:");
    let mine: Vec<&WindowRow> = every.iter().filter(|r| r.owner == app).collect();
    if mine.is_empty() {
        let _ = writeln!(out, "  none: {app} is not running");
    }
    for row in &mine {
        let _ = writeln!(out, "  window {:>6}  level {:>4}  {:<8}  {}", row.number, row.layer, if row.on_screen { "on screen" } else { "hidden" }, surface_of(row, display));
    }
    let _ = writeln!(out);
    match &front {
        Some((name, pid)) => {
            let _ = writeln!(out, "Frontmost app: {name} (pid {pid}). {app} active: {}.", if name == app { "yes" } else { "no" });
        }
        None => {
            let _ = writeln!(out, "Frontmost app: unknown.");
        }
    }
    let _ = writeln!(out, "{app} overlays on screen: {}. Overlay level: {level}.", judgement.ours.len());
    for &j in &judgement.wrong_level {
        let _ = writeln!(out, "  row {j} is at level {}, not {level}.", rows[j].layer);
    }
    for &(i, j) in &judgement.covered {
        let _ = writeln!(out, "  row {i} ({}, level {}) is ordered above row {j} ({}).", rows[i].owner, rows[i].layer, surface_of(&rows[j], display));
    }
    if judgement.ours.is_empty() {
        let _ = writeln!(out, "  no {app} overlay is on screen in this Space.");
    }
    let good = judgement.good();
    let _ = writeln!(out, "Result: {}", if good { "PASS, every overlay on screen is above every other app's window" } else { "FAIL" });
    (out, good)
}

/// Samples the list for `seconds` and says whether any overlay left the
/// screen or had another app's window ordered above it at any moment.
fn watch_samples(seconds: f64, app: &str, level: i64) -> (String, bool) {
    let start = Instant::now();
    let end = start + Duration::from_secs_f64(seconds);
    let mut samples: Vec<(u128, Vec<WindowRow>)> = Vec::new();
    while Instant::now() < end {
        samples.push((start.elapsed().as_millis(), crate::platform::window_list(true)));
        std::thread::sleep(SAMPLE);
    }
    summarize(&samples, app, level)
}

/// The watch's summary from its samples (milliseconds since the start, rows).
pub fn summarize(samples: &[(u128, Vec<WindowRow>)], app: &str, level: i64) -> (String, bool) {
    let mut out = String::new();
    let counts: Vec<usize> = samples.iter().map(|(_, rows)| judge(rows, app, level).ours.len()).collect();
    let expected = counts.first().copied().unwrap_or(0);
    let mut bad = Vec::new();
    for ((at, rows), count) in samples.iter().zip(&counts) {
        let judgement = judge(rows, app, level);
        if *count < expected || !judgement.covered.is_empty() || !judgement.wrong_level.is_empty() {
            let above: Vec<String> = judgement.covered.iter().map(|&(i, _)| format!("{} at level {}", rows[i].owner, rows[i].layer)).collect();
            bad.push(format!("  at {at} ms: {count} overlays on screen (first sample: {expected}){}", if above.is_empty() { String::new() } else { format!("; above them: {}", above.join(", ")) }));
        }
    }
    let span = samples.last().map(|(at, _)| *at).unwrap_or(0);
    let _ = writeln!(out, "Watched for {span} ms, {} samples, one every {} ms.", samples.len(), SAMPLE.as_millis());
    let _ = writeln!(out, "{app} overlays on screen per sample: {} to {}.", counts.iter().min().unwrap_or(&0), counts.iter().max().unwrap_or(&0));
    let _ = writeln!(out, "Samples where an overlay was missing or another app's window was ordered above one: {}.", bad.len());
    for line in bad.iter().take(MAX_BAD) {
        let _ = writeln!(out, "{line}");
    }
    if bad.len() > MAX_BAD {
        let _ = writeln!(out, "  and {} more.", bad.len() - MAX_BAD);
    }
    let _ = writeln!(out);
    (out, expected > 0 && bad.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    const DISPLAY: (f64, f64, f64, f64) = (0.0, 0.0, 1512.0, 982.0);

    fn row(owner: &str, layer: i64, x: f64, y: f64, width: f64, height: f64) -> WindowRow {
        WindowRow { owner: owner.into(), layer, alpha: 1.0, on_screen: true, x, y, width, height, ..Default::default() }
    }

    #[test]
    fn the_command_line() {
        let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(parse(&args(&["flowship"])), None);
        assert_eq!(parse(&args(&["flowship", "--layers"])), Some(None));
        assert_eq!(parse(&args(&["flowship", "--layers", "3"])), Some(Some(3.0)));
        assert_eq!(parse(&args(&["flowship", "--layers", "600"])), Some(Some(MAX_WATCH)));
        assert_eq!(parse(&args(&["flowship", "--layers", "-1"])), Some(None));
    }

    #[test]
    fn overlays_above_a_full_screen_app_pass() {
        let rows = vec![
            row("FlowShip", 102, 0.0, 0.0, 1512.0, 982.0),
            row("FlowShip", 102, 580.0, 0.0, 352.0, 96.0),
            row("Window Server", 24, 0.0, 0.0, 1512.0, 33.0),
            row("Probe", 0, 0.0, 33.0, 1512.0, 949.0),
        ];
        let judgement = judge(&rows, "FlowShip", 102);
        assert_eq!(judgement.ours, vec![0, 1]);
        assert!(judgement.good());
        assert_eq!(surface_of(&rows[0], DISPLAY), "agent overlay (ring, Flow's cursor, companion)");
        assert_eq!(surface_of(&rows[1], DISPLAY), "notch");
        let (text, good) = report(&rows, &rows, Some(("Probe".into(), 7)), "FlowShip", 102, DISPLAY);
        assert!(good, "{text}");
        assert!(text.contains("FlowShip active: no."));
        assert!(text.contains("Result: PASS"));
    }

    #[test]
    fn another_window_ordered_above_an_overlay_fails() {
        // What the window server lists while an app zooms into full screen: its window first, at level 0.
        let rows = vec![row("Probe", 0, 0.0, 0.0, 1512.0, 982.0), row("FlowShip", 102, 580.0, 0.0, 352.0, 96.0)];
        let judgement = judge(&rows, "FlowShip", 102);
        assert_eq!(judgement.covered, vec![(0, 1)]);
        assert!(!judgement.good());
        // A window above that does not overlap, is see-through, or is kept higher on purpose does not count.
        let rows = vec![
            row("Elsewhere", 0, 0.0, 500.0, 100.0, 100.0),
            WindowRow { alpha: 0.0, ..row("Clear", 0, 0.0, 0.0, 1512.0, 982.0) },
            row("Tooltip", 103, 600.0, 10.0, 90.0, 20.0),
            row("FlowShip", 102, 580.0, 0.0, 352.0, 96.0),
        ];
        assert!(judge(&rows, "FlowShip", 102).good());
    }

    #[test]
    fn an_overlay_at_the_wrong_level_or_none_on_screen_fails() {
        let rows = vec![row("FlowShip", 25, 580.0, 0.0, 352.0, 96.0)];
        assert_eq!(judge(&rows, "FlowShip", 102).wrong_level, vec![0]);
        // The settings window alone is not an overlay.
        let rows = vec![row("FlowShip", 0, 100.0, 100.0, 800.0, 600.0)];
        assert!(judge(&rows, "FlowShip", 102).ours.is_empty());
        assert!(!judge(&rows, "FlowShip", 102).good());
    }

    #[test]
    fn the_surfaces_by_where_they_sit() {
        assert_eq!(surface_of(&row("FlowShip", 102, 656.0, 856.0, 200.0, 48.0), DISPLAY), "dictation bubble");
        assert_eq!(surface_of(&row("FlowShip", 102, 1132.0, 41.0, 360.0, 200.0), DISPLAY), "approval queue");
        assert_eq!(surface_of(&row("FlowShip", 0, 100.0, 100.0, 800.0, 600.0), DISPLAY), "normal-level window (settings, setup or a hidden helper)");
    }

    #[test]
    fn the_watch_counts_a_moment_an_overlay_dropped_or_left() {
        let up = vec![row("FlowShip", 102, 580.0, 0.0, 352.0, 96.0), row("Probe", 0, 0.0, 33.0, 1512.0, 949.0)];
        let behind = vec![row("Probe", 0, 0.0, 0.0, 1512.0, 982.0), row("FlowShip", 102, 580.0, 0.0, 352.0, 96.0)];
        let gone = vec![row("Probe", 0, 0.0, 33.0, 1512.0, 949.0)];
        let (text, good) = summarize(&[(0, up.clone()), (40, up.clone())], "FlowShip", 102);
        assert!(good, "{text}");
        let (text, good) = summarize(&[(0, up.clone()), (40, behind), (80, gone), (120, up)], "FlowShip", 102);
        assert!(!good);
        assert!(text.contains("ordered above one: 2."), "{text}");
        assert!(text.contains("at 40 ms: 1 overlays on screen (first sample: 1); above them: Probe at level 0"), "{text}");
        assert!(text.contains("at 80 ms: 0 overlays on screen (first sample: 1)"), "{text}");
    }
}
