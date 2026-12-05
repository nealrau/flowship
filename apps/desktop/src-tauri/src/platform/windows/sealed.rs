//! The vault's one file on Windows (idea 2, W24; not verified on hardware).
//! Standard library only: check 9.1 runs these tests on the Mac, and so does
//! the app's own test build, through `vault.rs`, which includes this file.
//!
//! - One file, `%LOCALAPPDATA%\FlowShip\secrets.vault`, read from the
//!   environment's `LOCALAPPDATA` and nothing else: never the roaming
//!   `%APPDATA%` (roaming profiles copy that folder to the domain's servers),
//!   and never the data folder of a launch that could not leave the roaming
//!   folder (`paths::move_roaming_data`).
//! - Its bytes: `FSVAULT` and a format byte, the protected blob's length (four
//!   bytes, little-endian), then the blob. The blob is the vault's JSON (the
//!   same shape as the Mac's keychain item, `vault::Content`) protected for
//!   the current Windows user only (`Protect`, DPAPI in the app). A file that
//!   does not start that way, or whose length does not match, is unreadable,
//!   never an empty vault, so a save can never replace keys it did not read.
//! - No size limit of its own: a Credential Manager entry holds at most 2,560
//!   bytes, which one session token and a few keys can pass.
//! - A write goes to `secrets.vault.new` beside it, is flushed to the disk, and
//!   then replaces the file, so a crash leaves the old vault or the new one,
//!   never half of one.

use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

/// The vault file's name in FlowShip's local folder.
pub const FILE_NAME: &str = "secrets.vault";
/// What a vault file starts with: a name and the format (1).
pub const MAGIC: [u8; 8] = *b"FSVAULT\x01";

/// Protects bytes so that only the current Windows user can read them again (DPAPI in the app, a stand-in in
/// tests).
pub trait Protect {
    fn protect(&self, plain: &[u8]) -> Result<Vec<u8>, String>;
    fn unprotect(&self, sealed: &[u8]) -> Result<Vec<u8>, String>;
}

const UNREADABLE: &str = "FlowShip's saved keys on this PC could not be read. Nothing was changed.";

/// The folder of the vault: `<LOCALAPPDATA>\<app>`. Without `LOCALAPPDATA` there is no vault, rather than one in
/// a place that might roam or be shared.
pub fn vault_dir(local_app_data: Option<PathBuf>, app: &str) -> Result<PathBuf, String> {
    match local_app_data {
        Some(base) if !base.as_os_str().is_empty() => Ok(base.join(app)),
        _ => Err("FlowShip cannot find this PC's local app data folder (LOCALAPPDATA), so it keeps no keys.".into()),
    }
}

/// The file's bytes for a protected blob.
pub fn seal(blob: &[u8]) -> Result<Vec<u8>, String> {
    let len = u32::try_from(blob.len()).map_err(|_| "FlowShip's saved keys are too large to keep.".to_string())?;
    let mut out = Vec::with_capacity(MAGIC.len() + 4 + blob.len());
    out.extend_from_slice(&MAGIC);
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(blob);
    Ok(out)
}

/// The protected blob inside a vault file's bytes. Anything else is unreadable.
pub fn unseal(bytes: &[u8]) -> Result<&[u8], String> {
    let rest = bytes.strip_prefix(&MAGIC[..]).ok_or(UNREADABLE)?;
    let (len, blob) = rest.split_at_checked(4).ok_or(UNREADABLE)?;
    let len = u32::from_le_bytes([len[0], len[1], len[2], len[3]]) as usize;
    if blob.len() != len || len == 0 {
        return Err(UNREADABLE.into());
    }
    Ok(blob)
}

/// The vault file in `dir`, protected with `protect`.
pub struct SealedFile<P: Protect> {
    path: PathBuf,
    protect: P,
}

impl<P: Protect> SealedFile<P> {
    pub fn new(dir: &Path, protect: P) -> SealedFile<P> {
        SealedFile { path: dir.join(FILE_NAME), protect }
    }

    #[cfg(test)]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The vault's plain bytes, or None when there is no file yet. A file that is there but cannot be read
    /// or opened is an error.
    pub fn read(&self) -> Result<Option<Vec<u8>>, String> {
        let bytes = match fs::read(&self.path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err(UNREADABLE.into()),
        };
        let plain = self.protect.unprotect(unseal(&bytes)?).map_err(|_| UNREADABLE.to_string())?;
        Ok(Some(plain))
    }

