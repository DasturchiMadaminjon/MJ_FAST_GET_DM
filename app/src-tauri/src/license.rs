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
use mjfg_license::{now_secs, LicenseKey, Limits, SignedLease, TrustStore};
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
    pub last_check: u64,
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
            trust: load_trust(),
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
        if !self.trust.is_configured() {
            message = "Obuna tizimi sozlanmagan (config/license-trust.json bo'sh)".into();
        } else if let (Some(err), LicenseState::NeedsOnline) = (&s.last_error, state) {
            message = format!("{message}. Oxirgi xato: {err}");
        }
        LicenseStatus {
            state,
            limits,
            plan_name: lease
                .as_ref()
                .map(|l| l.plan_name.clone())
                .unwrap_or_else(|| "Bepul".into()),
            key_id: s.key_id.clone(),
            license_expires: lease.as_ref().map(|l| l.license_expires).unwrap_or(0),
            lease_expires: lease.as_ref().map(|l| l.lease_expires).unwrap_or(0),
            device_id: self.device_hash[..12].to_string(),
            device_name: self.device_name.clone(),
            server: self.server.clone(),
            bot_url: BOT_URL.to_string(),
            message,
            trust_configured: self.trust.is_configured(),
            last_check: s.last_check,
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

    /// Kalitni ushbu qurilmada faollashtiradi (serverga **real** ulanish).
    pub async fn activate(&self, key: &str) -> Result<LicenseStatus, String> {
        if !self.trust.is_configured() {
            return Err("obuna tizimi sozlanmagan: dastur ishonchli kalitlarsiz yig'ilgan".into());
        }
        let canonical = LicenseKey::canonical(key)
            .map_err(|_| "kalit formati noto'g'ri (MJFG1-… bo'lishi kerak)".to_string())?;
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

    /// Heartbeat: lease'ni yangilaydi. Tarmoq xatosida joriy lease saqlanadi.
    pub async fn refresh(&self) -> LicenseStatus {
        let (key, key_id) = {
            let s = self.stored.lock().map(|g| g.clone()).unwrap_or_default();
            (s.key, s.key_id)
        };
        let (Some(key), Some(key_id)) = (key, key_id) else {
            return self.status();
        };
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
        let key_id = self.stored.lock().ok().and_then(|g| g.key_id.clone());
        if let Some(key_id) = key_id {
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
}
