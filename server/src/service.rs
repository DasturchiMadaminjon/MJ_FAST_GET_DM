//! Biznes mantiq: aktivatsiya, heartbeat, kalit chiqarish, bekor qilish.
//! HTTP va Telegram bot **shu qatlam** orqali ishlaydi (bir xil qoidalar).

use std::sync::Arc;

use mjfg_license::api::{codes, ImportKey, ImportKeysResponse, KeyRecord, Stats};
use mjfg_license::{
    now_secs, Issuer, KeyPair, Lease, LicenseError, LicenseKey, LicensePayload, PlanTemplate,
    SignedLease, TrustStore,
};
use thiserror::Error;
use tracing::info;

use crate::db::Db;

/// Xizmat xatolari (har biri API kodiga mos).
#[derive(Debug, Error, PartialEq, Eq)]
pub enum ServiceError {
    #[error("kalit noto'g'ri yoki soxta")]
    BadKey,
    #[error("obuna muddati tugagan")]
    Expired,
    #[error("kalit bekor qilingan{0}")]
    Revoked(String),
    #[error("qurilmalar limiti tugagan (maksimal {0} ta). Eski qurilmani o'chiring yoki adminga murojaat qiling")]
    DeviceLimit(u8),
    #[error("bu qurilma aktivatsiya qilinmagan")]
    NotActivated,
    #[error("topilmadi")]
    NotFound,
    #[error("{0}")]
    BadRequest(String),
    #[error("ichki xato: {0}")]
    Internal(String),
}

impl ServiceError {
    /// API kodi.
    pub fn code(&self) -> &'static str {
        match self {
            Self::BadKey => codes::BAD_KEY,
            Self::Expired => codes::EXPIRED,
            Self::Revoked(_) => codes::REVOKED,
            Self::DeviceLimit(_) => codes::DEVICE_LIMIT,
            Self::NotActivated => codes::NOT_ACTIVATED,
            Self::NotFound => codes::NOT_FOUND,
            Self::BadRequest(_) => codes::BAD_REQUEST,
            Self::Internal(_) => codes::INTERNAL,
        }
    }
}

impl From<rusqlite::Error> for ServiceError {
    fn from(e: rusqlite::Error) -> Self {
        Self::Internal(e.to_string())
    }
}

impl From<LicenseError> for ServiceError {
    fn from(e: LicenseError) -> Self {
        match e {
            LicenseError::Expired => Self::Expired,
            LicenseError::Revoked => Self::Revoked(String::new()),
            LicenseError::Internal(m) => Self::Internal(m),
            _ => Self::BadKey,
        }
    }
}

pub type SvcResult<T> = Result<T, ServiceError>;

/// Litsenziya xizmati.
pub struct LicenseService {
    pub db: Arc<Db>,
    server_key: KeyPair,
    trust: TrustStore,
    lease_secs: u64,
}

fn valid_hash(s: &str) -> bool {
    (16..=64).contains(&s.len()) && s.chars().all(|c| c.is_ascii_hexdigit())
}

fn valid_key_id(s: &str) -> bool {
    s.len() == 16 && s.chars().all(|c| c.is_ascii_hexdigit())
}

fn clip(s: &str, n: usize) -> String {
    s.chars().filter(|c| !c.is_control()).take(n).collect()
}

impl LicenseService {
    /// `issuer_pubkeys` — admin panel ochiq kalitlari (base64).
    pub fn new(
        db: Arc<Db>,
        server_key: KeyPair,
        issuer_pubkeys: &[String],
        lease_days: u64,
    ) -> SvcResult<Self> {
        let mut trust = TrustStore::from_config(&mjfg_license::trust::TrustConfig {
            issuer_public_keys: issuer_pubkeys.to_vec(),
            server_public_keys: vec![],
        })
        .map_err(|e| ServiceError::Internal(e.to_string()))?;
        trust.server_keys.push(server_key.public());
        Ok(Self {
            db,
            server_key,
            trust,
            lease_secs: lease_days * 86_400,
        })
    }

