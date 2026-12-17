//! Admin panel yadrosi (Tauri'dan mustaqil — testlanadi).
//!
//! - Vault: issuer shaxsiy kaliti va server admin tokeni master parol bilan shifrlangan.
//! - Kalit generatsiyasi to'liq oflayn.
//! - Sinxronlash ixtiyoriy (internet bo'lsa).

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use mjfg_license::api::{
    BotStatus, Contact, ImportKey, OrderView, PaymentCard, SettingsPayload, Stats,
};
use mjfg_license::vault::{self, SealedSecret};
use mjfg_license::{
    now_secs, Binding, DeviceId, DevicePayload, Issuer, KeyPair, LicensePayload, PlanTemplate,
};
use serde::{Deserialize, Serialize};

use crate::store::{Customer, LocalKey, Store};
use crate::sync::ServerClient;

type R<T> = Result<T, String>;

fn e<E: std::fmt::Display>(x: E) -> String {
    x.to_string()
}

#[derive(Serialize, Deserialize, Clone)]
struct VaultFile {
    version: u32,
    public_key: String,
    issuer: SealedSecret,
    #[serde(default)]
    admin_token: Option<SealedSecret>,
}

struct Session {
    issuer: KeyPair,
    password: String,
    admin_token: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct VaultStatus {
    pub initialized: bool,
    pub unlocked: bool,
    pub public_key: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct ServerSettings {
    pub url: String,
    pub has_token: bool,
    pub last_sync: u64,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
pub struct SyncReport {
    pub pushed: usize,
    pub skipped: usize,
    pub revocations: usize,
    pub pulled: usize,
    pub errors: Vec<String>,
    pub stats: Stats,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
pub struct Dashboard {
    pub customers: usize,
    pub keys_total: usize,
    pub keys_active: usize,
    pub keys_revoked: usize,
    pub keys_expired: usize,
    pub unsynced: usize,
    pub devices: usize,
    pub last_sync: u64,
    pub server_url: String,
}

pub struct AdminCore {
    pub store: Store,
    vault_path: PathBuf,
    session: Mutex<Option<Session>>,
}

impl AdminCore {
    /// `dir` — ma'lumotlar papkasi (`admin.sqlite`, `vault.json`).
    pub fn open(dir: &Path) -> R<Self> {
        std::fs::create_dir_all(dir).map_err(e)?;
        Ok(Self {
            store: Store::open(&dir.join("admin.sqlite")).map_err(e)?,
            vault_path: dir.join("vault.json"),
            session: Mutex::new(None),
        })
    }

    fn read_vault(&self) -> R<Option<VaultFile>> {
        match std::fs::read(&self.vault_path) {
            Ok(b) => serde_json::from_slice(&b)
                .map(Some)
                .map_err(|_| "vault fayli buzilgan".to_string()),
            Err(x) if x.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(x) => Err(x.to_string()),
        }
    }

    fn write_vault(&self, v: &VaultFile) -> R<()> {
        let tmp = self.vault_path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(v).map_err(e)?).map_err(e)?;
        std::fs::rename(&tmp, &self.vault_path).map_err(e)
    }

    fn with_session<T>(&self, f: impl FnOnce(&Session) -> R<T>) -> R<T> {
        let g = self.session.lock().unwrap_or_else(|p| p.into_inner());
        match g.as_ref() {
            Some(s) => f(s),
            None => Err("panel qulflangan — parolni kiriting".into()),
        }
    }

    /// Sessiya ochiqligini tekshiradi.
    pub fn require_unlocked(&self) -> R<()> {
        self.with_session(|_| Ok(()))
    }

    pub fn status(&self) -> R<VaultStatus> {
        let v = self.read_vault()?;
        Ok(VaultStatus {
            initialized: v.is_some(),
            unlocked: self.session.lock().map(|s| s.is_some()).unwrap_or(false),
            public_key: v.map(|v| v.public_key).unwrap_or_default(),
        })
    }

    /// Birinchi ishga tushirish: yangi issuer kaliti + master parol.
    pub fn init(&self, password: &str) -> R<String> {
        if self.read_vault()?.is_some() {
            return Err("vault allaqachon yaratilgan".into());
        }
        if !vault::password_ok(password) {
            return Err("parol kamida 8 belgi bo'lishi kerak".into());
        }
        let kp = KeyPair::generate();
        let v = VaultFile {
            version: 1,
            public_key: kp.public_b64(),
            issuer: vault::seal(password, &kp.seed()).map_err(e)?,
            admin_token: None,
        };
        self.write_vault(&v)?;
        *self.session.lock().unwrap_or_else(|p| p.into_inner()) = Some(Session {
            issuer: kp,
            password: password.into(),
            admin_token: String::new(),
        });
        Ok(v.public_key)
    }

    pub fn unlock(&self, password: &str) -> R<()> {
        let v = self.read_vault()?.ok_or("vault hali yaratilmagan")?;
        let seed: [u8; 32] = vault::open(password, &v.issuer)
            .map_err(|_| "parol noto'g'ri".to_string())?
            .try_into()
            .map_err(|_| "vault buzilgan".to_string())?;
        let kp = KeyPair::from_seed(seed);
        if kp.public_b64() != v.public_key {
            return Err("vault buzilgan (ochiq kalit mos emas)".into());
        }
        let admin_token = match &v.admin_token {
            Some(t) => String::from_utf8(vault::open(password, t).map_err(e)?).map_err(e)?,
            None => String::new(),
        };
        *self.session.lock().unwrap_or_else(|p| p.into_inner()) = Some(Session {
            issuer: kp,
            password: password.into(),
            admin_token,
        });
        Ok(())
    }

    pub fn lock(&self) {
        *self.session.lock().unwrap_or_else(|p| p.into_inner()) = None;
    }

    pub fn change_password(&self, old: &str, new: &str) -> R<()> {
        if !vault::password_ok(new) {
            return Err("yangi parol kamida 8 belgi bo'lishi kerak".into());
        }
        self.unlock(old)?;
        let mut v = self.read_vault()?.ok_or("vault yo'q")?;
        let (seed, token) = self.with_session(|s| Ok((s.issuer.seed(), s.admin_token.clone())))?;
        v.issuer = vault::seal(new, &seed).map_err(e)?;
        v.admin_token = if token.is_empty() {
            None
        } else {
            Some(vault::seal(new, token.as_bytes()).map_err(e)?)
        };
        self.write_vault(&v)?;
        self.unlock(new)
    }

    // ── mijozlar va tariflar ──
    pub fn save_customer(&self, c: &Customer) -> R<i64> {
        self.require_unlocked()?;
        if c.name.trim().is_empty() {
            return Err("ism bo'sh bo'lmasin".into());
        }
        self.store.save_customer(c).map_err(e)
    }

    pub fn save_plan(&self, p: &PlanTemplate) -> R<()> {
        self.require_unlocked()?;
        if p.id == 0 || !PlanTemplate::valid_code(&p.code) {
            return Err("tarif ID > 0 va kod faqat a-z, 0-9, _ (2-32 belgi) bo'lishi kerak".into());
        }
        if p.limits.max_devices == 0
            || p.limits.max_connections == 0
            || p.limits.max_concurrent == 0
        {
            return Err("cheklovlar 0 bo'lishi mumkin emas".into());
        }
        if self
            .store
            .list_plans()
            .map_err(e)?
            .iter()
            .any(|x| x.code == p.code && x.id != p.id)
        {
            return Err("bu kod boshqa tarifda ishlatilgan".into());
        }
        let mut p = p.clone();
        if p.binding == Binding::Device {
            // Oflayn kalit faqat bitta kompyuterga bog'lanadi.
            p.limits.max_devices = 1;
        }
        self.store.save_plan(&p).map_err(e)
    }

    // ── kalit generatsiyasi (oflayn) ──
    /// Har bir mijoz va tarif uchun **alohida, takrorlanmas** kalitlar.
    pub fn generate_keys(
        &self,
        customer_id: i64,
        plan_id: u16,
        days: Option<u32>,
        count: u32,
        note: &str,
    ) -> R<Vec<LocalKey>> {
        let issuer = self.with_session(|s| Ok(s.issuer.clone()))?;
        let customer = self
            .store
            .get_customer(customer_id)
            .map_err(e)?
            .ok_or("mijoz topilmadi")?;
        let plan = self
            .store
            .list_plans()
            .map_err(e)?
            .into_iter()
            .find(|p| p.id == plan_id)
            .ok_or("tarif topilmadi")?;
        if plan.binding == Binding::Device {
            return Err(
                "bu oflayn tarif: kalit chiqarish uchun mijozning qurilma ID si kerak (Oflayn kalit bo'limi)"
                    .into(),
            );
        }
        let count = count.clamp(1, 500);
        let now = now_secs();
        let mut out = Vec::with_capacity(count as usize);
        for _ in 0..count {
            let payload = LicensePayload::new(
                Issuer::Admin,
                customer.license_user_id(),
                plan.id,
                now,
                plan.expires_at(now, days),
                plan.limits,
            );
            let key = payload.sign(&issuer).map_err(e)?;
            let lk = LocalKey {
                key_id: payload.key_id.clone(),
                key: key.0,
                customer_id: Some(customer.id),
                customer_name: customer.name.clone(),
                user_id: payload.user_id,
                plan_id: plan.id,
                plan_name: plan.name.clone(),
                issued_at: now,
                expires_at: payload.expires_at,
                max_devices: plan.limits.max_devices,
                issuer: "admin".into(),
                revoked: false,
                revoke_reason: String::new(),
                note: note.chars().take(200).collect(),
                device_id: String::new(),
                synced: false,
                dirty: false,
                devices: vec![],
            };
            self.store.insert_key(&lk).map_err(e)?;
            out.push(lk);
        }
        Ok(out)
    }

    /// **Oflayn kalit** (`MJFG2`): bitta kompyuterga bog'langan, serversiz ishlaydi.
    /// `device_id_text` — mijoz dasturidan olingan `MJ-XXXX-XXXX-XXXX-XXXX-CC`
    /// (CRC tekshiriladi, xato ID da kalit chiqarilmaydi).
    pub fn generate_device_key(
        &self,
        customer_id: i64,
        plan_id: u16,
        device_id_text: &str,
        note: &str,
    ) -> R<LocalKey> {
        let issuer = self.with_session(|s| Ok(s.issuer.clone()))?;
        let device = DeviceId::parse(device_id_text).map_err(e)?;
        let customer = self
            .store
            .get_customer(customer_id)
            .map_err(e)?
            .ok_or("mijoz topilmadi")?;
        let plan = self
            .store
            .list_plans()
            .map_err(e)?
            .into_iter()
            .find(|p| p.id == plan_id)
            .ok_or("tarif topilmadi")?;
        if plan.binding != Binding::Device {
            return Err("bu onlayn tarif: oflayn kalit uchun oflayn tarifni tanlang".into());
        }
        let now = now_secs();
        let payload = DevicePayload::new(
            Issuer::Admin,
            customer.license_user_id(),
            plan.id,
            now,
            plan.expires_at(now, None),
            plan.limits,
            device,
        );
        let key = payload.sign(&issuer).map_err(e)?;
        let lk = LocalKey {
            key_id: payload.key_id.clone(),
            key: key.0,
            customer_id: Some(customer.id),
            customer_name: customer.name.clone(),
            user_id: payload.user_id,
            plan_id: plan.id,
            plan_name: plan.name.clone(),
            issued_at: now,
            expires_at: payload.expires_at,
            max_devices: 1,
            issuer: "admin".into(),
            revoked: false,
            revoke_reason: String::new(),
            note: note.chars().take(200).collect(),
            device_id: device.to_string(),
            synced: false,
            dirty: false,
            devices: vec![],
        };
        self.store.insert_key(&lk).map_err(e)?;
        Ok(lk)
    }

    pub fn set_revoked(&self, key_id: &str, revoked: bool, reason: &str) -> R<()> {
        self.require_unlocked()?;
        if !self.store.set_revoked(key_id, revoked, reason).map_err(e)? {
            return Err("kalit topilmadi".into());
        }
        Ok(())
    }

    /// CSV eksport.
    pub fn export_csv(&self) -> R<String> {
        self.require_unlocked()?;
        let q = |s: &str| format!("\"{}\"", s.replace('"', "\"\""));
        let mut out = String::from("key_id,mijoz,tarif,berilgan,tugaydi,qurilmalar,holat,kalit\n");
        for k in self.store.list_keys(None).map_err(e)? {
            out.push_str(&format!(
                "{},{},{},{},{},{}/{},{},{}\n",
                k.key_id,
                q(&k.customer_name),
                q(&k.plan_name),
                k.issued_at,
                k.expires_at,
                k.devices.len(),
                k.max_devices,
                if k.revoked { "bekor" } else { "faol" },
                q(&k.key)
            ));
        }
        Ok(out)
    }

    pub fn dashboard(&self) -> R<Dashboard> {
        self.require_unlocked()?;
        let keys = self.store.list_keys(None).map_err(e)?;
        let now = now_secs();
        let expired = keys
            .iter()
            .filter(|k| !k.revoked && k.expires_at != 0 && k.expires_at <= now)
            .count();
        let revoked = keys.iter().filter(|k| k.revoked).count();
        let s = self.server_settings()?;
        Ok(Dashboard {
            customers: self.store.list_customers().map_err(e)?.len(),
            keys_total: keys.len(),
            keys_active: keys.len() - expired - revoked,
            keys_revoked: revoked,
            keys_expired: expired,
            unsynced: keys.iter().filter(|k| !k.synced || k.dirty).count(),
            devices: keys.iter().map(|k| k.devices.len()).sum(),
            last_sync: s.last_sync,
            server_url: s.url,
        })
    }

    // ── server ──
    pub fn server_settings(&self) -> R<ServerSettings> {
        Ok(ServerSettings {
            url: self
                .store
                .get_setting("server_url")
                .map_err(e)?
                .unwrap_or_default(),
            has_token: self
                .with_session(|s| Ok(!s.admin_token.is_empty()))
                .unwrap_or(false),
            last_sync: self
                .store
                .get_setting("last_sync")
                .map_err(e)?
                .and_then(|v| v.parse().ok())
                .unwrap_or(0),
        })
    }

    /// `token = None` — tokenni o'zgartirmaslik.
    pub fn save_server_settings(&self, url: &str, token: Option<&str>) -> R<()> {
        self.require_unlocked()?;
        self.store
            .set_setting("server_url", url.trim())
            .map_err(e)?;
        if let Some(t) = token.map(str::trim).filter(|t| !t.is_empty()) {
            let password = self.with_session(|s| Ok(s.password.clone()))?;
            let mut v = self.read_vault()?.ok_or("vault yo'q")?;
            v.admin_token = Some(vault::seal(&password, t.as_bytes()).map_err(e)?);
            self.write_vault(&v)?;
            if let Some(s) = self
                .session
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .as_mut()
            {
                s.admin_token = t.to_string();
            }
        }
        Ok(())
    }

    fn client(&self) -> R<ServerClient> {
        let url = self.server_settings()?.url;
        if url.is_empty() {
            return Err("server manzili kiritilmagan (Server bo'limi)".into());
        }
        let token = self.with_session(|s| Ok(s.admin_token.clone()))?;
        if token.is_empty() {
            return Err("admin token kiritilmagan (Server bo'limi)".into());
        }
        ServerClient::new(&url, &token)
    }

    pub async fn test_server(&self) -> R<Stats> {
        self.client()?.stats().await
    }

    /// To'liq sinxronlash: tariflar → yangi kalitlar → bekor qilishlar → serverdan holat.
    pub async fn sync(&self) -> R<SyncReport> {
        let c = self.client()?;
        let mut rep = SyncReport::default();
        c.stats().await?;
        c.put_plans(self.store.list_plans().map_err(e)?).await?;

        let unsynced: Vec<ImportKey> = self
            .store
            .list_keys(None)
            .map_err(e)?
            .into_iter()
            .filter(|k| !k.synced && k.issuer == "admin")
            .map(|k| ImportKey {
                key: k.key,
                note: if k.note.is_empty() {
                    k.customer_name.clone()
                } else {
                    format!("{} — {}", k.customer_name, k.note)
                },
                plan_name: k.plan_name,
            })
            .collect();
        for chunk in unsynced.chunks(500) {
            let r = c.import(chunk.to_vec()).await?;
            rep.pushed += r.imported;
            rep.skipped += r.skipped;
            rep.errors.extend(r.errors);
        }

        for k in self
            .store
            .list_keys(None)
            .map_err(e)?
            .into_iter()
            .filter(|k| k.dirty)
        {
            let res = if k.revoked {
                c.revoke(&k.key_id, &k.revoke_reason).await
            } else {
                c.unrevoke(&k.key_id).await
            };
            match res {
                Ok(()) => {
                    self.store.clear_dirty(&k.key_id).map_err(e)?;
                    rep.revocations += 1;
                }
                Err(x) => rep.errors.push(format!("{}: {x}", k.key_id)),
            }
        }

        for r in c.keys().await? {
            self.store.apply_remote(&r).map_err(e)?;
            rep.pulled += 1;
        }
        rep.stats = c.stats().await?;
        self.store
            .set_setting("last_sync", &now_secs().to_string())
            .map_err(e)?;
        Ok(rep)
    }

    /// Bot buyurtmalari (server bilan ulanish kerak).
    pub async fn orders(&self) -> R<Vec<OrderView>> {
        self.client()?.orders().await
    }

    pub async fn decide_order(&self, id: i64, approve: bool) -> R<OrderView> {
        self.client()?.decide_order(id, approve).await
    }

    // ── Telegram bot: token serverda shifrlab saqlanadi, panel uni qayta ko'rsatmaydi ──
    pub async fn bot_status(&self) -> R<BotStatus> {
        self.require_unlocked()?;
        self.client()?.bot_status().await
    }

    /// «Saqlash va botni ishga tushirish». Token bo'sh bo'lsa — serverda saqlangan
    /// (yoki muhit) tokendan yoqadi.
    pub async fn bot_start(&self, token: Option<&str>) -> R<BotStatus> {
        self.require_unlocked()?;
        let token = token.map(str::trim).filter(|t| !t.is_empty());
        self.client()?.bot_start(token).await
    }

    pub async fn bot_stop(&self) -> R<BotStatus> {
        self.require_unlocked()?;
        self.client()?.bot_stop().await
    }

    pub async fn bot_forget(&self) -> R<BotStatus> {
        self.require_unlocked()?;
        self.client()?.bot_forget().await
    }

    /// To'lov ma'lumoti va bot adminlari.
    pub async fn bot_settings(&self) -> R<SettingsPayload> {
        self.client()?.settings().await
    }

    pub async fn save_bot_settings(
        &self,
        payment_info: String,
        admin_ids: Vec<i64>,
        cards: Vec<PaymentCard>,
        contacts: Vec<Contact>,
    ) -> R<SettingsPayload> {
        self.client()?
            .put_settings(&SettingsPayload {
                payment_info,
                cards,
                contacts,
                admin_ids,
                env_admin_ids: vec![],
            })
            .await
    }

    pub async fn remove_device(&self, key_id: &str, device_hash: &str) -> R<()> {
        self.client()?.remove_device(key_id, device_hash).await?;
        for r in self.client()?.keys().await? {
            if r.key_id == key_id {
                self.store.apply_remote(&r).map_err(e)?;
            }
        }
        Ok(())
    }

    /// Server `.env` uchun satr.
    pub fn issuer_env_line(&self) -> R<String> {
        Ok(format!("MJFG_ISSUER_PUBKEYS={}", self.status()?.public_key))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mjfg_license::{LicenseKey, TrustStore};

    fn core() -> (AdminCore, tempfile::TempDir) {
        let d = tempfile::tempdir().unwrap();
        (AdminCore::open(d.path()).unwrap(), d)
    }

    #[test]
    fn vault_init_lock_unlock_and_wrong_password() {
        let (c, _d) = core();
        assert!(!c.status().unwrap().initialized);
        assert!(c.init("123").is_err());
        let pk = c.init("Master-Parol-1").unwrap();
        c.lock();
        assert!(
            c.dashboard().is_err(),
            "qulflangan holatda ma'lumot berilmasligi kerak"
        );
        assert!(c.unlock("xato-parol").is_err());
        c.unlock("Master-Parol-1").unwrap();
        assert_eq!(c.status().unwrap().public_key, pk);
        // vault faylida shaxsiy kalit ochiq ko'rinishda yo'q
        let raw = std::fs::read_to_string(&c.vault_path).unwrap();
        let seed = c.with_session(|s| Ok(s.issuer.seed_b64())).unwrap();
        assert!(!raw.contains(&seed));
    }

    #[test]
    fn change_password_keeps_key_and_token() {
        let (c, _d) = core();
        let pk = c.init("Birinchi-Parol").unwrap();
        c.save_server_settings("https://x.uz", Some("tok-tok-tok-tok-tok-tok-tok"))
            .unwrap();
        c.change_password("Birinchi-Parol", "Ikkinchi-Parol")
            .unwrap();
        c.lock();
        assert!(c.unlock("Birinchi-Parol").is_err());
        c.unlock("Ikkinchi-Parol").unwrap();
        assert_eq!(c.status().unwrap().public_key, pk);
        assert!(c.server_settings().unwrap().has_token);
    }

    #[test]
    fn generated_keys_are_unique_signed_and_bound_to_customer_and_plan() {
        let (c, _d) = core();
        let pk = c.init("Master-Parol-1").unwrap();
        let cid = c
            .save_customer(&Customer {
                id: 0,
                name: "Ali".into(),
                phone: "".into(),
                telegram_id: Some(123),
                note: "".into(),
                created_at: 0,
                key_count: 0,
            })
            .unwrap();
        let keys = c.generate_keys(cid, 3, None, 5, "ulgurji").unwrap();
        assert_eq!(keys.len(), 5);
        let mut ids: Vec<_> = keys.iter().map(|k| k.key_id.clone()).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), 5, "kalitlar takrorlanmasligi kerak");

        let trust = TrustStore::from_config(&mjfg_license::trust::TrustConfig {
            issuer_public_keys: vec![pk],
            server_public_keys: vec![],
        })
        .unwrap();
        let p = LicenseKey::verify(&keys[0].key, &trust).unwrap();
        assert_eq!((p.user_id, p.plan_id, p.limits.max_devices), (123, 3, 2));
        assert!(p.expires_at > now_secs() + 364 * 86_400);

        let custom = c.generate_keys(cid, 2, Some(3), 1, "").unwrap();
        assert!(custom[0].expires_at <= now_secs() + 3 * 86_400);
        assert!(c.export_csv().unwrap().lines().count() == 7);
    }

    // ───────── oflayn (qurilmaga bog'langan) kalitlar ─────────
    const HASH: &str = "1db1b91c22aa0f3d5e6f708192a3b4c5";

    fn dev_id() -> String {
        mjfg_license::DeviceId::from_hash(HASH).unwrap().to_string()
    }

    fn customer(c: &AdminCore) -> i64 {
        c.save_customer(&Customer {
            id: 0,
            name: "Ali".into(),
            phone: "".into(),
            telegram_id: Some(123),
            note: "".into(),
            created_at: 0,
            key_count: 0,
        })
        .unwrap()
    }

    #[test]
    fn device_key_is_signed_by_issuer_bound_to_device_and_customer() {
        let (c, _d) = core();
        let pk = c.init("Master-Parol-1").unwrap();
        let cid = customer(&c);
        let k = c
            .generate_device_key(cid, 13, &dev_id(), "telefonda")
            .unwrap();
        assert!(k.key.starts_with("MJFG2-"), "{}", k.key);
        assert_eq!(k.device_id, dev_id());
        assert_eq!((k.max_devices, k.issuer.as_str()), (1, "admin"));
        assert!(k.expires_at > now_secs() + 364 * 86_400);
        let trust = TrustStore::from_config(&mjfg_license::trust::TrustConfig {
            issuer_public_keys: vec![pk],
            server_public_keys: vec![],
        })
        .unwrap();
        let p =
            mjfg_license::DeviceKey::verify_for_device(&k.key, &trust, HASH, now_secs()).unwrap();
        assert_eq!((p.user_id, p.plan_id, p.limits.max_devices), (123, 13, 1));
        assert!(mjfg_license::DeviceKey::verify_for_device(
            &k.key,
            &trust,
            "ffffffffffffffffffffffffffffffff",
            now_secs()
        )
        .is_err());
        // saqlangan va ro'yxatda qurilma ID bilan ko'rinadi
        let stored = c.store.list_keys(None).unwrap();
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].device_id, dev_id());
    }

