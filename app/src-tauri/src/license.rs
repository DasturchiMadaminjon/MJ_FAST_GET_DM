//! Mijoz tomonidagi obuna: aktivatsiya, heartbeat, cheklovlar.
//!
//! ```text
//! Kalit (MJFG1-…) ──POST /activate──► server ──► imzolangan LEASE (shu qurilma uchun)
//!                                                   │ license.json da saqlanadi
//! har 6 soatda ──POST /validate──► yangi lease      ▼
//! Internet yo'q → lease muddatigacha (std 7 kun) ishlaydi, keyin bepul rejim
//! ```
//!
//! Ishonch faqat **imzolarga** asoslanadi: server manzilini o'zgartirish yoki
//! `license.json` ni tahrirlash obunani "ochib" bera olmaydi.

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use mjfg_license::api::{
    ActivateRequest, ApiError, DeactivateRequest, LeaseResponse, ValidateRequest,
};
use mjfg_license::plan::FREE_LIMITS;
use mjfg_license::{
    now_secs, DeviceId, DeviceKey, DevicePayload, LicenseError, LicenseKey, Limits, SignedLease,
    TrustStore,
};
use serde::{Deserialize, Serialize};
use tracing::{info, warn};

/// Kompilyatsiya paytida joylanadigan ishonchli kalitlar.
const TRUST_JSON: &str = include_str!("../../../config/license-trust.json");

/// Standart server manzili (`MJFG_LICENSE_SERVER` build env bilan o'zgartiriladi).
pub const DEFAULT_SERVER: &str = match option_env!("MJFG_LICENSE_SERVER") {
    Some(s) => s,
    None => "http://127.0.0.1:8080",
};

/// Telegram bot havolasi (`MJFG_BOT_URL` build env).
pub const BOT_URL: &str = match option_env!("MJFG_BOT_URL") {
    Some(s) => s,
    None => "https://t.me/",
};

const NOT_CONFIGURED: &str = "obuna tizimi sozlanmagan: dastur ishonchli kalitlarsiz yig'ilgan";