    /// Server ochiq kaliti (mijozga joylanadi).
    pub fn server_public_b64(&self) -> String {
        self.server_key.public_b64()
    }

    /// Mijoz uchun to'liq trust konfiguratsiyasi.
    pub fn trust_config(&self) -> mjfg_license::trust::TrustConfig {
        self.trust.to_config()
    }

    fn make_lease(&self, rec: &KeyRecord, device_hash: &str) -> SvcResult<SignedLease> {
        let now = now_secs();
        let mut lease_expires = now + self.lease_secs;
        if rec.expires_at != 0 {
            lease_expires = lease_expires.min(rec.expires_at);
        }
        Lease {
            v: 1,
            key_id: rec.key_id.clone(),
            device_hash: device_hash.to_string(),
            user_id: rec.user_id,
            plan_id: rec.plan_id,
            plan_name: rec.plan_name.clone(),
            limits: rec.limits,
            license_expires: rec.expires_at,
            lease_expires,
            server_time: now,
        }
        .sign(&self.server_key)
        .map_err(Into::into)
    }

    fn record_from_payload(
        &self,
        key: &str,
        p: &LicensePayload,
        note: &str,
        plan_name: &str,
        via: &str,
    ) -> KeyRecord {
        let plan_name = if plan_name.is_empty() {
            self.db
                .plan_by_id(p.plan_id)
                .ok()
                .flatten()
                .map(|pl| pl.name)
                .unwrap_or_else(|| format!("Tarif #{}", p.plan_id))
        } else {
            plan_name.to_string()
        };
        KeyRecord {
            key_id: p.key_id.clone(),
            key: key.to_string(),
            issuer: match p.issuer {
                Issuer::Admin => "admin".into(),
                Issuer::Server => "server".into(),
            },
            user_id: p.user_id,
            plan_id: p.plan_id,
            plan_name,
            issued_at: p.issued_at,
            expires_at: p.expires_at,
            limits: p.limits,
            revoked: false,
            revoke_reason: None,
            note: clip(note, 200),
            created_via: via.into(),
            devices: vec![],
        }
    }

    fn check_usable(rec: &KeyRecord) -> SvcResult<()> {
        if rec.revoked {
            let reason = rec
                .revoke_reason
                .as_deref()
                .filter(|r| !r.is_empty())
                .map(|r| format!(": {r}"));
            return Err(ServiceError::Revoked(reason.unwrap_or_default()));
        }
        if rec.expires_at != 0 && now_secs() >= rec.expires_at {
            return Err(ServiceError::Expired);
        }
        Ok(())
    }

    /// Kalitni qurilmaga bog'laydi va lease qaytaradi.
    pub fn activate(
        &self,
        key: &str,
        device_hash: &str,
        device_name: &str,
        app_version: &str,
        ip: &str,
    ) -> SvcResult<SignedLease> {
        if !valid_hash(device_hash) {
            return Err(ServiceError::BadRequest("qurilma ID noto'g'ri".into()));
        }
        let payload = LicenseKey::verify(key, &self.trust).map_err(|_| ServiceError::BadKey)?;
        let canonical = LicenseKey::canonical(key).map_err(|_| ServiceError::BadKey)?;
        // Oflayn chiqarilgan kalit birinchi aktivatsiyada avtomatik ro'yxatga olinadi
        if self.db.get_key(&payload.key_id)?.is_none() {
            let rec = self.record_from_payload(&canonical, &payload, "", "", "activation");
            self.db.insert_key(&rec)?;
            self.db.audit("client", "key_registered", &payload.key_id);
        }
        let rec = self
            .db
            .get_key(&payload.key_id)?
            .ok_or(ServiceError::NotFound)?;
        Self::check_usable(&rec)?;
        let ok = self.db.register_device(
            &rec.key_id,
            device_hash,
            &clip(device_name, 64),
            &clip(app_version, 32),
            ip,
            rec.limits.max_devices.max(1),
        )?;
        if !ok {
            return Err(ServiceError::DeviceLimit(rec.limits.max_devices));
        }
        info!(key_id = %rec.key_id, device = %&device_hash[..8], "aktivatsiya");
        self.make_lease(&rec, device_hash)
    }

