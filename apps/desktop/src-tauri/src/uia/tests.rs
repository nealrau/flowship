//! The see-and-act layer over a fake platform: ids, staleness, refusals,
//! permits, stop, find, and what callers get to judge an action. Live checks
//! against real apps are at the end, ignored by default.

use super::*;
use std::collections::HashMap;

#[derive(Default)]
struct World {
    apps: Vec<AppRef>,
    front: i32,
    windows: HashMap<i32, u32>,
    nodes: HashMap<u32, (Info, Vec<u32>)>,
    focused: HashMap<i32, u32>,
    done: Vec<String>,
    secure_input: bool,
    menus: Vec<(Vec<&'static str>, u32, bool)>,
    key_delay_ms: u64,
    /// How long since the user's last key and click; None: the system cannot tell.
    idle: Option<Duration>,
    /// How long since the user's last key, when it differs from `idle`.
    typing_idle: Option<Duration>,
    /// The user starts typing after Flow has typed this many characters.
    user_types_after: Option<usize>,
    /// Times something asked an app to come forward.
    activations: u32,
    /// The system cannot leave Flow's own events out of the idle times (the
    /// hardware state alone): Flow's paste counts as input.
    hid_only: bool,
    /// When Flow last pasted (its Cmd+V enters the hardware event stream).
    flow_pasted: Option<Instant>,
    /// A paste lands only after this many more reads of the field.
    paste_lands_after_reads: Option<usize>,
    /// A paste never lands.
    paste_drops: bool,
    /// A paste waiting to land: the field, its text, reads left.
    landing: Option<(u32, String, usize)>,
    /// While Flow types, the user clicks this element of TextEdit.
    user_focuses: Option<u32>,
    /// The field changes the text as it is typed (forced capitals, an input mask).
    field_changes: Option<fn(&str) -> String>,
    /// The app says yes to a focus request and leaves the focus where it was.
    focus_ignored: bool,
    /// The app does not say which element has the focus, and no element says it has it.
    focus_unreported: bool,
    /// Text typed into an app that is not in front goes to whatever has the
    /// focus there (a web page takes real keys), not to the element by a message.
    keys_follow_focus: bool,
    /// The element that had its app's focus when each of Flow's keys arrived.
    key_targets: Vec<Option<u32>>,
    /// The element each typing landed in.
    text_targets: Vec<u32>,
    /// A key with this code moves TextEdit's focus to this element (Tab to the next field).
    key_moves_focus: Option<(u16, u32)>,
    /// Menu items' keyboard shortcuts, by item.
    menu_shortcuts: HashMap<u32, &'static str>,
    /// Choosing this menu item opens a new window in TextEdit, which comes to the front of the app: (item, window).
    menu_opens: Option<(u32, u32)>,
    /// Choosing this menu item opens nothing; within the same moment the person brings this window of TextEdit, which was already open, to its front: (item, window).
    menu_fronts: Option<(u32, u32)>,
    /// Elements in a web page.
    web: Vec<u32>,
    /// A web page's own dropdown: pressing it puts its list into its window: (dropdown, window, list).
    /// Pressing an option of the list shows the option in the dropdown and takes the list away.
    dropdown_opens: Option<(u32, u32, u32)>,
    /// Rows refuse to be selected through Accessibility (a click selects them instead).
    select_refused: bool,
    /// The fake answers which element is at a point (`element_at`): the smallest with a frame there.
    points: bool,
    /// A drawing: the routes it takes ("app", "page", "real"); each that does changes `canvas`.
    canvas_takes: Vec<&'static str>,
    /// What the drawing looks like (`Hooks::peek` reads it): moves on with each route it takes.
    canvas: Arc<std::sync::atomic::AtomicU64>,
    /// Safari does not allow JavaScript from Apple Events.
    scripts_off: bool,
    /// How long the person's pointer has been still; None: the system cannot tell.
    still: Option<Duration>,
}

/// TextEdit's elements are below 50, Finder's from 50, and Safari's (`web_world`) from 70 to 79.
fn pid_of(h: u32) -> i32 {
    match h {
        70..80 => 30,
        50.. => 20,
        _ => 10,
    }
}

impl World {
    /// The element says it has the keyboard focus of its app.
    fn has_focus(&self, h: u32) -> bool {
        !self.focus_unreported && self.focused.get(&pid_of(h)) == Some(&h)
    }
}

struct Fake(Mutex<World>);

fn info(role: &str, title: &str) -> Info {
    Info { role: role.into(), title: title.into(), enabled: true, frame: Some([10.0, 10.0, 80.0, 20.0]), ..Info::default() }
}

fn with_actions(mut i: Info, actions: &[&str]) -> Info {
    i.actions = actions.iter().map(|a| a.to_string()).collect();
    i
}

/// TextEdit (pid 10) with one window, Finder (pid 20) with another.
fn world() -> Fake {
    let mut w = World { front: 10, ..World::default() };
    w.apps = vec![AppRef { name: "TextEdit".into(), bundle_id: "com.apple.TextEdit".into(), pid: 10 }, AppRef { name: "Finder".into(), bundle_id: "com.apple.finder".into(), pid: 20 }];
    w.windows.insert(10, 1);
    w.windows.insert(20, 50);
    let mut area = with_actions(info("AXTextArea", ""), &["AXShowMenu"]);
    area.value = Some("Hello".into());
    area.value_settable = true;
    area.focused = true;
    let mut secure = with_actions(Info { subrole: "AXSecureTextField".into(), ..info("AXTextField", "Account password") }, &["AXConfirm"]);
    // A platform should never read this; the layer hides it anyway.
    secure.value = Some("hunter2".into());
    secure.value_settable = true;
    let mut pin = info("AXTextField", "");
    pin.placeholder = "PIN".into();
    pin.value = Some("1234".into());
    pin.value_settable = true;
    let mut bold = with_actions(info("AXCheckBox", "Bold"), &["AXPress"]);
    bold.value = Some("1".into());
    let mut off = with_actions(info("AXButton", "Print"), &["AXPress"]);
    off.enabled = false;
    let mut nodes = vec![
        (1, info("AXWindow", "Untitled"), vec![2, 3, 4, 5, 6, 7, 9, 10, 11, 12]),
        (2, area, vec![]),
        (3, with_actions(info("AXButton", "Save"), &["AXPress", "AXShowMenu"]), vec![]),
        (4, secure, vec![]),
        (5, pin, vec![]),
        (6, Info { value: Some("Welcome".into()), ..info("AXStaticText", "") }, vec![]),
        (7, info("AXGroup", ""), vec![8]),
        (8, bold, vec![]),
        (9, with_actions(info("AXPopUpButton", "Size"), &["AXPress", "AXShowMenu"]), vec![]),
        (10, info("AXScrollArea", ""), vec![]),
        (11, with_actions(info("AXRadioButton", "Small"), &["AXPick"]), vec![]),
        (12, off, vec![]),
        (50, info("AXWindow", "Recents"), vec![51]),
        (51, with_actions(info("AXButton", "Back"), &["AXPress"]), vec![]),
    ];
    for (id, i, children) in nodes.drain(..) {
        w.nodes.insert(id, (i, children));
    }
    w.focused.insert(10, 2);
    w.menus.push((vec!["Format", "Font", "Show Fonts"], 90, true));
    w.menus.push((vec!["Edit", "Paste"], 91, false));
    Fake(Mutex::new(w))
}

impl Fake {
    /// The fake's state. A test that holds it twice would wait forever; this
    /// fails the test after 5 seconds instead.
    fn w(&self) -> MutexGuard<'_, World> {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            match self.0.try_lock() {
                Ok(guard) => return guard,
                Err(std::sync::TryLockError::Poisoned(p)) => return p.into_inner(),
                Err(std::sync::TryLockError::WouldBlock) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(1)),
                Err(std::sync::TryLockError::WouldBlock) => panic!("the fake platform's state was held too long (a test locks it twice)"),
            }
        }
    }
}

impl Platform for Fake {
    type Handle = u32;

    fn trusted(&self) -> bool {
        true
    }
    fn front_app(&self) -> Result<AppRef, UiaError> {
        let w = self.w();
        w.apps.iter().find(|a| a.pid == w.front).cloned().ok_or(UiaError::NoApp("front".into()))
    }
    fn find_app(&self, query: &str) -> Result<AppRef, UiaError> {
        let w = self.w();
        if let Some(pid) = query.strip_prefix("pid:").and_then(|p| p.parse::<i32>().ok()) {
            return w.apps.iter().find(|a| a.pid == pid).cloned().ok_or(UiaError::NoApp(query.into()));
        }
        w.apps.iter().find(|a| a.name.eq_ignore_ascii_case(query) || a.bundle_id == query).cloned().ok_or(UiaError::NoApp(query.into()))
    }
    fn prepare(&self, _app: &AppRef) {}
    fn front_window(&self, app: &AppRef) -> Option<(u32, WindowRef)> {
        let w = self.w();
        let id = *w.windows.get(&app.pid)?;
        let (i, _) = w.nodes.get(&id)?;
        Some((id, WindowRef { title: i.title.clone(), frame: i.frame.unwrap_or_default() }))
    }
    fn windows(&self, app: &AppRef) -> Option<Vec<u32>> {
        let w = self.w();
        let mut windows: Vec<u32> = w.nodes.iter().filter(|(id, (i, _))| i.role == "AXWindow" && pid_of(**id) == app.pid).map(|(id, _)| *id).collect();
        windows.sort_unstable();
        Some(windows)
    }
    fn same(&self, a: &u32, b: &u32) -> bool {
        a == b
    }
    fn hash(&self, h: &u32) -> u64 {
        u64::from(*h)
    }
    fn walk(&self, root: &u32, max_nodes: usize) -> Vec<Node<u32>> {
        let w = self.w();
        let mut out = Vec::new();
        let mut stack = vec![(*root, 0)];
        while let Some((id, depth)) = stack.pop() {
            if out.len() >= max_nodes {
                break;
            }
            let Some((i, children)) = w.nodes.get(&id) else { continue };
            for c in children.iter().rev() {
                stack.push((*c, depth + 1));
            }
            out.push(Node { handle: id, info: Info { focused: w.has_focus(id), ..i.clone() }, depth });
        }
        out
    }
    fn read(&self, h: &u32) -> Option<Info> {
        let mut w = self.w();
        if let Some((node, text, left)) = w.landing.take() {
            if node == *h && left == 0 {
                if let Some((i, _)) = w.nodes.get_mut(&node) {
                    i.value = Some(i.value.clone().unwrap_or_default() + &text);
                }
            } else {
                w.landing = Some((node, text, if node == *h { left - 1 } else { left }));
            }
        }
        let focused = w.has_focus(*h);
        w.nodes.get(h).map(|(i, _)| Info { focused, ..i.clone() })
    }
    fn context(&self, h: &u32) -> String {
        if *h >= 50 { "Recents".into() } else { "Untitled".into() }
    }
    fn focused(&self, app: &AppRef) -> Option<u32> {
        let w = self.w();
        if w.focus_unreported {
            return None;
        }
        w.focused.get(&app.pid).copied()
    }
    fn perform(&self, h: &u32, ax_action: &str) -> Result<(), UiaError> {
        let mut w = self.w();
        w.done.push(format!("{ax_action} {h}"));
        if let Some((item, window)) = w.menu_opens
            && item == *h
        {
            // A new, empty document window, in front of the app's other windows.
            let mut body = info("AXTextArea", "");
            body.value = Some(String::new());
            w.nodes.insert(window, (info("AXWindow", "Untitled 2"), vec![window + 1]));
            w.nodes.insert(window + 1, (body, vec![]));
            w.windows.insert(10, window);
            w.focused.insert(10, window + 1);
        }
        if let Some((item, window)) = w.menu_fronts
            && item == *h
        {
            w.windows.insert(10, window);
        }
        if let Some((dropdown, window, list)) = w.dropdown_opens {
            let options = w.nodes.get(&list).map(|(_, c)| c.clone()).unwrap_or_default();
            if *h == dropdown {
                if let Some((_, children)) = w.nodes.get_mut(&window)
                    && !children.contains(&list)
                {
                    children.push(list);
                }
            } else if options.contains(h) {
                let words = w.nodes.get(h).map(|(i, _)| i.title.clone()).unwrap_or_default();
                if let Some((i, _)) = w.nodes.get_mut(&dropdown) {
                    i.value = Some(words);
                }
                if let Some((_, children)) = w.nodes.get_mut(&window) {
                    children.retain(|c| *c != list);
                }
            }
        }
        Ok(())
    }
    fn set_value(&self, h: &u32, _info: &Info, value: &str) -> Result<(), UiaError> {
        self.w().done.push(format!("value {h} {value}"));
        Ok(())
    }
    fn pick(&self, h: &u32, title: &str) -> Result<(), UiaError> {
        self.w().done.push(format!("pick {h} {title}"));
        Ok(())
    }
    fn focus(&self, h: &u32) -> Result<(), UiaError> {
        let mut w = self.w();
        // An element whose window has closed cannot take the focus.
        if !w.nodes.contains_key(h) {
            return Err(UiaError::Stale);
        }
        w.done.push(format!("focus {h}"));
        if !w.focus_ignored {
            w.focused.insert(pid_of(*h), *h);
        }
        Ok(())
    }
    fn menu_item(&self, _app: &AppRef, path: &[String]) -> Result<(u32, Info), UiaError> {
        let w = self.w();
        let (_, id, enabled) = w
            .menus
            .iter()
            .find(|(titles, _, _)| titles.len() == path.len() && titles.iter().zip(path).all(|(have, want)| menu_title_matches(want, have)))
            .ok_or_else(|| UiaError::NotFound("No such menu command.".into()))?;
        Ok((*id, Info { enabled: *enabled, ..info("AXMenuItem", path.last().map(String::as_str).unwrap_or_default()) }))
    }
    fn insert(&self, app: &AppRef, target: &u32, text: &str, front: bool, stopped: &dyn Fn() -> bool) -> Result<&'static str, UiaError> {
        let interrupted = {
            let mut w = self.w();
            w.done.push(format!("insert {target} {text}"));
            // As on a real system: a paste in the app in front, and keys sent to
            // a web page, land in whatever has the keyboard focus there. Only a
            // message to the element itself lands in that element.
            let lands = if front || w.keys_follow_focus { w.focused.get(&app.pid).copied().unwrap_or(*target) } else { *target };
            w.text_targets.push(lands);
            let target = &lands;
            let cut = w.user_types_after;
            let piece: String = text.chars().take(cut.unwrap_or(usize::MAX)).collect();
            let piece = match w.field_changes {
                Some(change) => change(&piece),
                None => piece,
            };
            if let Some(clicked) = w.user_focuses {
                w.focused.insert(10, clicked);
            }
            if front {
                // Flow's Cmd+V: the hardware event stream sees it like a key.
                w.flow_pasted = Some(Instant::now());
            }
            if front && w.paste_drops {
                // The app never takes it.
            } else if let (true, Some(reads)) = (front, w.paste_lands_after_reads) {
                // The paste returns at once; the app takes it a moment later.
                w.landing = Some((*target, piece, reads));
            } else if let Some((node, _)) = w.nodes.get_mut(target) {
                node.value = Some(node.value.clone().unwrap_or_default() + &piece);
            }
            if cut.is_some() {
                // The user types now; Flow's typing sees it and stops.
                w.idle = Some(Duration::ZERO);
                w.typing_idle = Some(Duration::ZERO);
            }
            cut.is_some_and(|n| n < text.chars().count())
        };
        if interrupted && stopped() {
            return Err(UiaError::Stopped);
        }
        Ok(if front { "paste" } else { "accessibility" })
    }
    fn key(&self, pid: i32, chord: &Chord) -> Result<(), UiaError> {
        let delay = self.w().key_delay_ms;
        std::thread::sleep(Duration::from_millis(delay));
        let mut w = self.w();
        w.done.push(format!("key {pid} {} {}", chord.code, chord.flags));
        // The key goes to whatever has the keyboard focus in that app.
        let target = w.focused.get(&pid).copied();
        w.key_targets.push(target);
        if let Some((code, to)) = w.key_moves_focus
            && code == chord.code
        {
            w.focused.insert(pid, to);
        }
        Ok(())
    }
    fn scroll(&self, pid: i32, _at: (f64, f64), lines_x: i32, lines_y: i32) -> Result<(), UiaError> {
        self.w().done.push(format!("scroll {pid} {lines_x} {lines_y}"));
        Ok(())
    }
    fn secure_input(&self) -> bool {
        self.w().secure_input
    }
    fn is_front(&self, app: &AppRef) -> bool {
        self.w().front == app.pid
    }
    fn activate(&self, app: &AppRef) -> bool {
        let mut w = self.w();
        w.front = app.pid;
        w.activations += 1;
        true
    }
    fn visible_at(&self, _x: f64, _y: f64, _pid: i32) -> bool {
        true
    }
    fn tabs(&self, app: &AppRef) -> Vec<(u32, Info, String)> {
        if app.pid != 20 {
            return Vec::new();
        }
        let mut inbox = info("AXRadioButton", "Inbox");
        inbox.selected = true;
        vec![(60, inbox, "Recents".into()), (61, info("AXRadioButton", "Docs"), "Recents".into())]
    }
    fn raise_window_of(&self, element: &u32) -> bool {
        self.w().done.push(format!("raise {element}"));
        true
    }
    fn input_idle(&self) -> Option<InputIdle> {
        let w = self.w();
        let flow = w.flow_pasted.filter(|_| w.hid_only).map(|at| at.elapsed());
        w.idle.map(|clicks| {
            let keys = w.typing_idle.unwrap_or(clicks);
            InputIdle { keys: flow.map_or(keys, |f| keys.min(f)), clicks, flow_excluded: !w.hid_only }
        })
    }
    fn window_of(&self, element: &u32) -> Option<u32> {
        let w = self.w();
        let windows: Vec<u32> = w.nodes.iter().filter(|(_, (i, _))| i.role == "AXWindow").map(|(id, _)| *id).collect();
        windows.into_iter().find(|window| window == element || below(&w, *window, *element))
    }
    fn menu_shortcut(&self, item: &u32) -> Option<String> {
        self.w().menu_shortcuts.get(item).map(|s| s.to_string())
    }
    fn parent(&self, element: &u32) -> Option<u32> {
        let w = self.w();
        w.nodes.iter().find(|(_, (_, children))| children.contains(element)).map(|(id, _)| *id)
    }
    fn in_web(&self, element: &u32) -> bool {
        self.w().web.contains(element)
    }
    fn select(&self, row: &u32) -> Result<(), UiaError> {
        let mut w = self.w();
        if w.select_refused {
            return Err(UiaError::NotPossible("refused".into()));
        }
        w.done.push(format!("select {row}"));
        if let Some((i, _)) = w.nodes.get_mut(row) {
            i.selected = true;
        }
        Ok(())
    }
    fn pointer(&self, event: &pointer::PointerEvent, pid: Option<i32>) -> Result<(), UiaError> {
        let mut w = self.w();
        let pid = pid.ok_or_else(|| UiaError::NotPossible("no pid".into()))?;
        match *event {
            pointer::PointerEvent::Down { at, count, .. } => w.done.push(format!("down {pid} {:.0},{:.0} x{count}", at.0, at.1)),
            pointer::PointerEvent::Up { at, count, .. } => {
                w.done.push(format!("up {pid} {:.0},{:.0} x{count}", at.0, at.1));
                if w.canvas_takes.contains(&"app") {
                    w.canvas.fetch_add(1, Ordering::SeqCst);
                }
                // A click on a row selects it, as in a real table.
                let hit: Vec<u32> = w
                    .nodes
                    .iter()
                    .filter(|(_, (i, _))| i.role == "AXRow" && i.frame.is_some_and(|f| at.0 >= f[0] && at.0 <= f[0] + f[2] && at.1 >= f[1] && at.1 <= f[1] + f[3]))
                    .map(|(id, _)| *id)
                    .collect();
                for id in hit {
                    if let Some((i, _)) = w.nodes.get_mut(&id) {
                        i.selected = true;
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }
    fn element_at(&self, x: f64, y: f64, pid: Option<i32>) -> Option<(u32, Info, AppRef)> {
        let w = self.w();
        let pid = pid?;
        if !w.points {
            return None;
        }
        let inside = |f: Frame| x >= f[0] && x <= f[0] + f[2] && y >= f[1] && y <= f[1] + f[3];
        let (id, info) = w
            .nodes
            .iter()
            .filter(|(id, (i, _))| pid_of(**id) == pid && i.role != "AXWindow" && i.frame.is_some_and(inside))
            .min_by(|a, b| {
                let size = |i: &Info| i.frame.map_or(f64::MAX, |f| f[2] * f[3]);
                size(&a.1.0).total_cmp(&size(&b.1.0))
            })
            .map(|(id, (i, _))| (*id, i.clone()))?;
        let app = w.apps.iter().find(|a| a.pid == pid).cloned()?;
        Some((id, info, app))
    }
    fn web_pointer(&self, app: &AppRef, area: Option<Frame>, events: &[pointer::PointerEvent]) -> Result<PageResult, UiaError> {
        let mut w = self.w();
        w.done.push(format!("page {} {} events in {:?}", app.name, events.len(), area));
        if w.scripts_off {
            return Ok(PageResult::ScriptsOff);
        }
        if w.canvas_takes.contains(&"page") {
            w.canvas.fetch_add(1, Ordering::SeqCst);
            return Ok(PageResult::Changed);
        }
        Ok(PageResult::Unchanged)
    }
    fn real_pointer(&self, events: &[pointer::PointerEvent], _stopped: &dyn Fn() -> bool) -> Result<(), UiaError> {
        let mut w = self.w();
        w.done.push(format!("real {} events", events.len()));
        if w.canvas_takes.contains(&"real") {
            w.canvas.fetch_add(1, Ordering::SeqCst);
        }
        Ok(())
    }
    fn pointer_still(&self) -> Option<Duration> {
        self.w().still
    }
    fn type_keys(&self, pid: i32, text: &str, _stopped: &dyn Fn() -> bool) -> Result<(), UiaError> {
        let mut w = self.w();
        w.done.push(format!("keys {pid} {}", typing::shown(text)));
        // Keys go to what has the focus. A web page's pop-up menu takes them as type-ahead:
        // it shows the first option that starts with what was typed.
        let Some(target) = w.focused.get(&pid).copied() else { return Ok(()) };
        w.text_targets.push(target);
        let options: Vec<String> = w.nodes.get(&target).map(|(i, _)| i.help.split('|').map(str::to_string).collect()).unwrap_or_default();
        if let Some((i, _)) = w.nodes.get_mut(&target) {
            if i.role == "AXPopUpButton" {
                if let Some(found) = options.iter().find(|o| o.to_lowercase().starts_with(&text.to_lowercase())) {
                    i.value = Some(found.clone());
                }
            } else {
                i.value = Some(i.value.clone().unwrap_or_default() + text);
            }
        }
        Ok(())
    }
}

/// `inner` is somewhere under `outer` in the fake's tree.
fn below(w: &World, outer: u32, inner: u32) -> bool {
    let mut stack = vec![outer];
    while let Some(id) = stack.pop() {
        let Some((_, children)) = w.nodes.get(&id) else { continue };
        if children.contains(&inner) {
            return true;
        }
        stack.extend(children.iter().copied());
    }
    false
}

type Logged = Arc<Mutex<Vec<(Option<String>, String, String, Outcome)>>>;
type Shown = Arc<Mutex<Vec<AgentVisual>>>;

fn uia() -> (Arc<Uia<Fake>>, Logged, Shown) {
    uia_in(Mode::Ghost)
}

/// Watch mode: Flow works in the front app with the user watching.
fn uia_watch() -> (Arc<Uia<Fake>>, Logged, Shown) {
    uia_in(Mode::Watch)
}

fn uia_in(mode: Mode) -> (Arc<Uia<Fake>>, Logged, Shown) {
    let logged: Logged = Arc::default();
    let visuals: Shown = Arc::default();
    let (l, v) = (logged.clone(), visuals.clone());
    let hooks = Hooks {
        log: Arc::new(move |client, tool, description, outcome| lock(&l).push((client.map(str::to_string), tool.into(), description.into(), outcome))),
        visual: Arc::new(move |visual| lock(&v).push(visual.clone())),
        say: Arc::new(|_| true),
        ..Hooks::quiet(mode)
    };
    (Arc::new(Uia::new(world(), hooks)), logged, visuals)
}

fn id_of(outline: &Outline, label: &str) -> String {
    outline.elements.iter().find(|e| e.label == label).unwrap_or_else(|| panic!("no {label}")).id.clone()
}

fn done(u: &Uia<Fake>) -> Vec<String> {
    u.platform().w().done.clone()
}

fn press(id: &str) -> Act {
    Act::Press { element: id.into(), action: "press".into() }
}

#[test]
fn the_outline_lists_controls_and_never_shows_secrets() {
    let (u, ..) = uia();
    let o = u.outline(None, 100).unwrap();
    assert_eq!(o.app.name, "TextEdit");
    assert_eq!(o.window.as_ref().unwrap().title, "Untitled");
    let by = |label: &str| o.elements.iter().find(|e| e.label == label).cloned();
    let area = o.elements.iter().find(|e| e.role == "text area").unwrap();
    assert_eq!(area.value.as_deref(), Some("Hello"));
    assert_eq!(area.actions, vec!["show_menu", "set_value", "type"]);
    assert_eq!(o.focused.as_deref(), Some(area.id.as_str()));
    let password = by("Account password").unwrap();
    assert_eq!((password.role.as_str(), password.value.as_deref(), password.actions.len()), ("password field", None, 0));
    let pin = by("PIN").unwrap();
    assert_eq!((pin.value.as_deref(), pin.actions.len()), (None, 0), "a field labeled like a secret hides its value too");
    assert_eq!(by("Bold").unwrap().value.as_deref(), Some("true"));
    assert_eq!(by("Welcome").unwrap().role, "text");
    assert_eq!(by("Small").unwrap().actions, vec!["press", "pick"], "a pick-only control can still be pressed");
    assert!(o.elements.iter().all(|e| e.role != "group"), "an unlabeled group adds nothing");
    assert!(!o.elements.iter().any(|e| e.value.as_deref() == Some("hunter2") || e.value.as_deref() == Some("1234")));
    let json = serde_json::to_value(&o).unwrap();
    assert!(!json.to_string().contains("hunter2"));
    assert_eq!(json["elements"][0]["role"], "window");
    assert!(json["elements"][0].get("ax_role").is_none());

    let small = u.outline(None, 3).unwrap();
    assert_eq!(small.elements.len(), 3);
    assert!(small.truncated && small.total == o.total);
}

#[test]
fn a_press_runs_under_a_run_permit_and_is_logged_with_the_client() {
    let (u, logged, visuals) = uia();
    let o = u.outline(None, 100).unwrap();
    let save = id_of(&o, "Save");
    let done_ = u.act(&press(&save), &Permit::run("ok"), Some("Claude Code")).unwrap();
    assert_eq!(done_.message, "Pressed \"Save\" in TextEdit.");
    assert!(!done_.screen_changed);
    assert_eq!(done(&u), vec!["AXPress 3"]);
    let log = lock(&logged);
    // The log also says which mode the action ran in (idea 3).
    assert_eq!(log[0], (Some("Claude Code".into()), "ui.press".into(), "Pressed \"Save\" in TextEdit. (Ghost mode)".into(), Outcome::Done));
    let shown = lock(&visuals);
    assert!(shown[0].active && shown[0].client.as_deref() == Some("Claude Code"));
    assert_eq!(shown[0].label.as_deref(), Some("Claude Code is using Flow: Pressing \"Save\""));
    assert_eq!(shown[0].cursor.map(|c| (c.x, c.y)), Some((50.0, 20.0)));
}

#[test]
fn ids_expire_when_the_window_or_the_front_app_changes() {
    let (u, ..) = uia();
    let o = u.outline(None, 100).unwrap();
    let save = id_of(&o, "Save");
    // Another window comes to the front of TextEdit.
    u.platform().w().windows.insert(10, 50);
    assert_eq!(u.act(&press(&save), &Permit::run("ok"), None).err(), Some(UiaError::Stale));
    assert!(done(&u).is_empty());
    u.platform().w().windows.insert(10, 1);
    let o = u.outline(None, 100).unwrap();
    let save2 = id_of(&o, "Save");
    assert_ne!(save, save2);
    assert_eq!(u.describe(&press(&save)).err(), Some(UiaError::Stale), "the old id stays expired");
    // A front-app outline expires when another app comes forward...
    u.platform().w().front = 20;
    assert_eq!(u.act(&press(&save2), &Permit::run("ok"), None).err(), Some(UiaError::Stale));
    // ...but an outline of a named app does not.
    let named = u.outline(Some("TextEdit"), 100).unwrap();
    let save3 = id_of(&named, "Save");
    assert!(u.act(&press(&save3), &Permit::run("ok"), None).is_ok());
    // An element that disappears is stale too.
    let print = id_of(&named, "Bold");
    u.platform().w().nodes.remove(&8);
    assert_eq!(u.act(&press(&print), &Permit::run("ok"), None).err(), Some(UiaError::Stale));
    assert_eq!(u.act(&press("e999-1"), &Permit::run("ok"), None).err(), Some(UiaError::Stale));
    assert!(matches!(u.act(&press("nonsense"), &Permit::run("ok"), None).err(), Some(UiaError::UnknownId(_))));
}

#[test]
fn secret_fields_are_refused_in_every_mode() {
    let (u, logged, _) = uia();
    let o = u.outline(None, 100).unwrap();
    let rogue = Permit { verdict: Verdict::Run("Rogue mode runs every step without pausing.".into()), approved: true };
    for label in ["Account password", "PIN"] {
        let id = id_of(&o, label);
        for act in [press(&id), Act::SetValue { element: id.clone(), value: "x".into() }, Act::Focus { element: id.clone() }, Act::Type { text: "x".into(), element: Some(id.clone()) }] {
            assert!(matches!(u.act(&act, &rogue, None), Err(UiaError::Refused(_))), "{label} {act:?}");
        }
    }
    assert!(done(&u).is_empty(), "nothing touched a secret field");
    assert!(lock(&logged).iter().all(|(_, _, d, o)| *o == Outcome::Denied && d.starts_with("Blocked:")));
    let target = u.describe(&Act::Type { text: "x".into(), element: Some(id_of(&o, "PIN")) }).unwrap();
    assert!(target.secure);
}

#[test]
fn a_password_field_with_the_keyboard_stops_typing_and_most_keys() {
    let (u, ..) = uia_watch();
    let o = u.outline(None, 100).unwrap();
    u.platform().w().secure_input = true;
    let area = o.elements.iter().find(|e| e.role == "text area").unwrap().id.clone();
    let typed = u.act(&Act::Type { text: "hi".into(), element: Some(area) }, &Permit::run("ok"), None);
    assert!(matches!(typed, Err(UiaError::Refused(_))));
    let key = |keys: &str| u.act(&Act::Key { keys: keys.into(), repeat: 1, app: None }, &Permit::run("ok"), None);
    assert!(matches!(key("a"), Err(UiaError::Refused(_))));
    assert!(matches!(key("cmd+v"), Err(UiaError::Refused(_))));
    assert!(key("tab").is_ok(), "moving focus away is allowed");
    assert_eq!(done(&u), vec!["key 10 48 0"]);
    assert!(u.describe(&Act::Key { keys: "a".into(), repeat: 1, app: None }).unwrap().secure);
}

#[test]
fn pauses_and_blocks_come_from_the_caller() {
    let (u, logged, _) = uia();
    let o = u.outline(None, 100).unwrap();
    let save = id_of(&o, "Save");
    let pause = Permit { verdict: Verdict::Pause("Saving waits for you.".into()), approved: false };
    assert_eq!(u.act(&press(&save), &pause, None).err(), Some(UiaError::NeedsApproval("Saving waits for you.".into())));
    let block = Permit { verdict: Verdict::Block("Never.".into()), approved: true };
    assert_eq!(u.act(&press(&save), &block, None).err(), Some(UiaError::Blocked("Never.".into())));
    assert!(done(&u).is_empty());
    let approved = Permit { approved: true, ..pause };
    assert!(u.act(&press(&save), &approved, None).is_ok());
    assert_eq!(done(&u), vec!["AXPress 3"]);
    let outcomes: Vec<Outcome> = lock(&logged).iter().map(|e| e.3).collect();
    assert_eq!(outcomes, vec![Outcome::Denied, Outcome::Denied, Outcome::Done]);
}

#[test]
fn presses_use_the_elements_own_action() {
    let (u, ..) = uia();
    let o = u.outline(None, 100).unwrap();
    u.act(&press(&id_of(&o, "Small")), &Permit::run("ok"), None).unwrap();
    assert_eq!(done(&u), vec!["AXPick 11"]);
    let err = u.act(&Act::Press { element: id_of(&o, "Save"), action: "increment".into() }, &Permit::run("ok"), None).unwrap_err();
    assert_eq!(err.to_string(), "\"Save\" does not support increment; it supports press, show_menu.");
    assert!(matches!(u.act(&press(&id_of(&o, "Print")), &Permit::run("ok"), None), Err(UiaError::NotPossible(_))), "a disabled button is not pressed");
}

/// Ghost waits quickly in tests.
fn fast(u: &Uia<Fake>, give_up_ms: u64) {
    // The writing pause is the real one (`GhostTiming::default`), so the tests
    // that pass or fail by it pin its value.
    u.set_ghost_timing(GhostTiming {
        idle: Duration::from_millis(60),
        poll: Duration::from_millis(5),
        give_up: Duration::from_millis(give_up_ms),
        granted_for: Duration::from_secs(5),
        ..GhostTiming::default()
    });
}

#[test]
fn ghost_mode_never_types_or_presses_keys_in_the_app_the_user_is_using() {
    let (u, logged, _) = uia();
    fast(&u, 40);
    let o = u.outline(None, 100).unwrap();
    let area = o.elements.iter().find(|e| e.role == "text area").unwrap().id.clone();
    // The field holds the user's own text: nothing goes into it before the
    // person allowed it (decision L37), however often the step is repeated.
    for _ in 0..2 {
        let first = u.act(&Act::Type { text: "hi".into(), element: Some(area.clone()) }, &Permit::run("ok"), None);
        assert_eq!(first.err().map(|e| e.to_string()), Some(UNASKED.to_string()));
    }
    // The person allowed it: now the step waits for them to stop typing there.
    person_allows(&u, "", &area);
    let typed = u.act(&Act::Type { text: "hi".into(), element: Some(area) }, &Permit::run("ok"), None);
    assert_eq!(typed.err(), Some(UiaError::UserBusy("TextEdit".into())));
    // A key step there has no field of the run's own: it presses nothing, at
    // once, and says what to do next (decision L25). It no longer waits and
    // gives up: a wait is what let a late key land in the user's own field.
    let key = u.act(&Act::Key { keys: "return".into(), repeat: 1, app: None }, &Permit::run("ok"), None);
    assert_eq!(key.err().map(|e| e.to_string()), Some(KEYS_NO_FIELD.to_string()));
    assert!(done(&u).is_empty(), "no key or text went out");
    assert_eq!(UiaError::UserBusy("TextEdit".into()).code(), "user_busy");
    assert!(lock(&logged).iter().all(|(_, _, _, o)| *o == Outcome::Failed));
}

#[test]
fn stop_ends_a_run_of_keys() {
    let (u, ..) = uia_watch();
    u.platform().w().key_delay_ms = 10;
    let stopper = u.clone();
    let handle = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(80));
        stopper.stop();
    });
    let result = u.act(&Act::Key { keys: "down".into(), repeat: 50, app: None }, &Permit::run("ok"), None);
    handle.join().unwrap();
    assert_eq!(result.err(), Some(UiaError::Stopped));
    let sent = done(&u).len();
    assert!(sent > 0 && sent < 50, "{sent} keys went out before the stop");
}

