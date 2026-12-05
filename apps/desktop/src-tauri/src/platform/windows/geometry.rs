//! Screen geometry for Windows (idea 9): work areas in physical pixels as
//! logical positions for the bubble, the indicator and the approval queue,
//! and physical points and frames in the logical space of Flow's cursor
//! overlay. Standard library only, so check 9.1 also runs these tests on the
//! build Mac.

/// Gap between the bubble's bottom edge and the taskbar, in logical pixels.
pub(crate) const BUBBLE_GAP: f64 = 8.0;
/// Gap between the indicator and the top of the work area.
pub(crate) const INDICATOR_GAP: f64 = 6.0;
/// Gap between the approval queue and the right and top edges of the work area.
pub(crate) const QUEUE_GAP: f64 = 12.0;

/// Bottom-centre of a work area given in physical pixels (left, top, right,
/// bottom), as a logical top-left corner.
pub(crate) fn work_area_bottom_centre(work: (i32, i32, i32, i32), scale: f64, width: f64, height: f64, gap: f64) -> (f64, f64) {
    let scale = if scale.is_finite() && scale > 0.0 { scale } else { 1.0 };
    let width = if width.is_finite() && width > 0.0 { width } else { 0.0 };
    let height = if height.is_finite() && height > 0.0 { height } else { 0.0 };
    let left = f64::from(work.0) / scale;
    let top = f64::from(work.1) / scale;
    let right = f64::from(work.2) / scale;
    let bottom = f64::from(work.3) / scale;
    let x = if width >= right - left { left } else { left + (right - left - width) / 2.0 };
    let y = (bottom - height - gap).max(top);
    (x, y)
}

/// A work area in physical pixels as logical (left, top, right, bottom).
fn logical(work: (i32, i32, i32, i32), scale: f64) -> (f64, f64, f64, f64) {
    let scale = if scale.is_finite() && scale > 0.0 { scale } else { 1.0 };
    (f64::from(work.0) / scale, f64::from(work.1) / scale, f64::from(work.2) / scale, f64::from(work.3) / scale)
}

fn size(value: f64) -> f64 {
    if value.is_finite() && value > 0.0 { value } else { 0.0 }
}

/// Top centre of a work area, `gap` below its top edge (below a top taskbar too).
pub(crate) fn work_area_top_centre(work: (i32, i32, i32, i32), scale: f64, width: f64, height: f64, gap: f64) -> (f64, f64) {
    let (left, top, right, bottom) = logical(work, scale);
    let (width, height) = (size(width), size(height));
    let x = if width >= right - left { left } else { left + (right - left - width) / 2.0 };
    let y = (top + gap).min((bottom - height).max(top));
    (x, y)
}

/// Along the right edge of a work area, `gap` in from the right and the top.
pub(crate) fn work_area_right_edge(work: (i32, i32, i32, i32), scale: f64, width: f64, height: f64, gap: f64) -> (f64, f64) {
    let (left, top, right, bottom) = logical(work, scale);
    let (width, height) = (size(width), size(height));
    let x = (right - width - gap).max(left);
    let y = (top + gap).min((bottom - height).max(top));
    (x, y)
}

/// Physical (left, top, right, bottom) as logical (x, y, width, height).
pub(crate) fn logical_frame(rect: (i32, i32, i32, i32), scale: f64) -> (f64, f64, f64, f64) {
    let scale = if scale.is_finite() && scale > 0.0 { scale } else { 1.0 };
    let (l, t, r, b) = (f64::from(rect.0) / scale, f64::from(rect.1) / scale, f64::from(rect.2) / scale, f64::from(rect.3) / scale);
    (l, t, (r - l).max(0.0), (b - t).max(0.0))
}

