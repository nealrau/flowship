//! What FlowShip can see about the place the text will go (Windows,
//! experimental, untested on hardware).
//!
//! - Foreground app: `GetForegroundWindow`, `GetWindowTextW` for the title,
//!   `GetWindowThreadProcessId` + `OpenProcess` + `QueryFullProcessImageNameW`
//!   for the executable (`AppInfo.id` = full path, `name` = file stem).
//! - Focused element: UI Automation on a dedicated worker thread (COM MTA, one
//!   `IUIAutomation` kept for the process). The caller waits at most 100 ms;
//!   a slow or hung target app only costs that wait.
//! - Editable: control type Edit, Document or ComboBox (unless read-only),
//!   or a writable value; clearly non-text controls are not editable; other
//!   types do not block a paste. Secure: `IsPassword` (values never read).
//! - Text around the caret: TextPattern selection range expanded by
//!   `max_chars` characters each way, else the ValuePattern value with the
//!   caret assumed at the end.
//! - If UI Automation gives nothing: editable when the foreground thread has a
//!   caret (`GetGUIThreadInfo().hwndCaret`), secure false.
//! - Browser URL: for known browsers, the first edit field in the window's
//!   own controls (web content skipped) whose value reads as an address, with
//!   "https://" restored when the browser hides it; 180 ms at most. Nearby
//!   text is the window title.

use std::sync::OnceLock;
use std::sync::mpsc::{self, Receiver, Sender, SyncSender};
use std::thread;
use std::time::Duration;

use ::windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, RECT};
use ::windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use ::windows::Win32::Security::Authentication::Identity::{GetUserNameExW, NameDisplay};
use ::windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
use ::windows::Win32::System::Threading::{OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
use ::windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationTextPattern, IUIAutomationTextRange, IUIAutomationValuePattern, TextPatternRangeEndpoint_End, TextPatternRangeEndpoint_Start, TextUnit_Character,
    UIA_TextPatternId, UIA_ValuePatternId,
};
use ::windows::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, EnumWindows, GUITHREADINFO, GWL_EXSTYLE, GetForegroundWindow, GetGUIThreadInfo, GetWindowLongW, GetWindowRect, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId,
    IsIconic, IsWindowVisible, WS_EX_TOOLWINDOW,
};
use ::windows::core::BOOL;
use ::windows::core::PWSTR;

use super::super::{AppInfo, FieldContext};
use super::geometry::logical_frame;
use super::util::file_stem;

const UIA_TIMEOUT: Duration = Duration::from_millis(100);
/// Reading a browser's address bar gets its own, slightly longer, wait.
const ADDRESS_TIMEOUT: Duration = Duration::from_millis(180);
const MAX_SELECTION_CHARS: i32 = 100_000;
const MAX_VALUE_CHARS: i32 = 1_000_000;

/// UI Automation control type ids (UIAutomationClient.h).
pub(crate) mod control_type {
    pub const BUTTON: i32 = 50000;
    pub const CHECK_BOX: i32 = 50002;
    pub const COMBO_BOX: i32 = 50003;
    pub const EDIT: i32 = 50004;
    pub const HYPERLINK: i32 = 50005;
    pub const IMAGE: i32 = 50006;
    pub const LIST_ITEM: i32 = 50007;
    pub const LIST: i32 = 50008;
    pub const MENU: i32 = 50009;
    pub const MENU_BAR: i32 = 50010;
    pub const MENU_ITEM: i32 = 50011;
    pub const PROGRESS_BAR: i32 = 50012;
    pub const RADIO_BUTTON: i32 = 50013;
    pub const SCROLL_BAR: i32 = 50014;
    pub const SLIDER: i32 = 50015;
    pub const SPINNER: i32 = 50016;
    pub const TAB: i32 = 50018;
    pub const TAB_ITEM: i32 = 50019;
    pub const TOOL_BAR: i32 = 50021;
    pub const TREE: i32 = 50023;
    pub const TREE_ITEM: i32 = 50024;
    pub const THUMB: i32 = 50027;
    pub const DOCUMENT: i32 = 50030;
    pub const SPLIT_BUTTON: i32 = 50031;
    pub const HEADER_ITEM: i32 = 50035;
    pub const TITLE_BAR: i32 = 50037;
}

/* ------------------------------------------------------------- public API */

pub(crate) fn frontmost_app() -> AppInfo {
    foreground().app
}

