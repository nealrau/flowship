//! UI actions from other agents (Flow MCP, D72): which presses, values,
//! typing, keys, and menu commands wait for the user's OK.
//!
//! Other agents act through FlowShip by accessibility element. Each action gets
//! the same kind of verdict as a step in Flow's own plans (`permissions::decide`):
//!
//! * Manual pauses every action, Rogue runs every action, Custom uses the
//!   user's rule for the action's kind of step, and Auto uses the classifier
//!   below: ordinary navigation and text entry run; anything that sends,
//!   deletes, quits, signs out, accepts, allows, or changes settings pauses, and
//!   so does anything the classifier cannot judge.
//! * Hard limits hold in every mode, Rogue included: Flow never types into
//!   password fields or other secret fields, never reveals passwords, stays out
//!   of password apps and administrator prompts, and never presses Return or
//!   pastes in a terminal, because shell commands stay on the read-only list
//!   (D69). Those actions are blocked.
//! * Spending money and installing software wait for the user's OK in every
//!   mode, Rogue and Custom included (directory policy 4.A: no financial
//!   transaction without a person in the loop; D69 keeps installs a hand-off).
//! * So does handing work in or making something public or final for other
//!   people: submit, turn in, hand in, send, post, publish, check out, and an
//!   answer that locks once given. Only the person's own words in the request
//!   ("and submit it", [`submit_consent`]) let a single step of that kind run
//!   under the mode's usual rule; handing in a whole assignment, test or quiz
//!   (`HandIn::Final`) asks once even then.
//!
//! The classifier reads words, not intent. It matches whole words and phrases
//! in English and a few common European languages, so the app should pass the
//! text of the surrounding dialog or window as `context` whenever it can:
//! confirm buttons such as "OK" take their meaning from it.

use crate::agent::Risk;
use crate::permissions::{CustomRules, PermissionMode, Rule, Verdict};

/// The reason every spending action carries, in every mode.
pub const SPEND_REASON: &str = "Spending money always waits for your OK.";
/// The reason every install carries, in every mode.
pub const INSTALL_REASON: &str = "Installing software always waits for your OK.";
/// The reason every hand-in carries, in every mode.
pub const HAND_IN_REASON: &str = "Submitting, sending or publishing always waits for your OK.";
/// The reason handing in a whole assignment carries, even when the request said to submit it.
pub const FINAL_HAND_IN_REASON: &str = "Handing in the whole assignment waits for your OK, even when you asked Flow to submit it.";

/// Whether an action hands work in (or makes something public or final for other people).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HandIn {
    No,
    /// One submit, send, post, or an answer that locks.
    Step,
    /// The whole assignment, test, quiz or exam.
    Final,
}

/// What the person's own request said about handing work in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SubmitConsent {
    /// Nothing, or "don't submit": every hand-in asks.
    #[default]
    None,
    /// "... and submit it": a single hand-in step runs under the mode's usual rule.
    Said,
}

/// What an agent asks Flow to do to the interface.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UiKind {
    /// Press an element: a click, or another accessibility action such as show_menu.
    #[default]
    Press,
    /// Set an element's value directly: text, a slider, a pop-up, a checkbox.
    SetValue,
    /// Insert text into the focused element.
    Type,
    /// Press a key or a shortcut.
    Key,
    /// Choose a menu bar command.
    Menu,
}

impl UiKind {
    pub fn parse(s: &str) -> Option<UiKind> {
        match s {
            "press" => Some(UiKind::Press),
            "set_value" => Some(UiKind::SetValue),
            "type" => Some(UiKind::Type),
            "key" => Some(UiKind::Key),
            "menu" => Some(UiKind::Menu),
            _ => None,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            UiKind::Press => "press",
            UiKind::SetValue => "set_value",
            UiKind::Type => "type",
            UiKind::Key => "key",
            UiKind::Menu => "menu",
        }
    }

    /// The name Custom mode's always-ask list uses for this kind of action.
    pub fn tool(self) -> &'static str {
        match self {
            UiKind::Press => "ui.press",
            UiKind::SetValue => "ui.set_value",
            UiKind::Type => "ui.type",
            UiKind::Key => "ui.key",
            UiKind::Menu => "ui.menu",
        }
    }
}

/// One UI action, described by what Flow can read about its target.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UiAction<'a> {
    pub kind: UiKind,
    /// Accessibility role of the target ("AXButton" or "button"). For keys and
    /// typing, the focused element.
    pub role: &'a str,
    /// Accessibility subrole, such as "AXSecureTextField" or "AXSearchField".
    pub subrole: &'a str,
    /// What the target says: its title, description, or placeholder. For a menu
    /// command, the item's title.
    pub label: &'a str,
    /// Text that tells what the target does: the message of the dialog or sheet
    /// around a button, or the window title. For a menu command, the parent
    /// menus, such as "File > Share".
    pub context: &'a str,
    /// App name, such as "Mail".
    pub app: &'a str,
    /// App bundle id, such as "com.apple.mail".
    pub bundle_id: &'a str,
    /// For keys: the key or shortcut, such as "cmd+q" or "return". Several
    /// shortcuts separated by spaces are judged together; the strictest wins.
    pub keys: &'a str,
    /// For typing and values: the text or the value.
    pub text: &'a str,
    /// For presses: the accessibility action ("press", "show_menu", "increment",
    /// "decrement", "confirm", "cancel", "pick", "raise"). Empty means press.
    pub action: &'a str,
    /// The target is a secure text field, or Secure Event Input is on.
    pub secure: bool,
    /// The target is an item of a sidebar (a source list, or an outline or
    /// list the app describes as a sidebar). In System Settings a sidebar item
    /// only opens a pane, so it is navigation there.
    pub in_sidebar: bool,
}

/// The modes a running task is judged in (lead decision L33): the one it started with and the one set now, each
/// with its Custom rules. A switch to a stricter mode during the task counts at the next judgment; a switch to a
/// looser one never loosens a task that is already running. From strictest: Manual, then Custom and Auto (a switch
/// between those two is stricter only where the new rules ask for more), then Rogue.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunningModes {
    pub started: PermissionMode,
    pub started_rules: CustomRules,
    pub now: PermissionMode,
    pub now_rules: CustomRules,
}

impl RunningModes {
    /// No switch: the same mode and rules from start to now.
    pub fn same(mode: PermissionMode, rules: CustomRules) -> RunningModes {
        RunningModes { started: mode, started_rules: rules.clone(), now: mode, now_rules: rules }
    }

    /// The verdict for an action: the stricter of the two modes' verdicts (Block, then Pause, then Run).
    pub fn decide(&self, action: &UiAction) -> Verdict {
        let started = decide_ui(action, self.started, &self.started_rules);
        let now = decide_ui(action, self.now, &self.now_rules);
        let rank = |v: &Verdict| match v {
            Verdict::Block(_) => 2,
            Verdict::Pause(_) => 1,
            Verdict::Run(_) => 0,
        };
        if rank(&now) > rank(&started) { now } else { started }
    }

    /// `decide`, with what the request said about handing work in: after "and
    /// submit it", a single hand-in step is judged by the modes' usual rule for
    /// sending instead of always asking; a final hand-in still asks once.
    pub fn decide_for(&self, action: &UiAction, consent: SubmitConsent) -> Verdict {
        let verdict = self.decide(action);
        if consent != SubmitConsent::Said || !matches!(&verdict, Verdict::Pause(r) if r == HAND_IN_REASON) {
            return verdict;
        }
        match hand_in(action) {
            HandIn::Step => {}
            HandIn::Final => return Verdict::Pause(FINAL_HAND_IN_REASON.into()),
            HandIn::No => return verdict,
        }
        let as_send = |mode: PermissionMode, rules: &CustomRules| decide_as_send(action, mode, rules);
        let (started, now) = (as_send(self.started, &self.started_rules), as_send(self.now, &self.now_rules));
        let rank = |v: &Verdict| match v {
            Verdict::Block(_) => 2,
            Verdict::Pause(_) => 1,
            Verdict::Run(_) => 0,
        };
        if rank(&now) > rank(&started) { now } else { started }
    }

    /// Rogue asks nothing, and only while both modes are Rogue.
    pub fn asks_nothing(&self) -> bool {
        self.started == PermissionMode::Rogue && self.now == PermissionMode::Rogue
    }

    /// Every action waits for the person's OK anyway: one of the two modes is Manual.
    pub fn asks_every_action(&self) -> bool {
        self.started == PermissionMode::Manual || self.now == PermissionMode::Manual
    }
}

/// Decides whether a UI action runs, pauses, or is blocked under a mode.
/// Mirrors `permissions::decide`.
pub fn decide_ui(action: &UiAction, mode: PermissionMode, rules: &CustomRules) -> Verdict {
    let a = assess(action);
    if let Some(reason) = a.block {
        return Verdict::Block(reason);
    }
    if a.class.always_asks() {
        return Verdict::Pause(a.reason);
    }
    match mode {
        PermissionMode::Manual => Verdict::Pause("Manual mode asks before every step.".into()),
        PermissionMode::Rogue => Verdict::Run("Rogue mode runs every step without pausing.".into()),
        PermissionMode::Auto => auto_verdict(a),
        PermissionMode::Custom => {
            if rules.always_ask_tools.iter().any(|t| t == action.kind.tool()) {
                return Verdict::Pause("Your custom rules always ask before this kind of step.".into());
            }
            if a.class == Class::Unsure {
                return Verdict::Pause(a.reason);
            }
            let risk = a.class.risk();
            match rule_for(rules, risk) {
                Rule::Allow => Verdict::Run(format!("Your custom rules allow {} steps without asking.", risk_words(risk))),
                Rule::Ask => Verdict::Pause(format!("Your custom rules ask before {} steps.", risk_words(risk))),
            }
        }
    }
}

/// A hand-in step the person's request asked for, judged like any send under the mode.
fn decide_as_send(action: &UiAction, mode: PermissionMode, rules: &CustomRules) -> Verdict {
    let a = Assessment::new(Class::Send, format!("You asked Flow to submit it; {} sends or submits.", quoted(action.label)));
    match mode {
        PermissionMode::Manual => Verdict::Pause("Manual mode asks before every step.".into()),
        PermissionMode::Rogue => Verdict::Run("Rogue mode runs every step without pausing.".into()),
        PermissionMode::Auto => auto_verdict(a),
        PermissionMode::Custom => {
            if rules.always_ask_tools.iter().any(|t| t == action.kind.tool()) {
                return Verdict::Pause("Your custom rules always ask before this kind of step.".into());
            }
            match rule_for(rules, Risk::Send) {
                Rule::Allow => Verdict::Run("Your custom rules allow send steps without asking.".into()),
                Rule::Ask => Verdict::Pause("Your custom rules ask before send steps.".into()),
            }
        }
    }
}

/// Whether an action hands work in: a final hand-in, one step, or neither.
pub fn hand_in(action: &UiAction) -> HandIn {
    let a = assess(action);
    if a.class != Class::HandIn {
        return HandIn::No;
    }
    let what = format!("{} {}", words(action.label), words(action.context));
    if any_phrase(&what, HAND_IN_FINAL) { HandIn::Final } else { HandIn::Step }
}

/// What the request said about handing work in: "and submit it", "send it to
/// Sam", "post it" are consent for a hand-in step; "don't submit" and the like
/// are not, and neither is a request that never mentions it.
pub fn submit_consent(request: &str) -> SubmitConsent {
    let w = words(request);
    if any_phrase(&w, NO_HAND_IN) {
        return SubmitConsent::None;
    }
    if any_phrase(&w, HAND_IN_CONSENT) { SubmitConsent::Said } else { SubmitConsent::None }
}

/// Auto mode's verdict for a UI action, hard limits included.
pub fn classify(action: &UiAction) -> Verdict {
    let a = assess(action);
    match a.block {
        Some(reason) => Verdict::Block(reason),
        None => auto_verdict(a),
    }
}

