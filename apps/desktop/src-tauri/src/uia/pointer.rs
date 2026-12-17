//! Flow's own pointer: click, drag, scroll and hover at a point on screen, for
//! anything the accessibility tree does not reach (a canvas, a game, a map, a
//! custom control). Every point is judged like an element action: Flow asks
//! the system which element is under it and `ui_risk` judges a press (or a
//! scroll) of that element, the same rules, the same questions. A drag is
//! judged at both ends, so dropping onto the Trash counts as a delete.
//!
//! In Watch mode the real pointer moves along a short eased path and the
//! events go in at the HID level, the way a person's would; Flow's cursor
//! sprite glides to the same spot. In Ghost mode nothing moves: the events go
//! to the target app only (`CGEventPostToPid`), and the user's pointer stays
//! where it is. Every event carries FlowShip's tag, so the input watch never
//! takes Flow's clicks for the user's.

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Right,
    Middle,
}

impl Button {
    pub fn parse(s: &str) -> Option<Button> {
        match s.trim() {
            "" | "left" => Some(Button::Left),
            "right" => Some(Button::Right),
            "middle" => Some(Button::Middle),
            _ => None,
        }
    }
}

/// One pointer action, in screen points.
#[derive(Clone, Debug, PartialEq)]
pub enum PointerAct {
    Click { at: (f64, f64), button: Button, count: u8 },
    Drag { from: (f64, f64), to: (f64, f64) },
    Scroll { at: (f64, f64), dx: i32, dy: i32 },
    Hover { at: (f64, f64) },
}

impl PointerAct {
    /// The points that are judged: both ends of a drag, else the one point.
    pub fn spots(&self) -> Vec<(f64, f64)> {
        match self {
            PointerAct::Click { at, .. } | PointerAct::Scroll { at, .. } | PointerAct::Hover { at } => vec![*at],
            PointerAct::Drag { from, to } => vec![*from, *to],
        }
    }

    /// Where Flow's cursor ends.
    pub fn end(&self) -> (f64, f64) {
        match self {
            PointerAct::Click { at, .. } | PointerAct::Scroll { at, .. } | PointerAct::Hover { at } => *at,
            PointerAct::Drag { to, .. } => *to,
        }
    }

    /// The kind `ui_risk::UiKind::parse` takes (a scroll is judged like an element scroll).
    pub fn kind(&self) -> &'static str {
        match self {
            PointerAct::Scroll { .. } => "scroll",
            _ => "press",
        }
    }

    /// The action word the judgment reads: a right click or a hover only opens a menu or shows something.
    pub fn action(&self) -> &'static str {
        match self {
            PointerAct::Click { button: Button::Right, .. } | PointerAct::Hover { .. } => "show_menu",
            _ => "",
        }
    }

    fn verb(&self) -> &'static str {
        match self {
            PointerAct::Click { button: Button::Right, .. } => "Right-clicked",
            PointerAct::Click { count: 2, .. } => "Double-clicked",
            PointerAct::Click { count: 3.., .. } => "Triple-clicked",
            PointerAct::Click { .. } => "Clicked",
            PointerAct::Drag { .. } => "Dragged",
            PointerAct::Scroll { .. } => "Scrolled",
            PointerAct::Hover { .. } => "Moved the pointer over",
        }
    }
}

/// What the platform posts, one event at a time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PointerEvent {
    Move { at: (f64, f64) },
    Down { at: (f64, f64), button: Button, count: u8 },
    Up { at: (f64, f64), button: Button, count: u8 },
    Dragged { at: (f64, f64), button: Button },
    Scroll { at: (f64, f64), dx: i32, dy: i32 },
}

impl PointerEvent {
    /// How long Flow waits after posting this event: apps need a beat to see a press before a drag
    /// starts, and two clicks of a double click must be close; a move needs only a frame.
    pub fn pause_after(&self) -> Duration {
        match self {
            PointerEvent::Move { .. } | PointerEvent::Dragged { .. } => Duration::from_millis(8),
            PointerEvent::Down { .. } => Duration::from_millis(30),
            PointerEvent::Up { .. } => Duration::from_millis(40),
            PointerEvent::Scroll { .. } => Duration::ZERO,
        }
    }
}