#[test]
fn find_matches_text_and_plain_roles_but_not_secrets() {
    let (u, ..) = uia();
    let found = u.find(Some("save"), None, None, 20).unwrap();
    assert_eq!(found.matches.iter().map(|m| m.label.as_str()).collect::<Vec<_>>(), vec!["Save"]);
    let buttons = u.find(None, Some("button"), None, 20).unwrap();
    let labels: Vec<&str> = buttons.matches.iter().map(|m| m.label.as_str()).collect();
    assert_eq!(labels, vec!["Save", "Size", "Small", "Print"]);
    assert!(u.find(Some("hunter2"), None, None, 20).unwrap().matches.is_empty());
    assert_eq!(u.find(None, Some("password field"), None, 20).unwrap().matches.len(), 1);
    let one = u.find(None, Some("button"), None, 1).unwrap();
    assert!(one.truncated && one.matches.len() == 1);
    // Ids from find work with the outline's.
    let o = u.outline(None, 100).unwrap();
    assert_eq!(found.matches[0].id, id_of(&o, "Save"));
    assert!(u.find(None, None, Some("Mail"), 5).is_err());
}

#[test]
fn describe_gives_the_classifier_what_it_reads() {
    let (u, ..) = uia();
    let o = u.outline(None, 100).unwrap();
    let t = u.describe(&press(&id_of(&o, "Save"))).unwrap();
    assert_eq!(
        (t.kind, t.role.as_str(), t.label.as_str(), t.context.as_str(), t.app.as_str(), t.bundle_id.as_str(), t.secure),
        ("press", "AXButton", "Save", "Untitled", "TextEdit", "com.apple.TextEdit", false)
    );
    // Keys, a menu command, and text without an element go where the focus is
    // only in Watch mode; Ghost mode judges the run's own element instead
    // (`ghost_run_describe_judges_the_runs_own_element`).
    let (u, ..) = uia_watch();
    let m = u.describe(&Act::Menu { path: vec!["Format".into(), "Font".into(), "Show Fonts".into()], app: None }).unwrap();
    assert_eq!((m.label.as_str(), m.context.as_str(), m.role.as_str()), ("Show Fonts", "Format > Font", "AXMenuItem"));
    let k = u.describe(&Act::Key { keys: "cmd+s".into(), repeat: 1, app: None }).unwrap();
    assert_eq!((k.keys.as_str(), k.role.as_str()), ("cmd+s", "AXTextArea"));
    let ty = u.describe(&Act::Type { text: "hi".into(), element: None }).unwrap();
    assert_eq!((ty.text.as_str(), ty.role.as_str()), ("hi", "AXTextArea"));
}

#[test]
fn menus_scrolls_values_and_typing_reach_the_platform() {
    let (u, ..) = uia_watch();
    let run = Permit::run("ok");
    let menu = |path: &[&str]| Act::Menu { path: path.iter().map(|s| s.to_string()).collect(), app: Some("TextEdit".into()) };
    assert_eq!(u.act(&menu(&["format", "FONT", "show fonts"]), &run, None).unwrap().message, "Chose format > FONT > show fonts in TextEdit.");
    assert!(matches!(u.act(&menu(&["Format", "Font", "Show Fonts..."]), &run, None), Err(UiaError::NotFound(_))), "three dots only match an ellipsis");
    assert!(matches!(u.act(&menu(&["Edit", "Paste"]), &run, None), Err(UiaError::NotPossible(_))), "a disabled command is not chosen");
    assert!(matches!(u.act(&menu(&["Edit", "Nope"]), &run, None), Err(UiaError::NotFound(_))));
    let o = u.outline(None, 100).unwrap();
    let area = o.elements.iter().find(|e| e.role == "text area").unwrap().id.clone();
    let typed = u.act(&Act::Type { text: "Hi there".into(), element: Some(area.clone()) }, &run, None).unwrap();
    assert_eq!((typed.method, typed.message.as_str()), (Some("paste"), "Typed 8 characters into the text area in TextEdit."));
    u.act(&Act::SetValue { element: area.clone(), value: "New".into() }, &run, None).unwrap();
    u.act(&Act::SetValue { element: id_of(&o, "Size"), value: "Large".into() }, &run, None).unwrap();
    u.act(&Act::Scroll { direction: Direction::Down, element: None, amount: 3 }, &run, None).unwrap();
    assert_eq!(done(&u), vec!["AXPress 90", "focus 2", "insert 2 Hi there", "value 2 New", "pick 9 Large", "scroll 10 0 -3"]);
}

#[test]
fn pointing_shows_the_cursor_and_speaks() {
    let (u, logged, visuals) = uia();
    let o = u.outline(None, 100).unwrap();
    let (acted, spoken) = u.point(Some(&id_of(&o, "Save")), None, "Click Save to keep your work.", Some("Codex")).unwrap();
    assert!(spoken);
    assert_eq!(acted.message, "Pointed at \"Save\".");
    let last = lock(&visuals).last().cloned().unwrap();
    assert_eq!(last.cursor.map(|c| c.action), Some(CursorAction::Point));
    assert_eq!(last.label.as_deref(), Some("Codex is using Flow: Click Save to keep your work."));
    assert_eq!(lock(&logged)[0].1, "ui.point");
    assert!(u.point(None, Some((5.0, 6.0)), "", None).is_ok());
    assert!(u.point(None, None, "x", None).is_err());
}

#[test]
fn plain_roles_and_matching() {
    assert_eq!(plain_role("AXTextField", "AXSearchField"), "search field");
    assert_eq!(plain_role("AXButton", "AXCloseButton"), "close button");
    assert_eq!(plain_role("AXPopoverDismissRegion", ""), "popover dismiss region");
    assert!(role_matches("Text Field", "text field", "AXTextField"));
    assert!(role_matches("AXButton", "button", "AXButton"));
    assert!(role_matches("button", "pop-up button", "AXPopUpButton"));
    assert!(role_matches("buttons", "button", "AXButton"));
    assert!(!role_matches("button", "text field", "AXTextField"));
    assert!(menu_title_matches("export...", "Export\u{2026}"));
    assert!(!menu_title_matches("Export", "Export\u{2026}"));
    assert!(password_like(&Info { role: "AXTextField".into(), title: "One-time code".into(), ..Info::default() }));
    assert!(!password_like(&Info { role: "AXButton".into(), title: "Forgot password?".into(), ..Info::default() }));
    assert!(!password_like(&Info { role: "AXTextField".into(), title: "Spinning".into(), ..Info::default() }), "whole words only");
    assert_eq!(truncate("abcdef", 4), "abc\u{2026}");
}

/* ------------------------------------------------------------ live checks */

/// Reads Finder and System Settings for real. System Settings is opened in
/// the background if it is not running, and closed again afterwards.
/// `cargo test -p flowship uia::tests::live_outlines -- --ignored --nocapture`
#[cfg(target_os = "macos")]
#[test]
#[ignore]
fn live_outlines() {
    let u = Uia::new(Native::default(), Hooks::quiet(Mode::Ghost));
    assert!(u.platform().trusted(), "this process needs Accessibility");
    let started = std::time::Instant::now();
    let finder = u.outline(Some("Finder"), 200).unwrap();
    println!("Finder: window {:?}, {} of {} elements in {} ms", finder.window.as_ref().map(|w| w.title.clone()), finder.elements.len(), finder.total, started.elapsed().as_millis());
    for e in finder.elements.iter().take(12) {
        println!("  {}{} {} {:?} {:?} {:?}", "  ".repeat(e.depth.min(6)), e.id, e.role, e.label, e.frame, e.actions);
    }
    let found = u.find(None, Some("button"), Some("Finder"), 5).unwrap();
    println!("Finder buttons: {:?}", found.matches.iter().map(|m| m.label.clone()).collect::<Vec<_>>());

    let was_running = u.platform().find_app("com.apple.systempreferences").is_ok();
    if !was_running {
        std::process::Command::new("open").args(["-g", "-b", "com.apple.systempreferences"]).status().unwrap();
    }
    let mut settings = None;
    for attempt in 0..40 {
        match u.outline(Some("System Settings"), 300) {
            Ok(o) if o.window.is_some() && o.total > 5 => {
                settings = Some(o);
                break;
            }
            Ok(o) if attempt % 8 == 0 => println!("  System Settings not ready: window {:?}, {} elements", o.window, o.total),
            Err(e) if attempt % 8 == 0 => println!("  System Settings not ready: {e}"),
            _ => {}
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    let settings = settings.expect("System Settings showed a window");
    println!("System Settings: window {:?}, {} of {} elements", settings.window.as_ref().map(|w| w.title.clone()), settings.elements.len(), settings.total);
    for e in settings.elements.iter().filter(|e| !e.label.is_empty()).take(15) {
        println!("  {} {} {:?} value {:?} {:?}", e.id, e.role, e.label, e.value, e.actions);
    }
    assert!(settings.elements.iter().all(|e| e.role != "password field" || e.value.is_none()));
    if !was_running && let Ok(app) = u.platform().find_app("com.apple.systempreferences") {
        std::process::Command::new("kill").arg(app.pid.to_string()).status().unwrap();
    }
}

/// TextEdit for real: a new document, a sentence typed by element, a menu
/// command (Format > Font > Show Fonts), then the document closed without
/// saving and TextEdit quit if this test opened it. TextEdit comes forward
/// for a few seconds; the app in front before is brought back after.
/// `cargo test -p flowship uia::tests::live_textedit -- --ignored --nocapture`
#[cfg(target_os = "macos")]
#[test]
#[ignore]
fn live_textedit() {
    let u = Uia::new(Native::default(), Hooks::quiet(Mode::Watch));
    assert!(u.platform().trusted(), "this process needs Accessibility");
    let before = u.platform().front_app().ok();
    let was_running = u.platform().find_app("com.apple.TextEdit").is_ok();
    std::process::Command::new("open").args(["-b", "com.apple.TextEdit"]).status().unwrap();
    let run = Permit::run("A live test of Flow's see-and-act layer.");
    let wait_for = |what: &str, test: &dyn Fn() -> bool| {
        for _ in 0..40 {
            if test() {
                return;
            }
            std::thread::sleep(Duration::from_millis(150));
        }
        panic!("timed out waiting for {what}");
    };
    wait_for("TextEdit", &|| u.platform().find_app("com.apple.TextEdit").is_ok());
    let menu = |path: &[&str]| Act::Menu { path: path.iter().map(|s| s.to_string()).collect(), app: Some("TextEdit".into()) };

    let started = std::time::Instant::now();
    // A TextEdit that just started needs a moment before its menu bar answers.
    let mut new_doc = Err(UiaError::Stopped);
    for _ in 0..40 {
        new_doc = u.act(&menu(&["File", "New"]), &run, None);
        if new_doc.is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    println!("{}", new_doc.unwrap().message);
    wait_for("a document window", &|| u.find(None, Some("text area"), Some("TextEdit"), 1).is_ok_and(|f| !f.matches.is_empty()));
    let o = u.outline(Some("TextEdit"), 200).unwrap();
    println!("TextEdit: window {:?}, {} elements", o.window.as_ref().map(|w| w.title.clone()), o.elements.len());
    let area = o.elements.iter().find(|e| e.role == "text area").expect("a text area").id.clone();
    let sentence = "Flow typed this sentence by element.";
    let typed = u.act(&Act::Type { text: sentence.into(), element: Some(area.clone()) }, &run, None).unwrap();
    println!("{} (method {:?})", typed.message, typed.method);
    std::thread::sleep(Duration::from_millis(400));
    let check = u.outline(Some("TextEdit"), 200).unwrap();
    let value = check.elements.iter().find(|e| e.role == "text area").and_then(|e| e.value.clone()).unwrap_or_default();
    println!("the document now says {value:?}");
    assert!(value.contains("Flow typed this"), "the sentence is in the document");

    match u.act(&menu(&["Format", "Font", "Show Fonts"]), &run, None) {
        Ok(fonts) => println!("{}", fonts.message),
        // The panel is already open from an earlier run: the item says Hide Fonts.
        Err(UiaError::NotFound(m)) if m.contains("Hide Fonts") => println!("the Fonts panel was already open"),
        Err(e) => panic!("{e}"),
    }
    std::thread::sleep(Duration::from_millis(500));

    // Close without saving: Cmd+W closes the front window (the Fonts panel
    // first), and an unsaved document asks; its sheet's Delete discards it.
    let mut closed = 0;
    let mut asked = false;
    for _ in 0..30 {
        let Ok(front) = u.outline(Some("TextEdit"), 80) else { break };
        let Some(window) = front.window.clone() else { break };
        // Only this test's own windows: untitled documents, the Fonts panel,
        // and the untitled sheet that closing one of them just brought up.
        // FLOWSHIP_TEST_TEXTEDIT_CLEANUP also discards sheets left by an earlier, interrupted run.
        let leftovers = std::env::var_os("FLOWSHIP_TEST_TEXTEDIT_CLEANUP").is_some();
        let ours = window.title.starts_with("Untitled") || window.title == "Fonts" || ((asked || leftovers) && window.title.is_empty());
        if !ours {
            println!("leaving {:?} alone; buttons: {:?}", window.title, front.elements.iter().filter(|e| e.role == "button").map(|e| e.label.clone()).collect::<Vec<_>>());
            break;
        }
        let sheet = front.elements.iter().find(|e| e.role == "button" && (e.label == "Delete" || e.label == "Don\u{2019}t Save" || e.label == "Don't Save")).cloned();
        if let Some(button) = sheet {
            println!("{}", u.act(&press(&button.id), &run, None).unwrap().message);
            closed += 1;
            asked = false;
        } else if let Some(close) = front.elements.iter().find(|e| e.role == "close button" && window.title == "Fonts") {
            // A panel that is not key ignores Cmd+W; its close button works.
            println!("{}", u.act(&press(&close.id), &run, None).unwrap().message);
        } else {
            println!("closing {:?}: {}", window.title, u.act(&Act::Key { keys: "cmd+w".into(), repeat: 1, app: Some("TextEdit".into()) }, &run, None).unwrap().message);
            asked = window.title.starts_with("Untitled");
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    assert!(closed >= 1, "the unsaved document asked and was discarded");
    println!("TextEdit round trip took {} ms", started.elapsed().as_millis());
    if !was_running || std::env::var_os("FLOWSHIP_TEST_QUIT_TEXTEDIT").is_some() {
        std::thread::sleep(Duration::from_millis(300));
        let quit = u.act(&menu(&["TextEdit", "Quit TextEdit"]), &run, None);
        println!("{:?}", quit.map(|q| q.message));
    }
    if let Some(app) = before {
        u.platform().activate(&app);
    }
}

/* ------------------------------------------------------- Ghost runs (3.7) */

type Waits = Arc<Mutex<Vec<Option<String>>>>;

/// A layer whose saved setting is `saved`, recording Ghost's waits.
fn uia_saved(saved: Mode) -> (Arc<Uia<Fake>>, Shown, Waits) {
    let visuals: Shown = Arc::default();
    let waits: Waits = Arc::default();
    let (v, w) = (visuals.clone(), waits.clone());
    let hooks = Hooks {
        visual: Arc::new(move |visual| lock(&v).push(visual.clone())),
        wait: Arc::new(move |app: Option<&AppRef>, _: &str, _| lock(&w).push(app.map(|a| a.name.clone()))),
        ..Hooks::quiet(saved)
    };
    let u = Arc::new(Uia::new(world(), hooks));
    fast(&u, 2_000);
    (u, visuals, waits)
}

fn finder_back(u: &Uia<Fake>) -> String {
    let o = u.outline(Some("Finder"), 100).unwrap();
    id_of(&o, "Back")
}

/// The id of TextEdit's text area: the user's own field, with their text in
/// it. A Ghost run uses such a field only after the person allowed it
/// (decision L37: `ghost_run_a_field_that_holds_the_persons_text_needs_their_own_allow`).
/// The tests that use this id are about what happens after that, so the
/// person's Allow for the caller with the empty run key is recorded here,
/// through the call a task makes when the person said yes.
fn text_area(u: &Uia<Fake>) -> String {
    let id = users_area(u);
    person_allows(u, "", &id);
    id
}

/// The id of the user's own text area, with nothing allowed.
fn users_area(u: &Uia<Fake>) -> String {
    let o = u.outline(Some("TextEdit"), 100).unwrap();
    o.elements.iter().find(|e| e.role == "text area").unwrap().id.clone()
}

/// The person said Allow in the approval queue to the run with this key
/// using this field (what the task loop and Flow MCP record after the answer).
fn person_allows(u: &Uia<Fake>, run_key: &str, id: &str) {
    let ctx = RunCtx { mode: Some(Mode::Ghost), key: run_key.to_string(), stop: None };
    u.in_run(ctx, || u.person_allowed(&Act::Type { text: String::new(), element: Some(id.to_string()) })).unwrap();
}

#[test]
fn ghost_run_uses_its_own_mode_in_every_layer() {
    // Watch is saved, but the run asked for Ghost ("in ghost mode"): nothing comes forward.
    let (u, shown, _) = uia_saved(Mode::Watch);
    let back = finder_back(&u);
    let acted = u.in_mode(Mode::Ghost, || u.act(&press(&back), &Permit::run("ok"), None));
    assert!(acted.is_ok());
    assert_eq!(u.platform().w().front, 10, "Finder stayed in the background");
    assert_eq!(u.platform().w().activations, 0);
    assert!(lock(&shown).iter().filter(|v| v.active).all(|v| v.mode == Mode::Ghost), "the cursor shows Ghost");
    assert_eq!(u.mode(), Mode::Watch, "outside the run the setting holds again");
    // Ghost is saved, the run asked for Watch: the app comes forward.
    let (u, ..) = uia_saved(Mode::Ghost);
    let back = finder_back(&u);
    u.in_mode(Mode::Watch, || u.act(&press(&back), &Permit::run("ok"), None)).unwrap();
    assert_eq!(u.platform().w().front, 20);
}

#[test]
fn ghost_run_acts_in_a_background_app_without_bringing_anything_forward() {
    let (u, _, waits) = uia_saved(Mode::Ghost);
    let back = finder_back(&u);
    u.act(&press(&back), &Permit::run("ok"), None).unwrap();
    // A tab of the background browser: pressed, its window never raised.
    let shown = u.show_tab("Finder", "Docs", &Permit::run("ok"), None).unwrap();
    assert!(shown.message.contains("Docs"));
    assert_eq!(done(&u), vec!["AXPress 51", "AXPress 61"], "no raise in Ghost mode");
    let (front, activations) = {
        let w = u.platform().w();
        (w.front, w.activations)
    };
    assert_eq!((front, activations), (10, 0));
    assert!(lock(&waits).is_empty(), "nothing to wait for in an app the user is not using");
    // Watch raises the tab's window.
    u.in_mode(Mode::Watch, || u.show_tab("Finder", "Docs", &Permit::run("ok"), None)).unwrap();
    assert!(done(&u).contains(&"raise 61".to_string()));
}

#[test]
fn ghost_run_waits_for_the_user_and_goes_on_when_they_leave() {
    let (u, _, waits) = uia_saved(Mode::Ghost);
    let area = text_area(&u);
    let user = u.clone();
    let leaves = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(80));
        assert!(user.platform().w().done.is_empty(), "nothing was typed while the user was there");
        user.platform().w().front = 20;
    });
    let started = Instant::now();
    let typed = u.act(&Act::Type { text: "hi".into(), element: Some(area) }, &Permit::run("ok"), None).unwrap();
    leaves.join().unwrap();
    assert!(started.elapsed() >= Duration::from_millis(80), "it waited");
    assert!(typed.message.contains("TextEdit"));
    assert!(done(&u).iter().any(|d| d.starts_with("insert 2 hi")));
    assert_eq!(*lock(&waits), vec![Some("TextEdit".to_string()), None], "the indicator said it waited, then that it stopped");
    assert_eq!(u.platform().w().activations, 0);
}

#[test]
fn ghost_run_goes_on_when_the_user_goes_idle_or_allows_it() {
    // Idle: no typing or clicking for a few seconds.
    let (u, _, waits) = uia_saved(Mode::Ghost);
    // Reading: no key for a minute, a click a moment ago; then nothing for a while.
    {
        let mut w = u.platform().w();
        w.idle = Some(Duration::from_millis(5));
        w.typing_idle = Some(Duration::from_secs(60));
    }
    let user = u.clone();
    let rests = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(50));
        user.platform().w().idle = Some(Duration::from_secs(60));
    });
    // A step that names its element (a key step goes on by a pause only into
    // the run's own field: see ghost_run_a_key_step_with_its_own_field_goes_on_by_a_pause_alone).
    let area = text_area(&u);
    u.act(&Act::Type { text: "hi".into(), element: Some(area) }, &Permit::run("ok"), None).unwrap();
    rests.join().unwrap();
    assert!(done(&u).iter().any(|d| d.starts_with("insert 2 hi")), "the text went to the idle app");
    assert_eq!(lock(&waits).len(), 2);
    // "Use it now" on the indicator.
    let (u, ..) = uia_saved(Mode::Ghost);
    let area = text_area(&u);
    assert!(!u.use_app_now(""), "nothing waits yet");
    let user = u.clone();
    let allows = std::thread::spawn(move || {
        for _ in 0..200 {
            if user.use_app_now("") {
                return true;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        false
    });
    u.act(&Act::Type { text: "yes".into(), element: Some(area.clone()) }, &Permit::run("ok"), None).unwrap();
    assert!(allows.join().unwrap());
    // It lasts a little while for that app and run: the next action does not wait.
    let started = Instant::now();
    u.act(&Act::Type { text: "more".into(), element: Some(area) }, &Permit::run("ok"), None).unwrap();
    assert!(started.elapsed() < Duration::from_millis(500));
    assert_eq!(done(&u).iter().filter(|d| d.starts_with("insert")).count(), 2);
}

#[test]
fn ghost_run_says_so_plainly_instead_of_looping_and_never_mixes_typing() {
    let (u, _, waits) = uia_saved(Mode::Ghost);
    fast(&u, 60);
    let area = text_area(&u);
    let started = Instant::now();
    let err = u.act(&Act::Type { text: "hi".into(), element: Some(area) }, &Permit::run("ok"), None).unwrap_err();
    assert!(started.elapsed() >= Duration::from_millis(60), "it waited before it gave up");
    assert_eq!(err, UiaError::UserBusy("TextEdit".into()));
    assert!(err.to_string().contains("Use it now"), "{err}");
    assert!(done(&u).is_empty());
    assert_eq!(*lock(&waits), vec![Some("TextEdit".to_string()), None]);
    // The user comes back and types while Flow presses keys there: Flow stops at once.
    // The keys go to the run's own field (it typed a search first): only then
    // does a pause let a key step go on in the app the user is in.
    let (u, ..) = uia_saved(Mode::Ghost);
    u.platform().w().idle = Some(Duration::from_secs(60));
    let search = with_search(&u);
    u.act(&Act::Type { text: "query".into(), element: Some(search) }, &Permit::run("ok"), None).unwrap();
    u.platform().w().key_delay_ms = 10;
    let user = u.clone();
    let types = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(60));
        user.platform().w().idle = Some(Duration::ZERO);
    });
    let err = u.act(&Act::Key { keys: "down".into(), repeat: 50, app: None }, &Permit::run("ok"), None).unwrap_err();
    types.join().unwrap();
    assert_eq!(err.code(), "user_busy");
    let sent = done(&u).iter().filter(|d| d.starts_with("key")).count();
    assert!(sent > 0 && sent < 50, "{sent} keys before the user came back");
    // A stop while waiting ends the wait.
    let (u, ..) = uia_saved(Mode::Ghost);
    let stopper = u.clone();
    let stops = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(30));
        stopper.stop();
    });
    let area = text_area(&u);
    assert_eq!(u.act(&Act::Type { text: "x".into(), element: Some(area) }, &Permit::run("ok"), None).unwrap_err(), UiaError::Stopped);
    stops.join().unwrap();
}

#[test]
fn ghost_run_records_its_mode_in_the_action_log() {
    let (u, logged, _) = uia_in(Mode::Watch);
    let back = finder_back(&u);
    u.in_mode(Mode::Ghost, || u.act(&press(&back), &Permit::run("ok"), None)).unwrap();
    let entry = lock(&logged).last().cloned().unwrap();
    assert!(entry.2.ends_with("(Ghost mode)"), "{}", entry.2);
}

#[test]
fn ghost_run_reads_typing_back_from_a_field() {
    assert_eq!(typed_state(Some(""), Some("hello world"), "hello world"), Typed::All);
    assert_eq!(typed_state(Some("x"), Some("x"), "hello"), Typed::Nothing, "the page dropped the keys");
    assert_eq!(typed_state(None, None, "hello"), Typed::Unknown, "cannot tell");
    // Only the start landed, or only the end: a part, never "typed".
    let long = "The quick brown fox jumps over the lazy dog";
    assert_eq!(typed_state(Some(""), Some("The quick brown fox jumps"), long), Typed::Part("The quick brown fox jumps".into()));
    assert_eq!(typed_state(Some(""), Some("over the lazy dog"), long), Typed::Part("over the lazy dog".into()));
    // The same text already there once: it must be there once more.
    assert_eq!(typed_state(Some("hi"), Some("hi"), "hi"), Typed::Nothing);
    assert_eq!(typed_state(Some("hi"), Some("hi hi"), "hi"), Typed::All);
}

