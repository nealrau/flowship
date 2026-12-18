//! What Flow does when macOS, or the app in front, limits what other apps may
//! do. Pure rules; the app (`apps/desktop/src-tauri/src/restricted.rs`)
//! watches the system and carries them out.
//!
//! Flow observes and obeys. It never tries to get around an exam, a kiosk,
//! parental controls, device management or security software: no hiding, no
//! raised windows, no other way in.
//!
//! The rules:
//! - Full screen alone (a video, a game, a Keynote show) changes nothing.
//! - An app that turned off app switching or Force Quit holds the Mac in a
//!   controlled session: an exam, a kiosk, a lock screen of its own. Flow
//!   stops what it does, starts nothing, reads and acts in no app, stops the
//!   wake word listener and takes its overlays down. Plain dictation the
//!   person starts with their own key goes on, as the accessibility tool it is.
//! - macOS's own login and lock windows do the same thing to the system; they
//!   are the lock screen, not a controlled session.
//! - A controlled session begins at once and ends after `SETTLE_MS` without
//!   it, so an app that flickers between the two does not start and stop Flow.
//! - Nothing that was stopped starts again by itself: the person is offered it.

/// `NSApplicationPresentationOptions`, the bits that matter here (NSApplication.h).
pub const AUTO_HIDE_DOCK: u64 = 1;
pub const HIDE_DOCK: u64 = 1 << 1;
pub const AUTO_HIDE_MENU_BAR: u64 = 1 << 2;
pub const HIDE_MENU_BAR: u64 = 1 << 3;
pub const DISABLE_PROCESS_SWITCHING: u64 = 1 << 5;
pub const DISABLE_FORCE_QUIT: u64 = 1 << 6;
pub const DISABLE_SESSION_TERMINATION: u64 = 1 << 7;
pub const FULL_SCREEN: u64 = 1 << 10;

/// How long the limits must be gone before a controlled session counts as over.
pub const SETTLE_MS: u64 = 1_500;

/// What the app in front asked macOS for (`currentSystemPresentationOptions`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Presentation(pub u64);

impl Presentation {
    fn has(self, bits: u64) -> bool {
        self.0 & bits != 0
    }
    pub fn full_screen(self) -> bool {
        self.has(FULL_SCREEN)
    }
    /// The Dock or the menu bar is hidden, or hides by itself.
    pub fn hides_bars(self) -> bool {
        self.has(AUTO_HIDE_DOCK | HIDE_DOCK | AUTO_HIDE_MENU_BAR | HIDE_MENU_BAR)
    }
    pub fn no_switching(self) -> bool {
        self.has(DISABLE_PROCESS_SWITCHING)
    }
    pub fn no_force_quit(self) -> bool {
        self.has(DISABLE_FORCE_QUIT)
    }
    /// The app took away the person's way to other apps.
    pub fn controlled(self) -> bool {
        self.no_switching() || self.no_force_quit()
    }
}

/// The app in front.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FrontApp {
    pub id: String,
    pub name: String,
}

impl FrontApp {
    /// macOS's own login, lock and screen saver windows.
    pub fn is_lock_screen(&self) -> bool {
        matches!(self.id.as_str(), "com.apple.loginwindow" | "com.apple.ScreenSaver.Engine" | "com.apple.SecurityAgent")
    }

    /// Its name in a sentence.
    pub fn words(&self) -> &str {
        let name = self.name.trim();
        if name.is_empty() { "Another app" } else { name }
    }
}

/// The app holding this Mac in a controlled session, if one does.
pub fn controlled_by(front: &FrontApp, presentation: Presentation, own_id: &str) -> Option<FrontApp> {
    (presentation.controlled() && !front.is_lock_screen() && (front.id.is_empty() || front.id != own_id)).then(|| front.clone())
}

/// What Flow may do now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Allowed {
    /// Start a task, a lesson, or a request.
    pub start: bool,
    /// Act in apps.
    pub act: bool,
    /// Read or capture the screen, and the text around the cursor.
    pub look: bool,
    /// Listen for the wake word.
    pub wake_word: bool,
    /// Have its overlays on screen.
    pub overlays: bool,
    /// Type what the person dictates with their own key.
    pub dictation: bool,
}

/// What Flow may do with (or without) a controlled session.
pub fn allowed(controlled: bool) -> Allowed {
    let free = !controlled;
    Allowed { start: free, act: free, look: free, wake_word: free, overlays: free, dictation: true }
}

/// What changed for Flow.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    Began(FrontApp),
    /// Another app holds the session now.
    Moved(FrontApp),
    Ended(FrontApp),
}