/// Soat orqaga surilganini aniqlash chegarasi.
const CLOCK_SKEW: u64 = 3600;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Stored {
    pub key: Option<String>,
    pub key_id: Option<String>,
    pub lease: Option<SignedLease>,
    /// Ko'rilgan eng katta vaqt (soat orqaga surilishiga qarshi).
    pub last_seen: u64,
    pub revoked: bool,
    pub last_error: Option<String>,
    pub last_check: u64,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LicenseState {
    /// Kalit yo'q — bepul rejim.
    Free,
    /// Obuna faol.
    Active,
    /// Lease muddati tugagan yoki yo'q — internetga ulanish kerak.
    NeedsOnline,
    /// Obuna muddati tugagan.
    Expired,
    /// Kalit bekor qilingan.
    Revoked,
    /// Kalit yaroqsiz: imzo mos emas, boshqa kompyuter uchun yoki soat orqaga surilgan.
    Invalid,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct LicenseStatus {
    pub state: LicenseState,
    pub limits: Limits,
    pub plan_name: String,
    pub key_id: Option<String>,
    pub license_expires: u64,
    pub lease_expires: u64,
    pub device_id: String,
    pub device_name: String,
    pub server: String,
    pub bot_url: String,
    pub message: String,
    pub trust_configured: bool,
    /// Onlayn obuna (server kaliti bilan yig'ilgan) mavjudmi. `false` = faqat oflayn `MJFG2`.
    pub online_available: bool,
    /// Telegram bot nomi ma'lummi (bo'lmasa UI bot tugmasini yashiradi).
    pub bot_available: bool,
    pub last_check: u64,
    /// Oflayn (`MJFG2`) kalit faol: serverga ulanish talab qilinmaydi.
    pub offline: bool,
    /// To'liq Qurilma ID (`MJ-XXXX-XXXX-XXXX-XXXX-CC`): oflayn kalit olish uchun adminga/botga yuboriladi.
    pub device_code: String,
    /// Botni Qurilma ID bilan ochadigan havola; bot nomi noma'lum bo'lsa bo'sh.
    pub bot_start_url: String,
}

/// Qurilma xeshidan odam o'qiydigan to'liq ID.
pub fn device_code(hash: &str) -> String {
    DeviceId::from_hash(hash)
        .map(|d| d.to_string())
        .unwrap_or_default()
}

/// `https://t.me/<bot>?start=d_<ID>`: bot ID ni o'zi oladi, mijoz yozmaydi.
/// Bot nomi noma'lum (`https://t.me/`) bo'lsa `None`.
pub fn bot_start_url(bot_url: &str, device_code: &str) -> Option<String> {
    let bot = bot_url.trim().trim_end_matches('/');
    let name = bot.strip_prefix("https://t.me/")?;
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return None;
    }
    let id = DeviceId::parse(device_code).ok()?;
    // `?start=` faqat harf-raqam qabul qiladi: prefiks va chiziqlarsiz
    let payload = id.to_string().replace('-', "");
    Some(format!("{bot}?start=d_{}", &payload[2..]))
}

/// Bot nomi ma'lummi (`https://t.me/<nom>`). Faqat oflayn yig'ilganda bot yo'q.
pub fn bot_configured(bot_url: &str) -> bool {
    bot_url
        .trim()
        .trim_end_matches('/')
        .strip_prefix("https://t.me/")
        .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
}

/// Oflayn kalitni qabul qilish: imzo, qurilma, muddat. Muvaffaqiyatda kanonik matn va mazmun.
pub fn accept_device_key(
    trust: &TrustStore,
    device_hash: &str,
    key: &str,
    now: u64,
) -> Result<(String, DevicePayload), String> {
    let canonical = DeviceKey::canonical(key)
        .map_err(|_| "kalit formati noto'g'ri (MJFG2-… bo'lishi kerak)".to_string())?;
    match DeviceKey::verify_for_device(&canonical, trust, device_hash, now) {
        Ok(p) => Ok((canonical, p)),
        Err(e) => Err(device_key_error(&e, device_hash)),
    }
}

fn device_key_error(e: &LicenseError, device_hash: &str) -> String {
    match e {
        LicenseError::WrongDevice => format!(
            "bu kalit boshqa kompyuter uchun berilgan. Sizning Qurilma ID: {}",
            device_code(device_hash)
        ),
        LicenseError::Expired => "kalit muddati tugagan".into(),
        LicenseError::NoTrustedKeys => {
            "obuna tizimi sozlanmagan: dastur ishonchli kalitlarsiz yig'ilgan".into()
        }
        LicenseError::BadSignature => "kalit haqiqiy emas (imzo mos kelmadi)".into(),
        other => other.to_string(),
    }
}

/// Oflayn kalit holati: serverga ulanish **kerak emas**.
fn evaluate_device(
    s: &Stored,
    key: &str,
    trust: &TrustStore,
    device: &str,
    now: u64,
) -> (LicenseState, Limits, String, Option<DevicePayload>) {
    let invalid = |m: String, p: Option<DevicePayload>| (LicenseState::Invalid, FREE_LIMITS, m, p);
    let p = match DeviceKey::verify(key, trust) {
        Ok(p) => p,
        Err(e) => return invalid(device_key_error(&e, device), None),
    };
    if !p.device.matches_hash(device) {
        let m = device_key_error(&LicenseError::WrongDevice, device);
        return invalid(m, Some(p));
    }
    if p.is_expired(now) {
        return (
            LicenseState::Expired,
            FREE_LIMITS,
            "Obuna muddati tugagan. Yangilang.".into(),
            Some(p),
        );
    }
    // Soat orqaga surilishi faqat muddatli kalitni cho'zishi mumkin; umrbodga ta'sir qilmaydi.
    if !p.is_lifetime() && s.last_seen > now + CLOCK_SKEW {
        return invalid(
            "Tizim soati orqaga surilgan — soatni to'g'rilang".into(),
            Some(p),
        );
    }
    let limits = p.limits;
    (
        LicenseState::Active,
        limits,
        format!("{} faol", offline_plan_name(&p)),
        Some(p),
    )
}

fn offline_plan_name(p: &DevicePayload) -> &'static str {
    if p.is_lifetime() {
        "Oflayn umrbod"
    } else {
        "Oflayn obuna"
    }
}

fn is_device_key_stored(s: &Stored) -> bool {
    s.key
        .as_deref()
        .is_some_and(mjfg_license::devkey::is_device_key)
}

