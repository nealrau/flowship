//! Windows transport for the bridge: a named pipe that only the current user
//! can open (idea 9). Not verified on hardware: it type-checks against the
//! Windows target, and the windows-latest CI job is its first real run.
//!
//! - The pipe is `\\.\pipe\FlowShip-flow-<user SID>-<session id>`, so two users
//!   never share a name, and neither do two sessions of one user (the console
//!   and Remote Desktop each have their own FlowShip). FlowShip creates it with
//!   a DACL that grants only that SID and rejects remote clients.
//! - The bridge opens it with `SECURITY_IDENTIFICATION`, so FlowShip can
//!   identify the bridge but never act as it, and then checks the process on
//!   the other end: the same user, an integrity level at least the bridge's
//!   own (a low-integrity program of the same user that took the name while
//!   Flow MCP was off is refused), and the FlowShip executable. A bridge whose
//!   agent was started as administrator refuses a FlowShip that runs normally,
//!   and says so: start the agent the same way as FlowShip (`pipe_owner`).
//! - The handle is overlapped, so the reader thread can wait for a line while
//!   another thread writes a call or a cancel. Synchronous pipe handles
//!   serialize every read and write, which would hold a cancel behind a read.
//!
//! Standard library only, like the rest of the crate: the few kernel32 and
//! advapi32 functions are declared here.

#![allow(clippy::upper_case_acronyms)]

use std::ffi::c_void;
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;

use crate::pipe_owner::{Owner, judge};

type HANDLE = *mut c_void;
type BOOL = i32;

const INVALID_HANDLE_VALUE: HANDLE = -1isize as HANDLE;
const GENERIC_READ: u32 = 0x8000_0000;
const GENERIC_WRITE: u32 = 0x4000_0000;
const OPEN_EXISTING: u32 = 3;
const FILE_FLAG_OVERLAPPED: u32 = 0x4000_0000;
const SECURITY_SQOS_PRESENT: u32 = 0x0010_0000;
const SECURITY_IDENTIFICATION: u32 = 0x0001_0000;
const ERROR_FILE_NOT_FOUND: i32 = 2;
const ERROR_ACCESS_DENIED: i32 = 5;
const ERROR_BROKEN_PIPE: i32 = 109;
const ERROR_PIPE_BUSY: i32 = 231;
const ERROR_PIPE_NOT_CONNECTED: i32 = 233;
const ERROR_OPERATION_ABORTED: i32 = 995;
const ERROR_IO_PENDING: i32 = 997;
const WAIT_OBJECT_0: u32 = 0;
const WAIT_TIMEOUT: u32 = 258;
const INFINITE: u32 = u32::MAX;
const TOKEN_QUERY: u32 = 0x0008;
const TOKEN_USER_CLASS: u32 = 1;
const TOKEN_INTEGRITY_LEVEL_CLASS: u32 = 25;
const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;

#[repr(C)]
struct OVERLAPPED {
    internal: usize,
    internal_high: usize,
    offset: u32,
    offset_high: u32,
    h_event: HANDLE,
}