/// Follows the controlled session: begins at once, ends after `SETTLE_MS` without it.
#[derive(Clone, Debug, Default)]
pub struct Session {
    app: Option<FrontApp>,
    gone_since: Option<u64>,
}

impl Session {
    pub const fn new() -> Session {
        Session { app: None, gone_since: None }
    }

    pub fn app(&self) -> Option<&FrontApp> {
        self.app.as_ref()
    }

    /// What the system says at `now` (a steady clock in milliseconds).
    pub fn observe(&mut self, holder: Option<FrontApp>, now: u64) -> Option<Change> {
        match (self.app.clone(), holder) {
            (None, Some(app)) => {
                *self = Session { app: Some(app.clone()), gone_since: None };
                Some(Change::Began(app))
            }
            (Some(was), Some(app)) => {
                self.gone_since = None;
                if was == app {
                    return None;
                }
                self.app = Some(app.clone());
                Some(Change::Moved(app))
            }
            (Some(was), None) => {
                let since = *self.gone_since.get_or_insert(now);
                if now.saturating_sub(since) < SETTLE_MS {
                    return None;
                }
                *self = Session::new();
                Some(Change::Ended(was))
            }
            (None, None) => None,
        }
    }

    /// When to look again, while an ending waits to be sure.
    pub fn look_again_in(&self, now: u64) -> Option<u64> {
        self.gone_since.map(|since| (since + SETTLE_MS).saturating_sub(now).max(1))
    }
}

/// Why Flow stopped something it was in the middle of, kept with the continuation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Need {
    Accessibility,
    ScreenRecording,
    Microphone,
}

impl Need {
    pub const ALL: [Need; 3] = [Need::Accessibility, Need::ScreenRecording, Need::Microphone];

    /// The permission's name in System Settings.
    pub fn words(self) -> &'static str {
        match self {
            Need::Accessibility => "Accessibility",
            Need::ScreenRecording => "Screen Recording",
            Need::Microphone => "Microphone",
        }
    }

    /// What Flow cannot do without it.
    pub fn without(self) -> &'static str {
        match self {
            Need::Accessibility => "use apps or hear your keys",
            Need::ScreenRecording => "see the screen",
            Need::Microphone => "hear you",
        }
    }

    /// A running task cannot go on without it. Without the microphone Flow only stops listening.
    pub fn stops_a_task(self) -> bool {
        self != Need::Microphone
    }
}

/// What is granted now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Grants {
    pub accessibility: bool,
    pub screen_recording: bool,
    pub microphone: bool,
}

impl Grants {
    pub fn has(self, need: Need) -> bool {
        match need {
            Need::Accessibility => self.accessibility,
            Need::ScreenRecording => self.screen_recording,
            Need::Microphone => self.microphone,
        }
    }

    /// Granted in `self`, gone in `now`.
    pub fn lost(self, now: Grants) -> Vec<Need> {
        Need::ALL.into_iter().filter(|n| self.has(*n) && !now.has(*n)).collect()
    }
}

/// The line when a permission went away.
pub fn lost_line(flow: &str, need: Need) -> String {
    format!("{flow} lost {} and cannot {}. Turn FlowShip on in System Settings, Privacy & Security, {}.", need.words(), need.without(), need.words())
}

/// The answer to a request during a controlled session.
pub fn paused_line(flow: &str, app: &FrontApp) -> String {
    format!("{flow} is paused while {} has this Mac in a controlled session.", app.words())
}

/// The line once it is over.
pub fn back_line(flow: &str, app: &FrontApp) -> String {
    format!("{flow} is back. It was paused while {} had this Mac in a controlled session.", app.words())
}

/// Waits between tries for something only the person or the system can give
/// back (a permission). Quick at first, then rarely, then not at all until
/// something happens (`reset`).
#[derive(Clone, Copy, Debug, Default)]
pub struct Backoff {
    tries: u32,
}

impl Backoff {
    /// Every 2 seconds for a minute, then every 30 seconds for about ten minutes.
    const QUICK: u32 = 30;
    const SLOW: u32 = 20;

    pub const fn new() -> Backoff {
        Backoff { tries: 0 }
    }

    /// How long to wait before the next try, in milliseconds; None: wait for something to happen.
    pub fn next_ms(&mut self) -> Option<u64> {
        self.tries = self.tries.saturating_add(1);
        match self.tries {
            n if n <= Self::QUICK => Some(2_000),
            n if n <= Self::QUICK + Self::SLOW => Some(30_000),
            _ => None,
        }
    }

    pub fn reset(&mut self) {
        self.tries = 0;
    }
}

