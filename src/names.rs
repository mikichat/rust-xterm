//! Remote names that are not UTF-8, for example EUC-KR (CP949) names on old
//! Solaris servers. The patched ssh2 (vendor/ssh2/PATCHED.md) carries each
//! non-ASCII byte of such a name as the character U+F700 + byte, in the range
//! U+F780..=U+F7FF. This module turns that stored form into the text the user
//! sees, and back.
//!
//! Internal state (entries, paths kept by the panel) stays in the stored form.
//! Use `display` only where text is shown or becomes a local file name.

use encoding_rs::EUC_KR;

/// U+F700 + byte: the escape range for one raw byte (U+F780..=U+F7FF).
const ESCAPE_BASE: u32 = 0xF700;

/// The raw byte a stored character stands for, if it is an escape.
fn escaped_byte(c: char) -> Option<u8> {
    let code = c as u32;
    if (ESCAPE_BASE + 0x80..=ESCAPE_BASE + 0xFF).contains(&code) {
        Some((code - ESCAPE_BASE) as u8)
    } else {
        None
    }
}

/// The character that stores one raw byte (the bytes below 0x80 stay as they are).
fn escape_byte(b: u8) -> char {
    char::from_u32(ESCAPE_BASE + u32::from(b)).unwrap_or(char::REPLACEMENT_CHARACTER)
}

/// The bytes a stored name stands for: escapes become their byte, anything else its UTF-8.
fn raw_bytes(stored: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(stored.len());
    for c in stored.chars() {
        match escaped_byte(c) {
            Some(b) => out.push(b),
            None => {
                let mut utf8 = [0u8; 4];
                out.extend_from_slice(c.encode_utf8(&mut utf8).as_bytes());
            }
        }
    }
    out
}

/// True when the name holds an escape, that is, it is not plain UTF-8.
pub fn is_legacy(stored: &str) -> bool {
    stored.chars().any(|c| escaped_byte(c).is_some())
}

