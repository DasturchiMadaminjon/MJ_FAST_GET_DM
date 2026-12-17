//! Biznes mantiq: aktivatsiya, heartbeat, kalit chiqarish, bekor qilish.
//! HTTP va Telegram bot **shu qatlam** orqali ishlaydi (bir xil qoidalar).

use std::sync::Arc;

use mjfg_license::api::{codes, ImportKey, ImportKeysResponse, KeyRecord, OrderView, Stats};
use mjfg_license::{
    now_secs, Binding, DeviceId, DeviceKey, DevicePayload, Issuer, KeyPair, Lease, LicenseError,
    LicenseKey, LicensePayload, PlanTemplate, SignedLease, TrustStore,
};
use thiserror::Error;
use tracing::info;

use crate::db::{Db, Order};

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

/// Buyurtma qarorining natijasi.
#[derive(Debug)]
pub struct OrderDecision {
    pub order: Order,
    /// Tasdiqlanganda chiqarilgan kalit.
    pub key: Option<KeyRecord>,
}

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

    /// Maxfiy ma'lumotni bazada shifrlash uchun parol: server shaxsiy kalitidan va
    /// maqsad nomidan hosil bo'ladi (`vault` Argon2id + ChaCha20-Poly1305).
    /// Baza nusxasi yolg'iz o'zi (kalit fayli yo'q) ochilmaydi.
    pub fn secret_password(&self, purpose: &str) -> String {
        format!("MJFG-SECRET-v1|{purpose}|{}", self.server_key.seed_b64())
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
            device_id: mjfg_license::devkey::device_id_of(key).unwrap_or_default(),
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
        if plan.binding == Binding::Device {
            return Err(ServiceError::BadRequest(format!(
                "{} oflayn tarif: kalit chiqarish uchun mijozning qurilma ID si kerak",
                plan.code
            )));
        }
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

    /// Oflayn (qurilmaga bog'langan, `MJFG2`) kalit chiqaradi: faqat `device` tarifi uchun,
    /// qurilma ID nazorat belgisi bilan tekshiriladi (bot va admin API).
    pub fn issue_device(
        &self,
        user_id: u64,
        plan_code: &str,
        device_id: &str,
        note: &str,
        via: &str,
    ) -> SvcResult<KeyRecord> {
        let plan: PlanTemplate = self
            .db
            .plan_by_code(plan_code)?
            .ok_or_else(|| ServiceError::BadRequest(format!("tarif topilmadi: {plan_code}")))?;
        if plan.binding != Binding::Device {
            return Err(ServiceError::BadRequest(format!(
                "{plan_code} onlayn tarif: oflayn kalit faqat oflayn tariflar uchun"
            )));
        }
        let device = DeviceId::parse(device_id)
            .map_err(|e| ServiceError::BadRequest(format!("qurilma ID: {e}")))?;
        let now = now_secs();
        let payload = DevicePayload::new(
            Issuer::Server,
            user_id,
            plan.id,
            now,
            plan.expires_at(now, None),
            plan.limits,
            device,
        );
        let key = payload.sign(&self.server_key)?;
        let rec = self.record_from_payload(
            &key.0,
            &LicensePayload::from(&payload),
            note,
            &plan.name,
            via,
        );
        self.db.insert_key(&rec)?;
        self.db.audit(
            via,
            "device_key_issued",
            &format!(
                "{} user={} plan={} device={}",
                rec.key_id, user_id, plan.code, device
            ),
        );
        Ok(rec)
    }

    /// Oflayn admin paneldan kelgan kalitlarni import qiladi (imzo tekshiriladi).
    pub fn import(&self, keys: &[ImportKey]) -> SvcResult<ImportKeysResponse> {
        let mut resp = ImportKeysResponse::default();
        for k in keys.iter().take(10_000) {
            let verified = if mjfg_license::devkey::is_device_key(&k.key) {
                DeviceKey::verify(&k.key, &self.trust)
                    .map(|p| LicensePayload::from(&p))
                    .map(|p| (p, DeviceKey::canonical(&k.key)))
            } else {
                LicenseKey::verify(&k.key, &self.trust).map(|p| (p, LicenseKey::canonical(&k.key)))
            };
            match verified {
                Ok((p, canonical)) => {
                    let canonical = canonical.unwrap_or_else(|_| k.key.clone());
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

    /// Buyurtmani tasdiqlaydi yoki rad etadi (bot va admin panel uchun yagona qoida).
    ///
    /// Tasdiqlash uchun **chek** kelgan bo'lishi shart. Kalit chiqarilmasa, buyurtma
    /// yana `pending` holatga qaytadi (tasdiqlangan-u, kalitsiz buyurtma qolmaydi).
    pub fn decide_order(
        &self,
        order_id: i64,
        approve: bool,
        by: i64,
        actor: &str,
    ) -> SvcResult<OrderDecision> {
        let order = self.db.get_order(order_id)?.ok_or(ServiceError::NotFound)?;
        if order.status != "pending" {
            return Err(ServiceError::BadRequest(format!(
                "buyurtma #{order_id} allaqachon ko'rib chiqilgan"
            )));
        }
        if approve && order.receipt_at.is_none() {
            return Err(ServiceError::BadRequest(format!(
                "buyurtma #{order_id}: chek hali yuborilmagan. Mijoz chek yuborgach tasdiqlang"
            )));
        }
        let status = if approve { "approved" } else { "rejected" };
        if !self.db.decide_order(order_id, status, by, None)? {
            return Err(ServiceError::BadRequest(format!(
                "buyurtma #{order_id} allaqachon ko'rib chiqilgan"
            )));
        }
        let mut key = None;
        if approve {
            let note = format!("buyurtma #{order_id}");
            let is_device_plan = self
                .db
                .plan_by_code(&order.plan_code)?
                .is_some_and(|p| p.binding == Binding::Device);
            let issued = if is_device_plan {
                self.issue_device(
                    order.tg_id as u64,
                    &order.plan_code,
                    order.device_id.as_deref().unwrap_or(""),
                    &note,
                    "bot",
                )
            } else {
                self.issue(order.tg_id as u64, &order.plan_code, None, &note, "bot")
            };
            match issued {
                Ok(k) => {
                    self.db.set_order_key(order_id, &k.key_id)?;
                    key = Some(k);
                }
                Err(e) => {
                    let _ = self.db.reopen_order(order_id);
                    return Err(e);
                }
            }
        }
        self.db.audit(
            actor,
            if approve {
                "order_approved"
            } else {
                "order_rejected"
            },
            &format!("#{order_id} tg={}", order.tg_id),
        );
        let order = self.db.get_order(order_id)?.unwrap_or(order);
        Ok(OrderDecision { order, key })
    }

    /// Admin panel uchun buyurtmalar ro'yxati (yangisi birinchi).
    pub fn order_views(&self, limit: u32) -> SvcResult<Vec<OrderView>> {
        let mut out = Vec::new();
        for o in self.db.list_orders(limit)? {
            let user = self.db.get_user(o.tg_id)?;
            let plan = self.db.plan_by_code(&o.plan_code)?;
            out.push(OrderView {
                id: o.id,
                tg_id: o.tg_id,
                customer: user
                    .as_ref()
                    .map(|u| u.first_name.clone())
                    .unwrap_or_default(),
                username: user.and_then(|u| u.username),
                plan_name: plan
                    .as_ref()
                    .map(|p| p.name.clone())
                    .unwrap_or_else(|| o.plan_code.clone()),
                price: plan.map(|p| p.price).unwrap_or_default(),
                plan_code: o.plan_code,
                status: o.status,
                created_at: o.created_at,
                receipt_at: o.receipt_at,
                decided_at: o.decided_at,
                key_id: o.key_id,
                device_id: o.device_id.unwrap_or_default(),
            });
        }
        Ok(out)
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

    // ───────── oflayn (qurilmaga bog'langan) kalitlar ─────────
    const HASH: &str = "1db1b91c22aa0f3d5e6f708192a3b4c5";

    fn dev_id() -> String {
        mjfg_license::DeviceId::from_hash(HASH).unwrap().to_string()
    }

    #[test]
    fn issue_device_makes_an_offline_key_bound_to_that_device() {
        let f = fixture();
        let k = f
            .svc
            .issue_device(7, "off_year", &dev_id(), "test", "bot")
            .unwrap();
        assert!(k.key.starts_with("MJFG2-"), "{}", k.key);
        assert_eq!(k.device_id, dev_id());
        assert_eq!(k.limits.max_devices, 1);
        assert_eq!(k.issuer, "server");
        // mijoz tomonidagi tekshiruv: faqat shu qurilmada ishlaydi
        let trust = TrustStore::from_config(&f.svc.trust_config()).unwrap();
        assert!(
            mjfg_license::DeviceKey::verify_for_device(&k.key, &trust, HASH, now_secs()).is_ok()
        );
        assert!(mjfg_license::DeviceKey::verify_for_device(
            &k.key,
            &trust,
            "ffffffffffffffffffffffffffffffff",
            now_secs()
        )
        .is_err());
        // ro'yxatda va bazada saqlangan, qurilma ID ro'yxatda ko'rinadi
        assert_eq!(f.svc.key(&k.key_id).unwrap().device_id, dev_id());
    }

    #[test]
    fn issue_device_respects_plan_duration() {
        let f = fixture();
        let now = now_secs();
        let q = f
            .svc
            .issue_device(7, "off_3month", &dev_id(), "", "bot")
            .unwrap();
        assert!(q.expires_at >= now + 90 * 86_400 - 5 && q.expires_at <= now + 90 * 86_400 + 5);
        let life = f
            .svc
            .issue_device(7, "off_lifetime", &dev_id(), "", "bot")
            .unwrap();
        assert_eq!(life.expires_at, 0);
    }

    #[test]
    fn issue_device_rejects_bad_id_and_online_plans() {
        let f = fixture();
        let mut bad = dev_id();
        bad.replace_range(3..4, if &bad[3..4] == "0" { "1" } else { "0" });
        assert!(f.svc.issue_device(7, "off_year", &bad, "", "bot").is_err());
        assert!(f.svc.issue_device(7, "off_year", "", "", "bot").is_err());
        // onlayn tarif oflayn kalit chiqarmaydi
        assert!(f
            .svc
            .issue_device(7, "pro_year", &dev_id(), "", "bot")
            .is_err());
        assert_eq!(f.svc.keys(None).unwrap().len(), 0);
    }

    #[test]
    fn online_issue_refuses_device_plans() {
        let f = fixture();
        let e = f.svc.issue(7, "off_year", None, "", "bot").unwrap_err();
        assert!(e.to_string().contains("qurilma ID"), "{e}");
        assert_eq!(f.svc.keys(None).unwrap().len(), 0);
    }

    #[test]
    fn offline_keys_from_the_panel_are_imported_and_shown_with_device() {
        let f = fixture();
        let now = now_secs();
        let dev = mjfg_license::DeviceId::from_hash(HASH).unwrap();
        let key = mjfg_license::DevicePayload::new(
            Issuer::Admin,
            42,
            13,
            now,
            now + 86_400,
            default_plans()[2].limits,
            dev,
        )
        .sign(&f.admin)
        .unwrap();
        let r = f
            .svc
            .import(&[ImportKey {
                key: key.0.clone(),
                note: "n".into(),
                plan_name: "Oflayn — 1 yil".into(),
            }])
            .unwrap();
        assert_eq!(
            (r.imported, r.skipped, r.errors.len()),
            (1, 0, 0),
            "{:?}",
            r.errors
        );
        let all = f.svc.keys(None).unwrap();
        assert_eq!(all[0].device_id, dev.to_string());
        assert_eq!(all[0].issuer, "admin");
        // ikkinchi marta — o'tkazib yuboriladi
        let r2 = f
            .svc
            .import(&[ImportKey {
                key: key.0,
                note: String::new(),
                plan_name: String::new(),
            }])
            .unwrap();
        assert_eq!((r2.imported, r2.skipped), (0, 1));
    }

    #[test]
    fn offline_key_is_not_accepted_by_online_activation() {
        let f = fixture();
        let k = f
            .svc
            .issue_device(7, "off_year", &dev_id(), "", "bot")
            .unwrap();
        assert_eq!(
            f.svc.activate(&k.key, HASH, "PC", "1", "ip"),
            Err(ServiceError::BadKey)
        );
    }

    #[test]
    fn approving_an_offline_order_issues_a_key_for_the_ordered_device() {
        let f = fixture();
        let id = f
            .svc
            .db
            .create_order_for(5, "off_year", Some(&dev_id()))
            .unwrap();
        f.svc.db.set_order_receipt(id, now_secs()).unwrap();
        let d = f.svc.decide_order(id, true, 1, "t").unwrap();
        let k = d.key.unwrap();
        assert!(k.key.starts_with("MJFG2-"));
        assert_eq!(k.device_id, dev_id());
        assert_eq!(d.order.device_id.as_deref(), Some(dev_id().as_str()));
    }

    #[test]
    fn approving_an_offline_order_without_device_reopens_it() {
        let f = fixture();
        let id = f.svc.db.create_order_for(5, "off_year", None).unwrap();
        f.svc.db.set_order_receipt(id, now_secs()).unwrap();
        assert!(f.svc.decide_order(id, true, 1, "t").is_err());
        assert_eq!(f.svc.db.get_order(id).unwrap().unwrap().status, "pending");
        assert_eq!(f.svc.keys(None).unwrap().len(), 0);
    }

    #[test]
    fn order_views_include_device_id() {
        let f = fixture();
        f.svc
            .db
            .create_order_for(5, "off_month", Some(&dev_id()))
            .unwrap();
        let v = f.svc.order_views(10).unwrap();
        assert_eq!(v[0].device_id, dev_id());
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

    // ── buyurtmalar: chek majburiy ──

    fn order_with(f: &Fixture, tg: i64, plan: &str, receipt: bool) -> i64 {
        let id = f.svc.db.create_order(tg, plan).unwrap();
        if receipt {
            assert!(f.svc.db.set_order_receipt(id, now_secs()).unwrap());
        }
        id
    }

    #[test]
    fn approve_without_receipt_is_refused_and_nothing_is_issued() {
        let f = fixture();
        let id = order_with(&f, 7, "pro_month", false);
        let e = f.svc.decide_order(id, true, 1, "tg:1").unwrap_err();
        assert!(e.to_string().contains("chek hali yuborilmagan"), "{e}");
        assert_eq!(f.svc.db.get_order(id).unwrap().unwrap().status, "pending");
        assert!(f.svc.keys(Some(7)).unwrap().is_empty());
    }

    #[test]
    fn approve_with_receipt_issues_exactly_one_key_and_links_it() {
        let f = fixture();
        let id = order_with(&f, 7, "pro_month", true);
        let d = f.svc.decide_order(id, true, 1, "tg:1").unwrap();
        let key = d.key.expect("kalit chiqarilishi kerak");
        assert_eq!(d.order.status, "approved");
        assert_eq!(d.order.key_id.as_deref(), Some(key.key_id.as_str()));
        assert!(!d.order.notified);
        // ikkinchi marta: xato, kalit takrorlanmaydi
        assert!(f.svc.decide_order(id, true, 1, "tg:1").is_err());
        assert_eq!(f.svc.keys(Some(7)).unwrap().len(), 1);
    }

    #[test]
    fn reject_works_without_receipt_and_issues_no_key() {
        let f = fixture();
        let id = order_with(&f, 7, "pro_month", false);
        let d = f.svc.decide_order(id, false, 1, "tg:1").unwrap();
        assert_eq!(d.order.status, "rejected");
        assert!(d.key.is_none());
        assert!(f.svc.keys(Some(7)).unwrap().is_empty());
    }

    #[test]
    fn failed_key_issue_reopens_the_order() {
        let f = fixture();
        let id = order_with(&f, 7, "no_such_plan", true);
        assert!(f.svc.decide_order(id, true, 1, "tg:1").is_err());
        let o = f.svc.db.get_order(id).unwrap().unwrap();
        assert_eq!(
            o.status, "pending",
            "kalitsiz 'tasdiqlangan' buyurtma qolmasin"
        );
        assert!(o.key_id.is_none());
    }

    #[test]
    fn unknown_order_is_not_found() {
        let f = fixture();
        assert_eq!(
            f.svc.decide_order(999, true, 1, "x").unwrap_err(),
            ServiceError::NotFound
        );
    }

    #[test]
    fn order_views_include_customer_plan_and_receipt_state() {
        let f = fixture();
        f.svc
            .db
            .upsert_user(&crate::db::BotUser {
                tg_id: 7,
                username: Some("ali".into()),
                first_name: "Ali".into(),
            })
            .unwrap();
        let a = order_with(&f, 7, "pro_month", true);
        let _b = order_with(&f, 8, "pro_year", false);
        let v = f.svc.order_views(10).unwrap();
        assert_eq!(v.len(), 2);
        assert_eq!(v[1].id, a);
        assert_eq!(v[1].customer, "Ali");
        assert_eq!(v[1].username.as_deref(), Some("ali"));
        assert!(v[1].receipt_at.is_some());
        assert_eq!(v[1].plan_code, "pro_month");
        assert!(!v[1].price.is_empty());
        assert!(v[0].receipt_at.is_none());
    }
}