/// A frame (x, y, width, height) in physical pixels of the virtual screen, the
/// space of the see-and-act layer, the front window frame and the pointer on
/// Windows, in the logical space of a window that covers the monitor whose
/// physical top-left is `origin` and whose scale is `scale`: the space Flow's
/// cursor overlay draws in and reports its click areas in. A point is a frame
/// of size 0. Physical frames of different monitors never overlap, so a point
/// on another monitor lands outside the window (negative, or past its size)
/// and is never drawn in the wrong place on this one.
pub(crate) fn to_overlay(frame: (f64, f64, f64, f64), origin: (i32, i32), scale: f64) -> (f64, f64, f64, f64) {
    let scale = if scale.is_finite() && scale > 0.0 { scale } else { 1.0 };
    let (x, y, width, height) = frame;
    ((x - f64::from(origin.0)) / scale, (y - f64::from(origin.1)) / scale, size(width) / scale, size(height) / scale)
}

/// A frame in the logical space of the overlay that covers the monitor `from` (its physical top-left and
/// scale), in the space of the overlay that covers `to`: back to physical pixels of the virtual screen, then
/// into the other. Windows covers each monitor with an overlay of its own (W39); the see-and-act layer hands
/// every picture over in the main overlay's space (`to_overlay`), and each other overlay gets it in its own.
pub(crate) fn between_overlays(frame: (f64, f64, f64, f64), from: ((i32, i32), f64), to: ((i32, i32), f64)) -> (f64, f64, f64, f64) {
    let scale = if from.1.is_finite() && from.1 > 0.0 { from.1 } else { 1.0 };
    let (x, y, width, height) = frame;
    let physical = (x * scale + f64::from(from.0.0), y * scale + f64::from(from.0.1), size(width) * scale, size(height) * scale);
    to_overlay(physical, to.0, to.1)
}

/// Flow's cursor (a point) and its target (a frame), each through `convert`: the one conversion every picture
/// the see-and-act layer hands to an overlay goes through (`uia::win::overlay_visual` into the main overlay's
/// space, `overlay::emit_for` into another monitor's). Nothing else of the picture changes.
#[allow(clippy::type_complexity)]
pub(crate) fn convert_picture(
    cursor: Option<(f64, f64)>,
    target: Option<(f64, f64, f64, f64)>,
    convert: impl Fn((f64, f64, f64, f64)) -> (f64, f64, f64, f64),
) -> (Option<(f64, f64)>, Option<(f64, f64, f64, f64)>) {
    let cursor = cursor.map(|(x, y)| {
        let (x, y, _, _) = convert((x, y, 0.0, 0.0));
        (x, y)
    });
    (cursor, target.map(convert))
}

/// A monitor: its physical frame (left, top, right, bottom) and its scale.
pub(crate) type Monitor = ((i32, i32, i32, i32), f64);

