use super::engine::KEY_BYTES;
use std::ffi::c_void;
use std::io::Read;
use std::ptr::{null, null_mut};
use zeroize::{Zeroize, Zeroizing};

const ENVELOPE_VERSION: &[u8] = b"AtlasKey\x01";
pub(super) const MAX_ENVELOPE_BYTES: usize = 16 * 1024;
const UI_FORBIDDEN: u32 = 1;

pub(super) struct DatabaseKey(Zeroizing<[u8; KEY_BYTES]>);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum KeyIssue {
    Random,
    Protect,
    Read,
    Format,
    Unsupported,
    Unprotect,
}

impl DatabaseKey {
    pub(super) fn generate() -> Result<Self, KeyIssue> {
        let mut key = Zeroizing::new([0; KEY_BYTES]);
        // SAFETY: system provider, with exactly the writable output size.
        let status = unsafe { BCryptGenRandom(null_mut(), key.as_mut_ptr(), KEY_BYTES as u32, 2) };
        if status != 0 {
            return Err(KeyIssue::Random);
        }
        Ok(Self(key))
    }

    pub(super) fn bytes(&self) -> &[u8; KEY_BYTES] {
        &self.0
    }

    pub(super) fn protect(&self) -> Result<Vec<u8>, KeyIssue> {
        let input = Blob::input(self.bytes());
        let mut output = DpapiOutput::new();
        // SAFETY: DPAPI borrows the input and allocates output with LocalAlloc.
        // No description, optional entropy, prompt, or machine-wide flag is supplied.
        let ok = unsafe {
            CryptProtectData(
                &input,
                null(),
                null(),
                null_mut(),
                null_mut(),
                UI_FORBIDDEN,
                &mut output.0,
            )
        };
        let limit = MAX_ENVELOPE_BYTES - ENVELOPE_VERSION.len();
        let protected = output.bytes(ok, limit).ok_or(KeyIssue::Protect)?;
        let mut envelope = Vec::with_capacity(ENVELOPE_VERSION.len() + protected.len());
        envelope.extend_from_slice(ENVELOPE_VERSION);
        envelope.extend_from_slice(protected);
        Ok(envelope)
    }

    pub(super) fn read(file: impl Read) -> Result<Self, KeyIssue> {
        let mut envelope = Vec::new();
        file.take((MAX_ENVELOPE_BYTES + 1) as u64)
            .read_to_end(&mut envelope)
            .map_err(|_| KeyIssue::Read)?;
        Self::unprotect(&envelope)
    }

    pub(super) fn unprotect(envelope: &[u8]) -> Result<Self, KeyIssue> {
        if envelope.len() > MAX_ENVELOPE_BYTES {
            return Err(KeyIssue::Format);
        }
        let protected = envelope.strip_prefix(ENVELOPE_VERSION).ok_or_else(|| {
            if envelope.starts_with(b"AtlasKey") && envelope.len() >= ENVELOPE_VERSION.len() {
                KeyIssue::Unsupported
            } else {
                KeyIssue::Format
            }
        })?;
        if protected.is_empty() {
            return Err(KeyIssue::Format);
        }
        let input = Blob::input(protected);
        let mut output = DpapiOutput::new();
        // SAFETY: DPAPI uses the bounded input during the call. It allocates the
        // returned bytes with LocalAlloc and never receives a description output.
        let ok = unsafe {
            CryptUnprotectData(
                &input,
                null_mut(),
                null(),
                null_mut(),
                null_mut(),
                UI_FORBIDDEN,
                &mut output.0,
            )
        };
        let bytes = output
            .bytes(ok, KEY_BYTES)
            .filter(|bytes| bytes.len() == KEY_BYTES)
            .ok_or(KeyIssue::Unprotect)?;
        let mut key = Zeroizing::new([0; KEY_BYTES]);
        key.copy_from_slice(bytes);
        Ok(Self(key))
    }
}

#[repr(C)]
struct Blob {
    len: u32,
    data: *mut u8,
}

impl Blob {
    fn input(bytes: &[u8]) -> Self {
        Self {
            len: bytes.len() as u32,
            data: bytes.as_ptr().cast_mut(),
        }
    }
}

struct DpapiOutput(Blob);

impl DpapiOutput {
    fn new() -> Self {
        Self(Blob {
            len: 0,
            data: null_mut(),
        })
    }

    fn bytes(&self, ok: i32, max: usize) -> Option<&[u8]> {
        let len = self.0.len as usize;
        if ok == 0 || self.0.data.is_null() || len == 0 || len > max {
            return None;
        }
        // SAFETY: successful DPAPI output owns this readable allocation.
        Some(unsafe { std::slice::from_raw_parts(self.0.data, len) })
    }
}

impl Drop for DpapiOutput {
    fn drop(&mut self) {
        if !self.0.data.is_null() {
            // SAFETY: DPAPI owns the output size contract. Clear the native
            // allocation before releasing it even when its size was unexpected.
            unsafe {
                std::slice::from_raw_parts_mut(self.0.data, self.0.len as usize).zeroize();
                LocalFree(self.0.data.cast());
            }
        }
    }
}

#[link(name = "bcrypt")]
unsafe extern "system" {
    fn BCryptGenRandom(algorithm: *mut c_void, buffer: *mut u8, bytes: u32, flags: u32) -> i32;
}

#[link(name = "crypt32")]
unsafe extern "system" {
    fn CryptProtectData(
        input: *const Blob,
        description: *const u16,
        entropy: *const Blob,
        reserved: *mut c_void,
        prompt: *mut c_void,
        flags: u32,
        output: *mut Blob,
    ) -> i32;
    fn CryptUnprotectData(
        input: *const Blob,
        description: *mut *mut u16,
        entropy: *const Blob,
        reserved: *mut c_void,
        prompt: *mut c_void,
        flags: u32,
        output: *mut Blob,
    ) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LocalFree(memory: *mut c_void) -> *mut c_void;
}