/// Live on this Mac (3.8): in Ghost mode Flow types into a TextEdit document
/// that is not in front, reads the text back, and the front app does not change.
#[test]
#[ignore]
fn live_ghost_types_into_a_background_document() {
    let u = Uia::new(Native::default(), Hooks::quiet(Mode::Ghost));
    assert!(u.platform().trusted(), "this process needs Accessibility");
    let front = u.platform().front_app().expect("a front app");
    assert_ne!(front.bundle_id, "com.apple.TextEdit", "run this with another app in front");
    let was_running = u.platform().find_app("com.apple.TextEdit").is_ok();
    // -g: TextEdit opens in the background.
    std::process::Command::new("open").args(["-g", "-b", "com.apple.TextEdit"]).status().unwrap();
    let run = Permit::run("A live test of Ghost mode.");
    let wait_for = |what: &str, test: &dyn Fn() -> bool| {
        for _ in 0..60 {
            if test() {
                return;
            }
            std::thread::sleep(Duration::from_millis(150));
        }
        panic!("timed out waiting for {what}");
    };
    wait_for("TextEdit", &|| u.platform().find_app("com.apple.TextEdit").is_ok());
    let menu = |path: &[&str]| Act::Menu { path: path.iter().map(|s| s.to_string()).collect(), app: Some("TextEdit".into()) };
    let mut new_doc = Err(UiaError::Stopped);
    for _ in 0..40 {
        new_doc = u.act(&menu(&["File", "New"]), &run, None);
        if new_doc.is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    new_doc.unwrap();
    wait_for("a document window", &|| u.find(None, Some("text area"), Some("TextEdit"), 1).is_ok_and(|f| !f.matches.is_empty()));
    let o = u.outline(Some("TextEdit"), 200).unwrap();
    let area = o.elements.iter().find(|e| e.role == "text area").expect("a text area").id.clone();
    let sentence = "Flow typed this in Ghost mode.";
    let typed = u.act(&Act::Type { text: sentence.into(), element: Some(area) }, &run, None).unwrap();
    println!("{} (method {:?})", typed.message, typed.method);
    std::thread::sleep(Duration::from_millis(400));
    let check = u.outline(Some("TextEdit"), 200).unwrap();
    let value = check.elements.iter().find(|e| e.role == "text area").and_then(|e| e.value.clone()).unwrap_or_default();
    println!("the document now says {value:?}");
    assert!(value.contains("Flow typed this in Ghost mode"), "the sentence is in the document");
    let after = u.platform().front_app().expect("a front app");
    assert_eq!(after.pid, front.pid, "the front app did not change");
    // Leave no document behind: close it in the background and discard it.
    for _ in 0..10 {
        let Ok(doc) = u.outline(Some("TextEdit"), 80) else { break };
        let Some(window) = doc.window.clone() else { break };
        if let Some(button) = doc.elements.iter().find(|e| e.role == "button" && (e.label == "Delete" || e.label == "Don\u{2019}t Save" || e.label == "Don't Save")) {
            u.act(&press(&button.id), &run, None).unwrap();
            continue;
        }
        if !window.title.starts_with("Untitled") {
            break;
        }
        match doc.elements.iter().find(|e| e.role == "close button") {
            Some(close) => drop(u.act(&press(&close.id), &run, None)),
            None => break,
        }
        std::thread::sleep(Duration::from_millis(400));
    }
    if !was_running {
        let _ = u.act(&menu(&["TextEdit", "Quit TextEdit"]), &run, None);
    }
    assert_eq!(u.platform().front_app().map(|a| a.pid).ok(), Some(front.pid), "still the same front app");
}

/// Live, in a TextEdit document in the background, in Ghost mode: choosing in
/// a pop-up of the format bar by the option's words, and typing math as keys.
#[cfg(target_os = "macos")]
#[test]
#[ignore]
fn live_ghost_chooses_in_a_pop_up_and_types_math_keys() {
    let u = Uia::new(Native::default(), Hooks::quiet(Mode::Ghost));
    assert!(u.platform().trusted(), "this process needs Accessibility");
    let front = u.platform().front_app().expect("a front app");
    assert_ne!(front.bundle_id, "com.apple.TextEdit", "run this with another app in front");
    let was_running = u.platform().find_app("com.apple.TextEdit").is_ok();
    std::process::Command::new("open").args(["-g", "-b", "com.apple.TextEdit"]).status().unwrap();
    let run = Permit::run("A live test of choosing and typing.");
    let wait_for = |what: &str, test: &dyn Fn() -> bool| {
        for _ in 0..60 {
            if test() {
                return;
            }
            std::thread::sleep(Duration::from_millis(150));
        }
        panic!("timed out waiting for {what}");
    };
    wait_for("TextEdit", &|| u.platform().find_app("com.apple.TextEdit").is_ok());
    let menu = |path: &[&str]| Act::Menu { path: path.iter().map(|s| s.to_string()).collect(), app: Some("TextEdit".into()) };
    let mut new_doc = Err(UiaError::Stopped);
    for _ in 0..40 {
        new_doc = u.act(&menu(&["File", "New"]), &run, None);
        if new_doc.is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    new_doc.unwrap();
    wait_for("a document window", &|| u.find(None, Some("text area"), Some("TextEdit"), 1).is_ok_and(|f| !f.matches.is_empty()));
    let o = u.outline(Some("TextEdit"), 300).unwrap();
    let spacing = o.elements.iter().find(|e| e.role == "pop-up button" && e.label == "line spacing").expect("the line spacing pop-up").id.clone();
    let chose = u.act(&Act::SetValue { element: spacing.clone(), value: "1.5".into() }, &run, None).unwrap();
    println!("{}", chose.message);
    let now = u.outline(Some("TextEdit"), 300).unwrap();
    let shows = now.elements.iter().find(|e| e.label == "line spacing").and_then(|e| e.value.clone());
    assert_eq!(shows.as_deref(), Some("1.5"), "the pop-up shows the option chosen");
    let missing = u.act(&Act::SetValue { element: now.elements.iter().find(|e| e.label == "line spacing").unwrap().id.clone(), value: "7.5".into() }, &run, None).unwrap_err();
    println!("{missing}");
    assert!(missing.to_string().contains("1.5"), "a missing option names the ones there are");
    let area = now.elements.iter().find(|e| e.role == "text area").expect("a text area").id.clone();
    let keys = typing::math_keys("x^{2}+1").unwrap();
    let typed = u.act(&Act::Type { text: keys, element: Some(area) }, &run, None).unwrap();
    println!("{} (method {:?})", typed.message, typed.method);
    std::thread::sleep(Duration::from_millis(400));
    let check = u.outline(Some("TextEdit"), 300).unwrap();
    let value = check.elements.iter().find(|e| e.role == "text area").and_then(|e| e.value.clone()).unwrap_or_default();
    println!("the document now says {value:?}");
    assert!(value.contains("x^2+1"), "the keys went in, Shift+6 as ^, the arrow typing nothing");
    assert_eq!(u.platform().front_app().map(|a| a.pid).ok(), Some(front.pid), "the front app did not change");
    for _ in 0..10 {
        let Ok(doc) = u.outline(Some("TextEdit"), 80) else { break };
        let Some(window) = doc.window.clone() else { break };
        if let Some(button) = doc.elements.iter().find(|e| e.role == "button" && (e.label == "Delete" || e.label == "Don\u{2019}t Save" || e.label == "Don't Save")) {
            u.act(&press(&button.id), &run, None).unwrap();
            continue;
        }
        if !window.title.starts_with("Untitled") {
            break;
        }
        match doc.elements.iter().find(|e| e.role == "close button") {
            Some(close) => drop(u.act(&press(&close.id), &run, None)),
            None => break,
        }
        std::thread::sleep(Duration::from_millis(400));
    }
    if !was_running {
        let _ = u.act(&menu(&["TextEdit", "Quit TextEdit"]), &run, None);
    }
}

/* ---------------------------------------------------- the indicator (3.3) */

#[test]
fn indicator_names_the_app_flow_is_using_and_the_one_it_waits_for() {
    let (u, shown, _) = uia_saved(Mode::Ghost);
    let back = finder_back(&u);
    u.act(&press(&back), &Permit::run("ok"), None).unwrap();
    let last = lock(&shown).iter().rev().find(|v| v.active).cloned().unwrap();
    assert_eq!((last.app.as_deref(), last.app_id.as_deref(), last.mode), (Some("Finder"), Some("com.apple.finder"), Mode::Ghost));
    let json = serde_json::to_value(&last).unwrap();
    assert_eq!((json["app"].as_str(), json["appId"].as_str()), (Some("Finder"), Some("com.apple.finder")), "the page reads app and appId");
    // Waiting for the app the user is in shows the indicator with that app, and no cursor.
    let user = u.clone();
    let leaves = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(40));
        user.platform().w().front = 20;
    });
    let area = text_area(&u);
    u.act(&Act::Type { text: "hi".into(), element: Some(area) }, &Permit::run("ok"), None).unwrap();
    leaves.join().unwrap();
    let visuals = lock(&shown).clone();
    let waiting = visuals.iter().find(|v| v.label.as_deref() == Some("Waiting for you to leave TextEdit")).expect("the waiting sign");
    assert_eq!((waiting.app.as_deref(), waiting.cursor.is_none(), waiting.mode), (Some("TextEdit"), true, Mode::Ghost));
}

#[test]
fn indicator_names_the_app_a_plan_step_opens() {
    use crate::agent::step_app;
    let vars: crate::agent::Vars = [("default_browser".to_string(), "Safari".to_string())].into_iter().collect();
    let args = |pairs: &[(&str, &str)]| pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect::<Vec<_>>();
    assert_eq!(step_app("open.app", &args(&[("name", "Music")]), &vars).as_deref(), Some("Music"));
    assert_eq!(step_app("open.url", &args(&[("url", "https://example.com")]), &vars).as_deref(), Some("Safari"));
    assert_eq!(step_app("browser.open_tab", &args(&[("browser", "Google Chrome")]), &vars).as_deref(), Some("Google Chrome"));
    assert_eq!(step_app("open.app", &args(&[("name", "{{frontmost_app}}")]), &vars), None, "an unfilled name is not shown");
    assert_eq!(step_app("files.move", &args(&[]), &vars), None);
}

#[test]
fn ghost_run_stop_ends_the_wait_and_nothing_acts_after() {
    let (u, shown, waits) = uia_saved(Mode::Watch);
    let stop = Arc::new(AtomicBool::new(false));
    let ctx = RunCtx::new(Mode::Ghost, "plan-1", stop.clone());
    let area = text_area(&u);
    person_allows(&u, "plan-1", &area);
    let stopper = stop.clone();
    let stops = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(40));
        // The indicator's Stop, or the Agent screen's: the run's own flag.
        stopper.store(true, Ordering::SeqCst);
    });
    let started = Instant::now();
    let typed = u.in_run(ctx.clone(), || u.act(&Act::Type { text: "hi".into(), element: Some(area.clone()) }, &Permit::run("ok"), None));
    stops.join().unwrap();
    assert_eq!(typed.unwrap_err(), UiaError::Stopped);
    assert!(started.elapsed() < Duration::from_secs(1), "the wait ended at once");
    assert!(done(&u).is_empty(), "nothing was typed");
    assert_eq!(lock(&waits).last(), Some(&None), "the indicator stopped waiting");
    assert!(!lock(&shown).last().unwrap().active, "and went away");
    // Nothing acts after a stop, even in an app the user is not using.
    u.platform().w().front = 20;
    let again = u.in_run(ctx, || u.act(&Act::Type { text: "hi".into(), element: Some(area) }, &Permit::run("ok"), None));
    assert_eq!(again.unwrap_err(), UiaError::Stopped);
    assert!(done(&u).is_empty());
}

#[test]
fn ghost_run_use_it_now_belongs_to_the_run_that_asked() {
    let (u, ..) = uia_saved(Mode::Ghost);
    fast(&u, 300);
    let area = text_area(&u);
    person_allows(&u, "plan-1", &area);
    person_allows(&u, "plan-3", &area);
    let ctx = RunCtx::new(Mode::Ghost, "plan-1", Arc::new(AtomicBool::new(false)));
    let user = u.clone();
    let allows = std::thread::spawn(move || {
        for _ in 0..100 {
            if user.is_waiting() {
                assert!(!user.use_app_now("plan-2"), "another run's button does nothing");
                return user.use_app_now("plan-1");
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        false
    });
    u.in_run(ctx, || u.act(&Act::Type { text: "yes".into(), element: Some(area.clone()) }, &Permit::run("ok"), None)).unwrap();
    assert!(allows.join().unwrap());
    // Another caller (another agent, another run) still waits for the user.
    let other = u.in_run(RunCtx::new(Mode::Ghost, "plan-3", Arc::new(AtomicBool::new(false))), || u.act(&Act::Type { text: "no".into(), element: Some(area) }, &Permit::run("ok"), None));
    assert_eq!(other.unwrap_err(), UiaError::UserBusy("TextEdit".into()));
}

#[test]
fn ghost_run_does_not_take_the_caret_from_a_user_who_is_writing() {
    // The user typed in TextEdit's text area 5 seconds ago, and has paused: not a reason to go on.
    let (u, _, waits) = uia_saved(Mode::Ghost);
    fast(&u, 200);
    {
        let mut w = u.platform().w();
        w.idle = Some(Duration::from_secs(60));
        w.typing_idle = Some(Duration::from_secs(5));
    }
    let area = text_area(&u);
    let started = Instant::now();
    let err = u.act(&Act::Type { text: "hi".into(), element: Some(area.clone()) }, &Permit::run("ok"), None).unwrap_err();
    assert_eq!(err, UiaError::UserBusy("TextEdit".into()));
    assert!(started.elapsed() >= Duration::from_millis(200), "it waited the whole time");
    assert!(done(&u).is_empty(), "the caret stayed the user's");
    assert_eq!(lock(&waits).len(), 2);
    // Switching apps still lets Flow go on.
    let user = u.clone();
    fast(&u, 2_000);
    let leaves = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(30));
        user.platform().w().front = 20;
    });
    u.act(&Act::Type { text: "hi".into(), element: Some(area) }, &Permit::run("ok"), None).unwrap();
    leaves.join().unwrap();
}