pub(crate) fn capture_context(max_chars: usize) -> FieldContext {
    let front = foreground();
    let mut ctx = FieldContext { app: front.app, window_title: front.title.clone(), nearby_text: front.title, ..FieldContext::default() };
    match ask_uia(Want::Context { max_chars }) {
        Some(reply) => {
            ctx.editable = reply.editable.unwrap_or_else(|| caret_exists(front.thread_id));
            ctx.secure = reply.secure;
            if !reply.secure {
                ctx.before_cursor = reply.before;
                ctx.after_cursor = reply.after;
                ctx.selection = reply.selection.filter(|s| !s.is_empty());
            }
        }
        None => {
            ctx.editable = caret_exists(front.thread_id);
            ctx.secure = false;
        }
    }
    // The page address, as on macOS: browsers only, never from a secure field.
    if !ctx.secure && is_browser(&ctx.app.id) {
        ctx.url = ask_uia_for(Want::Address, ADDRESS_TIMEOUT).and_then(|r| r.url);
    }
    ctx
}

pub(crate) fn read_focused_text() -> Option<String> {
    let reply = ask_uia(Want::Text)?;
    if reply.secure {
        return None;
    }
    reply.text
}

/* --------------------------------------------------------- foreground app */

/// The frame of the frontmost ordinary window that is not FlowShip's own, for
/// Flow's cursor in Watch mode, as (x, y, width, height) in the logical space
/// of the cursor overlay (`overlay::to_overlay_space`); `min_side` is in
/// physical pixels. Windows walk in z-order from the top; hidden, cloaked
/// (other virtual desktops, suspended UWP), tool and small windows are
/// skipped. `DWMWA_EXTENDED_FRAME_BOUNDS` leaves out the invisible resize
/// border. A window on another monitor than the overlay's lands outside it.
pub(crate) fn front_window_frame(min_side: f64) -> Option<(f64, f64, f64, f64)> {
    physical_front_window_frame(min_side).map(super::overlay::to_overlay_space)
}

/// The same frame in physical pixels of the virtual screen.
fn physical_front_window_frame(min_side: f64) -> Option<(f64, f64, f64, f64)> {
    struct Search {
        own: u32,
        min_side: f64,
        found: Option<(f64, f64, f64, f64)>,
    }
    unsafe extern "system" fn visit(hwnd: HWND, data: LPARAM) -> BOOL {
        // SAFETY: `data` is the `Search` passed to EnumWindows below, alive for the call.
        let search = unsafe { &mut *(data.0 as *mut Search) };
        // SAFETY: plain queries on a window handle from the system.
        unsafe {
            if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
                return true.into();
            }
            let style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
            if style & WS_EX_TOOLWINDOW.0 != 0 {
                return true.into();
            }
            let mut cloaked = 0u32;
            if DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, (&mut cloaked as *mut u32).cast(), 4).is_ok() && cloaked != 0 {
                return true.into();
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == search.own {
                return true.into();
            }
            let mut rect = RECT::default();
            if DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, (&mut rect as *mut RECT).cast(), std::mem::size_of::<RECT>() as u32).is_err() && GetWindowRect(hwnd, &mut rect).is_err() {
                return true.into();
            }
            let frame = logical_frame((rect.left, rect.top, rect.right, rect.bottom), 1.0);
            if frame.2 < search.min_side || frame.3 < search.min_side {
                return true.into();
            }
            search.found = Some(frame);
        }
        false.into()
    }
    let mut search = Search { own: std::process::id(), min_side, found: None };
    // SAFETY: the callback only runs during this call, while `search` lives.
    let _ = unsafe { EnumWindows(Some(visit), LPARAM(&mut search as *mut Search as isize)) };
    search.found
}

/// The display name of the signed-in account ("Ada Lovelace"), from
/// `GetUserNameExW(NameDisplay)`. Local accounts without a full name give None.
pub(crate) fn own_full_name() -> Option<String> {
    let mut size = 0u32;
    // SAFETY: a size query with no buffer.
    let _ = unsafe { GetUserNameExW(NameDisplay, None, &mut size) };
    if size == 0 || size > 1024 {
        return None;
    }
    let mut buffer = vec![0u16; size as usize + 1];
    // SAFETY: `buffer` holds `size` + 1 units.
    if !unsafe { GetUserNameExW(NameDisplay, Some(PWSTR(buffer.as_mut_ptr())), &mut size) } {
        return None;
    }
    let name = super::util::from_wide(&buffer).trim().to_string();
    (!name.is_empty()).then_some(name)
}

