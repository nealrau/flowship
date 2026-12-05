//! Permissions, the Globe key preference and System Settings deep links (macOS).
//!
//! - Accessibility: `AXIsProcessTrustedWithOptions` (the request variant passes
//!   `kAXTrustedCheckOptionPrompt = true`, which shows the system dialog that
//!   points to Settings). macOS cannot tell "never asked" from "denied", so an
//!   untrusted process reports `NotDetermined`.
//! - Input Monitoring: `CGPreflightListenEventAccess`, with `IOHIDCheckAccess`
//!   to tell denied from not yet asked. The request calls both
//!   `CGRequestListenEventAccess` and `IOHIDRequestAccess` (Apple DTS notes the
//!   latter is what reliably lists the app in Settings).
//! - Microphone: `AVCaptureDevice authorizationStatusForMediaType:` through the
//!   Objective-C runtime; AVFoundation is loaded lazily with `dlopen`. FlowShip's
//!   Swift engine owns the actual prompt, so requesting only reports the state.
//! - Automation: per target app and checked when used, so `NotDetermined`.
//! - Globe key: `AppleFnUsageType` in the `com.apple.HIToolbox` preferences.
//!   Fixing it calls HIToolbox's own setter, `TISUpdateFnUsageType`, the one
//!   System Settings' Keyboard pane imports: it validates the value, writes
//!   the preference, drops HIToolbox's cached copy, and broadcasts the change
//!   (toolbox message 'fnsc'), so running apps follow it without a logout.
//!   Found by reading HIToolbox and KeyboardSettings.appex on macOS 27.2.1; it
//!   is private, so it is looked up at run time, and a plain preference write
//!   (which may need a new login) is the fallback.

use std::ffi::CStr;
use std::process::Command;
use std::sync::OnceLock;

use core_foundation::base::{CFType, TCFType};
use core_foundation::boolean::CFBoolean;
use core_foundation::dictionary::CFDictionary;
use core_foundation::number::CFNumber;
use core_foundation::string::CFString;
use objc2::msg_send;
use objc2::rc::autoreleasepool;
use objc2::runtime::{AnyClass, AnyObject};
use objc2_app_kit::NSWorkspace;
use objc2_foundation::{NSString, NSURL};

use super::super::{GlobeKeyAction, PermissionKind, PermissionState, PlatformError, SettingsPane};
use super::ffi;

/* ------------------------------------------------------------ permissions */

pub(crate) fn permission_state(kind: PermissionKind) -> PermissionState {
    match kind {
        PermissionKind::Accessibility => accessibility(false),
        PermissionKind::InputMonitoring => input_monitoring(),
        PermissionKind::Microphone => microphone(),
        PermissionKind::Automation => PermissionState::NotDetermined,
        PermissionKind::ScreenRecording => screen_recording(),
        PermissionKind::Contacts => crate::knowledge::contacts_permission(false),
        PermissionKind::FullDiskAccess => full_disk_access(),
    }
}

pub(crate) fn request_permission(kind: PermissionKind) -> PermissionState {
    match kind {
        PermissionKind::Accessibility => accessibility(true),
        PermissionKind::InputMonitoring => {
            if input_monitoring() != PermissionState::Granted {
                // SAFETY: plain calls without arguments that may show a system prompt.
                unsafe {
                    ffi::CGRequestListenEventAccess();
                    ffi::IOHIDRequestAccess(ffi::kIOHIDRequestTypeListenEvent);
                }
            }
            input_monitoring()
        }
        PermissionKind::Microphone => microphone(),
        PermissionKind::Automation => PermissionState::NotDetermined,
        PermissionKind::ScreenRecording => {
            if screen_recording() != PermissionState::Granted {
                // SAFETY: a plain call that shows the system prompt the first
                // time and lists FlowShip under Screen Recording.
                unsafe { ffi::CGRequestScreenCaptureAccess() };
            }
            screen_recording()
        }
        PermissionKind::Contacts => crate::knowledge::contacts_permission(true),
        // No prompt exists: the setup opens the Settings pane instead.
        PermissionKind::FullDiskAccess => full_disk_access(),
    }
}

/// `CGPreflightScreenCaptureAccess` cannot tell "not asked" from "denied", so
/// a missing grant reports `NotDetermined`, like Accessibility.
fn screen_recording() -> PermissionState {
    // SAFETY: a plain query without arguments.
    if unsafe { ffi::CGPreflightScreenCaptureAccess() } { PermissionState::Granted } else { PermissionState::NotDetermined }
}

