//! The see-and-act layer on Windows (idea 9): UI Automation. Not verified on
//! hardware; it type-checks against the Windows target (check 9.1) and its
//! pure mappings are unit tested.
//!
//! The rest of `uia` speaks macOS Accessibility names (roles such as
//! "AXButton", actions such as "AXPress"), so this file maps UI Automation
//! control types and patterns onto them; the rules above it (secrets, ids,
//! permits, Flow's cursor, the log) then hold unchanged.
//!
//! - Reading: the control view, depth first, one cross-process round trip
//!   per element with a cache request for every property and pattern used.
//!   Each call is bounded by UI Automation's transaction timeout; a walk stops
//!   after 2.5 s or `max_nodes` elements.
//! - Secrets: `IsPassword` fields become "AXSecureTextField": their values are
//!   never read, and press, value, focus and typing are refused (`password_like`).
//!   `secure_input` is true while a password field has the keyboard.
//! - Acting: patterns only (Invoke, Toggle, SelectionItem, ExpandCollapse,
//!   Value, RangeValue, Scroll, LegacyIAccessible's default action). The
//!   pointer never moves. Classic menu bars are pressed by command id
//!   (`WM_COMMAND`) without opening the menus; other menus are expanded.
//! - Focus: Windows brings a window to the front when one of its elements takes
//!   the focus, so `focus` acts only on the app already in front. In Ghost mode
//!   nothing changes the foreground window or the focus of the user's app:
//!   where a step needs that, Flow says so and does not do it.
//! - Typing: into the front app through dictation's insertion (paste with
//!   clipboard restore), after checking that the target really has the focus.
//!   In the background only into a classic Windows edit control that is its
//!   own window, never a password control: characters posted to any other
//!   window could land in whatever field has the focus inside that app
//!   (Chromium, Electron, WPF and WinUI fields have no window of their own),
//!   and a wrong field is worse than no typing.
//! - Keys: `SendInput` when the app is in front. In the background only plain
//!   keys (no Shift, Ctrl, Alt or Win: modifier state cannot be sent to a
//!   background app) and only to a classic control that is not a password box.
//! - Coordinates: physical pixels of the virtual screen, end to end (frames,
//!   points, hit tests, scrolling, look). Physical pixels are the only space in
//!   which monitors with different scaling never overlap. Flow's cursor overlay
//!   draws in the logical pixels of the main monitor it covers, so every
//!   cursor and frame handed to it goes through `overlay_visual` first
//!   (`platform::windows::to_overlay_space`). A target on another monitor
//!   lands outside the overlay and shows no cursor (parity row "not yet").
//! - Windows refuses input from a normal app into an app running as
//!   administrator; such apps are reported, not silently missed.
//! - Store apps are framed by ApplicationFrameHost.exe; the app behind the
//!   frame is reported (`platform::windows::context::real_app_pid`).

use super::{AppRef, Chord, Frame, Info, Node, Platform, UiaError, WindowRef, menu_title_matches};
use crate::platform::windows as pw;
use std::cell::Cell;
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{INPUT, SendInput};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, EnumWindows, GA_ROOT, GUITHREADINFO, GWL_STYLE, GetAncestor, GetClassNameW, GetForegroundWindow, GetGUIThreadInfo, GetMenu, GetMenuItemCount, GetMenuItemID,
    GetMenuState, GetMenuStringW, GetSubMenu, GetWindowLongW, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, HMENU, HWND_TOP, IsIconic, IsWindowVisible, MENU_ITEM_FLAGS,
    MF_BYPOSITION, MF_DISABLED, MF_GRAYED, PostMessageW, SW_RESTORE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetForegroundWindow, SetWindowPos, ShowWindow, WM_CHAR, WM_COMMAND, WM_KEYDOWN, WM_KEYUP,
    WM_MOUSEHWHEEL, WM_MOUSEWHEEL, WindowFromPoint,
};
use windows::core::{BOOL, BSTR, Interface};

/// A walk of one window stops after this long.
const WALK_BUDGET: Duration = Duration::from_millis(2_500);
const MAX_DEPTH: usize = 60;
/// UI Automation's own limit for one call into the target app.
const TRANSACTION_TIMEOUT_MS: u32 = 500;
/// `WHEEL_DELTA`: one notch of a mouse wheel.
const WHEEL_DELTA: i32 = 120;

/* ----------------------------------------------------------------- handles */

/// What an element id stands for on Windows.
#[derive(Clone)]
pub enum WinHandle {
    Element(Elem),
    /// A classic menu bar item, pressed by its command id.
    Menu {
        hwnd: isize,
        id: u32,
        title: String,
    },
}

/// A UI Automation element. The client objects live in the multithreaded
/// apartment and may be used from any thread that joined it (`com()`).
#[derive(Clone)]
pub struct Elem(IUIAutomationElement);

// SAFETY: UI Automation client objects are free threaded within the MTA, and
// every entry point below joins the MTA before using them.
unsafe impl Send for Elem {}
unsafe impl Sync for Elem {}

struct Automation(IUIAutomation, IUIAutomationCacheRequest, IUIAutomationTreeWalker);
// SAFETY: as for `Elem`.
unsafe impl Send for Automation {}
unsafe impl Sync for Automation {}

#[derive(Default)]
pub struct Win;

thread_local! {
    static COM_READY: Cell<Option<bool>> = const { Cell::new(None) };
}

/// Joins this thread to the multithreaded apartment once. False when the
/// thread is already single-threaded: the shared client objects live in the
/// multithreaded apartment and must not be used there.
fn com() -> bool {
    COM_READY.with(|ready| {
        if let Some(known) = ready.get() {
            return known;
        }
        // SAFETY: COM initialization for this thread; S_FALSE means it was already in the MTA.
        let ok = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
        if !ok {
            log::warn!("uia: this thread is single-threaded for COM; UI Automation is not used on it");
        }
        ready.set(Some(ok));
        ok
    })
}

fn automation() -> Option<&'static Automation> {
    static AUTOMATION: OnceLock<Option<Automation>> = OnceLock::new();
    if !com() {
        return None;
    }
    AUTOMATION
        .get_or_init(|| {
            // SAFETY: COM calls on an MTA thread; the objects are kept for the process.
            unsafe {
                let automation: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER).or_else(|_| CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)).ok()?;
                if let Ok(two) = automation.cast::<IUIAutomation2>() {
                    let _ = two.SetTransactionTimeout(TRANSACTION_TIMEOUT_MS);
                    let _ = two.SetConnectionTimeout(2_000);
                }
                let cache = automation.CreateCacheRequest().ok()?;
                for property in CACHED_PROPERTIES {
                    let _ = cache.AddProperty(*property);
                }
                let walker = automation.ControlViewWalker().ok()?;
                Some(Automation(automation, cache, walker))
            }
        })
        .as_ref()
}

const CACHED_PROPERTIES: &[UIA_PROPERTY_ID] = &[
    UIA_ControlTypePropertyId,
    UIA_NamePropertyId,
    UIA_LocalizedControlTypePropertyId,
    UIA_AutomationIdPropertyId,
    UIA_HelpTextPropertyId,
    UIA_FullDescriptionPropertyId,
    UIA_ItemStatusPropertyId,
    UIA_LabeledByPropertyId,
    UIA_IsEnabledPropertyId,
    UIA_HasKeyboardFocusPropertyId,
    UIA_BoundingRectanglePropertyId,
    UIA_IsPasswordPropertyId,
    UIA_IsOffscreenPropertyId,
    UIA_NativeWindowHandlePropertyId,
    UIA_ProcessIdPropertyId,
    UIA_IsInvokePatternAvailablePropertyId,
    UIA_IsTogglePatternAvailablePropertyId,
    UIA_ToggleToggleStatePropertyId,
    UIA_IsExpandCollapsePatternAvailablePropertyId,
    UIA_IsSelectionItemPatternAvailablePropertyId,
    UIA_SelectionItemIsSelectedPropertyId,
    UIA_IsValuePatternAvailablePropertyId,
    UIA_ValueValuePropertyId,
    UIA_ValueIsReadOnlyPropertyId,
    UIA_IsRangeValuePatternAvailablePropertyId,
    UIA_RangeValueValuePropertyId,
    UIA_RangeValueIsReadOnlyPropertyId,
    UIA_IsScrollPatternAvailablePropertyId,
    UIA_IsLegacyIAccessiblePatternAvailablePropertyId,
    UIA_IsTextPatternAvailablePropertyId,
];

/* ------------------------------------------------------- pure mappings */

