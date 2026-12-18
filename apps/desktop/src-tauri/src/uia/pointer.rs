//! Flow's own pointer: click, drag, scroll and hover at a point on screen, for
//! anything the accessibility tree does not reach (a canvas, a game, a map, a
//! custom control). Every point is judged like an element action: Flow asks
//! the system which element is under it and `ui_risk` judges a press (or a
//! scroll) of that element, the same rules, the same questions. A drag is
//! judged at both ends, so dropping onto the Trash counts as a delete. This is
//! the one place pointer actions go through, whichever way they land.
//!
//! Flow acts with its own cursor: Flow's cursor on the overlay glides to the
//! spot like a skilled hand (flowship_core::motion, the same model the overlay
//! draws), and only once it is there does the action land, by the first of
//! these routes that works (`routes`):
//! 1. Accessibility: the system's press of the control under it.
//! 2. The app's own events: mouse events sent to that app alone
//!    (`CGEventPostToPid`). Native apps take them; Safari's web content does not.
//! 3. The page's own script, in Safari: the pointer and mouse events dispatched
//!    inside the page (`Platform::web_pointer`, AppleScript `do JavaScript`), when
//!    Safari allows JavaScript from Apple Events. When it does not, Flow says
//!    once how to turn it on; it never changes that setting itself.
//! 4. The real pointer for a moment (Watch mode only, never Ghost mode, and only
//!    while "Let Flow use the pointer for a moment when an app needs it" is on):
//!    only once the person's pointer has been still for `STILL_FOR`; it jumps to
//!    the spot, the press or the drag (120 steps a second) goes in at the
//!    system's input level, and it jumps back, about 40 ms for a click. Flow's
//!    cursor stays the one the person watches. If the person moves the pointer
//!    meanwhile, Flow lets go at once and leaves it with them.
//!
//! After routes 2 to 4 Flow looks at the spot (a small grey picture of the
//! window, `Hooks::peek`; the page itself for route 3) and goes on to the next
//! route only when nothing changed there. The model hears which route worked.
//! Every event carries FlowShip's tag, so the input watch, converse and the
//! course never take Flow's clicks for the person's. When the person moves
//! their own pointer while Flow's cursor is on its way in Watch mode, Flow does
//! not act.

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

    /// Which action it is, for its own animation on the overlay.
    fn action_kind(&self) -> ActionKind {
        match *self {
            PointerAct::Click { button: Button::Right, .. } => ActionKind::RightClick,
            PointerAct::Click { count: 2.., .. } => ActionKind::DoubleClick,
            PointerAct::Click { .. } => ActionKind::Click,
            PointerAct::Drag { .. } => ActionKind::Drag,
            PointerAct::Scroll { dx, dy, .. } => ActionKind::of_scroll(dx, dy),
            PointerAct::Hover { .. } => ActionKind::Hover,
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
            PointerEvent::Down { .. } => PRESS,
            PointerEvent::Up { .. } => BETWEEN_CLICKS,
            PointerEvent::Scroll { .. } => Duration::from_millis(16),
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

/// The events for one action in Ghost mode: only the target app gets them, so a single move to the
/// spot stands in for the path (Watch mode moves the real pointer on the motion model, `Uia::reach`).
pub fn events(act: &PointerAct) -> Vec<PointerEvent> {
    let approach = |to: (f64, f64)| -> Vec<PointerEvent> { vec![PointerEvent::Move { at: to }] };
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
            out.extend(flick(at, dx, dy));
        }
        PointerAct::Hover { at } => out.extend(approach(at)),
    }
    out
}

/// A scroll as a few wheel events that ease off, like a flick of the wheel (`motion::momentum`).
pub fn flick(at: (f64, f64), dx: i32, dy: i32) -> Vec<PointerEvent> {
    let (xs, ys) = (flowship_core::motion::momentum(dx), flowship_core::motion::momentum(dy));
    (0..xs.len().max(ys.len())).map(|i| PointerEvent::Scroll { at, dx: xs.get(i).copied().unwrap_or(0), dy: ys.get(i).copied().unwrap_or(0) }).collect()
}

/// One way a pointer action reaches an app (module docs), in the order Flow tries them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    AppEvents,
    PageScript,
    RealPointer,
}

impl Route {
    /// The method the model hears (`Acted::method`).
    pub fn method(self) -> &'static str {
        match self {
            Route::AppEvents => "app events",
            Route::PageScript => "page script",
            Route::RealPointer => "real pointer",
        }
    }

    fn words(self) -> &'static str {
        match self {
            Route::AppEvents => "events sent to the app",
            Route::PageScript => "the page's own script",
            Route::RealPointer => "the real pointer for a moment",
        }
    }
}