/// An eased path from `from` to `to` (both screen points): one step every 40 points,
/// 3 to 14 steps, slow at both ends; `from` is left out, and the last point is `to`.
pub fn glide(from: (f64, f64), to: (f64, f64)) -> Vec<(f64, f64)> {
    let distance = ((to.0 - from.0).powi(2) + (to.1 - from.1).powi(2)).sqrt();
    if distance < 1.0 {
        return vec![to];
    }
    let steps = ((distance / 40.0).ceil() as usize).clamp(3, 14);
    (1..=steps)
        .map(|i| {
            let t = i as f64 / steps as f64;
            let eased = if t < 0.5 { 2.0 * t * t } else { 1.0 - (-2.0 * t + 2.0).powi(2) / 2.0 };
            (from.0 + (to.0 - from.0) * eased, from.1 + (to.1 - from.1) * eased)
        })
        .collect()
}

/// The events for one action. `pointer`: where the real pointer is (Watch mode); `watch`: the real
/// pointer moves along the path first. In Ghost mode only the target app gets events, so a single
/// move to the spot stands in for the path.
pub fn events(act: &PointerAct, pointer: Option<(f64, f64)>, watch: bool) -> Vec<PointerEvent> {
    let approach = |to: (f64, f64)| -> Vec<PointerEvent> {
        match (watch, pointer) {
            (true, Some(from)) => glide(from, to).into_iter().map(|at| PointerEvent::Move { at }).collect(),
            _ => vec![PointerEvent::Move { at: to }],
        }
    };
    let mut out = Vec::new();
    match *act {
        PointerAct::Click { at, button, count } => {
            out.extend(approach(at));
            for n in 1..=count.clamp(1, 3) {
                out.push(PointerEvent::Down { at, button, count: n });
                out.push(PointerEvent::Up { at, button, count: n });
            }
        }
        PointerAct::Drag { from, to } => {
            out.extend(approach(from));
            out.push(PointerEvent::Down { at: from, button: Button::Left, count: 1 });
            out.extend(glide(from, to).into_iter().map(|at| PointerEvent::Dragged { at, button: Button::Left }));
            out.push(PointerEvent::Up { at: to, button: Button::Left, count: 1 });
        }
        PointerAct::Scroll { at, dx, dy } => {
            out.extend(approach(at));
            out.push(PointerEvent::Scroll { at, dx, dy });
        }
        PointerAct::Hover { at } => out.extend(approach(at)),
    }
    out
}

/// What `ui_risk` judges for one spot of a pointer action: the element under it, as an element
/// action of the same kind would be judged. `secure`: a password field has the keyboard.
pub fn target_for(act: &PointerAct, info: &Info, app: &AppRef, context: String, secure: bool) -> UiTarget {
    UiTarget {
        kind: act.kind(),
        role: info.role.clone(),
        subrole: info.subrole.clone(),
        label: label_of(info),
        context: truncate(&context, 300),
        app: app.name.clone(),
        bundle_id: app.bundle_id.clone(),
        action: act.action().to_string(),
        secure: password_like(info) || secure,
        ..UiTarget::default()
    }
}

/// "the \"Send\" button" for a spot, or the point itself.
fn spot_words(info: Option<&Info>, at: (f64, f64)) -> String {
    match info {
        Some(info) if !label_of(info).is_empty() => quoted(&label_of(info), &plain_role(&info.role, &info.subrole)),
        Some(info) => format!("a {} at {:.0}, {:.0}", plain_role(&info.role, &info.subrole), at.0, at.1),
        None => format!("the point {:.0}, {:.0}", at.0, at.1),
    }
}

impl<P: Platform> Uia<P> {
    /// What each spot of a pointer action would act on, for the judgment: the element of app `pid`
    /// under it. A spot where Flow cannot tell what is there is refused: Flow never clicks blind.
    pub fn describe_pointer(&self, act: &PointerAct, pid: i32) -> Result<Vec<UiTarget>, UiaError> {
        self.ready()?;
        let secure = self.platform.secure_input();
        act.spots()
            .into_iter()
            .map(|(x, y)| match self.platform.element_at(x, y, Some(pid)) {
                Some((handle, info, app)) => {
                    refuse_secret(&info, "click")?;
                    Ok(target_for(act, &info, &app, self.platform.context(&handle), secure))
                }
                None => Err(UiaError::NotPossible(format!(
                    "Flow cannot tell what is at {x:.0}, {y:.0} in that window, so it does not click there blind. Read the screen again, or act on an element by id."
                ))),
            })
            .collect()
    }