/// The macOS role a UI Automation control type reads as, and its subrole.
pub(crate) fn ax_role(control_type: i32, password: bool, editable_combo: bool, toggles: bool) -> (&'static str, &'static str) {
    if password {
        return ("AXTextField", "AXSecureTextField");
    }
    match control_type {
        50000 if toggles => ("AXCheckBox", "AXToggle"),
        50000 | 50031 => ("AXButton", ""),
        50001 => ("AXGroup", ""),
        50002 => ("AXCheckBox", ""),
        50003 if editable_combo => ("AXComboBox", ""),
        50003 => ("AXPopUpButton", ""),
        50004 => ("AXTextField", ""),
        50005 => ("AXLink", ""),
        50006 => ("AXImage", ""),
        50007 => ("AXRow", ""),
        50008 => ("AXList", ""),
        50009 => ("AXMenu", ""),
        50010 => ("AXMenuBar", ""),
        50011 => ("AXMenuItem", ""),
        50012 => ("AXProgressIndicator", ""),
        50013 => ("AXRadioButton", ""),
        50014 => ("AXScrollBar", ""),
        50015 => ("AXSlider", ""),
        50016 => ("AXIncrementor", ""),
        50017 => ("AXStaticText", ""),
        50018 => ("AXTabGroup", ""),
        50019 => ("AXRadioButton", "AXTabButton"),
        50020 => ("AXStaticText", ""),
        50021 => ("AXToolbar", ""),
        50022 => ("AXHelpTag", ""),
        50023 => ("AXOutline", ""),
        50024 => ("AXRow", ""),
        50025 => ("AXUnknown", ""),
        50026 => ("AXGroup", ""),
        50027 => ("AXValueIndicator", ""),
        50028 => ("AXTable", ""),
        50029 => ("AXCell", ""),
        50030 => ("AXWebArea", ""),
        50032 => ("AXWindow", ""),
        50033 => ("AXGroup", ""),
        50034 => ("AXGroup", ""),
        50035 => ("AXCell", ""),
        50036 => ("AXTable", ""),
        50037 => ("AXGroup", ""),
        50038 => ("AXSplitter", ""),
        50039 => ("AXGroup", ""),
        50040 => ("AXHeading", ""),
        _ => ("AXGroup", ""),
    }
}

/// UI Automation patterns as macOS action names.
pub(crate) fn ax_actions(invoke: bool, toggle: bool, expand: bool, select: bool, range: bool, legacy: bool, window: bool) -> Vec<String> {
    let mut out = Vec::new();
    if invoke || toggle || legacy {
        out.push("AXPress".to_string());
    }
    if select {
        out.push("AXPick".to_string());
    }
    if expand {
        out.push("AXShowMenu".to_string());
    }
    if range {
        out.push("AXIncrement".to_string());
        out.push("AXDecrement".to_string());
    }
    if window {
        out.push("AXRaise".to_string());
    }
    out
}

/// A macOS key code (`uia::keys`, ANSI positions) as a Windows virtual key.
pub(crate) fn vk_for_mac_code(code: u16) -> Option<u16> {
    let letters = [
        (0, b'A'),
        (1, b'S'),
        (2, b'D'),
        (3, b'F'),
        (4, b'H'),
        (5, b'G'),
        (6, b'Z'),
        (7, b'X'),
        (8, b'C'),
        (9, b'V'),
        (11, b'B'),
        (12, b'Q'),
        (13, b'W'),
        (14, b'E'),
        (15, b'R'),
        (16, b'Y'),
        (17, b'T'),
        (31, b'O'),
        (32, b'U'),
        (34, b'I'),
        (35, b'P'),
        (37, b'L'),
        (38, b'J'),
        (40, b'K'),
        (45, b'N'),
        (46, b'M'),
    ];
    if let Some((_, c)) = letters.iter().find(|(k, _)| *k == code) {
        return Some(u16::from(*c));
    }
    let digits = [(18, b'1'), (19, b'2'), (20, b'3'), (21, b'4'), (22, b'6'), (23, b'5'), (25, b'9'), (26, b'7'), (28, b'8'), (29, b'0')];
    if let Some((_, c)) = digits.iter().find(|(k, _)| *k == code) {
        return Some(u16::from(*c));
    }
    Some(match code {
        24 => 0xBB, // =
        27 => 0xBD, // -
        30 => 0xDD, // ]
        33 => 0xDB, // [
        39 => 0xDE, // '
        41 => 0xBA, // ;
        42 => 0xDC, // \
        43 => 0xBC, // ,
        44 => 0xBF, // /
        47 => 0xBE, // .
        50 => 0xC0, // `
        36 | 76 => 0x0D,
        48 => 0x09,
        49 => 0x20,
        51 => 0x08,
        117 => 0x2E,
        53 => 0x1B,
        123 => 0x25,
        124 => 0x27,
        125 => 0x28,
        126 => 0x26,
        115 => 0x24,
        119 => 0x23,
        116 => 0x21,
        121 => 0x22,
        122 => 0x70,
        120 => 0x71,
        99 => 0x72,
        118 => 0x73,
        96 => 0x74,
        97 => 0x75,
        98 => 0x76,
        100 => 0x77,
        101 => 0x78,
        109 => 0x79,
        103 => 0x7A,
        111 => 0x7B,
        105 => 0x7C,
        107 => 0x7D,
        113 => 0x7E,
        _ => return None,
    })
}

/// Modifier keys a chord needs on Windows: Command and Control are Ctrl,
/// Option is Alt. The fn flag has no Windows key and is dropped.
pub(crate) fn modifier_vks(flags: u64) -> Vec<u16> {
    use super::keys::{COMMAND, CONTROL, OPTION, SHIFT};
    let mut out = Vec::new();
    if flags & (COMMAND | CONTROL) != 0 {
        out.push(0x11);
    }
    if flags & OPTION != 0 {
        out.push(0x12);
    }
    if flags & SHIFT != 0 {
        out.push(0x10);
    }
    out
}

/// A menu title as the user reads it: "&File\tCtrl+F" is "File".
pub(crate) fn menu_text(raw: &str) -> String {
    let label = raw.split('\t').next().unwrap_or(raw);
    let mut out = String::new();
    let mut chars = label.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '&' {
            if chars.peek() == Some(&'&') {
                out.push('&');
                chars.next();
            }
            continue;
        }
        out.push(c);
    }
    out.trim().to_string()
}

/// Friendly names for common executables (the file name otherwise).
pub(crate) fn friendly_name(stem: &str) -> String {
    let known = match stem.to_ascii_lowercase().as_str() {
        "chrome" => "Google Chrome",
        "msedge" => "Microsoft Edge",
        "firefox" => "Firefox",
        "brave" => "Brave",
        "explorer" => "File Explorer",
        "notepad" => "Notepad",
        "winword" => "Word",
        "excel" => "Excel",
        "powerpnt" => "PowerPoint",
        "outlook" | "olk" => "Outlook",
        "onenote" => "OneNote",
        "code" => "Visual Studio Code",
        "ms-teams" | "teams" => "Microsoft Teams",
        "systemsettings" => "Settings",
        "calculatorapp" => "Calculator",
        "windowsterminal" => "Terminal",
        "mspaint" => "Paint",
        _ => "",
    };
    if known.is_empty() { stem.to_string() } else { known.to_string() }
}

/* --------------------------------------------------------- system helpers */

fn hwnd(value: isize) -> HWND {
    HWND(value as *mut std::ffi::c_void)
}

fn window_pid(window: HWND) -> u32 {
    let mut pid = 0u32;
    // SAFETY: plain query on a window handle.
    unsafe { GetWindowThreadProcessId(window, Some(&mut pid)) };
    pw::context::real_app_pid(window, pid)
}

fn window_title(window: HWND) -> String {
    // SAFETY: plain queries; the buffer bounds the copy.
    unsafe {
        let len = GetWindowTextLengthW(window).clamp(0, 4096);
        let mut buffer = vec![0u16; len as usize + 1];
        let copied = GetWindowTextW(window, &mut buffer).max(0) as usize;
        String::from_utf16_lossy(&buffer[..copied.min(buffer.len())])
    }
}

/// A rectangle in physical pixels as a frame (the see-and-act layer's space on Windows).
fn frame_of(rect: RECT) -> Option<Frame> {
    let (x, y, w, h) = pw::geometry::logical_frame((rect.left, rect.top, rect.right, rect.bottom), 1.0);
    (w > 0.0 || h > 0.0).then_some([x, y, w, h])
}

/// A point of the see-and-act layer (physical pixels) for Win32 calls.
fn to_point(x: f64, y: f64) -> POINT {
    POINT { x: x.round() as i32, y: y.round() as i32 }
}