    /// Heartbeat: lease'ni yangilaydi.
    pub fn validate(
        &self,
        key_id: &str,
        device_hash: &str,
        app_version: &str,
        ip: &str,
    ) -> SvcResult<SignedLease> {
        if !valid_key_id(key_id) || !valid_hash(device_hash) {
            return Err(ServiceError::BadRequest("noto'g'ri so'rov".into()));
        }
        let rec = self.db.get_key(key_id)?.ok_or(ServiceError::NotFound)?;
        Self::check_usable(&rec)?;
        if !self
            .db
            .touch_device(key_id, device_hash, &clip(app_version, 32), ip)?
        {
            return Err(ServiceError::NotActivated);
        }
        self.make_lease(&rec, device_hash)
    }

    /// Qurilmani bo'shatadi.
    pub fn deactivate(&self, key_id: &str, device_hash: &str) -> SvcResult<()> {
        if !self.db.remove_device(key_id, device_hash)? {
            return Err(ServiceError::NotActivated);
        }
        Ok(())
    }

    /// Server kaliti bilan yangi kalit chiqaradi (bot va admin API).
    pub fn issue(
        &self,
        user_id: u64,
        plan_code: &str,
        days: Option<u32>,
        note: &str,
        via: &str,
    ) -> SvcResult<KeyRecord> {
        let plan: PlanTemplate = self
            .db
            .plan_by_code(plan_code)?
            .ok_or_else(|| ServiceError::BadRequest(format!("tarif topilmadi: {plan_code}")))?;
        let now = now_secs();
        let payload = LicensePayload::new(
            Issuer::Server,
            user_id,
            plan.id,
            now,
            plan.expires_at(now, days),
            plan.limits,
        );
        let key = payload.sign(&self.server_key)?;
        let rec = self.record_from_payload(&key.0, &payload, note, &plan.name, via);
        self.db.insert_key(&rec)?;
        self.db.audit(
            via,
            "key_issued",
            &format!("{} user={} plan={}", rec.key_id, user_id, plan.code),
        );
        Ok(rec)
    }

    /// Oflayn admin paneldan kelgan kalitlarni import qiladi (imzo tekshiriladi).
    pub fn import(&self, keys: &[ImportKey]) -> SvcResult<ImportKeysResponse> {
        let mut resp = ImportKeysResponse::default();
        for k in keys.iter().take(10_000) {
            match LicenseKey::verify(&k.key, &self.trust) {
                Ok(p) => {
                    let canonical = LicenseKey::canonical(&k.key).unwrap_or_else(|_| k.key.clone());
                    let rec = self.record_from_payload(
                        &canonical,
                        &p,
                        &k.note,
                        &k.plan_name,
                        "admin_import",
                    );
                    if self.db.insert_key(&rec)? {
                        resp.imported += 1;
                    } else {
                        resp.skipped += 1;
                    }
                }
                Err(e) => resp.errors.push(format!(
                    "{}…: {e}",
                    k.key.chars().take(20).collect::<String>()
                )),
            }
        }
        self.db
            .audit("admin", "keys_imported", &format!("{resp:?}"));
        Ok(resp)
    }

    pub fn revoke(&self, key_id: &str, reason: &str, actor: &str) -> SvcResult<()> {
        if !self
            .db
            .set_revoked(key_id, true, Some(&clip(reason, 200)))?
        {
            return Err(ServiceError::NotFound);
        }
        self.db
            .audit(actor, "key_revoked", &format!("{key_id} {reason}"));
        Ok(())
    }

    pub fn unrevoke(&self, key_id: &str, actor: &str) -> SvcResult<()> {
        if !self.db.set_revoked(key_id, false, None)? {
            return Err(ServiceError::NotFound);
        }
        self.db.audit(actor, "key_unrevoked", key_id);
        Ok(())
    }

    pub fn reset_devices(&self, key_id: &str, actor: &str) -> SvcResult<usize> {
        if self.db.get_key(key_id)?.is_none() {
            return Err(ServiceError::NotFound);
        }
        let n = self.db.remove_all_devices(key_id)?;
        self.db.audit(actor, "devices_reset", key_id);
        Ok(n)
    }