/* ------------------------------------------- what is known about the app */

/// How macOS's own code signing check sees an app (`SecStaticCodeCheckValidity`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signed {
    /// Apple's own.
    Apple,
    AppStore,
    /// Developer ID, and macOS finds Apple's notarization.
    Notarized,
    /// Developer ID, and macOS finds no notarization for it on this Mac.
    DeveloperId,
    /// Not signed with a Developer ID, so Apple cannot have notarized it.
    NotNotarized,
    /// The check did not give an answer.
    Unknown,
}

impl Signed {
    /// The fact as a sentence; None when there is nothing to say.
    pub fn fact(self) -> Option<&'static str> {
        match self {
            Signed::NotNotarized => Some("It is not notarized by Apple."),
            Signed::DeveloperId => Some("macOS found no Apple notarization for it."),
            Signed::Apple | Signed::AppStore | Signed::Notarized | Signed::Unknown => None,
        }
    }
}

/// Only what was checked, in a sentence or two. Never a judgment of the app.
pub fn facts(app: &FrontApp, presentation: Presentation, signed: Signed) -> String {
    let what = match (presentation.no_switching(), presentation.no_force_quit()) {
        (true, true) => "app switching and Force Quit",
        (false, true) => "Force Quit",
        _ => "app switching",
    };
    let mut out = format!("{} has turned off {what}.", app.words());
    if let Some(fact) = signed.fact() {
        out.push(' ');
        out.push_str(fact);
    }
    out
}

/// Whether the steps below are shown: only for an app Apple has not checked.
pub fn offer_advice(signed: Signed) -> bool {
    signed.fact().is_some()
}

/// Apple's own ways out, for a session the person did not start.
pub const ADVICE: [&str; 5] = [
    "Press Option, Command and Esc together, choose the app, and click Force Quit.",
    "Open the Apple menu and choose Force Quit or Restart.",
    "If neither works, hold the power button until the Mac turns off, then turn it on again.",
    "To start without other apps, start the Mac in safe mode.",
    "Do not call a number or pay because a screen tells you to.",
];
/// Apple's page on safe mode.
pub const SUPPORT_URL: &str = "https://support.apple.com/guide/mac-help/mh21245/mac";

#[cfg(test)]
mod tests {
    use super::*;

    fn app(id: &str, name: &str) -> FrontApp {
        FrontApp { id: id.into(), name: name.into() }
    }

    #[test]
    fn only_an_app_that_takes_away_the_way_out_is_a_controlled_session() {
        let full = FULL_SCREEN | AUTO_HIDE_DOCK | AUTO_HIDE_MENU_BAR;
        let table: &[(&str, u64, bool)] = &[
            ("org.videolan.vlc", full, false),
            ("com.apple.iWork.Keynote", FULL_SCREEN | HIDE_DOCK | HIDE_MENU_BAR, false),
            ("com.game", HIDE_DOCK | HIDE_MENU_BAR, false),
            ("com.apple.finder", 0, false),
            ("com.exam", HIDE_DOCK | HIDE_MENU_BAR | DISABLE_PROCESS_SWITCHING, true),
            ("com.exam", HIDE_DOCK | DISABLE_FORCE_QUIT, true),
            ("com.kiosk", HIDE_DOCK | DISABLE_PROCESS_SWITCHING | DISABLE_FORCE_QUIT | DISABLE_SESSION_TERMINATION, true),
            // Nobody to name, still a controlled session.
            ("", DISABLE_PROCESS_SWITCHING, true),
            // macOS's own lock screen, and FlowShip itself.
            ("com.apple.loginwindow", HIDE_DOCK | DISABLE_PROCESS_SWITCHING | DISABLE_FORCE_QUIT, false),
            ("com.apple.ScreenSaver.Engine", HIDE_DOCK | DISABLE_PROCESS_SWITCHING, false),
            ("com.figment.flowship", DISABLE_PROCESS_SWITCHING, false),
        ];
        for (id, bits, want) in table {
            assert_eq!(controlled_by(&app(id, "App"), Presentation(*bits), "com.figment.flowship").is_some(), *want, "{id} {bits:#x}");
        }
        assert!(Presentation(full).full_screen() && Presentation(full).hides_bars() && !Presentation(full).controlled());
    }

    #[test]
    fn a_controlled_session_leaves_only_the_persons_own_dictation() {
        assert_eq!(allowed(true), Allowed { start: false, act: false, look: false, wake_word: false, overlays: false, dictation: true });
        assert_eq!(allowed(false), Allowed { start: true, act: true, look: true, wake_word: true, overlays: true, dictation: true });
    }