/// Flow's cursor and its target frame, from this layer's physical pixels to
/// the logical space the cursor overlay draws in. Everything this layer hands
/// to the overlay goes through here (the visual hook in `UiaState::new`).
pub(crate) fn overlay_visual(visual: &crate::agent::AgentVisual) -> crate::agent::AgentVisual {
    pw::convert_visual(visual, pw::to_overlay_space)
}

/// Visible top-level windows of a process, front to back.
fn windows_of(pid: u32) -> Vec<HWND> {
    struct Search {
        pid: u32,
        found: Vec<isize>,
    }
    unsafe extern "system" fn visit(window: HWND, data: LPARAM) -> BOOL {
        // SAFETY: `data` is the `Search` below, alive for the EnumWindows call.
        let search = unsafe { &mut *(data.0 as *mut Search) };
        // SAFETY: plain queries on a window handle from the system.
        let visible = unsafe { IsWindowVisible(window).as_bool() };
        if visible && window_pid(window) == search.pid {
            search.found.push(window.0 as isize);
        }
        true.into()
    }
    let mut search = Search { pid, found: Vec::new() };
    // SAFETY: the callback runs only during this call, while `search` lives.
    let _ = unsafe { EnumWindows(Some(visit), LPARAM(&mut search as *mut Search as isize)) };
    search.found.into_iter().map(hwnd).collect()
}

/// Every process with a visible top-level window: (pid, exe path).
fn apps_with_windows() -> Vec<(u32, String)> {
    unsafe extern "system" fn visit(window: HWND, data: LPARAM) -> BOOL {
        // SAFETY: `data` is the Vec below, alive for the EnumWindows call.
        let found = unsafe { &mut *(data.0 as *mut Vec<u32>) };
        // SAFETY: plain query.
        if unsafe { IsWindowVisible(window).as_bool() } && unsafe { GetWindowTextLengthW(window) } > 0 {
            let pid = window_pid(window);
            if !found.contains(&pid) {
                found.push(pid);
            }
        }
        true.into()
    }
    let mut pids: Vec<u32> = Vec::new();
    // SAFETY: the callback runs only during this call, while `pids` lives.
    let _ = unsafe { EnumWindows(Some(visit), LPARAM(&mut pids as *mut Vec<u32> as isize)) };
    pids.into_iter().map(|pid| (pid, pw::context::exe_path(pid))).filter(|(_, path)| !path.is_empty()).collect()
}

fn app_ref(pid: u32) -> Option<AppRef> {
    let path = pw::context::exe_path(pid);
    if path.is_empty() {
        return None;
    }
    let stem = path.rsplit(['\\', '/']).next().unwrap_or(&path).trim_end_matches(".exe").trim_end_matches(".EXE").to_string();
    Some(AppRef { name: friendly_name(&stem), bundle_id: path, pid: pid as i32 })
}

fn own_pid() -> u32 {
    std::process::id()
}

/// Refuses an app Windows keeps FlowShip from (`rights::blocked_by_elevation`, tested on the Mac).
fn elevated_refusal(pid: i32) -> Result<(), UiaError> {
    let theirs = pw::insert::process_elevated(pid as u32);
    let ours = pw::insert::process_elevated(own_pid());
    if pw::rights::blocked_by_elevation(theirs, ours) {
        return Err(UiaError::NotPossible(pw::rights::ELEVATED_APP.into()));
    }
    Ok(())
}

fn fail(what: &str, e: windows::core::Error) -> UiaError {
    UiaError::Failed(format!("{what} did not work ({}).", e.message()))
}

/// Gives FlowShip the right to bring another window forward: Windows only
/// lets the app with the last input do that, so an unassigned key is sent first.
fn allow_foreground() {
    let inputs = [pw::keys::key_input(pw::keys::vk::MASK_KEY, false), pw::keys::key_input(pw::keys::vk::MASK_KEY, true)];
    // SAFETY: a valid INPUT array; ASFW_ANY lets any process take the foreground.
    unsafe {
        let _ = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
        let _ = AllowSetForegroundWindow(u32::MAX);
    }
}

/* ------------------------------------------------------------ element info */

fn cached_bool(element: &IUIAutomationElement, property: UIA_PROPERTY_ID) -> bool {
    // SAFETY: a cached read from a live element.
    unsafe { element.GetCachedPropertyValue(property) }.ok().and_then(|v| bool::try_from(&v).ok()).unwrap_or(false)
}

fn cached_string(element: &IUIAutomationElement, property: UIA_PROPERTY_ID) -> String {
    // SAFETY: a cached read from a live element.
    unsafe { element.GetCachedPropertyValue(property) }.ok().and_then(|v| BSTR::try_from(&v).ok()).map(|b| b.to_string()).unwrap_or_default()
}

fn cached_i32(element: &IUIAutomationElement, property: UIA_PROPERTY_ID) -> Option<i32> {
    // SAFETY: a cached read from a live element.
    unsafe { element.GetCachedPropertyValue(property) }.ok().and_then(|v| i32::try_from(&v).ok())
}

fn cached_f64(element: &IUIAutomationElement, property: UIA_PROPERTY_ID) -> Option<f64> {
    // SAFETY: a cached read from a live element.
    unsafe { element.GetCachedPropertyValue(property) }.ok().and_then(|v| f64::try_from(&v).ok())
}

/// Builds `Info` from an element whose cache holds `CACHED_PROPERTIES`.
fn info_of(element: &IUIAutomationElement) -> Info {
    // SAFETY: cached reads from a live element.
    let control = unsafe { element.CachedControlType() }.map(|c| c.0).unwrap_or(0);
    let password = cached_bool(element, UIA_IsPasswordPropertyId);
    let value_pattern = cached_bool(element, UIA_IsValuePatternAvailablePropertyId);
    let value_read_only = cached_bool(element, UIA_ValueIsReadOnlyPropertyId);
    let toggle = cached_bool(element, UIA_IsTogglePatternAvailablePropertyId);
    let range = cached_bool(element, UIA_IsRangeValuePatternAvailablePropertyId);
    let range_read_only = cached_bool(element, UIA_RangeValueIsReadOnlyPropertyId);
    let select = cached_bool(element, UIA_IsSelectionItemPatternAvailablePropertyId);
    let editable_combo = control == UIA_ComboBoxControlTypeId.0 && value_pattern && !value_read_only;
    let (role, subrole) = ax_role(control, password, editable_combo, toggle);
    let value = if password {
        None
    } else if toggle {
        cached_i32(element, UIA_ToggleToggleStatePropertyId).map(|s| if s == 1 { "1".to_string() } else { "0".to_string() })
    } else if range && !value_pattern {
        cached_f64(element, UIA_RangeValueValuePropertyId).map(|v| format!("{v}"))
    } else if value_pattern {
        Some(cached_string(element, UIA_ValueValuePropertyId))
    } else {
        None
    };
    // SAFETY: cached reads from a live element.
    let frame = unsafe { element.CachedBoundingRectangle() }.ok().and_then(frame_of);
    let actions = ax_actions(
        cached_bool(element, UIA_IsInvokePatternAvailablePropertyId),
        toggle,
        cached_bool(element, UIA_IsExpandCollapsePatternAvailablePropertyId),
        select,
        range && !range_read_only,
        cached_bool(element, UIA_IsLegacyIAccessiblePatternAvailablePropertyId) && matches!(role, "AXButton" | "AXLink" | "AXMenuItem" | "AXCheckBox" | "AXRadioButton"),
        control == UIA_WindowControlTypeId.0,
    );
    Info {
        role: role.to_string(),
        subrole: subrole.to_string(),
        // SAFETY: cached read from a live element.
        title: unsafe { element.CachedName() }.map(|b| b.to_string()).unwrap_or_default(),
        description: description_of(element, control),
        // UI Automation has no placeholder; Chromium exposes it as help text.
        placeholder: String::new(),
        identifier: cached_string(element, UIA_AutomationIdPropertyId),
        help: [cached_string(element, UIA_HelpTextPropertyId), cached_string(element, UIA_ItemStatusPropertyId)].into_iter().filter(|t| !t.trim().is_empty()).collect::<Vec<_>>().join(" "),
        value,
        frame,
        enabled: cached_bool(element, UIA_IsEnabledPropertyId),
        focused: cached_bool(element, UIA_HasKeyboardFocusPropertyId),
        actions,
        value_settable: !password && ((value_pattern && !value_read_only && control != UIA_ComboBoxControlTypeId.0) || editable_combo || (range && !range_read_only)),
        selected: select && cached_bool(element, UIA_SelectionItemIsSelectedPropertyId),
        busy: false,
        role_description: cached_string(element, UIA_LocalizedControlTypePropertyId),
        slot: "",
    }
}

