//! Diskka yozish: oldindan joy ajratish va offset bo'yicha yozish.

use std::io::SeekFrom;
use std::path::Path;

use tokio::fs::{File, OpenOptions};
use tokio::io::{AsyncSeekExt, AsyncWriteExt};

use crate::error::Result;

/// Faylni kerakli hajmda yaratadi (mavjud bo'lsa hajmini to'g'rilaydi).
pub async fn preallocate(path: &Path, size: u64) -> Result<()> {
    let f = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)
        .await?;
    f.set_len(size).await?;
    f.sync_all().await?;
    Ok(())
}

/// Har bir worker o'z `PartWriter`iga ega (alohida fayl deskriptori).
#[derive(Debug)]
pub struct PartWriter {
    file: File,
}

impl PartWriter {
    /// Mavjud `.part` faylni yozish uchun ochadi (kesmaydi).
    pub async fn open(path: &Path) -> Result<Self> {
        let file = OpenOptions::new().write(true).open(path).await?;
        Ok(Self { file })
    }

    /// Ketma-ket yozish uchun yangi fayl yaratadi (bitta oqim rejimi).
    pub async fn create_truncated(path: &Path) -> Result<Self> {
        let file = File::create(path).await?;
        Ok(Self { file })
    }

    /// `offset` ga `buf` ni yozadi.
    pub async fn write_at(&mut self, offset: u64, buf: &[u8]) -> Result<()> {
        self.file.seek(SeekFrom::Start(offset)).await?;
        self.file.write_all(buf).await?;
        Ok(())
    }

    /// Buferni diskka tushiradi.
    pub async fn flush(&mut self) -> Result<()> {
        self.file.flush().await?;
        self.file.sync_data().await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn writes_at_offsets_in_any_order() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("f.part");
        preallocate(&p, 10).await.unwrap();
        let mut a = PartWriter::open(&p).await.unwrap();
        let mut b = PartWriter::open(&p).await.unwrap();
        b.write_at(5, b"WORLD").await.unwrap();
        a.write_at(0, b"HELLO").await.unwrap();
        a.flush().await.unwrap();
        b.flush().await.unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"HELLOWORLD");
    }

    #[tokio::test]
    async fn preallocate_keeps_existing_content() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("f.part");
        std::fs::write(&p, b"abc").unwrap();
        preallocate(&p, 5).await.unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"abc\0\0");
    }
}
