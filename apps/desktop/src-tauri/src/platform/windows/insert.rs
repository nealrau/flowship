//! Putting text into the focused field (Windows, experimental, untested on hardware).
//!
//! Paste path:
//! 1. Save every clipboard format whose data lives in global memory (text,
//!    HTML, RTF, file drops, DIB images, registered formats). GDI handle
//!    formats (bitmaps, metafiles, palettes) and private formats are skipped.
//! 2. Write the text as `CF_UNICODETEXT` plus the registered formats
//!    `ExcludeClipboardContentFromMonitorProcessing`,
//!    `CanIncludeInClipboardHistory` = 0 and `CanUploadToCloudClipboard` = 0,
//!    so Windows clipboard history, cloud sync and clipboard managers skip it.
//! 3. `SendInput` Ctrl+V.
//! 4. About 1 s later, restore the saved formats if `GetClipboardSequenceNumber`
//!    still matches ours and no newer paste took over. Pastes are serialized.
//!
//! `replace_selection` also pastes (Ctrl+V replaces the selection; UI
//! Automation has no reliable way to write a selection). With no editable
//! field the text is copied normally and `InsertMethod::Clipboard` returned.
//! `SendInput` cannot reach elevated (administrator) windows from a normal
//! process (UIPI) and fails silently there, so FlowShip checks the front
//! process first and leaves the text on the clipboard instead. Win, Alt and
//! Shift still held from the talk key are released before Ctrl+V.

use std::sync::{Mutex, MutexGuard};
use std::thread;
use std::time::Duration;

use ::windows::Win32::Foundation::{CloseHandle, GlobalFree, HANDLE, HGLOBAL};
use ::windows::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation};
use ::windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData, GetClipboardSequenceNumber, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use ::windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock};
use ::windows::Win32::System::Threading::{OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION};
use ::windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, INPUT, SendInput};
use ::windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
use ::windows::core::w;

use super::super::{FieldContext, InsertMethod, PlatformError};
use super::keys::{key_input, vk};

pub(crate) const CF_UNICODETEXT: u32 = 13;
const PRE_PASTE_DELAY: Duration = Duration::from_millis(30);
const RESTORE_DELAY: Duration = Duration::from_millis(1000);
const SNAPSHOT_CAP_BYTES: usize = 64 * 1024 * 1024;

static PASTE: Mutex<PasteState> = Mutex::new(PasteState { generation: 0, pending: None });

type Snapshot = Vec<(u32, Vec<u8>)>;

struct PasteState {
    generation: u64,
    pending: Option<PendingRestore>,
}