/// The full description and, for fields, the name of the label that names
/// it, so a field labelled "Password" only by a separate label is still a secret.
fn description_of(element: &IUIAutomationElement, control: i32) -> String {
    let mut parts = vec![cached_string(element, UIA_FullDescriptionPropertyId)];
    if matches!(control, 50004 | 50003 | 50030) {
        // SAFETY: a cached reference and one read from the label element.
        if let Ok(label) = unsafe { element.CachedLabeledBy() }
            && let Ok(name) = unsafe { label.CurrentName() }
        {
            parts.push(name.to_string());
        }
    }
    parts.into_iter().filter(|t| !t.trim().is_empty()).collect::<Vec<_>>().join(" ")
}

fn refresh(element: &IUIAutomationElement) -> Option<IUIAutomationElement> {
    let a = automation()?;
    // SAFETY: a fresh cache read of a live (or gone) element.
    unsafe { element.BuildUpdatedCache(&a.1) }.ok()
}

/// The nearest window handle at or above an element.
fn native_window(element: &IUIAutomationElement) -> Option<HWND> {
    let a = automation()?;
    let mut current = element.clone();
    for _ in 0..MAX_DEPTH {
        // SAFETY: plain reads from live elements.
        if let Ok(h) = unsafe { current.CurrentNativeWindowHandle() }
            && !h.0.is_null()
        {
            return Some(h);
        }
        // SAFETY: walking up from a live element.
        current = unsafe { a.2.GetParentElement(&current) }.ok()?;
    }
    None
}

/// The top-level window an element is in.
fn root_window(element: &IUIAutomationElement) -> Option<HWND> {
    // SAFETY: plain query on a window handle from the element.
    native_window(element).map(|w| unsafe { GetAncestor(w, GA_ROOT) })
}

/// True when the element's window is the window in front.
fn in_front(element: &IUIAutomationElement) -> bool {
    // SAFETY: plain query.
    let foreground = unsafe { GetForegroundWindow() };
    !foreground.0.is_null() && root_window(element) == Some(foreground)
}

const BACKGROUND_FOCUS: &str = "Windows brings an app to the front when one of its fields takes the focus. In Ghost mode Flow does not do that, because it would interrupt you. Switch to Watch mode for this step, or bring the app forward yourself.";
const BACKGROUND_TYPE: &str =
    "Windows cannot tell Flow for certain which field of a background app would receive this text, so Flow did not type. Switch to Watch mode for this step, or bring the app forward yourself.";
const BACKGROUND_KEYS: &str =
    "Windows cannot tell Flow for certain which field of a background app would receive these keys, so Flow did not press them. Switch to Watch mode for this step, or bring the app forward yourself.";

/// `ES_PASSWORD`.
const ES_PASSWORD: u32 = 0x20;

/// The class of a window ("Edit", "RICHEDIT50W").
fn class_of(window: HWND) -> String {
    let mut buffer = [0u16; 128];
    // SAFETY: the slice bounds the copy.
    let copied = unsafe { GetClassNameW(window, &mut buffer) }.max(0) as usize;
    String::from_utf16_lossy(&buffer[..copied.min(buffer.len())])
}

/// Classic Windows edit controls: a window per field, so a message to it
/// reaches that field and no other.
pub(crate) fn is_classic_edit_class(class: &str) -> bool {
    let lower = class.to_ascii_lowercase();
    lower == "edit" || lower.starts_with("richedit")
}

/// A classic edit control that is not a password box.
fn classic_text_window(window: HWND) -> bool {
    // SAFETY: plain query on a window handle.
    let style = unsafe { GetWindowLongW(window, GWL_STYLE) } as u32;
    is_classic_edit_class(&class_of(window)) && style & ES_PASSWORD == 0
}

/// The window with the keyboard focus inside an app, when the app is in the background.
fn background_focus_window(pid: u32) -> Option<HWND> {
    for window in windows_of(pid) {
        // SAFETY: plain queries.
        unsafe {
            let thread = GetWindowThreadProcessId(window, None);
            let mut info = GUITHREADINFO { cbSize: std::mem::size_of::<GUITHREADINFO>() as u32, ..Default::default() };
            if GetGUIThreadInfo(thread, &mut info).is_ok() && !info.hwndFocus.0.is_null() {
                return Some(info.hwndFocus);
            }
        }
    }
    None
}

fn pattern<T: Interface>(element: &IUIAutomationElement, id: UIA_PATTERN_ID) -> Option<T> {
    // SAFETY: asks a live element for a pattern interface.
    unsafe { element.GetCurrentPatternAs::<T>(id) }.ok()
}

fn bstr(text: &str) -> BSTR {
    BSTR::from(text)
}

/* ------------------------------------------------------------- the platform */

impl Platform for Win {
    type Handle = WinHandle;

    fn trusted(&self) -> bool {
        // Windows has no permission for UI Automation; it only has to start.
        automation().is_some()
    }

    fn front_app(&self) -> Result<AppRef, UiaError> {
        // SAFETY: plain query.
        let window = unsafe { GetForegroundWindow() };
        if window.0.is_null() {
            return Err(UiaError::NotFound("No app is in front.".into()));
        }
        app_ref(window_pid(window)).ok_or_else(|| UiaError::NotFound("The app in front could not be read.".into()))
    }

    fn find_app(&self, query: &str) -> Result<AppRef, UiaError> {
        let found = if let Some(pid) = query.strip_prefix("pid:").and_then(|p| p.parse::<u32>().ok()) {
            app_ref(pid)
        } else {
            let wanted = query.trim().to_lowercase();
            let apps: Vec<AppRef> = apps_with_windows().into_iter().filter_map(|(pid, _)| app_ref(pid)).collect();
            let stem = |a: &AppRef| a.bundle_id.rsplit(['\\', '/']).next().unwrap_or("").to_lowercase().trim_end_matches(".exe").to_string();
            apps.iter()
                .find(|a| a.name.to_lowercase() == wanted || stem(a) == wanted || a.bundle_id.to_lowercase() == wanted)
                .or_else(|| apps.iter().find(|a| wanted.len() >= 3 && (a.name.to_lowercase().contains(&wanted) || stem(a).contains(&wanted))))
                .cloned()
        };
        let found = found.ok_or_else(|| UiaError::NoApp(query.to_string()))?;
        if found.pid as u32 == own_pid() {
            return Err(UiaError::NoApp(format!("{} (Flow does not work in its own windows)", found.name)));
        }
        Ok(found)
    }

    fn prepare(&self, _app: &AppRef) {
        // Chromium and Electron build their tree for any UI Automation client
        // that asks; nothing has to be switched on as on macOS.
    }

    fn front_window(&self, app: &AppRef) -> Option<(WinHandle, WindowRef)> {
        let a = automation()?;
        // SAFETY: plain query.
        let foreground = unsafe { GetForegroundWindow() };
        let window = if !foreground.0.is_null() && window_pid(foreground) == app.pid as u32 {
            foreground
        } else {
            // SAFETY: plain queries.
            windows_of(app.pid as u32).into_iter().find(|w| unsafe { !IsIconic(*w).as_bool() })?
        };
        // SAFETY: a window handle from the system.
        let element = unsafe { a.0.ElementFromHandle(window) }.ok()?;
        let mut rect = RECT::default();
        // SAFETY: plain query.
        let _ = unsafe { windows::Win32::UI::WindowsAndMessaging::GetWindowRect(window, &mut rect) };
        let frame = frame_of(rect).unwrap_or([0.0; 4]);
        Some((WinHandle::Element(Elem(element)), WindowRef { title: window_title(window), frame }))
    }

    fn same(&self, a: &WinHandle, b: &WinHandle) -> bool {
        match (a, b) {
            (WinHandle::Element(x), WinHandle::Element(y)) => {
                // SAFETY: compares two live elements.
                automation().is_some_and(|au| unsafe { au.0.CompareElements(&x.0, &y.0) }.is_ok_and(|same| same.as_bool()))
            }
            (WinHandle::Menu { hwnd: h1, id: i1, .. }, WinHandle::Menu { hwnd: h2, id: i2, .. }) => h1 == h2 && i1 == i2,
            _ => false,
        }
    }

    fn parent(&self, element: &WinHandle) -> Option<WinHandle> {
        let WinHandle::Element(e) = element else { return None };
        let a = automation()?;
        // SAFETY: one step up from a live element.
        let above = unsafe { a.2.GetParentElement(&e.0) }.ok()?;
        Some(WinHandle::Element(Elem(above)))
    }

