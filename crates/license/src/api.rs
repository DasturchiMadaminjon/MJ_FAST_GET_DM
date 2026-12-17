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
//! - `GET  /admin/v1/orders`                     — bot buyurtmalari
//! - `POST /admin/v1/orders/{id}/approve` | `/reject`
//! - `GET|PUT /admin/v1/settings`                — to'lov ma'lumoti va bot adminlari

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
    /// Oflayn (`MJFG2`) kalitda bog'langan qurilma ID; onlayn kalitda bo'sh.
    #[serde(default)]
    pub device_id: String,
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
    /// Qurilma ID (`MJ-XXXX-XXXX-XXXX-XXXX-CC`). Oflayn (`device`) tarif uchun majburiy.
    #[serde(default)]
    pub device_id: Option<String>,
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

/// Bot buyurtmasi (admin panel uchun ko'rinish).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct OrderView {
    pub id: i64,
    pub tg_id: i64,
    /// Foydalanuvchi ismi (botda ko'ringani).
    pub customer: String,
    pub username: Option<String>,
    pub plan_code: String,
    pub plan_name: String,
    pub price: String,
    /// `pending` | `approved` | `rejected`
    pub status: String,
    pub created_at: u64,
    /// Chek yuborilgan vaqt (`None` — chek hali yo'q: tasdiqlab bo'lmaydi).
    pub receipt_at: Option<u64>,
    pub decided_at: Option<u64>,
    pub key_id: Option<String>,
    /// Oflayn tarifda mijoz yuborgan qurilma ID; boshqa buyurtmalarda bo'sh.
    #[serde(default)]
    pub device_id: String,
}

/// To'lov kartasi (botda buyurtma bergan mijozga ko'rsatiladi).
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct PaymentCard {
    /// Server beradi. Panel yangi kartada `0` yuboradi.
    #[serde(default)]
    pub id: u32,
    /// Qisqa nom (masalan "Uzcard", "Humo", "Kapital"). Bo'sh bo'lishi mumkin.
    #[serde(default)]
    pub label: String,
    /// Karta raqami, faqat raqamlar (13–19). Ko'rsatishda 4 tadan guruhlanadi.
    pub number: String,
    /// Karta egasi.
    #[serde(default)]
    pub holder: String,
    /// `true` bo'lsa mijozga ko'rsatiladi. O'chirmasdan vaqtincha yashirish mumkin.
    #[serde(default = "yes")]
    pub active: bool,
}

fn yes() -> bool {
    true
}

/// Admin bilan bog'lanish usuli: Telegram havola yoki telefon raqami.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Contact {
    /// Server beradi. Panel yangi aloqada `0` yuboradi.
    #[serde(default)]
    pub id: u32,
    /// Qisqa nom ("Admin", "Sotuv bo'limi"). Bo'sh bo'lishi mumkin.
    #[serde(default)]
    pub label: String,
    /// `telegram` yoki `phone`. Server qiymatdan o'zi aniqlaydi.
    #[serde(default)]
    pub kind: String,
    /// Telegram: `https://t.me/foydalanuvchi`. Telefon: `+998901234567`.
    pub value: String,
    /// `true` bo'lsa mijozga ko'rsatiladi.
    #[serde(default = "yes")]
    pub active: bool,
}

/// Server sozlamalari (admin panel Sozlamalar bo'limi).
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct SettingsPayload {
    /// Qo'shimcha to'lov izohi (kartalar ostida ko'rsatiladi). Faol karta bo'lmasa, shu matn
    /// (yoki `.env` dagi standart) to'liq to'lov ma'lumoti bo'ladi.
    pub payment_info: String,
    /// To'lov kartalari ro'yxati. `PUT` da to'liq almashtiriladi.
    #[serde(default)]
    pub cards: Vec<PaymentCard>,
    /// Admin aloqa ma'lumotlari (Telegram havola, telefon). `PUT` da to'liq almashtiriladi.
    #[serde(default)]
    pub contacts: Vec<Contact>,
    /// Bot adminlari, panel yoki bot orqali qo'shilgan (o'zgartiriladi).
    pub admin_ids: Vec<i64>,
    /// `.env` dagi adminlar (faqat ko'rish; `PUT` da e'tiborga olinmaydi).
    #[serde(default)]
    pub env_admin_ids: Vec<i64>,
}

/// Telegram botning holati (`GET /admin/v1/bot`). **Tokenni o'z ichiga olmaydi.**
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct BotStatus {
    /// Polling ishlayaptimi.
    #[serde(default)]
    pub running: bool,
    /// Botning `@username` i (`getMe`).
    #[serde(default)]
    pub username: String,
    /// Token manbai: `panel`, `env` yoki bo'sh.
    #[serde(default)]
    pub source: String,
    /// Panelda shifrlangan token saqlanganmi.
    #[serde(default)]
    pub has_saved_token: bool,
    /// `TELEGRAM_BOT_TOKEN` muhit o'zgaruvchisi berilganmi.
    #[serde(default)]
    pub has_env_token: bool,
    /// Oxirgi xato (token qiymatisiz).
    #[serde(default)]
    pub last_error: String,
    /// Ishga tushgan vaqt (unix, 0 — ishlamayapti).
    #[serde(default)]
    pub started_at: u64,
}