/// macOS has no query for Full Disk Access; a file only it opens tells.
/// Safari's history is the one FlowShip reads with it.
fn full_disk_access() -> PermissionState {
    let Some(home) = std::env::var_os("HOME").map(std::path::PathBuf::from) else {
        return PermissionState::NotDetermined;
    };
    let probes = [home.join("Library/Safari/History.db"), home.join("Library/Safari/Bookmarks.plist"), home.join("Library/Application Support/com.apple.TCC/TCC.db")];
    if probes.iter().any(|p| std::fs::File::open(p).is_ok()) { PermissionState::Granted } else { PermissionState::NotDetermined }
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGSessionCopyCurrentDictionary() -> core_foundation::dictionary::CFDictionaryRef;
    fn CGMainDisplayID() -> u32;
    fn CGDisplayIsAsleep(display: u32) -> u32;
}

/// macOS can tell whether the user is here (`user_present`).
pub(crate) fn user_presence_known() -> bool {
    true
}

/// The screen is unlocked and awake and this user is on the console.
pub(crate) fn user_present() -> bool {
    // SAFETY: returns a dictionary we own (create rule), or null outside a GUI session.
    let raw = unsafe { CGSessionCopyCurrentDictionary() };
    if raw.is_null() {
        return false;
    }
    // SAFETY: `raw` is a live CFDictionary we own; wrapping takes that ownership.
    let dict: CFDictionary<CFString, CFType> = unsafe { CFDictionary::wrap_under_create_rule(raw) };
    let flag = |key: &str| dict.find(CFString::new(key)).and_then(|v| v.downcast::<CFBoolean>()).map(bool::from);
    let locked = flag("CGSSessionScreenIsLocked").unwrap_or(false);
    let on_console = flag("kCGSSessionOnConsoleKey").unwrap_or(true);
    // SAFETY: plain queries without pointers.
    let asleep = unsafe { CGDisplayIsAsleep(CGMainDisplayID()) } != 0;
    !locked && on_console && !asleep
}

fn accessibility(prompt: bool) -> PermissionState {
    // SAFETY: reading an immutable CFString constant exported by HIServices.
    let key = unsafe { CFString::wrap_under_get_rule(accessibility_sys::kAXTrustedCheckOptionPrompt) };
    let options = CFDictionary::from_CFType_pairs(&[(key.as_CFType(), CFBoolean::from(prompt).as_CFType())]);
    // SAFETY: `options` is a live CFDictionary for the duration of the call.
    let trusted = unsafe { accessibility_sys::AXIsProcessTrustedWithOptions(options.as_concrete_TypeRef()) };
    // The answer can lag a grant made while FlowShip runs; a key tap that can
    // be created is the grant (D96).
    if trusted || super::keys::probe_active_tap() { PermissionState::Granted } else { PermissionState::NotDetermined }
}

fn input_monitoring() -> PermissionState {
    // SAFETY: plain queries without arguments.
    if unsafe { ffi::CGPreflightListenEventAccess() } {
        return PermissionState::Granted;
    }
    // SAFETY: as above.
    let access = unsafe { ffi::IOHIDCheckAccess(ffi::kIOHIDRequestTypeListenEvent) };
    hid_access_to_state(access)
}

pub(crate) fn hid_access_to_state(access: u32) -> PermissionState {
    match access {
        ffi::kIOHIDAccessTypeGranted => PermissionState::Granted,
        ffi::kIOHIDAccessTypeDenied => PermissionState::Denied,
        _ => PermissionState::NotDetermined,
    }
}

/// `AVAuthorizationStatus`: 0 not determined, 1 restricted, 2 denied, 3 authorized.
pub(crate) fn av_status_to_state(status: isize) -> PermissionState {
    match status {
        1 => PermissionState::Restricted,
        2 => PermissionState::Denied,
        3 => PermissionState::Granted,
        _ => PermissionState::NotDetermined,
    }
}