    fn hash(&self, h: &WinHandle) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        match h {
            WinHandle::Element(e) => {
                // SAFETY: plain reads from a live element.
                unsafe {
                    e.0.CurrentControlType().map(|c| c.0).unwrap_or(0).hash(&mut hasher);
                    e.0.CurrentAutomationId().map(|s| s.to_string()).unwrap_or_default().hash(&mut hasher);
                    e.0.CurrentName().map(|s| s.to_string()).unwrap_or_default().hash(&mut hasher);
                }
            }
            WinHandle::Menu { hwnd, id, .. } => (hwnd, id).hash(&mut hasher),
        }
        hasher.finish()
    }

    fn walk(&self, root: &WinHandle, max_nodes: usize) -> Vec<Node<WinHandle>> {
        let (Some(a), WinHandle::Element(root)) = (automation(), root) else { return Vec::new() };
        let started = Instant::now();
        let mut out = Vec::new();
        let Some(first) = refresh(&root.0) else { return out };
        // Depth first with an explicit stack: (element, depth).
        let mut stack = vec![(first, 0usize)];
        while let Some((element, depth)) = stack.pop() {
            if out.len() >= max_nodes || started.elapsed() > WALK_BUDGET {
                break;
            }
            out.push(Node { handle: WinHandle::Element(Elem(element.clone())), info: info_of(&element), depth });
            if depth >= MAX_DEPTH {
                continue;
            }
            let mut children = Vec::new();
            // SAFETY: walking a live element's children with the cache request.
            let mut child = unsafe { a.2.GetFirstChildElementBuildCache(&element, &a.1) }.ok();
            while let Some(c) = child {
                if started.elapsed() > WALK_BUDGET || children.len() > 2_000 {
                    break;
                }
                // SAFETY: as above.
                child = unsafe { a.2.GetNextSiblingElementBuildCache(&c, &a.1) }.ok();
                children.push(c);
            }
            for c in children.into_iter().rev() {
                stack.push((c, depth + 1));
            }
        }
        out
    }

    fn read(&self, h: &WinHandle) -> Option<Info> {
        match h {
            WinHandle::Element(e) => {
                let fresh = refresh(&e.0)?;
                Some(info_of(&fresh))
            }
            WinHandle::Menu { hwnd: window, id, title } => {
                let menu_state = menu_item_state(hwnd(*window), *id)?;
                Some(Info { role: "AXMenuItem".into(), title: title.clone(), enabled: menu_state, actions: vec!["AXPress".into()], ..Info::default() })
            }
        }
    }

    fn context(&self, h: &WinHandle) -> String {
        let (Some(a), WinHandle::Element(e)) = (automation(), h) else { return String::new() };
        let mut current = e.0.clone();
        for _ in 0..MAX_DEPTH {
            // SAFETY: walking up from a live element.
            let Ok(parent) = (unsafe { a.2.GetParentElement(&current) }) else { break };
            // SAFETY: plain reads.
            let control = unsafe { parent.CurrentControlType() }.map(|c| c.0).unwrap_or(0);
            if control == UIA_WindowControlTypeId.0 {
                // A dialog: its text lines; a main window: its title.
                // SAFETY: plain reads and a search under a live element.
                unsafe {
                    let title = parent.CurrentName().map(|s| s.to_string()).unwrap_or_default();
                    // A window inside another window is a dialog or sheet.
                    let is_dialog = a.2.GetParentElement(&parent).ok().and_then(|p| p.CurrentControlType().ok()).is_some_and(|c| c == UIA_WindowControlTypeId);
                    if is_dialog
                        && let Ok(condition) = a.0.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(UIA_TextControlTypeId.0))
                        && let Ok(texts) = parent.FindAll(TreeScope_Descendants, &condition)
                    {
                        let count = texts.Length().unwrap_or(0).min(6);
                        let lines: Vec<String> =
                            (0..count).filter_map(|i| texts.GetElement(i).ok()).filter_map(|t| t.CurrentName().ok().map(|s| s.to_string())).filter(|s| !s.trim().is_empty()).collect();
                        if !lines.is_empty() {
                            return lines.join(" ");
                        }
                    }
                    return title;
                }
            }
            current = parent;
        }
        String::new()
    }

    fn focused(&self, app: &AppRef) -> Option<WinHandle> {
        let a = automation()?;
        // SAFETY: plain queries.
        if let Ok(element) = unsafe { a.0.GetFocusedElement() }
            && let Some(window) = native_window(&element)
            && window_pid(window) == app.pid as u32
        {
            return Some(WinHandle::Element(Elem(element)));
        }
        // A background app: the window that has the focus inside it. Its own
        // fields without windows cannot be told apart, so the window itself
        // stands for them (a password box among them is caught in `key`).
        let window = background_focus_window(app.pid as u32)?;
        // SAFETY: a window handle from the system.
        let element = unsafe { a.0.ElementFromHandle(window) }.ok()?;
        Some(WinHandle::Element(Elem(element)))
    }

    fn perform(&self, h: &WinHandle, ax_action: &str) -> Result<(), UiaError> {
        let element = match h {
            WinHandle::Menu { hwnd: window, id, .. } => {
                // SAFETY: posts a menu command to the window that owns the menu.
                return unsafe { PostMessageW(Some(hwnd(*window)), WM_COMMAND, WPARAM(*id as usize), LPARAM(0)) }.map_err(|e| fail("The menu command", e));
            }
            WinHandle::Element(e) => &e.0,
        };
        // SAFETY: plain read.
        elevated_refusal(unsafe { element.CurrentProcessId() }.unwrap_or(0))?;
        // SAFETY: pattern calls on a live element; none moves the pointer.
        unsafe {
            match ax_action {
                "AXPress" => {
                    if let Some(p) = pattern::<IUIAutomationInvokePattern>(element, UIA_InvokePatternId) {
                        return p.Invoke().map_err(|e| fail("The press", e));
                    }
                    if let Some(p) = pattern::<IUIAutomationTogglePattern>(element, UIA_TogglePatternId) {
                        return p.Toggle().map_err(|e| fail("The press", e));
                    }
                    if let Some(p) = pattern::<IUIAutomationSelectionItemPattern>(element, UIA_SelectionItemPatternId) {
                        return p.Select().map_err(|e| fail("The press", e));
                    }
                    if let Some(p) = pattern::<IUIAutomationExpandCollapsePattern>(element, UIA_ExpandCollapsePatternId) {
                        let open = p.CurrentExpandCollapseState().is_ok_and(|s| s == ExpandCollapseState_Expanded);
                        return if open { p.Collapse() } else { p.Expand() }.map_err(|e| fail("The press", e));
                    }
                    if let Some(p) = pattern::<IUIAutomationLegacyIAccessiblePattern>(element, UIA_LegacyIAccessiblePatternId) {
                        return p.DoDefaultAction().map_err(|e| fail("The press", e));
                    }
                    Err(UiaError::NotPossible("That element cannot be pressed.".into()))
                }
                "AXPick" => pattern::<IUIAutomationSelectionItemPattern>(element, UIA_SelectionItemPatternId)
                    .ok_or_else(|| UiaError::NotPossible("That element cannot be picked.".into()))?
                    .Select()
                    .map_err(|e| fail("Picking it", e)),
                "AXShowMenu" => pattern::<IUIAutomationExpandCollapsePattern>(element, UIA_ExpandCollapsePatternId)
                    .ok_or_else(|| UiaError::NotPossible("That element has no menu.".into()))?
                    .Expand()
                    .map_err(|e| fail("Opening its menu", e)),
                "AXIncrement" | "AXDecrement" => {
                    let p = pattern::<IUIAutomationRangeValuePattern>(element, UIA_RangeValuePatternId).ok_or_else(|| UiaError::NotPossible("That element has no value to step.".into()))?;
                    let step = p.CurrentSmallChange().ok().filter(|s| *s > 0.0).unwrap_or(1.0);
                    let now = p.CurrentValue().unwrap_or(0.0);
                    let next = if ax_action == "AXIncrement" { now + step } else { now - step };
                    let (min, max) = (p.CurrentMinimum().unwrap_or(f64::MIN), p.CurrentMaximum().unwrap_or(f64::MAX));
                    p.SetValue(next.clamp(min, max)).map_err(|e| fail("Changing the value", e))
                }
                "AXRaise" => {
                    let window = native_window(element).ok_or_else(|| UiaError::NotPossible("That window cannot be raised.".into()))?;
                    let _ = SetWindowPos(window, Some(HWND_TOP), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                    Ok(())
                }
                other => Err(UiaError::NotPossible(format!("That element has no \"{other}\" action."))),
            }
        }
    }

    fn set_value(&self, h: &WinHandle, info: &Info, value: &str) -> Result<(), UiaError> {
        let WinHandle::Element(e) = h else { return Err(UiaError::NotPossible("A menu item takes no value.".into())) };
        let element = &e.0;
        // SAFETY: plain read.
        elevated_refusal(unsafe { element.CurrentProcessId() }.unwrap_or(0))?;
        // SAFETY: pattern calls on a live element.
        unsafe {
            if info.actions.iter().any(|a| a == "AXIncrement")
                && let Some(p) = pattern::<IUIAutomationRangeValuePattern>(element, UIA_RangeValuePatternId)
            {
                let number: f64 = value.trim().parse().map_err(|_| UiaError::NotPossible(format!("\"{value}\" is not a number.")))?;
                return p.SetValue(number).map_err(|e| fail("Setting the value", e));
            }
            if let Some(p) = pattern::<IUIAutomationTogglePattern>(element, UIA_TogglePatternId) {
                let want = matches!(value.trim().to_lowercase().as_str(), "true" | "1" | "on" | "yes" | "checked");
                for _ in 0..3 {
                    let on = p.CurrentToggleState().is_ok_and(|s| s == ToggleState_On);
                    if on == want {
                        return Ok(());
                    }
                    p.Toggle().map_err(|e| fail("Setting the value", e))?;
                }
                return Ok(());
            }
            let p = pattern::<IUIAutomationValuePattern>(element, UIA_ValuePatternId).ok_or_else(|| UiaError::NotPossible("That element does not take a value.".into()))?;
            p.SetValue(&bstr(value)).map_err(|e| fail("Setting the value", e))
        }
    }

    fn pick(&self, h: &WinHandle, title: &str) -> Result<(), UiaError> {
        let (Some(a), WinHandle::Element(e)) = (automation(), h) else { return Err(UiaError::NotPossible("Nothing to pick from.".into())) };
        let element = &e.0;
        // SAFETY: plain read.
        elevated_refusal(unsafe { element.CurrentProcessId() }.unwrap_or(0))?;
        // SAFETY: pattern calls and searches on a live element; the list is closed again.
        unsafe {
            let expand = pattern::<IUIAutomationExpandCollapsePattern>(element, UIA_ExpandCollapsePatternId);
            if let Some(p) = &expand {
                let _ = p.Expand();
                std::thread::sleep(Duration::from_millis(150));
            }
            let condition = a.0.CreateTrueCondition().map_err(|e| fail("Reading the list", e))?;
            let items = element.FindAll(TreeScope_Descendants, &condition).map_err(|e| fail("Reading the list", e))?;
            let count = items.Length().unwrap_or(0).min(2_000);
            let mut names = Vec::new();
            for i in 0..count {
                let Ok(item) = items.GetElement(i) else { continue };
                let name = item.CurrentName().map(|s| s.to_string()).unwrap_or_default();
                if menu_title_matches(title, &name) {
                    let done = match pattern::<IUIAutomationSelectionItemPattern>(&item, UIA_SelectionItemPatternId) {
                        Some(s) => s.Select(),
                        None => pattern::<IUIAutomationInvokePattern>(&item, UIA_InvokePatternId).map_or(Ok(()), |p| p.Invoke()),
                    };
                    if let Some(p) = &expand {
                        let _ = p.Collapse();
                    }
                    return done.map_err(|e| fail("Picking it", e));
                }
                if !name.trim().is_empty() && names.len() < 30 {
                    names.push(name);
                }
            }
            if let Some(p) = &expand {
                let _ = p.Collapse();
            }
            Err(UiaError::NotFound(format!("No item \"{title}\". There: {}.", names.join(", "))))
        }
    }

    fn focus(&self, h: &WinHandle) -> Result<(), UiaError> {
        let WinHandle::Element(e) = h else { return Err(UiaError::NotPossible("A menu item cannot take the focus.".into())) };
        // Never in the background: the focus would bring the app to the front.
        if !in_front(&e.0) {
            return Err(UiaError::NotPossible(BACKGROUND_FOCUS.into()));
        }
        // SAFETY: plain reads and a focus call on an element of the window in front.
        unsafe {
            if e.0.CurrentControlType().is_ok_and(|c| c == UIA_WindowControlTypeId) {
                return Ok(());
            }
            e.0.SetFocus().map_err(|err| fail("Focusing it", err))
        }
    }

    fn menu_item(&self, app: &AppRef, path: &[String]) -> Result<(WinHandle, Info), UiaError> {
        let windows = windows_of(app.pid as u32);
        // SAFETY: plain query.
        let foreground = unsafe { GetForegroundWindow() };
        let window = if windows.contains(&foreground) { foreground } else { *windows.first().ok_or_else(|| UiaError::NotFound(format!("{} has no open window.", app.name)))? };
        // Classic menu bars: found and pressed by command id, menus stay closed.
        // SAFETY: plain query.
        let menu = unsafe { GetMenu(window) };
        if !menu.0.is_null() {
            return classic_menu_item(window, menu, path);
        }
        uia_menu_item(app, window, path)
    }

    fn insert(&self, app: &AppRef, target: &WinHandle, text: &str, front: bool, stopped: &dyn Fn() -> bool) -> Result<&'static str, UiaError> {
        elevated_refusal(app.pid)?;
        let WinHandle::Element(e) = target else { return Err(UiaError::NotPossible("A menu item takes no text.".into())) };
        if front {
            // The paste goes to whatever has the focus: make sure that is the target.
            if !has_focus(&e.0) {
                return Err(UiaError::NotPossible("That field did not take the focus, so Flow did not type.".into()));
            }
            let ctx = crate::platform::capture_context(0);
            if ctx.secure {
                return Err(UiaError::Refused("That field is a password field, so Flow will not type into it.".into()));
            }
            if ctx.editable {
                // Flow's own typing: the text is never left on the clipboard (decision L25).
                return match crate::platform::insert_text_only(text, &ctx) {
                    Ok(crate::platform::InsertMethod::Paste) => Ok("paste"),
                    Ok(crate::platform::InsertMethod::Accessibility) => Ok("accessibility"),
                    Ok(crate::platform::InsertMethod::Typing) => Ok("keys"),
                    Ok(crate::platform::InsertMethod::Clipboard) => Err(UiaError::NotPossible("Nothing there takes text.".into())),
                    Err(crate::platform::PlatformError::SecureField) => Err(UiaError::Refused("That field is a password field, so Flow will not type into it.".into())),
                    Err(e) => Err(UiaError::Failed(format!("Typing failed: {e}"))),
                };
            }
            return Err(UiaError::NotPossible("Nothing there takes text.".into()));
        }
        // In the background only a classic edit control that is its own window:
        // a message to it reaches that control and no other field.
        // SAFETY: plain reads from a live element.
        let own = unsafe { e.0.CurrentNativeWindowHandle() }.ok().filter(|w| !w.0.is_null());
        // SAFETY: as above.
        let secret = unsafe { e.0.CurrentIsPassword() }.is_ok_and(|p| p.as_bool());
        let Some(window) = own.filter(|w| !secret && classic_text_window(*w)) else {
            return Err(UiaError::NotPossible(BACKGROUND_TYPE.into()));
        };
        for unit in text.encode_utf16() {
            if stopped() {
                return Err(UiaError::Stopped);
            }
            // SAFETY: posts one character to the target control's own window.
            let _ = unsafe { PostMessageW(Some(window), WM_CHAR, WPARAM(usize::from(unit)), LPARAM(1)) };
            std::thread::sleep(Duration::from_millis(4));
        }
        Ok("keys")
    }

    fn key(&self, pid: i32, chord: &Chord) -> Result<(), UiaError> {
        elevated_refusal(pid)?;
        let vk = vk_for_mac_code(chord.code).ok_or_else(|| UiaError::NotPossible("That key has no Windows equivalent.".into()))?;
        let modifiers = modifier_vks(chord.flags);
        // SAFETY: plain query.
        let foreground = unsafe { GetForegroundWindow() };
        if !foreground.0.is_null() && window_pid(foreground) == pid as u32 {
            let mut inputs = Vec::new();
            for m in &modifiers {
                inputs.push(pw::keys::key_input(u32::from(*m), false));
            }
            inputs.push(pw::keys::key_input(u32::from(vk), false));
            inputs.push(pw::keys::key_input(u32::from(vk), true));
            for m in modifiers.iter().rev() {
                inputs.push(pw::keys::key_input(u32::from(*m), true));
            }
            // SAFETY: a valid INPUT array.
            let sent = unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
            return if sent as usize == inputs.len() { Ok(()) } else { Err(UiaError::Failed("Windows blocked the key press.".into())) };
        }
        if !modifiers.is_empty() {
            // Shift, Ctrl and Alt state cannot be sent to a background app: Shift+Return would arrive as Return.
            return Err(UiaError::NotPossible("Windows only sends keys with Shift, Ctrl or Alt to the app in front. Switch to Watch mode for this step, or bring the app forward yourself.".into()));
        }
        // Only to a classic control that is not a password box (see `classic_text_window`).
        let window = background_focus_window(pid as u32).filter(|w| classic_text_window(*w)).ok_or_else(|| UiaError::NotPossible(BACKGROUND_KEYS.into()))?;
        // SAFETY: posts a key down and up to a window of the target app.
        unsafe {
            PostMessageW(Some(window), WM_KEYDOWN, WPARAM(usize::from(vk)), LPARAM(1)).map_err(|e| fail("The key press", e))?;
            PostMessageW(Some(window), WM_KEYUP, WPARAM(usize::from(vk)), LPARAM(0xC000_0001u32 as isize)).map_err(|e| fail("The key press", e))?;
        }
        Ok(())
    }

    fn scroll(&self, pid: i32, at: (f64, f64), lines_x: i32, lines_y: i32) -> Result<(), UiaError> {
        elevated_refusal(pid)?;
        let point = to_point(at.0, at.1);
        // The Scroll pattern of the element under the point (or above it): no pointer, no window message.
        if let Some(a) = automation()
            // SAFETY: a hit test and a walk up from the element found.
            && let Ok(mut element) = unsafe { a.0.ElementFromPoint(point) }
        {
            for _ in 0..MAX_DEPTH {
                // SAFETY: plain reads and pattern calls on live elements.
                unsafe {
                    if element.CurrentProcessId().is_ok_and(|p| p == pid)
                        && let Some(p) = pattern::<IUIAutomationScrollPattern>(&element, UIA_ScrollPatternId)
                    {
                        let step = |n: i32| {
                            if n > 0 {
                                ScrollAmount_SmallDecrement
                            } else if n < 0 {
                                ScrollAmount_SmallIncrement
                            } else {
                                ScrollAmount_NoAmount
                            }
                        };
                        for i in 0..lines_x.abs().max(lines_y.abs()) {
                            let h = if i < lines_x.abs() { step(lines_x) } else { ScrollAmount_NoAmount };
                            let v = if i < lines_y.abs() { step(lines_y) } else { ScrollAmount_NoAmount };
                            p.Scroll(h, v).map_err(|e| fail("Scrolling", e))?;
                        }
                        return Ok(());
                    }
                    match a.2.GetParentElement(&element) {
                        Ok(parent) => element = parent,
                        Err(_) => break,
                    }
                }
            }
        }
        // Else a wheel message to the window under the point, if it is the app's.
        // SAFETY: plain query.
        let window = unsafe { WindowFromPoint(point) };
        if window.0.is_null() || window_pid(window) != pid as u32 {
            return Err(UiaError::NotFound("That point does not show the app.".into()));
        }
        let position = ((point.y as u32 & 0xFFFF) << 16 | (point.x as u32 & 0xFFFF)) as isize;
        // SAFETY: posts wheel messages to a window of the target app.
        unsafe {
            if lines_y != 0 {
                PostMessageW(Some(window), WM_MOUSEWHEEL, WPARAM((((lines_y * WHEEL_DELTA) as u32 & 0xFFFF) << 16) as usize), LPARAM(position)).map_err(|e| fail("Scrolling", e))?;
            }
            if lines_x != 0 {
                PostMessageW(Some(window), WM_MOUSEHWHEEL, WPARAM((((-lines_x * WHEEL_DELTA) as u32 & 0xFFFF) << 16) as usize), LPARAM(position)).map_err(|e| fail("Scrolling", e))?;
            }
        }
        Ok(())
    }

    fn secure_input(&self) -> bool {
        let Some(a) = automation() else { return false };
        // SAFETY: plain queries.
        unsafe { a.0.GetFocusedElement().and_then(|e| e.CurrentIsPassword()).is_ok_and(|p| p.as_bool()) }
    }

    fn is_front(&self, app: &AppRef) -> bool {
        // SAFETY: plain query.
        let window = unsafe { GetForegroundWindow() };
        !window.0.is_null() && window_pid(window) == app.pid as u32
    }

    fn activate(&self, app: &AppRef) -> bool {
        let Some(window) = windows_of(app.pid as u32).into_iter().next() else { return false };
        allow_foreground();
        // SAFETY: plain window calls on the app's own window.
        unsafe {
            if IsIconic(window).as_bool() {
                let _ = ShowWindow(window, SW_RESTORE);
            }
            let _ = SetForegroundWindow(window);
        }
        std::thread::sleep(Duration::from_millis(60));
        self.is_front(app)
    }

    fn visible_at(&self, x: f64, y: f64, pid: i32) -> bool {
        // WindowFromPoint skips windows that let clicks through, so Flow's
        // overlay counts only while it takes clicks (over its banner), as on macOS.
        // SAFETY: plain queries.
        let owner = unsafe {
            let window = WindowFromPoint(to_point(x, y));
            if window.0.is_null() {
                return false;
            }
            window_pid(GetAncestor(window, GA_ROOT))
        };
        if owner == own_pid() {
            return false;
        }
        owner == pid as u32
    }

    fn tabs(&self, app: &AppRef) -> Vec<(WinHandle, Info, String)> {
        let Some(a) = automation() else { return Vec::new() };
        let mut out = Vec::new();
        for window in windows_of(app.pid as u32) {
            let title = window_title(window);
            // SAFETY: a search under a live window element with the cache request.
            unsafe {
                let Ok(root) = a.0.ElementFromHandle(window) else { continue };
                let Ok(condition) = a.0.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(UIA_TabItemControlTypeId.0)) else { continue };
                let Ok(found) = root.FindAllBuildCache(TreeScope_Descendants, &condition, &a.1) else { continue };
                for i in 0..found.Length().unwrap_or(0).min(500) {
                    if let Ok(tab) = found.GetElement(i) {
                        let info = info_of(&tab);
                        out.push((WinHandle::Element(Elem(tab)), info, title.clone()));
                    }
                }
            }
        }
        out
    }

    fn raise_window_of(&self, element: &WinHandle) -> bool {
        let WinHandle::Element(e) = element else { return false };
        let Some(top) = root_window(&e.0) else { return false };
        // Only among the windows of the app in front (Watch mode brought it
        // there): raising a background app's window would cover the user's work.
        // SAFETY: plain queries.
        let foreground = unsafe { GetForegroundWindow() };
        if foreground.0.is_null() || window_pid(foreground) != window_pid(top) {
            return false;
        }
        // SAFETY: plain window call; the window keeps its place.
        unsafe { SetWindowPos(top, Some(HWND_TOP), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE).is_ok() }
    }
}

