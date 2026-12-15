//! # mjfg-storage
//!
//! SQLite asosidagi saqlash qatlami:
//! - `jobs`     — yuklashlar tarixi (JSON ko'rinishida `JobInfo`)
//! - `settings` — kalit/qiymat sozlamalar (JSON)
//!
//! Sxema versiyasi `PRAGMA user_version` orqali boshqariladi.

use std::path::Path;
use std::sync::Mutex;

use mjfg_engine::JobInfo;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{de::DeserializeOwned, Serialize};
use thiserror::Error;
use uuid::Uuid;

/// Joriy sxema versiyasi.
pub const SCHEMA_VERSION: i32 = 1;

/// Saqlash xatolari.
#[derive(Debug, Error)]
pub enum StoreError {
    #[error("ma'lumotlar bazasi xatosi: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("JSON xatosi: {0}")]
    Json(#[from] serde_json::Error),
}

pub type Result<T> = std::result::Result<T, StoreError>;

/// Thread-safe SQLite ombori.
pub struct Store {
    conn: Mutex<Connection>,
}

impl Store {
    /// Faylni ochadi (yo'q bo'lsa yaratadi) va migratsiyani bajaradi.
    pub fn open(path: &Path) -> Result<Self> {
        let conn = Connection::open(path)?;
        Self::init(conn)
    }

    /// Xotirada (testlar uchun).
    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self> {
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        let version: i32 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        if version < 1 {
            conn.execute_batch(
                "CREATE TABLE IF NOT EXISTS jobs (
                     id         TEXT PRIMARY KEY,
                     created_at INTEGER NOT NULL,
                     data       TEXT NOT NULL
                 );
                 CREATE INDEX IF NOT EXISTS idx_jobs_created ON jobs(created_at);
                 CREATE TABLE IF NOT EXISTS settings (
                     key   TEXT PRIMARY KEY,
                     value TEXT NOT NULL
                 );",
            )?;
            conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        }
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    fn conn(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Yuklashni qo'shadi yoki yangilaydi.
    pub fn upsert_job(&self, job: &JobInfo) -> Result<()> {
        // Segmentlar xaritasi vaqtinchalik — saqlamaymiz
        let mut slim = job.clone();
        slim.segments.clear();
        let data = serde_json::to_string(&slim)?;
        self.conn().execute(
            "INSERT INTO jobs(id, created_at, data) VALUES (?1, ?2, ?3)
             ON CONFLICT(id) DO UPDATE SET data = excluded.data",
            params![job.id.to_string(), job.created_at as i64, data],
        )?;
        Ok(())
    }

    /// Yuklashni o'chiradi.
    pub fn delete_job(&self, id: Uuid) -> Result<()> {
        self.conn()
            .execute("DELETE FROM jobs WHERE id = ?1", params![id.to_string()])?;
        Ok(())
    }

    /// Barcha yuklashlar (eskidan yangiga). Buzilgan qatorlar o'tkazib yuboriladi.
    pub fn load_jobs(&self) -> Result<Vec<JobInfo>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT data FROM jobs ORDER BY created_at, id")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        let mut out = Vec::new();
        for row in rows {
            if let Ok(job) = serde_json::from_str::<JobInfo>(&row?) {
                out.push(job);
            }
        }
        Ok(out)
    }

    /// Sozlamani o'qiydi.
    pub fn get_setting<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        let raw: Option<String> = self
            .conn()
            .query_row(
                "SELECT value FROM settings WHERE key = ?1",
                params![key],
                |r| r.get(0),
            )
            .optional()?;
        match raw {
            Some(s) => Ok(Some(serde_json::from_str(&s)?)),
            None => Ok(None),
        }
    }

    /// Sozlamani yozadi.
    pub fn set_setting<T: Serialize>(&self, key: &str, value: &T) -> Result<()> {
        let s = serde_json::to_string(value)?;
        self.conn().execute(
            "INSERT INTO settings(key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, s],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mjfg_engine::{JobStatus, RequestContext};

    fn job(created_at: u64) -> JobInfo {
        JobInfo {
            id: Uuid::new_v4(),
            url: "https://example.com/a.zip".into(),
            file_name: Some("a.zip".into()),
            dest_dir: "/tmp".into(),
            status: JobStatus::Paused,
            downloaded: 10,
            total: Some(100),
            speed_bps: 0,
            resumable: true,
            error: None,
            saved_path: None,
            created_at,
            ctx: RequestContext::default(),
            segments: vec![],
        }
    }

    #[test]
    fn upsert_load_and_delete_jobs() {
        let s = Store::open_in_memory().unwrap();
        let (a, mut b) = (job(2), job(1));
        s.upsert_job(&a).unwrap();
        s.upsert_job(&b).unwrap();
        b.downloaded = 50;
        s.upsert_job(&b).unwrap();

        let all = s.load_jobs().unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].id, b.id, "created_at bo'yicha tartiblanmagan");
        assert_eq!(all[0].downloaded, 50);

        s.delete_job(a.id).unwrap();
        assert_eq!(s.load_jobs().unwrap().len(), 1);
    }

    #[test]
    fn settings_round_trip() {
        let s = Store::open_in_memory().unwrap();
        assert_eq!(s.get_setting::<u64>("limit").unwrap(), None);
        s.set_setting("limit", &512u64).unwrap();
        s.set_setting("limit", &1024u64).unwrap();
        assert_eq!(s.get_setting::<u64>("limit").unwrap(), Some(1024));
    }

    #[test]
    fn reopening_file_keeps_data() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("db.sqlite");
        let j = job(1);
        Store::open(&p).unwrap().upsert_job(&j).unwrap();
        assert_eq!(Store::open(&p).unwrap().load_jobs().unwrap()[0].id, j.id);
    }
}
