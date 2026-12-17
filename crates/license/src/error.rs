//! Obuna tizimi xatolari.

use thiserror::Error;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum LicenseError {
    #[error("kalit formati noto'g'ri")]
    BadFormat,
    #[error("kalit versiyasi qo'llab-quvvatlanmaydi: {0}")]
    UnsupportedVersion(u8),
    #[error("imzo haqiqiy emas")]
    BadSignature,
    #[error("ishonchli ochiq kalitlar sozlanmagan")]
    NoTrustedKeys,
    #[error("obuna muddati tugagan")]
    Expired,
    #[error("ruxsatnoma (lease) muddati tugagan — internetga ulaning")]
    LeaseExpired,
    #[error("ruxsatnoma boshqa qurilmaga tegishli")]
    WrongDevice,
    #[error("qurilma ID noto'g'ri (nazorat belgisi mos kelmadi yoki uzunligi xato)")]
    BadDeviceId,
    #[error("kalit bekor qilingan")]
    Revoked,
    #[error("ochiq kalit noto'g'ri: {0}")]
    BadPublicKey(String),
    #[error("parol noto'g'ri yoki ma'lumot buzilgan")]
    Decrypt,
    #[error("ichki xato: {0}")]
    Internal(String),
}

pub type Result<T> = std::result::Result<T, LicenseError>;