#[repr(C)]
struct SID_AND_ATTRIBUTES {
    sid: *mut c_void,
    attributes: u32,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateFileW(name: *const u16, access: u32, share: u32, security: *mut c_void, disposition: u32, flags: u32, template: HANDLE) -> HANDLE;
    fn ReadFile(file: HANDLE, buffer: *mut u8, len: u32, read: *mut u32, overlapped: *mut OVERLAPPED) -> BOOL;
    fn WriteFile(file: HANDLE, buffer: *const u8, len: u32, written: *mut u32, overlapped: *mut OVERLAPPED) -> BOOL;
    fn GetOverlappedResult(file: HANDLE, overlapped: *mut OVERLAPPED, transferred: *mut u32, wait: BOOL) -> BOOL;
    fn CancelIoEx(file: HANDLE, overlapped: *mut OVERLAPPED) -> BOOL;
    fn CreateEventW(security: *mut c_void, manual_reset: BOOL, initial: BOOL, name: *const u16) -> HANDLE;
    fn SetEvent(event: HANDLE) -> BOOL;
    fn WaitForMultipleObjects(count: u32, handles: *const HANDLE, wait_all: BOOL, millis: u32) -> u32;
    fn WaitNamedPipeW(name: *const u16, millis: u32) -> BOOL;
    fn GetNamedPipeServerProcessId(pipe: HANDLE, pid: *mut u32) -> BOOL;
    fn ProcessIdToSessionId(pid: u32, session: *mut u32) -> BOOL;
    fn GetCurrentProcessId() -> u32;
    fn QueryFullProcessImageNameW(process: HANDLE, flags: u32, name: *mut u16, size: *mut u32) -> BOOL;
    fn OpenProcess(access: u32, inherit: BOOL, pid: u32) -> HANDLE;
    fn GetCurrentProcess() -> HANDLE;
    fn CloseHandle(handle: HANDLE) -> BOOL;
    fn LocalFree(memory: *mut c_void) -> *mut c_void;
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn OpenProcessToken(process: HANDLE, access: u32, token: *mut HANDLE) -> BOOL;
    fn GetTokenInformation(token: HANDLE, class: u32, info: *mut c_void, len: u32, returned: *mut u32) -> BOOL;
    fn EqualSid(a: *mut c_void, b: *mut c_void) -> BOOL;
    fn ConvertSidToStringSidW(sid: *mut c_void, out: *mut *mut u16) -> BOOL;
    fn GetSidSubAuthorityCount(sid: *mut c_void) -> *mut u8;
    fn GetSidSubAuthority(sid: *mut c_void, index: u32) -> *mut u32;
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// An owned handle, closed on drop.
struct Owned(HANDLE);

impl Owned {
    fn new(handle: HANDLE) -> Option<Owned> {
        (!handle.is_null() && handle != INVALID_HANDLE_VALUE).then_some(Owned(handle))
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: the handle is owned here and closed once.
        unsafe { CloseHandle(self.0) };
    }
}

/* -------------------------------------------------------------- identity */

/// The user a process runs as, as the bytes of a TOKEN_USER buffer.
fn token_user(process: HANDLE) -> Option<Vec<u64>> {
    token_info(process, TOKEN_USER_CLASS)
}

/// A process's integrity level: the last sub-authority of its mandatory
/// label (0x2000 medium, 0x3000 high, 0x1000 low).
fn integrity_of(process: HANDLE) -> Option<u32> {
    let mut label = token_info(process, TOKEN_INTEGRITY_LEVEL_CLASS)?;
    // A TOKEN_MANDATORY_LABEL is one SID_AND_ATTRIBUTES, like a TOKEN_USER.
    let sid = sid_of(&mut label);
    // SAFETY: the SID points into `label`; the count and index stay inside it.
    unsafe {
        let count = GetSidSubAuthorityCount(sid);
        if count.is_null() || *count == 0 {
            return None;
        }
        let rid = GetSidSubAuthority(sid, u32::from(*count) - 1);
        (!rid.is_null()).then(|| *rid)
    }
}

/// The executable's file name without ".exe" ("FlowShip").
fn exe_stem(process: HANDLE) -> Option<String> {
    let mut buffer = vec![0u16; 1024];
    let mut size = buffer.len() as u32;
    // SAFETY: the buffer holds `size` units.
    if unsafe { QueryFullProcessImageNameW(process, 0, buffer.as_mut_ptr(), &mut size) } == 0 {
        return None;
    }
    let path = String::from_utf16_lossy(&buffer[..(size as usize).min(buffer.len())]);
    let name = path.rsplit(['\\', '/']).next().unwrap_or(&path).to_string();
    Some(name.strip_suffix(".exe").or_else(|| name.strip_suffix(".EXE")).unwrap_or(&name).to_string())
}

fn token_info(process: HANDLE, class: u32) -> Option<Vec<u64>> {
    let mut token: HANDLE = std::ptr::null_mut();
    // SAFETY: `token` is a valid out pointer; the process handle is open.
    if unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) } == 0 {
        return None;
    }
    let token = Owned::new(token)?;
    let mut size = 0u32;
    // SAFETY: a size query with no buffer.
    unsafe { GetTokenInformation(token.0, class, std::ptr::null_mut(), 0, &mut size) };
    if size == 0 || size > 4096 {
        return None;
    }
    // u64 elements keep the buffer aligned for SID_AND_ATTRIBUTES.
    let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
    // SAFETY: the buffer holds at least `size` bytes.
    let ok = unsafe { GetTokenInformation(token.0, class, buffer.as_mut_ptr().cast(), size, &mut size) };
    (ok != 0).then_some(buffer)
}