struct Foreground {
    app: AppInfo,
    title: String,
    thread_id: u32,
}

fn foreground() -> Foreground {
    // SAFETY: plain query; may return a null handle.
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.is_invalid() {
        return Foreground { app: AppInfo::default(), title: String::new(), thread_id: 0 };
    }
    let title = window_text(hwnd);
    let mut pid = 0u32;
    // SAFETY: `hwnd` came from the system; `pid` is a valid out pointer.
    let thread_id = unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    let path = process_image_path(real_app_pid(hwnd, pid));
    let name = if path.is_empty() { String::new() } else { file_stem(&path) };
    Foreground { app: AppInfo { id: path, name }, title, thread_id }
}

/// The process of the app a window shows. Store apps (Settings, Calculator,
/// Photos) are framed by `ApplicationFrameHost.exe`, which stands in for them;
/// the real app owns a child window of that frame, so its process is used.
pub(crate) fn real_app_pid(hwnd: HWND, pid: u32) -> u32 {
    if !is_frame_host(&process_image_path(pid)) {
        return pid;
    }
    struct Search {
        host: u32,
        found: u32,
    }
    unsafe extern "system" fn visit(child: HWND, data: LPARAM) -> BOOL {
        // SAFETY: `data` is the `Search` below, alive for the EnumChildWindows call.
        let search = unsafe { &mut *(data.0 as *mut Search) };
        let mut owner = 0u32;
        // SAFETY: plain query on a window handle from the system.
        unsafe { GetWindowThreadProcessId(child, Some(&mut owner)) };
        if owner != 0 && owner != search.host {
            search.found = owner;
            return false.into();
        }
        true.into()
    }
    let mut search = Search { host: pid, found: 0 };
    // SAFETY: the callback runs only during this call, while `search` lives.
    let _ = unsafe { EnumChildWindows(Some(hwnd), Some(visit), LPARAM(&mut search as *mut Search as isize)) };
    if search.found != 0 { search.found } else { pid }
}

/// `C:\Windows\System32\ApplicationFrameHost.exe`, in any case.
pub(crate) fn is_frame_host(path: &str) -> bool {
    file_stem(path).eq_ignore_ascii_case("ApplicationFrameHost")
}

/// The full executable path of a process ("" when it cannot be read).
pub(crate) fn exe_path(pid: u32) -> String {
    process_image_path(pid)
}

fn window_text(hwnd: HWND) -> String {
    // SAFETY: plain query on a window handle (stale handles just return 0).
    let length = unsafe { GetWindowTextLengthW(hwnd) };
    if length <= 0 {
        return String::new();
    }
    let mut buffer = vec![0u16; (length as usize + 1).min(4096)];
    // SAFETY: the slice length bounds the write.
    let copied = unsafe { GetWindowTextW(hwnd, &mut buffer) };
    let copied = usize::try_from(copied).unwrap_or(0).min(buffer.len());
    String::from_utf16_lossy(&buffer[..copied])
}

fn process_image_path(pid: u32) -> String {
    if pid == 0 {
        return String::new();
    }
    // SAFETY: opening a process handle with the least access that allows the query.
    let Ok(process) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }) else {
        return String::new();
    };
    let mut buffer = vec![0u16; 1024];
    let mut size = buffer.len() as u32;
    // SAFETY: `buffer` holds `size` UTF-16 units; `process` is a live handle.
    let ok = unsafe { QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &mut size) }.is_ok();
    // SAFETY: closing the handle opened above.
    let _ = unsafe { CloseHandle(process) };
    if !ok {
        return String::new();
    }
    let size = (size as usize).min(buffer.len());
    String::from_utf16_lossy(&buffer[..size])
}

fn caret_exists(thread_id: u32) -> bool {
    if thread_id == 0 {
        return false;
    }
    let mut info = GUITHREADINFO { cbSize: std::mem::size_of::<GUITHREADINFO>() as u32, ..Default::default() };
    // SAFETY: `info` is a properly sized GUITHREADINFO with cbSize set.
    let ok = unsafe { GetGUIThreadInfo(thread_id, &mut info) }.is_ok();
    ok && !info.hwndCaret.is_invalid()
}