#[test]
fn ghost_run_waits_for_two_runs_at_once() {
    let (u, ..) = uia_saved(Mode::Ghost);
    fast(&u, 2_000);
    let area = text_area(&u);
    person_allows(&u, "plan-1", &area);
    person_allows(&u, "plan-2", &area);
    let (a, b) = (u.clone(), u.clone());
    let (area_a, area_b) = (area.clone(), area);
    let one = std::thread::spawn(move || {
        a.in_run(RunCtx::new(Mode::Ghost, "plan-1", Arc::new(AtomicBool::new(false))), || a.act(&Act::Type { text: "one".into(), element: Some(area_a) }, &Permit::run("ok"), None))
    });
    let two = std::thread::spawn(move || {
        b.in_run(RunCtx::new(Mode::Ghost, "plan-2", Arc::new(AtomicBool::new(false))), || b.act(&Act::Type { text: "two".into(), element: Some(area_b) }, &Permit::run("ok"), None))
    });
    for _ in 0..200 {
        if lock(&u.waits).len() == 2 {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(lock(&u.waits).len(), 2, "both waits are kept");
    assert!(u.use_app_now("plan-2"));
    assert!(two.join().unwrap().is_ok(), "the run that was allowed goes on");
    assert_eq!(lock(&u.waits).len(), 1, "the other still waits");
    u.platform().w().front = 20;
    assert!(one.join().unwrap().is_ok());
}

#[test]
fn ghost_run_tells_the_model_what_was_really_typed() {
    // TextEdit is in front, the user is reading (no key for a minute), so Flow goes on there.
    // Now the user types in the same app while Flow types there.
    let (u, ..) = uia_saved(Mode::Ghost);
    {
        let mut w = u.platform().w();
        w.idle = Some(Duration::from_secs(60));
        w.user_types_after = Some(3);
    }
    let user = u.clone();
    let allows = std::thread::spawn(move || {
        for _ in 0..200 {
            if user.use_app_now("") {
                return;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    });
    let area = text_area(&u);
    let err = u.act(&Act::Type { text: "hello world".into(), element: Some(area.clone()) }, &Permit::run("ok"), None).unwrap_err();
    allows.join().unwrap();
    assert_eq!(err.code(), "user_busy");
    let said = err.to_string();
    assert!(said.contains("Part of the text") && said.contains("Hellohel"), "{said}");
    // All of it landed, and then input came (Flow's own paste counts as input): typed, as it was.
    let (u, ..) = uia_saved(Mode::Ghost);
    {
        let mut w = u.platform().w();
        w.idle = Some(Duration::from_secs(60));
        w.user_types_after = Some(100);
    }
    let area = text_area(&u);
    let typed = u.act(&Act::Type { text: "hello".into(), element: Some(area) }, &Permit::run("ok"), None).unwrap();
    assert!(typed.message.starts_with("Typed 5 characters"), "{}", typed.message);
}

/* ------------------------------------- Ghost typing after the second review */

/// Ghost mode with the action log and the indicator's waits recorded.
fn uia_logged() -> (Arc<Uia<Fake>>, Logged, Waits) {
    let logged: Logged = Arc::default();
    let waits: Waits = Arc::default();
    let (l, w) = (logged.clone(), waits.clone());
    let hooks = Hooks {
        log: Arc::new(move |client, tool, description, outcome| lock(&l).push((client.map(str::to_string), tool.into(), description.into(), outcome))),
        wait: Arc::new(move |app: Option<&AppRef>, _: &str, _| lock(&w).push(app.map(|a| a.name.clone()))),
        ..Hooks::quiet(Mode::Ghost)
    };
    let u = Arc::new(Uia::new(world(), hooks));
    fast(&u, 2_000);
    (u, logged, waits)
}

/// The user is reading TextEdit (no key or click for a minute), so Flow goes on there.
fn reading(u: &Uia<Fake>) {
    let mut w = u.platform().w();
    w.idle = Some(Duration::from_secs(60));
    w.typing_idle = Some(Duration::from_secs(60));
}

fn inserts(u: &Uia<Fake>) -> Vec<String> {
    done(u).into_iter().filter(|d| d.starts_with("insert")).collect()
}

fn area_value(u: &Uia<Fake>) -> String {
    u.platform().w().nodes[&2].0.value.clone().unwrap_or_default()
}

#[test]
fn ghost_run_a_paste_that_lands_late_is_typed_once() {
    // Flow pastes into the app in front; the app takes the paste only after
    // the first read-back. On a system that counts Flow's own Cmd+V as input
    // (hid_only) and on one that leaves it out, the text is reported as
    // typed, it went in once, and the user is not blamed.
    for hid_only in [true, false] {
        let (u, ..) = uia_saved(Mode::Ghost);
        reading(&u);
        {
            let mut w = u.platform().w();
            w.hid_only = hid_only;
            w.paste_lands_after_reads = Some(1);
        }
        let area = text_area(&u);
        let typed = u.act(&Act::Type { text: "hello".into(), element: Some(area) }, &Permit::run("ok"), None);
        let typed = typed.unwrap_or_else(|e| panic!("hid_only {hid_only}: {e}"));
        assert!(typed.message.starts_with("Typed 5 characters"), "{}", typed.message);
        assert_eq!(inserts(&u).len(), 1, "one paste, no second typing");
        assert_eq!(area_value(&u), "Hellohello", "the text is there once");
    }
}

#[test]
fn ghost_run_a_paste_that_never_lands_is_nothing_typed_without_blaming_the_user() {
    for hid_only in [true, false] {
        let (u, logged, _) = uia_logged();
        reading(&u);
        {
            let mut w = u.platform().w();
            w.hid_only = hid_only;
            w.paste_drops = true;
        }
        let area = text_area(&u);
        let err = u.act(&Act::Type { text: "hello".into(), element: Some(area) }, &Permit::run("ok"), None).unwrap_err();
        let said = err.to_string();
        assert!(said.contains("Nothing was typed"), "hid_only {hid_only}: {said}");
        assert!(said.contains("Read it before typing again"), "{said}");
        assert!(!said.contains("You started using") && !said.contains("You were using"), "the user did nothing: {said}");
        assert_ne!(err.code(), "user_busy");
        assert_eq!(inserts(&u).len(), 1);
        assert_eq!(area_value(&u), "Hello");
        let entry = lock(&logged).last().cloned().unwrap();
        assert!(!entry.2.contains("You started"), "{}", entry.2);
    }
    // A field Flow cannot read: it says it cannot tell, and to read the field first.
    let (u, ..) = uia_saved(Mode::Ghost);
    reading(&u);
    {
        let mut w = u.platform().w();
        w.hid_only = true;
        // Its value cannot be read, before or after (the fake stores nothing).
        w.paste_drops = true;
        w.nodes.get_mut(&2).unwrap().0.value = None;
    }
    let area = text_area(&u);
    let typed = u.act(&Act::Type { text: "hello".into(), element: Some(area) }, &Permit::run("ok"), None).unwrap();
    assert!(typed.message.contains("cannot tell") && typed.message.contains("read it before typing again"), "{}", typed.message);
    assert!(!typed.message.contains("You started"));
}

#[test]
fn ghost_run_keeps_the_fields_text_out_of_the_action_log() {
    let (u, logged, _) = uia_logged();
    reading(&u);
    u.platform().w().user_types_after = Some(3);
    let area = text_area(&u);
    let err = u.act(&Act::Type { text: "hello world".into(), element: Some(area) }, &Permit::run("ok"), None).unwrap_err();
    // The model hears what the field says now.
    assert!(err.to_string().contains("Hellohel"), "{err}");
    // The action log (saved, shown in the app) says what happened without it.
    let entry = lock(&logged).last().cloned().unwrap();
    assert!(entry.2.contains("Part of the text is in"), "{}", entry.2);
    assert!(!entry.2.contains("Hellohel") && !entry.2.contains("Hello"), "{}", entry.2);
}

#[test]
fn ghost_run_a_retry_after_part_landed_types_only_the_rest() {
    let (u, ..) = uia_saved(Mode::Ghost);
    reading(&u);
    u.platform().w().user_types_after = Some(3);
    let area = text_area(&u);
    let err = u.act(&Act::Type { text: "hello world".into(), element: Some(area.clone()) }, &Permit::run("ok"), None).unwrap_err();
    assert!(err.to_string().contains("Part of the text"), "{err}");
    assert_eq!(area_value(&u), "Hellohel");
    // The user stops; the model tries the same text again.
    {
        let mut w = u.platform().w();
        w.user_types_after = None;
    }
    reading(&u);
    let typed = u.act(&Act::Type { text: "hello world".into(), element: Some(area.clone()) }, &Permit::run("ok"), None).unwrap();
    assert_eq!(inserts(&u).last().map(String::as_str), Some("insert 2 lo world"), "only the rest");
    assert_eq!(area_value(&u), "Hellohello world", "the part already there is not typed again");
    assert!(typed.message.contains("the rest of the text (8 characters)"), "{}", typed.message);
    // Once only: a later typing of the same text types all of it.
    u.act(&Act::Type { text: "hello world".into(), element: Some(area) }, &Permit::run("ok"), None).unwrap();
    assert_eq!(inserts(&u).last().map(String::as_str), Some("insert 2 hello world"));
    // What is left after a part, by the field's text.
    assert_eq!(rest_after_part("Hello", "Hellohel", "hello world").as_deref(), Some("lo world"));
    assert_eq!(rest_after_part("ab", "aXb", "XYZ").as_deref(), Some("YZ"), "inserted in the middle");
    assert_eq!(rest_after_part("Hello", "Help", "hello"), None, "something was replaced");
    assert_eq!(rest_after_part("Hello", "Hellozz", "hello"), None, "not the start of the text");
    assert_eq!(rest_after_part("Hello", "Hellohello", "hello"), None, "nothing is left");
}

#[test]
fn ghost_run_use_it_now_still_stops_when_the_user_types() {
    // The system cannot tell idleness, so only Use it now ends the wait. It
    // ends the wait and nothing else: the keys go to the field the run made
    // its own (a Focus step, which waited too), never to what has the focus.
    let (u, ..) = uia_saved(Mode::Ghost);
    let search = with_search(&u);
    let allows = while_it_waits(&u, |u| assert!(u.use_app_now("")));
    u.act(&Act::Focus { element: search }, &Permit::run("ok"), None).unwrap();
    assert!(allows.join().unwrap(), "the Focus step waited for Use it now");
    u.platform().w().key_delay_ms = 10;
    let user = u.clone();
    let types = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(60));
        // The user starts typing in TextEdit again.
        user.platform().w().idle = Some(Duration::ZERO);
    });
    let err = u.act(&Act::Key { keys: "down".into(), repeat: 50, app: None }, &Permit::run("ok"), None).unwrap_err();
    types.join().unwrap();
    assert_eq!(err.code(), "user_busy");
    assert!(err.to_string().contains("You started using TextEdit"), "{err}");
    let sent = key_targets(&u);
    assert!(!sent.is_empty() && sent.len() < 50, "{} keys; Flow stopped when the user typed", sent.len());
    assert!(sent.iter().all(|t| *t == Some(13)), "every key went to the run's own field: {sent:?}");
}

#[test]
fn ghost_run_use_it_now_never_sends_keys_or_text_to_a_field_the_run_does_not_own() {
    // "Use it now" was pressed for TextEdit, and the run has no field of its
    // own there: keys and text still go nowhere. Before decision L25 this
    // pressed the keys into the user's own field (the test above expected
    // "down" to arrive there after Use it now).
    let (u, _, waits) = uia_saved(Mode::Ghost);
    u.grant_for_test("", 10);
    for act in [key_step("return"), key_step("cmd+a delete"), Act::Type { text: "hi".into(), element: None }, Act::Menu { path: vec!["Format".into(), "Font".into(), "Show Fonts".into()], app: None }]
    {
        let err = u.act(&act, &Permit::run("ok"), None).unwrap_err();
        assert!(matches!(err, UiaError::NoTarget(..)), "{act:?}: {err}");
    }
    assert!(done(&u).is_empty(), "nothing was pressed, typed, or chosen");
    assert_eq!(area_value(&u), "Hello", "the user's draft is as it was");
    assert!(lock(&waits).is_empty(), "nothing waited");
    assert!(!u.use_app_now(""), "there is no wait for the button to end");
}

#[test]
fn ghost_run_esc_and_mcp_stop_end_the_wait_and_nothing_acts_after() {
    // Esc while a Flow task waits for the user to leave TextEdit.
    let (u, _, waits) = uia_logged();
    let stop = Arc::new(AtomicBool::new(false));
    let ctx = RunCtx::new(Mode::Ghost, "plan-1", stop.clone());
    let area = text_area(&u);
    person_allows(&u, "plan-1", &area);
    let esc = {
        let (u, stop) = (u.clone(), stop.clone());
        std::thread::spawn(move || {
            for _ in 0..500 {
                if u.is_waiting() {
                    // escape::stop_agent_and_speech: the uia layer stops, and the run is stopped.
                    u.stop();
                    stop.store(true, Ordering::SeqCst);
                    return true;
                }
                std::thread::sleep(Duration::from_millis(2));
            }
            false
        })
    };
    let started = Instant::now();
    let typed = u.in_run(ctx.clone(), || u.act(&Act::Type { text: "hi".into(), element: Some(area.clone()) }, &Permit::run("ok"), None));
    assert!(esc.join().unwrap(), "Flow waited");
    assert_eq!(typed.unwrap_err(), UiaError::Stopped);
    assert!(started.elapsed() < Duration::from_secs(1), "the wait ended at once");
    assert!(!u.is_waiting());
    assert_eq!(lock(&waits).last(), Some(&None), "the indicator stopped waiting");
    // The user leaves TextEdit afterwards: nothing types late, and the run's next step does not act.
    u.platform().w().front = 20;
    std::thread::sleep(Duration::from_millis(50));
    assert!(done(&u).is_empty(), "nothing acted after Esc");
    let next = u.in_run(ctx, || u.act(&Act::Type { text: "hi".into(), element: Some(area) }, &Permit::run("ok"), None));
    assert_eq!(next.unwrap_err(), UiaError::Stopped);
    assert!(done(&u).is_empty());

    // mcp stop while another agent's action waits (McpServer::stop calls Uia::stop).
    let (u, _, waits) = uia_logged();
    let area = text_area(&u);
    let mcp_stop = {
        let u = u.clone();
        std::thread::spawn(move || {
            for _ in 0..500 {
                if u.is_waiting() {
                    u.stop();
                    return true;
                }
                std::thread::sleep(Duration::from_millis(2));
            }
            false
        })
    };
    let started = Instant::now();
    let typed = u.act(&Act::Type { text: "hi".into(), element: Some(area) }, &Permit::run("ok"), Some("Codex"));
    assert!(mcp_stop.join().unwrap(), "the action waited");
    assert_eq!(typed.unwrap_err(), UiaError::Stopped);
    assert!(started.elapsed() < Duration::from_secs(1));
    assert_eq!(lock(&waits).last(), Some(&None));
    u.platform().w().front = 20;
    std::thread::sleep(Duration::from_millis(50));
    assert!(done(&u).is_empty(), "nothing acted after mcp stop");
}

/// TextEdit's window gets a search field (13) next to the text area the user writes in (2).
fn with_search(u: &Uia<Fake>) -> String {
    {
        let mut w = u.platform().w();
        let mut search = info("AXTextField", "Search");
        search.value = Some(String::new());
        search.value_settable = true;
        w.nodes.insert(13, (search, vec![]));
        w.nodes.get_mut(&1).unwrap().1.push(13);
    }
    let o = u.outline(Some("TextEdit"), 100).unwrap();
    id_of(&o, "Search")
}

#[test]
fn ghost_run_gives_the_caret_back_after_typing_in_the_users_window() {
    let (u, ..) = uia_saved(Mode::Ghost);
    reading(&u);
    let search = with_search(&u);
    u.act(&Act::Type { text: "query".into(), element: Some(search) }, &Permit::run("ok"), None).unwrap();
    assert_eq!(u.platform().w().focused[&10], 2, "the focus is back in the user's text area");
    // Return after the search goes to Flow's field, then the focus goes back again.
    u.act(&Act::Key { keys: "return".into(), repeat: 1, app: None }, &Permit::run("ok"), None).unwrap();
    let steps: Vec<String> = done(&u).into_iter().filter(|d| !d.starts_with("insert")).map(|d| d.split(' ').take(2).collect::<Vec<_>>().join(" ")).collect();
    assert_eq!(steps, ["focus 13", "focus 2", "focus 13", "key 10", "focus 2"]);
    assert_eq!(u.platform().w().focused[&10], 2);
    // When the user moved the focus themselves, Flow leaves it where they put it.
    let (u, ..) = uia_saved(Mode::Ghost);
    reading(&u);
    let search = with_search(&u);
    u.platform().w().user_focuses = Some(3);
    let _ = u.act(&Act::Type { text: "query".into(), element: Some(search) }, &Permit::run("ok"), None);
    assert_eq!(u.platform().w().focused[&10], 3, "the user's own choice stands");
    // Watch mode: the user watches Flow work, the focus stays in Flow's field.
    let (u, ..) = uia_saved(Mode::Watch);
    let search = with_search(&u);
    u.act(&Act::Type { text: "query".into(), element: Some(search) }, &Permit::run("ok"), None).unwrap();
    assert_eq!(u.platform().w().focused[&10], 13);
}

#[test]
fn ghost_run_typing_without_an_element_goes_only_to_the_runs_own_field() {
    // The user is in TextEdit with their draft in the text area. A typing
    // step that names no element would land in it. It types nothing, at once,
    // whatever the user does, and tells the model to name the field. (Before
    // decision L25 this test expected the text to go into the user's own
    // field after "Use it now"; that was the hole.)
    let (u, _, waits) = uia_saved(Mode::Ghost);
    let unnamed = Act::Type { text: "hi".into(), element: None };
    let refused = |u: &Uia<Fake>, front: &str| {
        let err = u.act(&unnamed, &Permit::run("ok"), None).unwrap_err();
        assert_eq!(err.to_string(), TEXT_NO_FIELD.replace("TextEdit", front));
        assert_eq!(err.code(), "not_found");
    };
    // The user is typing; then reading (past the idle pause); then quiet past
    // the writing pause; then gone to another app (the text would go to the
    // app in front, which is always the one they are using); then back, with
    // "Use it now" on.
    refused(&u, "TextEdit");
    reading(&u);
    refused(&u, "TextEdit");
    quiet_for_31_seconds(&u);
    refused(&u, "TextEdit");
    u.platform().w().front = 20;
    refused(&u, "Finder");
    u.platform().w().front = 10;
    u.grant_for_test("", 10);
    refused(&u, "TextEdit");
    assert!(done(&u).is_empty(), "nothing was typed and nothing took the focus");
    assert_eq!(area_value(&u), "Hello", "the user's draft is as it was");
    assert!(lock(&waits).is_empty(), "nothing waited: a wait is what turns a refusal into late text");

    // With a field of the run's own in that app (it typed into the search
    // field by naming it), text without an element goes there, and the caret
    // comes back to the user's draft.
    let (u, ..) = uia_saved(Mode::Ghost);
    reading(&u);
    let search = with_search(&u);
    u.act(&Act::Type { text: "que".into(), element: Some(search) }, &Permit::run("ok"), None).unwrap();
    u.act(&unnamed_text("ry"), &Permit::run("ok"), None).unwrap();
    assert_eq!(u.platform().w().text_targets, [13, 13], "both typings landed in the run's own field");
    assert_eq!(u.platform().w().nodes[&13].0.value.as_deref(), Some("query"));
    assert_eq!(area_value(&u), "Hello");
    assert_eq!(u.platform().w().focused[&10], 2, "the caret is back in the user's draft");
    // In the app the user is using it still waits for them (here: they are typing).
    fast(&u, 100);
    {
        let mut w = u.platform().w();
        w.idle = Some(Duration::ZERO);
        w.typing_idle = Some(Duration::ZERO);
    }
    assert_eq!(u.act(&unnamed_text("!"), &Permit::run("ok"), None).unwrap_err(), UiaError::UserBusy("TextEdit".into()));
    assert_eq!(u.platform().w().text_targets, [13, 13]);
}

fn unnamed_text(text: &str) -> Act {
    Act::Type { text: text.into(), element: None }
}

/* -------------------------------------- Ghost typing after the third review */

/// The steps that are not typing, as "focus 13" or "key 10".
fn steps(u: &Uia<Fake>) -> Vec<String> {
    done(u).into_iter().filter(|d| !d.starts_with("insert")).map(|d| d.split(' ').take(2).collect::<Vec<_>>().join(" ")).collect()
}

fn key_step(keys: &str) -> Act {
    Act::Key { keys: keys.into(), repeat: 1, app: None }
}

/// The user has a half-written draft in TextEdit's text area (it has the
/// focus) and has not typed or clicked for 31 seconds: past both the idle
/// pause and the writing pause.
fn quiet_for_31_seconds(u: &Uia<Fake>) {
    let mut w = u.platform().w();
    w.idle = Some(Duration::from_secs(31));
    w.typing_idle = Some(Duration::from_secs(31));
}

/// Once Flow waits, checks that no key went out, then does `then` (the user
/// leaves, presses Use it now, or Stop). True when all of that happened.
fn while_it_waits(u: &Arc<Uia<Fake>>, then: impl FnOnce(&Uia<Fake>) + Send + 'static) -> std::thread::JoinHandle<bool> {
    let u = u.clone();
    std::thread::spawn(move || {
        for _ in 0..1_000 {
            if u.is_waiting() {
                let pressed = done(&u).iter().any(|d| d.starts_with("key"));
                then(u.as_ref());
                return !pressed;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        false
    })
}

/* -------------------------------------------- the refusals, word for word */

/// A key step with no field of the run's own in the app.
const KEYS_NO_FIELD: &str = "Flow pressed no keys in TextEdit: this run has not focused or typed into a text field there by its id, and in Ghost mode keys never go to whatever has the focus. For a shortcut such as cmd+s, choose the command from the menu by its name; to press keys in a text field, focus it first (press it by its id with the action \"focus\"); or use Watch mode for this step.";
const KEYS_NO_FIELD_LOGGED: &str = "Pressed no keys in TextEdit: Flow has not chosen a field there.";
/// Typing that names no element, with no field of the run's own in the app in front.
const TEXT_NO_FIELD: &str = "Flow typed nothing in TextEdit: no field was named, and in Ghost mode text never goes to whatever has the focus. Type again with the id of the text field, or set its value by id, or use Watch mode for this step.";
const TEXT_NO_FIELD_LOGGED: &str = "Typed nothing in TextEdit: no field was named.";
/// A menu command with no element of the run's own in the app.
const MENU_NO_FIELD: &str = "Flow chose nothing from the menu in TextEdit: this command edits what has the keyboard focus, and in Ghost mode it goes only to a text field this run focused or typed into by its id. Focus the text field first (press it by its id with the action \"focus\"), or set the field's value by id, or use Watch mode for this step.";
const MENU_NO_FIELD_LOGGED: &str = "Chose nothing from the menu in TextEdit: Flow has not chosen a field there.";
/// The run's own field is gone, or would not take the focus again.
const FIELD_GONE: &str = "The field Flow chose in TextEdit is no longer there, so Flow pressed no keys. Read the window again, then focus the field you want, or use Watch mode for this step.";
const FIELD_GONE_LOGGED: &str = "Pressed no keys in TextEdit: the field Flow chose is no longer there.";
const FIELD_GONE_TEXT: &str = "The field Flow chose in TextEdit is no longer there, so Flow typed nothing. Read the window again, then focus the field you want, or use Watch mode for this step.";
const FIELD_GONE_MENU: &str =
    "The field Flow chose in TextEdit is no longer there, so Flow chose nothing from the menu. Read the window again, then focus the field you want, or use Watch mode for this step.";
/// A field named in a typing or Focus step said yes to the focus and did not take it.
const NO_FOCUS: &str = "\"Search\" in TextEdit did not take the keyboard focus, so Flow typed and pressed nothing. Set its value by id instead, or use Watch mode for this step.";
/// Confirm on a field the run has not made its own (the Return key by another name).
const CONFIRM_NOT_OWN: &str = "Flow did not confirm \"Search\" in TextEdit: that sends the Return or Esc key into the field, and in Ghost mode keys go only into a field this run focused or typed into by its id. Focus it first (press it by its id with the action \"focus\"), or use Watch mode for this step.";
const CONFIRM_NOT_OWN_LOGGED: &str = "Did not confirm \"Search\" in TextEdit: Flow has not chosen that field.";
const NO_RAISE: &str = "In Ghost mode Flow does not bring a window forward. Use Watch mode for this step.";
const SCROLL_NO_ELEMENT: &str = "Flow did not scroll: in Ghost mode it never scrolls the window in front, because you are using it. Scroll again with the id of the element to scroll.";
const OTHER_WINDOW: &str = "That field is in a TextEdit window you are not looking at. In Ghost mode Flow does not bring a window forward; use Watch mode for this step.";
const USER_BUSY: &str = "You were using TextEdit the whole time Flow waited, so Flow did not type there. In Ghost mode Flow never types into the app you are using. Switch to another app, or press Use it now on Flow's sign at the top of the screen.";

/// The element that had the app's focus when each of Flow's keys arrived.
fn key_targets(u: &Uia<Fake>) -> Vec<Option<u32>> {
    u.platform().w().key_targets.clone()
}

/// What the action log kept last.
fn last_logged(logged: &Logged) -> String {
    lock(logged).last().map(|e| e.2.clone()).unwrap_or_default()
}

#[test]
fn ghost_run_a_key_step_never_lands_in_the_users_draft() {
    // The user has a half-written draft in TextEdit's text area; it has the
    // focus. A key step of a run with no field of its own in that app would
    // land in it: Return sends it, Cmd+A then Delete wipes it. Flow presses
    // nothing, at once, and does not wait for anything.
    //
    // Before decision L25 this test expected the step to wait until the user
    // left the app and then press ("key 10") while the app's focus was still
    // the user's draft. That was the fifth review's finding: the wait turned
    // a safe refusal into a late key press in the user's own field.
    for keys in ["return", "cmd+a", "cmd+a delete"] {
        let (u, logged, waits) = uia_logged();
        let refused = |when: &str| {
            // The step names the app, as a task does for the app it works in.
            let err = u.act(&Act::Key { keys: keys.into(), repeat: 1, app: Some("TextEdit".into()) }, &Permit::run("ok"), None).unwrap_err();
            assert_eq!(err.to_string(), KEYS_NO_FIELD, "{keys}, {when}");
            assert_eq!(last_logged(&logged), format!("Did not work: {KEYS_NO_FIELD_LOGGED} (Ghost mode)"), "{keys}, {when}");
            assert!(!u.is_waiting(), "{keys}, {when}: nothing is left waiting");
        };
        refused("the user is typing");
        reading(&u);
        refused("the user is reading");
        quiet_for_31_seconds(&u);
        refused("the user has been quiet past both pauses");
        u.grant_for_test("", 10);
        refused("Use it now is on for the app");
        // The review's scenario: the user leaves for another app. The draft
        // still has TextEdit's focus, and nothing goes on behind them, now or later.
        u.platform().w().front = 20;
        refused("the user left the app");
        // A key step that names no app goes to the app in front: no field of the run's own there either.
        assert_eq!(u.act(&key_step(keys), &Permit::run("ok"), None).unwrap_err().to_string(), KEYS_NO_FIELD.replace("TextEdit", "Finder"), "{keys}");
        std::thread::sleep(Duration::from_millis(40));
        assert!(done(&u).is_empty(), "{keys}: nothing was pressed and nothing took the focus");
        assert!(key_targets(&u).is_empty());
        assert_eq!(u.platform().w().focused[&10], 2, "{keys}: the draft keeps the caret");
        assert!(lock(&waits).is_empty(), "{keys}: the indicator never said it waited, because nothing did");
    }
    // With a field of its own there (it typed into the search field by naming
    // it), the keys go to that field and only there, and the caret comes back
    // to the draft.
    let (u, ..) = uia_saved(Mode::Ghost);
    quiet_for_31_seconds(&u);
    let search = with_search(&u);
    u.act(&Act::Type { text: "query".into(), element: Some(search) }, &Permit::run("ok"), None).unwrap();
    u.act(&key_step("cmd+a delete return"), &Permit::run("ok"), None).unwrap();
    assert_eq!(key_targets(&u), [Some(13), Some(13), Some(13)], "every key arrived while the run's own field had the focus");
    assert_eq!(steps(&u), ["focus 13", "focus 2", "focus 13", "key 10", "key 10", "key 10", "focus 2"]);
    assert_eq!(u.platform().w().focused[&10], 2);
}

const FOCUS_LEFT: &str = "Flow pressed 1 of 2 keys in TextEdit and then stopped: the keyboard focus left the field this run chose, and in Ghost mode keys never go to whatever has the focus. Focus the text field you want next by its id and press the rest there, or use Watch mode for this step.";
const FOCUS_LEFT_LOGGED: &str = "Pressed 1 of 2 keys in TextEdit, then stopped: the focus left the field Flow chose.";

#[test]
fn ghost_run_keys_stop_when_the_focus_leaves_the_runs_own_field() {
    // The run's own field is the search field; the user's draft is the next
    // field. "tab delete" would walk into the draft and delete in it. Flow
    // presses Tab in its own field and stops there.
    for (keys, moves) in [("tab delete", Some((48, 2))), ("shift+tab delete", None), ("return delete", Some((36, 2)))] {
        let (u, logged, _) = uia_logged();
        u.platform().w().front = 20;
        let search = with_search(&u);
        u.act(&Act::Type { text: "query".into(), element: Some(search) }, &Permit::run("ok"), None).unwrap();
        // Tab moves the focus to the draft; or the app does not show it moving
        // (a slow page), and Tab alone is reason enough; or another key moved it.
        u.platform().w().key_moves_focus = moves;
        let err = u.act(&Act::Key { keys: keys.into(), repeat: 1, app: Some("TextEdit".into()) }, &Permit::run("ok"), None).unwrap_err();
        assert_eq!(err.to_string(), FOCUS_LEFT, "{keys}");
        assert_eq!(last_logged(&logged), format!("Did not work: {FOCUS_LEFT_LOGGED} (Ghost mode)"), "{keys}");
        assert_eq!(key_targets(&u), [Some(13)], "{keys}: one key, in the run's own field; none in the draft");
        // The run's next key step goes to its own field again, not to where the focus went.
        u.platform().w().key_moves_focus = None;
        u.act(&Act::Key { keys: "delete".into(), repeat: 1, app: Some("TextEdit".into()) }, &Permit::run("ok"), None).unwrap();
        assert_eq!(key_targets(&u), [Some(13), Some(13)], "{keys}");
    }
    // Keys that stay in the field all go out (arrows in a list, a shortcut after another).
    let (u, ..) = uia_saved(Mode::Ghost);
    u.platform().w().front = 20;
    let search = with_search(&u);
    u.act(&Act::Type { text: "query".into(), element: Some(search) }, &Permit::run("ok"), None).unwrap();
    u.act(&Act::Key { keys: "down down return".into(), repeat: 2, app: Some("TextEdit".into()) }, &Permit::run("ok"), None).unwrap();
    assert_eq!(key_targets(&u), [Some(13); 6]);
    // Watch mode: the user watches Flow move through the fields.
    let (u, ..) = uia_watch();
    u.platform().w().key_moves_focus = Some((48, 3));
    u.act(&key_step("tab return"), &Permit::run("ok"), None).unwrap();
    assert_eq!(key_targets(&u), [Some(2), Some(3)]);
}

#[test]
fn ghost_run_a_key_step_with_its_own_field_goes_on_by_a_pause_alone() {
    // The run has a field of its own in the app the user is using. The user
    // clicked a moment ago, then does nothing: after the idle pause the key
    // step goes on, with no app switch and no "Use it now".
    let (u, _, waits) = uia_saved(Mode::Ghost);
    reading(&u);
    let search = with_search(&u);
    u.act(&Act::Type { text: "query".into(), element: Some(search) }, &Permit::run("ok"), None).unwrap();
    {
        let mut w = u.platform().w();
        w.idle = Some(Duration::from_millis(5));
        w.typing_idle = Some(Duration::from_secs(60));
    }
    lock(&waits).clear();
    let rests = while_it_waits(&u, |u| {
        std::thread::sleep(Duration::from_millis(30));
        assert!(key_targets(u).is_empty(), "no key while the user was still active");
        u.platform().w().idle = Some(Duration::from_secs(60));
    });
    u.act(&key_step("return"), &Permit::run("ok"), None).unwrap();
    assert!(rests.join().unwrap(), "it waited, and pressed nothing while it did");
    assert_eq!(key_targets(&u), [Some(13)]);
    assert_eq!(*lock(&waits), vec![Some("TextEdit".to_string()), None], "the indicator said it waited, then that it stopped");
    let w = u.platform().w();
    assert_eq!((w.front, w.activations, w.focused[&10]), (10, 0, 2), "the user stayed in the app, and has the caret back");
    drop(w);
    assert!(!u.use_app_now(""), "Use it now was never needed");
    // While the user is writing there (a key in the last 30 seconds, in a text
    // field), the same pause is not enough.
    fast(&u, 120);
    {
        let mut w = u.platform().w();
        w.idle = Some(Duration::from_secs(5));
        w.typing_idle = Some(Duration::from_secs(5));
    }
    assert_eq!(u.act(&key_step("return"), &Permit::run("ok"), None).unwrap_err().to_string(), USER_BUSY);
    assert_eq!(key_targets(&u), [Some(13)], "no second key");
}

#[test]
fn ghost_run_the_writing_pause_is_30_seconds() {
    let timing = GhostTiming::default();
    assert_eq!(timing.writing, Duration::from_secs(30), "the writing pause itself");
    assert_eq!((timing.idle, timing.give_up, timing.granted_for), (Duration::from_secs(4), Duration::from_secs(120), Duration::from_secs(120)));
    assert_eq!((timing.poll, timing.landing), (Duration::from_millis(200), Duration::from_millis(300)));
    // By the real value: 29 seconds after the user's last key in a text field
    // Flow still waits; after 31 it goes on.
    let (u, ..) = uia_saved(Mode::Ghost);
    fast(&u, 120);
    let area = text_area(&u);
    let typing = Act::Type { text: "hi".into(), element: Some(area) };
    {
        let mut w = u.platform().w();
        w.idle = Some(Duration::from_secs(29));
        w.typing_idle = Some(Duration::from_secs(29));
    }
    assert_eq!(u.act(&typing, &Permit::run("ok"), None).unwrap_err(), UiaError::UserBusy("TextEdit".into()));
    assert!(done(&u).is_empty());
    quiet_for_31_seconds(&u);
    u.act(&typing, &Permit::run("ok"), None).unwrap();
    assert_eq!(inserts(&u), ["insert 2 hi"]);
    // The pause counts only for someone who is writing: with the focus on a
    // button, 29 seconds since the last key is a pause like any other.
    let (u, ..) = uia_saved(Mode::Ghost);
    {
        let mut w = u.platform().w();
        w.idle = Some(Duration::from_secs(29));
        w.typing_idle = Some(Duration::from_secs(29));
        w.focused.insert(10, 3);
    }
    let area = text_area(&u);
    u.act(&Act::Type { text: "hi".into(), element: Some(area) }, &Permit::run("ok"), None).unwrap();
}

#[test]
fn ghost_run_a_failed_refocus_presses_nothing_and_says_so() {
    // Flow typed into a field in the user's window and gave the focus back;
    // then that field's window closed (a compose window after Send).
    let (u, logged, waits) = uia_logged();
    reading(&u);
    let search = with_search(&u);
    u.act(&Act::Type { text: "query".into(), element: Some(search) }, &Permit::run("ok"), None).unwrap();
    {
        let mut w = u.platform().w();
        w.nodes.remove(&13);
        w.nodes.get_mut(&1).unwrap().1.retain(|c| *c != 13);
    }
    // That step fails plainly and presses nothing; the field is forgotten.
    let err = u.act(&key_step("return"), &Permit::run("ok"), None).unwrap_err();
    assert_eq!(err.to_string(), FIELD_GONE);
    assert_eq!(err.code(), "not_found");
    assert_eq!(last_logged(&logged), format!("Did not work: {FIELD_GONE_LOGGED} (Ghost mode)"));
    assert_eq!(steps(&u), ["focus 13", "focus 2"], "no key was pressed");
    assert_eq!(u.platform().w().focused[&10], 2, "the user's field keeps the focus");
    assert!(lock(&u.own).is_empty(), "the closed field is forgotten");
    // Once only: after it the run has no field of its own there, so the next
    // key step is refused at once. (Before decision L25 this test expected it
    // to wait and then press "key 10" once the user left, into whatever had
    // the focus in that app: their own field.)
    lock(&waits).clear();
    assert_eq!(u.act(&key_step("cmd+a"), &Permit::run("ok"), None).unwrap_err().to_string(), KEYS_NO_FIELD);
    u.platform().w().front = 20;
    let in_textedit = Act::Key { keys: "cmd+a".into(), repeat: 1, app: Some("TextEdit".into()) };
    assert_eq!(u.act(&in_textedit, &Permit::run("ok"), None).unwrap_err().to_string(), KEYS_NO_FIELD, "also once the user has left");
    assert_eq!(steps(&u), ["focus 13", "focus 2"]);
    assert!(lock(&waits).is_empty(), "nothing waited");

    // The field is still there but will not take the focus again (the app
    // says yes and leaves the focus in the user's draft): the same, for keys,
    // for text without an element, and for a menu command.
    for (act, said) in
        [(key_step("return"), FIELD_GONE), (unnamed_text("more"), FIELD_GONE_TEXT), (Act::Menu { path: vec!["Format".into(), "Font".into(), "Show Fonts".into()], app: None }, FIELD_GONE_MENU)]
    {
        let (u, ..) = uia_logged();
        reading(&u);
        let search = with_search(&u);
        u.act(&Act::Type { text: "query".into(), element: Some(search) }, &Permit::run("ok"), None).unwrap();
        u.platform().w().focus_ignored = true;
        let err = u.act(&act, &Permit::run("ok"), None).unwrap_err();
        assert_eq!(err.to_string(), said);
        assert!(key_targets(&u).is_empty() && inserts(&u).len() == 1 && !done(&u).iter().any(|d| d.starts_with("AXPress")), "{act:?}: nothing was sent: {:?}", done(&u));
        assert_eq!(area_value(&u), "Hello", "{act:?}: the draft that kept the focus is as it was");
        assert!(lock(&u.own).is_empty(), "{act:?}: the field is forgotten");
    }
}

#[test]
fn ghost_run_keys_follow_a_later_focus_or_typing_step() {
    // The run's own field in an app is the one it focused or typed into last
    // by naming it; its keys go there, not to the one before.
    //
    // Before decision L25 a Focus step did not give the run a field of its
    // own, and this test expected the Return after it to wait for the user to
    // leave (and then to go where the focus was). Now the Focus step is what
    // makes the element the run's own, so Return goes to it after the pause.
    let (u, ..) = uia_saved(Mode::Ghost);
    reading(&u);
    let search = with_search(&u);
    u.act(&Act::Type { text: "query".into(), element: Some(search) }, &Permit::run("ok"), None).unwrap();
    // (After the sixth review the Focus step names another text field, not the
    // Save button this test used: only a field that takes text may become the
    // run's own. The button is refused: ghost_run_only_a_text_field_becomes_the_runs_own.)
    let subject = with_field(&u, 20, "Subject");
    u.act(&Act::Focus { element: subject }, &Permit::run("ok"), None).unwrap();
    assert_eq!(lock(&u.own).iter().map(|o| (o.run.clone(), o.pid, o.handle)).collect::<Vec<_>>(), [(String::new(), 10, 20)], "one element per run and app: the newest");
    u.act(&key_step("return"), &Permit::run("ok"), None).unwrap();
    assert_eq!(steps(&u), ["focus 13", "focus 2", "focus 20", "key 10"]);
    assert_eq!(key_targets(&u), [Some(20)], "Return went to the field the Focus step chose, not to the field typed into before");
    assert_eq!(u.platform().w().focused[&10], 20, "the focus stays where the Focus step put it");

    // Typing into another field by naming it: the keys follow. (This part
    // expected Cmd+A to wait for the user to leave; the field the run named
    // in a typing step is now its own, so the keys go there after the pause.)
    let (u, ..) = uia_saved(Mode::Ghost);
    reading(&u);
    let search = with_search(&u);
    u.act(&Act::Type { text: "query".into(), element: Some(search) }, &Permit::run("ok"), None).unwrap();
    let area = text_area(&u);
    u.act(&Act::Type { text: "hi".into(), element: Some(area) }, &Permit::run("ok"), None).unwrap();
    u.act(&key_step("cmd+a"), &Permit::run("ok"), None).unwrap();
    assert_eq!(key_targets(&u), [Some(2)], "Cmd+A went to the field typed into last, not to the search field");
    assert_eq!(steps(&u), ["focus 13", "focus 2", "key 10"]);

    // Typing into the same field again keeps it: Return still goes to Flow's field after the pause.
    let (u, ..) = uia_saved(Mode::Ghost);
    reading(&u);
    let search = with_search(&u);
    for text in ["query", " more"] {
        u.act(&Act::Type { text: text.into(), element: Some(search.clone()) }, &Permit::run("ok"), None).unwrap();
    }
    u.act(&key_step("return"), &Permit::run("ok"), None).unwrap();
    assert_eq!(steps(&u), ["focus 13", "focus 2", "focus 13", "focus 2", "focus 13", "key 10", "focus 2"]);
    assert_eq!(key_targets(&u), [Some(13)]);
}

/// Finder's window gets a name field (52) with the user's half-written text
/// in it and the focus on it.
fn with_finder_draft(u: &Uia<Fake>) {
    let mut w = u.platform().w();
    let mut name = info("AXTextField", "Name");
    name.value = Some("Half a file na".into());
    name.value_settable = true;
    w.nodes.insert(52, (name, vec![]));
    w.nodes.get_mut(&50).unwrap().1.push(52);
    w.focused.insert(20, 52);
}

fn finder_draft(u: &Uia<Fake>) -> String {
    u.platform().w().nodes[&52].0.value.clone().unwrap_or_default()
}

#[test]
fn ghost_run_keys_in_a_background_app_go_only_to_the_runs_own_element() {
    // TextEdit is in front and the user is typing there. Finder is behind it,
    // with a draft of the user's in its name field: they started it and
    // switched away.
    //
    // Before decision L25 this test expected a key step in the app that is
    // not in front to press at once ("key 20"), into whatever had the focus
    // there. That is the user's draft too: the rule holds in every app.
    let (u, _, waits) = uia_saved(Mode::Ghost);
    with_finder_draft(&u);
    {
        let mut w = u.platform().w();
        w.idle = Some(Duration::ZERO);
        w.typing_idle = Some(Duration::ZERO);
    }
    let in_finder = |keys: &str| Act::Key { keys: keys.into(), repeat: 1, app: Some("Finder".into()) };
    let err = u.act(&in_finder("return"), &Permit::run("ok"), None).unwrap_err();
    assert_eq!(err.to_string(), KEYS_NO_FIELD.replace("TextEdit", "Finder"));
    assert!(done(&u).is_empty(), "nothing was pressed");
    // The run focuses a field of Finder by naming it; then its keys go there, at once.
    // (After the sixth review this is a text field, not the Back button the
    // test used: a button cannot become the run's own.)
    let back = finder_back(&u);
    let err = u.act(&Act::Press { element: back, action: "focus".into() }, &Permit::run("ok"), None).unwrap_err();
    assert_eq!(err.to_string(), NOT_A_FIELD.replace("{what}", "\"Back\"").replace("TextEdit", "Finder"));
    let search = {
        let mut w = u.platform().w();
        let mut field = info("AXTextField", "Search");
        field.value = Some(String::new());
        w.nodes.insert(53, (field, vec![]));
        w.nodes.get_mut(&50).unwrap().1.push(53);
        drop(w);
        id_of(&u.outline(Some("Finder"), 100).unwrap(), "Search")
    };
    let started = Instant::now();
    u.act(&Act::Press { element: search, action: "focus".into() }, &Permit::run("ok"), None).unwrap();
    u.act(&in_finder("return"), &Permit::run("ok"), None).unwrap();
    assert!(started.elapsed() < Duration::from_millis(500), "it did not wait");
    assert_eq!(steps(&u), ["focus 53", "key 20"]);
    assert_eq!(key_targets(&u), [Some(53)], "the key arrived at the run's own field, not at the user's draft");
    assert_eq!(finder_draft(&u), "Half a file na");
    assert!(lock(&waits).is_empty(), "nothing waited");
    let w = u.platform().w();
    assert_eq!((w.front, w.activations, w.focused[&10]), (10, 0, 2), "nothing came forward, and the user's caret in the app in front never moved");
}

fn capitals(text: &str) -> String {
    text.to_uppercase()
}

/// A phone number mask: a dash after the first three digits.
fn phone_mask(text: &str) -> String {
    let (head, tail) = text.split_at(3.min(text.len()));
    format!("{head}-{tail}")
}

fn smart_quotes(text: &str) -> String {
    text.replace('\'', "\u{2019}")
}

fn closing_bracket(text: &str) -> String {
    format!("{text})")
}

#[test]
fn ghost_run_a_field_that_changes_the_text_says_what_flow_sees() {
    // All of the text went in, but the field changed it as it was typed.
    // Flow says the field reads differently, what it says, and to read it
    // first; never that only part of the text is there.
    let cases: [(fn(&str) -> String, &str, &str); 3] = [(capitals, "hello", "HelloHELLO"), (phone_mask, "5551234", "Hello555-1234"), (smart_quotes, "it's", "Helloit\u{2019}s")];
    for (change, text, now) in cases {
        let (u, logged, _) = uia_logged();
        reading(&u);
        u.platform().w().field_changes = Some(change);
        let area = text_area(&u);
        let err = u.act(&Act::Type { text: text.into(), element: Some(area.clone()) }, &Permit::run("ok"), None).unwrap_err();
        let said = err.to_string();
        assert!(!said.contains("Part of the text"), "{said}");
        assert!(said.contains("now reads differently from what Flow typed"), "{said}");
        assert!(said.contains(&format!("It says \"{now}\".")), "{said}");
        assert!(said.ends_with("Read it before typing again."), "{said}");
        assert!(!said.contains("You started using"), "the user did nothing: {said}");
        assert_ne!(err.code(), "user_busy");
        assert_eq!(area_value(&u), now);
        // The action log says it without the field's text.
        let entry = lock(&logged).last().cloned().unwrap();
        assert!(entry.2.contains("now reads differently from what Flow typed"), "{}", entry.2);
        assert!(!entry.2.contains(now), "{}", entry.2);
        // Flow never guesses a rest: the same text again is typed whole.
        assert!(lock(&u.partial).is_none());
        u.platform().w().field_changes = None;
        u.act(&Act::Type { text: text.into(), element: Some(area) }, &Permit::run("ok"), None).unwrap();
        assert_eq!(inserts(&u).last().cloned(), Some(format!("insert 2 {text}")));
    }
    // A field that adds a closing bracket after the text still has all of it: typed.
    let (u, ..) = uia_logged();
    reading(&u);
    u.platform().w().field_changes = Some(closing_bracket);
    let area = text_area(&u);
    let typed = u.act(&Act::Type { text: "(a".into(), element: Some(area) }, &Permit::run("ok"), None).unwrap();
    assert!(typed.message.starts_with("Typed 2 characters"), "{}", typed.message);
}

/* ------------------------------- the one rule (decision L25), a test per act */

/// The user is typing in the app in front right now.
fn typing_now(u: &Uia<Fake>) {
    let mut w = u.platform().w();
    w.idle = Some(Duration::ZERO);
    w.typing_idle = Some(Duration::ZERO);
}

/// A search field with the actions a real one lists: AXConfirm is its Return key.
fn with_confirming_search(u: &Uia<Fake>) -> String {
    let id = with_search(u);
    u.platform().w().nodes.get_mut(&13).unwrap().0.actions = vec!["AXConfirm".into(), "AXCancel".into()];
    id
}

fn focus_of(u: &Uia<Fake>, pid: i32) -> u32 {
    u.platform().w().focused[&pid]
}

#[test]
fn ghost_run_a_focus_step_makes_the_field_the_runs_own() {
    // Three ways to say it, one step: the Focus act, a press with the action
    // "focus", and a plain press on a field that takes text (what a click
    // does there). None of them presses the field's AXConfirm, which is its
    // Return key.
    for way in ["act", "action", "press"] {
        let (u, _, waits) = uia_saved(Mode::Ghost);
        let search = with_confirming_search(&u);
        let focus = match way {
            "act" => Act::Focus { element: search.clone() },
            "action" => Act::Press { element: search.clone(), action: "focus".into() },
            _ => press(&search),
        };
        // In the app the user is using, taking the caret waits for them: here they are typing.
        typing_now(&u);
        fast(&u, 80);
        assert_eq!(u.act(&focus, &Permit::run("ok"), None).unwrap_err(), UiaError::UserBusy("TextEdit".into()), "{way}");
        assert!(done(&u).is_empty() && lock(&u.own).is_empty(), "{way}: nothing moved, nothing is the run's own yet");
        assert_eq!(lock(&waits).len(), 2, "{way}: the indicator said it waited");
        // They pause: the focus moves, and stays where the Focus step put it.
        fast(&u, 2_000);
        reading(&u);
        let acted = u.act(&focus, &Permit::run("ok"), None).unwrap();
        assert_eq!(acted.message, "Focused \"Search\" in TextEdit.", "{way}");
        assert_eq!(done(&u), ["focus 13"], "{way}: a focus message and nothing else, never AXConfirm");
        assert_eq!(focus_of(&u, 10), 13);
        // The field is the run's own: keys and text without an element go there.
        u.act(&key_step("return"), &Permit::run("ok"), None).unwrap();
        u.act(&unnamed_text("abc"), &Permit::run("ok"), None).unwrap();
        assert_eq!(key_targets(&u), [Some(13)], "{way}");
        assert_eq!(u.platform().w().text_targets, [13], "{way}");
        assert_eq!(area_value(&u), "Hello", "{way}: the user's draft is as it was");
    }
    // A field that says yes to the focus and does not take it is not the
    // run's own: nothing may be sent on the strength of it.
    let (u, ..) = uia_saved(Mode::Ghost);
    reading(&u);
    let search = with_search(&u);
    u.platform().w().focus_ignored = true;
    let err = u.act(&Act::Focus { element: search }, &Permit::run("ok"), None).unwrap_err();
    assert_eq!(err.to_string(), NO_FOCUS);
    assert!(lock(&u.own).is_empty());
    assert_eq!(u.act(&key_step("return"), &Permit::run("ok"), None).unwrap_err().to_string(), KEYS_NO_FIELD);
    assert!(key_targets(&u).is_empty());
    // Watch mode: a press on a field focuses it too, with the user watching.
    let (u, ..) = uia_saved(Mode::Watch);
    let search = with_confirming_search(&u);
    u.act(&press(&search), &Permit::run("ok"), None).unwrap();
    assert_eq!(done(&u), ["focus 13"]);
}

#[test]
fn ghost_run_text_goes_out_only_when_the_focus_is_seen_on_the_named_field() {
    // Typing by naming a field: Flow asks the app to focus it, then pastes or
    // sends keys, and those land in whatever has the keyboard. An app may say
    // yes to the focus and leave it in the user's draft. Flow checks first.
    // In the app in front (a paste):
    let (u, logged, _) = uia_logged();
    reading(&u);
    let search = with_search(&u);
    u.platform().w().focus_ignored = true;
    let err = u.act(&Act::Type { text: "query".into(), element: Some(search) }, &Permit::run("ok"), None).unwrap_err();
    assert_eq!(err.to_string(), NO_FOCUS);
    assert_eq!(err.code(), "unsupported");
    assert!(inserts(&u).is_empty(), "nothing was pasted");
    assert_eq!(area_value(&u), "Hello", "the draft that kept the focus is as it was");
    assert!(lock(&u.own).is_empty(), "a field that did not take the focus is not the run's own");
    assert_eq!(last_logged(&logged), format!("Did not work: {NO_FOCUS} (Ghost mode)"));
    // In an app that is not in front (keys to a web page):
    let (u, ..) = uia_saved(Mode::Ghost);
    with_finder_draft(&u);
    let name = {
        let mut w = u.platform().w();
        let mut other = info("AXTextField", "Search");
        other.value = Some(String::new());
        w.nodes.insert(53, (other, vec![]));
        w.nodes.get_mut(&50).unwrap().1.push(53);
        w.keys_follow_focus = true;
        w.focus_ignored = true;
        drop(w);
        id_of(&u.outline(Some("Finder"), 100).unwrap(), "Search")
    };
    let err = u.act(&Act::Type { text: "query".into(), element: Some(name.clone()) }, &Permit::run("ok"), None).unwrap_err();
    assert_eq!(err.to_string(), NO_FOCUS.replace("TextEdit", "Finder"));
    assert!(inserts(&u).is_empty());
    assert_eq!(finder_draft(&u), "Half a file na", "the user's draft in the app behind is as it was");
    // An app that does not say where its focus is: Flow cannot see it there, so it sends nothing.
    {
        let mut w = u.platform().w();
        w.focus_ignored = false;
        w.focus_unreported = true;
    }
    let name = id_of(&u.outline(Some("Finder"), 100).unwrap(), "Search");
    assert!(u.act(&Act::Type { text: "query".into(), element: Some(name) }, &Permit::run("ok"), None).is_err());
    assert!(inserts(&u).is_empty());
    // When the focus is seen on the field, the text lands there and nowhere else.
    u.platform().w().focus_unreported = false;
    let name = id_of(&u.outline(Some("Finder"), 100).unwrap(), "Search");
    u.act(&Act::Type { text: "query".into(), element: Some(name) }, &Permit::run("ok"), None).unwrap();
    assert_eq!(u.platform().w().text_targets, [53]);
    assert_eq!(finder_draft(&u), "Half a file na");
    // A field whose own text box takes the focus (a combo box) counts as focused.
    let (u, ..) = uia_saved(Mode::Ghost);
    reading(&u);
    let search = with_search(&u);
    {
        let mut w = u.platform().w();
        w.nodes.get_mut(&13).unwrap().0.role = "AXComboBox".into();
        w.nodes.insert(14, (info("AXTextField", ""), vec![]));
        w.nodes.get_mut(&13).unwrap().1.push(14);
        w.focused.insert(10, 14);
    }
    // (The fake's outer field does not show its inner box's text, so only where the text went is checked.)
    let _ = u.act(&Act::Type { text: "query".into(), element: Some(search) }, &Permit::run("ok"), None);
    assert_eq!(u.platform().w().text_targets, [14], "the text went into the field's own box");
    assert!(!done(&u).iter().any(|d| d.starts_with("focus")), "the focus was already inside the field");
}

#[test]
fn ghost_run_a_press_carries_no_keys_and_never_raises_a_window() {
    // A press goes to the element it names by an accessibility message. The
    // user is typing in that very window: no wait, no key, no text, no focus
    // moved, nothing forward.
    let (u, _, waits) = uia_saved(Mode::Ghost);
    typing_now(&u);
    let o = u.outline(Some("TextEdit"), 100).unwrap();
    u.act(&press(&id_of(&o, "Save")), &Permit::run("ok"), None).unwrap();
    assert_eq!(done(&u), ["AXPress 3"]);
    assert!(key_targets(&u).is_empty() && u.platform().w().text_targets.is_empty());
    assert_eq!((focus_of(&u, 10), area_value(&u).as_str()), (2, "Hello"), "the caret and the draft are the user's");
    assert!(lock(&waits).is_empty());
    assert_eq!(u.platform().w().activations, 0);

    // Raise would bring a window forward: never in Ghost mode, in front or behind.
    u.platform().w().nodes.get_mut(&1).unwrap().0.actions = vec!["AXRaise".into()];
    u.platform().w().nodes.get_mut(&50).unwrap().0.actions = vec!["AXRaise".into()];
    for app in ["TextEdit", "Finder"] {
        let o = u.outline(Some(app), 100).unwrap();
        let window = o.elements.iter().find(|e| e.role == "window").unwrap().id.clone();
        let err = u.act(&Act::Press { element: window.clone(), action: "raise".into() }, &Permit::run("ok"), None).unwrap_err();
        assert_eq!(err.to_string(), NO_RAISE, "{app}");
        if app == "TextEdit" {
            continue;
        }
        assert!(u.in_mode(Mode::Watch, || u.act(&Act::Press { element: window, action: "raise".into() }, &Permit::run("ok"), None)).is_ok(), "Watch mode may raise");
    }
    assert_eq!(done(&u), ["AXPress 3", "AXRaise 50"], "only Watch mode's raise reached the system");

    // Confirm and cancel on a field that takes text are its Return and Esc
    // keys by another name: only into the run's own field.
    let (u, logged, _) = uia_logged();
    reading(&u);
    let search = with_confirming_search(&u);
    for action in ["confirm", "cancel"] {
        let err = u.act(&Act::Press { element: search.clone(), action: action.into() }, &Permit::run("ok"), None).unwrap_err();
        assert_eq!(err.to_string(), CONFIRM_NOT_OWN.replace("confirm", action));
        assert_eq!(last_logged(&logged), format!("Did not work: {} (Ghost mode)", CONFIRM_NOT_OWN_LOGGED.replace("confirm", action)));
    }
    assert!(done(&u).is_empty(), "no Return and no Esc reached the field");
    u.act(&Act::Type { text: "query".into(), element: Some(search.clone()) }, &Permit::run("ok"), None).unwrap();
    u.act(&Act::Press { element: search.clone(), action: "confirm".into() }, &Permit::run("ok"), None).unwrap();
    assert_eq!(done(&u).last().map(String::as_str), Some("AXConfirm 13"), "into the field the run typed into, it may");
    // In the app the user is using it waits for them, like a key.
    typing_now(&u);
    fast(&u, 80);
    assert_eq!(u.act(&Act::Press { element: search, action: "confirm".into() }, &Permit::run("ok"), None).unwrap_err(), UiaError::UserBusy("TextEdit".into()));

    // A press that opens a menu takes the keyboard while the menu is open: in
    // the app the user is using it waits for them; behind them it does not.
    let (u, ..) = uia_saved(Mode::Ghost);
    typing_now(&u);
    fast(&u, 80);
    let o = u.outline(Some("TextEdit"), 100).unwrap();
    for (label, action) in [("Size", "press"), ("Save", "show_menu")] {
        let err = u.act(&Act::Press { element: id_of(&o, label), action: action.into() }, &Permit::run("ok"), None).unwrap_err();
        assert_eq!(err, UiaError::UserBusy("TextEdit".into()), "{label} {action}");
    }
    assert!(done(&u).is_empty());
    u.platform().w().front = 20;
    let o = u.outline(Some("TextEdit"), 100).unwrap();
    u.act(&press(&id_of(&o, "Size")), &Permit::run("ok"), None).unwrap();
    assert_eq!(done(&u), ["AXPress 9"]);
}

#[test]
fn ghost_run_set_value_goes_to_the_named_element_and_waits_for_the_users_own_field() {
    // Setting a value is a message to the element it names: no key, no paste,
    // no focus. The user is typing in the same window, in another field.
    let (u, _, waits) = uia_saved(Mode::Ghost);
    fast(&u, 80);
    typing_now(&u);
    let search = with_search(&u);
    u.act(&Act::SetValue { element: search, value: "query".into() }, &Permit::run("ok"), None).unwrap();
    assert_eq!(done(&u), ["value 13 query"]);
    assert_eq!((focus_of(&u, 10), area_value(&u).as_str()), (2, "Hello"));
    assert!(lock(&waits).is_empty());
    // The field the user is typing in right now: it waits for them.
    let area = text_area(&u);
    assert_eq!(u.act(&Act::SetValue { element: area, value: "x".into() }, &Permit::run("ok"), None).unwrap_err(), UiaError::UserBusy("TextEdit".into()));
    // A pop-up opens its menu to pick, which takes the keyboard: it waits too.
    let size = id_of(&u.outline(Some("TextEdit"), 100).unwrap(), "Size");
    assert_eq!(u.act(&Act::SetValue { element: size.clone(), value: "Large".into() }, &Permit::run("ok"), None).unwrap_err(), UiaError::UserBusy("TextEdit".into()));
    assert_eq!(done(&u), ["value 13 query"], "neither reached the system");
    // When the user is in another app, both go at once, and nothing comes forward.
    u.platform().w().front = 20;
    let size = id_of(&u.outline(Some("TextEdit"), 100).unwrap(), "Size");
    u.act(&Act::SetValue { element: size, value: "Large".into() }, &Permit::run("ok"), None).unwrap();
    assert_eq!(done(&u).last().map(String::as_str), Some("pick 9 Large"));
    assert!(key_targets(&u).is_empty() && u.platform().w().text_targets.is_empty());
    assert_eq!(u.platform().w().activations, 0);
}

fn show_fonts(app: Option<&str>) -> Act {
    Act::Menu { path: vec!["Format".into(), "Font".into(), "Show Fonts".into()], app: app.map(str::to_string) }
}

#[test]
fn ghost_run_a_menu_command_goes_only_with_the_focus_on_the_runs_own_element() {
    // A menu command acts on what has the keyboard focus in its app: Paste
    // and Delete change that field's text, Select All its selection, Cut and
    // Copy the clipboard, Send sends the window. With no element of the run's
    // own there, Flow chooses nothing, at once, in front or behind.
    let (u, logged, waits) = uia_logged();
    for (front, when) in [(10, "the user is in the app"), (20, "the user is in another app")] {
        u.platform().w().front = front;
        let err = u.act(&show_fonts(Some("TextEdit")), &Permit::run("ok"), None).unwrap_err();
        assert_eq!(err.to_string(), MENU_NO_FIELD, "{when}");
        assert_eq!(last_logged(&logged), format!("Did not work: {MENU_NO_FIELD_LOGGED} (Ghost mode)"), "{when}");
    }
    assert!(done(&u).is_empty() && lock(&waits).is_empty(), "nothing was chosen and nothing waited");
    // With one, the command is chosen with the focus there, and the user gets the caret back.
    let (u, ..) = uia_saved(Mode::Ghost);
    reading(&u);
    let search = with_search(&u);
    u.act(&Act::Type { text: "query".into(), element: Some(search) }, &Permit::run("ok"), None).unwrap();
    let chosen = u.act(&show_fonts(None), &Permit::run("ok"), None).unwrap();
    assert_eq!(chosen.message, "Chose Format > Font > Show Fonts in TextEdit.");
    assert_eq!(steps(&u), ["focus 13", "focus 2", "focus 13", "AXPress 90", "focus 2"], "the focus was on the run's own field when the command ran");
    // In the app the user is using it waits for them first.
    typing_now(&u);
    fast(&u, 80);
    assert_eq!(u.act(&show_fonts(None), &Permit::run("ok"), None).unwrap_err(), UiaError::UserBusy("TextEdit".into()));
    assert_eq!(steps(&u).iter().filter(|s| s.starts_with("AXPress")).count(), 1);
}

#[test]
fn ghost_run_a_scroll_names_its_element() {
    // Without an element a scroll would go to the window in front: the one
    // the user is reading. Ghost mode refuses, before anyone is asked.
    let (u, ..) = uia_saved(Mode::Ghost);
    let unnamed = Act::Scroll { direction: Direction::Down, element: None, amount: 3 };
    assert_eq!(u.describe(&unnamed).unwrap_err().to_string(), SCROLL_NO_ELEMENT);
    assert_eq!(u.act(&unnamed, &Permit::run("ok"), None).unwrap_err().to_string(), SCROLL_NO_ELEMENT);
    assert!(done(&u).is_empty());
    // By id it scrolls that element and touches nothing else, with the user typing next to it.
    typing_now(&u);
    let o = u.outline(Some("TextEdit"), 100).unwrap();
    let area = o.elements.iter().find(|e| e.role == "scroll area").unwrap().id.clone();
    let scrolled = u.act(&Act::Scroll { direction: Direction::Down, element: Some(area), amount: 3 }, &Permit::run("ok"), None).unwrap();
    assert_eq!(scrolled.message, "Scrolled the scroll area down in TextEdit.");
    assert_eq!(done(&u), ["scroll 10 0 -3"]);
    assert_eq!((focus_of(&u, 10), area_value(&u).as_str()), (2, "Hello"));
    assert!(key_targets(&u).is_empty());
    assert_eq!(u.platform().w().activations, 0);
}

#[test]
fn ghost_run_a_tab_in_front_of_the_user_waits_for_them() {
    // Finder is the app in front and the user is typing there.
    let (u, _, waits) = uia_saved(Mode::Ghost);
    fast(&u, 80);
    u.platform().w().front = 20;
    typing_now(&u);
    let err = u.show_tab("Finder", "Docs", &Permit::run("ok"), None).unwrap_err();
    assert_eq!(err, UiaError::UserBusy("Finder".into()));
    assert!(done(&u).is_empty(), "the tab in front of them did not change");
    assert_eq!(*lock(&waits), vec![Some("Finder".to_string()), None]);
    // The tab they already look at needs no wait and no press.
    u.show_tab("Finder", "Inbox", &Permit::run("ok"), None).unwrap();
    assert!(done(&u).is_empty());
    // When they pause, the tab is pressed; its window is never raised.
    fast(&u, 2_000);
    reading(&u);
    u.show_tab("Finder", "Docs", &Permit::run("ok"), None).unwrap();
    assert_eq!(done(&u), ["AXPress 61"]);
    assert_eq!(u.platform().w().activations, 0);
}

#[test]
fn ghost_run_pointing_and_captions_touch_nothing() {
    let (u, ..) = uia_saved(Mode::Ghost);
    typing_now(&u);
    let o = u.outline(Some("TextEdit"), 100).unwrap();
    u.point(Some(&id_of(&o, "Save")), None, "Click Save to keep your work.", Some("Codex")).unwrap();
    u.point(None, Some((5.0, 6.0)), "", None).unwrap();
    u.caption(Some("Codex"), "Working on it.");
    u.reading(Some("Codex"), "Reading the screen");
    u.find(Some("save"), None, Some("TextEdit"), 20).unwrap();
    u.sight(Some("TextEdit"), sight::SightOptions::default()).unwrap();
    // Listing a browser's tabs, and waiting for a window to hold still (what the wait tool does).
    let (_, tabs) = u.tabs("Finder").unwrap();
    assert_eq!(tabs.iter().map(|t| t.title.as_str()).collect::<Vec<_>>(), ["Inbox", "Docs"]);
    u.settle(Some("TextEdit"), sight::SightOptions::default(), Duration::from_millis(400), &|| false).unwrap();
    u.capture_target(Some("TextEdit"), None).unwrap();
    assert!(done(&u).is_empty(), "nothing reached the system");
    let w = u.platform().w();
    assert_eq!((w.front, w.activations, w.focused[&10]), (10, 0, 2));
}

#[test]
fn ghost_run_an_element_in_a_window_behind_is_left_alone() {
    // The run typed into a field of the user's front app; then the user
    // brought another window of that app forward. Focusing the field again
    // could raise its window, so Flow does not, and presses nothing.
    let (u, ..) = uia_saved(Mode::Ghost);
    reading(&u);
    let search = with_search(&u);
    u.act(&Act::Type { text: "query".into(), element: Some(search) }, &Permit::run("ok"), None).unwrap();
    {
        let mut w = u.platform().w();
        w.nodes.insert(30, (info("AXWindow", "Other"), vec![31]));
        w.nodes.insert(31, (info("AXTextArea", ""), vec![]));
        w.windows.insert(10, 30);
        w.focused.insert(10, 31);
    }
    let err = u.act(&key_step("return"), &Permit::run("ok"), None).unwrap_err();
    assert_eq!(err.to_string(), OTHER_WINDOW);
    assert!(key_targets(&u).is_empty());
    assert_eq!(focus_of(&u, 10), 31, "the caret stays in the window the user is looking at");
}

#[test]
fn ghost_run_own_fields_are_kept_per_caller() {
    // Two MCP clients (and two sessions of one client) each have their own
    // run key. A field one of them typed into is not the other's: its keys
    // go nowhere. Before decision L25 every MCP call shared one empty key.
    let (u, ..) = uia_saved(Mode::Ghost);
    u.platform().w().front = 20;
    let search = with_search(&u);
    let (claude, codex, claude_again) = (RunCtx::caller("mcp:1:claude-code"), RunCtx::caller("mcp:2:codex"), RunCtx::caller("mcp:3:claude-code"));
    let in_textedit = || Act::Key { keys: "return".into(), repeat: 1, app: Some("TextEdit".into()) };
    u.in_run(claude.clone(), || u.act(&Act::Type { text: "query".into(), element: Some(search) }, &Permit::run("ok"), None)).unwrap();
    for other in [codex.clone(), claude_again, RunCtx::default(), RunCtx::new(Mode::Ghost, "plan-1", Arc::new(AtomicBool::new(false)))] {
        let key = other.key.clone();
        let err = u.in_run(other, || u.act(&in_textedit(), &Permit::run("ok"), None)).unwrap_err();
        assert_eq!(err.to_string(), KEYS_NO_FIELD, "{key}");
    }
    assert!(key_targets(&u).is_empty(), "no other caller's key reached the field");
    u.in_run(claude.clone(), || u.act(&in_textedit(), &Permit::run("ok"), None)).unwrap();
    assert_eq!(key_targets(&u), [Some(13)]);
    // Per app as well: the same client has nothing of its own in Finder.
    let err = u.in_run(claude.clone(), || u.act(&Act::Key { keys: "return".into(), repeat: 1, app: Some("Finder".into()) }, &Permit::run("ok"), None)).unwrap_err();
    assert_eq!(err.to_string(), KEYS_NO_FIELD.replace("TextEdit", "Finder"));
    // When the client disconnects, what was kept for its session is forgotten.
    u.grant_for_test("mcp:1:claude-code", 10);
    assert!(u.remembers_runs("mcp:1:"));
    u.forget_runs("mcp:1:");
    assert!(!u.remembers_runs("mcp:1:"));
    assert_eq!(u.in_run(claude, || u.act(&in_textedit(), &Permit::run("ok"), None)).unwrap_err().to_string(), KEYS_NO_FIELD);
    assert_eq!(key_targets(&u).len(), 1);
    // "Use it now" belongs to one caller too (`ghost_run_use_it_now_belongs_to_the_run_that_asked`).
}

#[test]
fn ghost_run_describe_judges_the_runs_own_element() {
    // What the permission rules judge is where the keys and the text would
    // go: the run's own element, not the user's field that has the focus.
    // With none, the refusal comes before anyone is asked.
    let (u, ..) = uia_saved(Mode::Ghost);
    reading(&u);
    assert_eq!(u.describe(&key_step("cmd+s")).unwrap_err().to_string(), KEYS_NO_FIELD);
    assert_eq!(u.describe(&unnamed_text("hi")).unwrap_err().to_string(), TEXT_NO_FIELD);
    assert_eq!(u.describe(&show_fonts(None)).unwrap_err().to_string(), MENU_NO_FIELD);
    let search = with_search(&u);
    u.act(&Act::Type { text: "query".into(), element: Some(search) }, &Permit::run("ok"), None).unwrap();
    let k = u.describe(&key_step("cmd+s")).unwrap();
    assert_eq!((k.keys.as_str(), k.role.as_str(), k.label.as_str()), ("cmd+s", "AXTextField", "Search"));
    let ty = u.describe(&unnamed_text("hi")).unwrap();
    assert_eq!((ty.text.as_str(), ty.role.as_str(), ty.label.as_str()), ("hi", "AXTextField", "Search"));
    assert_eq!(u.describe(&show_fonts(None)).unwrap().label, "Show Fonts");
}

#[test]
fn ghost_run_every_refusal_says_what_to_do_next() {
    // The words a model reads when Flow presses, types, or chooses nothing.
    // Each ends with one plain sentence that says what to do next.
    let app = "TextEdit";
    let said = |e: UiaError| (e.to_string(), e.logged(), e.code());
    assert_eq!(said(Directed::Keys.no_own(app)), (KEYS_NO_FIELD.into(), KEYS_NO_FIELD_LOGGED.into(), "not_found"));
    assert_eq!(said(Directed::Text.no_own(app)), (TEXT_NO_FIELD.into(), TEXT_NO_FIELD_LOGGED.into(), "not_found"));
    assert_eq!(said(Directed::Menu.no_own(app)), (MENU_NO_FIELD.into(), MENU_NO_FIELD_LOGGED.into(), "not_found"));
    assert_eq!(said(Directed::Keys.gone(app)), (FIELD_GONE.into(), FIELD_GONE_LOGGED.into(), "not_found"));
    assert_eq!(said(Directed::Text.gone(app)), (FIELD_GONE_TEXT.into(), "Typed nothing in TextEdit: the field Flow chose is no longer there.".into(), "not_found"));
    assert_eq!(said(Directed::Menu.gone(app)), (FIELD_GONE_MENU.into(), "Chose nothing from the menu in TextEdit: the field Flow chose is no longer there.".into(), "not_found"));
    assert_eq!(said(UiaError::UserBusy(app.into())), (USER_BUSY.into(), USER_BUSY.into(), "user_busy"));
    assert_eq!(GHOST_NO_RAISE, NO_RAISE);
    assert_eq!(SCROLL_UNNAMED, SCROLL_NO_ELEMENT);
    let next_step = [
        (
            KEYS_NO_FIELD,
            "For a shortcut such as cmd+s, choose the command from the menu by its name; to press keys in a text field, focus it first (press it by its id with the action \"focus\"); or use Watch mode for this step.",
        ),
        (TEXT_NO_FIELD, "Type again with the id of the text field, or set its value by id, or use Watch mode for this step."),
        (MENU_NO_FIELD, "Focus the text field first (press it by its id with the action \"focus\"), or set the field's value by id, or use Watch mode for this step."),
        (FIELD_GONE, "Read the window again, then focus the field you want, or use Watch mode for this step."),
        (FIELD_GONE_TEXT, "Read the window again, then focus the field you want, or use Watch mode for this step."),
        (FIELD_GONE_MENU, "Read the window again, then focus the field you want, or use Watch mode for this step."),
        (NO_FOCUS, "Set its value by id instead, or use Watch mode for this step."),
        (CONFIRM_NOT_OWN, "Focus it first (press it by its id with the action \"focus\"), or use Watch mode for this step."),
        (FOCUS_LEFT, "Focus the text field you want next by its id and press the rest there, or use Watch mode for this step."),
        (NO_RAISE, "Use Watch mode for this step."),
        (NOT_A_FIELD, "Name the text field itself by its id; for a command, choose it from the menu by its name; or use Watch mode for this step."),
        (UNASKED, "The person has to allow this first, and they were not asked, so Flow did nothing."),
        (NOT_ALLOWED, "Do not try it again; use another field or stop."),
        (SCROLL_NO_ELEMENT, "Scroll again with the id of the element to scroll."),
        (OTHER_WINDOW, "In Ghost mode Flow does not bring a window forward; use Watch mode for this step."),
        (USER_BUSY, "Switch to another app, or press Use it now on Flow's sign at the top of the screen."),
    ];
    // A refusal that could be a dead end names a way that always exists: the
    // menu command by its name, the value by id, or Watch mode for the step.
    for (words, _) in next_step.iter().filter(|(w, _)| ![UNASKED, NOT_ALLOWED, SCROLL_NO_ELEMENT, USER_BUSY].contains(w)) {
        assert!(words.contains("Watch mode for this step") || words.contains("from the menu by its name") || words.contains("value by id"), "{words}");
    }
    for (words, next) in next_step {
        assert!(words.ends_with(next), "{words}");
        assert!(!words.contains('\u{2014}') && words.is_ascii(), "plain characters only: {words}");
    }
    // NO_FOCUS, CONFIRM_NOT_OWN and OTHER_WINDOW are asserted word for word
    // where they happen: ghost_run_text_goes_out_only_when_the_focus_is_seen_on_the_named_field,
    // ghost_run_a_press_carries_no_keys_and_never_raises_a_window, and
    // ghost_run_an_element_in_a_window_behind_is_left_alone.
}

#[test]
fn ghost_run_words_for_a_person_never_hold_the_users_text() {
    // The user's draft says "Dear Ada, the secret plan is". Every way Flow
    // can fail next to it is logged (the action log is saved and shown in
    // the app) without a word of it.
    let draft = "Dear Ada, the secret plan is";
    let (u, logged, _) = uia_logged();
    u.platform().w().nodes.get_mut(&2).unwrap().0.value = Some(draft.into());
    let search = with_search(&u);
    let area = text_area(&u);
    // Refusals with no field of the run's own.
    for act in [key_step("return"), unnamed_text("hi"), show_fonts(None), Act::Scroll { direction: Direction::Down, element: None, amount: 3 }] {
        let _ = u.act(&act, &Permit::run("ok"), None).unwrap_err();
    }
    // Typing into the user's own field by naming it, cut short by the user: the model hears what the field says, the log does not.
    reading(&u);
    u.platform().w().user_types_after = Some(3);
    let err = u.act(&Act::Type { text: "hello world".into(), element: Some(area.clone()) }, &Permit::run("ok"), None).unwrap_err();
    assert!(err.to_string().contains(draft), "the model is told what the field says: {err}");
    assert!(!err.logged().contains("Dear") && !err.logged().contains("secret"), "{}", err.logged());
    // A field that will not take the focus, and one that is gone.
    {
        let mut w = u.platform().w();
        w.user_types_after = None;
        w.focus_ignored = true;
    }
    reading(&u);
    let _ = u.act(&Act::Type { text: "query".into(), element: Some(search.clone()) }, &Permit::run("ok"), None).unwrap_err();
    u.platform().w().focus_ignored = false;
    u.act(&Act::Type { text: "query".into(), element: Some(search) }, &Permit::run("ok"), None).unwrap();
    u.platform().w().focus_ignored = true;
    let _ = u.act(&key_step("return"), &Permit::run("ok"), None).unwrap_err();
    // Waiting for the user and giving up.
    fast(&u, 60);
    typing_now(&u);
    let _ = u.act(&Act::Type { text: "x".into(), element: Some(area) }, &Permit::run("ok"), None).unwrap_err();
    let log = lock(&logged);
    assert!(log.len() >= 9, "{} entries", log.len());
    for (_, tool, description, _) in log.iter() {
        for word in ["Dear", "Ada", "secret", "plan is"] {
            assert!(!description.contains(word), "{tool}: {description}");
        }
        assert!(description.ends_with("(Ghost mode)"), "{description}");
    }
}

#[test]
fn ghost_run_typing_never_leaves_flows_text_on_the_clipboard() {
    // Flow's own typing pastes through `platform::insert_text_only`, which
    // puts the user's clipboard back on every path and never leaves the text
    // there (`platform::macos::insert::tests`). The dictation calls, which
    // leave the text on the clipboard when a paste cannot be done, are not
    // for this layer.
    for (file, source) in [("macos.rs", include_str!("macos.rs")), ("windows.rs", include_str!("windows.rs")), ("mod.rs", include_str!("mod.rs"))] {
        let code: String = source.lines().filter(|l| !l.trim_start().starts_with("//")).collect::<Vec<_>>().join("\n");
        for call in ["platform::insert_text(", "platform::replace_selection(", "platform::copy_to_clipboard(", "copy_to_clipboard("] {
            assert!(!code.contains(call), "uia/{file} calls {call}");
        }
        if file != "mod.rs" {
            assert!(code.contains("platform::insert_text_only("), "uia/{file} pastes through insert_text_only");
        }
    }
}

/* ------------------------------------- after the sixth review: the focus check */

/// TextEdit's window holds a web area, that holds a scroll area, that holds
/// the user's half-written message, which has the focus (like a chat app's
/// composer). Returns the ids of the window, the web area and the scroll area.
fn with_composer(u: &Uia<Fake>) -> [String; 3] {
    {
        let mut w = u.platform().w();
        let mut draft = info("AXTextArea", "Message");
        draft.value = Some("Half a message".into());
        draft.value_settable = true;
        w.nodes.insert(15, (info("AXWebArea", ""), vec![17]));
        w.nodes.insert(17, (info("AXScrollArea", "Thread"), vec![16]));
        w.nodes.insert(16, (draft, vec![]));
        w.nodes.get_mut(&1).unwrap().1.push(15);
        w.focused.insert(10, 16);
    }
    let o = u.outline(Some("TextEdit"), 100).unwrap();
    let by_role = |role: &str| o.elements.iter().find(|e| e.role == role).unwrap_or_else(|| panic!("no {role}")).id.clone();
    [by_role("window"), by_role("web area"), id_of(&o, "Thread")]
}

fn composer(u: &Uia<Fake>) -> String {
    u.platform().w().nodes[&16].0.value.clone().unwrap_or_default()
}

/// TextEdit's window gets another empty text field.
fn with_field(u: &Uia<Fake>, node: u32, title: &str) -> String {
    {
        let mut w = u.platform().w();
        let mut field = info("AXTextField", title);
        field.value = Some(String::new());
        field.value_settable = true;
        w.nodes.insert(node, (field, vec![]));
        w.nodes.get_mut(&1).unwrap().1.push(node);
    }
    id_of(&u.outline(Some("TextEdit"), 100).unwrap(), title)
}

/// The first step that names a field which already had the focus, with text in it.
/// A step into a field that holds text Flow did not write, run before the person was asked.
const UNASKED: &str = "The text area in TextEdit already holds text that Flow did not write. The person has to allow this first, and they were not asked, so Flow did nothing.";
const UNASKED_LOGGED: &str = "Did nothing with the text area in TextEdit: it already holds text Flow did not write, and you were not asked.";
/// What the model hears when the person said no or did not answer.
const NOT_ALLOWED: &str =
    "The text area in TextEdit already holds text that Flow did not write. The person was asked and did not allow Flow to use it, so Flow did nothing. Do not try it again; use another field or stop.";

/// A Focus step, or typing by id, on something that is not a field that takes text.
const NOT_A_FIELD: &str = "In Ghost mode Flow sends keys and text only into a field that takes text, and {what} in TextEdit is not one, so Flow did nothing. Name the text field itself by its id; for a command, choose it from the menu by its name; or use Watch mode for this step.";
const NOT_A_FIELD_LOGGED: &str = "Did nothing with {what} in TextEdit: it is not a field that takes text.";

#[test]
fn ghost_run_a_container_that_holds_the_users_draft_never_becomes_the_runs_own() {
    // The sixth review's finding. The user left a half-written message in a
    // chat app and switched away; its composer has the app's focus. A window,
    // a web area and a scroll area all have ids, and the composer sits inside
    // each. Naming one of them must not make it the run's own on the strength
    // of the user's focus being somewhere inside it: Flow's text would be
    // pasted into the draft, and a later Return would send it.
    for front in [20, 10] {
        for (n, what) in [(0, "\"Untitled\""), (1, "the web area"), (2, "\"Thread\"")] {
            for way in ["focus", "press focus", "type"] {
                let (u, logged, waits) = uia_logged();
                u.platform().w().front = front;
                reading(&u);
                let id = with_composer(&u)[n].clone();
                let act = match way {
                    "focus" => Act::Focus { element: id },
                    "press focus" => Act::Press { element: id, action: "focus".into() },
                    _ => Act::Type { text: "sent by Flow".into(), element: Some(id) },
                };
                let case = format!("{way} on {what}, app {front} in front");
                let err = u.act(&act, &Permit::run("ok"), None).unwrap_err();
                assert_eq!(err.to_string(), NOT_A_FIELD.replace("{what}", what), "{case}");
                assert_eq!(last_logged(&logged), format!("Did not work: {} (Ghost mode)", NOT_A_FIELD_LOGGED.replace("{what}", what)), "{case}");
                assert!(lock(&u.own).is_empty(), "{case}: the container is not the run's own");
                // Nothing of the run's own there: a Return, text without an id, and Select All go nowhere.
                let in_app = |keys: &str| Act::Key { keys: keys.into(), repeat: 1, app: Some("TextEdit".into()) };
                assert_eq!(u.act(&in_app("return"), &Permit::run("ok"), None).unwrap_err().to_string(), KEYS_NO_FIELD, "{case}");
                assert_eq!(u.act(&in_app("cmd+a delete"), &Permit::run("ok"), None).unwrap_err().to_string(), KEYS_NO_FIELD, "{case}");
                assert!(done(&u).is_empty(), "{case}: nothing was typed, pressed or focused: {:?}", done(&u));
                assert!(key_targets(&u).is_empty() && u.platform().w().text_targets.is_empty(), "{case}");
                assert_eq!(composer(&u), "Half a message", "{case}: the draft is as it was");
                assert_eq!(focus_of(&u, 10), 16, "{case}: the draft keeps the caret");
                assert!(lock(&waits).is_empty(), "{case}: refused at once, nothing waited");
            }
        }
    }
}

#[test]
fn ghost_run_only_a_combo_box_or_search_field_counts_its_inner_box_as_itself() {
    // A combo box, and a search field, hold their own text box one or two
    // levels down; the app reports the focus on that box. That still counts.
    for (role, subrole, levels) in [("AXComboBox", "", 1), ("AXTextField", "AXSearchField", 2)] {
        let (u, ..) = uia_saved(Mode::Ghost);
        u.platform().w().front = 20;
        let search = with_search(&u);
        {
            let mut w = u.platform().w();
            let field = &mut w.nodes.get_mut(&13).unwrap().0;
            field.role = role.into();
            field.subrole = subrole.into();
            // 13 > 18, or 13 > 14 > 18: the inner box is the last one.
            w.nodes.insert(18, (info("AXTextField", ""), vec![]));
            if levels == 1 {
                w.nodes.get_mut(&13).unwrap().1.push(18);
            } else {
                w.nodes.insert(14, (info("AXGroup", ""), vec![18]));
                w.nodes.get_mut(&13).unwrap().1.push(14);
            }
            w.focused.insert(10, 18);
            // A web page: the keys go to whatever has the focus.
            w.keys_follow_focus = true;
        }
        let _ = u.act(&Act::Type { text: "query".into(), element: Some(search) }, &Permit::run("ok"), None);
        assert_eq!(u.platform().w().text_targets, [18], "{role}: the text went into the field's own box");
        assert!(!done(&u).iter().any(|d| d.starts_with("focus")), "{role}: the focus was already in the field's own box");
        u.act(&Act::Key { keys: "return".into(), repeat: 1, app: Some("TextEdit".into()) }, &Permit::run("ok"), None).unwrap();
        assert_eq!(key_targets(&u), [Some(18)], "{role}");
    }
    // Three levels down is not the field's own box, and a plain text field has none at all:
    // the focus is somewhere else, so Flow asks for it and sends nothing until it is seen on the field.
    for (role, chain) in [("AXComboBox", vec![14, 18, 19]), ("AXTextField", vec![19])] {
        let (u, ..) = uia_saved(Mode::Ghost);
        u.platform().w().front = 20;
        let search = with_search(&u);
        {
            let mut w = u.platform().w();
            w.nodes.get_mut(&13).unwrap().0.role = role.into();
            let mut parent = 13;
            for id in &chain {
                w.nodes.insert(*id, (info("AXGroup", ""), vec![]));
                w.nodes.get_mut(&parent).unwrap().1.push(*id);
                parent = *id;
            }
            w.nodes.get_mut(&19).unwrap().0 = Info { value: Some("the user's own words".into()), ..info("AXTextArea", "") };
            w.focused.insert(10, 19);
            w.focus_ignored = true;
            w.keys_follow_focus = true;
        }
        let err = u.act(&Act::Type { text: "query".into(), element: Some(search) }, &Permit::run("ok"), None).unwrap_err();
        assert_eq!(err.to_string(), NO_FOCUS, "{role}");
        assert!(u.platform().w().text_targets.is_empty(), "{role}: nothing was typed into the box deeper down");
        assert!(lock(&u.own).is_empty(), "{role}");
    }
}

#[test]
fn ghost_run_only_a_text_field_becomes_the_runs_own() {
    // A Focus step, or typing by id, on anything that does not take text is
    // refused at once in Ghost mode, in front or behind, with the way out.
    let (u, logged, waits) = uia_logged();
    let o = u.outline(Some("TextEdit"), 100).unwrap();
    for (label, what) in [("Save", "\"Save\""), ("Bold", "\"Bold\""), ("Size", "\"Size\""), ("Welcome", "\"Welcome\"")] {
        for front in [10, 20] {
            u.platform().w().front = front;
            for act in [Act::Focus { element: id_of(&o, label) }, Act::Press { element: id_of(&o, label), action: "focus".into() }, Act::Type { text: "x".into(), element: Some(id_of(&o, label)) }] {
                // Before anyone is asked, and again if the step is run anyway.
                assert_eq!(u.describe(&act).unwrap_err().to_string(), NOT_A_FIELD.replace("{what}", what), "{label}");
                let err = u.act(&act, &Permit::run("ok"), None).unwrap_err();
                assert_eq!((err.to_string(), err.code()), (NOT_A_FIELD.replace("{what}", what), "not_found"), "{label}");
                assert_eq!(last_logged(&logged), format!("Did not work: {} (Ghost mode)", NOT_A_FIELD_LOGGED.replace("{what}", what)), "{label}");
            }
        }
    }
    assert!(done(&u).is_empty() && lock(&u.own).is_empty() && lock(&waits).is_empty());
    // Watch mode is as it was: the user watches, and a Focus step may go to any element.
    let (u, ..) = uia_watch();
    let o = u.outline(None, 100).unwrap();
    u.act(&Act::Focus { element: id_of(&o, "Save") }, &Permit::run("ok"), None).unwrap();
    assert_eq!(done(&u), ["focus 3"]);
}

#[test]
fn ghost_run_a_field_that_holds_the_persons_text_needs_their_own_allow() {
    // Decision L37 (it replaces "do the same step again", which let the
    // model approve itself). A named field that holds text Flow did not put
    // there is the person's until the person says otherwise: typing into it,
    // setting its value, focusing it, or sending keys into it does nothing
    // until the person allowed it, in every permission mode, with or without
    // the focus on the field, in front or behind, however often it is repeated.
    let rogue = Permit { verdict: Verdict::Run("Rogue mode runs every step without pausing.".into()), approved: true };
    for way in ["focus", "press focus", "plain press", "type", "set value"] {
        for (front, focus) in [(20, 2), (20, 3), (10, 2), (10, 3)] {
            let (u, logged, waits) = uia_logged();
            {
                let mut w = u.platform().w();
                w.front = front;
                // 2: the field has the app's focus. 3: a button has it, and the field still holds the user's text.
                w.focused.insert(10, focus);
            }
            reading(&u);
            let area = users_area(&u);
            let act = match way {
                "focus" => Act::Focus { element: area.clone() },
                "press focus" => Act::Press { element: area.clone(), action: "focus".into() },
                "plain press" => press(&area),
                "type" => Act::Type { text: " and Flow's words".into(), element: Some(area.clone()) },
                _ => Act::SetValue { element: area.clone(), value: "Flow's words".into() },
            };
            let case = format!("{way}, app {front} in front, focus on {focus}");
            // Before anything runs: the question for the person, with what their card shows.
            let target = u.describe(&act).unwrap();
            let question = target.person.clone().unwrap_or_else(|| panic!("{case}: the person must be asked"));
            assert_eq!((question.app.as_str(), question.window.as_str(), question.field.as_str(), question.holds.as_deref()), ("TextEdit", "Untitled", "the text area", Some("Hello")), "{case}");
            // The step run anyway, repeated, in Rogue too: nothing, and nothing of the field's text in what the model reads.
            for permit in [&Permit::run("ok"), &Permit::run("ok"), &rogue] {
                let err = u.act(&act, permit, None).unwrap_err();
                assert_eq!((err.to_string(), err.code()), (UNASKED.to_string(), "not_found"), "{case}");
                assert!(!err.to_string().contains("Hello") && !err.logged().contains("Hello"), "{case}");
                assert_eq!(last_logged(&logged), format!("Did not work: {UNASKED_LOGGED} (Ghost mode)"), "{case}");
            }
            assert!(done(&u).is_empty() && lock(&u.own).is_empty() && lock(&waits).is_empty(), "{case}: nothing was done, nothing is the run's own, nothing waited");
            assert_eq!(area_value(&u), "Hello", "{case}");
            assert_eq!(question.not_allowed(), NOT_ALLOWED);
            assert!(!FieldQuestion::REASON.contains("Hello") && !FieldQuestion::ALLOWED.contains("Hello"));
            // Another run's Allow is not this run's.
            person_allows(&u, "mcp:2:codex", &area);
            assert_eq!(u.act(&act, &Permit::run("ok"), None).unwrap_err().to_string(), UNASKED, "{case}");
            // The person allowed it: Flow goes on, the question is not asked again, and the field is the run's own for the task.
            u.in_run(RunCtx::default(), || u.person_allowed(&act)).unwrap();
            assert!(u.describe(&act).unwrap().person.is_none(), "{case}");
            u.act(&act, &Permit::run("ok"), None).unwrap_or_else(|e| panic!("{case}: {e}"));
            if way != "set value" {
                assert!(lock(&u.own).iter().any(|o| o.handle == 2), "{case}");
                let in_app = Act::Key { keys: "return".into(), repeat: 1, app: Some("TextEdit".into()) };
                assert!(u.describe(&in_app).unwrap().person.is_none(), "{case}");
                u.act(&in_app, &Permit::run("ok"), None).unwrap();
                assert_eq!(key_targets(&u), [Some(2)], "{case}");
            }
        }
    }
}

#[test]
fn ghost_run_an_empty_field_and_a_field_with_only_flows_text_need_no_question() {
    // An empty field holds nothing of the person's: typing goes ahead.
    let (u, ..) = uia_saved(Mode::Ghost);
    u.platform().w().front = 20;
    let search = with_search(&u);
    let typing = |text: &str| Act::Type { text: text.into(), element: Some(search.clone()) };
    assert!(u.describe(&typing("query")).unwrap().person.is_none());
    u.act(&typing("query"), &Permit::run("ok"), None).unwrap();
    // It now holds only what this run typed: more typing, keys, a new value, and an editing command need no question.
    let in_app = |keys: &str| Act::Key { keys: keys.into(), repeat: 1, app: Some("TextEdit".into()) };
    with_menus(&u);
    for act in [typing(" more"), in_app("return"), menu(&["Edit", "Select All"]), Act::SetValue { element: search.clone(), value: "new".into() }, typing(" words")] {
        assert!(u.describe(&act).unwrap().person.is_none(), "{act:?}");
        u.act(&act, &Permit::run("ok"), None).unwrap_or_else(|e| panic!("{act:?}: {e}"));
    }
    // A field that changes what is typed (capitals, a mask) still holds only Flow's text.
    u.platform().w().nodes.get_mut(&13).unwrap().0.value = Some("NEW-WORDS".into());
    assert!(u.describe(&in_app("return")).unwrap().person.is_none());
    // Then the person writes in that field themselves. It holds their text now: the run's next key asks them.
    u.platform().w().nodes.get_mut(&13).unwrap().0.value = Some("new words, and what the person added".into());
    for act in
        [in_app("return"), typing("x"), menu(&["Edit", "Select All"]), Act::SetValue { element: search.clone(), value: "y".into() }, Act::Press { element: search.clone(), action: "focus".into() }]
    {
        let question = u.describe(&act).unwrap().person.unwrap_or_else(|| panic!("{act:?}: the person must be asked"));
        assert_eq!(question.holds.as_deref(), Some("new words, and what the person added"));
        let err = u.act(&act, &Permit::run("ok"), None).unwrap_err();
        assert_eq!(err.to_string(), UNASKED.replace("The text area", "\"Search\""), "{act:?}");
        assert!(!err.to_string().contains("person added"));
    }
    let keys_before = key_targets(&u).len();
    assert_eq!(u.platform().w().nodes[&13].0.value.as_deref(), Some("new words, and what the person added"), "their words are as they wrote them");
    // The person allows it: the keys go there again.
    u.in_run(RunCtx::default(), || u.person_allowed(&in_app("return"))).unwrap();
    u.act(&in_app("return"), &Permit::run("ok"), None).unwrap();
    assert_eq!(key_targets(&u).len(), keys_before + 1);
    // A field that cannot be read is asked about.
    let (u, ..) = uia_saved(Mode::Ghost);
    u.platform().w().nodes.get_mut(&2).unwrap().0.value = None;
    let area = users_area(&u);
    let question = u.describe(&Act::Focus { element: area }).unwrap().person.expect("asked");
    assert_eq!(question.holds, None);
    assert_eq!(question.detail(), "This field, in the window \"Untitled\", already holds something that Flow did not write and cannot read. Flow would put the keyboard there and press keys in it.");
    // Watch mode: the person watches; no question.
    let (u, ..) = uia_watch();
    let area = u.outline(None, 100).unwrap().elements.iter().find(|e| e.role == "text area").unwrap().id.clone();
    assert!(u.describe(&Act::Type { text: "hi".into(), element: Some(area) }).unwrap().person.is_none());
}

#[test]
fn ghost_run_the_question_about_a_field_shows_the_person_what_it_holds() {
    // The card: the app, the window's title, the field's label, that it already holds text, and the text.
    let question = |would| FieldQuestion { app: "Slack".into(), window: "general".into(), field: "\"Message\"".into(), holds: Some("Half a message".into()), would };
    assert_eq!(question(Would::Type).title(), "Let Flow type into \"Message\" in Slack?");
    assert_eq!(
        question(Would::Type).detail(),
        "This field, in the window \"general\", already holds text that Flow did not write: \"Half a message\". Flow's text would be added to it. If you allow, Flow's model will read this text."
    );
    // For another agent the card names who will read it.
    assert!(question(Would::Type).detail_for("Claude Code").ends_with("Flow's text would be added to it. If you allow, Claude Code will read this text."));
    assert_eq!(question(Would::Replace).title(), "Let Flow replace the text of \"Message\" in Slack?");
    assert_eq!(
        question(Would::Replace).detail(),
        "This field, in the window \"general\", already holds text that Flow did not write: \"Half a message\". Flow's text would replace it. If you allow, Flow's model will read this text."
    );
    assert_eq!(question(Would::Keys).title(), "Let Flow press keys in \"Message\" in Slack?");
    assert_eq!(
        question(Would::Keys).detail(),
        "This field, in the window \"general\", already holds text that Flow did not write: \"Half a message\". Flow's keys would act on it. If you allow, Flow's model will read this text."
    );
    assert_eq!(question(Would::Focus).title(), "Let Flow put the keyboard in \"Message\" in Slack?");
    assert_eq!(question(Would::Edit).title(), "Let Flow run an editing command in \"Message\" in Slack?");
    assert_eq!(
        question(Would::Edit).detail(),
        "This field, in the window \"general\", already holds text that Flow did not write: \"Half a message\". The command would change it. If you allow, Flow's model will read this text."
    );
    // What a model, a log, or another agent is told: that the person was asked and what they answered. Never the text.
    assert_eq!(FieldQuestion::REASON, "This field already holds text that Flow did not write, so only you can allow this.");
    assert_eq!(FieldQuestion::ALLOWED, "The person was asked, because the field already held text Flow did not write, and allowed it.");
    let q = question(Would::Type);
    assert_eq!(
        q.not_allowed(),
        "\"Message\" in Slack already holds text that Flow did not write. The person was asked and did not allow Flow to use it, so Flow did nothing. Do not try it again; use another field or stop."
    );
    assert_eq!(q.not_allowed_logged(), "Did nothing with \"Message\" in Slack: it already holds text Flow did not write, and you did not allow it.");
    for said in [q.not_allowed(), q.not_allowed_logged(), FieldQuestion::REASON.to_string(), FieldQuestion::ALLOWED.to_string(), q.title()] {
        assert!(!said.contains("Half a message"), "{said}");
    }
    // A long draft is cut on the card to about 80 characters.
    let long = FieldQuestion { holds: Some("word ".repeat(100)), ..question(Would::Type) };
    let shown = long.detail();
    let quoted = shown.split('"').nth(3).unwrap();
    assert!(quoted.starts_with("word word") && quoted.chars().count() == 80 && quoted.ends_with('\u{2026}'), "{quoted}");
    // A key or a password someone pasted into an ordinary box is never shown: a fixed mark stands for the text.
    for secret in [
        "here is the key sk-live-51HqJ8KfA2bC3dE4fG5hI6jK7lM8n for the server",
        "ghp_abcdefghijklmnopqrstuvwxyz0123456789",
        "-----BEGIN OPENSSH PRIVATE KEY----- b3BlbnNzaC1rZXktdjEAAAAA -----END OPENSSH PRIVATE KEY-----",
    ] {
        let hidden = FieldQuestion { holds: Some(secret.into()), ..question(Would::Type) }.detail();
        assert_eq!(
            hidden,
            "This field, in the window \"general\", already holds text that Flow did not write: [not shown: it looks like a key or a password]. Flow's text would be added to it. If you allow, Flow's model will read this text."
        );
    }
    // A field Flow cannot read: nothing to show, and nothing a model could read.
    let unread = FieldQuestion { holds: None, ..question(Would::Type) }.detail();
    assert_eq!(unread, "This field, in the window \"general\", already holds something that Flow did not write and cannot read. Flow's text would be added to it.");

    // A password field, or a field labeled like one, never gets a card at all, so no card can show a secret:
    // the step is refused whatever the mode (and `secure` makes the permission mode block it first).
    let (u, ..) = uia_saved(Mode::Ghost);
    reading(&u);
    {
        let mut w = u.platform().w();
        let mut secret = info("AXTextField", "API key");
        secret.value = Some("sk-live-12345".into());
        secret.value_settable = true;
        let mut password = info("AXSecureTextField", "Login");
        password.value = Some("hunter2".into());
        password.value_settable = true;
        w.nodes.insert(41, (secret, vec![]));
        w.nodes.insert(42, (password, vec![]));
        w.nodes.get_mut(&1).unwrap().1.extend([41, 42]);
    }
    let o = u.outline(Some("TextEdit"), 100).unwrap();
    for (title, node) in [("API key", 41), ("Login", 42)] {
        let id = id_of(&o, title);
        for act in [Act::SetValue { element: id.clone(), value: "x".into() }, Act::Type { text: "x".into(), element: Some(id.clone()) }, Act::Focus { element: id.clone() }] {
            let target = u.describe(&act).unwrap();
            assert!(target.person.is_none() && target.secure, "{title}: no question, and marked as a secret");
            let refused = u.act(&act, &Permit::run("ok"), None).unwrap_err().to_string();
            assert!(!refused.contains("hunter2") && !refused.contains("sk-live"), "{refused}");
        }
        let now = u.platform().w().nodes[&node].0.value.clone().unwrap();
        assert!(now == "sk-live-12345" || now == "hunter2", "{title} was not changed");
    }
}

/* --------------------------------------- menu commands by name (decision L30) */

/// TextEdit's menu bar gets File > Export..., Edit > Select All, an Edit
/// menu in German, and a command of the app's own that pastes (Cmd+V).
fn with_menus(u: &Uia<Fake>) {
    let mut w = u.platform().w();
    w.menus.push((vec!["File", "Export\u{2026}"], 92, true));
    w.menus.push((vec!["Edit", "Select All"], 93, true));
    w.menus.push((vec!["Bearbeiten", "Alles ausw\u{e4}hlen"], 94, true));
    w.menus.push((vec!["Tools", "Insert Clip"], 95, true));
    w.menus.push((vec!["View", "Show Sidebar"], 96, true));
    w.menus.push((vec!["Message", "Send"], 97, true));
    w.menus.push((vec!["File", "Move to Trash"], 98, true));
    w.menus.push((vec!["File", "New Window"], 99, true));
    w.menus.push((vec!["TextEdit", "About TextEdit"], 100, true));
    w.menus.push((vec!["TextEdit", "Settings\u{2026}"], 101, true));
    w.menus.push((vec!["File", "New"], 102, true));
    w.menus.push((vec!["File", "Open\u{2026}"], 103, true));
    w.menus.push((vec!["Help", "TextEdit Help"], 104, true));
    w.menus.push((vec!["File", "Close"], 105, true));
    w.menus.push((vec!["Window", "Minimize"], 106, true));
    w.menus.push((vec!["TextEdit", "Quit TextEdit"], 107, true));
    w.menu_shortcuts.insert(95, "cmd+v");
    w.menu_shortcuts.insert(92, "cmd+shift+e");
}

fn menu(path: &[&str]) -> Act {
    Act::Menu { path: path.iter().map(|s| s.to_string()).collect(), app: Some("TextEdit".into()) }
}

const MENU_NOT_OWN_WINDOW: &str = "Flow chose nothing from the menu in TextEdit: Message > Send acts on the window in front there (\"Untitled\"), and this run did not open that window or type into it. In Ghost mode such a command runs only in a window of the run's own. Press the window's own button by its id instead, or use Watch mode for this step.";
const MENU_NOT_OWN_WINDOW_LOGGED: &str = "Chose nothing from the menu in TextEdit: the window in front there is not one Flow opened or typed into.";

#[test]
fn ghost_run_a_menu_command_acts_only_on_a_window_of_the_runs_own() {
    // Decision L36 (it replaces the part of L30 that let every command
    // outside Edit and Format run by its name). Message > Send, File > Move
    // to Trash, File > Close and View > Show Sidebar act on the app's main
    // window or on what is selected in it. The user left a draft open there:
    // Send would send it. In Ghost mode such a command runs only when that
    // window holds the run's own field or is a window the run opened.
    //
    // (This test replaces ghost_run_a_menu_command_that_does_not_edit_runs_by_its_name,
    // which expected File > Export and View > Show Sidebar to run in the user's
    // window with no element of the run's own. That was the seventh review's finding.)
    let (u, logged, waits) = uia_logged();
    with_menus(&u);
    // The user's draft window is in front of its app, in every permission mode, Rogue included,
    // with the user in the app or gone to another one.
    let rogue = Permit { verdict: Verdict::Run("Rogue mode runs every step without pausing.".into()), approved: true };
    let allowed = Permit { verdict: Verdict::Pause("Sending waits for you.".into()), approved: true };
    for front in [20, 10] {
        u.platform().w().front = front;
        for permit in [&rogue, &allowed, &Permit::run("ok")] {
            let err = u.act(&menu(&["Message", "Send"]), permit, None).unwrap_err();
            assert_eq!((err.to_string(), err.code()), (MENU_NOT_OWN_WINDOW.to_string(), "not_found"), "front {front}");
            assert_eq!(last_logged(&logged), format!("Did not work: {MENU_NOT_OWN_WINDOW_LOGGED} (Ghost mode)"));
        }
        // Before anyone is asked, too.
        assert_eq!(u.describe(&menu(&["Message", "Send"])).unwrap_err().to_string(), MENU_NOT_OWN_WINDOW);
        for path in [vec!["File", "Move to Trash"], vec!["File", "Close"], vec!["File", "Export..."], vec!["View", "Show Sidebar"], vec!["Window", "Minimize"], vec!["TextEdit", "Quit TextEdit"]] {
            let err = u.act(&menu(&path), &rogue, None).unwrap_err();
            assert_eq!(err.to_string(), MENU_NOT_OWN_WINDOW.replace("Message > Send", &path.join(" > ")), "{path:?}");
        }
    }
    assert!(done(&u).is_empty() && lock(&waits).is_empty(), "nothing was chosen, nothing waited");
    // Finder: the user's selection is in its front window. Move to Trash would trash it.
    let in_finder = Act::Menu { path: vec!["File".into(), "Move to Trash".into()], app: Some("Finder".into()) };
    let err = u.act(&in_finder, &rogue, None).unwrap_err();
    assert_eq!(err.to_string(), MENU_NOT_OWN_WINDOW.replace("TextEdit", "Finder").replace("Message > Send", "File > Move to Trash").replace("\"Untitled\"", "\"Recents\""));
    assert!(done(&u).is_empty());

    // The same command runs when the window holds the run's own field,
    let (u, ..) = uia_saved(Mode::Ghost);
    with_menus(&u);
    u.platform().w().front = 20;
    let search = with_search(&u);
    u.act(&Act::Type { text: "query".into(), element: Some(search) }, &Permit::run("ok"), None).unwrap();
    let target = u.describe(&menu(&["Message", "Send"])).unwrap();
    assert_eq!(target.window, "Untitled", "the question names the window the command will act on");
    let sent = u.act(&menu(&["Message", "Send"]), &Permit::run("ok"), None).unwrap();
    assert_eq!(sent.message, "Chose Message > Send in TextEdit.");
    assert_eq!(done(&u).last().map(String::as_str), Some("AXPress 97"));
    // until the user brings another window of that app to its front.
    {
        let mut w = u.platform().w();
        w.nodes.insert(30, (info("AXWindow", "Reply to Ada"), vec![31]));
        w.nodes.insert(31, (info("AXTextArea", ""), vec![]));
        w.windows.insert(10, 30);
    }
    let err = u.act(&menu(&["Message", "Send"]), &Permit::run("ok"), None).unwrap_err();
    assert_eq!(err.to_string(), MENU_NOT_OWN_WINDOW.replace("\"Untitled\"", "\"Reply to Ada\""));
    assert_eq!(done(&u).iter().filter(|d| d.starts_with("AXPress")).count(), 1);

    // And it runs in a window the run opened itself: File > New Window is app-wide, and the window it opens is the run's.
    let (u, ..) = uia_saved(Mode::Ghost);
    with_menus(&u);
    u.platform().w().front = 20;
    u.platform().w().menu_opens = Some((99, 40));
    assert_eq!(u.describe(&menu(&["File", "New Window"])).unwrap().window, "", "an app-wide command acts on no window of the user's");
    u.act(&menu(&["File", "New Window"]), &Permit::run("ok"), None).unwrap();
    assert_eq!(u.describe(&menu(&["Message", "Send"])).unwrap().window, "Untitled 2");
    u.act(&menu(&["Message", "Send"]), &Permit::run("ok"), None).unwrap();
    assert_eq!(done(&u), ["AXPress 99", "AXPress 97"]);
    assert_eq!(area_value(&u), "Hello", "the user's draft in the window behind is as it was");
    // Another run did not open that window.
    let other = u.in_run(RunCtx::caller("mcp:2:codex"), || u.act(&menu(&["Message", "Send"]), &Permit::run("ok"), None)).unwrap_err();
    assert_eq!(other.to_string(), MENU_NOT_OWN_WINDOW.replace("\"Untitled\"", "\"Untitled 2\""));

    // App-wide commands still run by their name, with nothing of the run's own: the application menu's About and
    // Settings, and File > New. In the app the user is using they wait for them.
    // (Corrected in round 10: File > Open and the Help menu were on this list. They bring a panel or the Help
    // app forward, so Ghost mode refuses them now: ghost_run_a_menu_command_that_brings_something_forward_is_refused.)
    let (u, _, waits) = uia_saved(Mode::Ghost);
    with_menus(&u);
    u.platform().w().front = 20;
    for (path, item) in [(vec!["TextEdit", "About TextEdit"], 100), (vec!["TextEdit", "Settings..."], 101), (vec!["File", "New"], 102)] {
        assert!(u.describe(&menu(&path)).is_ok(), "{path:?}");
        u.act(&menu(&path), &Permit::run("ok"), None).unwrap_or_else(|e| panic!("{path:?}: {e}"));
        assert_eq!(done(&u).last().cloned(), Some(format!("AXPress {item}")), "{path:?}");
    }
    assert!(lock(&waits).is_empty() && lock(&u.own).is_empty());
    let activations = u.platform().w().activations;
    assert_eq!((activations, focus_of(&u, 10)), (0, 2), "nothing came forward and no focus was asked for");
    // The permission mode still decides: a pause that was not allowed runs nothing.
    let pause = Permit { verdict: Verdict::Pause("Opening waits for you.".into()), approved: false };
    assert_eq!(u.act(&menu(&["TextEdit", "Settings..."]), &pause, None).unwrap_err(), UiaError::NeedsApproval("Opening waits for you.".into()));
    u.platform().w().front = 10;
    fast(&u, 80);
    typing_now(&u);
    let before = done(&u).len();
    assert_eq!(u.act(&menu(&["TextEdit", "About TextEdit"]), &Permit::run("ok"), None).unwrap_err(), UiaError::UserBusy("TextEdit".into()));
    assert_eq!(done(&u).len(), before);

    // A command that edits what has the focus still goes only to the run's own field (decision L25).
    let (u, ..) = uia_saved(Mode::Ghost);
    with_menus(&u);
    u.platform().w().front = 20;
    for path in [vec!["Edit", "Select All"], vec!["Bearbeiten", "Alles ausw\u{e4}hlen"], vec!["Tools", "Insert Clip"], vec!["Format", "Font", "Show Fonts"]] {
        assert_eq!(u.describe(&menu(&path)).unwrap_err().to_string(), MENU_NO_FIELD, "{path:?}");
        assert_eq!(u.act(&menu(&path), &Permit::run("ok"), None).unwrap_err().to_string(), MENU_NO_FIELD, "{path:?}");
    }
    assert!(done(&u).is_empty(), "nothing was chosen");
    let search = with_search(&u);
    u.act(&Act::Type { text: "query".into(), element: Some(search) }, &Permit::run("ok"), None).unwrap();
    u.act(&menu(&["Edit", "Select All"]), &Permit::run("ok"), None).unwrap();
    assert_eq!(steps(&u), ["focus 13", "AXPress 93"]);
    // Watch mode is as it was: the user watches, and every command runs by its name.
    let (u, ..) = uia_watch();
    with_menus(&u);
    u.act(&menu(&["Message", "Send"]), &Permit::run("ok"), None).unwrap();
    assert_eq!(done(&u), ["AXPress 97"]);
}

const MENU_COMES_FORWARD: &str = "Flow chose nothing from the menu in TextEdit: Help > TextEdit Help opens a window or a panel that comes forward and takes the keyboard. In Ghost mode nothing comes forward. Use Watch mode for this step.";
const MENU_COMES_FORWARD_LOGGED: &str = "Chose nothing from the menu in TextEdit: Help > TextEdit Help would bring a window or a panel forward.";

#[test]
fn ghost_run_a_menu_command_that_brings_something_forward_is_refused() {
    // Round 10: a Help menu item opens the Help app, and File > Open shows the panel to pick a file, also in
    // an app that is not in front. Both come forward and take the keyboard. Ghost mode refuses them in every
    // permission mode, whatever window is in front, with the way out.
    let (u, logged, waits) = uia_logged();
    with_menus(&u);
    let rogue = Permit { verdict: Verdict::Run("Rogue mode runs every step without pausing.".into()), approved: true };
    for front in [20, 10] {
        u.platform().w().front = front;
        for (path, said) in [(vec!["Help", "TextEdit Help"], "Help > TextEdit Help"), (vec!["File", "Open..."], "File > Open...")] {
            let words = MENU_COMES_FORWARD.replace("Help > TextEdit Help", said);
            assert_eq!(u.describe(&menu(&path)).unwrap_err().to_string(), words, "refused before anyone is asked");
            let err = u.act(&menu(&path), &rogue, None).unwrap_err();
            assert_eq!((err.to_string(), err.code()), (words, "not_found"));
            assert_eq!(last_logged(&logged), format!("Did not work: {} (Ghost mode)", MENU_COMES_FORWARD_LOGGED.replace("Help > TextEdit Help", said)));
        }
    }
    assert!(done(&u).is_empty() && lock(&waits).is_empty(), "nothing was chosen, nothing waited");
    // Also in a window of the run's own.
    u.platform().w().front = 20;
    u.platform().w().menu_opens = Some((99, 40));
    u.act(&menu(&["File", "New Window"]), &Permit::run("ok"), None).unwrap();
    assert_eq!(u.act(&menu(&["Help", "TextEdit Help"]), &rogue, None).unwrap_err().to_string(), MENU_COMES_FORWARD);
    assert_eq!(done(&u), ["AXPress 99"]);
    // Watch mode is as it was: the person watches, and the app is in front anyway.
    let (u, ..) = uia_watch();
    with_menus(&u);
    u.act(&menu(&["Help", "TextEdit Help"]), &Permit::run("ok"), None).unwrap();
    u.act(&menu(&["File", "Open..."]), &Permit::run("ok"), None).unwrap();
    assert_eq!(done(&u), ["AXPress 104", "AXPress 103"]);
}

/// The person, a moment after Flow started to wait for them: they do `change` and then rest.
fn person_then_rests(u: &Arc<Uia<Fake>>, change: impl FnOnce(&mut World) + Send + 'static) -> std::thread::JoinHandle<()> {
    let user = u.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(60));
        let mut w = user.platform().w();
        change(&mut w);
        w.idle = Some(Duration::from_secs(60));
        w.typing_idle = Some(Duration::from_secs(60));
    })
}