/// The routes for an action after Accessibility: a web page in Safari takes its own script (it ignores
/// events sent to the app), anything else the app's own events; then, for a click or a drag in Watch
/// mode with the setting on, the real pointer for a moment. Scrolls and hovers never use the real pointer.
pub fn routes(act: &PointerAct, safari_page: bool, watch: bool, real_allowed: bool) -> Vec<Route> {
    let first = if safari_page && !matches!(act, PointerAct::Scroll { .. }) { Route::PageScript } else { Route::AppEvents };
    let mut out = vec![first];
    if watch && real_allowed && matches!(act, PointerAct::Click { .. } | PointerAct::Drag { .. }) {
        out.push(Route::RealPointer);
    }
    out
}

/// How long the person's pointer must have been still before Flow borrows it.
pub const STILL_FOR: Duration = Duration::from_millis(400);
/// How long Flow waits for the person's pointer to come to rest before it gives the real pointer up.
const STILL_WAIT: Duration = Duration::from_millis(1500);
/// How long a page or an app gets to draw what an action did before Flow looks.
const SETTLE: Duration = Duration::from_millis(150);
/// The side of the square Flow looks at around each spot, in points.
const PEEK_SIDE: f64 = 80.0;

/// The events of a brief real-pointer action: a jump to the spot, then the press (each click of a
/// double click), or a drag of 120 steps a second, eased, a step every 6 points or so (12 to 60 steps).
pub fn brief_events(act: &PointerAct) -> Vec<PointerEvent> {
    let mut out = Vec::new();
    match *act {
        PointerAct::Click { at, button, count } => {
            out.push(PointerEvent::Move { at });
            for n in 1..=count.clamp(1, 3) {
                out.push(PointerEvent::Down { at, button, count: n });
                out.push(PointerEvent::Up { at, button, count: n });
            }
        }
        PointerAct::Drag { from, to } => {
            out.push(PointerEvent::Move { at: from });
            out.push(PointerEvent::Down { at: from, button: Button::Left, count: 1 });
            let distance = ((to.0 - from.0).powi(2) + (to.1 - from.1).powi(2)).sqrt();
            let steps = ((distance / 6.0).ceil() as usize).clamp(12, 60);
            for i in 1..=steps {
                let t = i as f64 / steps as f64;
                let eased = if t < 0.5 { 2.0 * t * t } else { 1.0 - (-2.0 * t + 2.0).powi(2) / 2.0 };
                out.push(PointerEvent::Dragged { at: (from.0 + (to.0 - from.0) * eased, from.1 + (to.1 - from.1) * eased), button: Button::Left });
            }
            out.push(PointerEvent::Up { at: to, button: Button::Left, count: 1 });
        }
        PointerAct::Scroll { .. } | PointerAct::Hover { .. } => {}
    }
    out
}

impl PointerEvent {
    /// The pause after each event of a brief real-pointer action: a click is down for 18 ms and the
    /// whole of it takes about 40 ms; a drag moves 120 times a second.
    pub fn brief_pause(&self) -> Duration {
        match self {
            PointerEvent::Move { .. } => Duration::from_millis(4),
            PointerEvent::Down { .. } => Duration::from_millis(18),
            PointerEvent::Up { .. } | PointerEvent::Dragged { .. } | PointerEvent::Scroll { .. } => Duration::from_millis(8),
        }
    }
}

/// The page script that runs `events` inside a web page (`Platform::web_pointer`): pointer and mouse
/// events as a person's pointer makes them, at the page's own coordinates (from `area`, the web area's
/// frame in screen points, else from the window's place on screen), with pointer capture kept for the
/// page while they run. It answers `{"changed": bool}`: whether the page's pictures (canvases), text or
/// title changed.
pub fn page_script(events: &[PointerEvent], area: Option<Frame>) -> String {
    // The DOM's button number and the buttons mask while it is down.
    let code = |b: Button| match b {
        Button::Left => (0u8, 1u8),
        Button::Middle => (1, 4),
        Button::Right => (2, 2),
    };
    let mut rows = Vec::new();
    let mut held = 0u8;
    let mut dragged = false;
    for e in events {
        match *e {
            PointerEvent::Move { at } => rows.push(format!("[\"move\",{:.1},{:.1},0,{held},0,0]", at.0, at.1)),
            PointerEvent::Dragged { at, .. } => {
                dragged = true;
                rows.push(format!("[\"move\",{:.1},{:.1},0,{held},0,0]", at.0, at.1));
            }
            PointerEvent::Down { at, button, count } => {
                let (b, m) = code(button);
                held = m;
                dragged = false;
                rows.push(format!("[\"down\",{:.1},{:.1},{b},{m},{count},0]", at.0, at.1));
            }
            PointerEvent::Up { at, button, count } => {
                let (b, _) = code(button);
                held = 0;
                rows.push(format!("[\"up\",{:.1},{:.1},{b},0,{count},{}]", at.0, at.1, u8::from(!dragged)));
            }
            PointerEvent::Scroll { .. } => {}
        }
    }
    let area = match area {
        Some(f) if f[2] > 0.0 && f[3] > 0.0 => format!("[{:.1},{:.1},{:.1},{:.1}]", f[0], f[1], f[2], f[3]),
        _ => "null".to_string(),
    };
    PAGE_SCRIPT.replace("__EVENTS__", &format!("[{}]", rows.join(","))).replace("__AREA__", &area)
}

