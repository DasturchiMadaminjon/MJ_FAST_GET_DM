//! # mjfg-license
//!
//! MJ Fast Get DM obuna tizimining yadrosi. Server, admin panel va mijoz
//! dasturi **bir xil** kodni ishlatadi, shuning uchun format bir joyda belgilanadi.
//!
//! ```text
//!  Admin panel (oflayn)        Server (+ Telegram bot)          Mijoz (MJ Fast Get DM)
//!  issuer kaliti ──imzo──► LICENSE KEY ──► /activate ──► server kaliti ──imzo──► LEASE
//!                                             ▲                                  │
//!                                             └────────── /validate (heartbeat) ◄┘
//! ```
//!
//! - [`key`]    — litsenziya kaliti (`MJFG1-...`): tarif, muddat, cheklovlar + Ed25519 imzo
//! - [`devkey`] — oflayn, qurilmaga bog'langan kalit (`MJFG2-...`): serversiz faollashadi
//! - [`lease`]  — qurilmaga bog'langan, server imzolagan qisqa muddatli ruxsatnoma
//! - [`plan`]   — tariflar va cheklovlar
//! - [`trust`]  — ishonchli ochiq kalitlar
//! - [`crypto`] — kalit juftlari
//! - [`api`]    — server API turlari
//! - [`device`] — qurilma identifikatori (feature `device`)
//! - [`vault`]  — shaxsiy kalitni parol bilan shifrlash (feature `vault`)

pub mod api;
pub mod crypto;
#[cfg(feature = "device")]
pub mod device;
pub mod devkey;
pub mod error;
pub mod key;
pub mod lease;
pub mod plan;
pub mod trust;
#[cfg(feature = "vault")]
pub mod vault;

pub use crypto::KeyPair;
pub use devkey::{DeviceId, DeviceKey, DevicePayload};
pub use error::{LicenseError, Result};
pub use key::{Issuer, LicenseKey, LicensePayload};
pub use lease::{Lease, SignedLease};
pub use plan::{Binding, Limits, PlanTemplate};
pub use trust::TrustStore;

/// Joriy Unix vaqti (soniya).
pub fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Kriptografik tasodifiy baytlar.
pub fn random_bytes<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    getrandom::getrandom(&mut b).expect("OS tasodifiy son manbai ishlamadi");
    b
}