struct PendingRestore {
    saved: Option<Snapshot>,
    our_sequence: u32,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/* ------------------------------------------------------------- public API */

pub(crate) fn insert_text(text: &str, ctx: &FieldContext) -> Result<InsertMethod, PlatformError> {
    if !ctx.editable {
        copy_to_clipboard(text)?;
        return Ok(InsertMethod::Clipboard);
    }
    if text.is_empty() {
        return Ok(InsertMethod::Paste);
    }
    match paste(text) {
        Ok(()) => Ok(InsertMethod::Paste),
        Err(error) => {
            log::warn!("paste failed ({error}); leaving the text on the clipboard");
            copy_to_clipboard(text)?;
            Ok(InsertMethod::Clipboard)
        }
    }
}

/// Flow's own typing (`crate::uia`): pastes, and never leaves the text on
/// the clipboard when the paste cannot be done (`paste` puts the saved
/// clipboard back on its error paths). Formats the snapshot skips (bitmap
/// handles, private formats) do not come back yet, as for dictation.
pub(crate) fn insert_text_only(text: &str, ctx: &FieldContext) -> Result<InsertMethod, PlatformError> {
    if !ctx.editable {
        return Err(PlatformError::Other("nothing there takes text".into()));
    }
    if text.is_empty() {
        return Ok(InsertMethod::Paste);
    }
    paste(text).map(|()| InsertMethod::Paste)
}

pub(crate) fn replace_selection(text: &str, ctx: &FieldContext) -> Result<InsertMethod, PlatformError> {
    insert_text(text, ctx)
}

pub(crate) fn copy_to_clipboard(text: &str) -> Result<(), PlatformError> {
    let mut state = lock(&PASTE);
    state.generation = state.generation.wrapping_add(1);
    state.pending = None;
    write_text(text, false)
}

/// Undo for text Flow wrote: Obvious mode does not write on Windows yet.
pub(crate) fn take_out_text(_pid: i32, _text: &str, _before: &str) -> bool {
    false
}

/* -------------------------------------------------------------- the paste */

fn paste(text: &str) -> Result<(), PlatformError> {
    let mut state = lock(&PASTE);
    let previous = state.pending.take();
    let generation = state.generation.wrapping_add(1);
    state.generation = generation;

    // SAFETY: plain query.
    let current = unsafe { GetClipboardSequenceNumber() };
    let saved = match previous {
        Some(previous) if previous.our_sequence == current => previous.saved,
        _ => snapshot(),
    };
    if let Err(error) = write_text(text, true) {
        if let Some(saved) = &saved {
            restore(saved);
        }
        return Err(error);
    }
    // SAFETY: plain query.
    let our_sequence = unsafe { GetClipboardSequenceNumber() };
    state.pending = Some(PendingRestore { saved, our_sequence });

    thread::sleep(PRE_PASTE_DELAY);
    if let Err(error) = send_ctrl_v() {
        if let Some(pending) = state.pending.take() {
            restore_if_unchanged(&pending);
        }
        return Err(error);
    }
    drop(state);
    schedule_restore(generation);
    Ok(())
}

fn schedule_restore(generation: u64) {
    let spawned = thread::Builder::new().name("flowship-clipboard-restore".into()).spawn(move || {
        thread::sleep(RESTORE_DELAY);
        let mut state = lock(&PASTE);
        if state.generation != generation {
            return;
        }
        if let Some(pending) = state.pending.take() {
            restore_if_unchanged(&pending);
        }
    });
    if let Err(error) = spawned {
        log::warn!("could not schedule the clipboard restore: {error}");
    }
}

fn restore_if_unchanged(pending: &PendingRestore) {
    // SAFETY: plain query.
    if unsafe { GetClipboardSequenceNumber() } != pending.our_sequence {
        return;
    }
    if let Some(saved) = &pending.saved {
        restore(saved);
    }
}

fn send_ctrl_v() -> Result<(), PlatformError> {
    if foreground_is_elevated_above_us() {
        // UIPI drops the keystroke silently; say so, and the text stays on the clipboard.
        return Err(PlatformError::Other("the app in front runs as administrator, so Windows blocks typing into it".into()));
    }
    let physical = |code: u32| {
        // SAFETY: plain query; the high bit means "down right now".
        unsafe { GetAsyncKeyState(code as i32) < 0 }
    };
    let held: Vec<u32> = RELEASE_BEFORE_PASTE.iter().copied().filter(|&c| physical(c)).collect();
    let ctrl_held = physical(vk::LCONTROL) || physical(vk::RCONTROL);
    let inputs: Vec<INPUT> = paste_keys(&held, ctrl_held).into_iter().map(|(code, up)| key_input(code, up)).collect();
    // SAFETY: a valid INPUT array and its element size.
    let sent = unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
    if sent as usize == inputs.len() { Ok(()) } else { Err(PlatformError::Other("the paste keystroke was blocked".into())) }
}

/// Keys still held from the talk key (Win, Alt) or by the user (Shift) would
/// turn Ctrl+V into another shortcut (Win+Ctrl+V opens the sound output
/// picker on Windows 11), so they are released first.
const RELEASE_BEFORE_PASTE: [u32; 6] = [vk::LWIN, vk::RWIN, vk::LMENU, vk::RMENU, vk::LSHIFT, vk::RSHIFT];

/// The paste keystrokes as (key, up): the mask key first when Win or Alt is
/// released (so Start and the menu bar stay closed), the held keys up, then
/// Ctrl+V. Ctrl is pressed and released only when the user is not holding it.
pub(crate) fn paste_keys(held: &[u32], ctrl_held: bool) -> Vec<(u32, bool)> {
    let mut keys = Vec::new();
    if held.iter().any(|&c| matches!(c, vk::LWIN | vk::RWIN | vk::LMENU | vk::RMENU)) {
        keys.extend([(vk::MASK_KEY, false), (vk::MASK_KEY, true)]);
    }
    keys.extend(held.iter().map(|&c| (c, true)));
    if !ctrl_held {
        keys.push((vk::CONTROL, false));
    }
    keys.extend([(vk::V, false), (vk::V, true)]);
    if !ctrl_held {
        keys.push((vk::CONTROL, true));
    }
    keys
}

/// True when the foreground window belongs to an elevated process and
/// FlowShip is not elevated: Windows then ignores FlowShip's keystrokes.
pub(crate) fn foreground_is_elevated_above_us() -> bool {
    // SAFETY: plain queries; the handle is checked before use.
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.0.is_null() {
        return false;
    }
    let mut pid = 0u32;
    // SAFETY: valid window handle and out pointer.
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    pid != 0 && super::rights::blocked_by_elevation(process_elevated(pid), process_elevated(std::process::id()))
}

/// Whether a process runs elevated; None when it cannot be read.
pub(crate) fn process_elevated(pid: u32) -> Option<bool> {
    // SAFETY: open, query and close a process and its token; handles are closed below.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut token = HANDLE::default();
        let opened = OpenProcessToken(process, TOKEN_QUERY, &mut token);
        let _ = CloseHandle(process);
        opened.ok()?;
        let mut elevation = TOKEN_ELEVATION::default();
        let mut size = 0u32;
        let read = GetTokenInformation(token, TokenElevation, Some((&mut elevation as *mut TOKEN_ELEVATION).cast()), std::mem::size_of::<TOKEN_ELEVATION>() as u32, &mut size);
        let _ = CloseHandle(token);
        read.ok()?;
        Some(elevation.TokenIsElevated != 0)
    }
}

