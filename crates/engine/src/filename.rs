//! Fayl nomini aniqlash va xavfsiz holga keltirish.

use std::path::{Path, PathBuf};

use percent_encoding::percent_decode_str;

/// Nom topilmasa ishlatiladigan standart nom.
pub const FALLBACK_NAME: &str = "download.bin";

const RESERVED: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// `Content-Disposition` sarlavhasidan fayl nomini oladi.
///
/// `filename*=` (RFC 5987) ustuvor, keyin `filename=`.
pub fn from_content_disposition(header: &str) -> Option<String> {
    let mut plain: Option<String> = None;
    for part in header.split(';') {
        let part = part.trim();
        let Some((key, value)) = part.split_once('=') else {
            continue;
        };
        let key = key.trim().to_ascii_lowercase();
        let value = value.trim();
        if key == "filename*" {
            // charset'lang'percent-encoded
            let encoded = value.splitn(3, '\'').nth(2).unwrap_or(value);
            let decoded = percent_decode_str(encoded.trim_matches('"'))
                .decode_utf8_lossy()
                .to_string();
            if !decoded.trim().is_empty() {
                return Some(decoded);
            }
        } else if key == "filename" {
            let v = value.trim_matches('"').to_string();
            if !v.trim().is_empty() {
                plain = Some(v);
            }
        }
    }
    plain
}

/// URL'ning oxirgi bo'lagidan fayl nomini oladi.
pub fn from_url(url: &str) -> Option<String> {
    let no_frag = url.split('#').next().unwrap_or(url);
    let no_query = no_frag.split('?').next().unwrap_or(no_frag);
    let after_scheme = no_query.split_once("://").map_or(no_query, |(_, r)| r);
    let path = after_scheme.split_once('/').map(|(_, p)| p)?;
    let last = path.rsplit('/').next()?;
    let decoded = percent_decode_str(last).decode_utf8_lossy().to_string();
    if decoded.trim().is_empty() {
        None
    } else {
        Some(decoded)
    }
}

/// Fayl nomini Windows/Linux/macOS uchun xavfsiz holga keltiradi.
///
/// - `\ / : * ? " < > |` va boshqaruv belgilari `_` ga almashtiriladi
/// - oxiridagi nuqta va bo'sh joylar olib tashlanadi
/// - Windows'ning band nomlari (`CON`, `NUL`, ...) oldiga `_` qo'shiladi
/// - uzunlik 200 belgigacha qisqartiriladi
pub fn sanitize(name: &str) -> String {
    let mut out: String = name
        .chars()
        .map(|c| match c {
            '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    out = out.trim().trim_end_matches(['.', ' ']).to_string();
    // ".." kabi nomlar katalogdan chiqishga urinish bo'lishi mumkin
    if out.chars().all(|c| c == '.' || c == '_') {
        out.clear();
    }
    if out.is_empty() {
        return FALLBACK_NAME.to_string();
    }
    let stem = out.split('.').next().unwrap_or("").to_ascii_uppercase();
    if RESERVED.contains(&stem.as_str()) {
        out.insert(0, '_');
    }
    if out.chars().count() > 200 {
        let ext = Path::new(&out)
            .extension()
            .and_then(|e| e.to_str())
            .filter(|e| e.len() <= 10)
            .map(|e| format!(".{e}"))
            .unwrap_or_default();
        let keep = 200 - ext.chars().count();
        out = out.chars().take(keep).collect::<String>() + &ext;
    }
    out
}

/// `dir/name` band bo'lsa, `name (1).ext`, `name (2).ext` ... ni qaytaradi.
pub fn unique_path(dir: &Path, name: &str) -> PathBuf {
    let candidate = dir.join(name);
    if !candidate.exists() {
        return candidate;
    }
    let p = Path::new(name);
    let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or(name);
    let ext = p
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| format!(".{e}"))
        .unwrap_or_default();
    for i in 1..10_000 {
        let c = dir.join(format!("{stem} ({i}){ext}"));
        if !c.exists() {
            return c;
        }
    }
    dir.join(format!("{stem} ({}){ext}", uuid::Uuid::new_v4()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_disposition_prefers_rfc5987_filename() {
        let h = "attachment; filename=\"plain.zip\"; filename*=UTF-8''o%CA%BBzbek%20fayl.zip";
        assert_eq!(
            from_content_disposition(h).as_deref(),
            Some("oʻzbek fayl.zip")
        );
    }

    #[test]
    fn content_disposition_plain_filename() {
        let h = "attachment; filename=\"report 2026.pdf\"";
        assert_eq!(
            from_content_disposition(h).as_deref(),
            Some("report 2026.pdf")
        );
    }

    #[test]
    fn content_disposition_without_filename_returns_none() {
        assert_eq!(from_content_disposition("inline"), None);
    }

    #[test]
    fn from_url_strips_query_and_decodes() {
        assert_eq!(
            from_url("https://ex.com/a/b/my%20file.iso?token=1#x").as_deref(),
            Some("my file.iso")
        );
    }

    #[test]
    fn from_url_without_path_returns_none() {
        assert_eq!(from_url("https://ex.com/"), None);
        assert_eq!(from_url("https://ex.com"), None);
    }

    #[test]
    fn sanitize_replaces_forbidden_characters() {
        assert_eq!(sanitize("a/b\\c:d*e?.txt"), "a_b_c_d_e_.txt");
    }

    #[test]
    fn sanitize_blocks_path_traversal_and_reserved_names() {
        assert_eq!(sanitize(".."), FALLBACK_NAME);
        assert_eq!(sanitize("../../etc/passwd"), ".._.._etc_passwd");
        assert_eq!(sanitize("CON.txt"), "_CON.txt");
        assert_eq!(sanitize("  "), FALLBACK_NAME);
    }

    #[test]
    fn sanitize_truncates_long_names_keeping_extension() {
        let long = format!("{}.mp4", "a".repeat(500));
        let s = sanitize(&long);
        assert_eq!(s.chars().count(), 200);
        assert!(s.ends_with(".mp4"));
    }

    #[test]
    fn unique_path_adds_counter() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("f.txt"), b"x").unwrap();
        assert_eq!(
            unique_path(dir.path(), "f.txt"),
            dir.path().join("f (1).txt")
        );
        assert_eq!(unique_path(dir.path(), "g.txt"), dir.path().join("g.txt"));
    }
}