fn sid_of(token_user: &mut [u64]) -> *mut c_void {
    // SAFETY: a TOKEN_USER starts with one SID_AND_ATTRIBUTES whose SID points
    // into the same buffer.
    unsafe { (*(token_user.as_mut_ptr() as *const SID_AND_ATTRIBUTES)).sid }
}

/// The current user's SID as text ("S-1-5-21-...").
pub fn current_user_sid() -> Option<String> {
    // SAFETY: the pseudo handle of this process needs no closing.
    let mut user = token_user(unsafe { GetCurrentProcess() })?;
    let mut text: *mut u16 = std::ptr::null_mut();
    // SAFETY: the SID is valid while `user` lives; `text` is freed below.
    if unsafe { ConvertSidToStringSidW(sid_of(&mut user), &mut text) } == 0 || text.is_null() {
        return None;
    }
    // SAFETY: a NUL-terminated string from the system.
    let len = (0..4096).take_while(|&i| unsafe { *text.add(i) } != 0).count();
    // SAFETY: `len` units were just read.
    let sid = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(text, len) });
    // SAFETY: allocated by ConvertSidToStringSidW with LocalAlloc.
    unsafe { LocalFree(text.cast()) };
    Some(sid)
}

/// True when process `pid` runs as the same user as this process.
pub fn same_user_process(pid: u32) -> bool {
    // SAFETY: plain open; closed by `Owned`.
    let Some(process) = Owned::new(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) }) else { return false };
    let (Some(mut theirs), Some(mut ours)) = (token_user(process.0), token_user(unsafe { GetCurrentProcess() })) else { return false };
    // SAFETY: both SIDs point into live buffers.
    unsafe { EqualSid(sid_of(&mut theirs), sid_of(&mut ours)) != 0 }
}

/// True when process `pid` is FlowShip itself for this bridge: the same user,
/// an integrity level at least this process's, and an executable named after
/// the app ("FlowShip.exe", or "flowship.exe" in a development build).
pub fn is_flowship_server(pid: u32) -> bool {
    server_owner(pid) == Owner::FlowShip
}

/// Who process `pid` is for this bridge (`pipe_owner::judge`).
pub fn server_owner(pid: u32) -> Owner {
    // A process may talk to itself (the app's own tests host both ends).
    // SAFETY: plain query.
    if pid == unsafe { GetCurrentProcessId() } {
        return Owner::FlowShip;
    }
    // SAFETY: plain open; closed by `Owned`.
    let Some(process) = Owned::new(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) }) else { return Owner::Unknown };
    let same_user = {
        // SAFETY: the pseudo handle of this process needs no closing.
        let (theirs, ours) = (token_user(process.0), token_user(unsafe { GetCurrentProcess() }));
        match (theirs, ours) {
            // SAFETY: both SIDs point into live buffers.
            (Some(mut theirs), Some(mut ours)) => Some(unsafe { EqualSid(sid_of(&mut theirs), sid_of(&mut ours)) != 0 }),
            _ => None,
        }
    };
    // SAFETY: the pseudo handle of this process needs no closing.
    let (theirs, ours) = (integrity_of(process.0), integrity_of(unsafe { GetCurrentProcess() }));
    let name_ok = exe_stem(process.0).map(|stem| server_name_ok(&stem));
    judge(same_user, theirs, ours, name_ok)
}

/// The app's executable name, in any case.
pub fn server_name_ok(stem: &str) -> bool {
    stem.eq_ignore_ascii_case(crate::brand::app_name())
}

/// This process's Windows session (0 when it cannot be read).
fn session_id() -> u32 {
    let mut session = 0u32;
    // SAFETY: a valid out pointer for this process's id.
    if unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut session) } == 0 {
        return 0;
    }
    session
}

/// The pipe name for this user and session: `\\.\pipe\FlowShip-flow-<SID>-<session>`.
pub fn pipe_name_for(app: &str, sid: &str, session: u32) -> String {
    named(app, "flow", sid, session)
}

/// The Chrome extension's pipe for this user and session, `\\.\pipe\FlowShip-chrome-<SID>-<session>`, with the
/// same rules as Flow MCP's (idea 12 on Windows): only that user, no remote clients, FlowShip's own process on
/// the other end.
pub fn chrome_pipe_name_for(app: &str, sid: &str, session: u32) -> String {
    named(app, "chrome", sid, session)
}