/* ------------------------------------------------------- UI Automation */

enum Want {
    Context {
        max_chars: usize,
    },
    Text,
    /// The address shown in the front browser window's address bar.
    Address,
}

#[derive(Default)]
struct UiaReply {
    editable: Option<bool>,
    secure: bool,
    before: String,
    after: String,
    selection: Option<String>,
    text: Option<String>,
    url: Option<String>,
}

struct UiaRequest {
    want: Want,
    reply: SyncSender<UiaReply>,
}

static UIA_WORKER: OnceLock<Option<Sender<UiaRequest>>> = OnceLock::new();

fn ask_uia(want: Want) -> Option<UiaReply> {
    ask_uia_for(want, UIA_TIMEOUT)
}

fn ask_uia_for(want: Want, wait: Duration) -> Option<UiaReply> {
    let sender = UIA_WORKER
        .get_or_init(|| {
            let (tx, rx) = mpsc::channel::<UiaRequest>();
            thread::Builder::new().name("flowship-uia".into()).spawn(move || uia_worker(rx)).ok().map(|_| tx)
        })
        .as_ref()?;
    let (reply_tx, reply_rx) = mpsc::sync_channel(1);
    sender.send(UiaRequest { want, reply: reply_tx }).ok()?;
    reply_rx.recv_timeout(wait).ok()
}

fn uia_worker(requests: Receiver<UiaRequest>) {
    // SAFETY: initializes COM (multithreaded apartment) for this thread only.
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    // SAFETY: standard in-process creation of the UI Automation client object.
    let automation: Option<IUIAutomation> = unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) }.ok();
    for request in requests {
        let reply = automation.as_ref().and_then(|automation| std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| query(automation, &request.want))).ok()).unwrap_or_default();
        let _ = request.reply.try_send(reply);
    }
}

fn query(automation: &IUIAutomation, want: &Want) -> UiaReply {
    if matches!(want, Want::Address) {
        return UiaReply { url: browser_address(automation), ..UiaReply::default() };
    }
    // SAFETY: COM call on a live interface owned by this (MTA) thread; errors
    // come back as `Err`. The same holds for every UIA call in this function.
    let Ok(element) = (unsafe { automation.GetFocusedElement() }) else {
        return UiaReply::default();
    };
    // SAFETY: as above, on the focused element.
    let control = unsafe { element.CurrentControlType() }.ok().map(|c| c.0);
    // SAFETY: as above.
    let secure = unsafe { element.CurrentIsPassword() }.map(|b| b.as_bool()).unwrap_or(false);
    // SAFETY: as above; the pattern is returned as an owned interface or `Err`.
    let value: Option<IUIAutomationValuePattern> = unsafe { element.GetCurrentPatternAs(UIA_ValuePatternId) }.ok();
    let read_only = value
        .as_ref()
        // SAFETY: as above, on the live value pattern.
        .and_then(|v| unsafe { v.CurrentIsReadOnly() }.ok())
        .map(|b| b.as_bool());
    // SAFETY: as above; the pattern is returned as an owned interface or `Err`.
    let text: Option<IUIAutomationTextPattern> = unsafe { element.GetCurrentPatternAs(UIA_TextPatternId) }.ok();

    let mut reply = UiaReply { editable: uia_editable(control, read_only, text.is_some()), secure, ..UiaReply::default() };
    if secure {
        return reply;
    }
    match want {
        Want::Context { max_chars } => {
            let max = i32::try_from(*max_chars).unwrap_or(i32::MAX);
            if let Some(text) = &text {
                fill_from_text_pattern(text, max, &mut reply);
            } else if let Some(value) = &value
                // SAFETY: COM call on the live value pattern owned by this thread.
                && let Ok(current) = unsafe { value.CurrentValue() }
            {
                // No caret position without a TextPattern: assume it is at the end.
                reply.before = last_chars(&current.to_string(), *max_chars);
            }
        }
        Want::Text => {
            reply.text = full_text(text.as_ref(), value.as_ref());
        }
        Want::Address => {}
    }
    reply
}

/// Executables of browsers whose address bar FlowShip reads.
pub(crate) fn is_browser(exe_path: &str) -> bool {
    let stem = file_stem(exe_path).to_ascii_lowercase();
    matches!(stem.as_str(), "chrome" | "msedge" | "brave" | "vivaldi" | "opera" | "chromium" | "firefox" | "arc")
}