/// True when the element, or something inside it, has the keyboard focus.
fn has_focus(element: &IUIAutomationElement) -> bool {
    let Some(a) = automation() else { return false };
    // SAFETY: plain queries and comparisons of live elements.
    unsafe {
        let Ok(mut current) = a.0.GetFocusedElement() else { return false };
        for _ in 0..MAX_DEPTH {
            if a.0.CompareElements(&current, element).is_ok_and(|same| same.as_bool()) {
                return true;
            }
            match a.2.GetParentElement(&current) {
                Ok(parent) => current = parent,
                Err(_) => return false,
            }
        }
    }
    false
}

/// The state of a classic menu item by command id: Some(enabled), None when gone.
fn menu_item_state(window: HWND, id: u32) -> Option<bool> {
    // SAFETY: plain menu queries on the window's own menu.
    unsafe {
        let menu = GetMenu(window);
        if menu.0.is_null() {
            return None;
        }
        let state = GetMenuState(menu, id, MENU_ITEM_FLAGS(0));
        if state == u32::MAX {
            return None;
        }
        Some(state & (MF_GRAYED.0 | MF_DISABLED.0) == 0)
    }
}

fn menu_titles(menu: HMENU) -> Vec<(i32, String)> {
    // SAFETY: plain menu queries; the buffer bounds the copy.
    unsafe {
        let count = GetMenuItemCount(Some(menu)).max(0);
        (0..count)
            .map(|i| {
                let mut buffer = [0u16; 256];
                let copied = GetMenuStringW(menu, i as u32, Some(&mut buffer), MF_BYPOSITION).max(0) as usize;
                (i, menu_text(&String::from_utf16_lossy(&buffer[..copied.min(buffer.len())])))
            })
            .collect()
    }
}

