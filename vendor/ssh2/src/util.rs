use std::borrow::Cow;
use std::path::{Path, PathBuf};

use {raw, Error, ErrorCode};

/// ShellStation patch, Windows only (see PATCHED.md). A remote name that is not
/// UTF-8 cannot be a Rust string, so every byte from 0x80 up is carried as the
/// character U+F700 + byte. The range U+F780..=U+F7FF is used for nothing else
/// here, so the mapping back to bytes is exact.
#[cfg(windows)]
const RAW_BYTE_BASE: u32 = 0xF700;

#[cfg(windows)]
fn escape_byte(b: u8) -> char {
    char::from_u32(RAW_BYTE_BASE + u32::from(b)).unwrap_or(char::REPLACEMENT_CHARACTER)
}

#[cfg(windows)]
fn unescape_char(c: char) -> Option<u8> {
    let code = c as u32;
    if (RAW_BYTE_BASE + 0x80..=RAW_BYTE_BASE + 0xFF).contains(&code) {
        Some((code - RAW_BYTE_BASE) as u8)
    } else {
        None
    }
}

#[cfg(unix)]
pub fn path2bytes(p: &Path) -> Result<Cow<'_, [u8]>, Error> {
    use std::ffi::OsStr;
    use std::os::unix::prelude::*;
    let s: &OsStr = p.as_ref();
    check(Cow::Borrowed(s.as_bytes()))
}
#[cfg(windows)]
pub fn path2bytes(p: &Path) -> Result<Cow<'_, [u8]>, Error> {
    let s = p.to_str().ok_or_else(|| {
        Error::new(
            ErrorCode::Session(raw::LIBSSH2_ERROR_INVAL),
            "only unicode paths on windows may be used",
        )
    })?;
    let mut bytes = Vec::with_capacity(s.len());
    for c in s.chars() {
        match unescape_char(c) {
            Some(b) => bytes.push(b),
            None => {
                let mut utf8 = [0u8; 4];
                bytes.extend_from_slice(c.encode_utf8(&mut utf8).as_bytes());
            }
        }
    }
    // Normalize to Unix-style path separators
    for b in &mut bytes {
        if *b == b'\\' {
            *b = b'/';
        }
    }
    check(Cow::Owned(bytes))
}

#[cfg(unix)]
pub fn mkpath(bytes: &[u8]) -> PathBuf {
    use std::ffi::OsStr;
    use std::os::unix::prelude::*;
    PathBuf::from(OsStr::from_bytes(bytes))
}
/// Each part between two '/' is looked at on its own: a part that is valid UTF-8
/// and has no escape character is kept as it is. Any other part has every byte
/// from 0x80 up escaped, so an escape character in the result always means "one raw byte".
#[cfg(windows)]
pub fn mkpath(bytes: &[u8]) -> PathBuf {
    use std::str;
    let mut text = String::with_capacity(bytes.len());
    for (i, part) in bytes.split(|&b| b == b'/').enumerate() {
        if i > 0 {
            text.push('/');
        }
        match str::from_utf8(part) {
            Ok(s) if !s.chars().any(|c| unescape_char(c).is_some()) => text.push_str(s),
            _ => {
                for &b in part {
                    if b < 0x80 {
                        text.push(char::from(b));
                    } else {
                        text.push(escape_byte(b));
                    }
                }
            }
        }
    }
    PathBuf::from(text)
}

fn check(b: Cow<[u8]>) -> Result<Cow<[u8]>, Error> {
    if b.iter().any(|b| *b == 0) {
        Err(Error::new(
            ErrorCode::Session(raw::LIBSSH2_ERROR_INVAL),
            "path provided contains a 0 byte",
        ))
    } else {
        Ok(b)
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    fn round_trip(bytes: &[u8]) -> Vec<u8> {
        path2bytes(&mkpath(bytes)).unwrap().into_owned()
    }

    #[test]
    fn every_single_byte_round_trips() {
        for b in 1..=255u8 {
            let out = round_trip(&[b]);
            if b == b'\\' {
                // The old rule stays: backslash is a separator on Windows.
                assert_eq!(out, b"/");
            } else {
                assert_eq!(out, [b], "byte {b:#04x}");
            }
        }
        // NUL is never a valid path; it is still refused.
        assert!(path2bytes(&mkpath(&[0])).is_err());
    }

    #[test]
    fn every_pair_of_bytes_round_trips() {
        for a in 1..=255u8 {
            for b in 1..=255u8 {
                if a == b'\\' || b == b'\\' {
                    continue;
                }
                assert_eq!(round_trip(&[a, b]), [a, b], "pair {a:#04x} {b:#04x}");
            }
        }
    }

    #[test]
    fn euc_kr_name_is_escaped_byte_by_byte() {
        // "한글" in CP949 (EUC-KR): C7 D1 B1 DB. Not valid UTF-8, so every byte is escaped.
        let bytes = [0xC7, 0xD1, 0xB1, 0xDB];
        assert_eq!(mkpath(&bytes).to_str(), Some("\u{F7C7}\u{F7D1}\u{F7B1}\u{F7DB}"));
        assert_eq!(round_trip(&bytes), bytes);
    }

    #[test]
    fn utf8_bytes_that_look_legacy_round_trip() {
        // C3 A9 is valid UTF-8 ("é") and is kept as text; the pair still comes back unchanged.
        assert_eq!(mkpath(&[0xC3, 0xA9]).to_str(), Some("é"));
        assert_eq!(round_trip(&[0xC3, 0xA9]), [0xC3, 0xA9]);
    }

    #[test]
    fn valid_utf8_names_are_untouched() {
        let text = "/home/한글 폴더/file.txt";
        assert_eq!(mkpath(text.as_bytes()).to_str(), Some(text));
        assert_eq!(path2bytes(Path::new(text)).unwrap().as_ref(), text.as_bytes());
    }

    #[test]
    fn mixed_path_escapes_only_the_bad_part() {
        let mut bytes = b"/home/".to_vec();
        bytes.extend_from_slice(&[0xC7, 0xD1, 0xB1, 0xDB]);
        bytes.extend_from_slice(b"/x.txt");
        assert_eq!(mkpath(&bytes).to_str(), Some("/home/\u{F7C7}\u{F7D1}\u{F7B1}\u{F7DB}/x.txt"));
        assert_eq!(round_trip(&bytes), bytes);
    }

    #[test]
    fn user_area_characters_are_escaped_so_they_stay_unambiguous() {
        // The UTF-8 bytes of U+F7C7 are valid UTF-8, but they are escaped anyway.
        let bytes = "\u{F7C7}".as_bytes().to_vec();
        assert_eq!(mkpath(&bytes).to_str(), Some("\u{F7EF}\u{F79F}\u{F787}"));
        assert_eq!(round_trip(&bytes), bytes);
    }
}