/// Address of AVFoundation's `AVMediaTypeAudio` constant, loaded once.
fn av_media_type_audio() -> Option<*const *const AnyObject> {
    static SYMBOL: OnceLock<usize> = OnceLock::new();
    let address = *SYMBOL.get_or_init(|| {
        const PATH: &CStr = c"/System/Library/Frameworks/AVFoundation.framework/AVFoundation";
        // SAFETY: loads a system framework (idempotent) and looks up a data symbol.
        unsafe {
            let handle = ffi::dlopen(PATH.as_ptr(), ffi::RTLD_LAZY);
            if handle.is_null() {
                return 0;
            }
            ffi::dlsym(handle, c"AVMediaTypeAudio".as_ptr()) as usize
        }
    });
    (address != 0).then_some(address as *const *const AnyObject)
}

fn microphone() -> PermissionState {
    let Some(symbol) = av_media_type_audio() else {
        return PermissionState::NotDetermined;
    };
    let Some(class) = AnyClass::get(c"AVCaptureDevice") else {
        return PermissionState::NotDetermined;
    };
    // SAFETY: `symbol` is the address of `AVMediaTypeAudio`, an immortal NSString
    // pointer exported by AVFoundation.
    let media_type = unsafe { *symbol };
    if media_type.is_null() {
        return PermissionState::NotDetermined;
    }
    autoreleasepool(|_| {
        // SAFETY: `+[AVCaptureDevice authorizationStatusForMediaType:]` takes an
        // AVMediaType (NSString) and returns an NSInteger enum; it never prompts.
        let status: isize = unsafe {
            let media_type: &AnyObject = &*media_type;
            msg_send![class, authorizationStatusForMediaType: media_type]
        };
        av_status_to_state(status)
    })
}

/* --------------------------------------------------------------- Globe key */

const GLOBE_DOMAIN: &str = "com.apple.HIToolbox";
const GLOBE_KEY: &str = "AppleFnUsageType";

pub(crate) fn globe_key_action() -> GlobeKeyAction {
    read_globe_action(GLOBE_DOMAIN)
}

/// The Globe key setting as stored in `domain` (the real one is
/// com.apple.HIToolbox; tests use a scratch domain).
fn read_globe_action(domain: &str) -> GlobeKeyAction {
    let key = CFString::new(GLOBE_KEY);
    let domain = CFString::new(domain);
    // SAFETY: live CFStrings; CFPreferencesCopyAppValue returns a +1 value or NULL.
    let raw = unsafe {
        ffi::CFPreferencesAppSynchronize(domain.as_concrete_TypeRef());
        ffi::CFPreferencesCopyAppValue(key.as_concrete_TypeRef(), domain.as_concrete_TypeRef())
    };
    if raw.is_null() {
        return globe_action_from_pref(None);
    }
    // SAFETY: non-null +1 reference that we now own.
    let value = unsafe { CFType::wrap_under_create_rule(raw) };
    match value.downcast::<CFNumber>().and_then(|n| n.to_i64()) {
        Some(n) => globe_action_from_pref(Some(n)),
        None => GlobeKeyAction::Unknown,
    }
}

/// Writes `AppleFnUsageType` in `domain` for this user on any host, then
/// syncs; `None` removes it.
fn write_globe_pref(domain: &str, value: Option<i32>) -> Result<(), PlatformError> {
    let key = CFString::new(GLOBE_KEY);
    let domain = CFString::new(domain);
    let number = value.map(CFNumber::from);
    let raw = number.as_ref().map(|n| n.as_CFTypeRef()).unwrap_or(std::ptr::null());
    // SAFETY: live CF objects for the duration of the calls; the user and host
    // constants are CoreFoundation's own.
    let synced = unsafe {
        ffi::CFPreferencesSetValue(key.as_concrete_TypeRef(), raw, domain.as_concrete_TypeRef(), ffi::kCFPreferencesCurrentUser, ffi::kCFPreferencesAnyHost);
        ffi::CFPreferencesSynchronize(domain.as_concrete_TypeRef(), ffi::kCFPreferencesCurrentUser, ffi::kCFPreferencesAnyHost)
    };
    if synced == 0 {
        return Err(PlatformError::Other("macOS did not save the Globe key setting.".into()));
    }
    Ok(())
}

/// HIToolbox's setter for "Press Globe key to" (0 Do Nothing ... 3 Start
/// Dictation): it validates the value, writes the preference, and broadcasts
/// the change. Private, so it is looked up at run time.
type FnUsageSetter = unsafe extern "C" fn(i32);

