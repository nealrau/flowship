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
//! - The browser URL is not read on Windows (`url` stays `None`); nearby text
//!   is the window title.

use std::sync::OnceLock;
use std::sync::mpsc::{self, Receiver, Sender, SyncSender};
use std::thread;
use std::time::Duration;

use ::windows::Win32::Foundation::{CloseHandle, HWND};
use ::windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
};
use ::windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use ::windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationTextPattern, IUIAutomationTextRange,
    IUIAutomationValuePattern, TextPatternRangeEndpoint_End, TextPatternRangeEndpoint_Start,
    TextUnit_Character, UIA_TextPatternId, UIA_ValuePatternId,
};
use ::windows::Win32::UI::WindowsAndMessaging::{
    GUITHREADINFO, GetForegroundWindow, GetGUIThreadInfo, GetWindowTextLengthW, GetWindowTextW,
    GetWindowThreadProcessId,
};
use ::windows::core::PWSTR;

use super::super::{AppInfo, FieldContext};
use super::util::file_stem;

const UIA_TIMEOUT: Duration = Duration::from_millis(100);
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
    let mut ctx = FieldContext {
        app: front.app,
        window_title: front.title.clone(),
        nearby_text: front.title,
        ..FieldContext::default()
    };
    match ask_uia(Want::Context { max_chars }) {
        Some(reply) => {
            ctx.editable = reply
                .editable
                .unwrap_or_else(|| caret_exists(front.thread_id));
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

struct Foreground {
    app: AppInfo,
    title: String,
    thread_id: u32,
}

fn foreground() -> Foreground {
    // SAFETY: plain query; may return a null handle.
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.is_invalid() {
        return Foreground {
            app: AppInfo::default(),
            title: String::new(),
            thread_id: 0,
        };
    }
    let title = window_text(hwnd);
    let mut pid = 0u32;
    // SAFETY: `hwnd` came from the system; `pid` is a valid out pointer.
    let thread_id = unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    let path = process_image_path(pid);
    let name = if path.is_empty() {
        String::new()
    } else {
        file_stem(&path)
    };
    Foreground {
        app: AppInfo { id: path, name },
        title,
        thread_id,
    }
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
    let Ok(process) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) })
    else {
        return String::new();
    };
    let mut buffer = vec![0u16; 1024];
    let mut size = buffer.len() as u32;
    // SAFETY: `buffer` holds `size` UTF-16 units; `process` is a live handle.
    let ok = unsafe {
        QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &mut size,
        )
    }
    .is_ok();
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
    let mut info = GUITHREADINFO {
        cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: `info` is a properly sized GUITHREADINFO with cbSize set.
    let ok = unsafe { GetGUIThreadInfo(thread_id, &mut info) }.is_ok();
    ok && !info.hwndCaret.is_invalid()
}

/* ------------------------------------------------------- UI Automation */

enum Want {
    Context { max_chars: usize },
    Text,
}

#[derive(Default)]
struct UiaReply {
    editable: Option<bool>,
    secure: bool,
    before: String,
    after: String,
    selection: Option<String>,
    text: Option<String>,
}

struct UiaRequest {
    want: Want,
    reply: SyncSender<UiaReply>,
}

static UIA_WORKER: OnceLock<Option<Sender<UiaRequest>>> = OnceLock::new();

fn ask_uia(want: Want) -> Option<UiaReply> {
    let sender = UIA_WORKER
        .get_or_init(|| {
            let (tx, rx) = mpsc::channel::<UiaRequest>();
            thread::Builder::new()
                .name("flowship-uia".into())
                .spawn(move || uia_worker(rx))
                .ok()
                .map(|_| tx)
        })
        .as_ref()?;
    let (reply_tx, reply_rx) = mpsc::sync_channel(1);
    sender
        .send(UiaRequest {
            want,
            reply: reply_tx,
        })
        .ok()?;
    reply_rx.recv_timeout(UIA_TIMEOUT).ok()
}