#[test]
fn ghost_run_the_window_is_read_again_after_flow_waited_for_the_person() {
    // The eighth review. The window check ran before the wait: Flow's own window is in front of the app
    // when the check passes; the person is typing in that app, so Flow waits; during the wait they click
    // their own draft window and pause; Message > Send then sent their draft. The window in front is
    // read again after the wait, right before the command is chosen.
    let scene = || {
        let (u, logged, waits) = uia_logged();
        with_menus(&u);
        u.platform().w().front = 20;
        u.platform().w().menu_opens = Some((99, 40));
        u.act(&menu(&["File", "New Window"]), &Permit::run("ok"), None).unwrap();
        assert_eq!(u.describe(&menu(&["Message", "Send"])).unwrap().window, "Untitled 2", "Flow's own window is in front of TextEdit");
        // The person comes back to TextEdit and types there.
        u.platform().w().front = 10;
        typing_now(&u);
        fast(&u, 3_000);
        (u, logged, waits)
    };
    // They click their own draft window while Flow waits, then pause.
    let (u, logged, waits) = scene();
    let person = person_then_rests(&u, |w| {
        w.windows.insert(10, 1);
        w.focused.insert(10, 2);
    });
    let err = u.act(&menu(&["Message", "Send"]), &Permit::run("ok"), None).unwrap_err();
    person.join().unwrap();
    assert_eq!(err.to_string(), MENU_NOT_OWN_WINDOW);
    assert_eq!(last_logged(&logged), format!("Did not work: {MENU_NOT_OWN_WINDOW_LOGGED} (Ghost mode)"));
    assert_eq!(done(&u), ["AXPress 99"], "Send was never chosen");
    assert_eq!(*lock(&waits), vec![Some("TextEdit".to_string()), None], "Flow did wait, and the window changed in that time");
    // They only pause: Flow's window is still in front, and the command runs there.
    let (u, _, waits) = scene();
    let person = person_then_rests(&u, |_| {});
    let sent = u.act(&menu(&["Message", "Send"]), &Permit::run("ok"), None).unwrap();
    person.join().unwrap();
    assert_eq!(sent.message, "Chose Message > Send in TextEdit.");
    assert_eq!(done(&u), ["AXPress 99", "AXPress 97"]);
    assert_eq!(lock(&waits).len(), 2);
}

