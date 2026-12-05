//! The Chrome extension's connection on Windows (idea 12; not verified on
//! hardware). The macOS side is a private Unix socket (`browser.rs`); here it
//! is a named pipe with Flow MCP's rules, and Chrome finds the host through
//! the per-user registry. The pure rules are in `platform/windows/nmhost.rs`.
//!
//! - The pipe: `\\.\pipe\FlowShip-chrome-<user SID>-<session>`
//!   (`flowship_mcp::wire::chrome_socket_path`), made by `pipe::instance`: a
//!   protected DACL for the user's SID alone, remote clients rejected, the
//!   first instance FlowShip's own. Each client must run as the same user
//!   (`same_user_process`), and the host checks that FlowShip, as this user and
//!   with at least its rights, holds the pipe (`winpipe`).
//! - The program on the other end: `is_chrome_host` asks Windows for the
//!   client's program and its parents, and lets in only FlowShip's own
//!   `flowship-mcp.exe`, started by Chrome (directly, or through the command
//!   prompt Chrome starts hosts with). A parent that started after its child
//!   is a reused process id and does not count.
//! - The registry: `HKCU\Software\Google\Chrome\NativeMessagingHosts\<host>`
//!   names the manifest in `%LOCALAPPDATA%\FlowShip`. Only Connect Chrome and
//!   Disconnect write it; in test builds these functions refuse, so no test
//!   can write the real registry.

#![allow(clippy::upper_case_acronyms)]

use super::browser::Link;
use crate::platform::windows::nmhost;
use std::ffi::c_void;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Notify;
use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE};
use windows::Win32::System::Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};

/// Accepts the Chrome host on the pipe `name` until `stop` fires. A client of another user is dropped at once;
/// the link checks the program and says hello (`Link::serve_halves`).
pub(super) fn listen(link: Arc<Link>, name: &str, stop: Arc<Notify>) -> Result<(), String> {
    let name = name.to_string();
    // Created here, so a name held by another program is reported at once.
    let mut next = super::pipe::instance(&name, true)?;
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::select! {
                connected = next.connect() => {
                    if let Err(e) = connected {
                        log::warn!("chrome: pipe connect failed: {e}");
                        tokio::time::sleep(Duration::from_millis(200)).await;
                        match super::pipe::instance(&name, false) {
                            Ok(fresh) => next = fresh,
                            Err(e) => { log::warn!("chrome: {e}"); break; }
                        }
                        continue;
                    }
                    // The next client needs a fresh instance before this one is handed off.
                    let fresh = match super::pipe::instance(&name, false) {
                        Ok(fresh) => fresh,
                        Err(e) => { log::warn!("chrome: {e}"); break; }
                    };
                    let pipe = std::mem::replace(&mut next, fresh);
                    let pid = super::pipe::client_pid(&pipe);
                    if !pid.is_some_and(flowship_mcp::winpipe::same_user_process) {
                        log::warn!("chrome: refused a connection from another user");
                        continue;
                    }
                    let (read, write) = tokio::io::split(pipe);
                    tauri::async_runtime::spawn(link.clone().serve_halves(read, write, pid));
                }
                () = stop.notified() => break,
            }
        }
    });
    Ok(())
}

/* ------------------------------------------------------- the other end */

/// `TH32CS_SNAPPROCESS`.
const SNAP_PROCESSES: u32 = 0x2;

/// `PROCESSENTRY32W`.
#[repr(C)]
#[allow(dead_code)]
struct ProcessEntry {
    size: u32,
    usage: u32,
    pid: u32,
    default_heap: usize,
    module: u32,
    threads: u32,
    parent: u32,
    priority: i32,
    flags: u32,
    exe: [u16; 260],
}

// The process snapshot functions; the `windows` crate features enabled for the app do not include them.
#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> *mut c_void;
    fn Process32FirstW(snapshot: *mut c_void, entry: *mut ProcessEntry) -> i32;
    fn Process32NextW(snapshot: *mut c_void, entry: *mut ProcessEntry) -> i32;
}

/// The id of the process that started `pid`, as Windows recorded it.
fn parent_id(pid: u32) -> Option<u32> {
    // SAFETY: a snapshot of every process, closed below.
    let snapshot = unsafe { CreateToolhelp32Snapshot(SNAP_PROCESSES, 0) };
    if snapshot.is_null() || snapshot == (-1isize as *mut c_void) {
        return None;
    }
    // SAFETY: a zeroed PROCESSENTRY32W with its size set, as the API asks.
    let mut entry: ProcessEntry = unsafe { std::mem::zeroed() };
    entry.size = std::mem::size_of::<ProcessEntry>() as u32;
    let mut found = None;
    // SAFETY: a live snapshot and a valid entry.
    let mut more = unsafe { Process32FirstW(snapshot, &mut entry) } != 0;
    while more {
        if entry.pid == pid {
            found = Some(entry.parent);
            break;
        }
        // SAFETY: as above.
        more = unsafe { Process32NextW(snapshot, &mut entry) } != 0;
    }
    // SAFETY: the snapshot handle opened above, closed once.
    let _ = unsafe { CloseHandle(HANDLE(snapshot)) };
    found.filter(|&p| p != 0 && p != pid)
}