    #[test]
    fn device_key_durations_follow_the_four_offline_plans() {
        let (c, _d) = core();
        c.init("Master-Parol-1").unwrap();
        let cid = customer(&c);
        let now = now_secs();
        for (plan, days) in [(11u16, 30u64), (12, 90), (13, 365)] {
            let k = c.generate_device_key(cid, plan, &dev_id(), "").unwrap();
            assert!(
                k.expires_at >= now + days * 86_400 - 5 && k.expires_at <= now + days * 86_400 + 5,
                "plan {plan}"
            );
        }
        assert_eq!(
            c.generate_device_key(cid, 14, &dev_id(), "")
                .unwrap()
                .expires_at,
            0
        );
    }

    #[test]
    fn device_key_rejects_bad_id_online_plans_and_unknown_customer() {
        let (c, _d) = core();
        c.init("Master-Parol-1").unwrap();
        let cid = customer(&c);
        let mut bad = dev_id();
        bad.replace_range(3..4, if &bad[3..4] == "0" { "1" } else { "0" });
        assert!(c
            .generate_device_key(cid, 13, &bad, "")
            .unwrap_err()
            .contains("noto'g'ri"));
        assert!(c.generate_device_key(cid, 13, "", "").is_err());
        assert!(c
            .generate_device_key(cid, 3, &dev_id(), "")
            .unwrap_err()
            .contains("onlayn"));
        assert!(c.generate_device_key(999, 13, &dev_id(), "").is_err());
        assert!(c.store.list_keys(None).unwrap().is_empty());
    }