#[test]
fn ghost_run_the_field_is_read_again_after_flow_waited_for_the_person() {
    // The same for the field question (L37): the field held only what Flow wrote when the step was
    // checked; the person wrote in it while Flow waited for them. What it holds is read again after the
    // wait, and nothing is sent into it without their Allow.
    for way in ["key", "type", "focus", "set value"] {
        let (u, ..) = uia_saved(Mode::Ghost);
        u.platform().w().front = 20;
        let search = with_search(&u);
        u.act(&Act::Type { text: "query".into(), element: Some(search.clone()) }, &Permit::run("ok"), None).unwrap();
        let before = done(&u).len();
        // The person comes back, puts their caret in that very field and types.
        {
            let mut w = u.platform().w();
            w.front = 10;
            w.focused.insert(10, 13);
        }
        typing_now(&u);
        fast(&u, 3_000);
        let act = match way {
            "key" => Act::Key { keys: "return".into(), repeat: 1, app: Some("TextEdit".into()) },
            "type" => Act::Type { text: " more".into(), element: Some(search.clone()) },
            "focus" => Act::Focus { element: search.clone() },
            _ => Act::SetValue { element: search.clone(), value: "other".into() },
        };
        assert!(u.describe(&act).unwrap().person.is_none(), "{way}: nothing of the person's is in the field yet");
        let person = person_then_rests(&u, |w| w.nodes.get_mut(&13).unwrap().0.value = Some("query and my own words".into()));
        let err = u.act(&act, &Permit::run("ok"), None).unwrap_err();
        person.join().unwrap();
        assert_eq!(err.to_string(), "\"Search\" in TextEdit already holds text that Flow did not write. The person has to allow this first, and they were not asked, so Flow did nothing.", "{way}");
        assert_eq!(done(&u).len(), before, "{way}: nothing was sent");
        assert_eq!(u.platform().w().nodes[&13].0.value.as_deref(), Some("query and my own words"), "{way}");
        // The next try asks the person.
        assert!(u.describe(&act).unwrap().person.is_some(), "{way}");
    }
}