/// The text to show for a stored path or name. Each part of a path with escapes
/// is read again as EUC-KR (CP949); bytes that cannot be read become U+FFFD.
/// Parts without escapes are shown as they are.
pub fn display(stored: &str) -> String {
    if !is_legacy(stored) {
        return stored.to_string();
    }
    stored
        .split('/')
        .map(|part| {
            if is_legacy(part) {
                let bytes = raw_bytes(part);
                let (text, _, _) = EUC_KR.decode(&bytes);
                text.into_owned()
            } else {
                part.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// The stored form of a name typed by the user, written in CP949: every
/// non-ASCII byte is escaped. None when the name is only ASCII or has a
/// character CP949 cannot hold.
pub fn to_legacy(name: &str) -> Option<String> {
    if name.is_ascii() {
        return None;
    }
    let (bytes, _, had_errors) = EUC_KR.encode(name);
    if had_errors {
        return None;
    }
    Some(bytes.iter().map(|&b| if b < 0x80 { char::from(b) } else { escape_byte(b) }).collect())
}

/// Converts each part of a typed path with `to_legacy`. None when no part changes.
pub fn legacy_path(path: &str) -> Option<String> {
    let mut changed = false;
    let parts: Vec<String> = path
        .split('/')
        .map(|part| match to_legacy(part) {
            Some(stored) => {
                changed = true;
                stored
            }
            None => part.to_string(),
        })
        .collect();
    changed.then(|| parts.join("/"))
}

/// The name to send for a new item typed by the user. In a folder with legacy
/// names the name is written in CP949 when it can be; otherwise it stays UTF-8.
pub fn send_name(name: &str, legacy: bool) -> String {
    if legacy {
        to_legacy(name).unwrap_or_else(|| name.to_string())
    } else {
        name.to_string()
    }
}

/// A file name for the local disk made from a name the user sees. Characters
/// that Windows does not allow in names, and the separators, become `_`, so a
/// remote name cannot point outside the folder it is saved in.
pub fn local_name(shown: &str) -> String {
    let mut out: String = shown
        .chars()
        .map(|c| match c {
            '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    // Windows drops trailing dots and spaces, so "." and ".." end up empty here too.
    while out.ends_with('.') || out.ends_with(' ') {
        out.pop();
    }
    if out.is_empty() {
        out.push('_');
    }
    let stem = out.split('.').next().unwrap_or("").to_ascii_uppercase();
    let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.as_bytes()[3].is_ascii_digit()
            && stem.as_bytes()[3] != b'0');
    if device {
        out.insert(0, '_');
    }
    out
}

/// The local file name for a stored remote name: shown form, then `local_name`.
pub fn local_file_name(stored: &str) -> String {
    local_name(&display(stored))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// "한글" in CP949 (EUC-KR): C7 D1 B1 DB.
    const HANGUL_CP949: [u8; 4] = [0xC7, 0xD1, 0xB1, 0xDB];

    fn stored_of(bytes: &[u8]) -> String {
        // Same mapping as vendor/ssh2 mkpath for a part that is not UTF-8.
        bytes
            .iter()
            .map(|&b| if b < 0x80 { char::from(b) } else { escape_byte(b) })
            .collect()
    }

    #[test]
    fn plain_names_are_shown_as_they_are() {
        assert_eq!(display("/home/user/report.txt"), "/home/user/report.txt");
        assert_eq!(display("/home/한글/파일.txt"), "/home/한글/파일.txt");
        assert!(!is_legacy("/home/한글/파일.txt"));
    }

    #[test]
    fn cp949_bytes_are_shown_as_hangul() {
        let stored = stored_of(&HANGUL_CP949);
        assert!(is_legacy(&stored));
        assert_eq!(display(&stored), "한글");
    }

    #[test]
    fn only_the_legacy_part_of_a_path_is_converted() {
        let stored = format!("/home/{}/x.txt", stored_of(&HANGUL_CP949));
        assert_eq!(display(&stored), "/home/한글/x.txt");
    }

    #[test]
    fn bytes_that_cannot_be_read_become_replacement_characters() {
        // 0xFF is never valid in EUC-KR; a lone lead byte at the end is not complete.
        assert_eq!(display(&stored_of(&[b'a', 0xFF, b'b'])), "a\u{FFFD}b");
        assert_eq!(display(&stored_of(&[0xC7])), "\u{FFFD}");
    }

    #[test]
    fn to_legacy_writes_cp949_bytes_as_escapes() {
        let stored = to_legacy("한글").unwrap();
        assert_eq!(stored, stored_of(&HANGUL_CP949));
        assert_eq!(display(&stored), "한글");
    }

    #[test]
    fn to_legacy_keeps_ascii_and_refuses_what_cp949_cannot_hold() {
        assert_eq!(to_legacy("report.txt"), None, "ASCII only");
        assert_eq!(to_legacy("한글 v2.txt").unwrap(), format!("{} v2.txt", stored_of(&HANGUL_CP949)));
        assert_eq!(to_legacy("\u{1F600}"), None, "an emoji is not in CP949");
    }

    #[test]
    fn to_legacy_and_display_round_trip() {
        for name in ["한글", "가나다 라마.txt", "폴더", "시험-1 (copy)"] {
            let stored = to_legacy(name).unwrap();
            assert_eq!(display(&stored), name);
        }
    }

    #[test]
    fn legacy_path_converts_each_part() {
        assert_eq!(
            legacy_path("/home/한글/x"),
            Some(format!("/home/{}/x", stored_of(&HANGUL_CP949)))
        );
        assert_eq!(legacy_path("/home/abc"), None);
    }

    #[test]
    fn send_name_uses_cp949_only_in_a_legacy_folder() {
        assert_eq!(send_name("한글", false), "한글");
        assert_eq!(send_name("한글", true), stored_of(&HANGUL_CP949));
        assert_eq!(send_name("plain", true), "plain");
    }

    #[test]
    fn local_name_cannot_leave_its_folder() {
        assert_eq!(local_name("..\\..\\evil.txt"), ".._.._evil.txt");
        assert_eq!(local_name("a/b:c*d"), "a_b_c_d");
        assert_eq!(local_name(".."), "_");
        assert_eq!(local_name("."), "_");
        assert_eq!(local_name(""), "_");
        assert_eq!(local_name("name. "), "name");
    }

    #[test]
    fn local_name_avoids_windows_device_names() {
        assert_eq!(local_name("CON"), "_CON");
        assert_eq!(local_name("nul.txt"), "_nul.txt");
        assert_eq!(local_name("COM1.log"), "_COM1.log");
        assert_eq!(local_name("COM0"), "COM0");
        assert_eq!(local_name("CONTACT.txt"), "CONTACT.txt");
    }

    #[test]
    fn local_file_name_shows_the_name_and_then_makes_it_safe() {
        // A server name with ASCII backslashes must not become folder separators.
        assert_eq!(local_file_name("..\\..\\evil"), ".._.._evil");
        assert_eq!(local_file_name(&stored_of(&HANGUL_CP949)), "한글");
    }
}
