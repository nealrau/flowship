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
    }
}

fn accessibility(prompt: bool) -> PermissionState {
    // SAFETY: reading an immutable CFString constant exported by HIServices.
    let key =
        unsafe { CFString::wrap_under_get_rule(accessibility_sys::kAXTrustedCheckOptionPrompt) };
    let options =
        CFDictionary::from_CFType_pairs(&[(key.as_CFType(), CFBoolean::from(prompt).as_CFType())]);
    // SAFETY: `options` is a live CFDictionary for the duration of the call.
    let trusted =
        unsafe { accessibility_sys::AXIsProcessTrustedWithOptions(options.as_concrete_TypeRef()) };
    if trusted {
        PermissionState::Granted
    } else {
        PermissionState::NotDetermined
    }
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

pub(crate) fn globe_key_action() -> GlobeKeyAction {
    let key = CFString::from_static_string("AppleFnUsageType");
    let domain = CFString::from_static_string("com.apple.HIToolbox");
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

/// Maps `AppleFnUsageType`: 0 Do Nothing, 1 Change Input Source, 2 Show Emoji
/// & Symbols, 3 Start Dictation (macos-defaults.netlify.app, nix-darwin). An
/// unset key means the system default, which is Show Emoji & Symbols on
/// current macOS (nix-darwin; the key was unset on a macOS 27.2.1 machine).
pub(crate) fn globe_action_from_pref(value: Option<i64>) -> GlobeKeyAction {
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
        SettingsPane::Microphone => {
            "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?Privacy_Microphone"
        }
        SettingsPane::Accessibility => {
            "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?Privacy_Accessibility"
        }
        SettingsPane::InputMonitoring => {
            "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?Privacy_ListenEvent"
        }
        SettingsPane::Automation => {
            "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?Privacy_Automation"
        }
        SettingsPane::Keyboard => "x-apple.systempreferences:com.apple.Keyboard-Settings.extension",
        SettingsPane::SpeechAndDictation => {
            "x-apple.systempreferences:com.apple.Keyboard-Settings.extension?Dictation"
        }
    }
}

pub(crate) fn open_settings_pane(pane: SettingsPane) -> Result<(), PlatformError> {
    let url = settings_url(pane);
    let opened = autoreleasepool(|_| {
        NSURL::URLWithString(&NSString::from_str(url))
            .is_some_and(|ns_url| NSWorkspace::sharedWorkspace().openURL(&ns_url))
    });
    if opened {
        return Ok(());
    }
    // Fallback: the `open` tool exits as soon as the URL is handed off.
    match Command::new("/usr/bin/open").arg(url).status() {
        Ok(status) if status.success() => Ok(()),
        Ok(status) => Err(PlatformError::Other(format!(
            "could not open System Settings ({status})"
        ))),
        Err(error) => Err(PlatformError::Other(format!(
            "could not open System Settings: {error}"
        ))),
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

    #[test]
    fn settings_links() {
        assert!(settings_url(SettingsPane::Accessibility).ends_with("?Privacy_Accessibility"));
        assert!(settings_url(SettingsPane::InputMonitoring).ends_with("?Privacy_ListenEvent"));
        assert!(settings_url(SettingsPane::Microphone).ends_with("?Privacy_Microphone"));
        assert!(settings_url(SettingsPane::Automation).ends_with("?Privacy_Automation"));
        assert_eq!(
            settings_url(SettingsPane::Keyboard),
            "x-apple.systempreferences:com.apple.Keyboard-Settings.extension"
        );
        for pane in [
            SettingsPane::Microphone,
            SettingsPane::Accessibility,
            SettingsPane::InputMonitoring,
            SettingsPane::Automation,
            SettingsPane::Keyboard,
            SettingsPane::SpeechAndDictation,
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