fn uia_worker(requests: Receiver<UiaRequest>) {
    // SAFETY: initializes COM (multithreaded apartment) for this thread only.
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    // SAFETY: standard in-process creation of the UI Automation client object.
    let automation: Option<IUIAutomation> =
        unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) }.ok();
    for request in requests {
        let reply = automation
            .as_ref()
            .and_then(|automation| {
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    query(automation, &request.want)
                }))
                .ok()
            })
            .unwrap_or_default();
        let _ = request.reply.try_send(reply);
    }
}

fn query(automation: &IUIAutomation, want: &Want) -> UiaReply {
    // SAFETY: COM call on a live interface owned by this (MTA) thread; errors
    // come back as `Err`. The same holds for every UIA call in this function.
    let Ok(element) = (unsafe { automation.GetFocusedElement() }) else {
        return UiaReply::default();
    };
    // SAFETY: as above, on the focused element.
    let control = unsafe { element.CurrentControlType() }.ok().map(|c| c.0);
    // SAFETY: as above.
    let secure = unsafe { element.CurrentIsPassword() }
        .map(|b| b.as_bool())
        .unwrap_or(false);
    // SAFETY: as above; the pattern is returned as an owned interface or `Err`.
    let value: Option<IUIAutomationValuePattern> =
        unsafe { element.GetCurrentPatternAs(UIA_ValuePatternId) }.ok();
    let read_only = value
        .as_ref()
        // SAFETY: as above, on the live value pattern.
        .and_then(|v| unsafe { v.CurrentIsReadOnly() }.ok())
        .map(|b| b.as_bool());
    // SAFETY: as above; the pattern is returned as an owned interface or `Err`.
    let text: Option<IUIAutomationTextPattern> =
        unsafe { element.GetCurrentPatternAs(UIA_TextPatternId) }.ok();

    let mut reply = UiaReply {
        editable: uia_editable(control, read_only, text.is_some()),
        secure,
        ..UiaReply::default()
    };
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
    }
    reply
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
            probe
                .MoveEndpointByRange(
                    TextPatternRangeEndpoint_End,
                    &probe,
                    TextPatternRangeEndpoint_Start,
                )
                .ok()?;
            probe
                .MoveEndpointByUnit(TextPatternRangeEndpoint_Start, TextUnit_Character, -max)
                .ok()?;
        } else {
            // Collapse to the end, then extend the end forward.
            probe
                .MoveEndpointByRange(
                    TextPatternRangeEndpoint_Start,
                    &probe,
                    TextPatternRangeEndpoint_End,
                )
                .ok()?;
            probe
                .MoveEndpointByUnit(TextPatternRangeEndpoint_End, TextUnit_Character, max)
                .ok()?;
        }
        Some(probe.GetText(max.saturating_add(16)).ok()?.to_string())
    }
}

fn full_text(
    text: Option<&IUIAutomationTextPattern>,
    value: Option<&IUIAutomationValuePattern>,
) -> Option<String> {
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
pub(crate) fn uia_editable(
    control: Option<i32>,
    read_only: Option<bool>,
    has_text_pattern: bool,
) -> Option<bool> {
    use control_type::*;
    let control = control?;
    match control {
        EDIT | DOCUMENT | COMBO_BOX => Some(read_only != Some(true)),
        BUTTON | CHECK_BOX | HYPERLINK | IMAGE | LIST_ITEM | LIST | MENU | MENU_BAR | MENU_ITEM
        | PROGRESS_BAR | RADIO_BUTTON | SCROLL_BAR | SLIDER | SPINNER | TAB | TAB_ITEM
        | TOOL_BAR | TREE | TREE_ITEM | THUMB | SPLIT_BUTTON | HEADER_ITEM | TITLE_BAR => {
            Some(false)
        }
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
    fn edit_like_controls_are_editable_unless_read_only() {
        assert_eq!(uia_editable(Some(EDIT), None, false), Some(true));
        assert_eq!(uia_editable(Some(EDIT), Some(true), true), Some(false));
        assert_eq!(uia_editable(Some(DOCUMENT), Some(false), true), Some(true));
        assert_eq!(uia_editable(Some(COMBO_BOX), None, false), Some(true));
    }

    #[test]
    fn controls_and_unknowns() {
        assert_eq!(uia_editable(Some(BUTTON), None, false), Some(false));
        assert_eq!(
            uia_editable(Some(TREE_ITEM), Some(false), false),
            Some(false)
        );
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
