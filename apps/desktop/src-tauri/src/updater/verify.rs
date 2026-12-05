//! Checks a downloaded update against its signature with one of the update keys
//! built into the app (which one is decided by `flowship_core::update`: a release
//! is signed by the Stable key, a dev build by the Dev key).
//!
//! The signature must also be bound to the announced version: its trusted comment
//! (covered by minisign's global signature) names the version it was made for, and
//! that must equal the announced one in full, prerelease part included. The
//! manifest itself is not signed, so without this an old, validly signed package
//! could be announced under a newer number. Tauri's build writes the version into
//! the trusted comment; the release workflows check that it did.

use flowship_core::update::{base64_decode, check_signed_version};
use minisign_verify::{PublicKey, Signature};
use std::path::Path;

#[derive(Debug, PartialEq, Eq)]
pub enum VerifyError {
    /// The key or the signature could not be read.
    Unreadable(String),
    /// The bytes do not match the signature.
    Mismatch,
    /// The signature is not bound to the announced version (missing, or another one).
    Unbound(&'static str),
    /// The file could not be read.
    Io(String),
}

impl std::fmt::Display for VerifyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            VerifyError::Unreadable(why) => write!(f, "the key or signature is not readable ({why})"),
            VerifyError::Mismatch => write!(f, "the file does not match its signature"),
            VerifyError::Unbound(why) => write!(f, "{why}"),
            VerifyError::Io(why) => write!(f, "{why}"),
        }
    }
}

/// Whether the signature must name the announced version. Always `Required` in the app; the tests that use
/// minisign's published test vector (which predates versioned signatures) skip only this step, never the cryptography.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Binding {
    Required,
    #[cfg(test)]
    Skip,
}

fn text(base64: &str) -> Result<String, VerifyError> {
    let bytes = base64_decode(base64).ok_or_else(|| VerifyError::Unreadable("not base64".into()))?;
    String::from_utf8(bytes).map_err(|_| VerifyError::Unreadable("not text".into()))
}

/// Verifies `bytes`. `pubkey` and `signature` are the base64 forms the config and the manifest hold.
pub fn verify_bytes(bytes: &[u8], signature: &str, pubkey: &str, announced_version: &str, binding: Binding) -> Result<(), VerifyError> {
    let key = PublicKey::decode(&text(pubkey)?).map_err(|e| VerifyError::Unreadable(e.to_string()))?;
    let sig = Signature::decode(&text(signature)?).map_err(|e| VerifyError::Unreadable(e.to_string()))?;
    key.verify(bytes, &sig, true).map_err(|_| VerifyError::Mismatch)?;
    // Only after the signature held is the trusted comment worth reading.
    match binding {
        Binding::Required => check_signed_version(sig.trusted_comment(), announced_version).map_err(VerifyError::Unbound)?,
        #[cfg(test)]
        Binding::Skip => {}
    }
    Ok(())
}

pub fn verify_file(path: &Path, signature: &str, pubkey: &str, announced_version: &str, binding: Binding) -> Result<(), VerifyError> {
    let bytes = std::fs::read(path).map_err(|e| VerifyError::Io(e.to_string()))?;
    verify_bytes(&bytes, signature, pubkey, announced_version, binding)
}

/// minisign's own test vector (the project's public test data): the key, a signature of the four bytes `test`.
#[cfg(test)]
pub mod vector {
    pub const PUBKEY_TEXT: &str = "untrusted comment: minisign public key E7620F1842B4E81F\nRWQf6LRCGA9i53mlYecO4IzT51TGPpvWucNSCh1CBM0QTaLn73Y7GFO3";
    pub const SIGNATURE_TEXT: &str = "untrusted comment: signature from minisign secret key\nRUQf6LRCGA9i559r3g7V1qNyJDApGip8MfqcadIgT9CuhV3EMhHoN1mGTkUidF/z7SrlQgXdy8ofjb7bNJJylDOocrCo8KLzZwo=\ntrusted comment: timestamp:1556193335\tfile:test\ny/rUw2y8/hOUYjZU71eHp/Wo1KZ40fGy2VJEDl34XMJM+TX48Ss/17u3IvIfbVR1FkZZSNCisQbuQY+bHwhEBg==";
    pub const PAYLOAD: &[u8] = b"test";

