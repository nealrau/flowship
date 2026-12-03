//! Permissions, Settings pages and the default browser (Windows, experimental).
//!
//! - Windows has no per-app grants for global keyboard hooks, input injection
//!   or UI Automation, so those report `Granted`.
//! - Microphone reads the privacy switches FlowShip is subject to (a desktop,
//!   non-packaged app): `HKLM\...\ConsentStore\microphone` (device-wide, set by
//!   an administrator), `HKCU\...\ConsentStore\microphone` (the user's switch)
//!   and its `NonPackaged` subkey ("Let desktop apps access your microphone").
//! - Settings pages open through `ShellExecuteW` with `ms-settings:` URIs.
//! - Default browser: `UserChoice\ProgId` for https, mapped to a friendly name;
//!   `AppInfo.id` is the browser's executable from `HKCR\<ProgId>\shell\open\command`.

use ::windows::Win32::System::Registry::{
    HKEY_CLASSES_ROOT, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE,
};
use ::windows::Win32::UI::Shell::ShellExecuteW;
use ::windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use ::windows::core::{PCWSTR, w};

use super::super::{
    AppInfo, GlobeKeyAction, PermissionKind, PermissionState, PlatformError, SettingsPane,
};
use super::util::{file_stem, reg_string, wide};

const MICROPHONE_CONSENT: &str =
    r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone";
const HTTPS_USER_CHOICE: &str =
    r"Software\Microsoft\Windows\Shell\Associations\UrlAssociations\https\UserChoice";

pub(crate) fn permission_state(kind: PermissionKind) -> PermissionState {
    match kind {
        PermissionKind::Microphone => microphone(),
        PermissionKind::Accessibility
        | PermissionKind::InputMonitoring
        | PermissionKind::Automation => PermissionState::Granted,
    }
}

/// Windows shows no prompt for desktop apps; this reports the current state.
pub(crate) fn request_permission(kind: PermissionKind) -> PermissionState {
    permission_state(kind)
}

pub(crate) fn globe_key_action() -> GlobeKeyAction {
    GlobeKeyAction::NotApplicable
}

pub(crate) fn fix_globe_key() -> Result<GlobeKeyAction, PlatformError> {
    Ok(GlobeKeyAction::NotApplicable)
}

pub(crate) fn open_settings_pane(pane: SettingsPane) -> Result<(), PlatformError> {
    let uri = wide(settings_uri(pane));
    // SAFETY: NUL-terminated strings that outlive the call; no owner window.
    let result = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(uri.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    // ShellExecute returns a value greater than 32 on success.
    if result.0 as isize > 32 {
        Ok(())
    } else {
        Err(PlatformError::Other(format!(
            "could not open Settings (code {})",
            result.0 as isize
        )))
    }
}

pub(crate) fn default_browser() -> Option<AppInfo> {
    let prog_id = reg_string(HKEY_CURRENT_USER, HTTPS_USER_CHOICE, "ProgId")?;
    let command = reg_string(
        HKEY_CLASSES_ROOT,
        &format!(r"{prog_id}\shell\open\command"),
        "",
    );
    let exe = command.as_deref().and_then(exe_from_command);
    let name = prog_id_display_name(&prog_id)
        .map(str::to_string)
        .or_else(|| exe.as_deref().map(file_stem))
        .unwrap_or_else(|| prog_id.clone());
    Some(AppInfo {
        id: exe.unwrap_or(prog_id),
        name,
    })
}

fn microphone() -> PermissionState {
    let machine = reg_string(HKEY_LOCAL_MACHINE, MICROPHONE_CONSENT, "Value");
    let user = reg_string(HKEY_CURRENT_USER, MICROPHONE_CONSENT, "Value");
    let desktop = reg_string(
        HKEY_CURRENT_USER,
        &format!(r"{MICROPHONE_CONSENT}\NonPackaged"),
        "Value",
    );
    microphone_from_consent(machine.as_deref(), user.as_deref(), desktop.as_deref())
}

/* ------------------------------------------------- pure, unit-tested logic */

pub(crate) fn settings_uri(pane: SettingsPane) -> &'static str {
    match pane {
        SettingsPane::Microphone => "ms-settings:privacy-microphone",
        SettingsPane::Keyboard => "ms-settings:keyboard",
        SettingsPane::SpeechAndDictation => "ms-settings:speech",
        SettingsPane::Accessibility | SettingsPane::InputMonitoring | SettingsPane::Automation => {
            "ms-settings:privacy"
        }
    }
}

/// Maps the three consent switches ("Allow" / "Deny" / missing) to a state.
pub(crate) fn microphone_from_consent(
    machine: Option<&str>,
    user: Option<&str>,
    desktop_apps: Option<&str>,
) -> PermissionState {
    let is = |value: Option<&str>, wanted: &str| {
        value.is_some_and(|v| v.trim().eq_ignore_ascii_case(wanted))
    };
    if is(machine, "Deny") {
        return PermissionState::Restricted;
    }
    if is(user, "Deny") || is(desktop_apps, "Deny") {
        return PermissionState::Denied;
    }
    if is(user, "Allow") && (desktop_apps.is_none() || is(desktop_apps, "Allow")) {
        return PermissionState::Granted;
    }
    PermissionState::NotDetermined
}