    /// Protects `plain` and replaces the file with it, in one step.
    pub fn write(&self, plain: &[u8]) -> Result<(), String> {
        let failed = |_: io::Error| "FlowShip could not save the key on this PC.".to_string();
        let blob = self.protect.protect(plain).map_err(|_| "Windows did not protect the key, so it was not saved.".to_string())?;
        let bytes = seal(&blob)?;
        let dir = self.path.parent().ok_or("The vault has no folder.")?;
        fs::create_dir_all(dir).map_err(failed)?;
        let temp = self.path.with_file_name(format!("{FILE_NAME}.new"));
        let written = fs::File::create(&temp).and_then(|mut file| file.write_all(&bytes).and_then(|()| file.sync_all()));
        if let Err(e) = written {
            let _ = fs::remove_file(&temp);
            return Err(failed(e));
        }
        // On Windows a rename replaces the file it lands on (MoveFileEx with MOVEFILE_REPLACE_EXISTING).
        fs::rename(&temp, &self.path).map_err(|e| {
            let _ = fs::remove_file(&temp);
            failed(e)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stand-in for DPAPI: reversible, and never the plain bytes.
    struct Flip;

    impl Protect for Flip {
        fn protect(&self, plain: &[u8]) -> Result<Vec<u8>, String> {
            Ok(plain.iter().rev().map(|b| b ^ 0xA5).collect())
        }
        fn unprotect(&self, sealed: &[u8]) -> Result<Vec<u8>, String> {
            Ok(sealed.iter().rev().map(|b| b ^ 0xA5).collect())
        }
    }

    /// DPAPI refusing: another user's file, or a damaged blob.
    struct Refuse;

    impl Protect for Refuse {
        fn protect(&self, _plain: &[u8]) -> Result<Vec<u8>, String> {
            Err("no".into())
        }
        fn unprotect(&self, _sealed: &[u8]) -> Result<Vec<u8>, String> {
            Err("no".into())
        }
    }

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("fs-sealed-{}-{tag}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn sealed_container_round_trips_and_refuses_anything_else() {
        let bytes = seal(b"blob").unwrap();
        assert_eq!(&bytes[..8], b"FSVAULT\x01");
        assert_eq!(&bytes[8..12], &4u32.to_le_bytes());
        assert_eq!(unseal(&bytes).unwrap(), b"blob");
        // Cut short, padded, another format, another file, empty.
        assert!(unseal(&bytes[..bytes.len() - 1]).is_err());
        assert!(unseal(&[bytes.clone(), vec![0]].concat()).is_err());
        let mut other = bytes.clone();
        other[7] = 2;
        assert!(unseal(&other).is_err(), "a newer format is not read");
        assert!(unseal(br#"{"version":1,"secrets":{}}"#).is_err(), "plain JSON is not a vault file");
        assert!(unseal(b"").is_err());
        assert!(unseal(&seal(b"").unwrap()).is_err(), "an empty blob is no vault");
    }

    #[test]
    fn sealed_folder_is_local_app_data_never_roaming() {
        let dir = vault_dir(Some(PathBuf::from(r"C:\Users\Zoë Ångström\AppData\Local")), "FlowShip").unwrap();
        assert!(dir.ends_with("FlowShip"));
        assert!(dir.to_string_lossy().contains(r"AppData\Local"));
        assert!(!dir.to_string_lossy().contains("Roaming"));
        assert!(vault_dir(None, "FlowShip").is_err(), "no LOCALAPPDATA, no vault");
        assert!(vault_dir(Some(PathBuf::new()), "FlowShip").is_err());
    }

    #[test]
    fn sealed_file_writes_protected_bytes_and_reads_them_back() {
        let dir = scratch("round");
        let file = SealedFile::new(&dir, Flip);
        assert_eq!(file.read().unwrap(), None, "no file yet");
        // Larger than a Credential Manager entry can hold.
        let big = format!(r#"{{"version":1,"secrets":{{"account:session":"{}"}},"pending":[],"held":[]}}"#, "t".repeat(6000));
        file.write(big.as_bytes()).unwrap();
        let on_disk = fs::read(file.path()).unwrap();
        assert!(on_disk.starts_with(b"FSVAULT\x01"));
        assert!(!String::from_utf8_lossy(&on_disk).contains("account:session"), "nothing readable on disk");
        assert_eq!(file.read().unwrap().as_deref(), Some(big.as_bytes()));
        assert!(!dir.join("secrets.vault.new").exists(), "the temporary file is gone");
        // A second write replaces the first.
        file.write(b"{}").unwrap();
        assert_eq!(file.read().unwrap().as_deref(), Some(&b"{}"[..]));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn sealed_file_that_cannot_be_opened_is_an_error_and_stays() {
        let dir = scratch("refused");
        SealedFile::new(&dir, Flip).write(b"keys").unwrap();
        let before = fs::read(dir.join(FILE_NAME)).unwrap();
        let other_user = SealedFile::new(&dir, Refuse);
        assert!(other_user.read().is_err(), "unprotect refused: an error, never an empty vault");
        assert!(other_user.write(b"new").is_err());
        assert_eq!(fs::read(dir.join(FILE_NAME)).unwrap(), before, "nothing was changed");
        fs::write(dir.join(FILE_NAME), b"not a vault").unwrap();
        assert_eq!(SealedFile::new(&dir, Flip).read().unwrap_err(), UNREADABLE, "one plain sentence, nothing from the file");
        let _ = fs::remove_dir_all(&dir);
    }
}