    /// Runs a pointer action in app `pid` under `permit` (judged on `describe_pointer`'s targets).
    pub fn pointer(&self, act: &PointerAct, pid: i32, permit: &Permit, client: Option<&str>) -> Result<Acted, UiaError> {
        let result = self.ready().and_then(|()| self.pointer_inner(act, pid, permit, client));
        let (outcome, description) = match &result {
            Ok(done) => (Outcome::Done, done.message.clone()),
            Err(e @ (UiaError::Refused(_) | UiaError::Blocked(_))) => (Outcome::Denied, format!("Blocked: {e}")),
            Err(UiaError::NeedsApproval(reason)) => (Outcome::Denied, format!("Not done without your OK: {reason}")),
            Err(UiaError::Stopped) => (Outcome::Denied, "Stopped before it finished.".to_string()),
            Err(e) => (Outcome::Failed, format!("Did not work: {}", e.logged())),
        };
        let mode = self.mode();
        log::info!("uia: ui.pointer in {} mode: {}", mode_word(mode), outcome_word(outcome));
        (self.hooks.log)(client, "ui.pointer", &format!("{description} ({} mode)", mode_name(mode)), outcome);
        result
    }

    fn pointer_inner(&self, act: &PointerAct, pid: i32, permit: &Permit, client: Option<&str>) -> Result<Acted, UiaError> {
        let stop = self.stops.load(Ordering::SeqCst);
        let ctx = run();
        let stopped = || self.stops.load(Ordering::SeqCst) != stop || ctx.stopped();
        if stopped() {
            return Err(UiaError::Stopped);
        }
        permit.check()?;
        let app = self.platform.find_app(&format!("pid:{pid}"))?;
        let watch = self.mode() == Mode::Watch;
        if watch {
            // The window comes forward, and the spot must show it: a click at the HID level lands on whatever is on top.
            self.bring_forward(&app);
            for (x, y) in act.spots() {
                if !self.platform.visible_at(x, y, pid) {
                    return Err(UiaError::NotPossible(format!("Another window covers {x:.0}, {y:.0}, so Flow did not click there. Bring {} forward or read the screen again.", app.name)));
                }
            }
        } else {
            // Ghost mode: wait while the user works in that app, as for keys.
            self.ghost_gate(&app, &stopped)?;
        }
        let first = act.spots()[0];
        let under = self.platform.element_at(first.0, first.1, Some(pid)).map(|(_, info, _)| info);
        let what = spot_words(under.as_ref(), first);
        let end = act.end();
        self.show(&format!("{} {what}", act.verb()), Some(end), None, CursorAction::Click, client, pid, LINGER);
        let pointer_at = if watch { self.platform.pointer_location() } else { None };
        for event in events(act, pointer_at, watch) {
            if stopped() {
                return Err(UiaError::Stopped);
            }
            self.platform.pointer(&event, (!watch).then_some(pid))?;
            let pause = event.pause_after();
            if !pause.is_zero() {
                std::thread::sleep(pause);
            }
        }
        let place = match act {
            PointerAct::Drag { to, .. } => format!(" to {:.0}, {:.0}", to.0, to.1),
            PointerAct::Scroll { dx, dy, .. } => format!(" by {dx}, {dy} lines"),
            _ => String::new(),
        };
        Ok(self.done(format!("{} {what}{place} in {}.", act.verb(), app.name), None))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flowship_core::permissions::{CustomRules, PermissionMode, Verdict};
    use flowship_core::ui_risk::{UiAction, UiKind, decide_ui};

    #[test]
    fn skydive_act_the_path_is_eased_and_ends_on_the_spot() {
        let path = glide((0.0, 0.0), (400.0, 0.0));
        assert_eq!(path.len(), 10, "one step every 40 points");
        assert_eq!(*path.last().unwrap(), (400.0, 0.0));
        let gaps: Vec<f64> = std::iter::once(0.0).chain(path.iter().map(|p| p.0)).collect::<Vec<_>>().windows(2).map(|w| w[1] - w[0]).collect();
        assert!(gaps[0] < gaps[4] && gaps[9] < gaps[4], "slow at both ends: {gaps:?}");
        assert_eq!(glide((5.0, 5.0), (5.2, 5.0)), vec![(5.2, 5.0)]);
        assert_eq!(glide((0.0, 0.0), (5000.0, 0.0)).len(), 14, "a long way is still quick");
    }

    #[test]
    fn skydive_act_watch_moves_the_pointer_and_ghost_never_does() {
        let click = PointerAct::Click { at: (300.0, 200.0), button: Button::Left, count: 2 };
        let watch = events(&click, Some((100.0, 200.0)), true);
        let moves = watch.iter().filter(|e| matches!(e, PointerEvent::Move { .. })).count();
        assert!(moves >= 3, "Watch glides there");
        assert_eq!(watch.iter().filter(|e| matches!(e, PointerEvent::Down { .. })).count(), 2, "a double click");
        assert!(matches!(watch.last(), Some(PointerEvent::Up { count: 2, .. })));
        let ghost = events(&click, None, false);
        assert_eq!(ghost[0], PointerEvent::Move { at: (300.0, 200.0) }, "one move to the app, no path");
        assert_eq!(ghost.len(), 5);
        let drag = events(&PointerAct::Drag { from: (10.0, 10.0), to: (210.0, 10.0) }, None, false);
        assert!(matches!(drag[1], PointerEvent::Down { at: (10.0, 10.0), .. }));
        assert!(matches!(drag.last(), Some(PointerEvent::Up { at: (210.0, 10.0), .. })));
        assert!(drag.iter().filter(|e| matches!(e, PointerEvent::Dragged { .. })).count() >= 3);
        assert_eq!(events(&PointerAct::Hover { at: (1.0, 2.0) }, None, false), vec![PointerEvent::Move { at: (1.0, 2.0) }]);
        assert_eq!(Button::parse("right"), Some(Button::Right));
        assert_eq!(Button::parse("thumb"), None);
    }

    /// Coordinate actions are judged like element actions, by the element under the point.
    #[test]
    fn skydive_act_risk_on_coordinate_actions() {
        let judge = |act: &PointerAct, role: &str, label: &str, app: &str, mode: PermissionMode| -> Verdict {
            let info = Info { role: role.into(), title: label.into(), ..Info::default() };
            let app = AppRef { name: app.into(), ..AppRef::default() };
            let t = target_for(act, &info, &app, String::new(), false);
            let action = UiAction {
                kind: UiKind::parse(t.kind).unwrap_or_default(),
                role: &t.role,
                subrole: &t.subrole,
                label: &t.label,
                context: &t.context,
                app: &t.app,
                bundle_id: &t.bundle_id,
                keys: &t.keys,
                text: &t.text,
                action: &t.action,
                secure: t.secure,
            };
            decide_ui(&action, mode, &CustomRules::default())
        };
        let click = PointerAct::Click { at: (1.0, 1.0), button: Button::Left, count: 1 };
        let right = PointerAct::Click { at: (1.0, 1.0), button: Button::Right, count: 1 };
        let hover = PointerAct::Hover { at: (1.0, 1.0) };
        let drag = PointerAct::Drag { from: (1.0, 1.0), to: (2.0, 2.0) };
        // A click on Send asks in Auto, as pressing the Send button by id does.
        assert!(matches!(judge(&click, "AXButton", "Send", "Mail", PermissionMode::Auto), Verdict::Pause(_)));
        assert!(matches!(judge(&click, "AXButton", "Next problem", "Safari", PermissionMode::Auto), Verdict::Run(_)));
        // Dropping onto the Trash is a delete.
        assert!(matches!(judge(&drag, "AXDockItem", "Trash", "Dock", PermissionMode::Auto), Verdict::Pause(_)));
        // A right click or a hover only shows a menu, even over a Delete button.
        assert!(matches!(judge(&right, "AXButton", "Delete", "Finder", PermissionMode::Auto), Verdict::Run(_)));
        assert!(matches!(judge(&hover, "AXButton", "Delete", "Finder", PermissionMode::Auto), Verdict::Run(_)));
        // The hard limits hold in every mode: never in a password app.
        assert!(matches!(judge(&click, "AXButton", "Reveal", "1Password", PermissionMode::Rogue), Verdict::Block(_)));
        // Manual asks before each action, coordinate ones included.
        assert!(matches!(judge(&click, "AXButton", "Next problem", "Safari", PermissionMode::Manual), Verdict::Pause(_)));
        // A scroll is judged as the element scroll is.
        assert_eq!(PointerAct::Scroll { at: (0.0, 0.0), dx: 0, dy: 3 }.kind(), "scroll");
        assert_eq!(drag.spots().len(), 2, "a drag is judged at both ends");
    }
}