fn hitoolbox_setter() -> Option<FnUsageSetter> {
    const HITOOLBOX: &CStr = c"/System/Library/Frameworks/Carbon.framework/Frameworks/HIToolbox.framework/HIToolbox";
    // SAFETY: dlopen of a system framework (already loaded through Carbon, so
    // this only takes a reference) and a symbol lookup; the pointer is used
    // only through the signature read from the code: one int argument.
    unsafe {
        let handle = ffi::dlopen(HITOOLBOX.as_ptr(), ffi::RTLD_LAZY);
        if handle.is_null() {
            return None;
        }
        let symbol = ffi::dlsym(handle, c"TISUpdateFnUsageType".as_ptr());
        (!symbol.is_null()).then(|| std::mem::transmute::<*mut std::ffi::c_void, FnUsageSetter>(symbol))
    }
}

/// Sets "Press Globe key to" to Do Nothing for this user, so fn reaches only
/// FlowShip, then reads it back. Changes the person's system setting: only
/// call it when they asked (the onboarding and Settings button).
pub(crate) fn fix_globe_key() -> Result<GlobeKeyAction, PlatformError> {
    set_globe_do_nothing(GLOBE_DOMAIN, hitoolbox_setter())
}

/// The fix against any preferences domain: HIToolbox's setter when there is
/// one (it always writes the real domain), else a preference write. Then the
/// reader has to agree, or it is an error.
fn set_globe_do_nothing(domain: &str, setter: Option<FnUsageSetter>) -> Result<GlobeKeyAction, PlatformError> {
    match setter {
        // SAFETY: the setter takes one int and validates it (0 to 3).
        Some(set) => unsafe { set(0) },
        None => {
            log::info!("HIToolbox's Globe key setter was not found; writing the preference (may need a new login to take effect)");
            write_globe_pref(domain, Some(0))?;
        }
    }
    match read_globe_action(domain) {
        GlobeKeyAction::DoNothing => Ok(GlobeKeyAction::DoNothing),
        other => Err(PlatformError::Other(format!("The Globe key setting did not change (it reads {other:?}). Set it in System Settings, Keyboard."))),
    }
}

/// Maps `AppleFnUsageType`: 0 Do Nothing, 1 Change Input Source, 2 Show Emoji
/// & Symbols, 3 Start Dictation (macos-defaults.netlify.app, nix-darwin). An
/// unset key means the system default, which is Show Emoji & Symbols on
/// current macOS (nix-darwin; the key was unset on a macOS 27.2.1 machine).
pub(crate) fn globe_action_from_pref(value: Option<i64>) -> GlobeKeyAction {
    // Kept in step with HIToolbox's own TISGetFnUsageType (checked in the tests).
    match value {
        None => GlobeKeyAction::Emoji,
        Some(0) => GlobeKeyAction::DoNothing,
        Some(1) => GlobeKeyAction::InputSource,
        Some(2) => GlobeKeyAction::Emoji,
        Some(3) => GlobeKeyAction::Dictation,
        Some(_) => GlobeKeyAction::Unknown,
    }
}

/* -------------------------------------------------------- Settings panes */

/// System Settings deep links, verified on macOS 27.2 except `?Dictation`,
/// whose anchor is unconfirmed (an unknown anchor still opens Keyboard settings).
pub(crate) fn settings_url(pane: SettingsPane) -> &'static str {
    match pane {
        SettingsPane::Microphone => "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?Privacy_Microphone",
        SettingsPane::Accessibility => "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?Privacy_Accessibility",
        SettingsPane::InputMonitoring => "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?Privacy_ListenEvent",
        SettingsPane::Automation => "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?Privacy_Automation",
        SettingsPane::Keyboard => "x-apple.systempreferences:com.apple.Keyboard-Settings.extension",
        SettingsPane::SpeechAndDictation => "x-apple.systempreferences:com.apple.Keyboard-Settings.extension?Dictation",
        SettingsPane::ScreenRecording => "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?Privacy_ScreenCapture",
        SettingsPane::Contacts => "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?Privacy_Contacts",
        SettingsPane::FullDiskAccess => "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?Privacy_AllFiles",
    }
}

