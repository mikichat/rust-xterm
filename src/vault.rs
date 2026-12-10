//! Saved SSH login passwords, encrypted with Windows DPAPI.
//!
//! DPAPI ties the encryption to the current Windows user account on this PC, so
//! only that user on this machine can decrypt an entry. A fixed entropy value is
//! mixed in so other programs' DPAPI calls cannot trivially decrypt it.
//!
//! Entries live in `%APPDATA%\ShellStation\passwords.json` as a JSON object that
//! maps `user@host:port` to the hex of the DPAPI blob. Writes go to a temporary
//! file that is then renamed over the real one. Plain-text passwords are never
//! written to disk and never logged.

use std::collections::BTreeMap;
use std::path::PathBuf;

/// Extra entropy mixed into every DPAPI call of this module.
const ENTROPY: &[u8] = b"ShellStation.vault.v1";

const ERR_ENCRYPT: &str = "비밀번호를 암호화할 수 없습니다";
const ERR_DECRYPT: &str = "비밀번호를 복호화할 수 없습니다";
const ERR_TOO_LARGE: &str = "비밀번호 데이터가 너무 큽니다";
const ERR_WRITE: &str = "비밀번호 저장 파일을 쓸 수 없습니다";

/// Key for one login: "user@host:port", host lower-cased, user and port as given.
pub fn key(user: &str, host: &str, port: u16) -> String {
    format!("{user}@{}:{port}", host.to_lowercase())
}

/// Encrypts `password` with DPAPI and writes it under `key` to passwords.json.
pub fn save(key: &str, password: &str) -> Result<(), String> {
    let blob = protect(password.as_bytes())?;
    let mut map = read_map();
    map.insert(key.to_string(), to_hex(&blob));
    write_map(&map)
}

/// The decrypted password for `key`, or None (missing entry, unreadable file,
/// or decryption failed).
pub fn load(key: &str) -> Option<String> {
    let blob = from_hex(read_map().get(key)?)?;
    let plain = unprotect(&blob).ok()?;
    String::from_utf8(plain).ok()
}

/// True when an entry exists for `key` (no decryption).
pub fn has(key: &str) -> bool {
    read_map().contains_key(key)
}

/// Every saved key ("user@host:port"), sorted. No decryption.
pub fn keys() -> Vec<String> {
    read_map().into_keys().collect()
}

/// Removes the entry for `key`. No error if it is missing.
pub fn remove(key: &str) {
    let mut map = read_map();
    if map.remove(key).is_some() {
        let _ = write_map(&map);
    }
}

fn path() -> PathBuf {
    crate::sessions::config_dir().join("passwords.json")
}

/// Reads the whole map. A missing or broken file reads as an empty map.
fn read_map() -> BTreeMap<String, String> {
    std::fs::read_to_string(path())
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

/// Writes the map to a temporary file, then renames it over passwords.json.
fn write_map(map: &BTreeMap<String, String>) -> Result<(), String> {
    let real = path();
    let tmp = real.with_file_name("passwords.json.tmp");
    let text = serde_json::to_string_pretty(map).map_err(|_| ERR_WRITE.to_string())?;
    std::fs::write(&tmp, text).map_err(|_| ERR_WRITE.to_string())?;
    std::fs::rename(&tmp, &real).map_err(|_| {
        let _ = std::fs::remove_file(&tmp);
        ERR_WRITE.to_string()
    })
}

/// Lower-case hex of `bytes`.
pub(crate) fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Parses hex (either case). None for odd length or any non-hex character.
pub(crate) fn from_hex(s: &str) -> Option<Vec<u8>> {
    let bytes = s.as_bytes();
    if bytes.len() % 2 != 0 {
        return None;
    }
    bytes
        .chunks_exact(2)
        .map(|pair| Some((nibble(pair[0])? << 4) | nibble(pair[1])?))
        .collect()
}

fn nibble(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        b'A'..=b'F' => Some(c - b'A' + 10),
        _ => None,
    }
}

#[cfg(windows)]
mod ffi {
    /// Win32 DATA_BLOB.
    #[repr(C)]
    pub(super) struct DataBlob {
        pub cb_data: u32,
        pub pb_data: *mut u8,
    }

    /// CRYPTPROTECT_UI_FORBIDDEN: never show a prompt.
    pub(super) const CRYPTPROTECT_UI_FORBIDDEN: u32 = 0x1;

    #[link(name = "crypt32")]
    extern "system" {
        pub fn CryptProtectData(
            p_data_in: *const DataBlob,
            sz_data_descr: *const u16,
            p_optional_entropy: *const DataBlob,
            pv_reserved: *mut core::ffi::c_void,
            p_prompt_struct: *mut core::ffi::c_void,
            dw_flags: u32,
            p_data_out: *mut DataBlob,
        ) -> i32;
        pub fn CryptUnprotectData(
            p_data_in: *const DataBlob,
            ppsz_data_descr: *mut *mut u16,
            p_optional_entropy: *const DataBlob,
            pv_reserved: *mut core::ffi::c_void,
            p_prompt_struct: *mut core::ffi::c_void,
            dw_flags: u32,
            p_data_out: *mut DataBlob,
        ) -> i32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        pub fn LocalFree(h_mem: *mut core::ffi::c_void) -> *mut core::ffi::c_void;
    }
}

