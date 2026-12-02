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
//! process (UIPI); that failure is silent.

use std::sync::{Mutex, MutexGuard};
use std::thread;
use std::time::Duration;

use ::windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
use ::windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData,
    GetClipboardSequenceNumber, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use ::windows::Win32::System::Memory::{
    GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
};
use ::windows::Win32::UI::Input::KeyboardAndMouse::{INPUT, SendInput};
use ::windows::core::w;

use super::super::{FieldContext, InsertMethod, PlatformError};
use super::keys::{key_input, vk};

pub(crate) const CF_UNICODETEXT: u32 = 13;
const PRE_PASTE_DELAY: Duration = Duration::from_millis(30);
const RESTORE_DELAY: Duration = Duration::from_millis(1000);
const SNAPSHOT_CAP_BYTES: usize = 64 * 1024 * 1024;

static PASTE: Mutex<PasteState> = Mutex::new(PasteState {
    generation: 0,
    pending: None,
});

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
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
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

pub(crate) fn replace_selection(
    text: &str,
    ctx: &FieldContext,
) -> Result<InsertMethod, PlatformError> {
    insert_text(text, ctx)
}

pub(crate) fn copy_to_clipboard(text: &str) -> Result<(), PlatformError> {
    let mut state = lock(&PASTE);
    state.generation = state.generation.wrapping_add(1);
    state.pending = None;
    write_text(text, false)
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
    state.pending = Some(PendingRestore {
        saved,
        our_sequence,
    });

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
    let spawned = thread::Builder::new()
        .name("flowship-clipboard-restore".into())
        .spawn(move || {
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
    let inputs: [INPUT; 4] = [
        key_input(vk::CONTROL, false),
        key_input(vk::V, false),
        key_input(vk::V, true),
        key_input(vk::CONTROL, true),
    ];
    // SAFETY: a valid INPUT array and its element size.
    let sent = unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
    if sent as usize == inputs.len() {
        Ok(())
    } else {
        Err(PlatformError::Other(
            "the paste keystroke was blocked".into(),
        ))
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
    !matches!(
        format,
        0 | CF_BITMAP
            | CF_METAFILEPICT
            | CF_PALETTE
            | CF_ENHMETAFILE
            | CF_OWNERDISPLAY
            | CF_DSPBITMAP
            | CF_DSPMETAFILEPICT
            | CF_DSPENHMETAFILE
            | 0x0200..=0x03FF
    )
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
    let _open = OpenedClipboard::open()
        .ok_or_else(|| PlatformError::Other("the clipboard is busy".into()))?;
    // SAFETY: the clipboard is open.
    unsafe { EmptyClipboard() }
        .map_err(|e| PlatformError::Other(format!("could not clear the clipboard: {e}")))?;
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
    let memory = unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1)) }
        .map_err(|e| PlatformError::Other(format!("out of memory for the clipboard: {e}")))?;
    // SAFETY: the block holds at least `bytes.len()` bytes; on failure we free it,
    // on success the clipboard owns it.
    unsafe {
        let pointer = GlobalLock(memory);
        if pointer.is_null() {
            let _ = GlobalFree(Some(memory));
            return Err(PlatformError::Other(
                "could not lock clipboard memory".into(),
            ));
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), pointer.cast::<u8>(), bytes.len());
        let _ = GlobalUnlock(memory);
        if let Err(error) = SetClipboardData(format, Some(HANDLE(memory.0))) {
            let _ = GlobalFree(Some(memory));
            return Err(PlatformError::Other(format!(
                "could not set clipboard data: {error}"
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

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