/// The page script's body (`page_script`). Rows: [type, x, y, button, buttons, detail, click].
const PAGE_SCRIPT: &str = r#"(function(){var E=__EVENTS__,A=__AREA__,PID=1;
function at(x,y){if(A)return[(x-A[0])*innerWidth/A[2],(y-A[1])*innerHeight/A[3]];var top=outerHeight-innerHeight,left=(outerWidth-innerWidth)/2;return[x-screenX-left,y-screenY-top];}
function sig(){var s=document.title+'|'+(document.body?document.body.innerText:'');var c=document.querySelectorAll('canvas');for(var i=0;i<c.length&&i<8;i++){try{var d=c[i].toDataURL(),h=0;for(var j=0;j<d.length;j+=3)h=(h*31+d.charCodeAt(j))|0;s+='|'+h;}catch(x){s+='|?';}}return s;}
var P=Element.prototype,sp=P.setPointerCapture,rp=P.releasePointerCapture,hp=P.hasPointerCapture,cap=null;
P.setPointerCapture=function(id){if(id===PID){cap=this;return;}return sp.call(this,id);};
P.releasePointerCapture=function(id){if(id===PID){cap=null;return;}return rp.call(this,id);};
P.hasPointerCapture=function(id){return id===PID?cap===this:hp.call(this,id);};
var before=sig(),down=null,quiet=false,last=null;
try{for(var k=0;k<E.length;k++){var e=E[k],p=at(e[1],e[2]),x=p[0],y=p[1];
var hit=document.elementFromPoint(x,y)||document.body,t=cap||hit;
var o={bubbles:true,cancelable:true,composed:true,view:window,clientX:x,clientY:y,screenX:e[1],screenY:e[2],button:e[3],buttons:e[4],detail:e[5],pointerId:PID,pointerType:'mouse',isPrimary:true,width:1,height:1,pressure:e[4]?0.5:0};
if(e[0]==='move'){if(last!==hit){if(last)last.dispatchEvent(new PointerEvent('pointerout',o));hit.dispatchEvent(new PointerEvent('pointerover',o));hit.dispatchEvent(new MouseEvent('mouseover',o));}last=hit;t.dispatchEvent(new PointerEvent('pointermove',o));if(!quiet)t.dispatchEvent(new MouseEvent('mousemove',o));}
else if(e[0]==='down'){down=hit;quiet=!t.dispatchEvent(new PointerEvent('pointerdown',o));if(!quiet&&t.dispatchEvent(new MouseEvent('mousedown',o))){var f=hit.closest&&hit.closest('input,textarea,select,button,a[href],[tabindex],[contenteditable]');if(f&&f.focus)f.focus();}if(e[3]===2)hit.dispatchEvent(new MouseEvent('contextmenu',o));}
else if(e[0]==='up'){t.dispatchEvent(new PointerEvent('pointerup',o));if(!quiet)t.dispatchEvent(new MouseEvent('mouseup',o));if(e[6]&&down&&(down===hit||down.contains(hit)||hit.contains(down))){if(e[3]===0){hit.dispatchEvent(new MouseEvent('click',o));if(e[5]===2)hit.dispatchEvent(new MouseEvent('dblclick',o));}else if(e[3]===1)hit.dispatchEvent(new MouseEvent('auxclick',o));}cap=null;down=null;quiet=false;}}}
finally{P.setPointerCapture=sp;P.releasePointerCapture=rp;P.hasPointerCapture=hp;}
return JSON.stringify({changed:sig()!==before});})()"#;

/// The square Flow looks at around a spot.
fn peek_area(at: (f64, f64)) -> Frame {
    [at.0 - PEEK_SIDE / 2.0, at.1 - PEEK_SIDE / 2.0, PEEK_SIDE, PEEK_SIDE]
}

/// Two grey pictures of the same spot differ: a few pixels changed by more than a shade (a note, a
/// point, a moved chip), not the noise of a re-render.
pub fn patch_changed(before: &[u8], after: &[u8]) -> bool {
    before.len() != after.len() || before.iter().zip(after).filter(|(a, b)| a.abs_diff(**b) > 24).count() >= 3
}