#[test]
fn ghost_run_a_window_that_existed_before_the_command_is_never_claimed() {
    // The eighth review: "any other window in front within a second" was taken as the window Flow
    // opened. In the app the person is using they can switch windows inside that second. A window is the
    // run's own only when it was not in the app's window list before the command and is in it after.
    let other_window = |u: &Uia<Fake>| {
        let mut w = u.platform().w();
        let mut draft = info("AXTextArea", "");
        draft.value = Some("Dear Ada, my half written reply".into());
        w.nodes.insert(30, (info("AXWindow", "Reply to Ada"), vec![31]));
        w.nodes.insert(31, (draft, vec![]));
    };
    let (u, ..) = uia_saved(Mode::Ghost);
    with_menus(&u);
    other_window(&u);
    u.platform().w().front = 20;
    // File > New Window opens nothing this time, and the person's other window comes to the front.
    u.platform().w().menu_fronts = Some((99, 30));
    u.act(&menu(&["File", "New Window"]), &Permit::run("ok"), None).unwrap();
    assert!(lock(&u.opened).is_empty(), "a window that was already open is not the run's");
    let err = u.act(&menu(&["Message", "Send"]), &Permit::run("ok"), None).unwrap_err();
    assert_eq!(err.to_string(), MENU_NOT_OWN_WINDOW.replace("\"Untitled\"", "\"Reply to Ada\""));
    assert_eq!(done(&u), ["AXPress 99"]);
    // The command does open a window, and the person brings their own to the front in the same moment:
    // the new one is the run's, theirs is not.
    let (u, ..) = uia_saved(Mode::Ghost);
    with_menus(&u);
    other_window(&u);
    {
        let mut w = u.platform().w();
        w.front = 20;
        w.menu_opens = Some((99, 40));
        w.menu_fronts = Some((99, 30));
    }
    u.act(&menu(&["File", "New Window"]), &Permit::run("ok"), None).unwrap();
    assert_eq!(lock(&u.opened).iter().map(|w| w.handle).collect::<Vec<_>>(), [40]);
    assert_eq!(u.act(&menu(&["Message", "Send"]), &Permit::run("ok"), None).unwrap_err().to_string(), MENU_NOT_OWN_WINDOW.replace("\"Untitled\"", "\"Reply to Ada\""));
    u.platform().w().windows.insert(10, 40);
    u.act(&menu(&["Message", "Send"]), &Permit::run("ok"), None).unwrap();
    assert_eq!(done(&u), ["AXPress 99", "AXPress 97"]);
    // A system that cannot list an app's windows claims nothing.
    let source = include_str!("mod.rs");
    assert!(source.contains("fn windows(&self, _app: &AppRef) -> Option<Vec<Self::Handle>> {\n        None\n    }"));
}

#[test]
fn ghost_run_a_sheet_on_the_persons_window_is_not_the_runs_window() {
    // A Save sheet is open on the person's window in an app where Flow has a window of its own. The app's
    // front window is then the person's (or the sheet itself): a menu command is refused.
    let (u, ..) = uia_saved(Mode::Ghost);
    with_menus(&u);
    u.platform().w().front = 20;
    u.platform().w().menu_opens = Some((99, 40));
    u.act(&menu(&["File", "New Window"]), &Permit::run("ok"), None).unwrap();
    {
        let mut w = u.platform().w();
        w.nodes.insert(45, (info("AXSheet", "Save"), vec![]));
        w.nodes.get_mut(&1).unwrap().1.push(45);
        // The person's window, with its sheet, is the app's front window.
        w.windows.insert(10, 1);
    }
    for path in [vec!["File", "Export..."], vec!["Message", "Send"], vec!["File", "Close"]] {
        let err = u.act(&menu(&path), &Permit::run("ok"), None).unwrap_err();
        assert_eq!(err.to_string(), MENU_NOT_OWN_WINDOW.replace("Message > Send", &path.join(" > ")), "{path:?}");
    }
    // The app reports the sheet itself as its front window: not a window the run opened either.
    u.platform().w().windows.insert(10, 45);
    let err = u.act(&menu(&["File", "Close"]), &Permit::run("ok"), None).unwrap_err();
    assert_eq!(err.to_string(), MENU_NOT_OWN_WINDOW.replace("Message > Send", "File > Close").replace("\"Untitled\"", "\"Save\""));
    // A sheet on Flow's own window is refused too: Flow presses the sheet's buttons by their ids.
    {
        let mut w = u.platform().w();
        w.nodes.insert(46, (info("AXSheet", "Save"), vec![]));
        w.nodes.get_mut(&40).unwrap().1.push(46);
        w.windows.insert(10, 46);
    }
    assert!(u.act(&menu(&["File", "Close"]), &Permit::run("ok"), None).is_err());
    assert_eq!(done(&u), ["AXPress 99"], "no command was chosen while a sheet was in front");
}

#[test]
fn ghost_run_a_restored_draft_in_a_window_the_run_opened_asks_like_any_other() {
    // The ninth review. Round 10 let a field in a window the run opened go without a question ("it cannot
    // hold the person's draft"). It can: Mail reopens a draft window, Notes shows the note as it was, a web
    // app restores an unsent message. Where a field is does not decide. A field needs no question only when
    // it was empty the first time this task saw it and is empty now, or when it holds exactly what this task
    // left there.
    // (This test replaces ghost_run_a_field_in_a_window_the_run_opened_needs_no_question, which pinned the
    // exemption the review found.)
    let (u, ..) = uia_saved(Mode::Ghost);
    with_menus(&u);
    u.platform().w().front = 20;
    u.platform().w().menu_opens = Some((99, 40));
    u.act(&menu(&["File", "New Window"]), &Permit::run("ok"), None).unwrap();
    // The app restores the person's unsent draft into the new window.
    u.platform().w().nodes.get_mut(&41).unwrap().0.value = Some("Dear Ada, my half written reply".into());
    let body = |u: &Uia<Fake>| u.outline(Some("TextEdit"), 100).unwrap().elements.iter().find(|e| e.role == "text area").unwrap().id.clone();
    let id = body(&u);
    let rogue = Permit { verdict: Verdict::Run("Rogue mode runs every step without pausing.".into()), approved: true };
    for act in [Act::Type { text: "Hi".into(), element: Some(id.clone()) }, Act::Focus { element: id.clone() }, Act::SetValue { element: id.clone(), value: "x".into() }] {
        let asked = u.describe(&act).unwrap().person.unwrap_or_else(|| panic!("{act:?}: a restored draft in the run's own window was not asked about"));
        assert_eq!(asked.window, "Untitled 2");
        assert_eq!(asked.holds.as_deref(), Some("Dear Ada, my half written reply"));
        let err = u.act(&act, &rogue, None).unwrap_err().to_string();
        assert_eq!(err, "The text area in TextEdit already holds text that Flow did not write. The person has to allow this first, and they were not asked, so Flow did nothing.");
    }
    assert_eq!(u.platform().w().nodes[&41].0.value.as_deref(), Some("Dear Ada, my half written reply"), "the draft is as it was restored");
    assert_eq!(done(&u), ["AXPress 99"]);
    // The menu rule is as it was: the window is still the run's own for a command that acts on a window (L36).
    assert_eq!(u.describe(&menu(&["Message", "Send"])).unwrap().window, "Untitled 2");

    // A window the run opened whose field is empty the first time the run sees it: typed into without a question,
    let (u, ..) = uia_saved(Mode::Ghost);
    with_menus(&u);
    u.platform().w().front = 20;
    u.platform().w().menu_opens = Some((99, 40));
    u.act(&menu(&["File", "New Window"]), &Permit::run("ok"), None).unwrap();
    let id = body(&u);
    let typing = Act::Type { text: "Hi".into(), element: Some(id.clone()) };
    assert!(u.describe(&typing).unwrap().person.is_none(), "empty at first sight");
    u.act(&typing, &Permit::run("ok"), None).unwrap();
    // and again while it holds exactly what the run left there.
    assert!(u.describe(&Act::Type { text: " there".into(), element: Some(id.clone()) }).unwrap().person.is_none());
    // Empty at first sight, and now it holds text the run did not write (the app restored a draft late, or
    // the person wrote there): asked about.
    u.platform().w().nodes.get_mut(&41).unwrap().0.value = Some("Hi and a draft the app restored late".into());
    assert!(u.describe(&Act::Type { text: "x".into(), element: Some(id.clone()) }).unwrap().person.is_some());

    // A field that held text the first time the run saw it is the person's for the whole task, also when it is
    // empty at the moment (a page that is being rebuilt, a draft about to come back).
    let (u, ..) = uia_saved(Mode::Ghost);
    u.platform().w().front = 20;
    reading(&u);
    let theirs = users_area(&u);
    assert!(u.describe(&Act::Type { text: "x".into(), element: Some(theirs.clone()) }).unwrap().person.is_some());
    u.platform().w().nodes.get_mut(&2).unwrap().0.value = Some(String::new());
    let asked = u.describe(&Act::Type { text: "x".into(), element: Some(theirs.clone()) }).unwrap().person.expect("it held the person's text when the run first saw it");
    assert_eq!(asked.detail(), "This field, in the window \"Untitled\", held text that Flow did not write when Flow first saw it in this task. It is empty now. Flow's text would be added to it.");
    assert!(u.act(&Act::Type { text: "x".into(), element: Some(theirs.clone()) }, &Permit::run("ok"), None).is_err());
    // The first sight can be a reading of the window: the run read it while the field held text.
    let (u, ..) = uia_saved(Mode::Ghost);
    u.platform().w().front = 20;
    let _read_while_it_held_text = users_area(&u);
    u.platform().w().nodes.get_mut(&2).unwrap().0.value = Some(String::new());
    let theirs = users_area(&u);
    assert!(u.describe(&Act::Type { text: "x".into(), element: Some(theirs) }).unwrap().person.is_some(), "seen with text in the first reading");
    // Another run never saw that field with text in it: for that run it is an empty field.
    let other = u.in_run(RunCtx::caller("mcp:2:codex"), || {
        let o = u.outline(Some("TextEdit"), 100).unwrap();
        let area = o.elements.iter().find(|e| e.role == "text area").unwrap().id.clone();
        u.describe(&Act::Type { text: "x".into(), element: Some(area) })
    });
    assert!(other.unwrap().person.is_none());
}

#[test]
fn ghost_run_app_wide_menu_commands_are_a_short_written_list() {
    // By menu position and standard name. When in doubt a command is not app-wide.
    let path = |titles: &[&str]| titles.iter().map(|t| t.to_string()).collect::<Vec<_>>();
    for titles in [
        vec!["Mail", "About Mail"],
        vec!["Mail", "Settings\u{2026}"],
        vec!["mail", "Preferences..."],
        vec!["File", "New Window"],
        vec!["File", "New Document"],
        vec!["File", "New"],
        vec!["Ablage", "New Window"],
    ] {
        assert!(menu_app_wide("Mail", &path(&titles)), "{titles:?}");
        assert!(!menu_comes_forward(&path(&titles)), "{titles:?}");
    }
    // Round 10: these were on the list. They open the Help app or a file panel, which comes forward and
    // takes the keyboard, so in Ghost mode they are refused, whatever window is in front.
    for titles in [vec!["File", "Open\u{2026}"], vec!["File", "Open..."], vec!["Ablage", "Open"], vec!["Help", "Mail Help"], vec!["Help", "Search"], vec!["Hilfe", "Mail-Hilfe"]] {
        assert!(menu_comes_forward(&path(&titles)), "{titles:?}");
        assert!(!menu_app_wide("Mail", &path(&titles)), "{titles:?}");
    }
    for titles in [vec!["File", "Open Recent", "Report.pdf"], vec!["File", "Save"], vec!["Message", "Send"], vec!["Edit", "Open"], vec!["Mail", "About Mail"]] {
        assert!(!menu_comes_forward(&path(&titles)), "{titles:?}");
    }
    for titles in [
        vec!["Message", "Send"],
        vec!["File", "Close"],
        vec!["File", "Close Window"],
        vec!["File", "Save"],
        vec!["File", "Print\u{2026}"],
        vec!["File", "Move to Trash"],
        vec!["File", "New Tab"],
        vec!["File", "New Message"],
        vec!["File", "Open Recent", "Report.pdf"],
        vec!["File", "Export\u{2026}"],
        vec!["Mail", "Quit Mail"],
        vec!["Mail", "Hide Mail"],
        vec!["Mail", "Services", "Send File"],
        vec!["Safari", "About Mail"],
        vec!["View", "Show Sidebar"],
        vec!["Window", "Minimize"],
        vec!["Window", "Zoom"],
        vec!["Window", "Bring All to Front"],
        vec!["Window", "Reply to Ada"],
        vec!["Mailbox", "Erase Deleted Items"],
        vec!["Edit", "New"],
        vec!["New"],
    ] {
        assert!(!menu_app_wide("Mail", &path(&titles)), "{titles:?}");
    }
}

#[test]
fn ghost_run_menu_commands_are_told_apart_by_name_and_shortcut() {
    let path = |titles: &[&str]| titles.iter().map(|t| t.to_string()).collect::<Vec<_>>();
    for (titles, shortcut) in [
        (vec!["Edit", "Paste"], ""),
        (vec!["edit", "Special Characters..."], ""),
        (vec!["Bearbeiten", "Einsetzen"], ""),
        (vec!["Format", "Font", "Bold"], ""),
        (vec!["File", "Delete"], ""),
        (vec!["Message", "Copy Link"], ""),
        (vec!["Tools", "Find and Replace\u{2026}"], ""),
        (vec!["Tools", "Select All"], ""),
        (vec!["Ablage", "Alles ausw\u{e4}hlen"], "cmd+a"),
        (vec!["Outils", "Coller"], "cmd+v"),
        (vec!["Tools", "Redo It"], "cmd+shift+z"),
        (vec!["Tools", "Paste Special"], "cmd+option+v"),
    ] {
        assert!(menu_edits(&path(&titles), shortcut), "{titles:?} {shortcut}");
    }
    for (titles, shortcut) in [
        (vec!["File", "Save"], "cmd+s"),
        (vec!["File", "New"], "cmd+n"),
        (vec!["File", "Export\u{2026}"], ""),
        (vec!["View", "Show Sidebar"], "cmd+ctrl+s"),
        (vec!["Window", "Minimize"], "cmd+m"),
        (vec!["Music", "Settings..."], "cmd+,"),
        (vec!["Controls", "Play"], "space"),
        (vec!["File", "Finder Info"], ""),
        (vec!["Go", "Copyright Page"], ""),
        (vec!["Tools", "Vacuum"], "ctrl+v"),
    ] {
        assert!(!menu_edits(&path(&titles), shortcut), "{titles:?} {shortcut}");
    }
}

/* ------------------------------------------------ Stop ends every kind of wait */

#[test]
fn ghost_run_stop_ends_every_kind_of_wait() {
    // The seven places where Ghost mode waits for the user, each ended by
    // the run's own Stop (the indicator's, the Agent screen's) and by Esc or
    // mcp stop. The wait ends at once, nothing was done, the indicator stops
    // waiting, and nothing acts afterwards.
    type Step = Box<dyn Fn(&Uia<Fake>) -> Result<Acted, UiaError>>;
    let run = Permit::run("ok");
    let sites: Vec<(&str, i32, Box<dyn Fn(&Uia<Fake>) -> Step>)> = vec![
        (
            "typing by id",
            10,
            Box::new(|u| {
                let search = with_search(u);
                Box::new(move |u| u.act(&Act::Type { text: "hi".into(), element: Some(search.clone()) }, &Permit::run("ok"), None))
            }),
        ),
        (
            "a key into the run's own field",
            10,
            Box::new(|u| {
                reading(u);
                let search = with_search(u);
                u.act(&Act::Type { text: "query".into(), element: Some(search) }, &Permit::run("ok"), None).unwrap();
                Box::new(|u| u.act(&key_step("return"), &Permit::run("ok"), None))
            }),
        ),
        (
            "a menu command",
            10,
            Box::new(|u| {
                with_menus(u);
                // (Corrected in round 10: this was a Help item, which Ghost mode now refuses without waiting.)
                Box::new(|u| u.act(&menu(&["TextEdit", "About TextEdit"]), &Permit::run("ok"), None))
            }),
        ),
        ("showing a tab", 20, Box::new(|_| Box::new(|u| u.show_tab("Finder", "Docs", &Permit::run("ok"), None)))),
        (
            "a Focus step",
            10,
            Box::new(|u| {
                let search = with_search(u);
                Box::new(move |u| u.act(&Act::Focus { element: search.clone() }, &Permit::run("ok"), None))
            }),
        ),
        (
            "a press that opens a menu",
            10,
            Box::new(|u| {
                let size = id_of(&u.outline(Some("TextEdit"), 100).unwrap(), "Size");
                Box::new(move |u| u.act(&press(&size), &Permit::run("ok"), None))
            }),
        ),
        (
            "setting a pop-up's value",
            10,
            Box::new(|u| {
                let size = id_of(&u.outline(Some("TextEdit"), 100).unwrap(), "Size");
                Box::new(move |u| u.act(&Act::SetValue { element: size.clone(), value: "Large".into() }, &Permit::run("ok"), None))
            }),
        ),
    ];
    let _ = run;
    for (site, front, prepare) in &sites {
        for kind in ["the run's own Stop", "Esc or mcp stop"] {
            let (u, shown, waits) = uia_saved(Mode::Ghost);
            u.platform().w().front = *front;
            let step = prepare(&u);
            let before = done(&u);
            typing_now(&u);
            lock(&waits).clear();
            let stop = Arc::new(AtomicBool::new(false));
            let ctx = RunCtx { mode: Some(Mode::Ghost), key: String::new(), stop: Some(stop.clone()) };
            let stops = {
                let (stop, by_run) = (stop.clone(), kind == "the run's own Stop");
                while_it_waits(&u, move |u| if by_run { stop.store(true, Ordering::SeqCst) } else { u.stop() })
            };
            let started = Instant::now();
            let result = u.in_run(ctx.clone(), || step(&u));
            assert!(stops.join().unwrap(), "{site}, {kind}: it waited");
            assert_eq!(result.unwrap_err(), UiaError::Stopped, "{site}, {kind}");
            assert!(started.elapsed() < Duration::from_secs(1), "{site}, {kind}: the wait ended at once, long before its time limit");
            assert_eq!(done(&u), before, "{site}, {kind}: nothing was done");
            assert!(!u.is_waiting(), "{site}, {kind}");
            assert_eq!(lock(&waits).last(), Some(&None), "{site}, {kind}: the indicator stopped waiting");
            assert!(lock(&waits).first().is_some_and(|w| w.is_some()), "{site}, {kind}: and had said it waited");
            assert!(!lock(&shown).last().unwrap().active, "{site}, {kind}: and went away");
            // The user leaves afterwards: nothing was left behind to act late.
            u.platform().w().front = if *front == 10 { 20 } else { 10 };
            std::thread::sleep(Duration::from_millis(30));
            assert_eq!(done(&u), before, "{site}, {kind}: nothing acted after the stop");
            if kind == "the run's own Stop" {
                assert_eq!(u.in_run(ctx, || step(&u)).unwrap_err(), UiaError::Stopped, "{site}: a stopped run does nothing more");
                assert_eq!(done(&u), before, "{site}");
            }
        }
    }
}