/// The monitors other than the main one (whose physical top-left is `main`), each with its physical frame
/// (left, top, right, bottom) and scale, in a fixed order (left to right, then top to bottom), so each keeps
/// its overlay window while the set of monitors stays the same. Empty frames are left out.
pub(crate) fn other_monitors(monitors: &[Monitor], main: (i32, i32)) -> Vec<Monitor> {
    let mut others: Vec<_> = monitors.iter().copied().filter(|(r, _)| (r.0, r.1) != main && r.2 > r.0 && r.3 > r.1).collect();
    others.sort_by_key(|(r, _)| (r.0, r.1));
    others.dedup_by_key(|(r, _)| *r);
    others
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: (f64, f64, f64, f64), b: (f64, f64, f64, f64)) -> bool {
        [(a.0, b.0), (a.1, b.1), (a.2, b.2), (a.3, b.3)].iter().all(|(x, y)| (x - y).abs() < 1e-9)
    }

    #[test]
    fn a_target_on_another_monitor_lands_inside_that_monitors_overlay() {
        // The main monitor at 150 % (2880 x 1800 physical), a second one to its right at 100 % (1920 x 1080).
        let main = ((0, 0), 1.5);
        let right = ((2880, 0), 1.0);
        // A button at physical (3380, 400) on the right monitor: in the main overlay's space it is past its 1920 pixels.
        let seen_by_main = to_overlay((3380.0, 400.0, 120.0, 60.0), main.0, main.1);
        assert!(seen_by_main.0 > 1920.0, "{seen_by_main:?}");
        // The right monitor's overlay draws it at (500, 400), its true place there, with its true size.
        let there = between_overlays(seen_by_main, main, right);
        assert!(near(there, (500.0, 400.0, 120.0, 60.0)), "{there:?}");
        // A monitor to the left at 200 % and one above at 125 %: negative physical positions.
        let left = ((-3840, 0), 2.0);
        let on_left = to_overlay((-1920.0, 1080.0, 0.0, 0.0), main.0, main.1);
        let there = between_overlays(on_left, main, left);
        assert!(near(there, (960.0, 540.0, 0.0, 0.0)), "{there:?}");
        let above = ((0, -1440), 1.25);
        let up = to_overlay((1280.0, -720.0, 250.0, 125.0), main.0, main.1);
        let there = between_overlays(up, main, above);
        assert!(near(there, (1024.0, 576.0, 200.0, 100.0)), "{there:?}");
        // From the main overlay to itself nothing moves, and a target on the main monitor is outside the others.
        assert!(near(between_overlays((10.0, 20.0, 30.0, 40.0), main, main), (10.0, 20.0, 30.0, 40.0)));
        let mine = to_overlay((100.0, 100.0, 0.0, 0.0), main.0, main.1);
        assert!(between_overlays(mine, main, right).0 < 0.0);
        // A broken scale counts as 100 % on both sides.
        assert_eq!(between_overlays((5.0, 6.0, -1.0, 2.0), ((0, 0), f64::NAN), ((0, 0), 0.0)), (5.0, 6.0, 0.0, 2.0));
    }

    #[test]
    fn every_picture_goes_through_the_conversion_cursor_and_target_alike() {
        // The main monitor at 150 %: a click at physical (1500, 900) on a button of 300 x 150 physical pixels.
        let to_main = |frame| to_overlay(frame, (0, 0), 1.5);
        let (cursor, target) = convert_picture(Some((1500.0, 900.0)), Some((1500.0, 900.0, 300.0, 150.0)), to_main);
        assert_eq!(cursor, Some((1000.0, 600.0)), "the cursor lands on the button, not 1.5 times further out");
        assert_eq!(target, Some((1000.0, 600.0, 200.0, 100.0)));
        // The cursor is a point: whatever the conversion does to a size, it keeps only the position.
        let (cursor, _) = convert_picture(Some((4.0, 2.0)), None, |(x, y, w, h)| (x + w + 1.0, y + h + 1.0, 99.0, 99.0));
        assert_eq!(cursor, Some((5.0, 3.0)));
        // No cursor and no target stay none.
        assert_eq!(convert_picture(None, None, to_main), (None, None));
        // On to another monitor's overlay: the same picture, in that monitor's own pixels.
        let main = ((0, 0), 1.5);
        let right = ((2880, 0), 1.0);
        let (cursor, target) = convert_picture(Some((2253.0, 100.0)), Some((2253.0, 100.0, 10.0, 10.0)), |f| between_overlays(f, main, right));
        let (cx, cy) = cursor.unwrap();
        assert!((cx - 499.5).abs() < 1e-9 && (cy - 150.0).abs() < 1e-9, "{cursor:?}");
        assert!(near(target.unwrap(), (499.5, 150.0, 15.0, 15.0)), "{target:?}");
    }

    #[test]
    fn each_other_monitor_gets_one_overlay_in_a_fixed_order() {
        let main = ((0, 0, 2880, 1800), 1.5);
        let right = ((2880, 0, 4800, 1080), 1.0);
        let left = ((-3840, 0, 0, 2160), 2.0);
        let above = ((0, -1440, 3200, 0), 1.25);
        let empty = ((5000, 0, 5000, 100), 1.0);
        let others = other_monitors(&[right, main, above, left, empty, right], (0, 0));
        assert_eq!(others, vec![left, above, right], "the main one, an empty frame and a repeat are left out");
        assert_eq!(other_monitors(&[main], (0, 0)), vec![]);
        assert_eq!(other_monitors(&[], (0, 0)), vec![]);
    }

    /// A point (a frame of size 0) in the overlay's space.
    fn point(x: f64, y: f64, origin: (i32, i32), scale: f64) -> (f64, f64) {
        let (x, y, _, _) = to_overlay((x, y, 0.0, 0.0), origin, scale);
        (x, y)
    }

    /// Inside an overlay of `size` logical pixels.
    fn inside((x, y): (f64, f64), size: (f64, f64)) -> bool {
        x >= 0.0 && y >= 0.0 && x < size.0 && y < size.1
    }

    #[test]
    fn overlay_space_on_the_main_monitor_at_each_scale() {
        // 100 %: physical and logical agree.
        assert_eq!(point(500.0, 300.0, (0, 0), 1.0), (500.0, 300.0));
        assert_eq!(to_overlay((100.0, 50.0, 800.0, 600.0), (0, 0), 1.0), (100.0, 50.0, 800.0, 600.0));
        // 125 %.
        assert_eq!(point(1250.0, 625.0, (0, 0), 1.25), (1000.0, 500.0));
        assert_eq!(to_overlay((125.0, 250.0, 1000.0, 500.0), (0, 0), 1.25), (100.0, 200.0, 800.0, 400.0));
        // 150 %, the laptop of the review: a target at physical (1500, 900) is
        // drawn at (1000, 600), not 1.5 times further out.
        assert_eq!(point(1500.0, 900.0, (0, 0), 1.5), (1000.0, 600.0));
        assert_eq!(to_overlay((300.0, 150.0, 1500.0, 1200.0), (0, 0), 1.5), (200.0, 100.0, 1000.0, 800.0));
        // 200 %.
        assert_eq!(point(3000.0, 1000.0, (0, 0), 2.0), (1500.0, 500.0));
        assert_eq!(to_overlay((40.0, 60.0, 200.0, 100.0), (0, 0), 2.0), (20.0, 30.0, 100.0, 50.0));
    }

    #[test]
    fn overlay_space_with_a_monitor_to_the_left() {
        // The main monitor at 150 % (2880 x 1800 physical, 1920 x 1200 logical),
        // a second one to its left at 100 %: its physical x is negative.
        let overlay = (1920.0, 1200.0);
        let on_left = point(-960.0, 540.0, (0, 0), 1.5);
        assert!(!inside(on_left, overlay), "a target on the left monitor is not drawn on the main one: {on_left:?}");
        assert!(inside(point(1.0, 1.0, (0, 0), 1.5), overlay));
        // An overlay that covers the left monitor itself (origin -3840 at 200 %).
        assert_eq!(point(-1920.0, 1080.0, (-3840, 0), 2.0), (960.0, 540.0));
        assert_eq!(to_overlay((-3840.0, 0.0, 3840.0, 2160.0), (-3840, 0), 2.0), (0.0, 0.0, 1920.0, 1080.0));
        // Seen from there, the main monitor starts past its right edge.
        assert!(!inside(point(0.0, 10.0, (-3840, 0), 2.0), overlay));
    }

    #[test]
    fn overlay_space_with_a_monitor_above() {
        // A monitor above the main one at 125 %: its physical y is negative.
        assert_eq!(point(1280.0, -720.0, (0, -1440), 1.25), (1024.0, 576.0));
        assert_eq!(to_overlay((0.0, -1440.0, 3200.0, 1440.0), (0, -1440), 1.25), (0.0, 0.0, 2560.0, 1152.0));
        // Seen from the main monitor at 100 %, a target up there is above the overlay.
        let above = point(400.0, -300.0, (0, 0), 1.0);
        assert!(!inside(above, (1920.0, 1080.0)), "{above:?}");
        // A point just right of a 150 % main monitor (2880 wide) is past its 1920 logical pixels.
        assert!(!inside(point(2880.0, 10.0, (0, 0), 1.5), (1920.0, 1200.0)));
        assert!(inside(point(2879.0, 10.0, (0, 0), 1.5), (1920.0, 1200.0)));
    }

    #[test]
    fn overlay_space_survives_bad_input() {
        // An unknown scale counts as 100 %; negative or unknown sizes as 0.
        assert_eq!(to_overlay((10.0, 20.0, 30.0, 40.0), (0, 0), 0.0), (10.0, 20.0, 30.0, 40.0));
        assert_eq!(to_overlay((10.0, 20.0, -5.0, f64::NAN), (0, 0), f64::NAN), (10.0, 20.0, 0.0, 0.0));
    }

    #[test]
    fn frames_in_logical_pixels() {
        assert_eq!(logical_frame((100, 50, 1100, 850), 1.0), (100.0, 50.0, 1000.0, 800.0));
        assert_eq!(logical_frame((300, 150, 1800, 1350), 1.5), (200.0, 100.0, 1000.0, 800.0));
        assert_eq!(logical_frame((10, 10, 5, 5), 0.0), (10.0, 10.0, 0.0, 0.0));
    }

    #[test]
    fn indicator_sits_top_centre_below_a_top_taskbar() {
        // 1920x1080 at 100 %, taskbar at the bottom.
        assert_eq!(work_area_top_centre((0, 0, 1920, 1032), 1.0, 200.0, 40.0, INDICATOR_GAP), (860.0, 6.0));
        // Taskbar at the top: the work area starts at 48.
        assert_eq!(work_area_top_centre((0, 48, 1920, 1080), 1.0, 200.0, 40.0, INDICATOR_GAP), (860.0, 54.0));
        // 150 % on a second monitor to the right.
        let (x, y) = work_area_top_centre((1920, 0, 4800, 1560), 1.5, 200.0, 40.0, INDICATOR_GAP);
        assert!((x - 2140.0).abs() < 1e-9 && (y - 6.0).abs() < 1e-9);
    }

    #[test]
    fn queue_sits_along_the_right_edge() {
        assert_eq!(work_area_right_edge((0, 0, 1920, 1032), 1.0, 360.0, 600.0, QUEUE_GAP), (1548.0, 12.0));
        // Taskbar on the right: the work area ends at 1872.
        assert_eq!(work_area_right_edge((0, 0, 1872, 1080), 1.0, 360.0, 600.0, QUEUE_GAP), (1500.0, 12.0));
        // Taller than the screen: pinned to the top, never off screen to the left.
        assert_eq!(work_area_right_edge((0, 0, 300, 400), 1.0, 360.0, 600.0, QUEUE_GAP), (0.0, 0.0));
    }

    #[test]
    fn bottom_centre_at_100_percent() {
        // 1920x1080 with a 48 px taskbar at the bottom.
        let (x, y) = work_area_bottom_centre((0, 0, 1920, 1032), 1.0, 200.0, 50.0, 8.0);
        assert_eq!((x, y), (860.0, 974.0));
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn bottom_centre_at_150_percent_on_a_second_monitor() {
        // Second monitor to the right: physical 2560..5440, work area height 2088.
        let (x, y) = work_area_bottom_centre((2560, 0, 5440, 2088), 1.5, 300.0, 60.0, 8.0);
        assert!(close(x, 2560.0 / 1.5 + (1920.0 - 300.0) / 2.0), "x = {x}");
        assert!(close(y, 2088.0 / 1.5 - 60.0 - 8.0), "y = {y}");
    }

    #[test]
    fn degenerate_inputs_stay_on_screen() {
        let (x, y) = work_area_bottom_centre((0, 0, 100, 100), f64::NAN, 500.0, 500.0, 8.0);
        assert_eq!((x, y), (0.0, 0.0));
        let (x, _) = work_area_bottom_centre((0, 0, 100, 100), 0.0, -5.0, 10.0, 0.0);
        assert_eq!(x, 50.0);
    }
}