/// The browsers whose pages Flow reaches with the page's own script.
pub fn is_safari(app: &AppRef) -> bool {
    matches!(app.bundle_id.as_str(), "com.apple.Safari" | "com.apple.SafariTechnologyPreview")
}

/// The line the person reads once when Safari keeps Flow out of its pages.
pub const SCRIPTS_OFF_LINE: &str = "Safari keeps Flow from clicking inside drawings on web pages. To let it, turn on Safari > Settings > Advanced > Show features for web developers, then Develop > Allow JavaScript from Apple Events.";

/// The line about scripts was said (once while FlowShip runs).
static SAID_SCRIPTS_OFF: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The dwell before a click lands, and the time between pressing and letting go.
const DWELL: Duration = Duration::from_millis(45);
const PRESS: Duration = Duration::from_millis(65);
const BETWEEN_CLICKS: Duration = Duration::from_millis(60);

fn epoch_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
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
                    Ok(UiTarget { in_sidebar: self.sidebar_item(&handle), ..target_for(act, &info, &app, self.platform.context(&handle), secure) })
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
            // The window comes forward, so the person sees where Flow acts.
            self.bring_forward(&app);
        } else {
            // Ghost mode: wait while the user works in that app, as for keys.
            self.ghost_gate(&app, &stopped)?;
        }
        let first = act.spots()[0];
        let hit = self.platform.element_at(first.0, first.1, Some(pid));
        let under = hit.as_ref().map(|(_, info, _)| info.clone());
        let what = spot_words(under.as_ref(), first);
        let label = format!("{} {what}", act.verb());
        // The size of what is under the spot sets the time (Fitts's law).
        let width = under.as_ref().and_then(|i| i.frame).map(|f| f[2].min(f[3])).filter(|w| *w >= 1.0).unwrap_or(flowship_core::motion::DEFAULT_WIDTH);
        let real = self.platform.pointer_location();
        let approach = if matches!(act, PointerAct::Click { .. }) { CursorAction::Click } else { CursorAction::Point };
        let kind = act.action_kind();
        // Flow's own cursor gets there first; the action lands when it arrives.
        self.glide_sprite(first, width, &label, approach, kind, client, pid, &stopped)?;
        std::thread::sleep(DWELL);
        if watch
            && let (Some(before), Some(now)) = (real, self.platform.pointer_location())
            && ((now.0 - before.0).powi(2) + (now.1 - before.1).powi(2)).sqrt() > 3.0
        {
            return Err(UiaError::interrupted("You moved your pointer while Flow was about to act, so Flow did nothing. Say when it may go on.".to_string()));
        }
        // A plain click on a control the system can press: pressed the system's way, as by id.
        if let (PointerAct::Click { button: Button::Left, count: 1, .. }, Some((handle, info, _))) = (act, &hit)
            && pressable(info)
            && self.platform.perform(handle, "AXPress").is_ok()
        {
            return Ok(self.done(format!("{label} in {}.", app.name), Some("accessibility")));
        }
        let place = match act {
            PointerAct::Drag { to, .. } => format!(" to {:.0}, {:.0}", to.0, to.1),
            PointerAct::Scroll { dx, dy, .. } => format!(" by {dx}, {dy} lines"),
            _ => String::new(),
        };
        let safari_page = is_safari(&app) && hit.as_ref().is_some_and(|(handle, _, _)| self.platform.in_web(handle));
        let area = if safari_page { hit.as_ref().and_then(|(handle, _, _)| self.web_area(handle)) } else { None };
        let routes = routes(act, safari_page, watch, (self.hooks.real_pointer)());
        // Only a click or a drag is checked: a hover or a scroll need not change anything.
        let checked = matches!(act, PointerAct::Click { .. } | PointerAct::Drag { .. });
        let spots = act.spots();
        let peek = |spots: &[(f64, f64)]| -> Option<Vec<Vec<u8>>> { spots.iter().map(|at| (self.hooks.peek)(pid, peek_area(*at))).collect() };
        let before = if checked { peek(&spots) } else { None };
        let mut tried: Vec<String> = Vec::new();
        for route in routes {
            if stopped() {
                return Err(UiaError::Stopped);
            }
            match route {
                Route::AppEvents => self.app_events(act, pid, &label, kind, client, &stopped)?,
                Route::PageScript => match self.platform.web_pointer(&app, area, &events(act)) {
                    Ok(PageResult::Changed) => return Ok(self.done(format!("{label}{place} in {} (by {}).", app.name, route.words()), Some(route.method()))),
                    Ok(PageResult::Unchanged) if !checked => return Ok(self.done(format!("{label}{place} in {} (by {}).", app.name, route.words()), Some(route.method()))),
                    Ok(PageResult::Unchanged) => {
                        tried.push(format!("{} (the page did not change)", route.words()));
                        continue;
                    }
                    Ok(PageResult::ScriptsOff) => {
                        if !SAID_SCRIPTS_OFF.swap(true, Ordering::SeqCst) {
                            (self.hooks.notice)(&ctx.key, SCRIPTS_OFF_LINE);
                        }
                        tried.push(format!("{} (Safari does not allow JavaScript from Apple Events; the person can turn it on in Safari > Settings > Advanced > Show features for web developers, then Develop > Allow JavaScript from Apple Events; never change it yourself)", route.words()));
                        continue;
                    }
                    Err(e) => {
                        log::info!("uia: the page's own script did not run: {}", e.logged());
                        tried.push(format!("{} ({e})", route.words()));
                        continue;
                    }
                },
                Route::RealPointer => {
                    if let Err(why) = self.borrow_pointer(act, &stopped) {
                        if matches!(why, UiaError::Stopped | UiaError::Interrupted(..)) {
                            return Err(why);
                        }
                        tried.push(format!("{} ({why})", route.words()));
                        continue;
                    }
                }
            }
            if !checked {
                return Ok(self.done(format!("{label}{place} in {}.", app.name), Some(route.method())));
            }
            std::thread::sleep(SETTLE);
            let changed = match (&before, peek(&spots)) {
                (Some(b), Some(a)) => Some(b.iter().zip(&a).any(|(b, a)| patch_changed(b, a))),
                _ => None,
            };
            match changed {
                Some(false) => tried.push(format!("{} (nothing there changed)", route.words())),
                // Changed, or Flow cannot look (no Screen Recording): this route is the one.
                _ => return Ok(self.done(format!("{label}{place} in {} (by {}).", app.name, route.words()), Some(route.method()))),
            }
        }
        let routes_tried = if tried.is_empty() { String::new() } else { format!(" Flow tried {}.", tried.join(", then ")) };
        Ok(self.done(format!("{label}{place} in {}, but nothing there changed.{routes_tried} Read the screen to see what it shows.", app.name), None))
    }

    /// Route 2: the action as mouse events sent to app `pid` alone. A drag holds on and moves with Flow's
    /// cursor, a frame at a time; anything else goes in as `events` gives it.
    fn app_events(&self, act: &PointerAct, pid: i32, label: &str, kind: ActionKind, client: Option<&str>, stopped: &dyn Fn() -> bool) -> Result<(), UiaError> {
        match *act {
            PointerAct::Drag { from, to } => {
                self.platform.pointer(&PointerEvent::Move { at: from }, Some(pid))?;
                self.platform.pointer(&PointerEvent::Down { at: from, button: Button::Left, count: 1 }, Some(pid))?;
                std::thread::sleep(PRESS);
                // The cursor holds on and moves with the drag; the app gets the same path, a frame at a time.
                let plan = self.glide_plan(to, flowship_core::motion::DEFAULT_WIDTH);
                self.show_glide(&plan, label, CursorAction::Click, kind, client, pid);
                let began = Instant::now();
                loop {
                    if stopped() {
                        let _ = self.platform.pointer(&PointerEvent::Up { at: to, button: Button::Left, count: 1 }, Some(pid));
                        return Err(UiaError::Stopped);
                    }
                    let elapsed = began.elapsed().as_secs_f64() * 1000.0;
                    let at = plan.at(elapsed);
                    self.platform.pointer(&PointerEvent::Dragged { at, button: Button::Left }, Some(pid))?;
                    if elapsed >= plan.ms {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(16));
                }
                std::thread::sleep(DWELL);
                self.platform.pointer(&PointerEvent::Up { at: to, button: Button::Left, count: 1 }, Some(pid))?;
            }
            _ => {
                for event in events(act) {
                    if stopped() {
                        return Err(UiaError::Stopped);
                    }
                    self.platform.pointer(&event, Some(pid))?;
                    let pause = event.pause_after();
                    if !pause.is_zero() {
                        std::thread::sleep(pause);
                    }
                }
            }
        }
        Ok(())
    }

    /// Route 4: the real pointer for a moment, once the person's pointer has been still for `STILL_FOR`
    /// (waiting up to `STILL_WAIT`). Never in Ghost mode: `routes` leaves it out there.
    fn borrow_pointer(&self, act: &PointerAct, stopped: &dyn Fn() -> bool) -> Result<(), UiaError> {
        if self.mode() != Mode::Watch {
            return Err(UiaError::NotPossible("Flow uses the real pointer only in Watch mode.".into()));
        }
        let began = Instant::now();
        loop {
            if stopped() {
                return Err(UiaError::Stopped);
            }
            match self.platform.pointer_still() {
                Some(still) if still >= STILL_FOR => break,
                None => return Err(UiaError::NotPossible("Flow cannot tell whether your pointer is still.".into())),
                Some(_) if began.elapsed() >= STILL_WAIT => return Err(UiaError::NotPossible("your pointer kept moving, so Flow left it alone".into())),
                Some(_) => std::thread::sleep(Duration::from_millis(40)),
            }
        }
        self.platform.real_pointer(&brief_events(act), stopped)
    }

    /// The web area (the page) an element of a browser is in, in screen points.
    fn web_area(&self, handle: &P::Handle) -> Option<Frame> {
        let mut current = Some(handle.clone());
        for _ in 0..40 {
            let here = current?;
            if let Some(info) = self.platform.read(&here)
                && info.role == "AXWebArea"
            {
                return info.frame;
            }
            current = self.platform.parent(&here);
        }
        None
    }

    /// The next move of Flow's own cursor to `to`: from where it is now, at the speed it has
    /// (a move still under way bends toward the new spot), or a jump under Reduce Motion.
    fn glide_plan(&self, to: (f64, f64), width: f64) -> flowship_core::motion::Move {
        let now = lock(&self.sprite).as_ref().map(|(plan, began)| (*plan, began.elapsed().as_secs_f64() * 1000.0));
        sprite_plan(now, to, width, self.platform.reduce_motion())
    }

    /// Tells the overlay to glide Flow's cursor on `plan` from this moment, and keeps it as where the cursor is going.
    fn show_glide(&self, plan: &flowship_core::motion::Move, label: &str, action: CursorAction, kind: ActionKind, client: Option<&str>, pid: i32) {
        let carry = (plan.v0.0 * plan.ms, plan.v0.1 * plan.ms);
        let glide = crate::agent::Glide { from_x: plan.from.0, from_y: plan.from.1, ms: plan.ms, started_at: epoch_ms(), carry_x: carry.0, carry_y: carry.1 };
        self.show_moving(label, Some(plan.to), None, action, kind, client, pid, LINGER, Some(glide));
        *lock(&self.sprite) = Some((*plan, Instant::now()));
    }

    /// Glides Flow's own cursor to `to` and waits until it is there: the action never lands before it.
    #[allow(clippy::too_many_arguments)]
    fn glide_sprite(&self, to: (f64, f64), width: f64, label: &str, action: CursorAction, kind: ActionKind, client: Option<&str>, pid: i32, stopped: &dyn Fn() -> bool) -> Result<(), UiaError> {
        let known = lock(&self.sprite).is_some();
        let wait = if known || self.platform.reduce_motion() {
            let plan = self.glide_plan(to, width);
            self.show_glide(&plan, label, action, kind, client, pid);
            plan.ms
        } else {
            // Flow does not know where its cursor is (the first move of a task): the overlay glides it
            // from where it shows, and the action waits as long as the longest such glide takes.
            self.show_moving(label, Some(to), None, action, kind, client, pid, LINGER, None);
            flowship_core::motion::fitts_ms(2_500.0, width, speed_now())
        };
        let until = Instant::now() + Duration::from_secs_f64(wait.max(0.0) / 1000.0);
        loop {
            if stopped() {
                return Err(UiaError::Stopped);
            }
            let now = Instant::now();
            if now >= until {
                return Ok(());
            }
            std::thread::sleep((until - now).min(Duration::from_millis(10)));
        }
    }
}

