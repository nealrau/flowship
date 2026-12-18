//! What the app in front and the system allow right now, for
//! `crate::restricted` (macOS). It only watches, with documented AppKit and
//! Security API:
//!
//! - `-[NSApplication currentSystemPresentationOptions]`, which Apple
//!   documents as key-value observable: what the app in front asked for (full
//!   screen, no Dock, no app switching).
//! - NSWorkspace's notifications for another app in front, another Space, the
//!   session switched away and back, the screens asleep and awake, and the
//!   Mac waking, and the screen lock's distributed notifications.
//! - `SecStaticCodeCheckValidity` with Apple's requirement language, for how an
//!   app is signed. It can take a while: never on the main thread.
//!
//! Nothing here polls, and nothing here changes what another app did.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::ptr;
use std::sync::{Arc, OnceLock};

use block2::RcBlock;
use core_foundation::base::{CFRelease, CFTypeRef, TCFType};
use core_foundation::boolean::CFBoolean;
use core_foundation::dictionary::CFDictionary;
use core_foundation::number::CFNumber;
use core_foundation::string::{CFString, CFStringRef};
use core_foundation::url::CFURL;
use flowship_core::restricted::{FrontApp, Presentation, Signed};
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::{AnyClass, AnyObject, NSObject};
use objc2::{AllocAnyThread, define_class, msg_send};
use objc2_app_kit::NSWorkspace;
use objc2_foundation::NSString;

use super::super::SystemFacts;
use super::{ffi, main_thread};

type Heard = Arc<dyn Fn(SystemFacts) + Send + Sync>;

static HEARD: OnceLock<Heard> = OnceLock::new();

/// Reads what the system says now and hands it on. Main thread only.
fn tell(why: &'static str) {
    let Some(heard) = HEARD.get() else { return };
    let _ = catch_unwind(AssertUnwindSafe(|| heard(read(why))));
}

/// The facts now. Main thread only (`NSApp`).
fn read(why: &'static str) -> SystemFacts {
    autoreleasepool(|_| {
        let bits = AnyClass::get(c"NSApplication").map_or(0usize, |class| {
            // SAFETY: the shared application on the main thread; -currentSystemPresentationOptions only reads.
            unsafe {
                let app: *mut AnyObject = msg_send![class, sharedApplication];
                if app.is_null() { 0 } else { msg_send![&*app, currentSystemPresentationOptions] }
            }
        });
        let (front, path) = match NSWorkspace::sharedWorkspace().frontmostApplication() {
            Some(app) => (
                FrontApp { id: app.bundleIdentifier().map(|s| s.to_string()).unwrap_or_default(), name: app.localizedName().map(|s| s.to_string()).unwrap_or_default() },
                app.bundleURL().and_then(|u| u.path()).map(|p| p.to_string()),
            ),
            None => (FrontApp::default(), None),
        };
        SystemFacts { front, path, presentation: Presentation(bits as u64), why }
    })
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and the class has no instance variables or Drop.
    #[unsafe(super(NSObject))]
    #[name = "FlowShipPresentationObserver"]
    struct Observer;

    impl Observer {
        #[unsafe(method(observeValueForKeyPath:ofObject:change:context:))]
        fn observe(&self, _path: *mut AnyObject, _object: *mut AnyObject, _change: *mut AnyObject, _context: *mut std::ffi::c_void) {
            if main_thread::is_main_thread() {
                tell("the system's presentation changed");
            } else {
                main_thread::spawn_on_main(|| tell("the system's presentation changed"));
            }
        }
    }
);