/// What an address bar shows, as an http or https address: browsers hide
/// "https://", so a bare host gets it back. Searches and other text give None.
pub(crate) fn address_from_bar(text: &str) -> Option<String> {
    let text = text.trim();
    if text.is_empty() || text.contains(char::is_whitespace) {
        return None;
    }
    let lower = text.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        return Some(text.to_string());
    }
    if lower.contains("://") || lower.starts_with("about:") || lower.starts_with("chrome:") || lower.starts_with("edge:") {
        return None;
    }
    let host = lower.split(['/', '?', '#']).next().unwrap_or("");
    let looks_like_host = host.contains('.') && !host.starts_with('.') && !host.ends_with('.') && host.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':'));
    looks_like_host.then(|| format!("https://{text}"))
}

/// The front browser window's address: the first edit field in its own
/// controls (web content is skipped) whose value reads as an address.
/// Breadth first, at most 400 elements and 150 ms.
fn browser_address(automation: &IUIAutomation) -> Option<String> {
    let started = std::time::Instant::now();
    // SAFETY: COM calls on live interfaces owned by this (MTA) thread.
    unsafe {
        let window = GetForegroundWindow();
        if window.is_invalid() {
            return None;
        }
        let walker = automation.ControlViewWalker().ok()?;
        let root = automation.ElementFromHandle(window).ok()?;
        let mut queue = std::collections::VecDeque::from([(root, 0usize)]);
        let mut seen = 0;
        while let Some((element, depth)) = queue.pop_front() {
            seen += 1;
            if seen > 400 || started.elapsed() > Duration::from_millis(150) {
                break;
            }
            let control = element.CurrentControlType().map(|c| c.0).unwrap_or(0);
            if control == control_type::DOCUMENT {
                continue;
            }
            if control == control_type::EDIT
                && let Ok(value) = element.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
                && let Ok(text) = value.CurrentValue()
                && let Some(url) = address_from_bar(&text.to_string())
            {
                return Some(url);
            }
            if depth >= 10 {
                continue;
            }
            let mut child = walker.GetFirstChildElement(&element).ok();
            while let Some(c) = child {
                child = walker.GetNextSiblingElement(&c).ok();
                queue.push_back((c, depth + 1));
            }
        }
    }
    None
}

fn fill_from_text_pattern(text: &IUIAutomationTextPattern, max: i32, reply: &mut UiaReply) {
    // SAFETY: COM call on a live interface owned by this thread.
    let Ok(ranges) = (unsafe { text.GetSelection() }) else {
        return;
    };
    // SAFETY: as above, on the returned range array.
    if unsafe { ranges.Length() }.unwrap_or(0) < 1 {
        return;
    }
    // SAFETY: as above; index 0 exists (length checked).
    let Ok(selection) = (unsafe { ranges.GetElement(0) }) else {
        return;
    };
    // SAFETY: as above, on the selection range; the length is capped.
    if let Ok(selected) = unsafe { selection.GetText(MAX_SELECTION_CHARS) } {
        let selected = selected.to_string();
        if !selected.is_empty() {
            reply.selection = Some(selected);
        }
    }
    if max > 0 {
        reply.before = range_beside(&selection, true, max).unwrap_or_default();
        reply.after = range_beside(&selection, false, max).unwrap_or_default();
    }
}

/// Text in the `max` characters before (or after) a range.
fn range_beside(range: &IUIAutomationTextRange, before: bool, max: i32) -> Option<String> {
    // SAFETY: COM calls on live interfaces owned by this thread.
    unsafe {
        let probe = range.Clone().ok()?;
        if before {
            // Collapse to the start, then extend the start backward.
            probe.MoveEndpointByRange(TextPatternRangeEndpoint_End, &probe, TextPatternRangeEndpoint_Start).ok()?;
            probe.MoveEndpointByUnit(TextPatternRangeEndpoint_Start, TextUnit_Character, -max).ok()?;
        } else {
            // Collapse to the end, then extend the end forward.
            probe.MoveEndpointByRange(TextPatternRangeEndpoint_Start, &probe, TextPatternRangeEndpoint_End).ok()?;
            probe.MoveEndpointByUnit(TextPatternRangeEndpoint_End, TextUnit_Character, max).ok()?;
        }
        Some(probe.GetText(max.saturating_add(16)).ok()?.to_string())
    }
}