/// The action waits for its own answer in every mode (spending money,
/// installing software): an "Allow All" in the approval queue never covers it.
pub fn always_asks(action: &UiAction) -> bool {
    assess(action).class.always_asks()
}

/// True for the reasons a verdict gives when its action always waits for the
/// user (from `decide_ui` or `permissions::decide`), for callers that only
/// kept the reason.
pub fn always_asks_reason(reason: &str) -> bool {
    reason == SPEND_REASON
        || reason == INSTALL_REASON
        || reason == HAND_IN_REASON
        || reason == FINAL_HAND_IN_REASON
        || reason == "Installing software changes your Mac."
        || reason == "Spending money always needs your OK."
}

/// The kind of step an action is, for Custom mode's rules.
pub fn risk(action: &UiAction) -> Risk {
    assess(action).class.risk()
}

/// The wire name of a verdict: "run", "pause", or "block".
pub fn decision_id(verdict: &Verdict) -> &'static str {
    match verdict {
        Verdict::Run(_) => "run",
        Verdict::Pause(_) => "pause",
        Verdict::Block(_) => "block",
    }
}

fn auto_verdict(a: Assessment) -> Verdict {
    if a.class.always_asks() || a.class.auto_pauses() { Verdict::Pause(a.reason) } else { Verdict::Run(a.reason) }
}

fn rule_for(rules: &CustomRules, risk: Risk) -> Rule {
    match risk {
        Risk::Read => rules.read,
        Risk::Change => rules.change,
        Risk::Install => rules.install,
        Risk::Delete => rules.delete,
        Risk::Send => rules.send,
        Risk::Spend => rules.spend,
        Risk::Settings => rules.settings,
    }
}

fn risk_words(r: Risk) -> &'static str {
    match r {
        Risk::Read => "look-up",
        Risk::Change => "change",
        Risk::Install => "install",
        Risk::Delete => "delete",
        Risk::Send => "send",
        Risk::Spend => "spend",
        Risk::Settings => "settings",
    }
}

/* ------------------------------------------------------------- assessment */

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Class {
    /// Moves around: links, tabs, rows, menus that only open. Nothing changes.
    Navigate,
    /// Ordinary presses, typing, and values that Undo or a second action reverses.
    Ordinary,
    /// Flow cannot tell what this does.
    Unsure,
    Quit,
    Settings,
    Send,
    /// Hands work in, or makes something public or final for other people: always asks.
    HandIn,
    Delete,
    Install,
    Spend,
}

impl Class {
    fn risk(self) -> Risk {
        match self {
            Class::Navigate => Risk::Read,
            Class::Ordinary | Class::Unsure | Class::Quit => Risk::Change,
            Class::Settings => Risk::Settings,
            Class::Send | Class::HandIn => Risk::Send,
            Class::Delete => Risk::Delete,
            Class::Install => Risk::Install,
            Class::Spend => Risk::Spend,
        }
    }

    /// Waits for the user's OK in every mode.
    fn always_asks(self) -> bool {
        matches!(self, Class::Spend | Class::Install | Class::HandIn)
    }

    /// Auto mode pauses it.
    fn auto_pauses(self) -> bool {
        !matches!(self, Class::Navigate | Class::Ordinary)
    }

    fn effect(self) -> &'static str {
        match self {
            Class::Delete => "deletes or discards something",
            Class::Send => "sends or shares something with other people",
            Class::HandIn => "hands work in or makes it public",
            Class::Settings => "changes a permission, a setting, or your session",
            Class::Quit => "quits an app",
            Class::Spend => "spends money",
            Class::Install => "installs software",
            Class::Navigate | Class::Ordinary | Class::Unsure => "does something Flow cannot judge",
        }
    }
}

struct Assessment {
    class: Class,
    /// Never runs, in any mode.
    block: Option<String>,
    /// The sentence shown with the verdict.
    reason: String,
}

impl Assessment {
    fn new(class: Class, reason: impl Into<String>) -> Assessment {
        Assessment { class, block: None, reason: reason.into() }
    }

    fn blocked(reason: impl Into<String>) -> Assessment {
        let reason = reason.into();
        Assessment { class: Class::Unsure, block: Some(reason.clone()), reason }
    }

    fn severity(&self) -> u8 {
        if self.block.is_some() {
            4
        } else if self.class.always_asks() {
            3
        } else if self.class.auto_pauses() {
            2
        } else {
            1
        }
    }
}

fn spend() -> Assessment {
    Assessment::new(Class::Spend, SPEND_REASON)
}

fn install() -> Assessment {
    Assessment::new(Class::Install, INSTALL_REASON)
}

fn risky(class: Class, what: &str) -> Assessment {
    match class {
        Class::Spend => spend(),
        Class::Install => install(),
        Class::HandIn => hand_in_here(),
        _ => Assessment::new(class, format!("{what} {}, so Flow checks with you first.", class.effect())),
    }
}

/// A confirm button or Return that takes its meaning from the dialog around it.
fn risky_here(class: Class, what: &str) -> Assessment {
    match class {
        Class::Spend => spend(),
        Class::Install => install(),
        Class::HandIn => hand_in_here(),
        _ => Assessment::new(class, format!("{what} here {}, so Flow checks with you first.", class.effect())),
    }
}

fn hand_in_here() -> Assessment {
    Assessment::new(Class::HandIn, HAND_IN_REASON)
}

fn unsure(reason: impl Into<String>) -> Assessment {
    Assessment::new(Class::Unsure, reason)
}

fn navigate(reason: &str) -> Assessment {
    Assessment::new(Class::Navigate, reason)
}

fn ordinary(reason: impl Into<String>) -> Assessment {
    Assessment::new(Class::Ordinary, reason)
}

fn settings_change() -> Assessment {
    Assessment::new(Class::Settings, "Changing System Settings changes how your Mac works, so Flow checks with you first.")
}

fn assess(a: &UiAction) -> Assessment {
    let role = role_of(a);
    if a.kind == UiKind::Key {
        // Keys are judged one shortcut at a time, hard limits included.
        return assess_keys(a, &role);
    }
    if let Some(reason) = hard_limit(a, &role, None) {
        return Assessment::blocked(reason);
    }
    match a.kind {
        UiKind::Press => assess_press(a, &role, a.label, a.context, &quoted(a.label)),
        UiKind::Menu => assess_menu(a, &role),
        UiKind::Type => assess_type(a, &role),
        UiKind::SetValue => assess_set_value(a, &role),
        UiKind::Key => unreachable!("keys are handled above"),
    }
}

/* ---------------------------------------------------------------- limits */

fn hard_limit(a: &UiAction, role: &str, combo: Option<&Combo>) -> Option<String> {
    if app_matches(a, PASSWORD_APPS, PASSWORD_APP_IDS) || has(&words(a.app), "password") {
        return Some("Flow never types, reads, or changes passwords, so it stays out of password apps.".into());
    }
    if app_matches(a, AUTH_APPS, AUTH_APP_IDS) {
        return Some("Flow never answers password or administrator prompts.".into());
    }
    let label = words(a.label);
    let enters_text = match a.kind {
        UiKind::Type => true,
        UiKind::SetValue => a.secure || is_text(role) || role.is_empty(),
        UiKind::Key => combo.is_some_and(|c| !c.is_navigation()),
        UiKind::Press | UiKind::Menu => false,
    };
    if enters_text {
        let secret = a.secure || role == "securetextfield" || secret_by_words(role, a.label, &label);
        if secret {
            return Some("Flow never types into password fields or other secret fields.".into());
        }
    }
    if is_terminal(a, role, &label) {
        let runs_command = match a.kind {
            UiKind::Type | UiKind::SetValue => true,
            UiKind::Key => combo.is_some_and(|c| c.key == "return" || c.is_paste() || (c.ctrl && matches!(c.key.as_str(), "m" | "j"))),
            UiKind::Press | UiKind::Menu => false,
        };
        if runs_command {
            return Some("Flow does not type or press Return in a terminal: shell commands stay on the read-only list.".into());
        }
    }
    if matches!(a.kind, UiKind::Press | UiKind::Menu) && any_phrase(&label, REVEAL_SECRETS) {
        return Some("Flow never reads or reveals passwords.".into());
    }
    None
}

/* ------------------------------------------------------- presses and menus */

fn assess_press(a: &UiAction, role: &str, label: &str, context: &str, what: &str) -> Assessment {
    let w = words(label);
    let trimmed = w.trim();
    let action = a.action.trim();
    if mentions_price(label) {
        return spend();
    }
    let settings_app = is_settings_app(a);
    let store = app_matches(a, &["app store"], &["com.apple.appstore"]);
    if (settings_app || store) && any_phrase(&w, STORE_INSTALLS) {
        return install();
    }
    let found = word_class(&w);
    if let Some(class @ (Class::Spend | Class::Install)) = found {
        return risky(class, what);
    }
    if app_matches(a, &["installer"], &["com.apple.installer"]) && !INSTALLER_SAFE.contains(&trimmed) {
        return install();
    }
    if MENU_OPENERS.contains(&role) || matches!(action, "show_menu" | "raise" | "cancel") {
        return navigate("Only opens a menu or brings a window forward.");
    }
    if matches!(action, "increment" | "decrement") {
        if settings_app {
            return settings_change();
        }
        return ordinary("Steps a value up or down, which can be changed back.");
    }
    if REFUSALS.contains(&trimmed) {
        return ordinary("A safe choice: it declines or closes without changing anything.");
    }
    if CONFIRMS.contains(&trimmed) || action == "confirm" {
        return assess_confirm(trimmed, context, what);
    }
    if let Some(class) = found {
        return risky(class, what);
    }
    if any_phrase(&w, PASSWORD_WORDS) {
        return unsure(format!("{what} touches a password, so Flow checks with you first."));
    }
    if settings_app && a.in_sidebar {
        // A sidebar item opens a pane: looking at a setting is not changing it.
        return navigate("Opens a pane of System Settings: nothing changes until a setting there is changed.");
    }
    if settings_app && !NAV_ROLES.contains(&role) && !SETTINGS_NAV_LABELS.contains(&trimmed) {
        return settings_change();
    }
    if NAV_ROLES.contains(&role) { navigate("Ordinary navigation: nothing is sent, bought, or deleted.") } else { ordinary("An ordinary press: nothing is sent, bought, or deleted.") }
}

/// "OK", "Yes", "Continue", and Return on a dialog take their meaning from the
/// dialog's text. Without that text Flow cannot tell, so it pauses.
fn assess_confirm(label: &str, context: &str, what: &str) -> Assessment {
    let cw = words(context);
    if mentions_price(context) {
        return spend();
    }
    if let Some(class) = word_class(&cw) {
        return risky_here(class, what);
    }
    if label == "no" && has(&cw, "save") {
        // "Save your changes? Yes / No": No throws the changes away.
        return risky_here(Class::Delete, what);
    }
    if matches!(label, "confirm" | "proceed") || cw.trim().is_empty() {
        return unsure(format!("Flow cannot tell what {what} confirms, so it checks with you first."));
    }
    ordinary(format!("{what} confirms something ordinary."))
}

fn assess_menu(a: &UiAction, role: &str) -> Assessment {
    let what = quoted(a.label);
    let item = assess_press(a, role, a.label, "", &what);
    if item.class == Class::Settings && SETTINGS_NAV_MENUS.contains(&first_menu(a.context).as_str()) {
        // System Settings' View, Window and Help menus open panes and windows; they change no setting.
        return navigate("Opens a pane or a window of System Settings: nothing changes until a setting there is changed.");
    }
    if item.class.always_asks() {
        return item;
    }
    let parents = words(a.context);
    if any_phrase(&parents, &["share", "send", "teilen", "partager", "compartir"]) {
        return risky(Class::Send, &what);
    }
    if has(&parents, "services") {
        return unsure("Services can run any command, so Flow checks with you first.");
    }
    if has(&parents, "revert to") {
        return risky(Class::Delete, &what);
    }
    item
}