/// Which notifications say something may have changed: name, what it means, and whether it is a distributed one.
const EVENTS: [(&str, &str, bool); 9] = [
    ("NSWorkspaceDidActivateApplicationNotification", "another app came forward", false),
    ("NSWorkspaceActiveSpaceDidChangeNotification", "another Space", false),
    ("NSWorkspaceSessionDidResignActiveNotification", "the session was switched away", false),
    ("NSWorkspaceSessionDidBecomeActiveNotification", "the session is back", false),
    ("NSWorkspaceScreensDidSleepNotification", "the screens slept", false),
    ("NSWorkspaceScreensDidWakeNotification", "the screens woke", false),
    ("NSWorkspaceDidWakeNotification", "the Mac woke", false),
    ("com.apple.screenIsLocked", "the screen locked", true),
    ("com.apple.screenIsUnlocked", "the screen unlocked", true),
];

/// Calls `heard` on the main thread each time something may have changed, and once now. Once per launch.
pub(crate) fn watch_system(heard: Box<dyn Fn(SystemFacts) + Send + Sync>) {
    if HEARD.set(Arc::from(heard)).is_err() {
        return;
    }
    main_thread::spawn_on_main(|| {
        // SAFETY: the shared application, the workspace's and the distributed
        // notification center on the main thread. The observer is leaked, so
        // it outlives the observation; each center copies its block and keeps
        // its observer for the life of the app.
        unsafe {
            if let Some(class) = AnyClass::get(c"NSApplication") {
                let app: *mut AnyObject = msg_send![class, sharedApplication];
                if !app.is_null() {
                    let observer: Retained<Observer> = msg_send![Observer::alloc(), init];
                    let path = NSString::from_str("currentSystemPresentationOptions");
                    let _: () = msg_send![&*app, addObserver: &*observer, forKeyPath: &*path, options: 0usize, context: ptr::null_mut::<std::ffi::c_void>()];
                    std::mem::forget(observer);
                }
            }
            let workspace: *mut AnyObject = match AnyClass::get(c"NSWorkspace") {
                Some(class) => msg_send![class, sharedWorkspace],
                None => ptr::null_mut(),
            };
            let local: *mut AnyObject = if workspace.is_null() { ptr::null_mut() } else { msg_send![&*workspace, notificationCenter] };
            let distributed: *mut AnyObject = match AnyClass::get(c"NSDistributedNotificationCenter") {
                Some(class) => msg_send![class, defaultCenter],
                None => ptr::null_mut(),
            };
            for (name, why, global) in EVENTS {
                let center = if global { distributed } else { local };
                if center.is_null() {
                    continue;
                }
                let block = RcBlock::new(move |_note: *mut AnyObject| tell(why));
                let name = NSString::from_str(name);
                let _observer: *mut AnyObject = msg_send![&*center, addObserverForName: &*name, object: ptr::null::<AnyObject>(), queue: ptr::null::<AnyObject>(), usingBlock: &*block];
            }
        }
        tell("FlowShip started");
    });
}

/* ------------------------------------------------------------ secure input */

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGSessionCopyCurrentDictionary() -> core_foundation::dictionary::CFDictionaryRef;
}

/// Secure Event Input is on (a password field somewhere), and the app that turned it on when the session's
/// dictionary names one.
pub(crate) fn secure_input() -> (bool, Option<String>) {
    // SAFETY: a plain query without arguments.
    if unsafe { ffi::IsSecureEventInputEnabled() } == 0 {
        return (false, None);
    }
    // SAFETY: a dictionary we own (create rule), or null outside a GUI session.
    let raw = unsafe { CGSessionCopyCurrentDictionary() };
    if raw.is_null() {
        return (true, None);
    }
    // SAFETY: `raw` is a live CFDictionary we own; wrapping takes that ownership.
    let dict: CFDictionary<CFString, core_foundation::base::CFType> = unsafe { CFDictionary::wrap_under_create_rule(raw) };
    let pid = dict.find(CFString::new("kCGSSessionSecureInputPID")).and_then(|v| v.downcast::<CFNumber>()).and_then(|n| n.to_i32());
    let name = pid.and_then(|pid| autoreleasepool(|_| objc2_app_kit::NSRunningApplication::runningApplicationWithProcessIdentifier(pid).and_then(|a| a.localizedName()).map(|n| n.to_string())));
    (true, name)
}

