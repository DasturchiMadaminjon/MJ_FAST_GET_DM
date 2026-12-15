//! SQLite ombori.

use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use mjfg_license::api::{DeviceRecord, KeyRecord, Stats};
use mjfg_license::plan::default_plans;
use mjfg_license::{now_secs, PlanTemplate};
use rusqlite::{params, Connection, OptionalExtension, Row};

pub type DbResult<T> = Result<T, rusqlite::Error>;

/// Telegram foydalanuvchisi.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BotUser {
    pub tg_id: i64,
    pub username: Option<String>,
    pub first_name: String,
}

/// Buyurtma.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Order {
    pub id: i64,
    pub tg_id: i64,
    pub plan_code: String,
    pub status: String,
    pub created_at: u64,
    pub key_id: Option<String>,
}

pub struct Db {
    conn: Mutex<Connection>,
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS plans (
    id   INTEGER PRIMARY KEY,
    code TEXT UNIQUE NOT NULL,
    data TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS keys (
    key_id        TEXT PRIMARY KEY,
    key           TEXT NOT NULL,
    issuer        TEXT NOT NULL,
    user_id       INTEGER NOT NULL,
    plan_id       INTEGER NOT NULL,
    plan_name     TEXT NOT NULL,
    issued_at     INTEGER NOT NULL,
    expires_at    INTEGER NOT NULL,
    limits        TEXT NOT NULL,
    revoked       INTEGER NOT NULL DEFAULT 0,
    revoke_reason TEXT,
    note          TEXT NOT NULL DEFAULT '',
    created_via   TEXT NOT NULL,
    created_at    INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_keys_user ON keys(user_id);
CREATE TABLE IF NOT EXISTS devices (
    key_id      TEXT NOT NULL REFERENCES keys(key_id) ON DELETE CASCADE,
    device_hash TEXT NOT NULL,
    device_name TEXT NOT NULL,
    app_version TEXT NOT NULL,
    first_seen  INTEGER NOT NULL,
    last_seen   INTEGER NOT NULL,
    last_ip     TEXT,
    PRIMARY KEY (key_id, device_hash)
);
CREATE TABLE IF NOT EXISTS users (
    tg_id      INTEGER PRIMARY KEY,
    username   TEXT,
    first_name TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    last_seen  INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS orders (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    tg_id      INTEGER NOT NULL,
    plan_code  TEXT NOT NULL,
    status     TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    decided_at INTEGER,
    decided_by INTEGER,
    key_id     TEXT
);
CREATE TABLE IF NOT EXISTS audit (
    id      INTEGER PRIMARY KEY AUTOINCREMENT,
    ts      INTEGER NOT NULL,
    actor   TEXT NOT NULL,
    action  TEXT NOT NULL,
    details TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS kv (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
";

fn row_to_key(r: &Row<'_>) -> DbResult<KeyRecord> {
    let limits: String = r.get("limits")?;
    Ok(KeyRecord {
        key_id: r.get("key_id")?,
        key: r.get("key")?,
        issuer: r.get("issuer")?,
        user_id: r.get::<_, i64>("user_id")? as u64,
        plan_id: r.get::<_, i64>("plan_id")? as u16,
        plan_name: r.get("plan_name")?,
        issued_at: r.get::<_, i64>("issued_at")? as u64,
        expires_at: r.get::<_, i64>("expires_at")? as u64,
        limits: serde_json::from_str(&limits).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        revoked: r.get::<_, i64>("revoked")? != 0,
        revoke_reason: r.get("revoke_reason")?,
        note: r.get("note")?,
        created_via: r.get("created_via")?,
        devices: Vec::new(),
    })
}

fn row_to_order(r: &Row<'_>) -> DbResult<Order> {
    Ok(Order {
        id: r.get("id")?,
        tg_id: r.get("tg_id")?,
        plan_code: r.get("plan_code")?,
        status: r.get("status")?,
        created_at: r.get::<_, i64>("created_at")? as u64,
        key_id: r.get("key_id")?,
    })
}

impl Db {
    pub fn open(path: &Path) -> DbResult<Self> {
        Self::init(Connection::open(path)?)
    }

    #[cfg(test)]
    pub fn open_in_memory() -> DbResult<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> DbResult<Self> {
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.pragma_update(None, "busy_timeout", 5000)?;
        conn.execute_batch(SCHEMA)?;
        let db = Self {
            conn: Mutex::new(conn),
        };
        if db.list_plans()?.is_empty() {
            for p in default_plans() {
                db.upsert_plan(&p)?;
            }
        }
        Ok(db)
    }

    pub fn conn(&self) -> MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|p| p.into_inner())
    }

    // ── tariflar ──
    pub fn upsert_plan(&self, p: &PlanTemplate) -> DbResult<()> {
        let data = serde_json::to_string(p).unwrap_or_default();
        self.conn().execute(
            "INSERT INTO plans(id, code, data) VALUES (?1, ?2, ?3)
             ON CONFLICT(id) DO UPDATE SET code = excluded.code, data = excluded.data",
            params![p.id, p.code, data],
        )?;
        Ok(())
    }

    pub fn list_plans(&self) -> DbResult<Vec<PlanTemplate>> {
        let conn = self.conn();
        let mut st = conn.prepare("SELECT data FROM plans ORDER BY id")?;
        let rows = st.query_map([], |r| r.get::<_, String>(0))?;
        Ok(rows
            .filter_map(|r| r.ok())
            .filter_map(|s| serde_json::from_str(&s).ok())
            .collect())
    }

    pub fn plan_by_code(&self, code: &str) -> DbResult<Option<PlanTemplate>> {
        Ok(self.list_plans()?.into_iter().find(|p| p.code == code))
    }

    pub fn plan_by_id(&self, id: u16) -> DbResult<Option<PlanTemplate>> {
        Ok(self.list_plans()?.into_iter().find(|p| p.id == id))
    }

    // ── kalitlar ──
    /// Yangi kalit. Mavjud bo'lsa — `false` (o'zgartirmaydi).
    pub fn insert_key(&self, k: &KeyRecord) -> DbResult<bool> {
        let limits = serde_json::to_string(&k.limits).unwrap_or_default();
        let n = self.conn().execute(
            "INSERT OR IGNORE INTO keys(key_id, key, issuer, user_id, plan_id, plan_name, issued_at,
                 expires_at, limits, revoked, revoke_reason, note, created_via, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
            params![
                k.key_id,
                k.key,
                k.issuer,
                k.user_id as i64,
                k.plan_id,
                k.plan_name,
                k.issued_at as i64,
                k.expires_at as i64,
                limits,
                i64::from(k.revoked),
                k.revoke_reason,
                k.note,
                k.created_via,
                now_secs() as i64
            ],
        )?;
        Ok(n == 1)
    }

    pub fn get_key(&self, key_id: &str) -> DbResult<Option<KeyRecord>> {
        let rec = self
            .conn()
            .query_row(
                "SELECT * FROM keys WHERE key_id = ?1",
                params![key_id],
                row_to_key,
            )
            .optional()?;
        match rec {
            Some(mut r) => {
                r.devices = self.devices(&r.key_id)?;
                Ok(Some(r))
            }
            None => Ok(None),
        }
    }

    pub fn list_keys(&self, user_id: Option<u64>) -> DbResult<Vec<KeyRecord>> {
        let mut out = {
            let conn = self.conn();
            let mut st = match user_id {
                Some(_) => {
                    conn.prepare("SELECT * FROM keys WHERE user_id = ?1 ORDER BY issued_at DESC")?
                }
                None => conn.prepare("SELECT * FROM keys ORDER BY issued_at DESC")?,
            };
            let rows = match user_id {
                Some(u) => st
                    .query_map(params![u as i64], row_to_key)?
                    .collect::<DbResult<Vec<_>>>()?,
                None => st
                    .query_map([], row_to_key)?
                    .collect::<DbResult<Vec<_>>>()?,
            };
            rows
        };
        for k in &mut out {
            k.devices = self.devices(&k.key_id)?;
        }
        Ok(out)
    }

    pub fn set_revoked(&self, key_id: &str, revoked: bool, reason: Option<&str>) -> DbResult<bool> {
        let n = self.conn().execute(
            "UPDATE keys SET revoked = ?2, revoke_reason = ?3 WHERE key_id = ?1",
            params![key_id, i64::from(revoked), reason],
        )?;
        Ok(n == 1)
    }

    // ── qurilmalar ──
    pub fn devices(&self, key_id: &str) -> DbResult<Vec<DeviceRecord>> {
        let conn = self.conn();
        let mut st = conn.prepare(
            "SELECT device_hash, device_name, app_version, first_seen, last_seen
             FROM devices WHERE key_id = ?1 ORDER BY first_seen",
        )?;
        let rows = st.query_map(params![key_id], |r| {
            Ok(DeviceRecord {
                device_hash: r.get(0)?,
                device_name: r.get(1)?,
                app_version: r.get(2)?,
                first_seen: r.get::<_, i64>(3)? as u64,
                last_seen: r.get::<_, i64>(4)? as u64,
            })
        })?;
        rows.collect()
    }

    /// Qurilmani ro'yxatga oladi yoki yangilaydi. Limit oshsa — `Ok(false)`.
    /// Tekshiruv va yozish bitta tranzaksiyada (poyga holati yo'q).
    pub fn register_device(
        &self,
        key_id: &str,
        device_hash: &str,
        device_name: &str,
        app_version: &str,
        ip: &str,
        max_devices: u8,
    ) -> DbResult<bool> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let now = now_secs() as i64;
        let exists: bool = tx
            .query_row(
                "SELECT 1 FROM devices WHERE key_id = ?1 AND device_hash = ?2",
                params![key_id, device_hash],
                |_| Ok(()),
            )
            .optional()?
            .is_some();
        if exists {
            tx.execute(
                "UPDATE devices SET device_name = ?3, app_version = ?4, last_seen = ?5, last_ip = ?6
                 WHERE key_id = ?1 AND device_hash = ?2",
                params![key_id, device_hash, device_name, app_version, now, ip],
            )?;
        } else {
            let count: i64 = tx.query_row(
                "SELECT COUNT(*) FROM devices WHERE key_id = ?1",
                params![key_id],
                |r| r.get(0),
            )?;
            if count >= i64::from(max_devices) {
                return Ok(false);
            }
            tx.execute(
                "INSERT INTO devices(key_id, device_hash, device_name, app_version, first_seen, last_seen, last_ip)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?5, ?6)",
                params![key_id, device_hash, device_name, app_version, now, ip],
            )?;
        }
        tx.commit()?;
        Ok(true)
    }

    /// Faqat mavjud qurilmani yangilaydi. Yo'q bo'lsa — `false`.
    pub fn touch_device(
        &self,
        key_id: &str,
        device_hash: &str,
        app_version: &str,
        ip: &str,
    ) -> DbResult<bool> {
        let n = self.conn().execute(
            "UPDATE devices SET last_seen = ?3, app_version = ?4, last_ip = ?5
             WHERE key_id = ?1 AND device_hash = ?2",
            params![key_id, device_hash, now_secs() as i64, app_version, ip],
        )?;
        Ok(n == 1)
    }

    pub fn remove_device(&self, key_id: &str, device_hash: &str) -> DbResult<bool> {
        let n = self.conn().execute(
            "DELETE FROM devices WHERE key_id = ?1 AND device_hash = ?2",
            params![key_id, device_hash],
        )?;
        Ok(n == 1)
    }

    pub fn remove_all_devices(&self, key_id: &str) -> DbResult<usize> {
        self.conn()
            .execute("DELETE FROM devices WHERE key_id = ?1", params![key_id])
    }

    // ── foydalanuvchilar ──
    pub fn upsert_user(&self, u: &BotUser) -> DbResult<()> {
        let now = now_secs() as i64;
        self.conn().execute(
            "INSERT INTO users(tg_id, username, first_name, created_at, last_seen) VALUES (?1, ?2, ?3, ?4, ?4)
             ON CONFLICT(tg_id) DO UPDATE SET username = excluded.username,
                 first_name = excluded.first_name, last_seen = excluded.last_seen",
            params![u.tg_id, u.username, u.first_name, now],
        )?;
        Ok(())
    }

    pub fn get_user(&self, tg_id: i64) -> DbResult<Option<BotUser>> {
        self.conn()
            .query_row(
                "SELECT tg_id, username, first_name FROM users WHERE tg_id = ?1",
                params![tg_id],
                |r| {
                    Ok(BotUser {
                        tg_id: r.get(0)?,
                        username: r.get(1)?,
                        first_name: r.get(2)?,
                    })
                },
            )
            .optional()
    }

    // ── buyurtmalar ──
    pub fn create_order(&self, tg_id: i64, plan_code: &str) -> DbResult<i64> {
        let conn = self.conn();
        conn.execute(
            "INSERT INTO orders(tg_id, plan_code, status, created_at) VALUES (?1, ?2, 'pending', ?3)",
            params![tg_id, plan_code, now_secs() as i64],
        )?;
        Ok(conn.last_insert_rowid())
    }

    pub fn get_order(&self, id: i64) -> DbResult<Option<Order>> {
        self.conn()
            .query_row(
                "SELECT * FROM orders WHERE id = ?1",
                params![id],
                row_to_order,
            )
            .optional()
    }

    pub fn pending_orders(&self) -> DbResult<Vec<Order>> {
        let conn = self.conn();
        let mut st = conn.prepare("SELECT * FROM orders WHERE status = 'pending' ORDER BY id")?;
        let rows = st.query_map([], row_to_order)?;
        rows.collect()
    }

    pub fn latest_pending_order(&self, tg_id: i64) -> DbResult<Option<Order>> {
        self.conn()
            .query_row(
                "SELECT * FROM orders WHERE tg_id = ?1 AND status = 'pending' ORDER BY id DESC LIMIT 1",
                params![tg_id],
                row_to_order,
            )
            .optional()
    }

    /// Buyurtmani faqat `pending` holatdan o'zgartiradi (ikki marta tasdiqlashdan himoya).
    pub fn decide_order(
        &self,
        id: i64,
        status: &str,
        by: i64,
        key_id: Option<&str>,
    ) -> DbResult<bool> {
        let n = self.conn().execute(
            "UPDATE orders SET status = ?2, decided_at = ?3, decided_by = ?4, key_id = ?5
             WHERE id = ?1 AND status = 'pending'",
            params![id, status, now_secs() as i64, by, key_id],
        )?;
        Ok(n == 1)
    }

    pub fn set_order_key(&self, id: i64, key_id: &str) -> DbResult<()> {
        self.conn().execute(
            "UPDATE orders SET key_id = ?2 WHERE id = ?1",
            params![id, key_id],
        )?;
        Ok(())
    }

    // ── audit, kv, statistika ──
    pub fn audit(&self, actor: &str, action: &str, details: &str) {
        let _ = self.conn().execute(
            "INSERT INTO audit(ts, actor, action, details) VALUES (?1, ?2, ?3, ?4)",
            params![now_secs() as i64, actor, action, details],
        );
    }

    pub fn kv_get(&self, key: &str) -> DbResult<Option<String>> {
        self.conn()
            .query_row("SELECT value FROM kv WHERE key = ?1", params![key], |r| {
                r.get(0)
            })
            .optional()
    }

    pub fn kv_set(&self, key: &str, value: &str) -> DbResult<()> {
        self.conn().execute(
            "INSERT INTO kv(key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    pub fn stats(&self) -> DbResult<Stats> {
        let conn = self.conn();
        let now = now_secs() as i64;
        let one = |sql: &str| -> DbResult<u64> {
            conn.query_row(sql, [], |r| r.get::<_, i64>(0))
                .map(|v| v as u64)
        };
        let expired: i64 = conn.query_row(
            "SELECT COUNT(*) FROM keys WHERE revoked = 0 AND expires_at != 0 AND expires_at <= ?1",
            params![now],
            |r| r.get(0),
        )?;
        let seen: i64 = conn.query_row(
            "SELECT COUNT(*) FROM devices WHERE last_seen >= ?1",
            params![now - 86_400],
            |r| r.get(0),
        )?;
        let total = one("SELECT COUNT(*) FROM keys")?;
        let revoked = one("SELECT COUNT(*) FROM keys WHERE revoked = 1")?;
        Ok(Stats {
            keys_total: total,
            keys_revoked: revoked,
            keys_expired: expired as u64,
            keys_active: total.saturating_sub(revoked + expired as u64),
            devices_total: one("SELECT COUNT(*) FROM devices")?,
            devices_seen_24h: seen as u64,
            users_total: one("SELECT COUNT(*) FROM users")?,
            orders_pending: one("SELECT COUNT(*) FROM orders WHERE status = 'pending'")?,
        })
    }
}
