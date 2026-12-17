//! Admin panelning lokal SQLite bazasi (oflayn ishlaydi).

use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use mjfg_license::api::{DeviceRecord, KeyRecord};
use mjfg_license::plan::{default_plans, offline_plans};
use mjfg_license::{now_secs, PlanTemplate};
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};

pub type DbResult<T> = Result<T, rusqlite::Error>;

/// Mijoz (foydalanuvchi).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Customer {
    #[serde(default)]
    pub id: i64,
    pub name: String,
    #[serde(default)]
    pub phone: String,
    /// Telegram ID — berilsa, bot bu kalitlarni foydalanuvchiga ko'rsatadi.
    #[serde(default)]
    pub telegram_id: Option<i64>,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub created_at: u64,
    #[serde(default)]
    pub key_count: u64,
}

impl Customer {
    /// Kalitga yoziladigan `user_id`: Telegram ID yoki lokal ID (2^48 + id).
    pub fn license_user_id(&self) -> u64 {
        match self.telegram_id {
            Some(t) if t > 0 => t as u64,
            _ => (1u64 << 48) + self.id as u64,
        }
    }
}

/// Lokal kalit yozuvi.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct LocalKey {
    pub key_id: String,
    pub key: String,
    pub customer_id: Option<i64>,
    pub customer_name: String,
    pub user_id: u64,
    pub plan_id: u16,
    pub plan_name: String,
    pub issued_at: u64,
    pub expires_at: u64,
    pub max_devices: u8,
    pub issuer: String,
    pub revoked: bool,
    pub revoke_reason: String,
    pub note: String,
    /// Oflayn (`MJFG2`) kalit bog'langan qurilma ID si; onlayn kalitda bo'sh.
    /// Bazada saqlanmaydi: kalit matnidan hisoblanadi (`device_id_of`).
    #[serde(default)]
    pub device_id: String,
    /// Serverga yuborilganmi.
    pub synced: bool,
    /// Bekor qilish/tiklash serverga hali yetkazilmagan.
    pub dirty: bool,
    pub devices: Vec<DeviceRecord>,
}

pub struct Store {
    conn: Mutex<Connection>,
}