#[cfg(windows)]
fn blob_of(bytes: &[u8]) -> Result<ffi::DataBlob, String> {
    let cb_data = u32::try_from(bytes.len()).map_err(|_| ERR_TOO_LARGE.to_string())?;
    // The DPAPI input is only read, never written, so the const-to-mut cast is safe.
    Ok(ffi::DataBlob {
        cb_data,
        pb_data: bytes.as_ptr() as *mut u8,
    })
}

#[cfg(windows)]
fn entropy_blob() -> ffi::DataBlob {
    ffi::DataBlob {
        cb_data: ENTROPY.len() as u32,
        pb_data: ENTROPY.as_ptr() as *mut u8,
    }
}

/// Copies the DPAPI output into a Vec and frees the DPAPI-allocated buffer.
#[cfg(windows)]
fn take_output(out: ffi::DataBlob) -> Vec<u8> {
    let bytes = if out.pb_data.is_null() {
        Vec::new()
    } else {
        // SAFETY: on success DPAPI sets pb_data to a buffer of cb_data valid bytes
        // that stays allocated until we pass it to LocalFree below.
        unsafe { std::slice::from_raw_parts(out.pb_data, out.cb_data as usize).to_vec() }
    };
    if !out.pb_data.is_null() {
        // SAFETY: pb_data was allocated by DPAPI with LocalAlloc and is freed exactly once here.
        unsafe {
            ffi::LocalFree(out.pb_data as *mut core::ffi::c_void);
        }
    }
    bytes
}

/// Encrypts `plain` with DPAPI for the current Windows user.
#[cfg(windows)]
pub(crate) fn protect(plain: &[u8]) -> Result<Vec<u8>, String> {
    let input = blob_of(plain)?;
    let entropy = entropy_blob();
    let mut out = ffi::DataBlob {
        cb_data: 0,
        pb_data: std::ptr::null_mut(),
    };
    // SAFETY: `input` and `entropy` are live for the whole call and only read by DPAPI.
    // The description, reserved, prompt and descr-out pointers are optional and passed
    // as null. `out` is a valid, writable struct that DPAPI fills on success.
    let ok = unsafe {
        ffi::CryptProtectData(
            &input,
            std::ptr::null(),
            &entropy,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            ffi::CRYPTPROTECT_UI_FORBIDDEN,
            &mut out,
        )
    };
    if ok == 0 {
        return Err(ERR_ENCRYPT.to_string());
    }
    Ok(take_output(out))
}

/// Decrypts a DPAPI blob made by `protect` for the current Windows user.
#[cfg(windows)]
pub(crate) fn unprotect(blob: &[u8]) -> Result<Vec<u8>, String> {
    let input = blob_of(blob)?;
    let entropy = entropy_blob();
    let mut out = ffi::DataBlob {
        cb_data: 0,
        pb_data: std::ptr::null_mut(),
    };
    // SAFETY: `input` and `entropy` are live for the whole call and only read by DPAPI.
    // The description-out pointer is optional and passed as null. `out` is a valid,
    // writable struct that DPAPI fills on success.
    let ok = unsafe {
        ffi::CryptUnprotectData(
            &input,
            std::ptr::null_mut(),
            &entropy,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            ffi::CRYPTPROTECT_UI_FORBIDDEN,
            &mut out,
        )
    };
    if ok == 0 {
        return Err(ERR_DECRYPT.to_string());
    }
    Ok(take_output(out))
}

#[cfg(not(windows))]
pub(crate) fn protect(_plain: &[u8]) -> Result<Vec<u8>, String> {
    Err("이 기능은 Windows에서만 지원됩니다".into())
}

#[cfg(not(windows))]
pub(crate) fn unprotect(_blob: &[u8]) -> Result<Vec<u8>, String> {
    Err("이 기능은 Windows에서만 지원됩니다".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vault_hex_round_trip() {
        let bytes = [0u8, 1, 0x7f, 0x80, 0xff];
        let hex = to_hex(&bytes);
        assert_eq!(hex, "00017f80ff");
        assert_eq!(from_hex(&hex), Some(bytes.to_vec()));
        assert_eq!(from_hex("ABCDEF"), Some(vec![0xab, 0xcd, 0xef]));
        assert_eq!(from_hex(""), Some(Vec::new()));
    }

    #[test]
    fn vault_hex_rejects_bad_input() {
        assert_eq!(from_hex("abc"), None);
        assert_eq!(from_hex("zz"), None);
        assert_eq!(from_hex("+f"), None);
        assert_eq!(from_hex("가나"), None);
    }

    #[test]
    fn vault_key_lowercases_host() {
        assert_eq!(key("root", "Example.COM", 22), "root@example.com:22");
    }

    #[cfg(windows)]
    #[test]
    fn vault_dpapi_round_trip_hides_plaintext() {
        let plain = "비밀번호 pass123!".as_bytes();
        let blob = protect(plain).expect("encrypt");
        assert!(!blob.windows(plain.len()).any(|w| w == plain));
        assert_eq!(unprotect(&blob).expect("decrypt"), plain);
    }

    #[cfg(windows)]
    #[test]
    fn vault_dpapi_rejects_corrupt_blob() {
        let mut blob = protect("secret".as_bytes()).expect("encrypt");
        let mid = blob.len() / 2;
        blob[mid] ^= 0xff;
        assert!(unprotect(&blob).is_err());
    }
}