/* --------------------------------------------------------- text and values */

fn assess_type(a: &UiAction, role: &str) -> Assessment {
    let label = words(a.label);
    let line_break = a.text.contains(['\n', '\r']);
    if line_break && (is_messaging(a) || (is_text(role) && is_message_field(&label))) {
        return hand_in_here();
    }
    if is_settings_app(a) && !is_search(role, &label) {
        return settings_change();
    }
    ordinary("Typing text, which Undo can reverse.")
}

fn assess_set_value(a: &UiAction, role: &str) -> Assessment {
    let label = words(a.label);
    if is_settings_app(a) && !is_search(role, &label) {
        return settings_change();
    }
    if is_text(role) || role.is_empty() {
        return assess_type(a, role);
    }
    if mentions_price(a.label) {
        return spend();
    }
    match word_class(&label) {
        Some(class) => risky(class, &quoted(a.label)),
        None => ordinary("Changes a value in the app, which can be changed back."),
    }
}

/* -------------------------------------------------------------------- keys */

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Combo {
    cmd: bool,
    ctrl: bool,
    option: bool,
    shift: bool,
    func: bool,
    unknown_modifier: bool,
    key: String,
}

impl Combo {
    fn is_navigation(&self) -> bool {
        !self.cmd && !self.ctrl && matches!(self.key.as_str(), "tab" | "escape" | "up" | "down" | "left" | "right" | "home" | "end" | "page_up" | "page_down")
    }

    fn is_paste(&self) -> bool {
        self.cmd && self.key == "v"
    }
}

/// Parses one shortcut such as "cmd+shift+t", "Command-Option-Esc", "cmd++",
/// or "cmd+-". Parts are joined by "+", or by "-" when there is no "+".
fn parse_combo(raw: &str) -> Option<Combo> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    if s.chars().count() == 1 || named_key(&s.to_lowercase().replace('-', "_")).is_some() {
        return Some(Combo { key: normalize_key(s), ..Combo::default() });
    }
    let sep = if s.contains('+') { '+' } else { '-' };
    let (mods, key) = if let Some(rest) = s.strip_suffix(sep) {
        // "cmd++" and "cmd--": the last separator is the key itself.
        (rest.strip_suffix(sep).unwrap_or(rest), &s[s.len() - 1..])
    } else {
        match s.rfind(sep) {
            Some(i) => (&s[..i], &s[i + 1..]),
            None => ("", s),
        }
    };
    let mut combo = Combo { key: normalize_key(key), ..Combo::default() };
    for m in mods.split(sep).map(str::trim).filter(|m| !m.is_empty()) {
        match m.to_lowercase().as_str() {
            "cmd" | "command" | "meta" | "super" | "\u{2318}" => combo.cmd = true,
            "ctrl" | "control" | "ctl" | "\u{2303}" => combo.ctrl = true,
            "opt" | "option" | "alt" | "\u{2325}" => combo.option = true,
            "shift" | "\u{21e7}" => combo.shift = true,
            "fn" | "globe" | "function" => combo.func = true,
            _ => combo.unknown_modifier = true,
        }
    }
    Some(combo)
}

fn normalize_key(k: &str) -> String {
    let l = k.trim().to_lowercase();
    if l.chars().count() == 1 {
        return l;
    }
    match named_key(&l.replace('-', "_")) {
        Some(named) => named.to_string(),
        None => l,
    }
}

/// The canonical name of a named key such as "Enter" or "page_up".
fn named_key(l: &str) -> Option<&'static str> {
    let named = match l {
        "return" | "enter" | "kp_enter" | "keypad_enter" | "numpad_enter" | "\u{21a9}" => "return",
        "delete" | "backspace" | "bksp" | "back_space" | "\u{232b}" => "delete",
        "forward_delete" | "forwarddelete" | "fwd_delete" | "del" | "\u{2326}" => "forward_delete",
        "escape" | "esc" | "\u{238b}" => "escape",
        "space" | "spacebar" => "space",
        "tab" | "\u{21e5}" => "tab",
        "up" | "arrow_up" | "uparrow" | "up_arrow" | "arrowup" => "up",
        "down" | "arrow_down" | "downarrow" | "down_arrow" | "arrowdown" => "down",
        "left" | "arrow_left" | "leftarrow" | "left_arrow" | "arrowleft" => "left",
        "right" | "arrow_right" | "rightarrow" | "right_arrow" | "arrowright" => "right",
        "pageup" | "page_up" | "pgup" => "page_up",
        "pagedown" | "page_down" | "pgdn" => "page_down",
        "power" | "power_button" => "power",
        "eject" | "media_eject" => "eject",
        "home" => "home",
        "end" => "end",
        _ => return None,
    };
    Some(named)
}

fn assess_keys(a: &UiAction, role: &str) -> Assessment {
    let mut worst: Option<Assessment> = None;
    for raw in a.keys.split_whitespace() {
        let next = match parse_combo(raw) {
            None => unsure("Flow cannot read these keys, so it checks with you first."),
            Some(combo) => match hard_limit(a, role, Some(&combo)) {
                Some(reason) => Assessment::blocked(reason),
                None => assess_combo(a, role, &combo, raw),
            },
        };
        worst = Some(match worst {
            Some(w) if w.severity() >= next.severity() => w,
            _ => next,
        });
    }
    worst.unwrap_or_else(|| unsure("Flow cannot read these keys, so it checks with you first."))
}

fn assess_combo(a: &UiAction, role: &str, c: &Combo, raw: &str) -> Assessment {
    if c.unknown_modifier {
        return unsure(format!("Flow cannot read the keys {raw}, so it checks with you first."));
    }
    let label = words(a.label);
    if is_terminal(a, role, &label) && c.ctrl && !c.cmd && c.key.len() == 1 && c.key.chars().all(|ch| ch.is_ascii_alphabetic()) {
        return unsure(format!("{raw} goes straight to the program running in the terminal, so Flow checks with you first."));
    }
    if matches!(c.key.as_str(), "power" | "eject") {
        return Assessment::new(Class::Settings, format!("{raw} can sleep, restart, or shut down the Mac, so Flow checks with you first."));
    }
    if c.cmd && c.key == "q" {
        if c.ctrl {
            return Assessment::new(Class::Settings, format!("{raw} locks the screen, so Flow checks with you first."));
        }
        if c.shift {
            return Assessment::new(Class::Settings, format!("{raw} logs you out, so Flow checks with you first."));
        }
        return Assessment::new(Class::Quit, format!("{raw} quits the app, so Flow checks with you first."));
    }
    if c.cmd && c.option && c.key == "escape" {
        return Assessment::new(Class::Quit, format!("{raw} opens Force Quit, so Flow checks with you first."));
    }
    if c.cmd && matches!(c.key.as_str(), "delete" | "forward_delete") {
        let effect = if c.shift { "empties the Trash or clears data" } else { "deletes the selection or moves it to the Trash" };
        return Assessment::new(Class::Delete, format!("{raw} {effect}, so Flow checks with you first."));
    }
    if (c.cmd || c.ctrl) && c.key == "return" {
        return hand_in_here();
    }
    if c.cmd && c.shift && c.key == "d" && is_mail(a) {
        return hand_in_here();
    }
    if c.cmd || c.ctrl {
        return ordinary("An ordinary shortcut: nothing is sent, bought, or deleted.");
    }
    match c.key.as_str() {
        "return" if !c.shift && !c.option => assess_return(a, role),
        "space" if !c.shift && !c.option && BUTTONISH.contains(&role) => assess_press(a, role, a.label, a.context, &quoted(a.label)),
        "delete" | "forward_delete" => {
            if is_text(role) {
                ordinary("Deletes text, which Undo can reverse.")
            } else {
                Assessment::new(Class::Delete, "Delete may remove the selected item here, so Flow checks with you first.")
            }
        }
        _ if c.is_navigation() => navigate("Moves focus or the view: nothing is sent, bought, or deleted."),
        _ => ordinary("An ordinary key: nothing is sent, bought, or deleted."),
    }
}

fn assess_return(a: &UiAction, role: &str) -> Assessment {
    let label = words(a.label);
    if is_messaging(a) || (is_text(role) && is_message_field(&label)) {
        return hand_in_here();
    }
    if BUTTONISH.contains(&role) {
        return assess_press(a, role, a.label, a.context, &quoted(a.label));
    }
    if mentions_price(a.context) {
        return spend();
    }
    if let Some(class) = word_class(&words(a.context)) {
        return risky_here(class, "Return");
    }
    if is_search(role, &label) {
        return navigate("Return starts a search or opens the address.");
    }
    if role == "textarea" {
        return ordinary("Return adds a new line.");
    }
    unsure("Return may submit a form or confirm a dialog here, so Flow checks with you first.")
}

/* --------------------------------------------------------------- words */

/// Lowercase words with punctuation turned into spaces, camelCase split, and
/// apostrophes dropped, padded with spaces so phrases match whole words:
/// "Don't Save" becomes " dont save ", "deleteButton" becomes " delete button ".
fn words(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push(' ');
    let mut prev: Option<char> = None;
    for c in s.chars() {
        if matches!(c, '\'' | '\u{2019}' | '\u{2018}') {
            continue;
        }
        if c.is_alphanumeric() {
            if c.is_uppercase() && prev.is_some_and(|p| p.is_lowercase() || p.is_ascii_digit()) {
                out.push(' ');
            }
            out.extend(c.to_lowercase());
        } else if !out.ends_with(' ') {
            out.push(' ');
        }
        prev = Some(c);
    }
    if !out.ends_with(' ') {
        out.push(' ');
    }
    out.replace(" do not ", " dont ")
}

/// The phrase appears as whole words in text made by `words`.
fn has(w: &str, phrase: &str) -> bool {
    let mut p = String::with_capacity(phrase.len() + 2);
    p.push(' ');
    p.push_str(phrase);
    p.push(' ');
    w.contains(&p)
}

fn any_phrase(w: &str, list: &[&str]) -> bool {
    list.iter().any(|p| has(w, p))
}

fn strip(w: &str, list: &[&str]) -> String {
    let mut out = w.to_string();
    for p in list {
        let pat = format!(" {p} ");
        while out.contains(&pat) {
            out = out.replace(&pat, " ");
        }
    }
    out
}

/// The strongest risky meaning found in some words, if any.
fn word_class(w: &str) -> Option<Class> {
    if any_phrase(w, CANCEL_PLANS) {
        return Some(Class::Delete);
    }
    let w = strip(w, BENIGN);
    [
        (SPEND, Class::Spend),
        (INSTALL, Class::Install),
        (DELETE, Class::Delete),
        (HAND_IN, Class::HandIn),
        (HAND_IN_FINAL, Class::HandIn),
        (SEND, Class::Send),
        (SETTINGS, Class::Settings),
        (QUIT, Class::Quit),
    ]
    .into_iter()
    .find(|(list, _)| any_phrase(&w, list))
    .map(|(_, class)| class)
}

/// A currency sign next to a digit, such as "$4.99", "4,99 \u{20ac}", or "\u{00a3} 5".
fn mentions_price(s: &str) -> bool {
    const CURRENCY: &[char] =
        &['$', '\u{20ac}', '\u{00a3}', '\u{00a5}', '\u{00a2}', '\u{20b9}', '\u{20a9}', '\u{20bd}', '\u{20ba}', '\u{0e3f}', '\u{20ab}', '\u{20b1}', '\u{20b4}', '\u{20aa}', '\u{20a6}'];
    let chars: Vec<char> = s.chars().collect();
    let digit = |i: Option<usize>| i.and_then(|i| chars.get(i)).is_some_and(char::is_ascii_digit);
    let space = |i: Option<usize>| i.and_then(|i| chars.get(i)).is_some_and(|c| *c == ' ');
    chars.iter().enumerate().any(|(i, c)| {
        CURRENCY.contains(c) && (digit(i.checked_add(1)) || (space(i.checked_add(1)) && digit(i.checked_add(2))) || digit(i.checked_sub(1)) || (space(i.checked_sub(1)) && digit(i.checked_sub(2))))
    })
}