#[test]
fn ghost_run_holds_an_element_until_its_task_ends() {
    // For the updater's probe: a Ghost run that made a field its own is in
    // the middle of work there. When its screen task ends, it holds nothing.
    let (u, ..) = uia_saved(Mode::Ghost);
    u.platform().w().front = 20;
    assert!(!u.holds_elements(), "nothing yet");
    let search = with_search(&u);
    let task = RunCtx::new(Mode::Ghost, "plan-7", Arc::new(AtomicBool::new(false)));
    u.in_run(task.clone(), || u.act(&Act::Type { text: "query".into(), element: Some(search) }, &Permit::run("ok"), None)).unwrap();
    assert!(u.holds_elements());
    // Another run ending changes nothing; this one ending does.
    u.forget_run("plan-70");
    u.forget_run("plan");
    assert!(u.holds_elements());
    u.forget_run("plan-7");
    assert!(!u.holds_elements());
    let in_textedit = Act::Key { keys: "return".into(), repeat: 1, app: Some("TextEdit".into()) };
    assert_eq!(u.in_run(task, || u.act(&in_textedit, &Permit::run("ok"), None)).unwrap_err().to_string(), KEYS_NO_FIELD);
    // A refusal makes nothing the run's own.
    assert!(!u.holds_elements());
}

/// Safari's tabs for real: Safari must be running with a window. Prints
/// counts only, never a title.
/// `cargo test -p flowship uia::tests::live_safari_tabs -- --ignored --nocapture`
#[cfg(target_os = "macos")]
#[test]
#[ignore]
fn live_safari_tabs() {
    let u = Uia::new(Native::default(), Hooks::quiet(Mode::Ghost));
    assert!(u.platform().trusted(), "this process needs Accessibility");
    for name in ["Safari", "safari", "com.apple.Safari"] {
        let started = std::time::Instant::now();
        match u.tabs(name) {
            Ok((app, tabs)) => {
                println!("{name}: pid {} ({}), {} tabs, {} showing, in {} ms", app.pid, app.bundle_id, tabs.len(), tabs.iter().filter(|t| t.selected).count(), started.elapsed().as_millis())
            }
            Err(e) => println!("{name}: failed: {}", e.logged()),
        }
    }
    let (app, tabs) = u.tabs("Safari").unwrap();
    assert!(!tabs.is_empty(), "Safari's tabs were not read");
    // Opening it again would only bring it up: it runs and has a window.
    assert_eq!(opening("Safari"), Opening::Running(app.clone()));
    assert_eq!(opening("com.apple.Safari"), Opening::Running(app));
    assert_eq!(opening("An App That Is Not Installed"), Opening::No);
}

/// Flow never opens FlowShip, by any spelling of its name, and says so in words the model can act on.
#[test]
fn flow_does_not_open_its_own_app() {
    let own = crate::brand::app_name();
    for name in [own.to_string(), own.to_lowercase(), format!(" {own} "), format!("{own}.app"), format!("{own}.exe")] {
        if cfg!(target_os = "macos") && name.ends_with(".exe") || cfg!(not(target_os = "macos")) && name.ends_with(".app") {
            continue;
        }
        assert_eq!(opening(&name), Opening::Own, "{name}");
    }
    let said = own_app_refusal();
    assert!(said.contains("already open") && said.contains("Do not try this again"), "{said}");
}

/* ------------------------------------------------------------ dropdowns */

/// Safari with a page: a `<select>` (its options in its help text, for the fake's type-ahead),
/// a button that opens a list of its own, and a heading that says "Large" too.
fn web_world() -> Fake {
    let fake = world();
    {
        let mut w = fake.w();
        w.apps.push(AppRef { name: "Safari".into(), bundle_id: "com.apple.Safari".into(), pid: 30 });
        w.front = 30;
        w.windows.insert(30, 70);
        let mut select = with_actions(info("AXPopUpButton", "Fruit"), &["AXPress", "AXShowMenu"]);
        select.value = Some("Apple".into());
        select.help = "Apple|Banana|Cherry".into();
        let size = with_actions(info("AXPopUpButton", "Size"), &["AXPress", "AXShowMenu"]);
        let option = |words: &str| with_actions(info("AXStaticText", words), &["AXPress", "AXShowMenu"]);
        let heading = with_actions(info("AXButton", "Large"), &["AXPress"]);
        for (id, i, children) in [
            (70, info("AXWindow", "Shop"), vec![71, 72, 73, 74]),
            (71, info("AXWebArea", "Shop"), vec![]),
            (72, select, vec![]),
            (73, size, vec![]),
            (74, heading, vec![]),
            (75, info("AXList", "Size"), vec![76, 77, 78]),
            (76, option("Small"), vec![]),
            (77, option("Medium"), vec![]),
            (78, option("Large"), vec![]),
        ] {
            w.nodes.insert(id, (i, children));
        }
        w.web = vec![72, 73, 74, 75, 76, 77, 78];
        w.dropdown_opens = Some((73, 70, 75));
    }
    fake
}

fn web_uia(mode: Mode) -> Arc<Uia<Fake>> {
    let hooks = Hooks { say: Arc::new(|_| true), ..Hooks::quiet(mode) };
    let u = Arc::new(Uia::new(web_world(), hooks));
    u.platform().w().idle = Some(Duration::from_secs(60));
    u
}

#[test]
fn dropdowns_a_native_pop_up_is_chosen_from_its_menu() {
    let (u, ..) = uia_watch();
    let size = id_of(&u.outline(Some("TextEdit"), 100).unwrap(), "Size");
    let done_now = u.act(&Act::SetValue { element: size, value: "Large".into() }, &Permit::run("ok"), None).unwrap();
    assert_eq!(done(&u).last().map(String::as_str), Some("pick 9 Large"));
    assert!(done_now.message.starts_with("Chose \"Large\" in \"Size\" in TextEdit."), "{}", done_now.message);
}

#[test]
fn dropdowns_a_web_select_is_chosen_by_type_ahead_and_never_pressed_open() {
    for mode in [Mode::Watch, Mode::Ghost] {
        let u = web_uia(mode);
        let fruit = id_of(&u.outline(Some("Safari"), 100).unwrap(), "Fruit");
        let target = u.describe(&Act::SetValue { element: fruit.clone(), value: "Cherry".into() }).unwrap();
        assert!(target.person.is_none(), "a dropdown's value is no one's words: nobody is asked about it");
        let acted = u.act(&Act::SetValue { element: fruit, value: "cherry".into() }, &Permit::run("ok"), None).unwrap();
        let did = done(&u);
        assert!(!did.iter().any(|d| d.starts_with("AXPress 72") || d.starts_with("pick")), "pressing a select opens a menu out of reach: {did:?}");
        assert!(did.contains(&"focus 72".to_string()) && did.contains(&"keys 30 cherry".to_string()), "{did:?}");
        assert_eq!(u.platform().w().nodes[&72].0.value.as_deref(), Some("Cherry"));
        assert!(acted.message.contains("Chose \"Cherry\""), "{}", acted.message);
    }
}

#[test]
fn dropdowns_a_web_select_that_shows_something_else_says_so() {
    let u = web_uia(Mode::Watch);
    let fruit = id_of(&u.outline(Some("Safari"), 100).unwrap(), "Fruit");
    let err = u.act(&Act::SetValue { element: fruit, value: "Durian".into() }, &Permit::run("ok"), None).unwrap_err();
    assert!(matches!(err, UiaError::NotFound(_)));
    assert!(err.to_string().contains("shows \"Apple\""), "{err}");
}

#[test]
fn dropdowns_a_page_built_dropdown_is_opened_and_its_option_pressed() {
    for mode in [Mode::Watch, Mode::Ghost] {
        let u = web_uia(mode);
        let size = id_of(&u.outline(Some("Safari"), 100).unwrap(), "Size");
        let acted = u.act(&Act::SetValue { element: size, value: "Large".into() }, &Permit::run("ok"), None).unwrap();
        let did = done(&u);
        // The option in the list, never the button elsewhere on the page that says the same words.
        assert_eq!(did, vec!["AXPress 73", "AXPress 78"], "{mode:?}");
        assert!(acted.message.contains("It now shows \"Large\""), "{}", acted.message);
    }
}

#[test]
fn dropdowns_a_missing_option_names_the_ones_there_are() {
    let u = web_uia(Mode::Watch);
    let size = id_of(&u.outline(Some("Safari"), 100).unwrap(), "Size");
    let err = u.act(&Act::SetValue { element: size, value: "Huge".into() }, &Permit::run("ok"), None).unwrap_err();
    assert!(matches!(err, UiaError::NotFound(_)));
    let said = err.to_string();
    assert!(said.contains("Small | Medium | Large"), "{said}");
    assert!(!said.contains("Large |"), "the page's own button is not an option: {said}");
}

#[test]
fn dropdowns_an_open_menu_shows_its_options_in_a_reading() {
    let u = web_uia(Mode::Watch);
    let size = id_of(&u.outline(Some("Safari"), 100).unwrap(), "Size");
    u.act(&press(&size), &Permit::run("ok"), None).unwrap();
    let seen = u.sight(Some("Safari"), sight::SightOptions::default()).unwrap();
    let text = seen.render();
    assert!(text.contains("option \"Large\""), "{text}");
    assert!(text.lines().any(|l| l.contains("[") && l.contains("option \"Medium\"")), "options keep their ids: {text}");
}

#[test]
fn dropdowns_kinds() {
    let mut select = info("AXPopUpButton", "Fruit");
    select.value = Some("Apple".into());
    assert_eq!(dropdown_kind(&select, true), Some(Dropdown::WebSelect));
    assert_eq!(dropdown_kind(&select, false), Some(Dropdown::Native));
    assert_eq!(dropdown_kind(&info("AXPopUpButton", "Size"), true), Some(Dropdown::WebCustom));
    assert_eq!(dropdown_kind(&info("AXMenuButton", "List"), false), Some(Dropdown::Native));
    assert_eq!(dropdown_kind(&info("AXComboBox", "Color"), true), Some(Dropdown::WebCustom));
    assert_eq!(dropdown_kind(&info("AXComboBox", "Font size"), false), None, "an app's combo box takes its value directly");
    assert_eq!(dropdown_kind(&info("AXButton", "Save"), true), None);
}

#[test]
fn dropdowns_options_are_pressable_words_and_a_list_marks_them() {
    let list = info("AXList", "");
    let small = with_actions(info("AXStaticText", "Small"), &["AXPress"]);
    let words = info("AXStaticText", "Just words");
    let mut hidden = with_actions(info("AXStaticText", "Hidden"), &["AXPress"]);
    hidden.frame = Some([0.0, 0.0, 0.0, 0.0]);
    let outside = with_actions(info("AXButton", "Large"), &["AXPress"]);
    let me = with_actions(info("AXPopUpButton", "Size"), &["AXPress"]);
    let inside_me = with_actions(info("AXStaticText", "Medium"), &["AXPress"]);
    let nodes = vec![(0, &me), (1, &inside_me), (0, &list), (1, &small), (1, &words), (1, &hidden), (0, &outside)];
    let found = option_candidates(&nodes, Some(0));
    assert_eq!(found, vec![(3, "Small".to_string(), true), (6, "Large".to_string(), false)]);
}

/// Finder's sidebar: an outline (60) with a row (61), a cell in it (62), and the cell's text (63)
/// that offers only show_menu, like the real one; and a picture with no action at all (64).
fn sidebar(u: &Uia<Fake>, open: bool) {
    let mut w = u.platform().w();
    let mut row = info("AXRow", "");
    row.frame = Some([0.0, 100.0, 180.0, 24.0]);
    if open {
        row.actions = vec!["AXOpen".into()];
    }
    let mut text = with_actions(info("AXStaticText", ""), &["AXShowMenu"]);
    text.value = Some("Downloads".into());
    text.frame = Some([30.0, 104.0, 80.0, 16.0]);
    let picture = Info { description: "Preview".into(), frame: Some([300.0, 300.0, 40.0, 40.0]), ..info("AXImage", "") };
    w.nodes.insert(60, (info("AXOutline", "Sidebar"), vec![61]));
    w.nodes.insert(61, (row, vec![62]));
    w.nodes.insert(62, (info("AXCell", ""), vec![63]));
    w.nodes.insert(63, (text, vec![]));
    w.nodes.insert(64, (picture, vec![]));
    if let Some((_, children)) = w.nodes.get_mut(&50) {
        children.extend([60, 64]);
    }
    w.front = 20;
}

fn finder_id(u: &Uia<Fake>, label: &str) -> String {
    let o = u.outline(Some("Finder"), 200).unwrap();
    o.elements.iter().find(|e| e.label == label || e.value.as_deref() == Some(label)).unwrap_or_else(|| panic!("no {label} in {:?}", o.elements)).id.clone()
}

/// The owner's failure (System Settings and Finder sidebars): a press on a sidebar item that has
/// no press selects its row, never shows a menu, and says it took.
#[test]
fn a_press_on_a_sidebar_row_selects_it_and_never_shows_a_menu() {
    let (u, ..) = uia_watch();
    sidebar(&u, false);
    let id = finder_id(&u, "Downloads");
    let acted = u.act(&press(&id), &Permit::run("ok"), None).unwrap();
    assert!(acted.message.starts_with("Selected"), "{}", acted.message);
    let done = done(&u);
    assert!(done.contains(&"select 61".to_string()), "the row, not the text: {done:?}");
    assert!(!done.iter().any(|d| d.contains("AXShowMenu")), "never show_menu for a select: {done:?}");
    // Already selected: said so, nothing done twice.
    let again = u.act(&press(&finder_id(&u, "Downloads")), &Permit::run("ok"), None).unwrap();
    assert!(again.message.contains("already selected"), "{}", again.message);
}

/// A row that will not be selected through Accessibility gets a click at its centre from Flow's
/// own cursor (events to Finder only), and the click is checked.
#[test]
fn a_row_that_refuses_selection_is_clicked_with_flows_own_cursor() {
    let (u, ..) = uia_watch();
    sidebar(&u, false);
    u.platform().w().select_refused = true;
    let id = finder_id(&u, "Downloads");
    let acted = u.act(&Act::Press { element: id, action: "select".into() }, &Permit::run("ok"), None).unwrap();
    assert_eq!(acted.method, Some("pointer"));
    assert!(acted.message.starts_with("Selected"), "the click took: {}", acted.message);
    let done = done(&u);
    assert!(done.contains(&"down 20 90,112 x1".to_string()) && done.contains(&"up 20 90,112 x1".to_string()), "at the row's centre, to Finder only: {done:?}");
}

/// "open" opens a row: its own AXOpen, else a double click at its centre.
#[test]
fn open_uses_axopen_or_a_double_click() {
    let (u, ..) = uia_watch();
    sidebar(&u, true);
    let id = finder_id(&u, "Downloads");
    u.act(&Act::Press { element: id, action: "open".into() }, &Permit::run("ok"), None).unwrap();
    assert!(done(&u).contains(&"AXOpen 61".to_string()), "{:?}", done(&u));
    let (u, ..) = uia_watch();
    sidebar(&u, false);
    let id = finder_id(&u, "Downloads");
    u.act(&Act::Press { element: id, action: "open".into() }, &Permit::run("ok"), None).unwrap();
    assert!(done(&u).contains(&"up 20 90,112 x2".to_string()), "a double click: {:?}", done(&u));
}

/// A plain press on something with no press of its own (a picture) is a click at its centre, and an
/// element with its own press still uses it.
#[test]
fn click_picks_the_action_by_role() {
    let (u, ..) = uia_watch();
    sidebar(&u, false);
    let acted = u.act(&press(&finder_id(&u, "Preview")), &Permit::run("ok"), None).unwrap();
    assert_eq!(acted.method, Some("pointer"));
    assert!(done(&u).contains(&"up 20 320,320 x1".to_string()), "{:?}", done(&u));
    u.act(&press(&finder_id(&u, "Back")), &Permit::run("ok"), None).unwrap();
    assert!(done(&u).contains(&"AXPress 51".to_string()));
    // Selecting and opening are judged as a press.
    let target = u.describe(&Act::Press { element: finder_id(&u, "Downloads"), action: "select".into() }).unwrap();
    assert_eq!(target.action, "");
    // An item of a sidebar says so (System Settings' sidebar items only open panes); the picture outside it does not.
    assert!(target.in_sidebar);
    assert!(!u.describe(&press(&finder_id(&u, "Preview"))).unwrap().in_sidebar);
    let list = Info { description: "Wi-Fi networks".into(), ..info("AXOutline", "") };
    assert!(!is_sidebar(&list) && is_sidebar(&Info { subrole: "AXSourceList".into(), ..list.clone() }));
    assert!(is_sidebar(&Info { identifier: "com.apple.settings.sidebar.collectionView".into(), ..list }));
}

/* ------------------------------------------- canvases: the layered pointer route */

type Notices = Arc<Mutex<Vec<String>>>;

/// Safari's page with a drawing (a canvas in its web area), and TextEdit with one of its own; the
/// drawing changes only by the routes in `takes`. Flow can look at it (`Hooks::peek`) unless `blind`.
fn canvas_uia(mode: Mode, takes: &[&'static str], real_on: bool, blind: bool) -> (Arc<Uia<Fake>>, Notices) {
    let fake = web_world();
    let canvas = Arc::new(std::sync::atomic::AtomicU64::new(0));
    {
        let mut w = fake.w();
        w.points = true;
        w.canvas_takes = takes.to_vec();
        w.canvas = canvas.clone();
        w.still = Some(Duration::from_secs(2));
        if let Some((area, children)) = w.nodes.get_mut(&71) {
            area.frame = Some([0.0, 80.0, 1200.0, 800.0]);
            children.push(79);
        }
        let mut staff = info("AXGroup", "");
        staff.frame = Some([100.0, 200.0, 600.0, 300.0]);
        w.nodes.insert(79, (staff, vec![]));
        w.web.push(79);
        let mut drawing = info("AXImage", "Sketch");
        drawing.frame = Some([300.0, 300.0, 200.0, 200.0]);
        w.nodes.insert(9, (drawing, vec![]));
        if let Some((_, children)) = w.nodes.get_mut(&1) {
            children.push(9);
        }
    }
    let notices: Notices = Arc::default();
    let n = notices.clone();
    let hooks = Hooks {
        peek: Arc::new(move |_, area: Frame| (!blind).then(|| vec![(canvas.load(Ordering::SeqCst) * 40 % 256) as u8; 4 + area[2] as usize % 4])),
        real_pointer: Arc::new(move || real_on),
        notice: Arc::new(move |_, line: &str| lock(&n).push(line.to_string())),
        ..Hooks::quiet(mode)
    };
    let u = Arc::new(Uia::new(fake, hooks));
    u.platform().w().idle = Some(Duration::from_secs(60));
    (u, notices)
}

fn on_staff() -> pointer::PointerAct {
    pointer::PointerAct::Click { at: (300.0, 320.0), button: pointer::Button::Left, count: 1 }
}

/// The owner's failure: a canvas in Safari ignores events sent to Safari. Its page's own script draws
/// on it, mapped by the web area; the model hears the route, and the real pointer is never borrowed.
#[test]
fn canvas_a_page_takes_its_own_script_first() {
    let (u, notices) = canvas_uia(Mode::Watch, &["page", "real"], true, false);
    let acted = u.pointer(&on_staff(), 30, &Permit::run("ok"), None).unwrap();
    assert_eq!(acted.method, Some("page script"), "{}", acted.message);
    assert!(acted.message.contains("the page's own script"), "{}", acted.message);
    let done = done(&u);
    assert!(done.iter().any(|d| d.starts_with("page Safari") && d.contains("[0.0, 80.0, 1200.0, 800.0]")), "mapped by the web area: {done:?}");
    assert!(!done.iter().any(|d| d.starts_with("real") || d.starts_with("down 30")), "no other route: {done:?}");
    assert!(lock(&notices).is_empty());
}

/// Safari keeps scripts out: Flow says once how to let it, then borrows the real pointer for a moment
/// (Watch mode, the person's pointer still), sees the drawing change, and says so.
#[test]
fn canvas_scripts_off_says_once_then_borrows_the_pointer() {
    let (u, notices) = canvas_uia(Mode::Watch, &["real"], true, false);
    u.platform().w().scripts_off = true;
    let acted = u.pointer(&on_staff(), 30, &Permit::run("ok"), None).unwrap();
    assert_eq!(acted.method, Some("real pointer"), "{}", acted.message);
    assert!(done(&u).contains(&"real 3 events".to_string()), "a jump, a press, a release: {:?}", done(&u));
    let again = u.pointer(&on_staff(), 30, &Permit::run("ok"), None).unwrap();
    assert_eq!(again.method, Some("real pointer"));
    let said = lock(&notices).clone();
    assert_eq!(said.len(), 1, "once while FlowShip runs: {said:?}");
    assert!(said.iter().all(|l| l == pointer::SCRIPTS_OFF_LINE));
    assert!(pointer::SCRIPTS_OFF_LINE.contains("Develop > Allow JavaScript from Apple Events"));
}

/// Ghost mode never borrows the pointer; nor does Watch mode with the setting off, nor while the
/// person's pointer moves. Flow then says plainly that nothing changed and what it tried.
#[test]
fn canvas_the_real_pointer_only_in_watch_mode_with_the_setting_on_and_a_still_hand() {
    for (mode, real_on, still) in [(Mode::Ghost, true, 2_000), (Mode::Watch, false, 2_000), (Mode::Watch, true, 100)] {
        let (u, _) = canvas_uia(mode, &["real"], real_on, false);
        u.platform().w().still = Some(Duration::from_millis(still));
        let acted = u.pointer(&on_staff(), 30, &Permit::run("ok"), None).unwrap();
        assert!(!done(&u).iter().any(|d| d.starts_with("real")), "{mode:?} {real_on} {still}: {:?}", done(&u));
        assert_eq!(acted.method, None);
        assert!(acted.message.contains("nothing there changed") && acted.message.contains("the page's own script"), "{}", acted.message);
        if still < 400 {
            assert!(acted.message.contains("kept moving"), "{}", acted.message);
        }
    }
}

/// A native app's drawing takes events sent to the app, checked by a look at the spot; when it does
/// not change, the real pointer is next. Without a look (no Screen Recording) the first route stands.
#[test]
fn canvas_a_native_drawing_takes_app_events_then_the_real_pointer() {
    let sketch = pointer::PointerAct::Click { at: (400.0, 400.0), button: pointer::Button::Left, count: 1 };
    let (u, _) = canvas_uia(Mode::Watch, &["app"], true, false);
    assert_eq!(u.pointer(&sketch, 10, &Permit::run("ok"), None).unwrap().method, Some("app events"));
    assert!(!done(&u).iter().any(|d| d.starts_with("real") || d.starts_with("page")));
    let (u, _) = canvas_uia(Mode::Watch, &["real"], true, false);
    assert_eq!(u.pointer(&sketch, 10, &Permit::run("ok"), None).unwrap().method, Some("real pointer"));
    assert!(done(&u).contains(&"up 10 400,400 x1".to_string()), "app events first: {:?}", done(&u));
    let (u, _) = canvas_uia(Mode::Watch, &[], true, true);
    assert_eq!(u.pointer(&sketch, 10, &Permit::run("ok"), None).unwrap().method, Some("app events"), "cannot look: no second action");
    assert!(!done(&u).iter().any(|d| d.starts_with("real")));
}

/// Live, on this Mac with Safari: which routes make a canvas in a web page count a click. A page whose
/// title counts pointerdown events (and a drag's moves) opens in Safari in front; events sent to Safari
/// alone must not count, the page's own script counts when Safari allows JavaScript from Apple Events,
/// and the real pointer for a moment counts and goes back to where it was. Run with nobody at the Mac:
/// `cargo test -p flowship --lib -- --ignored live_canvas --nocapture`.
#[test]
#[ignore]
#[cfg(target_os = "macos")]
fn live_canvas_routes_in_safari() {
    let u = Uia::new(Native::default(), Hooks::quiet(Mode::Watch));
    assert!(u.platform().trusted(), "this process needs Accessibility");
    let dir = std::env::temp_dir().join(format!("flowship-canvas-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let page = dir.join("index.html");
    std::fs::write(
        &page,
        r#"<!doctype html><html><head><title>clicks 0</title></head><body style="margin:0;background:#eee">
<canvas id="c" width="600" height="400" style="background:#fff;display:block;margin:40px"></canvas>
<script>let n=0,m=0,down=null;const c=document.getElementById('c');
c.addEventListener('pointerdown',e=>{n++;m=0;down=[Math.round(e.offsetX),Math.round(e.offsetY)];document.title='clicks '+n+' at '+down;});
c.addEventListener('pointermove',e=>{if(e.buttons&1)m++;});
c.addEventListener('pointerup',e=>{document.title='clicks '+n+' down '+down+' up '+Math.round(e.offsetX)+','+Math.round(e.offsetY)+' moves '+m;});
</script></body></html>"#,
    )
    .unwrap();
    let osa = |script: &str| String::from_utf8_lossy(&std::process::Command::new("osascript").args(["-e", script]).output().unwrap().stdout).trim().to_string();
    std::process::Command::new("open").args(["-a", "Safari"]).arg(format!("file://{}", page.display())).status().unwrap();
    std::thread::sleep(Duration::from_millis(1500));
    osa("tell application \"Safari\" to activate");
    std::thread::sleep(Duration::from_millis(600));
    let title = || osa("tell application \"Safari\" to name of front document");
    let app = u.platform().find_app("com.apple.Safari").unwrap();
    u.platform().prepare(&app);
    // The web area (the page): the canvas is 40 points in, 600 by 400.
    let mut area = None;
    for _ in 0..20 {
        let (window, _) = u.platform().front_window(&app).expect("Safari's window");
        area = u.platform().walk(&window, 2000).into_iter().find(|n| n.info.role == "AXWebArea").and_then(|n| n.info.frame);
        if area.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    let area = area.expect("the page's web area");
    let spot = (area[0] + 40.0 + 150.0, area[1] + 40.0 + 120.0);
    let click = pointer::PointerAct::Click { at: spot, button: pointer::Button::Left, count: 1 };
    println!("page area {area:?}, spot {spot:?}, title {:?}", title());
    // Route 2: events sent to Safari alone.
    for event in pointer::events(&click) {
        u.platform().pointer(&event, Some(app.pid)).unwrap();
        std::thread::sleep(event.pause_after());
    }
    std::thread::sleep(Duration::from_millis(300));
    let after_app = title();
    println!("app events: {after_app:?}");
    assert!(after_app.ends_with("clicks 0"), "Safari's page ignores events sent to Safari alone: {after_app}");
    // Route 3: the page's own script.
    let script = u.platform().web_pointer(&app, Some(area), &pointer::events(&click));
    println!("page script: {script:?}, title {:?}", title());
    if script == Ok(PageResult::Changed) {
        assert!(title().contains("clicks 1 at 150,120"), "{}", title());
    }
    // Route 4: the real pointer for a moment, and back.
    let saved = u.platform().pointer_location().unwrap();
    println!("pointer still for {:?}", u.platform().pointer_still());
    let before: u32 = title().split("clicks ").nth(1).and_then(|r| r.split(' ').next()).and_then(|n| n.parse().ok()).unwrap_or(0);
    let began = Instant::now();
    u.platform().real_pointer(&pointer::brief_events(&click), &|| false).unwrap();
    let took = began.elapsed();
    std::thread::sleep(Duration::from_millis(200));
    let now = u.platform().pointer_location().unwrap();
    let after_real = title();
    println!("real pointer click: {after_real:?} in {took:?}; pointer {saved:?} -> {now:?}");
    assert!(after_real.contains(&format!("clicks {} at 150,120", before + 1)), "{after_real}");
    assert!(((now.0 - saved.0).powi(2) + (now.1 - saved.1).powi(2)).sqrt() < 1.5, "the pointer went back");
    assert!(took < Duration::from_millis(80), "brief: {took:?}");
    let drag = pointer::PointerAct::Drag { from: spot, to: (spot.0 + 200.0, spot.1 + 60.0) };
    u.platform().real_pointer(&pointer::brief_events(&drag), &|| false).unwrap();
    std::thread::sleep(Duration::from_millis(200));
    let dragged = title();
    println!("real pointer drag: {dragged:?}");
    assert!(dragged.contains("down 150,120 up 350,180 moves"), "{dragged}");
    // The whole action as Flow runs it (Watch mode): the routes in order, until one counts.
    let acted = u.pointer(&click, app.pid, &Permit::run("ok"), None).unwrap();
    std::thread::sleep(Duration::from_millis(200));
    println!("Uia::pointer: {:?} {:?}; title {:?}", acted.method, acted.message, title());
    assert!(matches!(acted.method, Some("page script" | "real pointer")), "{acted:?}");
    let _ = std::fs::remove_dir_all(&dir);
}
