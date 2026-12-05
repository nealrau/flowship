//! The Windows data protection API for the vault's one file (idea 2, W24; not
//! verified on hardware). `CryptProtectData` protects the vault's bytes for
//! the current Windows user only: no `CRYPTPROTECT_LOCAL_MACHINE` (any user of
//! the PC could open those), and `CRYPTPROTECT_UI_FORBIDDEN`, so Windows never
//! shows a prompt. Another user, or the same file copied to another PC,
//! cannot open it. A fixed extra secret (the entropy) keeps another program
//! that unprotects every blob of this user from reading the vault without
//! FlowShip's own code.
//!
//! crypt32 is declared here: the `windows` crate features enabled for the app
//! do not include it, and no feature or crate was added for it.

#![allow(clippy::upper_case_acronyms)]

use std::ffi::c_void;

use crate::vault::sealed::Protect;

/// `DATA_BLOB`.
#[repr(C)]
struct DATA_BLOB {
    cb_data: u32,
    pb_data: *mut u8,
}

/// `CRYPTPROTECT_UI_FORBIDDEN`: fail rather than show anything.
const CRYPTPROTECT_UI_FORBIDDEN: u32 = 0x1;

/// FlowShip's entropy for the vault (not a secret from anyone who reads this code; it only binds the blob to
/// FlowShip's own reader).
const ENTROPY: &[u8] = b"FlowShip vault 1";

#[link(name = "crypt32")]
unsafe extern "system" {
    fn CryptProtectData(data_in: *const DATA_BLOB, description: *const u16, entropy: *const DATA_BLOB, reserved: *mut c_void, prompt: *const c_void, flags: u32, data_out: *mut DATA_BLOB) -> i32;
    fn CryptUnprotectData(data_in: *const DATA_BLOB, description: *mut *mut u16, entropy: *const DATA_BLOB, reserved: *mut c_void, prompt: *const c_void, flags: u32, data_out: *mut DATA_BLOB) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LocalFree(memory: *mut c_void) -> *mut c_void;
}

/// DPAPI for the current user.
pub(crate) struct Dpapi;

fn blob(bytes: &[u8]) -> Result<DATA_BLOB, String> {
    let len = u32::try_from(bytes.len()).map_err(|_| "too large".to_string())?;
    // The API only reads an input blob.
    Ok(DATA_BLOB { cb_data: len, pb_data: bytes.as_ptr().cast_mut() })
}

/// Copies an output blob, wipes it, and gives it back to Windows.
fn take(out: DATA_BLOB) -> Vec<u8> {
    if out.pb_data.is_null() {
        return Vec::new();
    }
    // SAFETY: Windows allocated `cb_data` bytes at `pb_data` with LocalAlloc; they are copied, zeroed, and freed once.
    unsafe {
        let copy = std::slice::from_raw_parts(out.pb_data, out.cb_data as usize).to_vec();
        std::ptr::write_bytes(out.pb_data, 0, out.cb_data as usize);
        LocalFree(out.pb_data.cast());
        copy
    }
}

impl Protect for Dpapi {
    fn protect(&self, plain: &[u8]) -> Result<Vec<u8>, String> {
        let (input, entropy) = (blob(plain)?, blob(ENTROPY)?);
        let mut out = DATA_BLOB { cb_data: 0, pb_data: std::ptr::null_mut() };
        // SAFETY: the input and entropy blobs point into live slices; no description, prompt or reserved data;
        // `out` receives a LocalAlloc buffer that `take` frees.
        let ok = unsafe { CryptProtectData(&input, std::ptr::null(), &entropy, std::ptr::null_mut(), std::ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out) } != 0;
        if !ok {
            return Err(format!("CryptProtectData failed: {}", std::io::Error::last_os_error()));
        }
        Ok(take(out))
    }

    fn unprotect(&self, sealed: &[u8]) -> Result<Vec<u8>, String> {
        let (input, entropy) = (blob(sealed)?, blob(ENTROPY)?);
        let mut out = DATA_BLOB { cb_data: 0, pb_data: std::ptr::null_mut() };
        // SAFETY: as in `protect`; no description is asked for.
        let ok = unsafe { CryptUnprotectData(&input, std::ptr::null_mut(), &entropy, std::ptr::null_mut(), std::ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out) } != 0;
        if !ok {
            return Err(format!("CryptUnprotectData failed: {}", std::io::Error::last_os_error()));
        }
        Ok(take(out))
    }
}