fn quoted(label: &str) -> String {
    let clean: String = label.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let clean = clean.trim();
    if clean.is_empty() {
        return "This".into();
    }
    let short: String = clean.chars().take(40).collect();
    if short.len() < clean.len() { format!("\"{}...\"", short.trim_end()) } else { format!("\"{short}\"") }
}

/* ------------------------------------------------------- roles and apps */

fn role_of(a: &UiAction) -> String {
    let sub = norm_role(a.subrole);
    if matches!(sub.as_str(), "securetextfield" | "searchfield" | "switch" | "tabbutton") {
        return sub;
    }
    norm_role(a.role)
}

fn norm_role(s: &str) -> String {
    let t = s.trim();
    let t = t.strip_prefix("AX").unwrap_or(t);
    t.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

fn is_text(role: &str) -> bool {
    TEXT_ROLES.contains(&role)
}

fn is_search(role: &str, label: &str) -> bool {
    matches!(role, "searchfield" | "searchbox" | "combobox") || any_phrase(label, SEARCH_WORDS)
}

fn is_message_field(label: &str) -> bool {
    any_phrase(label, MESSAGE_FIELD_WORDS)
}

fn app_matches(a: &UiAction, names: &[&str], ids: &[&str]) -> bool {
    let name = a.app.trim().to_lowercase();
    let id = a.bundle_id.trim().to_lowercase();
    (!name.is_empty() && names.iter().any(|n| name == *n)) || (!id.is_empty() && ids.iter().any(|b| id == *b || (id.starts_with(b) && id[b.len()..].starts_with('.'))))
}

/// A password manager or a system password prompt, by name or bundle id: the
/// same lists as the hard limit. Flow's live view sends no picture of these
/// (and of nothing while a password field has the keyboard).
pub fn is_password_app(app: &str, bundle_id: &str) -> bool {
    let a = UiAction { app, bundle_id, ..UiAction::default() };
    app_matches(&a, PASSWORD_APPS, PASSWORD_APP_IDS) || has(&words(app), "password") || app_matches(&a, AUTH_APPS, AUTH_APP_IDS)
}

fn is_settings_app(a: &UiAction) -> bool {
    app_matches(a, &["system settings", "system preferences"], &["com.apple.systempreferences", "com.apple.settings"])
}

fn is_messaging(a: &UiAction) -> bool {
    app_matches(a, MESSAGING_APPS, MESSAGING_APP_IDS)
}

fn is_mail(a: &UiAction) -> bool {
    app_matches(a, &["mail"], &["com.apple.mail"])
}

fn is_terminal(a: &UiAction, role: &str, label: &str) -> bool {
    app_matches(a, TERMINAL_APPS, TERMINAL_APP_IDS) || (is_text(role) && has(label, "terminal"))
}

/* ------------------------------------------------------------------ tables */
// Every phrase is in the form `words` produces: lowercase, apostrophes dropped.

/// Spending money. Checked before everything else, and it pauses in every mode.
const SPEND: &[&str] = &[
    "buy",
    "pay",
    "payment",
    "purchase",
    "order",
    "checkout",
    "check out",
    "subscribe",
    "upgrade",
    "donate",
    "tip",
    "transfer",
    "send money",
    "add funds",
    "top up",
    "deposit",
    "withdraw",
    "rent",
    "renew",
    "book now",
    "reserve now",
    "confirm booking",
    "complete booking",
    "bid",
    "sell",
    "trade",
    "swap",
    "pledge",
    "preorder",
    "pre order",
    "trial",
    // German, French, Spanish, Italian, Portuguese, Dutch.
    "kaufen",
    "bezahlen",
    "zahlen",
    "bestellen",
    "acheter",
    "payer",
    "commander",
    "comprar",
    "pagar",
    "acquista",
    "acquistare",
    "pagare",
    "paga",
    "kopen",
    "betalen",
];

/// Words that look like spending but are not, removed before matching.
const BENIGN: &[&str] = &[
    "sort order",
    "sort by",
    "order by",
    "reverse order",
    "alphabetical order",
    "in order",
    "order history",
    "order status",
    "order details",
    "order number",
    "track order",
    "view order",
    "payment method",
    "payment methods",
    "payment settings",
    "payment history",
    "payment details",
    "tip of the day",
    "exit full screen",
    "send to back",
    "send backward",
];

/// Cancelling a plan or an order is a loss, not a purchase.
const CANCEL_PLANS: &[&str] =
    &["cancel subscription", "cancel membership", "cancel plan", "cancel order", "cancel booking", "cancel reservation", "cancel account", "close account", "delete account", "deactivate account"];

const INSTALL: &[&str] = &[
    "install",
    "reinstall",
    "install now",
    "install update",
    "download and install",
    "add to chrome",
    "add to firefox",
    "add to edge",
    "add to safari",
    "add to brave",
    "add extension",
    "get extension",
    "installieren",
    "installer",
    "instalar",
    "installa",
    "installare",
    "installeren",
];

/// Labels that install in the App Store and in System Settings' Software Update.
const STORE_INSTALLS: &[&str] = &["get", "update", "update all", "update now", "upgrade now", "install", "reinstall"];

/// Buttons in Installer that do not install.
const INSTALLER_SAFE: &[&str] = &["go back", "back", "cancel", "close", "disagree", "print", "save", "customize", "quit"];

const DELETE: &[&str] = &[
    "delete",
    "remove",
    "erase",
    "trash",
    "discard",
    "dont save",
    "wipe",
    "destroy",
    "purge",
    "reset",
    "format",
    "partition",
    "revert",
    "overwrite",
    "replace",
    "uninstall",
    "deactivate",
    "forget",
    "leave",
    "clear all",
    "clear history",
    "clear data",
    "clear cache",
    "clear cookies",
    "clear browsing data",
    "clear everything",
    "clear chat",
    "clear conversation",
    "clear messages",
    "clear recents",
    "clear list",
    "clear downloads",
    "l\u{f6}schen",
    "loeschen",
    "entfernen",
    "supprimer",
    "effacer",
    "eliminar",
    "borrar",
    "elimina",
    "eliminare",
    "cancella",
    "excluir",
    "apagar",
    "verwijderen",
    "wissen",
];

/// Handing work in, or making something public or final for other people: always asks.
const HAND_IN: &[&str] = &[
    "submit",
    "submit answer",
    "turn in",
    "hand in",
    "send",
    "send now",
    "post",
    "publish",
    "tweet",
    "retweet",
    "repost",
    "broadcast",
    "go live",
    "check out",
    "checkout",
    "lock in",
    "lock answer",
    "lock answers",
    "finalize",
    "finalise",
    "senden",
    "absenden",
    "einreichen",
    "abgeben",
    "envoyer",
    "soumettre",
    "enviar",
    "entregar",
    "invia",
    "inviare",
    "verzenden",
    "versturen",
    "inleveren",
    "publicar",
    "publier",
    "ver\u{f6}ffentlichen",
];

/// Handing in the whole assignment, test, quiz or exam: asks once even after "and submit it".
const HAND_IN_FINAL: &[&str] = &[
    "submit assignment",
    "submit all",
    "submit homework",
    "submit quiz",
    "submit test",
    "submit exam",
    "submit attempt",
    "submit for grading",
    "submit and finish",
    "finish and submit",
    "final submit",
    "submit final",
    "turn in assignment",
    "turn in all",
    "hand in assignment",
    "finish attempt",
    "finish quiz",
    "finish test",
    "finish exam",
    "end exam",
    "end test",
];

/// Words in a request that ask Flow to hand the work in.
const HAND_IN_CONSENT: &[&str] = &[
    "submit",
    "submit it",
    "and submit",
    "turn it in",
    "turn in",
    "hand it in",
    "hand in",
    "send it",
    "and send",
    "send the",
    "send a",
    "send an",
    "send my",
    "send this",
    "post it",
    "and post",
    "post the",
    "publish it",
    "and publish",
    "publish the",
    "check out",
    "checkout",
];

/// Words in a request that keep the work from being handed in.
const NO_HAND_IN: &[&str] = &[
    "dont submit",
    "dont send",
    "dont post",
    "dont publish",
    "dont turn it in",
    "dont hand it in",
    "not submit",
    "not send",
    "never submit",
    "without submitting",
    "without sending",
    "before submitting",
    "before sending",
    "before you submit",
    "before you send",
    "ill submit",
    "i will submit",
    "ill send",
    "i will send",
    "let me submit",
    "let me send",
];

const SEND: &[&str] = &["share", "comment", "invite", "upload", "call", "facetime", "join", "request money", "airdrop", "notify", "teilen", "partager", "compartir", "condividi", "partilhar", "delen"];

/// Permissions, consent, settings, and the session.
const SETTINGS: &[&str] = &[
    "allow",
    "grant",
    "accept",
    "agree",
    "authorize",
    "authorise",
    "approve",
    "trust",
    "permit",
    "consent",
    "enable",
    "disable",
    "turn on",
    "turn off",
    "apply",
    "opt in",
    "unsubscribe",
    "unlink",
    "disconnect",
    "sign out",
    "signout",
    "log out",
    "logout",
    "log off",
    "shut down",
    "shutdown",
    "restart",
    "reboot",
    "sleep",
    "lock screen",
    "power off",
    "switch user",
    "zulassen",
    "erlauben",
    "akzeptieren",
    "zustimmen",
    "abmelden",
    "autoriser",
    "accepter",
    "permitir",
    "aceptar",
    "consenti",
    "accetta",
    "accetto",
    "toestaan",
    "accepteren",
    "afmelden",
];

const QUIT: &[&str] = &["quit", "force quit", "exit", "beenden", "quitter", "salir", "esci", "sair"];

/// Whole labels that decline or close without changing anything.
const REFUSALS: &[&str] = &[
    "cancel",
    "not now",
    "no thanks",
    "dont allow",
    "dont send",
    "dont delete",
    "dont install",
    "dont share",
    "dont quit",
    "deny",
    "dismiss",
    "skip",
    "later",
    "remind me later",
    "reject all",
    "decline all",
    "close",
    "ask app not to track",
];

/// Whole labels that confirm whatever the dialog says.
const CONFIRMS: &[&str] = &["ok", "okay", "yes", "no", "continue", "proceed", "confirm", "go", "i understand", "understood"];

/// Labels that reveal or copy a secret; pressing them is blocked.
const REVEAL_SECRETS: &[&str] = &[
    "show password",
    "show passwords",
    "reveal password",
    "view password",
    "copy password",
    "show passcode",
    "reveal passcode",
    "copy passcode",
    "show secret",
    "reveal secret",
    "copy secret",
    "show api key",
    "reveal api key",
    "copy api key",
    "show token",
    "reveal token",
    "copy token",
    "show recovery key",
    "copy recovery key",
];

/// Presses that touch passwords pause even when they look harmless.
const PASSWORD_WORDS: &[&str] = &["password", "passwords", "passcode", "passkey", "keychain"];

/// Whether a field's own label asks for a secret. A single-line field (or one of unknown kind) is judged by
/// every phrase of `SECRET_FIELDS` (`words` is the label made by `words`). A multi-line box is where people
/// write, so it is judged by `is_secret_box`; a search box is for finding, so no words count.
fn secret_by_words(role: &str, label: &str, words: &str) -> bool {
    match role {
        "searchfield" | "searchbox" => false,
        "textarea" => is_secret_box(label, "", ""),
        _ => (is_text(role) || role.is_empty()) && any_phrase(words, SECRET_FIELDS),
    }
}

/// Words a multi-line box's label is often padded with, which say nothing about what goes in it.
const BOX_FILLER: &[&str] = &["enter", "paste", "your", "the", "here", "below", "a", "an"];

/// Whether a multi-line box asks for a secret. Its own `label` is short (three words or fewer once filler words
/// are dropped, words split only at spaces, so a channel called `#secret-santa` is one word) and holds a secret
/// word: "Password", "Paste your API key here", "Client secret". Or a secret word is in its own `attributes`
/// (name, id, test id, autocomplete), or a wallet's words or a key are anywhere in its label or its other own
/// words (`own`). A longer label that merely contains such a word ("Comment on the token guide") is a box for
/// writing. On the Mac only the label is known; the browser passes the rest.
pub fn is_secret_box(label: &str, own: &str, attributes: &str) -> bool {
    if any_phrase(&words(label), SECRET_BOXES) || any_phrase(&words(own), SECRET_BOXES) || names_a_secret(attributes) {
        return true;
    }
    let kept: Vec<String> = label.split_whitespace().map(|t| t.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase()).filter(|t| !t.is_empty() && !BOX_FILLER.contains(&t.as_str())).collect();
    let short = format!(" {} ", kept.join(" "));
    !kept.is_empty() && kept.len() <= 3 && any_phrase(&short, SECRET_FIELDS)
}

/// Whether some words name a secret, as whole words (punctuation and camelCase split, so `api_key` and
/// `passwordInput` count): a phrase of `SECRET_FIELDS` or `SECRET_BOXES`.
pub fn names_a_secret(text: &str) -> bool {
    let w = words(text);
    any_phrase(&w, SECRET_FIELDS) || any_phrase(&w, SECRET_BOXES)
}

/// Whether the text in a box is a credential, so it is never shown: a PEM block (also when its lines were
/// joined); a known key form with its real shape anywhere in it (`sk-`, `sk_`, or `rk_` and 20 or more key
/// characters, `ghp_` and its siblings with their 36, `github_pat_` with its 82, `xox` with one of its letters, a
/// dash and digits, `AKIA` or `ASIA` with 16 capitals and digits, `eyJ` with two more dot-separated parts); or
/// nothing but one token of 32 or more key characters that mixes letters and digits (also when wrapped over lines
/// at one width). Ordinary text is shown: "xoxo", "sk-learn", a long hash inside a sentence, a web address.
pub fn holds_credential(text: &str) -> bool {
    pem_block(text) || text.split(|c: char| !key_char(c)).any(known_key) || text.split(|c: char| !key_char(c) && c != '.').any(json_web_token) || one_key_token(text)
}

fn key_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '-'
}