/// Holatni hisoblaydi (sof funksiya — testlanadi).
pub fn evaluate(
    s: &Stored,
    trust: &TrustStore,
    device: &str,
    now: u64,
) -> (LicenseState, Limits, String, Option<mjfg_license::Lease>) {
    if s.key.is_none() {
        return (LicenseState::Free, FREE_LIMITS, "Bepul rejim".into(), None);
    }
    if s.revoked {
        return (
            LicenseState::Revoked,
            FREE_LIMITS,
            "Kalit bekor qilingan. Admin bilan bog'laning.".into(),
            None,
        );
    }
    if let Some(key) = s
        .key
        .as_deref()
        .filter(|k| mjfg_license::devkey::is_device_key(k))
    {
        let (st, lim, msg, _) = evaluate_device(s, key, trust, device, now);
        return (st, lim, msg, None);
    }
    let Some(lease) = s.lease.as_ref().and_then(|l| l.verify(trust, device).ok()) else {
        return (
            LicenseState::NeedsOnline,
            FREE_LIMITS,
            "Faollashtirish uchun internetga ulaning".into(),
            None,
        );
    };
    if s.last_seen > now + CLOCK_SKEW || lease.server_time > now + CLOCK_SKEW {
        return (
            LicenseState::NeedsOnline,
            FREE_LIMITS,
            "Tizim soati noto'g'ri — internetga ulaning".into(),
            Some(lease),
        );
    }
    if lease.license_expires != 0 && now >= lease.license_expires {
        return (
            LicenseState::Expired,
            FREE_LIMITS,
            "Obuna muddati tugagan. Yangilang.".into(),
            Some(lease),
        );
    }
    if now >= lease.lease_expires {
        return (
            LicenseState::NeedsOnline,
            FREE_LIMITS,
            "Obunani tasdiqlash uchun internetga ulaning".into(),
            Some(lease),
        );
    }
    let limits = lease.limits;
    (
        LicenseState::Active,
        limits,
        format!("{} faol", lease.plan_name),
        Some(lease),
    )
}

/// Obuna menejeri.
pub struct LicenseManager {
    path: PathBuf,
    trust: TrustStore,
    server: String,
    device_hash: String,
    device_name: String,
    http: reqwest::Client,
    stored: Mutex<Stored>,
}

fn load_trust() -> TrustStore {
    // Faqat debug build'da almashtirish mumkin (relizda — yo'q, aks holda soxta server ishlatilishi mumkin)
    #[cfg(debug_assertions)]
    if let Some(p) = std::env::var_os("MJFG_TRUST_FILE") {
        if let Ok(s) = std::fs::read_to_string(p) {
            if let Ok(t) = TrustStore::from_json(&s) {
                return t;
            }
        }
    }
    TrustStore::from_json(TRUST_JSON).unwrap_or_default()
}

impl LicenseManager {
    pub fn new(data_dir: &std::path::Path) -> Self {
        Self::with_trust(data_dir, load_trust())
    }