    pub fn key(&self, key_id: &str) -> SvcResult<KeyRecord> {
        self.db.get_key(key_id)?.ok_or(ServiceError::NotFound)
    }

    pub fn keys(&self, user_id: Option<u64>) -> SvcResult<Vec<KeyRecord>> {
        Ok(self.db.list_keys(user_id)?)
    }

    pub fn stats(&self) -> SvcResult<Stats> {
        Ok(self.db.stats()?)
    }

    pub fn plans(&self) -> SvcResult<Vec<PlanTemplate>> {
        Ok(self.db.list_plans()?)
    }

    pub fn save_plans(&self, plans: &[PlanTemplate]) -> SvcResult<()> {
        for p in plans {
            if p.id == 0 || !PlanTemplate::valid_code(&p.code) || p.limits.max_devices == 0 {
                return Err(ServiceError::BadRequest(format!(
                    "tarif noto'g'ri: {}",
                    p.code
                )));
            }
        }
        for p in plans {
            self.db.upsert_plan(p)?;
        }
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use mjfg_license::plan::default_plans;

    pub(crate) struct Fixture {
        pub svc: LicenseService,
        pub admin: KeyPair,
    }

    pub(crate) fn fixture() -> Fixture {
        let admin = KeyPair::generate();
        let db = Arc::new(Db::open_in_memory().unwrap());
        let svc = LicenseService::new(db, KeyPair::generate(), &[admin.public_b64()], 7).unwrap();
        Fixture { svc, admin }
    }

    pub(crate) fn admin_key(f: &Fixture, devices: u8, expires_in: i64) -> String {
        let mut limits = default_plans()[1].limits;
        limits.max_devices = devices;
        let now = now_secs();
        let exp = if expires_in == 0 {
            0
        } else {
            (now as i64 + expires_in) as u64
        };
        LicensePayload::new(Issuer::Admin, 42, 2, now, exp, limits)
            .sign(&f.admin)
            .unwrap()
            .0
    }

    const DEV1: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const DEV2: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

    #[test]
    fn offline_admin_key_activates_and_lease_is_bound_to_device() {
        let f = fixture();
        let key = admin_key(&f, 1, 86_400 * 30);
        let lease = f
            .svc
            .activate(&key, DEV1, "PC", "0.2.0", "1.1.1.1")
            .unwrap();
        let trust = TrustStore::from_config(&f.svc.trust_config()).unwrap();
        let l = lease.verify(&trust, DEV1).unwrap();
        assert_eq!(l.user_id, 42);
        assert!(l.lease_expires <= now_secs() + 7 * 86_400);
        assert!(lease.verify(&trust, DEV2).is_err());
        // kalit avtomatik ro'yxatga olindi
        assert_eq!(f.svc.keys(None).unwrap().len(), 1);
    }

    #[test]
    fn device_limit_is_enforced_but_same_device_can_reactivate() {
        let f = fixture();
        let key = admin_key(&f, 1, 0);
        f.svc.activate(&key, DEV1, "PC1", "1", "ip").unwrap();
        f.svc.activate(&key, DEV1, "PC1", "1", "ip").unwrap();
        assert_eq!(
            f.svc.activate(&key, DEV2, "PC2", "1", "ip"),
            Err(ServiceError::DeviceLimit(1))
        );
        // qurilmani bo'shatgandan keyin ikkinchisi ishlaydi
        let kid = LicenseKey::verify(&key, &f.svc.trust).unwrap().key_id;
        f.svc.deactivate(&kid, DEV1).unwrap();
        assert!(f.svc.activate(&key, DEV2, "PC2", "1", "ip").is_ok());
    }

    #[test]
    fn revoked_and_expired_keys_are_refused() {
        let f = fixture();
        let key = admin_key(&f, 2, 0);
        f.svc.activate(&key, DEV1, "PC", "1", "ip").unwrap();
        let kid = LicenseKey::verify(&key, &f.svc.trust).unwrap().key_id;
        f.svc.revoke(&kid, "to'lov qaytarildi", "test").unwrap();
        assert!(matches!(
            f.svc.validate(&kid, DEV1, "1", "ip"),
            Err(ServiceError::Revoked(_))
        ));
        assert!(matches!(
            f.svc.activate(&key, DEV2, "PC", "1", "ip"),
            Err(ServiceError::Revoked(_))
        ));
        f.svc.unrevoke(&kid, "test").unwrap();
        assert!(f.svc.validate(&kid, DEV1, "1", "ip").is_ok());

        let old = admin_key(&f, 1, -10);
        assert_eq!(
            f.svc.activate(&old, DEV1, "PC", "1", "ip"),
            Err(ServiceError::Expired)
        );
    }

    #[test]
    fn forged_or_garbage_keys_are_bad_key() {
        let f = fixture();
        let evil = KeyPair::generate();
        let forged = LicensePayload::new(
            Issuer::Admin,
            1,
            4,
            now_secs(),
            0,
            default_plans()[3].limits,
        )
        .sign(&evil)
        .unwrap();
        assert_eq!(
            f.svc.activate(&forged.0, DEV1, "PC", "1", "ip"),
            Err(ServiceError::BadKey)
        );
        assert_eq!(
            f.svc.activate("MJFG1-XXXX", DEV1, "PC", "1", "ip"),
            Err(ServiceError::BadKey)
        );
        assert!(matches!(
            f.svc.activate("x", "zz", "PC", "1", "ip"),
            Err(ServiceError::BadRequest(_))
        ));
    }

    #[test]
    fn validate_requires_prior_activation() {
        let f = fixture();
        let rec = f.svc.issue(7, "pro_month", None, "", "test").unwrap();
        assert_eq!(
            f.svc.validate(&rec.key_id, DEV1, "1", "ip"),
            Err(ServiceError::NotActivated)
        );
        assert_eq!(
            f.svc.validate("0000000000000000", DEV1, "1", "ip"),
            Err(ServiceError::NotFound)
        );
    }

    #[test]
    fn issued_key_matches_plan_and_lease_never_outlives_license() {
        let f = fixture();
        let rec = f.svc.issue(99, "trial", Some(2), "bot", "test").unwrap();
        assert_eq!(rec.plan_id, 1);
        assert!(rec.expires_at > now_secs() && rec.expires_at <= now_secs() + 2 * 86_400);
        let lease = f.svc.activate(&rec.key, DEV1, "PC", "1", "ip").unwrap();
        let trust = TrustStore::from_config(&f.svc.trust_config()).unwrap();
        assert_eq!(
            lease.verify(&trust, DEV1).unwrap().lease_expires,
            rec.expires_at
        );
        assert!(f.svc.issue(1, "no_such_plan", None, "", "t").is_err());
    }

    #[test]
    fn import_verifies_signatures_and_skips_duplicates() {
        let f = fixture();
        let good = admin_key(&f, 1, 0);
        let bad = LicensePayload::new(
            Issuer::Admin,
            1,
            1,
            now_secs(),
            0,
            default_plans()[0].limits,
        )
        .sign(&KeyPair::generate())
        .unwrap()
        .0;
        let ik = |k: &str| ImportKey {
            key: k.into(),
            note: "Ali".into(),
            plan_name: String::new(),
        };
        let r = f.svc.import(&[ik(&good), ik(&good), ik(&bad)]).unwrap();
        assert_eq!((r.imported, r.skipped, r.errors.len()), (1, 1, 1));
        assert_eq!(f.svc.keys(Some(42)).unwrap()[0].note, "Ali");
    }

    #[test]
    fn save_plans_validates() {
        let f = fixture();
        let mut p = default_plans()[0].clone();
        p.code = "Bad Code".into();
        assert!(f.svc.save_plans(&[p]).is_err());
        let mut p2 = default_plans()[0].clone();
        p2.price = "0".into();
        f.svc.save_plans(&[p2]).unwrap();
        assert_eq!(f.svc.plans().unwrap()[0].price, "0");
    }
}