fn classic_menu_item(window: HWND, bar: HMENU, path: &[String]) -> Result<(WinHandle, Info), UiaError> {
    let mut menu = bar;
    for (depth, want) in path.iter().enumerate() {
        let titles = menu_titles(menu);
        let Some((position, title)) = titles.iter().find(|(_, t)| menu_title_matches(want, t)).cloned() else {
            let there: Vec<String> = titles.into_iter().map(|(_, t)| t).filter(|t| !t.is_empty()).collect();
            return Err(UiaError::NotFound(format!("No menu item \"{want}\". There: {}.", there.join(", "))));
        };
        let last = depth + 1 == path.len();
        // SAFETY: plain menu queries.
        unsafe {
            if last {
                let id = GetMenuItemID(menu, position);
                if id == u32::MAX {
                    return Err(UiaError::NotPossible(format!("\"{title}\" opens a submenu; name an item in it.")));
                }
                let enabled = GetMenuState(menu, position as u32, MF_BYPOSITION) & (MF_GRAYED.0 | MF_DISABLED.0) == 0;
                let info = Info { role: "AXMenuItem".into(), title: title.clone(), enabled, actions: vec!["AXPress".into()], ..Info::default() };
                return Ok((WinHandle::Menu { hwnd: window.0 as isize, id, title }, info));
            }
            menu = GetSubMenu(menu, position);
            if menu.0.is_null() {
                return Err(UiaError::NotFound(format!("\"{title}\" has no submenu.")));
            }
        }
    }
    Err(UiaError::NotFound("The menu path is empty.".into()))
}

