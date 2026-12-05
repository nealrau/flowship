//! A Unix socket that nobody else can reach, from its first moment.
//!
//! `bind` creates the socket file with the process's umask (usually readable by others), and only a
//! `chmod` afterwards makes it private, so another process of this Mac could connect in between.
//! `bind_private` binds inside a folder only this user can enter and moves the finished, protected socket
//! into place, so no other user can ever connect to it half-ready.

use std::io;
use std::path::Path;
use tokio::net::UnixListener;

/// Binds `path` (replacing a file a crash left behind), with mode 0600, never reachable before that.
/// Must run inside the tokio runtime.
pub fn bind_private(path: &Path) -> io::Result<UnixListener> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    let dir = path.parent().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "the socket has no folder"))?;
    std::fs::create_dir_all(dir)?;
    path.file_name().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "the socket has no name"))?;
    // A short name: a socket's whole path must stay under about 100 characters, and the staging folder's is longer than the socket's.
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let staging = dir.join(format!(".s{}-{}", std::process::id(), NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::DirBuilder::new().mode(0o700).create(&staging)?;
    let inner = staging.join("s");
    let result = (|| {
        let listener = UnixListener::bind(&inner)?;
        std::fs::set_permissions(&inner, std::fs::Permissions::from_mode(0o600))?;
        if path.exists() {
            std::fs::remove_file(path)?;
        }
        std::fs::rename(&inner, path)?;
        Ok(listener)
    })();
    let _ = std::fs::remove_dir_all(&staging);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{MetadataExt, PermissionsExt};

    #[test]
    fn a_private_socket_is_mode_0600_in_place_and_connectable() {
        let dir = std::env::temp_dir().join(format!("fs-sock-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("x.sock");
        let _runtime = tauri::async_runtime::handle().inner().enter();
        let listener = bind_private(&path).unwrap();
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        assert!(std::os::unix::net::UnixStream::connect(&path).is_ok(), "the moved socket still accepts");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "the staging folder is gone");
        // A leftover file from a crash is replaced.
        drop(listener);
        let again = bind_private(&path).unwrap();
        assert!(std::os::unix::net::UnixStream::connect(&path).is_ok());
        assert_eq!(std::fs::metadata(&path).unwrap().uid(), std::fs::metadata(&dir).unwrap().uid());
        drop(again);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