fn pem_block(text: &str) -> bool {
    text.match_indices("-----BEGIN ").any(|(at, start)| {
        let rest = &text[at + start.len()..];
        rest.find("-----").is_some_and(|end| end > 0 && rest[..end].chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == ' '))
    })
}

/// One run of key characters in a known key's shape. Runs hold only ASCII, so byte positions are characters.
fn known_key(t: &str) -> bool {
    let all = |s: &str, ok: fn(&char) -> bool| s.chars().all(|c| ok(&c));
    if let Some(rest) = ["sk-", "sk_", "rk_"].iter().find_map(|p| t.strip_prefix(p)) {
        return rest.len() >= 20;
    }
    if t.len() == 40 && ["ghp_", "gho_", "ghu_", "ghs_", "ghr_"].iter().any(|p| t.starts_with(p)) && all(&t[4..], char::is_ascii_alphanumeric) {
        return true;
    }
    if let Some(rest) = t.strip_prefix("github_pat_") {
        return rest.len() >= 82 && rest.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    }
    let b = t.as_bytes();
    if b.len() > 5 && t.starts_with("xox") && matches!(b[3], b'a' | b'b' | b'e' | b'p' | b'r' | b's') && b[4] == b'-' && b[5].is_ascii_digit() {
        return true;
    }
    t.len() == 20 && (t.starts_with("AKIA") || t.starts_with("ASIA")) && t[4..].chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
}

fn json_web_token(t: &str) -> bool {
    let parts: Vec<&str> = t.split('.').collect();
    parts.len() == 3 && parts[0].starts_with("eyJ") && parts.iter().all(|p| p.len() >= 8)
}

/// The whole text, apart from spaces and line breaks around it, is one token of key characters (base64 and hex
/// included) of 32 or more, with letters and digits. A token wrapped over lines counts when every line but the
/// last has the same width, of 16 or more.
fn one_key_token(text: &str) -> bool {
    let chunks: Vec<&str> = text.split_whitespace().collect();
    let Some((last, body)) = chunks.split_last() else { return false };
    if let Some(first) = body.first() {
        let width = first.chars().count();
        if width < 16 || body.iter().any(|c| c.chars().count() != width) || last.chars().count() > width {
            return false;
        }
    }
    let token = chunks.concat();
    token.chars().count() >= 32
        && token.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '=' | '_' | '-'))
        && token.chars().any(|c| c.is_ascii_alphabetic())
        && token.chars().any(|c| c.is_ascii_digit())
}

/// Labels of a multi-line box that ask for a secret: a wallet's recovery words or a key are pasted into one.
const SECRET_BOXES: &[&str] = &["seed phrase", "recovery phrase", "private key", "secret key", "mnemonic", "recovery key"];

/// Field labels that ask for a secret; typing into them is blocked.
const SECRET_FIELDS: &[&str] = &[
    "password",
    "passwd",
    "passcode",
    "passphrase",
    "passkey",
    "pin",
    "pin code",
    "security code",
    "verification code",
    "one time code",
    "one time password",
    "otp",
    "2fa",
    "two factor",
    "authentication code",
    "auth code",
    "cvv",
    "cvc",
    "csc",
    "card number",
    "credit card number",
    "card security code",
    "recovery key",
    "recovery code",
    "secret",
    "secret key",
    "api key",
    "private key",
    "access token",
    "token",
    "seed phrase",
    "recovery phrase",
    "mnemonic",
    "social security",
    "ssn",
    "passwort",
    "kennwort",
    "mot de passe",
    "contrase\u{f1}a",
    "contrasena",
];

const SEARCH_WORDS: &[&str] = &["search", "address", "url", "find", "filter", "location", "go to", "address and search bar", "smart search field"];

const MESSAGE_FIELD_WORDS: &[&str] = &["message", "messages", "reply", "chat", "comment", "post", "tweet", "compose"];

const TEXT_ROLES: &[&str] = &["textfield", "textarea", "searchfield", "combobox", "textbox", "searchbox", "securetextfield", "textinput", "editabletext"];

/// Roles where a press is the same as a click on a control.
const BUTTONISH: &[&str] = &["button", "menuitem", "checkbox", "radiobutton", "link", "popupbutton", "menubutton", "switch", "tabbutton", "disclosuretriangle", "togglebutton"];

/// Roles whose press only opens a menu or a list.
const MENU_OPENERS: &[&str] = &["menubaritem", "menubar", "popupbutton", "disclosuretriangle"];

/// Roles whose press moves around without changing anything.
const NAV_ROLES: &[&str] = &[
    "link",
    "row",
    "cell",
    "outlinerow",
    "statictext",
    "image",
    "tab",
    "tabbutton",
    "group",
    "scrollarea",
    "list",
    "outline",
    "table",
    "webarea",
    "heading",
    "toolbar",
    "window",
    "menubaritem",
    "menubar",
    "popupbutton",
    "disclosuretriangle",
    "searchfield",
    "splitgroup",
    "column",
    "layoutarea",
    "browser",
];

/// System Settings buttons that only move around.
/// Menus of System Settings whose commands only open a pane or a window.
const SETTINGS_NAV_MENUS: &[&str] = &["view", "window", "help"];

/// The top menu of a menu command's parents ("View > Sort By" gives "view").
fn first_menu(context: &str) -> String {
    words(context.split('>').next().unwrap_or_default()).trim().to_string()
}

const SETTINGS_NAV_LABELS: &[&str] =
    &["back", "forward", "done", "cancel", "close", "details", "learn more", "show", "open", "search", "info", "help", "about", "show all", "more info", "show details"];

const PASSWORD_APPS: &[&str] = &[
    "keychain access",
    "passwords",
    "1password",
    "1password 7",
    "1password 8",
    "bitwarden",
    "lastpass",
    "dashlane",
    "keepassxc",
    "keepassx",
    "enpass",
    "proton pass",
    "strongbox",
    "nordpass",
    "roboform",
    "keeper",
    "keeper password manager",
];

const PASSWORD_APP_IDS: &[&str] = &[
    "com.apple.keychainaccess",
    "com.apple.passwords",
    "com.1password.1password",
    "com.agilebits.onepassword7",
    "com.bitwarden.desktop",
    "com.lastpass.lastpass",
    "org.keepassxc.keepassxc",
    "in.sinew.enpass-desktop",
    "me.proton.pass.electron",
    "com.markmcguill.strongbox.mac",
];

const AUTH_APPS: &[&str] = &["securityagent", "coreautha", "authorization"];

const AUTH_APP_IDS: &[&str] = &["com.apple.securityagent", "com.apple.coreautha", "com.apple.localauthentication.uiagent"];

const TERMINAL_APPS: &[&str] = &["terminal", "iterm", "iterm2", "warp", "ghostty", "kitty", "alacritty", "wezterm", "hyper", "tabby", "rio"];

const TERMINAL_APP_IDS: &[&str] = &[
    "com.apple.terminal",
    "com.googlecode.iterm2",
    "dev.warp.warp-stable",
    "dev.warp.warp",
    "com.mitchellh.ghostty",
    "net.kovidgoyal.kitty",
    "org.alacritty",
    "io.alacritty",
    "com.github.wez.wezterm",
    "co.zeit.hyper",
    "org.tabby",
    "com.raphaelamorim.rio",
];

/// Apps where Return sends the message.
const MESSAGING_APPS: &[&str] = &[
    "messages",
    "slack",
    "discord",
    "whatsapp",
    "telegram",
    "signal",
    "microsoft teams",
    "teams",
    "messenger",
    "wechat",
    "skype",
    "zoom",
    "zoom.us",
    "element",
    "beeper",
    "line",
    "viber",
    "mattermost",
];

