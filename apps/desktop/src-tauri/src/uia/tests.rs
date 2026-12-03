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
    w.apps = vec![
        AppRef { name: "TextEdit".into(), bundle_id: "com.apple.TextEdit".into(), pid: 10 },
        AppRef { name: "Finder".into(), bundle_id: "com.apple.finder".into(), pid: 20 },
    ];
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
    fn w(&self) -> MutexGuard<'_, World> {
        lock(&self.0)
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
            out.push(Node { handle: id, info: i.clone(), depth });
        }
        out
    }
    fn read(&self, h: &u32) -> Option<Info> {
        self.w().nodes.get(h).map(|(i, _)| i.clone())
    }
    fn context(&self, h: &u32) -> String {
        if *h >= 50 { "Recents".into() } else { "Untitled".into() }
    }
    fn focused(&self, app: &AppRef) -> Option<u32> {
        self.w().focused.get(&app.pid).copied()
    }
    fn perform(&self, h: &u32, ax_action: &str) -> Result<(), UiaError> {
        self.w().done.push(format!("{ax_action} {h}"));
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
        self.w().done.push(format!("focus {h}"));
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
    fn insert(&self, _app: &AppRef, target: &u32, text: &str, front: bool, _stopped: &dyn Fn() -> bool) -> Result<&'static str, UiaError> {
        self.w().done.push(format!("insert {target} {text}"));
        Ok(if front { "paste" } else { "accessibility" })
    }
    fn key(&self, pid: i32, chord: &Chord) -> Result<(), UiaError> {
        let delay = self.w().key_delay_ms;
        std::thread::sleep(Duration::from_millis(delay));
        self.w().done.push(format!("key {pid} {} {}", chord.code, chord.flags));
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
        self.w().front = app.pid;
        true
    }
    fn visible_at(&self, _x: f64, _y: f64, _pid: i32) -> bool {
        true
    }
}

type Logged = Arc<Mutex<Vec<(Option<String>, String, String, Outcome)>>>;
type Shown = Arc<Mutex<Vec<AgentVisual>>>;

fn uia() -> (Arc<Uia<Fake>>, Logged, Shown) {
    uia_in(Mode::Ninja)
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
    assert_eq!(log[0], (Some("Claude Code".into()), "ui.press".into(), "Pressed \"Save\" in TextEdit.".into(), Outcome::Done));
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
        for act in [
            press(&id),
            Act::SetValue { element: id.clone(), value: "x".into() },
            Act::Focus { element: id.clone() },
            Act::Type { text: "x".into(), element: Some(id.clone()) },
        ] {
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

#[test]
fn ninja_mode_never_types_or_presses_keys_in_the_app_the_user_is_using() {
    let (u, logged, _) = uia();
    let o = u.outline(None, 100).unwrap();
    let area = o.elements.iter().find(|e| e.role == "text area").unwrap().id.clone();
    let typed = u.act(&Act::Type { text: "hi".into(), element: Some(area) }, &Permit::run("ok"), None);
    assert_eq!(typed.err(), Some(UiaError::UserBusy("TextEdit".into())));
    let key = u.act(&Act::Key { keys: "return".into(), repeat: 1, app: None }, &Permit::run("ok"), None);
    assert_eq!(key.err(), Some(UiaError::UserBusy("TextEdit".into())));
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
    assert_eq!((t.kind, t.role.as_str(), t.label.as_str(), t.context.as_str(), t.app.as_str(), t.bundle_id.as_str(), t.secure), ("press", "AXButton", "Save", "Untitled", "TextEdit", "com.apple.TextEdit", false));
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
    let u = Uia::new(Native::default(), Hooks::quiet(Mode::Ninja));
    assert!(u.platform().trusted(), "this process needs Accessibility");
    let started = std::time::Instant::now();
    let finder = u.outline(Some("Finder"), 200).unwrap();
    println!(
        "Finder: window {:?}, {} of {} elements in {} ms",
        finder.window.as_ref().map(|w| w.title.clone()),
        finder.elements.len(),
        finder.total,
        started.elapsed().as_millis()
    );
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