fn named(app: &str, kind: &str, sid: &str, session: u32) -> String {
    let clean: String = sid.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
    format!(r"\\.\pipe\{app}-{kind}-{clean}-{session}")
}

/// Where FlowShip listens on Windows, or None when the user is unknown.
pub fn default_pipe_path() -> Option<PathBuf> {
    current_user_sid().map(|sid| PathBuf::from(pipe_name_for(crate::brand::app_name(), &sid, session_id())))
}

/// Where FlowShip listens for the Chrome host on Windows, or None when the user is unknown.
pub fn default_chrome_pipe_path() -> Option<PathBuf> {
    current_user_sid().map(|sid| PathBuf::from(chrome_pipe_name_for(crate::brand::app_name(), &sid, session_id())))
}

/* ---------------------------------------------------------------- client */

struct Inner {
    pipe: Owned,
    /// Set by `shutdown`; every wait also wakes on it.
    stop: Owned,
    read_timeout: Mutex<Option<Duration>>,
    write_timeout: Duration,
}

// SAFETY: the handles are kernel objects usable from any thread; overlapped
// I/O with a fresh OVERLAPPED per operation is safe to run concurrently.
unsafe impl Send for Inner {}
unsafe impl Sync for Inner {}

/// One end of an open pipe; clones share the connection.
#[derive(Clone)]
pub struct PipeStream(Arc<Inner>);

/// Why opening the pipe failed.
pub enum OpenError {
    /// Nobody listens (FlowShip is not running, or Flow MCP is off).
    NotRunning(io::Error),
    /// The pipe exists but this user may not open it.
    Denied(io::Error),
    /// The process on the other end is not FlowShip for this bridge, and why.
    WrongOwner(Owner),
    Other(io::Error),
}

impl PipeStream {
    /// Opens the pipe, waiting up to `busy_wait` while every instance is busy.
    pub fn connect(name: &std::path::Path, busy_wait: Duration, write_timeout: Duration) -> Result<PipeStream, OpenError> {
        let name = wide(&name.to_string_lossy());
        let started = std::time::Instant::now();
        let pipe = loop {
            // SAFETY: NUL-terminated name; no security attributes or template.
            let handle = unsafe {
                CreateFileW(
                    name.as_ptr(),
                    GENERIC_READ | GENERIC_WRITE,
                    0,
                    std::ptr::null_mut(),
                    OPEN_EXISTING,
                    FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION,
                    std::ptr::null_mut(),
                )
            };
            if let Some(owned) = Owned::new(handle) {
                break owned;
            }
            let error = io::Error::last_os_error();
            match error.raw_os_error() {
                Some(ERROR_PIPE_BUSY) if started.elapsed() < busy_wait => {
                    let left = busy_wait.saturating_sub(started.elapsed()).as_millis().clamp(1, u32::MAX as u128) as u32;
                    // SAFETY: NUL-terminated name.
                    unsafe { WaitNamedPipeW(name.as_ptr(), left) };
                }
                Some(ERROR_FILE_NOT_FOUND) | Some(ERROR_PIPE_BUSY) => return Err(OpenError::NotRunning(error)),
                Some(ERROR_ACCESS_DENIED) => return Err(OpenError::Denied(error)),
                _ => return Err(OpenError::Other(error)),
            }
        };
        let mut server = 0u32;
        // SAFETY: open pipe handle and a valid out pointer.
        let owner = if unsafe { GetNamedPipeServerProcessId(pipe.0, &mut server) } == 0 { Owner::Unknown } else { server_owner(server) };
        if owner != Owner::FlowShip {
            return Err(OpenError::WrongOwner(owner));
        }
        // SAFETY: an unnamed manual-reset event, initially off.
        let stop = Owned::new(unsafe { CreateEventW(std::ptr::null_mut(), 1, 0, std::ptr::null()) }).ok_or_else(|| OpenError::Other(io::Error::last_os_error()))?;
        Ok(PipeStream(Arc::new(Inner { pipe, stop, read_timeout: Mutex::new(None), write_timeout })))
    }

    pub fn set_read_timeout(&self, timeout: Option<Duration>) {
        *crate::relay::lock(&self.0.read_timeout) = timeout;
    }

    /// Ends the connection: pending and later reads and writes fail at once.
    pub fn shutdown(&self) {
        // SAFETY: the event and pipe handles live as long as `self`.
        unsafe {
            SetEvent(self.0.stop.0);
            CancelIoEx(self.0.pipe.0, std::ptr::null_mut());
        }
    }

