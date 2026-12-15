//! # mjfg_ipc
//!
//! Brauzer kengaytmasi ↔ native host ↔ asosiy dastur o'rtasidagi protokol.
//!
//! ```text
//! Kengaytma ──(Native Messaging: 4 bayt uzunlik + JSON)──► mjfg-native-host
//! mjfg-native-host ──(TCP 127.0.0.1:<port>, 1 qator JSON + token)──► Dastur
//! ```
//!
//! Dastur ishga tushganda tasodifiy `token` va bo'sh `port` tanlab,
//! `<data_dir>/MJ_Fast_Get_DM/ipc.json` ga yozadi. Faqat shu faylni o'qiy
//! oladigan (ya'ni o'sha foydalanuvchi) jarayon buyruq yubora oladi.

use std::io::{self, Read, Write};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Dastur papkasi nomi.
pub const APP_DIR_NAME: &str = "MJ_Fast_Get_DM";
/// IPC fayl nomi.
pub const IPC_FILE: &str = "ipc.json";
/// Brauzerdan qabul qilinadigan maksimal xabar hajmi.
pub const MAX_MESSAGE_BYTES: u32 = 1024 * 1024;

/// `ipc.json` mazmuni.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct IpcEndpoint {
    pub port: u16,
    pub token: String,
}

/// Kengaytmadan keladigan xabar.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct BrowserMessage {
    /// "add" (yuklash qo'shish) yoki "ping".
    pub cmd: String,
    pub url: String,
    pub file_name: Option<String>,
    pub referrer: Option<String>,
    pub cookies: Option<String>,
    pub user_agent: Option<String>,
}

/// Native host → dastur.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct IpcRequest {
    pub token: String,
    #[serde(flatten)]
    pub msg: BrowserMessage,
}

/// Javob (dastur → host → kengaytma).
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct IpcResponse {
    pub ok: bool,
    pub message: String,
}

impl IpcResponse {
    pub fn ok(m: impl Into<String>) -> Self {
        Self {
            ok: true,
            message: m.into(),
        }
    }
    pub fn err(m: impl Into<String>) -> Self {
        Self {
            ok: false,
            message: m.into(),
        }
    }
}

/// `<data_dir>/MJ_Fast_Get_DM`.
pub fn app_data_dir() -> PathBuf {
    dirs::data_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join(APP_DIR_NAME)
}

/// `ipc.json` yo'li.
pub fn ipc_file_path() -> PathBuf {
    app_data_dir().join(IPC_FILE)
}

/// Xabarni tekshiradi: buyruq ma'lum va URL http/https.
pub fn validate_message(m: &BrowserMessage) -> Result<(), String> {
    match m.cmd.as_str() {
        "ping" => Ok(()),
        "add" => {
            let u = m.url.trim().to_ascii_lowercase();
            if !(u.starts_with("http://") || u.starts_with("https://")) {
                return Err("faqat http/https manzillar qabul qilinadi".into());
            }
            if m.url.len() > 8192 {
                return Err("URL juda uzun".into());
            }
            Ok(())
        }
        other => Err(format!("noma'lum buyruq: {other}")),
    }
}

/// Native Messaging: bitta xabarni o'qiydi. EOF bo'lsa `Ok(None)`.
pub fn read_native_message<R: Read>(r: &mut R) -> io::Result<Option<Vec<u8>>> {
    let mut len_buf = [0u8; 4];
    match r.read_exact(&mut len_buf) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e),
    }
    let len = u32::from_ne_bytes(len_buf);
    if len > MAX_MESSAGE_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "xabar juda katta",
        ));
    }
    let mut buf = vec![0u8; len as usize];
    r.read_exact(&mut buf)?;
    Ok(Some(buf))
}

/// Native Messaging: bitta xabar yozadi.
pub fn write_native_message<W: Write>(w: &mut W, data: &[u8]) -> io::Result<()> {
    let len = u32::try_from(data.len())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "xabar juda katta"))?;
    w.write_all(&len.to_ne_bytes())?;
    w.write_all(data)?;
    w.flush()
}

/// Tokenlarni vaqtga bog'liq bo'lmagan usulda solishtiradi.
pub fn tokens_equal(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_message_round_trip() {
        let mut buf = Vec::new();
        write_native_message(&mut buf, br#"{"cmd":"ping"}"#).unwrap();
        let mut cur = io::Cursor::new(buf);
        assert_eq!(
            read_native_message(&mut cur).unwrap().unwrap(),
            br#"{"cmd":"ping"}"#
        );
        assert_eq!(read_native_message(&mut cur).unwrap(), None);
    }

    #[test]
    fn rejects_oversized_message() {
        let mut buf = (MAX_MESSAGE_BYTES + 1).to_ne_bytes().to_vec();
        buf.extend_from_slice(b"x");
        assert!(read_native_message(&mut io::Cursor::new(buf)).is_err());
    }

    #[test]
    fn validate_rejects_bad_schemes_and_commands() {
        let mut m = BrowserMessage {
            cmd: "add".into(),
            url: "https://a.b/c".into(),
            ..Default::default()
        };
        assert!(validate_message(&m).is_ok());
        m.url = "file:///C:/Windows/win.ini".into();
        assert!(validate_message(&m).is_err());
        m.cmd = "exec".into();
        assert!(validate_message(&m).is_err());
    }

    #[test]
    fn ipc_request_flattens_message() {
        let r = IpcRequest {
            token: "t".into(),
            msg: BrowserMessage {
                cmd: "add".into(),
                url: "https://x".into(),
                ..Default::default()
            },
        };
        let s = serde_json::to_string(&r).unwrap();
        assert!(s.contains(r#""token":"t""#) && s.contains(r#""url":"https://x""#));
        assert_eq!(serde_json::from_str::<IpcRequest>(&s).unwrap(), r);
    }

    #[test]
    fn tokens_equal_works() {
        assert!(tokens_equal("abc", "abc"));
        assert!(!tokens_equal("abc", "abd"));
        assert!(!tokens_equal("abc", "ab"));
    }
}