    #[test]
    fn it_begins_at_once_and_ends_once_it_is_sure() {
        let mut s = Session::new();
        let exam = app("com.exam", "Exam");
        assert_eq!(s.observe(None, 0), None);
        assert_eq!(s.observe(Some(exam.clone()), 10), Some(Change::Began(exam.clone())));
        assert_eq!(s.observe(Some(exam.clone()), 20), None);
        // A flicker does not end it.
        assert_eq!(s.observe(None, 100), None);
        assert_eq!(s.look_again_in(100), Some(SETTLE_MS));
        assert_eq!(s.observe(Some(exam.clone()), 900), None);
        assert_eq!(s.look_again_in(900), None);
        assert_eq!(s.observe(None, 1_000), None);
        assert_eq!(s.observe(None, 1_000 + SETTLE_MS - 1), None);
        assert_eq!(s.app(), Some(&exam));
        assert_eq!(s.observe(None, 1_000 + SETTLE_MS), Some(Change::Ended(exam.clone())));
        assert_eq!(s.app(), None);
        assert_eq!(s.observe(None, 9_000), None);
        // Another app takes it over without a gap.
        s.observe(Some(exam), 10_000);
        let kiosk = app("com.kiosk", "Kiosk");
        assert_eq!(s.observe(Some(kiosk.clone()), 10_001), Some(Change::Moved(kiosk)));
    }

    #[test]
    fn a_lost_permission_is_named() {
        let all = Grants { accessibility: true, screen_recording: true, microphone: true };
        assert_eq!(all.lost(all), vec![]);
        assert_eq!(all.lost(Grants { screen_recording: false, ..all }), vec![Need::ScreenRecording]);
        assert_eq!(all.lost(Grants::default()), Need::ALL.to_vec());
        // Never granted is not lost, and granted again is not lost.
        assert_eq!(Grants::default().lost(Grants::default()), vec![]);
        assert_eq!(Grants::default().lost(all), vec![]);
        assert!(Need::Accessibility.stops_a_task() && Need::ScreenRecording.stops_a_task() && !Need::Microphone.stops_a_task());
        assert_eq!(lost_line("Flow", Need::ScreenRecording), "Flow lost Screen Recording and cannot see the screen. Turn FlowShip on in System Settings, Privacy & Security, Screen Recording.");
    }

    #[test]
    fn tries_slow_down_and_stop_until_something_happens() {
        let mut b = Backoff::new();
        let waits: Vec<_> = std::iter::from_fn(|| b.next_ms()).collect();
        assert_eq!(waits.len(), 50);
        assert!(waits.windows(2).all(|w| w[0] <= w[1]));
        assert_eq!(waits.iter().sum::<u64>(), 660_000);
        assert_eq!(b.next_ms(), None);
        b.reset();
        assert_eq!(b.next_ms(), Some(2_000));
    }

    #[test]
    fn the_lines_name_the_app() {
        let exam = app("com.exam", "LockDown Browser");
        assert_eq!(paused_line("Flow", &exam), "Flow is paused while LockDown Browser has this Mac in a controlled session.");
        assert!(back_line("Flow", &exam).contains("LockDown Browser"));
        assert!(paused_line("Flow", &app("", " ")).contains("Another app"));
    }

    #[test]
    fn facts_are_what_was_checked_and_never_a_label() {
        let a = app("com.x", "Screen Guard");
        let held = Presentation(DISABLE_PROCESS_SWITCHING);
        assert_eq!(facts(&a, held, Signed::NotNotarized), "Screen Guard has turned off app switching. It is not notarized by Apple.");
        assert_eq!(facts(&a, held, Signed::AppStore), "Screen Guard has turned off app switching.");
        assert_eq!(facts(&a, Presentation(DISABLE_PROCESS_SWITCHING | DISABLE_FORCE_QUIT), Signed::Unknown), "Screen Guard has turned off app switching and Force Quit.");
        assert!(offer_advice(Signed::NotNotarized) && offer_advice(Signed::DeveloperId));
        for s in [Signed::Apple, Signed::AppStore, Signed::Notarized, Signed::Unknown] {
            assert!(!offer_advice(s));
        }
        for s in [Signed::Apple, Signed::AppStore, Signed::Notarized, Signed::DeveloperId, Signed::NotNotarized, Signed::Unknown] {
            let text = facts(&a, held, s).to_lowercase();
            for word in ["malicious", "malware", "virus", "scam", "fake", "dangerous", "suspicious"] {
                assert!(!text.contains(word), "{text}");
            }
        }
    }
}