/// When a process started (100 ns units), or None when it cannot be read.
fn started_at(pid: u32) -> Option<u64> {
    // SAFETY: opening a process handle with the least access that allows the query; closed below.
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let (mut created, mut exited, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
    // SAFETY: a live handle and four valid out pointers.
    let ok = unsafe { GetProcessTimes(process, &mut created, &mut exited, &mut kernel, &mut user) }.is_ok();
    // SAFETY: closing the handle opened above.
    let _ = unsafe { CloseHandle(process) };
    ok.then(|| (u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime))
}

/// The process that started `pid`, if it still runs: a parent that started after its child is another
/// program that got the same id, and does not count.
fn parent_of(pid: u32) -> Option<u32> {
    let parent = parent_id(pid)?;
    (started_at(parent)? <= started_at(pid)?).then_some(parent)
}

fn program_of(pid: u32) -> Option<String> {
    Some(crate::platform::windows::context::exe_path(pid)).filter(|p| !p.is_empty())
}

/// Whether the process at `pid` is FlowShip's own host (`server`), started by Chrome.
pub(crate) fn is_chrome_host(pid: u32, server: &Path) -> bool {
    let parent = parent_of(pid);
    let grandparent = parent.and_then(parent_of);
    nmhost::started_by_chrome(program_of(pid).as_deref(), &server.to_string_lossy(), parent.and_then(program_of).as_deref(), grandparent.and_then(program_of).as_deref())
}

/* ------------------------------------------------------------ the registry */

/// Points Chrome at the manifest: the default value of the host's key under HKEY_CURRENT_USER.
#[cfg(not(test))]
pub(crate) fn register(host: &str, manifest: &Path) -> Result<(), String> {
    use crate::platform::windows::util::wide;
    use windows::Win32::System::Registry::{HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ, RegCloseKey, RegCreateKeyExW, RegSetValueExW};
    use windows::core::PCWSTR;
    let key = wide(&nmhost::registry_key(host)?);
    let mut handle = HKEY::default();
    // SAFETY: a NUL-terminated key name under the current user's hive; the key is closed below.
    let made = unsafe { RegCreateKeyExW(HKEY_CURRENT_USER, PCWSTR(key.as_ptr()), None, PCWSTR::null(), REG_OPTION_NON_VOLATILE, KEY_SET_VALUE, None, &mut handle, None) };
    if made.is_err() {
        return Err(format!("Chrome could not be told where FlowShip's connection file is ({}).", windows::core::Error::from(made.to_hresult()).message()));
    }
    let value = wide(&manifest.to_string_lossy());
    // REG_SZ data is the UTF-16 text with its NUL, as bytes.
    let bytes: Vec<u8> = value.iter().flat_map(|u| u.to_le_bytes()).collect();
    // SAFETY: an open key; the default value (no name).
    let set = unsafe { RegSetValueExW(handle, PCWSTR::null(), None, REG_SZ, Some(&bytes)) };
    // SAFETY: the key opened above, closed once.
    let _ = unsafe { RegCloseKey(handle) };
    if set.is_err() {
        return Err(format!("Chrome could not be told where FlowShip's connection file is ({}).", windows::core::Error::from(set.to_hresult()).message()));
    }
    Ok(())
}

/// Takes the host's key away. True when there was one.
#[cfg(not(test))]
pub(crate) fn unregister(host: &str) -> Result<bool, String> {
    use crate::platform::windows::util::wide;
    use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RegDeleteKeyW};
    use windows::core::PCWSTR;
    let key = wide(&nmhost::registry_key(host)?);
    // SAFETY: a NUL-terminated key name under the current user's hive. The key has no subkeys.
    let status = unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, PCWSTR(key.as_ptr())) };
    if status.is_ok() {
        Ok(true)
    } else if status == ERROR_FILE_NOT_FOUND {
        Ok(false)
    } else {
        Err(format!("Chrome's entry for FlowShip could not be removed ({}).", windows::core::Error::from(status.to_hresult()).message()))
    }
}

/// The manifest path the host's key names now, if any.
#[cfg(not(test))]
pub(crate) fn registered(host: &str) -> Option<String> {
    use windows::Win32::System::Registry::HKEY_CURRENT_USER;
    crate::platform::windows::util::reg_string(HKEY_CURRENT_USER, &nmhost::registry_key(host).ok()?, "")
}

/// Test builds never write or read the real registry.
#[cfg(test)]
pub(crate) fn register(_host: &str, _manifest: &Path) -> Result<(), String> {
    Err("A test never writes the registry.".into())
}

#[cfg(test)]
pub(crate) fn unregister(_host: &str) -> Result<bool, String> {
    Err("A test never writes the registry.".into())
}

#[cfg(test)]
pub(crate) fn registered(_host: &str) -> Option<String> {
    None
}

/// Whether Google Chrome is installed for every user or for this one: its program in its install folders, or
/// its App Paths entry (which its installer writes).
pub(crate) fn chrome_installed() -> bool {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    let var = |k: &str| std::env::var_os(k).map(std::path::PathBuf::from);
    if nmhost::chrome_candidates(&[var("ProgramFiles"), var("ProgramFiles(x86)"), var("LOCALAPPDATA")]).iter().any(|p| p.is_file()) {
        return true;
    }
    let app_paths = r"Software\Microsoft\Windows\CurrentVersion\App Paths\chrome.exe";
    [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE].into_iter().filter_map(|root| crate::platform::windows::util::reg_string(root, app_paths, "")).any(|p| nmhost::is_chrome(&p) && Path::new(&p).is_file())
}
