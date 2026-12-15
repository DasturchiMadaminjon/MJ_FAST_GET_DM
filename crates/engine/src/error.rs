//! Dvigatel xatolari.

use thiserror::Error;

/// Dvigatelning barcha xatolari.
#[derive(Debug, Error)]
pub enum EngineError {
    #[error("tarmoq xatosi: {0}")]
    Http(#[from] reqwest::Error),

    #[error("disk xatosi: {0}")]
    Io(#[from] std::io::Error),

    #[error("server kutilmagan javob qaytardi: HTTP {0}")]
    BadStatus(u16),

    #[error("noto'g'ri URL: {0}")]
    InvalidUrl(String),

    #[error("yuklash to'xtatildi (pauza)")]
    Cancelled,

    #[error("meta fayl buzilgan: {0}")]
    Meta(String),

    #[error("yuklash to'liq emas: {downloaded}/{total} bayt")]
    Incomplete { downloaded: u64, total: u64 },

    #[error("topilmadi: {0}")]
    NotFound(String),
}

/// Dvigatel uchun qisqa `Result`.
pub type Result<T> = std::result::Result<T, EngineError>;