/// Oflayn tariflar bir marta qo'shilganini bildiruvchi belgi.
const OFFLINE_SEED: &str = "seed:offline_plans_v1";

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS customers (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    name        TEXT NOT NULL,
    phone       TEXT NOT NULL DEFAULT '',
    telegram_id INTEGER,
    note        TEXT NOT NULL DEFAULT '',
    created_at  INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS plans (
    id   INTEGER PRIMARY KEY,
    code TEXT UNIQUE NOT NULL,
    data TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS keys (
    key_id        TEXT PRIMARY KEY,
    key           TEXT NOT NULL,
    customer_id   INTEGER,
    user_id       INTEGER NOT NULL,
    plan_id       INTEGER NOT NULL,
    plan_name     TEXT NOT NULL,
    issued_at     INTEGER NOT NULL,
    expires_at    INTEGER NOT NULL,
    max_devices   INTEGER NOT NULL,
    issuer        TEXT NOT NULL,
    revoked       INTEGER NOT NULL DEFAULT 0,
    revoke_reason TEXT NOT NULL DEFAULT '',
    note          TEXT NOT NULL DEFAULT '',
    synced        INTEGER NOT NULL DEFAULT 0,
    dirty         INTEGER NOT NULL DEFAULT 0,
    devices       TEXT NOT NULL DEFAULT '[]'
);
CREATE INDEX IF NOT EXISTS idx_keys_customer ON keys(customer_id);
CREATE TABLE IF NOT EXISTS settings (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
";

fn row_key(r: &Row<'_>) -> DbResult<LocalKey> {
    let devices: String = r.get("devices")?;
    let key: String = r.get("key")?;
    Ok(LocalKey {
        key_id: r.get("key_id")?,
        key: key.clone(),
        customer_id: r.get("customer_id")?,
        customer_name: r
            .get::<_, Option<String>>("customer_name")?
            .unwrap_or_default(),
        user_id: r.get::<_, i64>("user_id")? as u64,
        plan_id: r.get::<_, i64>("plan_id")? as u16,
        plan_name: r.get("plan_name")?,
        issued_at: r.get::<_, i64>("issued_at")? as u64,
        expires_at: r.get::<_, i64>("expires_at")? as u64,
        max_devices: r.get::<_, i64>("max_devices")? as u8,
        issuer: r.get("issuer")?,
        revoked: r.get::<_, i64>("revoked")? != 0,
        revoke_reason: r.get("revoke_reason")?,
        note: r.get("note")?,
        device_id: mjfg_license::devkey::device_id_of(&key).unwrap_or_default(),
        synced: r.get::<_, i64>("synced")? != 0,
        dirty: r.get::<_, i64>("dirty")? != 0,
        devices: serde_json::from_str(&devices).unwrap_or_default(),
    })
}

const KEY_SELECT: &str =
    "SELECT k.*, c.name AS customer_name FROM keys k LEFT JOIN customers c ON c.id = k.customer_id";

impl Store {
    pub fn open(path: &Path) -> DbResult<Self> {
        Self::init(Connection::open(path)?)
    }

    pub fn open_in_memory() -> DbResult<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> DbResult<Self> {
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.execute_batch(SCHEMA)?;
        let s = Self {
            conn: Mutex::new(conn),
        };
        if s.list_plans()?.is_empty() {
            for p in default_plans() {
                s.save_plan(&p)?;
            }
            s.set_setting(OFFLINE_SEED, "1")?;
        }
        s.seed_offline_plans()?;
        Ok(s)
    }

    /// Eski bazaga oflayn tariflarni **bir marta** qo'shadi (belgi bilan): admin
    /// ularni keyin o'chirsa, qayta paydo bo'lmaydi.
    fn seed_offline_plans(&self) -> DbResult<()> {
        if self.get_setting(OFFLINE_SEED)?.is_some() {
            return Ok(());
        }
        let have = self.list_plans()?;
        for p in offline_plans() {
            if !have.iter().any(|x| x.id == p.id || x.code == p.code) {
                self.save_plan(&p)?;
            }
        }
        self.set_setting(OFFLINE_SEED, "1")
    }

    fn conn(&self) -> MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|p| p.into_inner())
    }

    // ── mijozlar ──
    pub fn list_customers(&self) -> DbResult<Vec<Customer>> {
        let conn = self.conn();
        let mut st = conn.prepare(
            "SELECT c.*, (SELECT COUNT(*) FROM keys k WHERE k.customer_id = c.id) AS key_count
             FROM customers c ORDER BY c.id DESC",
        )?;
        let rows = st.query_map([], |r| {
            Ok(Customer {
                id: r.get("id")?,
                name: r.get("name")?,
                phone: r.get("phone")?,
                telegram_id: r.get("telegram_id")?,
                note: r.get("note")?,
                created_at: r.get::<_, i64>("created_at")? as u64,
                key_count: r.get::<_, i64>("key_count")? as u64,
            })
        })?;
        rows.collect()
    }

    pub fn get_customer(&self, id: i64) -> DbResult<Option<Customer>> {
        Ok(self.list_customers()?.into_iter().find(|c| c.id == id))
    }

    /// Yangi (id=0) yoki mavjudni yangilash. ID qaytaradi.
    pub fn save_customer(&self, c: &Customer) -> DbResult<i64> {
        let conn = self.conn();
        if c.id == 0 {
            conn.execute(
                "INSERT INTO customers(name, phone, telegram_id, note, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![c.name, c.phone, c.telegram_id, c.note, now_secs() as i64],
            )?;
            Ok(conn.last_insert_rowid())
        } else {
            conn.execute(
                "UPDATE customers SET name = ?2, phone = ?3, telegram_id = ?4, note = ?5 WHERE id = ?1",
                params![c.id, c.name, c.phone, c.telegram_id, c.note],
            )?;
            Ok(c.id)
        }
    }

    /// Kaliti bor mijoz o'chirilmaydi (tarix yo'qolmasin).
    pub fn delete_customer(&self, id: i64) -> DbResult<bool> {
        let conn = self.conn();
        let n: i64 = conn.query_row(
            "SELECT COUNT(*) FROM keys WHERE customer_id = ?1",
            params![id],
            |r| r.get(0),
        )?;
        if n > 0 {
            return Ok(false);
        }
        conn.execute("DELETE FROM customers WHERE id = ?1", params![id])?;
        Ok(true)
    }

    // ── tariflar ──
    pub fn list_plans(&self) -> DbResult<Vec<PlanTemplate>> {
        let conn = self.conn();
        let mut st = conn.prepare("SELECT data FROM plans ORDER BY id")?;
        let rows = st.query_map([], |r| r.get::<_, String>(0))?;
        Ok(rows
            .filter_map(|r| r.ok())
            .filter_map(|s| serde_json::from_str(&s).ok())
            .collect())
    }

    pub fn save_plan(&self, p: &PlanTemplate) -> DbResult<()> {
        self.conn().execute(
            "INSERT INTO plans(id, code, data) VALUES (?1, ?2, ?3)
             ON CONFLICT(id) DO UPDATE SET code = excluded.code, data = excluded.data",
            params![p.id, p.code, serde_json::to_string(p).unwrap_or_default()],
        )?;
        Ok(())
    }

    pub fn delete_plan(&self, id: u16) -> DbResult<()> {
        self.conn()
            .execute("DELETE FROM plans WHERE id = ?1", params![id])?;
        Ok(())
    }

    // ── kalitlar ──
    pub fn insert_key(&self, k: &LocalKey) -> DbResult<bool> {
        let n = self.conn().execute(
            "INSERT OR IGNORE INTO keys(key_id, key, customer_id, user_id, plan_id, plan_name, issued_at,
                 expires_at, max_devices, issuer, revoked, revoke_reason, note, synced, dirty, devices)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
            params![
                k.key_id,
                k.key,
                k.customer_id,
                k.user_id as i64,
                k.plan_id,
                k.plan_name,
                k.issued_at as i64,
                k.expires_at as i64,
                k.max_devices,
                k.issuer,
                i64::from(k.revoked),
                k.revoke_reason,
                k.note,
                i64::from(k.synced),
                i64::from(k.dirty),
                serde_json::to_string(&k.devices).unwrap_or_else(|_| "[]".into())
            ],
        )?;
        Ok(n == 1)
    }

    pub fn list_keys(&self, customer_id: Option<i64>) -> DbResult<Vec<LocalKey>> {
        let conn = self.conn();
        match customer_id {
            Some(id) => {
                let mut st = conn.prepare(&format!(
                    "{KEY_SELECT} WHERE k.customer_id = ?1 ORDER BY k.issued_at DESC"
                ))?;
                let rows = st.query_map(params![id], row_key)?;
                rows.collect()
            }
            None => {
                let mut st = conn.prepare(&format!("{KEY_SELECT} ORDER BY k.issued_at DESC"))?;
                let rows = st.query_map([], row_key)?;
                rows.collect()
            }
        }
    }

    pub fn get_key(&self, key_id: &str) -> DbResult<Option<LocalKey>> {
        self.conn()
            .query_row(
                &format!("{KEY_SELECT} WHERE k.key_id = ?1"),
                params![key_id],
                row_key,
            )
            .optional()
    }

    /// Lokal bekor qilish/tiklash — `dirty` belgilanadi (keyingi sinxronda serverga).
    pub fn set_revoked(&self, key_id: &str, revoked: bool, reason: &str) -> DbResult<bool> {
        let n = self.conn().execute(
            "UPDATE keys SET revoked = ?2, revoke_reason = ?3, dirty = 1 WHERE key_id = ?1",
            params![key_id, i64::from(revoked), reason],
        )?;
        Ok(n == 1)
    }

    pub fn mark_synced(&self, key_id: &str) -> DbResult<()> {
        self.conn().execute(
            "UPDATE keys SET synced = 1 WHERE key_id = ?1",
            params![key_id],
        )?;
        Ok(())
    }

    pub fn clear_dirty(&self, key_id: &str) -> DbResult<()> {
        self.conn().execute(
            "UPDATE keys SET dirty = 0 WHERE key_id = ?1",
            params![key_id],
        )?;
        Ok(())
    }

    /// Serverdagi holatni lokalga qo'llaydi. Server chiqargan (bot) kalitlar ham qo'shiladi.
    pub fn apply_remote(&self, r: &KeyRecord) -> DbResult<()> {
        let devices = serde_json::to_string(&r.devices).unwrap_or_else(|_| "[]".into());
        let exists = self.get_key(&r.key_id)?;
        match exists {
            Some(local) => {
                // lokal o'zgarish hali yuborilmagan bo'lsa — revoked holatini bosib yozmaymiz
                if local.dirty {
                    self.conn().execute(
                        "UPDATE keys SET devices = ?2, synced = 1 WHERE key_id = ?1",
                        params![r.key_id, devices],
                    )?;
                } else {
                    self.conn().execute(
                        "UPDATE keys SET devices = ?2, synced = 1, revoked = ?3, revoke_reason = ?4 WHERE key_id = ?1",
                        params![r.key_id, devices, i64::from(r.revoked), r.revoke_reason.clone().unwrap_or_default()],
                    )?;
                }
            }
            None => {
                let customer_id: Option<i64> = self
                    .conn()
                    .query_row(
                        "SELECT id FROM customers WHERE telegram_id = ?1",
                        params![r.user_id as i64],
                        |row| row.get(0),
                    )
                    .optional()?;
                self.insert_key(&LocalKey {
                    key_id: r.key_id.clone(),
                    key: r.key.clone(),
                    customer_id,
                    customer_name: String::new(),
                    user_id: r.user_id,
                    plan_id: r.plan_id,
                    plan_name: r.plan_name.clone(),
                    issued_at: r.issued_at,
                    expires_at: r.expires_at,
                    max_devices: r.limits.max_devices,
                    issuer: r.issuer.clone(),
                    revoked: r.revoked,
                    revoke_reason: r.revoke_reason.clone().unwrap_or_default(),
                    device_id: mjfg_license::devkey::device_id_of(&r.key).unwrap_or_default(),
                    note: if r.note.is_empty() {
                        r.created_via.clone()
                    } else {
                        r.note.clone()
                    },
                    synced: true,
                    dirty: false,
                    devices: r.devices.clone(),
                })?;
            }
        }
        Ok(())
    }

    // ── sozlamalar ──
    pub fn get_setting(&self, key: &str) -> DbResult<Option<String>> {
        self.conn()
            .query_row(
                "SELECT value FROM settings WHERE key = ?1",
                params![key],
                |r| r.get(0),
            )
            .optional()
    }

    pub fn set_setting(&self, key: &str, value: &str) -> DbResult<()> {
        self.conn().execute(
            "INSERT INTO settings(key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    /// Zaxira nusxa (SQLite `VACUUM INTO`).
    pub fn backup_to(&self, path: &Path) -> DbResult<()> {
        let p = path.to_string_lossy().to_string();
        self.conn().execute("VACUUM INTO ?1", params![p])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mjfg_license::Limits;

    fn key(id: &str, cust: Option<i64>) -> LocalKey {
        LocalKey {
            key_id: id.into(),
            key: format!("MJFG1-{id}"),
            customer_id: cust,
            customer_name: String::new(),
            user_id: 1,
            plan_id: 2,
            plan_name: "Pro".into(),
            issued_at: now_secs(),
            expires_at: 0,
            max_devices: 1,
            issuer: "admin".into(),
            revoked: false,
            revoke_reason: String::new(),
            note: String::new(),
            device_id: String::new(),
            synced: false,
            dirty: false,
            devices: vec![],
        }
    }

    #[test]
    fn customers_crud_and_protected_delete() {
        let s = Store::open_in_memory().unwrap();
        let id = s
            .save_customer(&Customer {
                id: 0,
                name: "Ali".into(),
                phone: "+998".into(),
                telegram_id: Some(77),
                note: "".into(),
                created_at: 0,
                key_count: 0,
            })
            .unwrap();
        s.insert_key(&key("aaaaaaaaaaaaaaaa", Some(id))).unwrap();
        let c = s.get_customer(id).unwrap().unwrap();
        assert_eq!(
            (c.name.as_str(), c.key_count, c.license_user_id()),
            ("Ali", 1, 77)
        );
        assert!(
            !s.delete_customer(id).unwrap(),
            "kaliti bor mijoz o'chirilmasligi kerak"
        );
        let id2 = s
            .save_customer(&Customer {
                id: 0,
                name: "Vali".into(),
                phone: "".into(),
                telegram_id: None,
                note: "".into(),
                created_at: 0,
                key_count: 0,
            })
            .unwrap();
        assert_eq!(
            s.get_customer(id2).unwrap().unwrap().license_user_id(),
            (1 << 48) + id2 as u64
        );
        assert!(s.delete_customer(id2).unwrap());
    }

    #[test]
    fn default_plans_seeded() {
        let s = Store::open_in_memory().unwrap();
        assert_eq!(s.list_plans().unwrap().len(), 8);
    }

    #[test]
    fn revoke_marks_dirty_and_remote_does_not_override_dirty() {
        let s = Store::open_in_memory().unwrap();
        s.insert_key(&key("bbbbbbbbbbbbbbbb", None)).unwrap();
        s.set_revoked("bbbbbbbbbbbbbbbb", true, "test").unwrap();
        let remote = KeyRecord {
            key_id: "bbbbbbbbbbbbbbbb".into(),
            key: "x".into(),
            issuer: "admin".into(),
            user_id: 1,
            plan_id: 2,
            plan_name: "Pro".into(),
            issued_at: 0,
            expires_at: 0,
            limits: Limits {
                max_devices: 1,
                max_connections: 8,
                max_concurrent: 3,
                browser_integration: true,
            },
            revoked: false,
            revoke_reason: None,
            note: String::new(),
            created_via: "x".into(),
            device_id: String::new(),
            devices: vec![DeviceRecord {
                device_hash: "d".into(),
                device_name: "PC".into(),
                app_version: "1".into(),
                first_seen: 1,
                last_seen: 2,
            }],
        };
        s.apply_remote(&remote).unwrap();
        let k = s.get_key("bbbbbbbbbbbbbbbb").unwrap().unwrap();
        assert!(k.revoked && k.dirty && k.devices.len() == 1);
        s.clear_dirty("bbbbbbbbbbbbbbbb").unwrap();
        s.apply_remote(&remote).unwrap();
        assert!(!s.get_key("bbbbbbbbbbbbbbbb").unwrap().unwrap().revoked);
    }

    #[test]
    fn remote_server_keys_are_imported_and_linked_by_telegram_id() {
        let s = Store::open_in_memory().unwrap();
        let id = s
            .save_customer(&Customer {
                id: 0,
                name: "Bot user".into(),
                phone: "".into(),
                telegram_id: Some(555),
                note: "".into(),
                created_at: 0,
                key_count: 0,
            })
            .unwrap();
        let mut r = KeyRecord {
            key_id: "cccccccccccccccc".into(),
            key: "MJFG1-zz".into(),
            issuer: "server".into(),
            user_id: 555,
            plan_id: 1,
            plan_name: "Sinov".into(),
            issued_at: 1,
            expires_at: 2,
            limits: Limits {
                max_devices: 1,
                max_connections: 8,
                max_concurrent: 3,
                browser_integration: true,
            },
            revoked: false,
            revoke_reason: None,
            note: String::new(),
            created_via: "bot".into(),
            device_id: String::new(),
            devices: vec![],
        };
        s.apply_remote(&r).unwrap();
        r.key_id = "dddddddddddddddd".into();
        r.user_id = 999;
        s.apply_remote(&r).unwrap();
        assert_eq!(s.list_keys(Some(id)).unwrap().len(), 1);
        assert_eq!(s.list_keys(None).unwrap().len(), 2);
    }

    #[test]
    fn backup_creates_file() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open_in_memory().unwrap();
        let p = dir.path().join("backup.sqlite");
        s.backup_to(&p).unwrap();
        assert!(p.exists());
    }

    #[test]
    fn offline_plans_are_added_once_to_an_old_panel_database() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("p.sqlite");
        {
            // eski baza: faqat 4 ta onlayn tarif, belgi yo'q
            let s = Store::open(&path).unwrap();
            for id in [11u16, 12, 13, 14] {
                s.delete_plan(id).unwrap();
            }
            s.conn()
                .execute(
                    "DELETE FROM settings WHERE key = 'seed:offline_plans_v1'",
                    [],
                )
                .unwrap();
            assert_eq!(s.list_plans().unwrap().len(), 4);
        }
        let s = Store::open(&path).unwrap();
        let ids: Vec<u16> = s.list_plans().unwrap().iter().map(|p| p.id).collect();
        assert_eq!(ids, vec![1, 2, 3, 4, 11, 12, 13, 14]);
        // admin birini o'chirsa, qayta paydo bo'lmaydi
        s.delete_plan(11).unwrap();
        drop(s);
        let s = Store::open(&path).unwrap();
        assert!(!s.list_plans().unwrap().iter().any(|p| p.id == 11));
    }

    #[test]
    fn device_id_is_derived_from_an_offline_key() {
        use mjfg_license::{DeviceId, DevicePayload, Issuer, KeyPair};
        let s = Store::open_in_memory().unwrap();
        let dev = DeviceId::from_hash("1db1b91c22aa0f3d5e6f708192a3b4c5").unwrap();
        let signed = DevicePayload::new(
            Issuer::Admin,
            1,
            13,
            now_secs(),
            0,
            mjfg_license::plan::offline_plans()[2].limits,
            dev,
        )
        .sign(&KeyPair::generate())
        .unwrap();
        let mut k = key("cccccccccccccccc", None);
        k.key = signed.0;
        s.insert_key(&k).unwrap();
        s.insert_key(&key("dddddddddddddddd", None)).unwrap();
        let all = s.list_keys(None).unwrap();
        let dev_ids: Vec<&str> = all.iter().map(|k| k.device_id.as_str()).collect();
        assert!(dev_ids.contains(&dev.to_string().as_str()), "{dev_ids:?}");
        assert!(dev_ids.contains(&""), "{dev_ids:?}");
    }
}
