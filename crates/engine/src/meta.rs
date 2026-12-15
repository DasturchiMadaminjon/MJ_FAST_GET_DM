//! `.mjfg.meta` — davom ettirish (resume) uchun holat fayli.
//!
//! Atomik yoziladi: avval `.tmp` ga, keyin `rename`. Shuning uchun dastur
//! qulasa ham meta fayl yarim yozilgan holda qolmaydi.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{EngineError, Result};
use crate::probe::ProbeInfo;
use crate::segmenter::SegmentTable;

/// Meta format versiyasi.
pub const META_VERSION: u32 = 1;

/// Davom ettirish uchun kerakli barcha ma'lumot.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct MetaFile {
    pub version: u32,
    pub url: String,
    pub final_url: String,
    pub file_name: String,
    pub size: u64,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub table: SegmentTable,
}

impl MetaFile {
    /// Probe natijasidan yangi meta yaratadi.
    pub fn new(url: &str, info: &ProbeInfo, file_name: &str, table: SegmentTable) -> Self {
        Self {
            version: META_VERSION,
            url: url.to_string(),
            final_url: info.final_url.clone(),
            file_name: file_name.to_string(),
            size: info.size.unwrap_or(0),
            etag: info.etag.clone(),
            last_modified: info.last_modified.clone(),
            table,
        }
    }

    /// Serverdagi fayl o'zgarmaganmi (hajm, ETag, Last-Modified).
    pub fn matches(&self, info: &ProbeInfo) -> bool {
        if self.version != META_VERSION || Some(self.size) != info.size {
            return false;
        }
        if let (Some(a), Some(b)) = (&self.etag, &info.etag) {
            if a != b {
                return false;
            }
        }
        if let (Some(a), Some(b)) = (&self.last_modified, &info.last_modified) {
            if a != b {
                return false;
            }
        }
        true
    }

    /// Faylni o'qiydi. Fayl yo'q bo'lsa — `Ok(None)`.
    pub async fn load(path: &Path) -> Result<Option<Self>> {
        match tokio::fs::read(path).await {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map(Some)
                .map_err(|e| EngineError::Meta(e.to_string())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    /// Atomik saqlash.
    pub async fn save_atomic(&self, path: &Path) -> Result<()> {
        let tmp = tmp_path(path);
        let json = serde_json::to_vec_pretty(self).map_err(|e| EngineError::Meta(e.to_string()))?;
        tokio::fs::write(&tmp, json).await?;
        tokio::fs::rename(&tmp, path).await?;
        Ok(())
    }
}

fn tmp_path(path: &Path) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(".tmp");
    PathBuf::from(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(size: u64, etag: Option<&str>) -> ProbeInfo {
        ProbeInfo {
            final_url: "https://x/f".into(),
            size: Some(size),
            accept_ranges: true,
            etag: etag.map(str::to_string),
            last_modified: None,
            file_name: "f".into(),
        }
    }

    #[tokio::test]
    async fn save_and_load_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.mjfg.meta");
        let m = MetaFile::new(
            "https://x/f",
            &info(100, Some("e1")),
            "f",
            SegmentTable::new(100, 2),
        );
        m.save_atomic(&p).await.unwrap();
        assert_eq!(MetaFile::load(&p).await.unwrap(), Some(m));
        assert!(!tmp_path(&p).exists());
    }

    #[tokio::test]
    async fn load_missing_returns_none_and_corrupt_returns_error() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("x.meta");
        assert_eq!(MetaFile::load(&p).await.unwrap(), None);
        tokio::fs::write(&p, b"{not json").await.unwrap();
        assert!(matches!(
            MetaFile::load(&p).await,
            Err(EngineError::Meta(_))
        ));
    }

    #[test]
    fn matches_detects_changed_etag_and_size() {
        let m = MetaFile::new("u", &info(100, Some("e1")), "f", SegmentTable::new(100, 1));
        assert!(m.matches(&info(100, Some("e1"))));
        assert!(m.matches(&info(100, None)));
        assert!(!m.matches(&info(100, Some("e2"))));
        assert!(!m.matches(&info(101, Some("e1"))));
    }
}
