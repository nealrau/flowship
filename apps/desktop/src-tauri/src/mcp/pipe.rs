//! Flow MCP on Windows (idea 9): the named pipe the `flowship-mcp` bridge
//! opens, in place of the macOS Unix socket. Not verified on hardware.
//!
//! - Name: `\\.\pipe\FlowShip-flow-<user SID>` (`flowship_mcp::winpipe`), the
//!   same function the bridge uses, so both ends always agree.
//! - Only the current user can open it: the pipe's DACL is protected and
//!   grants GENERIC_ALL to the user's SID alone (`D:P(A;;GA;;;<SID>)`).
//! - Remote clients are rejected, and the first instance is created with
//!   `FILE_FLAG_FIRST_PIPE_INSTANCE`, so another program cannot hold the name
//!   first and receive connections meant for FlowShip.
//! - Each client's process is checked again on connect: a peer that does not
//!   run as the same user is dropped, as on macOS.
//! - The pipe exists only while "Let other agents use Flow" is on; closing it
//!   is the `stop` notification (`Server::close`).
//! - The Chrome extension's pipe (`chrome_pipe.rs`) is made by the same
//!   `instance`, with the same DACL, remote-client and first-instance rules.

use super::server::Server;
use std::os::windows::io::AsRawHandle;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use tokio::net::windows::named_pipe::{NamedPipeServer, PipeMode, ServerOptions};
use tokio::sync::Notify;
use windows::Win32::Foundation::{HANDLE, HLOCAL, LocalFree};
use windows::Win32::Security::Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1};
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows::Win32::System::Pipes::GetNamedPipeClientProcessId;
use windows::core::PCWSTR;

/// The security descriptor text that lets only `sid` open the pipe.
pub(crate) fn sddl_for(sid: &str) -> Option<String> {
    let valid = sid.starts_with("S-1-") && sid.chars().all(|c| c.is_ascii_digit() || c == '-' || c == 'S');
    valid.then(|| format!("D:P(A;;GA;;;{sid})"))
}

/// A security descriptor from SDDL, freed on drop.
struct Descriptor(PSECURITY_DESCRIPTOR);

impl Descriptor {
    fn new(sddl: &str) -> Result<Descriptor, String> {
        let text: Vec<u16> = sddl.encode_utf16().chain(std::iter::once(0)).collect();
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        // SAFETY: NUL-terminated SDDL; the descriptor is freed in Drop.
        unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(PCWSTR(text.as_ptr()), SDDL_REVISION_1, &mut descriptor, None) }.map_err(|e| format!("could not protect the pipe: {e}"))?;
        Ok(Descriptor(descriptor))
    }
}

impl Drop for Descriptor {
    fn drop(&mut self) {
        // SAFETY: allocated by ConvertStringSecurityDescriptorToSecurityDescriptorW with LocalAlloc.
        unsafe {
            let _ = LocalFree(Some(HLOCAL(self.0.0)));
        }
    }
}

/// Creates one pipe instance that only the current user can open.
pub(super) fn instance(name: &str, first: bool) -> Result<NamedPipeServer, String> {
    let sid = flowship_mcp::winpipe::current_user_sid().ok_or("could not read the current user")?;
    let sddl = sddl_for(&sid).ok_or("the current user has an unexpected id")?;
    let descriptor = Descriptor::new(&sddl)?;
    let mut attributes = SECURITY_ATTRIBUTES { nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: descriptor.0.0, bInheritHandle: false.into() };
    let mut options = ServerOptions::new();
    options.first_pipe_instance(first).reject_remote_clients(true).access_inbound(true).access_outbound(true).pipe_mode(PipeMode::Byte);
    // SAFETY: `attributes` and the descriptor it points to outlive the call;
    // the system copies the descriptor into the pipe.
    let pipe = unsafe { options.create_with_security_attributes_raw(name, (&mut attributes as *mut SECURITY_ATTRIBUTES).cast()) };
    drop(descriptor);
    pipe.map_err(|e| if first { format!("could not create the pipe {name} (another program may hold it): {e}") } else { format!("could not create the next pipe instance: {e}") })
}

/// The process id of the client connected to `pipe`.
pub(super) fn client_pid(pipe: &NamedPipeServer) -> Option<u32> {
    let mut pid = 0u32;
    // SAFETY: a connected pipe handle owned by `pipe`, and a valid out pointer.
    unsafe { GetNamedPipeClientProcessId(HANDLE(pipe.as_raw_handle()), &mut pid) }.ok()?;
    Some(pid)
}

/// Starts accepting connections on the pipe at `path` until `stop` fires.
pub(super) fn listen(server: Arc<Server>, path: &Path, stop: Arc<Notify>) -> Result<(), String> {
    let name = path.to_string_lossy().to_string();
    // Created here, so a name held by another program is reported at once.
    let mut next = instance(&name, true)?;
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::select! {
                connected = next.connect() => {
                    if let Err(e) = connected {
                        log::warn!("mcp: pipe connect failed: {e}");
                        tokio::time::sleep(Duration::from_millis(200)).await;
                        match instance(&name, false) {
                            Ok(fresh) => next = fresh,
                            Err(e) => { log::warn!("mcp: {e}"); break; }
                        }
                        continue;
                    }
                    // The next client needs a fresh instance before this one is handed off.
                    let fresh = match instance(&name, false) {
                        Ok(fresh) => fresh,
                        Err(e) => { log::warn!("mcp: {e}"); break; }
                    };
                    let pipe = std::mem::replace(&mut next, fresh);
                    let same_user = client_pid(&pipe).is_some_and(flowship_mcp::winpipe::same_user_process);
                    if !same_user {
                        log::warn!("mcp: refused a connection from another user");
                        continue;
                    }
                    let (read, write) = tokio::io::split(pipe);
                    tauri::async_runtime::spawn(server.clone().serve_halves(read, write));
                }
                () = stop.notified() => break,
            }
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_real_sid_becomes_a_dacl() {
        assert_eq!(sddl_for("S-1-5-21-1-2-3-1001").as_deref(), Some("D:P(A;;GA;;;S-1-5-21-1-2-3-1001)"));
        assert_eq!(sddl_for("S-1-5-21)(A;;GA;;;WD"), None);
        assert_eq!(sddl_for("WD"), None);
    }
}
