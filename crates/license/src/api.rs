//! Litsenziya serveri API turlari (server, admin panel va mijoz uchun umumiy).
//!
//! Ommaviy (mijoz):
//! - `POST /api/v1/activate`   — kalitni qurilmaga bog'lash, lease olish
//! - `POST /api/v1/validate`   — heartbeat: lease'ni yangilash, bekor qilinganini bilish
//! - `POST /api/v1/deactivate` — qurilmani bo'shatish
//! - `GET  /api/v1/health`
//!
//! Admin (`Authorization: Bearer <MJFG_ADMIN_TOKEN>`):
//! - `GET  /admin/v1/stats`
//! - `GET  /admin/v1/keys`                       — barcha kalitlar + qurilmalar
//! - `POST /admin/v1/keys/import`                — oflayn chiqarilgan kalitlarni yuklash
//! - `POST /admin/v1/keys/issue`                 — server kaliti bilan yangi kalit
//! - `POST /admin/v1/keys/{key_id}/revoke` | `/unrevoke`
//! - `DELETE /admin/v1/keys/{key_id}/devices/{device_hash}`
//! - `GET|PUT /admin/v1/plans`

use serde::{Deserialize, Serialize};

use crate::lease::SignedLease;
use crate::plan::{Limits, PlanTemplate};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ActivateRequest {
    pub key: String,
    pub device_hash: String,
    pub device_name: String,
    pub app_version: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ValidateRequest {
    pub key_id: String,
    pub device_hash: String,
    pub app_version: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct DeactivateRequest {
    pub key_id: String,
    pub device_hash: String,
}

/// `/activate` va `/validate` javobi.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct LeaseResponse {
    pub lease: SignedLease,
}

/// Xato javobi. `code` — mashina o'qiydigan kod.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ApiError {
    pub code: String,
    pub message: String,
}

/// Xato kodlari.
pub mod codes {
    pub const BAD_KEY: &str = "bad_key";
    pub const EXPIRED: &str = "expired";
    pub const REVOKED: &str = "revoked";
    pub const DEVICE_LIMIT: &str = "device_limit";
    pub const NOT_ACTIVATED: &str = "not_activated";
    pub const NOT_FOUND: &str = "not_found";
    pub const RATE_LIMITED: &str = "rate_limited";
    pub const UNAUTHORIZED: &str = "unauthorized";
    pub const BAD_REQUEST: &str = "bad_request";
    pub const INTERNAL: &str = "internal";
}

/// Qurilma yozuvi.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct DeviceRecord {
    pub device_hash: String,
    pub device_name: String,
    pub app_version: String,
    pub first_seen: u64,
    pub last_seen: u64,
}

/// Kalit yozuvi (admin uchun).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct KeyRecord {
    pub key_id: String,
    pub key: String,
    pub issuer: String,
    pub user_id: u64,
    pub plan_id: u16,
    pub plan_name: String,
    pub issued_at: u64,
    pub expires_at: u64,
    pub limits: Limits,
    pub revoked: bool,
    pub revoke_reason: Option<String>,
    pub note: String,
    pub created_via: String,
    pub devices: Vec<DeviceRecord>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ImportKey {
    pub key: String,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub plan_name: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ImportKeysRequest {
    pub keys: Vec<ImportKey>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ImportKeysResponse {
    pub imported: usize,
    pub skipped: usize,
    pub errors: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct IssueRequest {
    pub user_id: u64,
    pub plan_code: String,
    #[serde(default)]
    pub days: Option<u32>,
    #[serde(default)]
    pub note: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct RevokeRequest {
    #[serde(default)]
    pub reason: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Stats {
    pub keys_total: u64,
    pub keys_active: u64,
    pub keys_revoked: u64,
    pub keys_expired: u64,
    pub devices_total: u64,
    pub devices_seen_24h: u64,
    pub users_total: u64,
    pub orders_pending: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct PlansPayload {
    pub plans: Vec<PlanTemplate>,
}
