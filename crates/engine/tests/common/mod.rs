//! Integratsion testlar uchun minimal HTTP/1.1 server.
//!
//! Imkoniyatlar: Range, ETag, Content-Disposition, ulanishni "uzish"
//! (flaky), Range'siz rejim, sekin javob.

#![allow(dead_code)]

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

#[derive(Clone, Default)]
pub struct ServerOpts {
    /// Range qo'llanmasin.
    pub no_range: bool,
    /// Dastlabki N ta Range javobini yarmida uzish.
    pub drop_first_n: usize,
    /// Har bir 64KB bo'lakdan keyin kutish.
    pub chunk_delay: Option<Duration>,
    /// Content-Disposition nomi.
    pub disposition: Option<String>,
}

pub struct TestServer {
    pub url: String,
    pub data: Arc<Mutex<Vec<u8>>>,
    pub etag: Arc<Mutex<String>>,
    pub bytes_served: Arc<AtomicU64>,
    pub requests: Arc<AtomicUsize>,
}

pub fn random_data(len: usize, seed: u64) -> Vec<u8> {
    let mut x = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
    (0..len)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x & 0xff) as u8
        })
        .collect()
}

pub fn sha256(data: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(data))
}

impl TestServer {
    pub async fn start(data: Vec<u8>, opts: ServerOpts) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let data = Arc::new(Mutex::new(data));
        let etag = Arc::new(Mutex::new("\"v1\"".to_string()));
        let bytes_served = Arc::new(AtomicU64::new(0));
        let requests = Arc::new(AtomicUsize::new(0));
        let drops_left = Arc::new(AtomicUsize::new(opts.drop_first_n));

        let (d, e, b, r) = (
            data.clone(),
            etag.clone(),
            bytes_served.clone(),
            requests.clone(),
        );
        tokio::spawn(async move {
            loop {
                let Ok((sock, _)) = listener.accept().await else {
                    return;
                };
                let (d, e, b, r, o, dl) = (
                    d.clone(),
                    e.clone(),
                    b.clone(),
                    r.clone(),
                    opts.clone(),
                    drops_left.clone(),
                );
                tokio::spawn(async move {
                    let _ = handle(sock, d, e, b, r, o, dl).await;
                });
            }
        });

        Self {
            url: format!("http://{addr}/files/test%20file.bin?sig=abc"),
            data,
            etag,
            bytes_served,
            requests,
        }
    }

    pub fn set_data(&self, data: Vec<u8>, etag: &str) {
        *self.data.lock().unwrap() = data;
        *self.etag.lock().unwrap() = etag.to_string();
    }
}

async fn handle(
    mut sock: TcpStream,
    data: Arc<Mutex<Vec<u8>>>,
    etag: Arc<Mutex<String>>,
    served: Arc<AtomicU64>,
    requests: Arc<AtomicUsize>,
    opts: ServerOpts,
    drops_left: Arc<AtomicUsize>,
) -> std::io::Result<()> {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 4096];
    loop {
        let n = sock.read(&mut tmp).await?;
        if n == 0 {
            return Ok(());
        }
        buf.extend_from_slice(&tmp[..n]);
        if buf.windows(4).any(|w| w == b"\r\n\r\n") {
            break;
        }
    }
    requests.fetch_add(1, Ordering::SeqCst);
    let req = String::from_utf8_lossy(&buf).to_string();
    let range = req.lines().find_map(|l| {
        let (k, v) = l.split_once(':')?;
        if k.eq_ignore_ascii_case("range") {
            Some(v.trim().to_string())
        } else {
            None
        }
    });

    let body_all = data.lock().unwrap().clone();
    let etag = etag.lock().unwrap().clone();
    let total = body_all.len() as u64;
    let disp = opts
        .disposition
        .as_ref()
        .map(|n| format!("Content-Disposition: attachment; filename=\"{n}\"\r\n"))
        .unwrap_or_default();

    let (status, start, end) = match (&range, opts.no_range) {
        (Some(r), false) => {
            let spec = r.trim_start_matches("bytes=");
            let (a, b) = spec.split_once('-').unwrap();
            let a: u64 = a.parse().unwrap();
            let b: u64 = if b.is_empty() {
                total - 1
            } else {
                b.parse::<u64>().unwrap().min(total - 1)
            };
            ("206 Partial Content", a, b)
        }
        _ => ("200 OK", 0, total - 1),
    };
    let len = end - start + 1;
    let mut head = format!(
        "HTTP/1.1 {status}\r\nContent-Length: {len}\r\nETag: {etag}\r\nConnection: close\r\n{disp}"
    );
    if status.starts_with("206") {
        head.push_str(&format!("Content-Range: bytes {start}-{end}/{total}\r\n"));
    }
    if !opts.no_range {
        head.push_str("Accept-Ranges: bytes\r\n");
    }
    head.push_str("\r\n");
    sock.write_all(head.as_bytes()).await?;

    let body = &body_all[start as usize..=end as usize];
    let should_drop = status.starts_with("206")
        && len > 1
        && drops_left
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |v| v.checked_sub(1))
            .is_ok();
    let limit = if should_drop {
        body.len() / 2
    } else {
        body.len()
    };

    for chunk in body[..limit].chunks(64 * 1024) {
        if sock.write_all(chunk).await.is_err() {
            return Ok(()); // mijoz ulanishni yopdi
        }
        served.fetch_add(chunk.len() as u64, Ordering::SeqCst);
        if let Some(d) = opts.chunk_delay {
            tokio::time::sleep(d).await;
        }
    }
    if should_drop {
        let _ = sock.shutdown().await;
        return Ok(());
    }
    sock.flush().await?;
    Ok(())
}
