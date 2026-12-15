//! Admin panel yadrosi (Tauri'dan mustaqil — testlanadi).
//!
//! - Vault: issuer shaxsiy kaliti va server admin tokeni master parol bilan shifrlangan.
//! - Kalit generatsiyasi to'liq oflayn.
//! - Sinxronlash ixtiyoriy (internet bo'lsa).

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use mjfg_license::api::{ImportKey, Stats};
use mjfg_license::vault::{self, SealedSecret};
use mjfg_license::{now_secs, Issuer, KeyPair, LicensePayload, PlanTemplate};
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
        self.store.save_plan(p).map_err(e)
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
                synced: false,
                dirty: false,
                devices: vec![],
            };
            self.store.insert_key(&lk).map_err(e)?;
            out.push(lk);
        }
        Ok(out)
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
        assert_eq!(c.store.list_plans().unwrap().len(), 5);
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
}