thread_local! {
    /// The speed Flow's cursor glides at on this thread (the task's pace, `with_speed`).
    static SPEED: std::cell::Cell<flowship_core::motion::Speed> = const { std::cell::Cell::new(flowship_core::motion::Speed::Balanced) };
}

/// Runs `f` with Flow's cursor gliding at `speed` (a task's pace: Deliberate is slower), then puts the speed back.
pub fn with_speed<T>(speed: flowship_core::motion::Speed, f: impl FnOnce() -> T) -> T {
    let before = SPEED.with(|s| s.replace(speed));
    let out = f();
    SPEED.with(|s| s.set(before));
    out
}

fn speed_now() -> flowship_core::motion::Speed {
    SPEED.with(|s| s.get())
}

/// A control the system presses the way a click would: a click on it goes through the press.
pub fn pressable(info: &Info) -> bool {
    info.enabled
        && info.actions.iter().any(|a| a == "AXPress")
        && matches!(info.role.as_str(), "AXButton" | "AXLink" | "AXCheckBox" | "AXRadioButton" | "AXMenuItem" | "AXMenuBarItem" | "AXPopUpButton" | "AXMenuButton" | "AXDisclosureTriangle")
}

/// The next move of Flow's own cursor. `now`: the move it is on and how far in, in milliseconds;
/// None when Flow does not know where its cursor is (the first move of a task: it starts on the spot).
pub fn sprite_plan(now: Option<(flowship_core::motion::Move, f64)>, to: (f64, f64), width: f64, reduce_motion: bool) -> flowship_core::motion::Move {
    use flowship_core::motion::Move;
    let still = Move { from: to, to, ms: 0.0, v0: (0.0, 0.0) };
    let Some((plan, elapsed)) = now else { return still };
    if reduce_motion {
        return still;
    }
    let (from, v0) = if elapsed < plan.ms { (plan.at(elapsed), plan.velocity(elapsed)) } else { (plan.to, (0.0, 0.0)) };
    Move::plan(from, to, width, speed_now(), v0)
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
    fn skydive_act_ghost_events_never_move_the_real_pointer_and_scrolls_flick() {
        let click = PointerAct::Click { at: (300.0, 200.0), button: Button::Left, count: 2 };
        let ghost = events(&click);
        assert_eq!(ghost[0], PointerEvent::Move { at: (300.0, 200.0) }, "one move to the app, no path");
        assert_eq!(ghost.len(), 5);
        assert!(matches!(ghost.last(), Some(PointerEvent::Up { count: 2, .. })));
        let drag = events(&PointerAct::Drag { from: (10.0, 10.0), to: (210.0, 10.0) });
        assert!(matches!(drag[1], PointerEvent::Down { at: (10.0, 10.0), .. }));
        assert!(matches!(drag.last(), Some(PointerEvent::Up { at: (210.0, 10.0), .. })));
        assert!(drag.iter().filter(|e| matches!(e, PointerEvent::Dragged { .. })).count() >= 3);
        assert_eq!(events(&PointerAct::Hover { at: (1.0, 2.0) }), vec![PointerEvent::Move { at: (1.0, 2.0) }]);
        let scroll = events(&PointerAct::Scroll { at: (5.0, 5.0), dx: 0, dy: 9 });
        let lines: Vec<i32> = scroll.iter().filter_map(|e| if let PointerEvent::Scroll { dy, .. } = e { Some(*dy) } else { None }).collect();
        assert!(lines.len() > 1 && lines.iter().sum::<i32>() == 9, "a flick, not one jump: {lines:?}");
        assert_eq!(Button::parse("right"), Some(Button::Right));
        assert_eq!(Button::parse("thumb"), None);
        // A press and its release are 50 to 80 ms apart; a click rests 30 to 60 ms first.
        assert!((50..=80).contains(&(PRESS.as_millis() as u64)) && (30..=60).contains(&(DWELL.as_millis() as u64)));
    }

    /// Flow's own cursor: the first move of a task starts on the spot; later ones glide from where it is,
    /// bending toward a new spot mid-move at the speed it has; Reduce Motion jumps.
    #[test]
    fn skydive_act_flows_own_cursor_plans_each_move() {
        use flowship_core::motion::{Move, Speed};
        let first = sprite_plan(None, (300.0, 200.0), 24.0, false);
        assert_eq!((first.from, first.ms), ((300.0, 200.0), 0.0));
        let moving = Move::plan((0.0, 0.0), (800.0, 0.0), 24.0, Speed::Balanced, (0.0, 0.0));
        let half = moving.ms / 2.0;
        let bent = sprite_plan(Some((moving, half)), (400.0, 500.0), 24.0, false);
        assert_eq!(bent.from, moving.at(half), "from where it is: no jump");
        assert!(bent.v0.0 > 1.0, "at the speed it has: {:?}", bent.v0);
        assert_eq!(bent.at(bent.ms), (400.0, 500.0), "exactly on the spot");
        let after = sprite_plan(Some((moving, moving.ms + 10.0)), (900.0, 40.0), 8.0, false);
        assert_eq!((after.from, after.v0), ((800.0, 0.0), (0.0, 0.0)));
        assert_eq!(sprite_plan(Some((moving, half)), (1.0, 2.0), 24.0, true).ms, 0.0, "Reduce Motion");
        let button = Info { role: "AXButton".into(), enabled: true, actions: vec!["AXPress".into()], ..Info::default() };
        assert!(pressable(&button));
        assert!(!pressable(&Info { role: "AXGroup".into(), ..button.clone() }), "a canvas or group gets the click itself");
        assert!(!pressable(&Info { enabled: false, ..button }));
    }

    /// The routes after Accessibility, in order: a Safari page its own script, anything else the app's
    /// events; then the real pointer, for a click or a drag in Watch mode with the setting on only.
    #[test]
    fn canvas_routes_go_in_order_and_the_real_pointer_only_where_allowed() {
        let click = PointerAct::Click { at: (1.0, 1.0), button: Button::Left, count: 1 };
        let drag = PointerAct::Drag { from: (1.0, 1.0), to: (90.0, 1.0) };
        let scroll = PointerAct::Scroll { at: (1.0, 1.0), dx: 0, dy: 3 };
        let hover = PointerAct::Hover { at: (1.0, 1.0) };
        assert_eq!(routes(&click, true, true, true), vec![Route::PageScript, Route::RealPointer]);
        assert_eq!(routes(&drag, false, true, true), vec![Route::AppEvents, Route::RealPointer]);
        assert_eq!(routes(&click, true, false, true), vec![Route::PageScript], "never in Ghost mode");
        assert_eq!(routes(&click, false, true, false), vec![Route::AppEvents], "the setting is off");
        assert_eq!(routes(&scroll, true, true, true), vec![Route::AppEvents], "a page scrolls by the app's own wheel events");
        assert_eq!(routes(&hover, true, true, true), vec![Route::PageScript], "a hover never borrows the pointer");
        assert_eq!(Route::RealPointer.method(), "real pointer");
    }

    /// A brief real-pointer click takes about 40 ms: a jump, down 18 ms, up; a drag moves 120 times a second.
    #[test]
    fn canvas_the_real_pointer_is_brief() {
        let click = brief_events(&PointerAct::Click { at: (50.0, 60.0), button: Button::Left, count: 1 });
        assert_eq!(
            click,
            vec![
                PointerEvent::Move { at: (50.0, 60.0) },
                PointerEvent::Down { at: (50.0, 60.0), button: Button::Left, count: 1 },
                PointerEvent::Up { at: (50.0, 60.0), button: Button::Left, count: 1 }
            ]
        );
        let took: Duration = click.iter().map(PointerEvent::brief_pause).sum();
        assert!(took <= Duration::from_millis(40), "{took:?}");
        let drag = brief_events(&PointerAct::Drag { from: (0.0, 0.0), to: (300.0, 0.0) });
        let steps = drag.iter().filter(|e| matches!(e, PointerEvent::Dragged { .. })).count();
        assert_eq!(steps, 50, "a step every 6 points");
        assert!(matches!(drag.last(), Some(PointerEvent::Up { at: (300.0, 0.0), .. })));
        assert_eq!(PointerEvent::Dragged { at: (0.0, 0.0), button: Button::Left }.brief_pause(), Duration::from_micros(8_000), "about 120 a second");
        assert!(brief_events(&PointerAct::Hover { at: (1.0, 1.0) }).is_empty());
        assert!(STILL_FOR >= Duration::from_millis(400));
    }

    /// The page script: rows for each event (a click is marked a click, a drag's release is not), the
    /// web area that maps screen points to the page, pointer capture kept, and what changed answered.
    #[test]
    fn canvas_the_page_script_runs_a_persons_pointer_events() {
        let click = page_script(&events(&PointerAct::Click { at: (300.0, 320.0), button: Button::Left, count: 1 }), Some([0.0, 80.0, 1200.0, 800.0]));
        assert!(click.contains(r#"var E=[["move",300.0,320.0,0,0,0,0],["down",300.0,320.0,0,1,1,0],["up",300.0,320.0,0,0,1,1]],A=[0.0,80.0,1200.0,800.0]"#), "{click}");
        for part in ["'pointerdown'", "'mousedown'", "'pointerup'", "'mouseup'", "'click'", "'pointermove'", "setPointerCapture", "toDataURL", "JSON.stringify({changed:"] {
            assert!(click.contains(part), "{part}");
        }
        let drag = page_script(&brief_events(&PointerAct::Drag { from: (0.0, 0.0), to: (60.0, 0.0) }), None);
        assert!(drag.contains(",A=null,") && drag.contains(r#"["move",60.0,0.0,0,1,0,0],["up",60.0,0.0,0,0,1,0]"#), "a drag holds the button and is no click: {drag}");
        let right = page_script(&events(&PointerAct::Click { at: (1.0, 2.0), button: Button::Right, count: 1 }), None);
        assert!(right.contains(r#"["down",1.0,2.0,2,2,1,0]"#));
        assert!(!click.contains("__"), "every placeholder filled");
    }

    #[test]
    fn canvas_a_look_at_the_spot_tells_a_change_from_noise() {
        let before = vec![200u8; 64];
        let mut noise = before.clone();
        noise[3] = 215;
        noise[9] = 185;
        assert!(!patch_changed(&before, &noise), "a re-render's shading");
        let mut note = before.clone();
        for p in note.iter_mut().take(6) {
            *p = 20;
        }
        assert!(patch_changed(&before, &note), "a dark note drawn");
        assert!(patch_changed(&before, &before[..32]), "a different size");
        assert!(is_safari(&AppRef { bundle_id: "com.apple.Safari".into(), ..AppRef::default() }) && !is_safari(&AppRef { bundle_id: "com.google.Chrome".into(), ..AppRef::default() }));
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
                in_sidebar: t.in_sidebar,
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