/// Friendly names for common https ProgIds.
pub(crate) fn prog_id_display_name(prog_id: &str) -> Option<&'static str> {
    let exact = match prog_id {
        "ChromeHTML" => Some("Google Chrome"),
        "ChromeBHTML" => Some("Google Chrome Beta"),
        "ChromeDHTML" => Some("Google Chrome Dev"),
        "ChromeSSHTM" => Some("Google Chrome Canary"),
        "ChromiumHTM" => Some("Chromium"),
        "MSEdgeHTM" => Some("Microsoft Edge"),
        "MSEdgeBHTML" => Some("Microsoft Edge Beta"),
        "MSEdgeDHTML" => Some("Microsoft Edge Dev"),
        "MSEdgeCHTML" => Some("Microsoft Edge Canary"),
        "AppXq0fevzme2pys62n3e0fbqa7peapykr8v" => Some("Microsoft Edge"),
        "IE.HTTPS" => Some("Internet Explorer"),
        "BraveHTML" => Some("Brave"),
        "BraveBHTML" => Some("Brave Beta"),
        "BraveSSHTM" => Some("Brave Nightly"),
        "OperaStable" => Some("Opera"),
        "Opera GXStable" => Some("Opera GX"),
        "YandexHTML" => Some("Yandex Browser"),
        _ => None,
    };
    if exact.is_some() {
        return exact;
    }
    const PREFIXES: [(&str, &str); 5] = [
        ("FirefoxURL", "Firefox"),
        ("FirefoxHTML", "Firefox"),
        ("VivaldiHTM", "Vivaldi"),
        ("LibreWolfHTM", "LibreWolf"),
        ("WaterfoxURL", "Waterfox"),
    ];
    PREFIXES
        .iter()
        .find(|(prefix, _)| prog_id.starts_with(prefix))
        .map(|(_, name)| *name)
}

/// The executable in a shell `open` command such as
/// `"C:\Program Files\App\app.exe" --single-argument %1`.
pub(crate) fn exe_from_command(command: &str) -> Option<String> {
    let command = command.trim();
    if let Some(rest) = command.strip_prefix('"') {
        let end = rest.find('"')?;
        let path = &rest[..end];
        return (!path.is_empty()).then(|| path.to_string());
    }
    let lower = command.to_ascii_lowercase();
    let end = lower.find(".exe")? + ".exe".len();
    Some(command[..end].to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_uris() {
        assert_eq!(
            settings_uri(SettingsPane::Microphone),
            "ms-settings:privacy-microphone"
        );
        assert_eq!(settings_uri(SettingsPane::Keyboard), "ms-settings:keyboard");
        assert_eq!(
            settings_uri(SettingsPane::SpeechAndDictation),
            "ms-settings:speech"
        );
        assert_eq!(
            settings_uri(SettingsPane::Accessibility),
            "ms-settings:privacy"
        );
        assert_eq!(
            settings_uri(SettingsPane::InputMonitoring),
            "ms-settings:privacy"
        );
        assert_eq!(
            settings_uri(SettingsPane::Automation),
            "ms-settings:privacy"
        );
    }

    #[test]
    fn microphone_consent() {
        use PermissionState::*;
        assert_eq!(
            microphone_from_consent(Some("Deny"), Some("Allow"), Some("Allow")),
            Restricted
        );
        assert_eq!(
            microphone_from_consent(Some("Allow"), Some("Deny"), None),
            Denied
        );
        assert_eq!(
            microphone_from_consent(None, Some("Allow"), Some("Deny")),
            Denied
        );
        assert_eq!(
            microphone_from_consent(Some("Allow"), Some("Allow"), Some("Allow")),
            Granted
        );
        assert_eq!(microphone_from_consent(None, Some("allow"), None), Granted);
        assert_eq!(microphone_from_consent(None, None, None), NotDetermined);
        assert_eq!(
            microphone_from_consent(None, Some("Prompt"), None),
            NotDetermined
        );
    }

    #[test]
    fn prog_ids() {
        assert_eq!(prog_id_display_name("ChromeHTML"), Some("Google Chrome"));
        assert_eq!(prog_id_display_name("MSEdgeHTM"), Some("Microsoft Edge"));
        assert_eq!(
            prog_id_display_name("FirefoxURL-308046B0AF4A39CB"),
            Some("Firefox")
        );
        assert_eq!(prog_id_display_name("VivaldiHTM.ABCDEF"), Some("Vivaldi"));
        assert_eq!(prog_id_display_name("BraveHTML"), Some("Brave"));
        assert_eq!(prog_id_display_name("SomethingElse"), None);
    }

    #[test]
    fn commands() {
        assert_eq!(
            exe_from_command(
                r#""C:\Program Files\Google\Chrome\Application\chrome.exe" --single-argument %1"#
            )
            .as_deref(),
            Some(r"C:\Program Files\Google\Chrome\Application\chrome.exe")
        );
        assert_eq!(
            exe_from_command(r"C:\Apps\Browser\browser.EXE %1").as_deref(),
            Some(r"C:\Apps\Browser\browser.EXE")
        );
        assert_eq!(exe_from_command("rundll32 url.dll"), None);
        assert_eq!(exe_from_command(r#""unterminated"#), None);
    }
}