pub(crate) fn open_settings_pane(pane: SettingsPane) -> Result<(), PlatformError> {
    let url = settings_url(pane);
    let opened = autoreleasepool(|_| NSURL::URLWithString(&NSString::from_str(url)).is_some_and(|ns_url| NSWorkspace::sharedWorkspace().openURL(&ns_url)));
    if opened {
        return Ok(());
    }
    // Fallback: the `open` tool exits as soon as the URL is handed off.
    match Command::new("/usr/bin/open").arg(url).status() {
        Ok(status) if status.success() => Ok(()),
        Ok(status) => Err(PlatformError::Other(format!("could not open System Settings ({status})"))),
        Err(error) => Err(PlatformError::Other(format!("could not open System Settings: {error}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn globe_preference_mapping() {
        assert_eq!(globe_action_from_pref(Some(0)), GlobeKeyAction::DoNothing);
        assert_eq!(globe_action_from_pref(Some(1)), GlobeKeyAction::InputSource);
        assert_eq!(globe_action_from_pref(Some(2)), GlobeKeyAction::Emoji);
        assert_eq!(globe_action_from_pref(Some(3)), GlobeKeyAction::Dictation);
        assert_eq!(globe_action_from_pref(Some(9)), GlobeKeyAction::Unknown);
        assert_eq!(globe_action_from_pref(None), GlobeKeyAction::Emoji);
    }

    /// HIToolbox's own getter, for checking the reader against it.
    fn hitoolbox_value() -> Option<i32> {
        const HITOOLBOX: &CStr = c"/System/Library/Frameworks/Carbon.framework/Frameworks/HIToolbox.framework/HIToolbox";
        // SAFETY: a lookup and a call of a function that takes nothing and returns an int.
        unsafe {
            let handle = ffi::dlopen(HITOOLBOX.as_ptr(), ffi::RTLD_LAZY);
            let symbol = ffi::dlsym(handle, c"TISGetFnUsageType".as_ptr());
            if symbol.is_null() {
                return None;
            }
            let get = std::mem::transmute::<*mut std::ffi::c_void, unsafe extern "C" fn() -> i32>(symbol);
            Some(get())
        }
    }

    /// Whether this user has a stored Globe key setting at all.
    fn globe_setting_is_stored() -> bool {
        let key = CFString::new(GLOBE_KEY);
        let domain = CFString::new(GLOBE_DOMAIN);
        // SAFETY: live CFStrings; the +1 value, if any, is released by the wrapper.
        let raw = unsafe {
            ffi::CFPreferencesAppSynchronize(domain.as_concrete_TypeRef());
            ffi::CFPreferencesCopyAppValue(key.as_concrete_TypeRef(), domain.as_concrete_TypeRef())
        };
        if raw.is_null() {
            return false;
        }
        // SAFETY: non-null +1 reference that we now own.
        drop(unsafe { CFType::wrap_under_create_rule(raw) });
        true
    }

    /// Reads only: the reader agrees with HIToolbox about this Mac's setting.
    #[test]
    fn the_globe_reader_agrees_with_hitoolbox() {
        let ours = globe_key_action();
        assert_ne!(ours, GlobeKeyAction::Unknown);
        // Compared when a setting is stored. With none stored, what the system falls back to depends on the
        // machine: a Mac with a Globe key opens the emoji picker, and a virtual machine without that key (a
        // CI runner) reports "do nothing". The stored values are what FlowShip reads and writes.
        if let Some(theirs) = hitoolbox_value()
            && globe_setting_is_stored()
        {
            assert_eq!(globe_action_from_pref(Some(i64::from(theirs))), ours, "HIToolbox says {theirs}");
        }
        assert!(hitoolbox_setter().is_some(), "the setter Keyboard settings uses is there on this macOS");
    }

    /// The scratch domain the fake setter below writes to.
    static SCRATCH: std::sync::OnceLock<String> = std::sync::OnceLock::new();

    unsafe extern "C" fn fake_setter(value: i32) {
        write_globe_pref(SCRATCH.get().unwrap(), Some(value)).unwrap();
    }

    unsafe extern "C" fn broken_setter(_value: i32) {}

    /// The fix against a scratch preferences domain, never the real one.
    #[test]
    fn the_globe_fix_writes_and_checks_in_a_scratch_domain() {
        // An absolute path as the domain keeps the scratch plist out of ~/Library/Preferences.
        let dir = std::env::temp_dir().join(format!("flowship-globe-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let domain = SCRATCH.get_or_init(|| dir.join("scratch").to_string_lossy().into_owned()).clone();
        assert_ne!(domain, GLOBE_DOMAIN);
        let before = globe_key_action();
        // Unset reads as the system default, Show Emoji and Symbols.
        assert_eq!(read_globe_action(&domain), GlobeKeyAction::Emoji);
        // The fallback: a preference write, read back.
        write_globe_pref(&domain, Some(3)).unwrap();
        assert_eq!(read_globe_action(&domain), GlobeKeyAction::Dictation);
        assert_eq!(set_globe_do_nothing(&domain, None).unwrap(), GlobeKeyAction::DoNothing);
        // A setter in HIToolbox's shape that writes this domain.
        write_globe_pref(&domain, Some(2)).unwrap();
        assert_eq!(set_globe_do_nothing(&domain, Some(fake_setter)).unwrap(), GlobeKeyAction::DoNothing);
        // A setter that changes nothing is caught by the read-back.
        write_globe_pref(&domain, Some(1)).unwrap();
        let err = set_globe_do_nothing(&domain, Some(broken_setter)).unwrap_err();
        assert!(err.to_string().contains("did not change"), "{err}");
        write_globe_pref(&domain, None).unwrap();
        assert_eq!(read_globe_action(&domain), GlobeKeyAction::Emoji);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(globe_key_action(), before, "the real setting was not touched");
    }

    /// Live: sets this Mac's "Press Globe key to" to Do Nothing through
    /// HIToolbox, checks it with the reader and with HIToolbox, then puts the
    /// old value back (set FLOWSHIP_TEST_KEEP_GLOBE=1 to keep Do Nothing). It
    /// changes a system setting, so run it only with the person's OK.
    /// `cargo test -p flowship live_fix_globe_key -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn live_fix_globe_key() {
        let setter = hitoolbox_setter().expect("TISUpdateFnUsageType");
        let old = hitoolbox_value().expect("TISGetFnUsageType");
        println!("before: {:?} (HIToolbox {old})", globe_key_action());
        assert_eq!(fix_globe_key().unwrap(), GlobeKeyAction::DoNothing);
        assert_eq!(hitoolbox_value(), Some(0));
        println!("after: {:?}; press the Globe key now to check it does nothing", globe_key_action());
        if std::env::var_os("FLOWSHIP_TEST_KEEP_GLOBE").is_none() {
            // SAFETY: as in set_globe_do_nothing; `old` came from HIToolbox (0 to 3).
            unsafe { setter(old) };
            println!("restored: {:?}", globe_key_action());
        }
    }

    #[test]
    fn settings_links() {
        assert!(settings_url(SettingsPane::Accessibility).ends_with("?Privacy_Accessibility"));
        assert!(settings_url(SettingsPane::InputMonitoring).ends_with("?Privacy_ListenEvent"));
        assert!(settings_url(SettingsPane::Microphone).ends_with("?Privacy_Microphone"));
        assert!(settings_url(SettingsPane::Automation).ends_with("?Privacy_Automation"));
        assert_eq!(settings_url(SettingsPane::Keyboard), "x-apple.systempreferences:com.apple.Keyboard-Settings.extension");
        assert!(settings_url(SettingsPane::ScreenRecording).ends_with("?Privacy_ScreenCapture"));
        assert!(settings_url(SettingsPane::Contacts).ends_with("?Privacy_Contacts"));
        assert!(settings_url(SettingsPane::FullDiskAccess).ends_with("?Privacy_AllFiles"));
        for pane in [
            SettingsPane::Microphone,
            SettingsPane::Accessibility,
            SettingsPane::InputMonitoring,
            SettingsPane::Automation,
            SettingsPane::Keyboard,
            SettingsPane::SpeechAndDictation,
            SettingsPane::ScreenRecording,
            SettingsPane::Contacts,
            SettingsPane::FullDiskAccess,
        ] {
            assert!(settings_url(pane).starts_with("x-apple.systempreferences:"));
        }
    }

    #[test]
    fn permission_mappings() {
        assert_eq!(hid_access_to_state(0), PermissionState::Granted);
        assert_eq!(hid_access_to_state(1), PermissionState::Denied);
        assert_eq!(hid_access_to_state(2), PermissionState::NotDetermined);
        assert_eq!(av_status_to_state(0), PermissionState::NotDetermined);
        assert_eq!(av_status_to_state(1), PermissionState::Restricted);
        assert_eq!(av_status_to_state(2), PermissionState::Denied);
        assert_eq!(av_status_to_state(3), PermissionState::Granted);
    }
}