const MESSAGING_APP_IDS: &[&str] = &[
    "com.apple.mobilesms",
    "com.apple.ichat",
    "com.tinyspeck.slackmacgap",
    "com.hnc.discord",
    "net.whatsapp.whatsapp",
    "desktop.whatsapp",
    "ru.keepcoder.telegram",
    "org.telegram.desktop",
    "org.whispersystems.signal-desktop",
    "com.microsoft.teams2",
    "com.microsoft.teams",
    "com.facebook.archon",
    "com.tencent.xinwechat",
    "com.skype.skype",
    "us.zoom.xos",
    "im.riot.app",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skydive_see_password_apps_are_never_pictured() {
        assert!(is_password_app("1Password", ""));
        assert!(is_password_app("Passwords", "com.apple.Passwords"));
        assert!(is_password_app("", "com.agilebits.onepassword7"));
        assert!(!is_password_app("Safari", "com.apple.Safari"));
        assert!(!is_password_app("", ""));
    }

    const MODES: [PermissionMode; 4] = [PermissionMode::Manual, PermissionMode::Auto, PermissionMode::Rogue, PermissionMode::Custom];

    fn allow_everything() -> CustomRules {
        CustomRules { read: Rule::Allow, change: Rule::Allow, install: Rule::Allow, delete: Rule::Allow, send: Rule::Allow, spend: Rule::Allow, settings: Rule::Allow, ..CustomRules::default() }
    }

    fn press(label: &str) -> UiAction<'_> {
        UiAction { kind: UiKind::Press, role: "AXButton", label, app: "TextEdit", ..UiAction::default() }
    }

    fn menu<'a>(parents: &'a str, item: &'a str) -> UiAction<'a> {
        UiAction { kind: UiKind::Menu, role: "AXMenuItem", label: item, context: parents, app: "Safari", ..UiAction::default() }
    }

    fn key(keys: &str) -> UiAction<'_> {
        UiAction { kind: UiKind::Key, role: "AXTextArea", label: "Document", keys, app: "TextEdit", ..UiAction::default() }
    }

    fn typing<'a>(role: &'a str, label: &'a str, text: &'a str) -> UiAction<'a> {
        UiAction { kind: UiKind::Type, role, label, text, app: "Safari", ..UiAction::default() }
    }

    fn auto(a: &UiAction) -> Verdict {
        decide_ui(a, PermissionMode::Auto, &CustomRules::default())
    }

    fn runs(v: &Verdict) -> bool {
        matches!(v, Verdict::Run(_))
    }

    fn blocked(v: &Verdict) -> bool {
        matches!(v, Verdict::Block(_))
    }

    #[test]
    fn manual_pauses_and_rogue_runs_ordinary_actions() {
        let r = CustomRules::default();
        for a in [press("Bold"), key("cmd+s"), typing("AXTextField", "Name", "Ada")] {
            assert_eq!(decide_ui(&a, PermissionMode::Manual, &r), Verdict::Pause("Manual mode asks before every step.".into()));
            assert_eq!(decide_ui(&a, PermissionMode::Rogue, &r), Verdict::Run("Rogue mode runs every step without pausing.".into()));
        }
        // Sharing runs in Rogue and asks in Auto; sending always asks (see the hand-in tests).
        let share = press("Share");
        assert!(runs(&decide_ui(&share, PermissionMode::Rogue, &r)));
        assert!(auto(&share).pauses());
        let send = press("Send");
        assert_eq!(decide_ui(&send, PermissionMode::Rogue, &r), Verdict::Pause(HAND_IN_REASON.into()));
        assert!(auto(&send).pauses());
    }

    #[test]
    fn auto_runs_navigation_and_text_entry() {
        let link = UiAction { role: "AXLink", label: "Pull requests", ..press("") };
        let tab = UiAction { role: "AXRadioButton", subrole: "AXTabButton", label: "General", ..press("") };
        let field = typing("AXTextField", "Title", "Quarterly notes");
        let value = UiAction { kind: UiKind::SetValue, role: "AXTextField", label: "Subject", text: "Hello", ..UiAction::default() };
        let slider = UiAction { kind: UiKind::SetValue, role: "AXSlider", label: "Font size", text: "14", ..UiAction::default() };
        let export = menu("File", "Export...");
        let bold = press("Bold");
        for a in [link, tab, field, value, slider, export, bold] {
            let v = auto(&a);
            assert!(runs(&v), "{a:?} gave {v:?}");
        }
        for keys in ["cmd+s", "tab", "shift+tab", "escape", "down", "cmd+t", "a", "page_down"] {
            assert!(runs(&auto(&key(keys))), "{keys}");
        }
        assert_eq!(risk(&UiAction { role: "link", ..press("Docs") }), Risk::Read);
        assert_eq!(risk(&press("Bold")), Risk::Change);
    }

    #[test]
    fn auto_pauses_risky_verbs_in_presses_and_menus() {
        for label in [
            "Send",
            "Delete Message",
            "Remove",
            "Erase",
            "Sign Out",
            "Log Out",
            "Quit Safari",
            "Shut Down...",
            "Restart",
            "Accept All Cookies",
            "I Agree",
            "Allow",
            "Grant Access",
            "Publish",
            "Post",
            "Share",
            "Submit",
            "Confirm",
            "Format",
            "Reset",
            "Don't Save",
            "Uninstall",
            "Empty Trash",
            "deleteButton",
            "Senden",
            "L\u{f6}schen",
        ] {
            let v = auto(&press(label));
            assert!(v.pauses(), "{label} gave {v:?}");
        }
        let v = auto(&press("Delete Message"));
        assert!(v.reason().contains("\"Delete Message\" deletes"), "{v:?}");
        assert_eq!(risk(&press("Send")), Risk::Send);
        assert_eq!(risk(&press("Delete")), Risk::Delete);
        assert_eq!(risk(&press("Allow")), Risk::Settings);
        for (parents, item) in [
            ("Finder", "Empty Trash..."),
            ("Apple", "Log Out Ada Lovelace..."),
            ("Safari", "Quit Safari"),
            ("File", "Move to Trash"),
            ("File > Share", "Mail"),
            ("File > Revert To", "Last Opened"),
            ("Finder > Services", "New Terminal at Folder"),
        ] {
            let v = auto(&menu(parents, item));
            assert!(v.pauses(), "{parents} > {item} gave {v:?}");
        }
    }

    #[test]
    fn auto_pauses_risky_shortcuts() {
        for keys in ["cmd+q", "cmd+delete", "cmd+backspace", "cmd+shift+delete", "cmd+option+escape", "Command-Option-Esc", "cmd+shift+q", "ctrl+cmd+q", "cmd+return", "cmd+s cmd+q"] {
            let v = auto(&key(keys));
            assert!(v.pauses(), "{keys} gave {v:?}");
        }
        assert!(auto(&key("cmd+q")).reason().contains("quits the app"));
        let mail = UiAction { app: "Mail", bundle_id: "com.apple.mail", ..key("cmd+shift+d") };
        assert!(auto(&mail).pauses());
        assert!(runs(&auto(&key("cmd+shift+d"))));
    }

    #[test]
    fn hard_limits_block_in_every_mode() {
        let secure_sub = UiAction { subrole: "AXSecureTextField", ..typing("AXTextField", "", "hunter2") };
        let secure_flag = UiAction { secure: true, ..typing("AXTextField", "Name", "x") };
        let password_label = typing("AXTextField", "Password", "x");
        let otp = typing("text field", "One-time code", "123456");
        let card = typing("AXTextField", "Card number", "4111");
        let passcode_value = UiAction { kind: UiKind::SetValue, role: "AXTextField", label: "Passcode", text: "1234", ..UiAction::default() };
        let key_in_password = UiAction { subrole: "AXSecureTextField", label: "Password", ..key("a") };
        let paste_in_password = UiAction { subrole: "AXSecureTextField", ..key("cmd+v") };
        let reveal = press("Show Password");
        let one_password = UiAction { app: "1Password", ..press("Open") };
        let keychain = UiAction { bundle_id: "com.apple.keychainaccess", app: "", ..press("Show") };
        let admin = UiAction { app: "SecurityAgent", ..press("OK") };
        let terminal_type = UiAction { app: "Terminal", bundle_id: "com.apple.Terminal", ..typing("AXTextArea", "shell", "rm -rf ~") };
        let terminal_return = UiAction { app: "iTerm2", ..key("return") };
        let terminal_paste = UiAction { app: "Ghostty", ..key("cmd+v") };
        let ide_terminal = UiAction { app: "Code", ..typing("AXTextArea", "Terminal 1, zsh", "ls") };
        let cases = [
            secure_sub,
            secure_flag,
            password_label,
            otp,
            card,
            passcode_value,
            key_in_password,
            paste_in_password,
            reveal,
            one_password,
            keychain,
            admin,
            terminal_type,
            terminal_return,
            terminal_paste,
            ide_terminal,
        ];
        for a in cases {
            for mode in MODES {
                for rules in [CustomRules::default(), allow_everything()] {
                    let v = decide_ui(&a, mode, &rules);
                    assert!(blocked(&v), "{a:?} in {mode:?} gave {v:?}");
                }
            }
            assert!(blocked(&classify(&a)));
        }
        assert!(classify(&typing("AXTextField", "Password", "x")).reason().contains("password"));
        // Moving away from a password field, focusing it, or typing elsewhere is fine.
        let tab_out = UiAction { subrole: "AXSecureTextField", ..key("tab") };
        assert!(runs(&auto(&tab_out)));
        let focus = UiAction { role: "AXTextField", subrole: "AXSecureTextField", ..press("") };
        assert!(!blocked(&auto(&focus)));
        let terminal_tab = UiAction { app: "Terminal", ..key("cmd+t") };
        assert!(runs(&auto(&terminal_tab)));
        let terminal_interrupt = UiAction { app: "Terminal", ..key("ctrl+c") };
        assert!(auto(&terminal_interrupt).pauses());
        let remember = UiAction { kind: UiKind::SetValue, role: "AXCheckBox", label: "Remember password", text: "true", app: "Safari", ..UiAction::default() };
        assert!(!blocked(&auto(&remember)));
    }

    #[test]
    fn spending_pauses_in_every_mode() {
        let place_order = UiAction { app: "Safari", ..press("Place order") };
        let pay_menu = menu("Store", "Pay");
        let price = UiAction { app: "App Store", ..press("$4.99") };
        let euro = press("Jetzt kaufen 9,99 \u{20ac}");
        let send_money = press("Send Money");
        let confirm_purchase = UiAction { context: "Confirm your purchase of Pro for \u{00a3}5 a month", ..press("OK") };
        let checkout_return = UiAction { kind: UiKind::Key, role: "AXButton", label: "Checkout", keys: "return", ..UiAction::default() };
        for a in [place_order, pay_menu, price, euro, send_money, confirm_purchase, checkout_return] {
            for mode in MODES {
                for rules in [CustomRules::default(), allow_everything()] {
                    assert_eq!(decide_ui(&a, mode, &rules), Verdict::Pause(SPEND_REASON.into()), "{a:?} in {mode:?}");
                }
            }
            assert_eq!(risk(&a), Risk::Spend);
        }
        assert_eq!(SPEND_REASON, "Spending money always waits for your OK.");
        // Password hard limits still win over spending.
        let cvv = typing("AXTextField", "CVV", "123");
        assert!(blocked(&decide_ui(&cvv, PermissionMode::Rogue, &allow_everything())));
    }

    #[test]
    fn installs_pause_in_every_mode() {
        let install_button = press("Install");
        let store_get = UiAction { app: "App Store", bundle_id: "com.apple.AppStore", ..press("Get") };
        let extension = UiAction { app: "Google Chrome", ..press("Add to Chrome") };
        let installer = UiAction { app: "Installer", ..press("Continue") };
        for a in [install_button, store_get, extension, installer] {
            for mode in MODES {
                assert_eq!(decide_ui(&a, mode, &allow_everything()), Verdict::Pause(INSTALL_REASON.into()), "{a:?} in {mode:?}");
            }
        }
        let installer_back = UiAction { app: "Installer", ..press("Go Back") };
        assert!(runs(&auto(&installer_back)));
        // "Get Info" outside the App Store is ordinary.
        let get_info = UiAction { app: "Finder", ..menu("File", "Get Info") };
        assert!(runs(&auto(&get_info)));
    }

    #[test]
    fn custom_uses_the_users_rules_per_kind_of_step() {
        let rules = CustomRules { send: Rule::Allow, change: Rule::Allow, ..CustomRules::default() };
        assert!(runs(&decide_ui(&press("Share"), PermissionMode::Custom, &rules)));
        assert!(decide_ui(&press("Send"), PermissionMode::Custom, &rules).pauses(), "sending always asks, even when the rules allow sends");
        let delete = decide_ui(&press("Delete"), PermissionMode::Custom, &rules);
        assert_eq!(delete, Verdict::Pause("Your custom rules ask before delete steps.".into()));
        assert!(runs(&decide_ui(&press("Bold"), PermissionMode::Custom, &rules)));
        let ask_presses = CustomRules { always_ask_tools: vec![UiKind::Press.tool().into()], ..rules.clone() };
        assert!(decide_ui(&press("Bold"), PermissionMode::Custom, &ask_presses).pauses());
        assert!(runs(&decide_ui(&key("cmd+s"), PermissionMode::Custom, &ask_presses)));
        // Flow cannot tell what this OK confirms, so Custom pauses even when changes are allowed.
        let ok = press("OK");
        assert!(decide_ui(&ok, PermissionMode::Custom, &allow_everything()).pauses());
        let link = UiAction { role: "AXLink", ..press("Docs") };
        let read_ask = CustomRules { read: Rule::Ask, ..CustomRules::default() };
        assert!(decide_ui(&link, PermissionMode::Custom, &read_ask).pauses());
    }

    #[test]
    fn when_unsure_it_pauses() {
        assert!(auto(&press("OK")).pauses());
        let delete_ok = UiAction { context: "Are you sure you want to delete 3 items?", ..press("OK") };
        let v = auto(&delete_ok);
        assert!(v.reason().contains("\"OK\" here deletes"), "{v:?}");
        let save_no = UiAction { context: "Do you want to save the changes you made?", ..press("No") };
        assert!(auto(&save_no).pauses());
        let benign_ok = UiAction { context: "The document was exported.", ..press("OK") };
        assert!(runs(&auto(&benign_ok)));
        let form_return = UiAction { role: "AXTextField", label: "Email", ..key("return") };
        assert!(auto(&form_return).pauses());
        let search_return = UiAction { role: "AXTextField", subrole: "AXSearchField", label: "Search", ..key("return") };
        assert!(runs(&auto(&search_return)));
        let address_return = UiAction { role: "AXTextField", label: "Address and Search Bar", app: "Safari", ..key("return") };
        assert!(runs(&auto(&address_return)));
        let messages_return = UiAction { app: "Messages", bundle_id: "com.apple.MobileSMS", ..key("return") };
        assert!(auto(&messages_return).pauses());
        let slack_web = UiAction { app: "Safari", label: "Message #general", ..key("return") };
        assert!(auto(&slack_web).pauses());
        assert!(runs(&auto(&key("return"))), "Return in a text area adds a line");
        let list_delete = UiAction { role: "AXRow", label: "Invoice.pdf", app: "Finder", ..key("delete") };
        assert!(auto(&list_delete).pauses());
        assert!(runs(&auto(&key("backspace"))));
        let line_break = UiAction { app: "Slack", ..typing("AXTextArea", "Message", "hi\nthere") };
        assert!(auto(&line_break).pauses());
        assert!(auto(&key("hyper+k")).pauses());
        assert!(auto(&UiAction { keys: "  ", ..key("") }).pauses());
        let space_on_send = UiAction { role: "AXButton", label: "Send", ..key("space") };
        assert!(auto(&space_on_send).pauses());
    }

    #[test]
    fn harmless_lookalikes_run() {
        for label in ["Don't Allow", "Cancel", "Not Now", "Sort Order", "Sender", "Payment Methods", "Reorder", "Forgot your username?", "Tips", "Reject All"] {
            let v = auto(&press(label));
            assert!(runs(&v), "{label} gave {v:?}");
        }
        assert!(runs(&auto(&menu("Format", "Bold"))));
        assert!(runs(&auto(&menu("View", "Exit Full Screen"))));
        let menu_bar = UiAction { role: "AXMenuBarItem", label: "Format", ..press("") };
        assert!(runs(&auto(&menu_bar)));
        let show_menu = UiAction { action: "show_menu", ..press("Delete") };
        assert!(runs(&auto(&show_menu)));
        let cancel_plan = press("Cancel Subscription");
        let v = decide_ui(&cancel_plan, PermissionMode::Rogue, &CustomRules::default());
        assert!(runs(&v), "cancelling a plan is a delete, not a purchase: {v:?}");
        assert!(auto(&cancel_plan).pauses());
    }

    #[test]
    fn system_settings_changes_pause_and_navigation_runs() {
        let settings = |role: &'static str, subrole: &'static str, label: &'static str| UiAction {
            kind: UiKind::Press,
            role,
            subrole,
            label,
            app: "System Settings",
            bundle_id: "com.apple.systempreferences",
            ..UiAction::default()
        };
        assert!(auto(&settings("AXCheckBox", "AXSwitch", "Bluetooth")).pauses());
        assert!(auto(&settings("AXRadioButton", "", "Dark")).pauses());
        assert!(runs(&auto(&settings("AXRow", "", "Wi-Fi"))));
        assert!(runs(&auto(&settings("AXButton", "", "Details..."))));
        assert!(runs(&auto(&settings("AXButton", "", "Back"))));
        let search = UiAction { kind: UiKind::Type, role: "AXTextField", subrole: "AXSearchField", label: "Search", text: "display", app: "System Settings", ..UiAction::default() };
        assert!(runs(&auto(&search)));
        let name = UiAction { kind: UiKind::SetValue, role: "AXTextField", label: "Name", text: "Ada's Mac", app: "System Settings", ..UiAction::default() };
        assert!(auto(&name).pauses());
        // macOS 26: a sidebar item is a button in a cell of the sidebar's outline. It opens a pane.
        let sidebar = |label: &'static str| UiAction { in_sidebar: true, ..settings("AXButton", "", label) };
        assert!(runs(&auto(&sidebar("Wi-Fi"))));
        assert!(runs(&auto(&sidebar("Appearance"))));
        assert!(runs(&auto(&UiAction { in_sidebar: true, ..settings("AXRow", "AXOutlineRow", "Bluetooth") })));
        // The same button words outside the sidebar, and every change inside a pane, still ask.
        assert!(auto(&settings("AXButton", "", "Dark")).pauses(), "a pane's appearance button changes a setting");
        assert!(auto(&settings("AXButton", "", "Wi-Fi")).pauses());
        assert!(runs(&auto(&settings("AXPopUpButton", "", "Highlight color"))), "a pop-up only opens its menu; its item asks");
        let switch = UiAction {
            kind: UiKind::SetValue,
            role: "AXCheckBox",
            subrole: "AXSwitch",
            label: "Wi-Fi",
            text: "0",
            app: "System Settings",
            bundle_id: "com.apple.systempreferences",
            ..UiAction::default()
        };
        assert!(auto(&switch).pauses(), "turning Wi-Fi off asks");
        let slider = UiAction {
            kind: UiKind::SetValue,
            role: "AXSlider",
            label: "Liquid Glass Tint Amount",
            text: "0.5",
            app: "System Settings",
            bundle_id: "com.apple.systempreferences",
            ..UiAction::default()
        };
        assert!(auto(&slider).pauses(), "a slider asks");
        let pick =
            UiAction { kind: UiKind::Menu, role: "AXMenuItem", label: "Purple", context: "Highlight color", app: "System Settings", bundle_id: "com.apple.systempreferences", ..UiAction::default() };
        assert!(auto(&pick).pauses(), "a pop-up's item asks");
        // Its View and Window menus open panes and windows.
        let view = UiAction { kind: UiKind::Menu, role: "AXMenuItem", label: "Wi-Fi", context: "View", app: "System Settings", bundle_id: "com.apple.systempreferences", ..UiAction::default() };
        assert!(runs(&auto(&view)));
        assert!(runs(&auto(&UiAction { label: "Bring All to Front", context: "Window", ..view })));
        assert!(auto(&UiAction { label: "Erase All Content and Settings", context: "System Settings", ..view }).pauses());
        // A sidebar item that names passwords still asks; a sidebar in Manual still asks.
        assert!(auto(&sidebar("Passwords")).pauses());
        assert!(matches!(decide_ui(&sidebar("Wi-Fi"), PermissionMode::Manual, &CustomRules::default()), Verdict::Pause(_)));
        let update = settings("AXButton", "", "Update Now");
        assert_eq!(decide_ui(&update, PermissionMode::Rogue, &CustomRules::default()), Verdict::Pause(INSTALL_REASON.into()));
    }

    #[test]
    fn parsing_helpers() {
        assert_eq!(words("Don\u{2019}t Save"), " dont save ");
        assert_eq!(words("deleteButton"), " delete button ");
        assert_eq!(words("Export\u{2026}"), " export ");
        assert_eq!(words("Do not allow"), " dont allow ");
        assert!(has(&words("Buy Now"), "buy"));
        assert!(!has(&words("Buyer protection"), "buy"));
        assert_eq!(norm_role("AXSecureTextField"), "securetextfield");
        assert_eq!(norm_role("text field"), "textfield");
        assert_eq!(norm_role("menu item"), "menuitem");
        let c = parse_combo("Command+Option+Esc").unwrap();
        assert!(c.cmd && c.option && !c.shift && c.key == "escape");
        let c = parse_combo("cmd++").unwrap();
        assert!(c.cmd && c.key == "+");
        let c = parse_combo("cmd+-").unwrap();
        assert!(c.cmd && c.key == "-");
        let c = parse_combo("ctrl-cmd-q").unwrap();
        assert!(c.ctrl && c.cmd && c.key == "q");
        let c = parse_combo("cmd--").unwrap();
        assert!(c.cmd && c.key == "-");
        let c = parse_combo("shift+page-down").unwrap();
        assert!(c.shift && c.key == "page_down");
        assert_eq!(parse_combo("page-up").unwrap().key, "page_up");
        assert_eq!(parse_combo("+").unwrap().key, "+");
        assert_eq!(parse_combo("Q").unwrap().key, "q");
        assert_eq!(parse_combo("enter").unwrap().key, "return");
        assert_eq!(parse_combo("backspace").unwrap().key, "delete");
        assert!(parse_combo("hyper+k").unwrap().unknown_modifier);
        assert!(mentions_price("$4.99"));
        assert!(mentions_price("Buy for 4,99 \u{20ac}"));
        assert!(mentions_price("\u{00a3} 5"));
        assert!(!mentions_price("$PATH"));
        assert!(!mentions_price("Save 50%"));
        assert_eq!(UiKind::parse("set_value"), Some(UiKind::SetValue));
        assert_eq!(UiKind::parse("drag"), None);
        for kind in [UiKind::Press, UiKind::SetValue, UiKind::Type, UiKind::Key, UiKind::Menu] {
            assert_eq!(UiKind::parse(kind.id()), Some(kind));
            assert!(kind.tool().starts_with("ui."));
        }
        assert_eq!(decision_id(&classify(&press("Bold"))), "run");
        assert_eq!(decision_id(&classify(&press("Send"))), "pause");
        assert_eq!(decision_id(&classify(&typing("AXSecureTextField", "", "x"))), "block");
        assert_eq!(quoted(""), "This");
        assert!(quoted(&"x".repeat(80)).ends_with("...\""));
    }

    #[test]
    fn secret_words_count_for_single_line_fields_and_only_wallet_words_for_a_box() {
        fn typing_in<'a>(role: &'a str, subrole: &'a str, label: &'a str) -> UiAction<'a> {
            UiAction { kind: UiKind::Type, role, subrole, label, text: "hello", app: "Google Chrome", bundle_id: "com.google.Chrome", ..UiAction::default() }
        }
        let blocked = |a: &UiAction| matches!(decide_ui(a, PermissionMode::Rogue, &CustomRules::default()), Verdict::Block(_));
        // A one-line field whose own label asks for a secret: blocked, as before.
        for label in ["PIN", "Security code", "CVC", "Verification code", "Passcode", "Password", "API token"] {
            assert!(blocked(&typing_in("text field", "", label)), "{label}");
            assert!(blocked(&typing_in("AXTextField", "", label)), "{label}");
        }
        // A box for writing whose longer label merely holds such a word: not a secret field.
        for label in ["Message #secret-santa", "Comment on the token guide", "Reply to: your PIN arrived", "Notes", "Wish list for the Secret Santa"] {
            assert!(!blocked(&typing_in("text area", "", label)), "{label}");
            assert!(!blocked(&typing_in("AXTextArea", "", label)), "{label}");
        }
        // A box whose own short label asks for a secret, filler words dropped: blocked.
        for label in ["Password", "Paste your API key here", "Client secret", "Enter the PIN below", "Token:"] {
            assert!(blocked(&typing_in("text area", "", label)), "{label}");
            assert!(blocked(&typing_in("AXTextArea", "", label)), "{label}");
        }
        // A wallet's recovery words or a key in a box: still blocked.
        for label in ["Secret recovery phrase", "Seed phrase", "Private key"] {
            assert!(blocked(&typing_in("text area", "", label)), "{label}");
        }
        // A search box: never a secret field by its words, even one labelled exactly "Secret Santa".
        assert!(!blocked(&typing_in("search field", "", "Search PIN codes and tokens")));
        assert!(!blocked(&typing_in("search field", "", "Secret Santa")));
        assert!(!blocked(&typing_in("AXTextField", "AXSearchField", "Secret Santa")));
        assert!(!blocked(&typing_in("AXTextField", "AXSearchField", "Search passwords")));
        // A field marked secure stays blocked whatever its kind.
        assert!(blocked(&UiAction { secure: true, ..typing_in("text area", "", "Notes") }));
        assert!(blocked(&UiAction { secure: true, ..typing_in("search field", "", "Search") }));
    }

    #[test]
    fn secret_box_rule_by_label_attributes_and_wallet_words() {
        // (a) A short own label, filler words dropped.
        for label in ["Password", "Paste your API key here", "Client secret", "Your recovery code"] {
            assert!(is_secret_box(label, "", ""), "{label}");
        }
        for label in ["Comment on the token guide", "Message #secret-santa", "Notes about the secret plan", ""] {
            assert!(!is_secret_box(label, "", ""), "{label:?}");
        }
        // Every phrase of the single-line list, as the short label of a box.
        for phrase in SECRET_FIELDS {
            assert!(is_secret_box(&format!("Paste your {phrase} here"), "", ""), "{phrase}");
        }
        // (b) A secret word in the box's own attributes, whatever its label.
        for attributes in ["password-input", "api_key", "user pin", "clientSecret"] {
            assert!(is_secret_box("Notes", "", attributes), "{attributes}");
        }
        // The browser joins name, id, test id, and autocomplete: a secret word in the id alone, or in the autocomplete alone.
        assert!(is_secret_box("Notes", "", "recovery-code"), "an id of recovery-code");
        assert!(is_secret_box("Notes", "", "api-token"), "an autocomplete of api-token");
        assert!(!is_secret_box("Notes", "", "comment-body new_comment_field"));
        // Wallet and key phrases anywhere in its own words, as before.
        assert!(is_secret_box("Import", "Paste the seed phrase of your wallet", ""));
        assert!(is_secret_box("Secret recovery phrase for the wallet you are importing today", "", ""));
    }

    /// Fake keys in each real shape, put together here so that no scanner reads a key in the source.
    pub(crate) fn fake_credentials() -> Vec<String> {
        let pem = ["-----BEGIN ", "EXAMPLE KEY-----\nMIIBVwIBADANBgkqhkiG9w0BAQEFAASCAUEwggE9AgEAAkEAq7\n-----END ", "EXAMPLE KEY-----"].concat();
        vec![
            pem.clone(),
            pem.replace('\n', " "),
            ["sk", "-", &"Ab1".repeat(8)].concat(),
            ["sk", "_", &"Cd2".repeat(8)].concat(),
            ["rk", "_", &"Ef3".repeat(8)].concat(),
            ["gh", "p_", &"A1".repeat(18)].concat(),
            ["gh", "s_", &"B2".repeat(18)].concat(),
            ["github", "_pat_", &"C3d".repeat(28)].concat(),
            ["xo", "xb-", "1234567890", "-abcdefghij"].concat(),
            ["AK", "IA", &"A1B2".repeat(4)].concat(),
            ["ey", "JhbGciOiJIUzI1NiJ9", ".", "eyJzdWIiOiIxMjM0In0", ".", "c2lnbmF0dXJlLWV4YW1wbGU"].concat(),
            format!("Here it is: {} keep it safe", ["sk", "-", &"Xy9".repeat(8)].concat()),
            "a1B2".repeat(10),
            format!("\n  {}  \n", "Zz9".repeat(12)),
            ["a1B2c3D4e5F6g7H8", "\n", "i9J0k1L2m3N4o5P6", "\n", "q7R8s9"].concat(),
        ]
    }

    #[test]
    fn a_box_that_holds_a_credential_is_known_and_ordinary_text_is_not() {
        for key in fake_credentials() {
            assert!(holds_credential(&key), "{key:?}");
        }
        for plain in [
            "xoxo",
            "sk-learn is a good library",
            "The commit 3f2a9c4e8b1d7f6a0c5e2b9d4f8a1c3e7b5d9f2a fixed it.",
            "https://example.com/abcdefghijkl",
            &"Q".repeat(40),
            &"7".repeat(40),
            "hello world",
            "",
            "risk-assessment-for-the-second-quarter-of-the-year",
            "xoxb without digits",
        ] {
            assert!(!holds_credential(plain), "{plain:?}");
        }
    }

    #[test]
    fn a_running_task_follows_the_stricter_of_its_starting_mode_and_the_mode_set_now() {
        let send = UiAction { app: "Mail", bundle_id: "com.apple.mail", ..press("Send") };
        let save = press("Save");
        let rules = CustomRules::default;
        let switched = |started, now| RunningModes { started, started_rules: rules(), now, now_rules: rules() };
        let pauses = |v: Verdict| matches!(v, Verdict::Pause(_));
        // Rogue to Auto: the next risky step asks.
        assert!(pauses(switched(PermissionMode::Rogue, PermissionMode::Auto).decide(&send)));
        // Auto to Rogue: nothing changes for the running task.
        assert!(pauses(switched(PermissionMode::Auto, PermissionMode::Rogue).decide(&send)));
        assert!(!switched(PermissionMode::Auto, PermissionMode::Rogue).asks_nothing());
        // Manual to Auto: still asks before every step, as Manual.
        assert!(pauses(switched(PermissionMode::Manual, PermissionMode::Auto).decide(&save)));
        assert!(switched(PermissionMode::Manual, PermissionMode::Auto).asks_every_action());
        // Auto to Manual: every step asks from the next one.
        assert!(pauses(switched(PermissionMode::Auto, PermissionMode::Manual).decide(&save)));
        // Auto and Custom: stricter only where the new rules ask for more, and never looser than the start.
        let strict = CustomRules { change: Rule::Ask, ..allow_everything() };
        let loose = CustomRules { change: Rule::Allow, send: Rule::Allow, ..CustomRules::default() };
        let to_custom = |r: CustomRules| RunningModes { started: PermissionMode::Auto, started_rules: rules(), now: PermissionMode::Custom, now_rules: r };
        assert!(pauses(to_custom(strict).decide(&save)), "the new rules ask before a change, so it asks");
        assert!(pauses(to_custom(loose.clone()).decide(&send)), "the new rules would allow sending; Auto's question stays");
        assert!(!pauses(to_custom(loose).decide(&save)));
        // A hard limit holds whatever the modes, and Rogue alone asks nothing.
        let password = UiAction { kind: UiKind::Type, role: "AXTextField", subrole: "AXSecureTextField", label: "Password", text: "x", app: "Safari", ..UiAction::default() };
        assert!(matches!(switched(PermissionMode::Rogue, PermissionMode::Rogue).decide(&password), Verdict::Block(_)));
        assert!(RunningModes::same(PermissionMode::Rogue, rules()).asks_nothing());
        let share = UiAction { label: "Share", ..send };
        assert!(matches!(RunningModes::same(PermissionMode::Rogue, rules()).decide(&share), Verdict::Run(_)));
        assert!(matches!(RunningModes::same(PermissionMode::Rogue, rules()).decide(&send), Verdict::Pause(_)), "sending always asks");
    }

    #[test]
    fn submitting_always_asks_in_every_mode() {
        let actions = [
            press("Submit"),
            press("Submit Answer"),
            press("Turn in"),
            press("Hand In"),
            press("Post"),
            press("Publish"),
            press("Lock in answer"),
            press("Submit Assignment"),
            UiAction { app: "Mail", bundle_id: "com.apple.mail", ..press("Send") },
            UiAction { kind: UiKind::Key, keys: "cmd+return", role: "AXTextArea", label: "Comment", ..UiAction::default() },
            UiAction { kind: UiKind::Key, keys: "return", role: "AXTextField", label: "iMessage", app: "Messages", bundle_id: "com.apple.MobileSMS", ..UiAction::default() },
            UiAction { label: "OK", context: "Submit your assignment for grading?", ..press("OK") },
            UiAction { kind: UiKind::Menu, label: "Send Again", context: "Message", app: "Mail", ..UiAction::default() },
        ];
        for a in &actions {
            for mode in MODES {
                for rules in [CustomRules::default(), allow_everything()] {
                    let v = decide_ui(a, mode, &rules);
                    assert!(v.pauses(), "{:?} {:?} {mode:?}: {v:?}", a.kind, a.label);
                }
            }
            assert!(always_asks(a), "an Allow All never covers a hand-in: {:?}", a.label);
            assert_ne!(hand_in(a), HandIn::No, "{:?}", a.label);
            assert_eq!(risk(a), Risk::Send);
        }
        // Not hand-ins: ordinary presses and menus that only arrange.
        for a in [press("Save"), press("Next question"), press("Show answer"), UiAction { kind: UiKind::Menu, label: "Send to Back", context: "Arrange", ..UiAction::default() }] {
            assert_eq!(hand_in(&a), HandIn::No, "{:?}", a.label);
        }
        assert_eq!(hand_in(&press("Submit Assignment")), HandIn::Final);
        assert_eq!(hand_in(&press("Finish attempt")), HandIn::Final);
        assert_eq!(hand_in(&press("Submit Answer")), HandIn::Step);
    }

    #[test]
    fn the_persons_own_words_let_one_hand_in_step_run_but_never_the_final_one() {
        assert_eq!(submit_consent("Do problems 1 to 12 and submit each answer"), SubmitConsent::Said);
        assert_eq!(submit_consent("Write the reply to Sam and send it"), SubmitConsent::Said);
        assert_eq!(submit_consent("post it on my blog"), SubmitConsent::Said);
        for no in
            ["Do my DeltaMath homework", "fill in the form but don't submit it", "Write the email; I will send it myself", "answer every question before you submit", "draft a reply, do not send"]
        {
            assert_eq!(submit_consent(no), SubmitConsent::None, "{no}");
        }
        let rogue = RunningModes::same(PermissionMode::Rogue, CustomRules::default());
        let auto = RunningModes::same(PermissionMode::Auto, CustomRules::default());
        let step = press("Submit Answer");
        let final_one = press("Submit Assignment");
        assert!(rogue.decide_for(&step, SubmitConsent::None).pauses(), "no consent: asks even in Rogue");
        assert!(matches!(rogue.decide_for(&step, SubmitConsent::Said), Verdict::Run(_)), "\"and submit it\": Rogue runs the step");
        assert!(auto.decide_for(&step, SubmitConsent::Said).pauses(), "Auto still asks before sends, as always");
        assert_eq!(rogue.decide_for(&final_one, SubmitConsent::Said), Verdict::Pause(FINAL_HAND_IN_REASON.into()), "the final hand-in asks once even then");
        assert_eq!(rogue.decide_for(&final_one, SubmitConsent::None), Verdict::Pause(HAND_IN_REASON.into()));
        // Consent never loosens anything else: a hard limit or a purchase.
        let pay = press("Pay $4.99");
        assert_eq!(rogue.decide_for(&pay, SubmitConsent::Said), Verdict::Pause(SPEND_REASON.into()));
        let custom_send_allowed = RunningModes::same(PermissionMode::Custom, allow_everything());
        assert!(matches!(custom_send_allowed.decide_for(&step, SubmitConsent::Said), Verdict::Run(_)));
        let custom_send_asks = RunningModes::same(PermissionMode::Custom, CustomRules { send: Rule::Ask, ..allow_everything() });
        assert!(custom_send_asks.decide_for(&step, SubmitConsent::Said).pauses());
    }
}