/* ------------------------------------------------------- clipboard access */

/// Open clipboard; closed on drop. Retries because another app may hold it.
struct OpenedClipboard;

impl OpenedClipboard {
    fn open() -> Option<Self> {
        for _ in 0..10 {
            // SAFETY: opening the clipboard for this task (no owner window).
            if unsafe { OpenClipboard(None) }.is_ok() {
                return Some(Self);
            }
            thread::sleep(Duration::from_millis(10));
        }
        None
    }
}

impl Drop for OpenedClipboard {
    fn drop(&mut self) {
        // SAFETY: closes the clipboard this guard opened.
        let _ = unsafe { CloseClipboard() };
    }
}

/// Clipboard formats whose handle is global memory that can be copied as bytes.
pub(crate) fn is_global_memory_format(format: u32) -> bool {
    const CF_BITMAP: u32 = 2;
    const CF_METAFILEPICT: u32 = 3;
    const CF_PALETTE: u32 = 9;
    const CF_ENHMETAFILE: u32 = 14;
    const CF_OWNERDISPLAY: u32 = 0x0080;
    const CF_DSPBITMAP: u32 = 0x0082;
    const CF_DSPMETAFILEPICT: u32 = 0x0083;
    const CF_DSPENHMETAFILE: u32 = 0x008E;
    !matches!(format, 0 | CF_BITMAP | CF_METAFILEPICT | CF_PALETTE | CF_ENHMETAFILE | CF_OWNERDISPLAY | CF_DSPBITMAP | CF_DSPMETAFILEPICT | CF_DSPENHMETAFILE | 0x0200..=0x03FF)
}

fn snapshot() -> Option<Snapshot> {
    let _open = OpenedClipboard::open()?;
    let mut saved = Vec::new();
    let mut total = 0usize;
    let mut format = 0u32;
    loop {
        // SAFETY: enumerating formats while the clipboard is open.
        format = unsafe { EnumClipboardFormats(format) };
        if format == 0 {
            break;
        }
        if !is_global_memory_format(format) {
            continue;
        }
        // SAFETY: the clipboard is open; the handle stays owned by the clipboard.
        let Ok(handle) = (unsafe { GetClipboardData(format) }) else {
            continue;
        };
        let memory = HGLOBAL(handle.0);
        // SAFETY: global memory handle from the clipboard.
        let size = unsafe { GlobalSize(memory) };
        if size == 0 || total.saturating_add(size) > SNAPSHOT_CAP_BYTES {
            continue;
        }
        // SAFETY: lock/copy/unlock of `size` bytes of a live global block.
        let bytes = unsafe {
            let pointer = GlobalLock(memory);
            if pointer.is_null() {
                continue;
            }
            let bytes = std::slice::from_raw_parts(pointer.cast::<u8>(), size).to_vec();
            let _ = GlobalUnlock(memory);
            bytes
        };
        total += size;
        saved.push((format, bytes));
    }
    Some(saved)
}