/// This session is the one on the screen, and the screen is locked: (active, locked).
pub(crate) fn session_state() -> (bool, bool) {
    // SAFETY: as in `secure_input`.
    let raw = unsafe { CGSessionCopyCurrentDictionary() };
    if raw.is_null() {
        return (false, false);
    }
    // SAFETY: as above.
    let dict: CFDictionary<CFString, core_foundation::base::CFType> = unsafe { CFDictionary::wrap_under_create_rule(raw) };
    let flag = |key: &str| dict.find(CFString::new(key)).and_then(|v| v.downcast::<CFBoolean>()).map(bool::from);
    (flag("kCGSSessionOnConsoleKey").unwrap_or(true), flag("CGSSessionScreenIsLocked").unwrap_or(false))
}

/* -------------------------------------------------------- how it is signed */

#[link(name = "Security", kind = "framework")]
unsafe extern "C" {
    fn SecStaticCodeCreateWithPath(path: CFTypeRef, flags: u32, code: *mut CFTypeRef) -> i32;
    fn SecRequirementCreateWithString(text: CFStringRef, flags: u32, requirement: *mut CFTypeRef) -> i32;
    fn SecStaticCodeCheckValidity(code: CFTypeRef, flags: u32, requirement: CFTypeRef) -> i32;
}

/// `kSecCSDoNotValidateExecutable | kSecCSDoNotValidateResources`: the signature itself, not every file of a large app.
const BASIC: u32 = (1 << 1) | (1 << 2);

/// Requirements in Apple's own language (Technical Note TN3127), most telling first.
const REQUIREMENTS: [(&str, Signed); 4] = [
    ("anchor apple", Signed::Apple),
    ("anchor apple generic and certificate leaf[field.1.2.840.113635.100.6.1.9] exists", Signed::AppStore),
    ("notarized", Signed::Notarized),
    ("anchor apple generic and certificate 1[field.1.2.840.113635.100.6.2.6] exists and certificate leaf[field.1.2.840.113635.100.6.1.13] exists", Signed::DeveloperId),
];

/// How the app at `path` is signed. Reads the disk: never on the main thread.
pub(crate) fn signed(path: &Path) -> Signed {
    let Some(url) = CFURL::from_path(path, true) else { return Signed::Unknown };
    let mut code: CFTypeRef = ptr::null();
    // SAFETY: a live CFURL and a valid out pointer; the +1 result is released below.
    if unsafe { SecStaticCodeCreateWithPath(url.as_CFTypeRef(), 0, &mut code) } != 0 || code.is_null() {
        return Signed::Unknown;
    }
    let mut found = Signed::NotNotarized;
    for (text, means) in REQUIREMENTS {
        let text = CFString::new(text);
        let mut requirement: CFTypeRef = ptr::null();
        // SAFETY: live objects and valid out pointers; the requirement is released right after its one use.
        let holds = unsafe {
            if SecRequirementCreateWithString(text.as_concrete_TypeRef(), 0, &mut requirement) != 0 || requirement.is_null() {
                // This macOS does not know the requirement: say nothing rather than something wrong.
                found = Signed::Unknown;
                break;
            }
            let ok = SecStaticCodeCheckValidity(code, BASIC, requirement) == 0;
            CFRelease(requirement);
            ok
        };
        if holds {
            found = means;
            break;
        }
    }
    // SAFETY: releases the +1 static code from above.
    unsafe { CFRelease(code) };
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signing_says_what_macos_says() {
        assert_eq!(signed(Path::new("/System/Applications/Calculator.app")), Signed::Apple);
        assert_eq!(signed(Path::new("/nowhere/Nothing.app")), Signed::Unknown);
        // This test program is signed for this Mac only, so Apple cannot have notarized it.
        assert_eq!(signed(&std::env::current_exe().unwrap()), Signed::NotNotarized);
    }

    #[test]
    fn the_session_answers_without_a_prompt() {
        let _ = session_state();
        let (on, app) = secure_input();
        assert!(on || app.is_none());
    }
}