    /// Ishonchli kalitlar tashqaridan beriladi (testlar uchun ham qulay).
    pub fn with_trust(data_dir: &std::path::Path, trust: TrustStore) -> Self {
        let path = data_dir.join("license.json");
        let stored = std::fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let server = std::env::var("MJFG_LICENSE_SERVER")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_SERVER.to_string())
            .trim_end_matches('/')
            .to_string();
        Self {
            path,
            trust,
            server,
            device_hash: mjfg_license::device::device_hash(),
            device_name: mjfg_license::device::device_name(),
            http: reqwest::Client::builder()
                .timeout(Duration::from_secs(20))
                .user_agent(concat!("MJFastGetDM/", env!("CARGO_PKG_VERSION")))
                .build()
                .unwrap_or_default(),
            stored: Mutex::new(stored),
        }
    }

    fn save(&self, s: &Stored) {
        let tmp = self.path.with_extension("json.tmp");
        if let Ok(json) = serde_json::to_vec_pretty(s) {
            if std::fs::write(&tmp, json).is_ok() {
                let _ = std::fs::rename(&tmp, &self.path);
            }
        }
    }

    fn update(&self, f: impl FnOnce(&mut Stored)) {
        let snapshot = {
            let mut g = self.stored.lock().unwrap_or_else(|p| p.into_inner());
            f(&mut g);
            g.clone()
        };
        self.save(&snapshot);
    }

    /// Joriy holat.
    pub fn status(&self) -> LicenseStatus {
        let now = now_secs();
        let s = self.stored.lock().map(|g| g.clone()).unwrap_or_default();
        let (state, limits, mut message, lease) = evaluate(&s, &self.trust, &self.device_hash, now);
        if now > s.last_seen + 600 && now + CLOCK_SKEW >= s.last_seen {
            self.update(|x| x.last_seen = x.last_seen.max(now));
        }
        if !self.trust.is_configured() && !self.trust.offline_ready() {
            message = "Obuna tizimi sozlanmagan (config/license-trust.json bo'sh)".into();
        } else if let (Some(err), LicenseState::NeedsOnline) = (&s.last_error, state) {
            message = format!("{message}. Oxirgi xato: {err}");
        }
        // Oflayn kalitda mazmun kalitning o'zidan olinadi (lease yo'q)
        let offline = is_device_key_stored(&s);
        let dev_payload = s
            .key
            .as_deref()
            .filter(|_| offline)
            .and_then(|k| DeviceKey::verify(k, &self.trust).ok());
        let plan_name = match (&lease, &dev_payload) {
            (Some(l), _) => l.plan_name.clone(),
            (None, Some(p)) => offline_plan_name(p).into(),
            _ => "Bepul".into(),
        };
        let license_expires = match (&lease, &dev_payload) {
            (Some(l), _) => l.license_expires,
            (None, Some(p)) => p.expires_at,
            _ => 0,
        };
        let code = device_code(&self.device_hash);
        LicenseStatus {
            state,
            limits,
            plan_name,
            key_id: s.key_id.clone(),
            license_expires,
            lease_expires: lease.as_ref().map(|l| l.lease_expires).unwrap_or(0),
            device_id: self.device_hash[..12].to_string(),
            device_name: self.device_name.clone(),
            server: self.server.clone(),
            bot_url: BOT_URL.to_string(),
            message,
            trust_configured: self.trust.is_configured(),
            online_available: self.trust.is_configured(),
            bot_available: bot_configured(BOT_URL),
            last_check: s.last_check,
            offline,
            bot_start_url: bot_start_url(BOT_URL, &code).unwrap_or_default(),
            device_code: code,
        }
    }

    /// Amaldagi cheklovlar.
    pub fn limits(&self) -> Limits {
        self.status().limits
    }

    async fn post<B: Serialize>(
        &self,
        path: &str,
        body: &B,
    ) -> Result<Option<LeaseResponse>, (String, String)> {
        let resp = self
            .http
            .post(format!("{}{path}", self.server))
            .json(body)
            .send()
            .await
            .map_err(|e| {
                (
                    "network".to_string(),
                    format!("serverga ulanib bo'lmadi ({})", e.without_url()),
                )
            })?;
        let status = resp.status();
        if status == reqwest::StatusCode::NO_CONTENT {
            return Ok(None);
        }
        if status.is_success() {
            return resp
                .json::<LeaseResponse>()
                .await
                .map(Some)
                .map_err(|e| ("bad_response".into(), e.to_string()));
        }
        let err = resp.json::<ApiError>().await.unwrap_or(ApiError {
            code: "http".into(),
            message: format!("HTTP {}", status.as_u16()),
        });
        Err((err.code, err.message))
    }

    fn accept_lease(
        &self,
        key: Option<String>,
        key_id: String,
        lease: SignedLease,
    ) -> Result<(), String> {
        lease
            .verify(&self.trust, &self.device_hash)
            .map_err(|e| format!("server javobi tekshiruvdan o'tmadi: {e}"))?;
        self.update(|s| {
            if let Some(k) = key {
                s.key = Some(k);
            }
            s.key_id = Some(key_id);
            s.lease = Some(lease);
            s.revoked = false;
            s.last_error = None;
            s.last_check = now_secs();
        });
        Ok(())
    }

    /// Kalit turiga mos ishonchli kalit bormi: `MJFG2` uchun admin (issuer) kaliti,
    /// `MJFG1` uchun server kaliti. Faqat oflayn yig'ilgan dastur `MJFG1` ni aniq xabar bilan rad etadi.
    fn check_trust_for(&self, key: &str) -> Result<(), String> {
        if mjfg_license::devkey::is_device_key(key) {
            if self.trust.offline_ready() {
                Ok(())
            } else {
                Err(NOT_CONFIGURED.into())
            }
        } else if self.trust.is_configured() {
            Ok(())
        } else if self.trust.offline_ready() {
            Err("onlayn obuna bu versiyada mavjud emas: oflayn (MJFG2-…) kalit kiriting".into())
        } else {
            Err(NOT_CONFIGURED.into())
        }
    }

    /// Kalitni ushbu qurilmada faollashtiradi (serverga **real** ulanish).
    pub async fn activate(&self, key: &str) -> Result<LicenseStatus, String> {
        self.check_trust_for(key)?;
        if mjfg_license::devkey::is_device_key(key) {
            return self.activate_offline(key);
        }
        let canonical = LicenseKey::canonical(key).map_err(|_| {
            "kalit formati noto'g'ri (MJFG1-… yoki MJFG2-… bo'lishi kerak)".to_string()
        })?;
        let (payload, _, _) =
            LicenseKey::decode_unverified(&canonical).map_err(|e| e.to_string())?;
        let req = ActivateRequest {
            key: canonical.clone(),
            device_hash: self.device_hash.clone(),
            device_name: self.device_name.clone(),
            app_version: env!("CARGO_PKG_VERSION").into(),
        };
        match self.post("/api/v1/activate", &req).await {
            Ok(Some(r)) => {
                self.accept_lease(Some(canonical), payload.key_id, r.lease)?;
                info!("obuna faollashtirildi");
                Ok(self.status())
            }
            Ok(None) => Err("server bo'sh javob qaytardi".into()),
            Err((_, msg)) => Err(msg),
        }
    }

    /// Oflayn (`MJFG2`) kalitni faollashtiradi: **serverga ulanmaydi**. Imzo, qurilma va
    /// muddat shu yerning o'zida tekshiriladi.
    pub fn activate_offline(&self, key: &str) -> Result<LicenseStatus, String> {
        if !self.trust.offline_ready() {
            return Err(NOT_CONFIGURED.into());
        }
        let now = now_secs();
        let (canonical, p) = accept_device_key(&self.trust, &self.device_hash, key, now)?;
        self.update(|s| {
            s.key = Some(canonical);
            s.key_id = Some(p.key_id.clone());
            s.lease = None;
            s.revoked = false;
            s.last_error = None;
            s.last_check = now;
            s.last_seen = s.last_seen.max(now);
        });
        info!("oflayn obuna faollashtirildi");
        Ok(self.status())
    }

    /// Heartbeat: lease'ni yangilaydi. Tarmoq xatosida joriy lease saqlanadi.
    pub async fn refresh(&self) -> LicenseStatus {
        let (key, key_id) = {
            let s = self.stored.lock().map(|g| g.clone()).unwrap_or_default();
            (s.key, s.key_id)
        };
        let (Some(key), Some(key_id)) = (key, key_id) else {
            return self.status();
        };
        // Oflayn kalit serverga bog'lanmaydi: tekshirish mahalliy (status ichida)
        if mjfg_license::devkey::is_device_key(&key) {
            return self.status();
        }
        let req = ValidateRequest {
            key_id: key_id.clone(),
            device_hash: self.device_hash.clone(),
            app_version: env!("CARGO_PKG_VERSION").into(),
        };
        match self.post("/api/v1/validate", &req).await {
            Ok(Some(r)) => {
                if let Err(e) = self.accept_lease(None, key_id, r.lease) {
                    self.update(|s| s.last_error = Some(e));
                }
            }
            Ok(None) => {}
            Err((code, msg)) => match code.as_str() {
                "revoked" => self.update(|s| {
                    s.revoked = true;
                    s.lease = None;
                    s.last_error = Some(msg);
                    s.last_check = now_secs();
                }),
                // Admin qurilmani bo'shatgan yoki server bazasi yangilangan — qayta aktivatsiya
                "not_activated" | "not_found" => {
                    if let Err(e) = self.activate(&key).await {
                        self.update(|s| {
                            s.lease = None;
                            s.last_error = Some(e);
                        });
                    }
                }
                "expired" => self.update(|s| {
                    s.last_error = Some(msg);
                    s.last_check = now_secs();
                }),
                _ => {
                    warn!(error = %msg, "obunani tekshirib bo'lmadi (oflayn rejim)");
                    self.update(|s| s.last_error = Some(msg));
                }
            },
        }
        self.status()
    }

    /// Qurilmani bo'shatadi va kalitni o'chiradi.
    pub async fn deactivate(&self) -> LicenseStatus {
        let (key_id, offline) = self
            .stored
            .lock()
            .map(|g| (g.key_id.clone(), is_device_key_stored(&g)))
            .unwrap_or_default();
        // Oflayn kalitda serverda band qurilma yo'q: faqat mahalliy kalit o'chiriladi
        if let (Some(key_id), false) = (key_id, offline) {
            let _ = self
                .post(
                    "/api/v1/deactivate",
                    &DeactivateRequest {
                        key_id,
                        device_hash: self.device_hash.clone(),
                    },
                )
                .await;
        }
        self.update(|s| *s = Stored::default());
        self.status()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mjfg_license::plan::default_plans;
    use mjfg_license::{KeyPair, Lease};

    const DEV: &str = "dev-hash";

    fn setup(now: u64, lease_days: u64, license_expires: u64) -> (Stored, TrustStore) {
        let server = KeyPair::generate();
        let trust = TrustStore {
            issuer_keys: vec![],
            server_keys: vec![server.public()],
        };
        let lease = Lease {
            v: 1,
            key_id: "k".into(),
            device_hash: DEV.into(),
            user_id: 1,
            plan_id: 2,
            plan_name: "Pro".into(),
            limits: default_plans()[1].limits,
            license_expires,
            lease_expires: now + lease_days * 86_400,
            server_time: now,
        }
        .sign(&server)
        .unwrap();
        (
            Stored {
                key: Some("MJFG1-x".into()),
                key_id: Some("k".into()),
                lease: Some(lease),
                last_seen: now,
                ..Default::default()
            },
            trust,
        )
    }

    #[test]
    fn no_key_means_free_limits() {
        let (st, lim, _, _) = evaluate(&Stored::default(), &TrustStore::default(), DEV, 1);
        assert_eq!((st, lim), (LicenseState::Free, FREE_LIMITS));
    }

    #[test]
    fn valid_lease_gives_plan_limits() {
        let now = 1_800_000_000;
        let (s, t) = setup(now, 7, 0);
        let (st, lim, _, _) = evaluate(&s, &t, DEV, now + 86_400);
        assert_eq!(st, LicenseState::Active);
        assert_eq!(lim.max_connections, 32);
    }

    #[test]
    fn lease_expiry_requires_online_and_license_expiry_is_reported() {
        let now = 1_800_000_000;
        let (s, t) = setup(now, 7, 0);
        assert_eq!(
            evaluate(&s, &t, DEV, now + 8 * 86_400).0,
            LicenseState::NeedsOnline
        );
        let (s2, t2) = setup(now, 7, now + 86_400);
        assert_eq!(
            evaluate(&s2, &t2, DEV, now + 2 * 86_400).0,
            LicenseState::Expired
        );
    }

    #[test]
    fn copied_license_file_does_not_work_on_another_device() {
        let now = 1_800_000_000;
        let (s, t) = setup(now, 7, 0);
        let (st, lim, _, _) = evaluate(&s, &t, "other-device", now);
        assert_eq!((st, lim), (LicenseState::NeedsOnline, FREE_LIMITS));
    }

    #[test]
    fn clock_rollback_is_detected() {
        let now = 1_800_000_000;
        let (mut s, t) = setup(now, 7, 0);
        s.last_seen = now + 5 * 86_400; // foydalanuvchi oldin kelajakda ishlagan, endi soatni orqaga surgan
        assert_eq!(
            evaluate(&s, &t, DEV, now + 86_400).0,
            LicenseState::NeedsOnline
        );
    }

    #[test]
    fn revoked_flag_wins() {
        let now = 1_800_000_000;
        let (mut s, t) = setup(now, 7, 0);
        s.revoked = true;
        assert_eq!(evaluate(&s, &t, DEV, now).0, LicenseState::Revoked);
    }

    #[test]
    fn untrusted_server_lease_is_ignored() {
        let now = 1_800_000_000;
        let (s, _) = setup(now, 7, 0);
        let other = TrustStore {
            issuer_keys: vec![],
            server_keys: vec![KeyPair::generate().public()],
        };
        assert_eq!(evaluate(&s, &other, DEV, now).0, LicenseState::NeedsOnline);
    }

    // ───────── oflayn (qurilmaga bog'langan) kalit ─────────
    use mjfg_license::Issuer;

    const HASH_ME: &str = "1db1b91c22aa0f3d5e6f708192a3b4c5";
    const HASH_OTHER: &str = "ffffffffffffffff5e6f708192a3b4c5";

    fn offline(now: u64, expires_at: u64, issuer: &KeyPair) -> (Stored, TrustStore, String) {
        let trust = TrustStore {
            issuer_keys: vec![issuer.public()],
            server_keys: vec![KeyPair::generate().public()],
        };
        let key = DevicePayload::new(
            Issuer::Admin,
            9,
            13,
            now,
            expires_at,
            default_plans()[2].limits,
            DeviceId::from_hash(HASH_ME).unwrap(),
        )
        .sign(issuer)
        .unwrap()
        .0;
        (
            Stored {
                key: Some(key.clone()),
                key_id: Some("k".into()),
                last_seen: now,
                ..Default::default()
            },
            trust,
            key,
        )
    }

    #[test]
    fn offline_key_is_active_on_its_own_device_without_lease_or_server() {
        let now = 1_800_000_000;
        let a = KeyPair::generate();
        let (s, t, _) = offline(now, now + 30 * 86_400, &a);
        assert!(s.lease.is_none());
        let (st, lim, msg, lease) = evaluate(&s, &t, HASH_ME, now + 86_400);
        assert_eq!(st, LicenseState::Active, "{msg}");
        assert_eq!(lim.max_connections, 32);
        assert!(lease.is_none());
        // lease muddati yo'q: oylar o'tsa ham (muddat ichida) internet so'ralmaydi
        assert_eq!(
            evaluate(&s, &t, HASH_ME, now + 29 * 86_400).0,
            LicenseState::Active
        );
    }

    #[test]
    fn offline_key_does_not_work_on_another_device() {
        let now = 1_800_000_000;
        let a = KeyPair::generate();
        let (s, t, _) = offline(now, 0, &a);
        let (st, lim, msg, _) = evaluate(&s, &t, HASH_OTHER, now);
        assert_eq!((st, lim), (LicenseState::Invalid, FREE_LIMITS));
        assert!(msg.contains("boshqa kompyuter"), "{msg}");
    }

    #[test]
    fn offline_key_expiry_is_reported_with_the_date() {
        let now = 1_800_000_000;
        let a = KeyPair::generate();
        let exp = now + 86_400;
        let (s, t, _) = offline(now, exp, &a);
        assert_eq!(evaluate(&s, &t, HASH_ME, exp - 1).0, LicenseState::Active);
        let (st, lim, _, _) = evaluate(&s, &t, HASH_ME, exp + 1);
        assert_eq!((st, lim), (LicenseState::Expired, FREE_LIMITS));
    }

    #[test]
    fn untrusted_or_tampered_offline_key_is_invalid() {
        let now = 1_800_000_000;
        let a = KeyPair::generate();
        let (s, _, _) = offline(now, 0, &a);
        let other = TrustStore {
            issuer_keys: vec![KeyPair::generate().public()],
            server_keys: vec![KeyPair::generate().public()],
        };
        assert_eq!(evaluate(&s, &other, HASH_ME, now).0, LicenseState::Invalid);
        let (mut s2, t2, key) = offline(now, 0, &a);
        let mut chars: Vec<char> = key.chars().collect();
        chars[10] = if chars[10] == 'A' { 'B' } else { 'A' };
        s2.key = Some(chars.into_iter().collect());
        assert_eq!(evaluate(&s2, &t2, HASH_ME, now).0, LicenseState::Invalid);
    }

    #[test]
    fn clock_rollback_blocks_timed_offline_keys_but_not_lifetime() {
        let now = 1_800_000_000;
        let a = KeyPair::generate();
        let (mut timed, t, _) = offline(now, now + 90 * 86_400, &a);
        timed.last_seen = now + 5 * 86_400;
        let (st, lim, msg, _) = evaluate(&timed, &t, HASH_ME, now + 86_400);
        assert_eq!((st, lim), (LicenseState::Invalid, FREE_LIMITS));
        assert!(msg.contains("soat"), "{msg}");
        let (mut life, t2, _) = offline(now, 0, &a);
        life.last_seen = now + 5 * 86_400;
        assert_eq!(evaluate(&life, &t2, HASH_ME, now).0, LicenseState::Active);
    }

    #[test]
    fn accepting_a_device_key_checks_signature_device_and_expiry() {
        let now = 1_800_000_000;
        let a = KeyPair::generate();
        let (_, t, key) = offline(now, now + 100, &a);
        let ok = accept_device_key(&t, HASH_ME, &key.to_lowercase().replace('-', " "), now);
        let (canonical, p) = ok.unwrap();
        assert_eq!(canonical, key);
        assert_eq!(p.user_id, 9);
        let wrong = accept_device_key(&t, HASH_OTHER, &key, now).unwrap_err();
        assert!(
            wrong.contains("boshqa kompyuter") && wrong.contains("MJ-"),
            "{wrong}"
        );
        let old = accept_device_key(&t, HASH_ME, &key, now + 101).unwrap_err();
        assert!(old.contains("muddati tugagan"), "{old}");
        let forged = accept_device_key(&TrustStore::default(), HASH_ME, &key, now).unwrap_err();
        assert!(forged.contains("sozlanmagan"), "{forged}");
        assert!(accept_device_key(&t, HASH_ME, "MJFG2-AAAA", now).is_err());
    }

    #[test]
    fn device_code_and_bot_link_are_built_from_the_device_hash() {
        let code = device_code(HASH_ME);
        assert!(code.starts_with("MJ-1DB1-B91C-22AA-0F3D-"), "{code}");
        assert_eq!(
            DeviceId::parse(&code).unwrap(),
            DeviceId::from_hash(HASH_ME).unwrap()
        );
        let url = bot_start_url("https://t.me/MJ_FAS_GET_DM_bot", &code).unwrap();
        assert!(
            url.starts_with("https://t.me/MJ_FAS_GET_DM_bot?start=d_"),
            "{url}"
        );
        let payload = url.split("start=d_").nth(1).unwrap();
        assert!(payload.chars().all(|c| c.is_ascii_alphanumeric()), "{url}");
        assert_eq!(
            DeviceId::parse(payload).unwrap(),
            DeviceId::from_hash(HASH_ME).unwrap()
        );
        // bot nomi aniqlanmagan bo'lsa havola yasalmaydi
        assert_eq!(bot_start_url("https://t.me/", &code), None);
        assert_eq!(bot_start_url("", &code), None);
    }

    #[test]
    fn manager_reports_offline_status_without_network() {
        let now = now_secs();
        let a = KeyPair::generate();
        let dev = mjfg_license::device::device_hash();
        let trust = TrustStore {
            issuer_keys: vec![a.public()],
            server_keys: vec![KeyPair::generate().public()],
        };
        let key = DevicePayload::new(
            Issuer::Admin,
            9,
            14,
            now,
            0,
            default_plans()[2].limits,
            DeviceId::from_hash(&dev).unwrap(),
        )
        .sign(&a)
        .unwrap()
        .0;
        let dir = std::env::temp_dir().join(format!(
            "mjfg-lic-{}",
            mjfg_license::random_bytes::<4>()
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let m = LicenseManager::with_trust(&dir, trust);
        let st = m.activate_offline(&key).unwrap();
        assert_eq!(st.state, LicenseState::Active, "{}", st.message);
        assert!(st.offline);
        assert_eq!(st.license_expires, 0);
        assert_eq!(st.lease_expires, 0);
        assert_eq!(st.device_code, device_code(&dev));
        assert!(st.plan_name.starts_with("Oflayn"), "{}", st.plan_name);
        // qayta ochilganda ham saqlangan (fayldan)
        let m2 = LicenseManager::with_trust(&dir, m.trust.clone());
        assert_eq!(m2.status().state, LicenseState::Active);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn trust_issuer_only(issuer: &KeyPair) -> TrustStore {
        TrustStore {
            issuer_keys: vec![issuer.public()],
            server_keys: vec![],
        }
    }

    fn temp_dir() -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "mjfg-lic-{}",
            mjfg_license::random_bytes::<4>()
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn own_device_key(issuer: &KeyPair, now: u64) -> String {
        DevicePayload::new(
            Issuer::Admin,
            9,
            12,
            now,
            now + 90 * 86_400,
            default_plans()[2].limits,
            DeviceId::from_hash(&mjfg_license::device::device_hash()).unwrap(),
        )
        .sign(issuer)
        .unwrap()
        .0
    }

    #[test]
    fn offline_only_build_activates_offline_key_without_server_key() {
        let now = now_secs();
        let a = KeyPair::generate();
        let key = own_device_key(&a, now);
        let dir = temp_dir();
        let m = LicenseManager::with_trust(&dir, trust_issuer_only(&a));
        let st = m.activate_offline(&key).unwrap();
        assert_eq!(st.state, LicenseState::Active, "{}", st.message);
        assert!(st.offline);
        assert!(!st.message.contains("sozlanmagan"), "{}", st.message);
        assert!(!st.online_available);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn offline_only_build_without_key_shows_no_misconfiguration_warning() {
        let a = KeyPair::generate();
        let dir = temp_dir();
        let st = LicenseManager::with_trust(&dir, trust_issuer_only(&a)).status();
        assert_eq!(st.state, LicenseState::Free);
        assert!(!st.message.contains("sozlanmagan"), "{}", st.message);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn build_without_any_key_stays_unconfigured() {
        let dir = temp_dir();
        let m = LicenseManager::with_trust(&dir, TrustStore::default());
        assert!(m.status().message.contains("sozlanmagan"));
        let a = KeyPair::generate();
        let key = own_device_key(&a, now_secs());
        assert!(m
            .activate_offline(&key)
            .unwrap_err()
            .contains("sozlanmagan"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn online_key_is_refused_clearly_in_offline_only_build() {
        let a = KeyPair::generate();
        let dir = temp_dir();
        let m = LicenseManager::with_trust(&dir, trust_issuer_only(&a));
        let err = m.check_trust_for("MJFG1-AAAA").unwrap_err();
        assert!(err.contains("oflayn") || err.contains("MJFG2"), "{err}");
        assert!(m.check_trust_for("MJFG2-AAAA").is_ok());
        let full = LicenseManager::with_trust(
            &dir,
            TrustStore {
                issuer_keys: vec![],
                server_keys: vec![a.public()],
            },
        );
        assert!(full.check_trust_for("MJFG1-AAAA").is_ok());
        assert!(full.check_trust_for("MJFG2-AAAA").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bot_is_available_only_when_a_bot_name_is_known() {
        assert!(!bot_configured("https://t.me/"));
        assert!(!bot_configured(""));
        assert!(bot_configured("https://t.me/MJ_FAS_GET_DM_bot"));
    }
}