fn full_text(text: Option<&IUIAutomationTextPattern>, value: Option<&IUIAutomationValuePattern>) -> Option<String> {
    // SAFETY: COM calls on live interfaces owned by this thread.
    unsafe {
        if let Some(text) = text
            && let Ok(document) = text.DocumentRange()
            && let Ok(all) = document.GetText(MAX_VALUE_CHARS)
        {
            return Some(all.to_string());
        }
        if let Some(value) = value
            && let Ok(current) = value.CurrentValue()
        {
            return Some(current.to_string());
        }
        None
    }
}

/* ------------------------------------------------- pure, unit-tested logic */

/// Whether a UIA control takes typed text. `None` when unknown.
pub(crate) fn uia_editable(control: Option<i32>, read_only: Option<bool>, has_text_pattern: bool) -> Option<bool> {
    use control_type::*;
    let control = control?;
    match control {
        EDIT | DOCUMENT | COMBO_BOX => Some(read_only != Some(true)),
        BUTTON | CHECK_BOX | HYPERLINK | IMAGE | LIST_ITEM | LIST | MENU | MENU_BAR | MENU_ITEM | PROGRESS_BAR | RADIO_BUTTON | SCROLL_BAR | SLIDER | SPINNER | TAB | TAB_ITEM | TOOL_BAR | TREE
        | TREE_ITEM | THUMB | SPLIT_BUTTON | HEADER_ITEM | TITLE_BAR => Some(false),
        _ if read_only == Some(false) => Some(true),
        _ if has_text_pattern => Some(read_only != Some(true)),
        // Panes, groups, custom controls: do not block a paste.
        _ => Some(true),
    }
}

/// The last `max` characters of `text`.
pub(crate) fn last_chars(text: &str, max: usize) -> String {
    let count = text.chars().count();
    if count <= max {
        return text.to_string();
    }
    text.chars().skip(count - max).collect()
}

#[cfg(test)]
mod tests {
    use super::control_type::*;
    use super::*;

    #[test]
    fn address_bar_text() {
        assert_eq!(address_from_bar("example.org/docs").as_deref(), Some("https://example.org/docs"));
        assert_eq!(address_from_bar("https://example.com/a b").as_deref(), None);
        assert_eq!(address_from_bar("http://localhost:1420/app").as_deref(), Some("http://localhost:1420/app"));
        assert_eq!(address_from_bar("how to bake bread"), None);
        assert_eq!(address_from_bar("chrome://settings"), None);
        assert_eq!(address_from_bar("file:///C:/x.txt"), None);
        assert_eq!(address_from_bar(""), None);
        assert!(is_browser(r"C:\Program Files\Google\Chrome\Application\chrome.exe"));
        assert!(!is_browser(r"C:\Windows\notepad.exe"));
    }

    #[test]
    fn frame_host_is_recognized() {
        assert!(is_frame_host(r"C:\Windows\System32\ApplicationFrameHost.exe"));
        assert!(is_frame_host("applicationframehost.EXE"));
        assert!(!is_frame_host(r"C:\Windows\System32\notepad.exe"));
    }

    #[test]
    fn edit_like_controls_are_editable_unless_read_only() {
        assert_eq!(uia_editable(Some(EDIT), None, false), Some(true));
        assert_eq!(uia_editable(Some(EDIT), Some(true), true), Some(false));
        assert_eq!(uia_editable(Some(DOCUMENT), Some(false), true), Some(true));
        assert_eq!(uia_editable(Some(COMBO_BOX), None, false), Some(true));
    }

    #[test]
    fn controls_and_unknowns() {
        assert_eq!(uia_editable(Some(BUTTON), None, false), Some(false));
        assert_eq!(uia_editable(Some(TREE_ITEM), Some(false), false), Some(false));
        // A pane with a writable value pattern.
        assert_eq!(uia_editable(Some(50033), Some(false), false), Some(true));
        // Unknown custom control: do not block the paste.
        assert_eq!(uia_editable(Some(50025), None, false), Some(true));
        assert_eq!(uia_editable(None, None, false), None);
    }

    #[test]
    fn tail_characters() {
        assert_eq!(last_chars("hello", 3), "llo");
        assert_eq!(last_chars("hi", 10), "hi");
        assert_eq!(last_chars("a\u{1F600}b", 2), "\u{1F600}b");
    }
}