    #[test]
    fn online_generation_refuses_offline_plans() {
        let (c, _d) = core();
        c.init("Master-Parol-1").unwrap();
        let cid = customer(&c);
        let e = c.generate_keys(cid, 13, None, 1, "").unwrap_err();
        assert!(e.contains("oflayn") && e.contains("qurilma ID"), "{e}");
        assert!(c.store.list_keys(None).unwrap().is_empty());
    }

    #[test]
    fn every_device_key_is_unique_even_for_the_same_device() {
        let (c, _d) = core();
        c.init("Master-Parol-1").unwrap();
        let cid = customer(&c);
        let a = c.generate_device_key(cid, 13, &dev_id(), "").unwrap();
        let b = c.generate_device_key(cid, 13, &dev_id(), "").unwrap();
        assert_ne!(a.key_id, b.key_id);
        assert_ne!(a.key, b.key);
    }

    #[test]
    fn offline_plan_is_always_single_device() {
        let (c, _d) = core();
        c.init("Master-Parol-1").unwrap();
        let mut p = c
            .store
            .list_plans()
            .unwrap()
            .into_iter()
            .find(|p| p.id == 13)
            .unwrap();
        p.limits.max_devices = 5;
        c.save_plan(&p).unwrap();
        let saved = c
            .store
            .list_plans()
            .unwrap()
            .into_iter()
            .find(|p| p.id == 13)
            .unwrap();
        assert_eq!(saved.limits.max_devices, 1);
    }