fn restore(saved: &Snapshot) {
    let Some(_open) = OpenedClipboard::open() else {
        return;
    };
    // SAFETY: the clipboard is open.
    if unsafe { EmptyClipboard() }.is_err() {
        return;
    }
    for (format, bytes) in saved {
        let _ = set_data(*format, bytes);
    }
}

fn write_text(text: &str, transient: bool) -> Result<(), PlatformError> {
    let _open = OpenedClipboard::open().ok_or_else(|| PlatformError::Other("the clipboard is busy".into()))?;
    // SAFETY: the clipboard is open.
    unsafe { EmptyClipboard() }.map_err(|e| PlatformError::Other(format!("could not clear the clipboard: {e}")))?;
    let units: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let bytes: Vec<u8> = units.iter().flat_map(|u| u.to_le_bytes()).collect();
    set_data(CF_UNICODETEXT, &bytes)?;
    if transient {
        let zero = 0u32.to_le_bytes();
        // SAFETY: registering well-known format names (idempotent).
        let formats = unsafe {
            [
                RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing")),
                RegisterClipboardFormatW(w!("CanIncludeInClipboardHistory")),
                RegisterClipboardFormatW(w!("CanUploadToCloudClipboard")),
            ]
        };
        for format in formats.into_iter().filter(|&f| f != 0) {
            let _ = set_data(format, &zero);
        }
    }
    Ok(())
}

/// Copies `bytes` into a new global block and hands it to the clipboard.
fn set_data(format: u32, bytes: &[u8]) -> Result<(), PlatformError> {
    // SAFETY: allocation of at least one byte.
    let memory = unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1)) }.map_err(|e| PlatformError::Other(format!("out of memory for the clipboard: {e}")))?;
    // SAFETY: the block holds at least `bytes.len()` bytes; on failure we free it,
    // on success the clipboard owns it.
    unsafe {
        let pointer = GlobalLock(memory);
        if pointer.is_null() {
            let _ = GlobalFree(Some(memory));
            return Err(PlatformError::Other("could not lock clipboard memory".into()));
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), pointer.cast::<u8>(), bytes.len());
        let _ = GlobalUnlock(memory);
        if let Err(error) = SetClipboardData(format, Some(HANDLE(memory.0))) {
            let _ = GlobalFree(Some(memory));
            return Err(PlatformError::Other(format!("could not set clipboard data: {error}")));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paste_releases_held_keys_first() {
        assert_eq!(paste_keys(&[], false), vec![(vk::CONTROL, false), (vk::V, false), (vk::V, true), (vk::CONTROL, true)]);
        assert_eq!(paste_keys(&[], true), vec![(vk::V, false), (vk::V, true)]);
        assert_eq!(paste_keys(&[vk::LWIN], true), vec![(vk::MASK_KEY, false), (vk::MASK_KEY, true), (vk::LWIN, true), (vk::V, false), (vk::V, true)]);
        assert_eq!(paste_keys(&[vk::LSHIFT], false), vec![(vk::LSHIFT, true), (vk::CONTROL, false), (vk::V, false), (vk::V, true), (vk::CONTROL, true)]);
    }

    #[test]
    fn global_memory_formats() {
        assert!(is_global_memory_format(CF_UNICODETEXT));
        assert!(is_global_memory_format(1)); // CF_TEXT
        assert!(is_global_memory_format(8)); // CF_DIB
        assert!(is_global_memory_format(15)); // CF_HDROP
        assert!(is_global_memory_format(0xC0FE)); // a registered format such as "HTML Format"
        assert!(!is_global_memory_format(2)); // CF_BITMAP
        assert!(!is_global_memory_format(14)); // CF_ENHMETAFILE
        assert!(!is_global_memory_format(0x0250)); // private range
        assert!(!is_global_memory_format(0x0300)); // GDI object range
        assert!(!is_global_memory_format(0));
    }
}