    const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

    pub fn b64(data: &[u8]) -> String {
        let mut out = String::new();
        for chunk in data.chunks(3) {
            let n = chunk.iter().enumerate().fold(0u32, |a, (i, b)| a | (*b as u32) << (16 - 8 * i));
            for i in 0..=chunk.len() {
                out.push(B64[((n >> (18 - 6 * i)) & 63) as usize] as char);
            }
            for _ in chunk.len()..3 {
                out.push('=');
            }
        }
        out
    }

    /// The key as `tauri.conf.json` holds it.
    pub fn pubkey() -> String {
        b64(PUBKEY_TEXT.as_bytes())
    }

    /// The signature as `latest.json` holds it.
    pub fn signature() -> String {
        b64(SIGNATURE_TEXT.as_bytes())
    }

    /// A well-formed minisign key with key id `id` (no matching private key exists).
    pub fn fake_pubkey(id: [u8; 8]) -> String {
        let mut body = b"Ed".to_vec();
        body.extend(id);
        body.extend([7u8; 32]);
        b64(format!("untrusted comment: minisign public key\n{}\n", b64(&body)).as_bytes())
    }

    /// A signature that has the right shape, names `key_of`'s key and binds `version`, but has no valid cryptography.
    /// Good for the rules that only read a signature's shape; the bytes are never verified against it.
    pub fn shaped_signature(version: &str, key_of: &str) -> String {
        let id = flowship_core::update::public_key_id(key_of).expect("a readable key");
        let mut body = b"ED".to_vec();
        body.extend(id);
        body.extend([9u8; 64]);
        b64(format!("untrusted comment: signature\n{}\ntrusted comment: timestamp:1\tfile:app.tar.gz\tversion:{version}\n{}\n", b64(&body), b64(&[3u8; 64])).as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::vector::*;
    use super::*;

    #[test]
    fn updater_verifies_the_signed_bytes_and_refuses_changed_ones() {
        assert_eq!(verify_bytes(PAYLOAD, &signature(), &pubkey(), "0.1.3", Binding::Skip), Ok(()));
        assert_eq!(verify_bytes(b"Test", &signature(), &pubkey(), "0.1.3", Binding::Skip), Err(VerifyError::Mismatch));
        assert_eq!(verify_bytes(b"", &signature(), &pubkey(), "0.1.3", Binding::Skip), Err(VerifyError::Mismatch));
    }

    #[test]
    fn updater_a_signature_that_names_no_version_is_refused_even_when_the_bytes_match() {
        // The vector's trusted comment is a timestamp and a file name, as an unversioned signer writes it.
        let result = verify_bytes(PAYLOAD, &signature(), &pubkey(), "0.1.3", Binding::Required);
        assert!(matches!(result, Err(VerifyError::Unbound(why)) if why.contains("which version")), "{result:?}");
    }

    #[test]
    fn updater_refuses_a_key_or_signature_it_cannot_read() {
        assert!(matches!(verify_bytes(PAYLOAD, "!!", &pubkey(), "0.1.3", Binding::Skip), Err(VerifyError::Unreadable(_))));
        assert!(matches!(verify_bytes(PAYLOAD, &signature(), "", "0.1.3", Binding::Skip), Err(VerifyError::Unreadable(_))));
        assert!(matches!(verify_bytes(PAYLOAD, &b64(b"untrusted comment: x\nshort\n"), &pubkey(), "0.1.3", Binding::Skip), Err(VerifyError::Unreadable(_))));
    }

    #[test]
    fn updater_the_core_shape_check_agrees_with_the_real_key() {
        // The rules in flowship-core look at the same bytes the signature library does.
        assert_eq!(flowship_core::update::signature_matches_key(&signature(), &pubkey()), Ok(()));
        let shaped = shaped_signature("0.1.3", &pubkey());
        assert_eq!(flowship_core::update::signature_matches_key(&shaped, &pubkey()), Ok(()));
        assert_eq!(flowship_core::update::check_signed_version(&flowship_core::update::trusted_comment_of(&shaped).unwrap(), "0.1.3"), Ok(()));
    }
}