    #[test]
    fn plan_validation() {
        let (c, _d) = core();
        c.init("Master-Parol-1").unwrap();
        let mut p = c.store.list_plans().unwrap()[0].clone();
        p.id = 9;
        assert!(c.save_plan(&p).is_err(), "kod takrorlangan");
        p.code = "vip".into();
        p.limits.max_devices = 5;
        c.save_plan(&p).unwrap();
        assert_eq!(c.store.list_plans().unwrap().len(), 9);
    }

    #[test]
    fn sync_requires_settings() {
        let (c, _d) = core();
        c.init("Master-Parol-1").unwrap();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        assert!(rt
            .block_on(c.sync())
            .unwrap_err()
            .contains("server manzili"));
    }

    #[test]
    fn orders_and_bot_settings_require_server_settings() {
        let (c, _d) = core();
        c.init("Master-Parol-1").unwrap();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let e = rt.block_on(c.orders()).unwrap_err();
        assert!(e.contains("server manzili"), "{e}");
        assert!(rt
            .block_on(c.decide_order(1, true))
            .unwrap_err()
            .contains("server manzili"));
        assert!(rt
            .block_on(c.bot_settings())
            .unwrap_err()
            .contains("server manzili"));
        assert!(rt
            .block_on(c.save_bot_settings("x".into(), vec![1], vec![], vec![]))
            .unwrap_err()
            .contains("server manzili"));
    }

    #[test]
    fn bot_controls_require_unlock_and_server_settings() {
        let (c, _d) = core();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        // vault ochilmagan
        assert!(rt.block_on(c.bot_status()).is_err());
        assert!(rt.block_on(c.bot_start(Some("1:x"))).is_err());
        c.init("Master-Parol-1").unwrap();
        for e in [
            rt.block_on(c.bot_status()).unwrap_err(),
            rt.block_on(c.bot_start(None)).unwrap_err(),
            rt.block_on(c.bot_stop()).unwrap_err(),
            rt.block_on(c.bot_forget()).unwrap_err(),
        ] {
            assert!(e.contains("server manzili"), "{e}");
        }
    }
}