    /// One overlapped read or write, waiting at most `timeout`, or until `shutdown`.
    fn io(&self, write: bool, buf: *mut u8, len: usize, timeout: Option<Duration>) -> io::Result<usize> {
        let len = u32::try_from(len).unwrap_or(u32::MAX);
        // SAFETY: an unnamed manual-reset event for this one operation.
        let event = Owned::new(unsafe { CreateEventW(std::ptr::null_mut(), 1, 0, std::ptr::null()) }).ok_or_else(io::Error::last_os_error)?;
        let mut overlapped = OVERLAPPED { internal: 0, internal_high: 0, offset: 0, offset_high: 0, h_event: event.0 };
        let mut done = 0u32;
        let pipe = self.0.pipe.0;
        // SAFETY: `buf` holds `len` bytes and, like `overlapped`, outlives the
        // operation: every path below waits for it to complete or be cancelled.
        let started = unsafe { if write { WriteFile(pipe, buf, len, &mut done, &mut overlapped) } else { ReadFile(pipe, buf, len, &mut done, &mut overlapped) } };
        if started == 0 {
            let error = io::Error::last_os_error();
            if error.raw_os_error() != Some(ERROR_IO_PENDING) {
                return Err(map_error(error));
            }
            let waits = [event.0, self.0.stop.0];
            let millis = timeout.map_or(INFINITE, |t| t.as_millis().clamp(1, (INFINITE - 1) as u128) as u32);
            // SAFETY: two live event handles.
            let woke = unsafe { WaitForMultipleObjects(2, waits.as_ptr(), 0, millis) };
            if woke != WAIT_OBJECT_0 {
                // Timed out or shut down: cancel, then wait for the cancel to land.
                // SAFETY: cancels this operation only.
                unsafe { CancelIoEx(pipe, &mut overlapped) };
                // SAFETY: waits for the operation that owns `overlapped`.
                let finished = unsafe { GetOverlappedResult(pipe, &mut overlapped, &mut done, 1) } != 0;
                if finished && done > 0 {
                    return Ok(done as usize);
                }
                return Err(if woke == WAIT_TIMEOUT { io::Error::from(io::ErrorKind::TimedOut) } else { io::Error::from(io::ErrorKind::NotConnected) });
            }
        }
        // SAFETY: the operation has completed (or completed synchronously).
        if unsafe { GetOverlappedResult(pipe, &mut overlapped, &mut done, 1) } == 0 {
            return Err(map_error(io::Error::last_os_error()));
        }
        Ok(done as usize)
    }
}

/// A closed pipe reads as the end of the stream.
fn map_error(error: io::Error) -> io::Error {
    match error.raw_os_error() {
        Some(ERROR_BROKEN_PIPE) | Some(ERROR_PIPE_NOT_CONNECTED) => io::Error::from(io::ErrorKind::UnexpectedEof),
        Some(ERROR_OPERATION_ABORTED) => io::Error::from(io::ErrorKind::NotConnected),
        _ => error,
    }
}

impl Read for PipeStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let timeout = *crate::relay::lock(&self.0.read_timeout);
        match self.io(false, buf.as_mut_ptr(), buf.len(), timeout) {
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => Ok(0),
            other => other,
        }
    }
}

impl Write for PipeStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        // WriteFile only reads from the buffer.
        self.io(true, buf.as_ptr().cast_mut(), buf.len(), Some(self.0.write_timeout))
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pipe_names_are_per_user_and_clean() {
        assert_eq!(pipe_name_for("FlowShip", "S-1-5-21-1-2-3-1001", 1), r"\\.\pipe\FlowShip-flow-S-1-5-21-1-2-3-1001-1");
        assert_eq!(pipe_name_for("FlowShip", "S-1\\..\\x", 2), r"\\.\pipe\FlowShip-flow-S-1x-2");
        assert_eq!(chrome_pipe_name_for("FlowShip", "S-1-5-21-1-2-3-1001", 1), r"\\.\pipe\FlowShip-chrome-S-1-5-21-1-2-3-1001-1");
        assert_eq!(chrome_pipe_name_for("FlowShip", "S-1\\..\\x", 2), r"\\.\pipe\FlowShip-chrome-S-1x-2");
        assert!(server_name_ok("FlowShip") && server_name_ok("flowship") && !server_name_ok("FlowShip-helper"));
    }
}