/// Menus drawn by the app itself (WinUI, Office, browsers): the menu bar's
/// items are expanded in turn (the menus open on screen) and the last item
/// is returned for `perform`.
fn uia_menu_item(app: &AppRef, window: HWND, path: &[String]) -> Result<(WinHandle, Info), UiaError> {
    let a = automation().ok_or_else(|| UiaError::Failed("UI Automation did not start.".into()))?;
    // SAFETY: searches and pattern calls on live elements of the target app.
    unsafe {
        let root = a.0.ElementFromHandle(window).map_err(|e| fail("Reading the window", e))?;
        let bar_condition = a.0.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(UIA_MenuBarControlTypeId.0)).map_err(|e| fail("Reading the menus", e))?;
        let item_condition = a.0.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(UIA_MenuItemControlTypeId.0)).map_err(|e| fail("Reading the menus", e))?;
        let mut scope = root.FindFirst(TreeScope_Descendants, &bar_condition).map_err(|_| UiaError::NotFound(format!("{} has no menu bar.", app.name)))?;
        for (depth, want) in path.iter().enumerate() {
            let items = scope.FindAllBuildCache(TreeScope_Descendants, &item_condition, &a.1).map_err(|e| fail("Reading the menus", e))?;
            let mut names = Vec::new();
            let mut hit = None;
            for i in 0..items.Length().unwrap_or(0).min(500) {
                let Ok(item) = items.GetElement(i) else { continue };
                let name = menu_text(&item.CachedName().map(|s| s.to_string()).unwrap_or_default());
                if hit.is_none() && menu_title_matches(want, &name) {
                    hit = Some(item);
                } else if !name.is_empty() && names.len() < 30 {
                    names.push(name);
                }
            }
            let Some(item) = hit else {
                return Err(UiaError::NotFound(format!("No menu item \"{want}\". There: {}.", names.join(", "))));
            };
            if depth + 1 == path.len() {
                let info = info_of(&item);
                return Ok((WinHandle::Element(Elem(item)), info));
            }
            let expand = pattern::<IUIAutomationExpandCollapsePattern>(&item, UIA_ExpandCollapsePatternId).ok_or_else(|| UiaError::NotFound(format!("\"{want}\" has no submenu.")))?;
            expand.Expand().map_err(|e| fail("Opening the menu", e))?;
            std::thread::sleep(Duration::from_millis(200));
            // The open menu is a window of its own; search the app's windows for it.
            let menu_condition = a.0.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(UIA_MenuControlTypeId.0)).map_err(|e| fail("Reading the menus", e))?;
            scope = item
                .FindFirst(TreeScope_Descendants, &menu_condition)
                .ok()
                .or_else(|| {
                    let desktop = a.0.GetRootElement().ok()?;
                    let menus = desktop.FindAll(TreeScope_Children, &menu_condition).ok()?;
                    (0..menus.Length().unwrap_or(0)).filter_map(|i| menus.GetElement(i).ok()).find(|m| m.CurrentProcessId().is_ok_and(|p| p == app.pid))
                })
                .unwrap_or(item);
        }
    }
    Err(UiaError::NotFound("The menu path is empty.".into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::uia::{password_like, plain_role};

    #[test]
    fn control_types_read_as_mac_roles() {
        assert_eq!(ax_role(50000, false, false, false), ("AXButton", ""));
        assert_eq!(ax_role(50000, false, false, true), ("AXCheckBox", "AXToggle"));
        assert_eq!(ax_role(50004, false, false, false), ("AXTextField", ""));
        assert_eq!(ax_role(50003, false, true, false), ("AXComboBox", ""));
        assert_eq!(ax_role(50003, false, false, false), ("AXPopUpButton", ""));
        assert_eq!(ax_role(50019, false, false, false), ("AXRadioButton", "AXTabButton"));
        assert_eq!(plain_role("AXRadioButton", "AXTabButton"), "tab");
        assert_eq!(ax_role(50030, false, false, false), ("AXWebArea", ""));
    }

    #[test]
    fn password_fields_are_secret_in_every_mode() {
        let (role, subrole) = ax_role(50004, true, false, false);
        let info = Info { role: role.into(), subrole: subrole.into(), ..Info::default() };
        assert!(password_like(&info));
        assert_eq!(plain_role(role, subrole), "password field");
    }

    #[test]
    fn patterns_read_as_mac_actions() {
        assert_eq!(ax_actions(true, false, false, false, false, false, false), vec!["AXPress"]);
        assert_eq!(ax_actions(false, false, true, true, true, false, false), vec!["AXPick", "AXShowMenu", "AXIncrement", "AXDecrement"]);
        assert!(ax_actions(false, false, false, false, false, false, false).is_empty());
    }

    #[test]
    fn shortcuts_map_to_windows_keys() {
        use crate::uia::keys::{COMMAND, OPTION, SHIFT, parse};
        let save = parse("cmd+s").unwrap();
        assert_eq!(vk_for_mac_code(save.code), Some(u16::from(b'S')));
        assert_eq!(modifier_vks(save.flags), vec![0x11]);
        let reopen = parse("cmd+shift+t").unwrap();
        assert_eq!((vk_for_mac_code(reopen.code), modifier_vks(reopen.flags)), (Some(u16::from(b'T')), vec![0x11, 0x10]));
        assert_eq!(modifier_vks(OPTION | SHIFT | COMMAND), vec![0x11, 0x12, 0x10]);
        for (name, vk) in [("return", 0x0D), ("esc", 0x1B), ("tab", 0x09), ("left", 0x25), ("f5", 0x74), ("page down", 0x22), ("/", 0xBF), ("7", u16::from(b'7'))] {
            assert_eq!(vk_for_mac_code(parse(name).unwrap().code), Some(vk), "{name}");
        }
    }

    #[test]
    fn menu_text_drops_mnemonics_and_accelerators() {
        assert_eq!(menu_text("&File"), "File");
        assert_eq!(menu_text("Save &As...\tCtrl+Shift+S"), "Save As...");
        assert_eq!(menu_text("Fish && Chips"), "Fish & Chips");
        assert!(menu_title_matches("save as...", &menu_text("Save &As...\tCtrl+Shift+S")));
    }

    #[test]
    fn only_classic_edit_controls_take_background_text() {
        assert!(is_classic_edit_class("Edit"));
        assert!(is_classic_edit_class("RICHEDIT50W"));
        assert!(is_classic_edit_class("RichEditD2DPT"));
        assert!(!is_classic_edit_class("Chrome_RenderWidgetHostHWND"));
        assert!(!is_classic_edit_class("Windows.UI.Core.CoreWindow"));
        assert!(!is_classic_edit_class("HwndWrapper[App;;]"));
    }

    #[test]
    fn friendly_names() {
        assert_eq!(friendly_name("msedge"), "Microsoft Edge");
        assert_eq!(friendly_name("SystemSettings"), "Settings");
        assert_eq!(friendly_name("Slack"), "Slack");
    }
}
