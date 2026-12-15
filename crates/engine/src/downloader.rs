//! Orkestrator: probe → segmentlar → worker'lar → yig'ish → yakunlash.
//!
//! ```text
//! run()
//!  ├─ probe()                      server ma'lumotlari
//!  ├─ meta mavjud va mos?  ── ha ─► segmentlarni tiklash (resume)
//!  │                       └ yo'q ► yangi jadval + preallocate
//!  ├─ N ta worker (tokio task)     har biri: assign → GET Range → reserve/write/advance
//!  ├─ progress task                har 500 ms: tezlik, UI hodisasi, meta saqlash
//!  └─ yakun: .part → asl nom, .meta o'chiriladi
//! ```

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::StreamExt;
use reqwest::header::RANGE;
use reqwest::StatusCode;
use serde::{Deserialize, Serialize};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;
use tracing::{debug, info, warn};

use crate::config::{EngineConfig, RequestContext, MAX_WRITE};
use crate::error::{EngineError, Result};
use crate::filename;
use crate::meta::MetaFile;
use crate::probe::{self, ProbeInfo};
use crate::rate_limiter::RateLimiter;
use crate::segmenter::{SegmentTable, SegmentView};
use crate::writer::{self, PartWriter};

/// Vaqtinchalik fayl kengaytmasi.
pub const PART_EXT: &str = ".mjfg.part";
/// Meta fayl kengaytmasi.
pub const META_EXT: &str = ".mjfg.meta";

const PROGRESS_TICK: Duration = Duration::from_millis(500);

/// Yuklash so'rovi.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct DownloadRequest {
    pub url: String,
    pub dest_dir: PathBuf,
    /// Foydalanuvchi bergan nom (bo'lmasa server/URL'dan olinadi).
    pub file_name: Option<String>,
    #[serde(default)]
    pub ctx: RequestContext,
}

/// Progress hodisasi.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Progress {
    pub file_name: String,
    pub downloaded: u64,
    pub total: Option<u64>,
    pub speed_bps: u64,
    pub active_connections: usize,
    pub resumable: bool,
    pub segments: Vec<SegmentView>,
}

/// Progress callback turi.
pub type ProgressFn = Arc<dyn Fn(Progress) + Send + Sync>;

/// Yuklovchi: HTTP mijoz + umumiy tezlik cheklovchi.
#[derive(Clone)]
pub struct Downloader {
    client: reqwest::Client,
    limiter: Arc<RateLimiter>,
}

impl Downloader {
    /// Yangi yuklovchi.
    pub fn new(config: &EngineConfig, limiter: Arc<RateLimiter>) -> Result<Self> {
        Ok(Self {
            client: config.build_client()?,
            limiter,
        })
    }

    /// Umumiy tezlik cheklovchi.
    pub fn limiter(&self) -> &Arc<RateLimiter> {
        &self.limiter
    }

    /// Faqat probe.
    pub async fn probe(
        &self,
        cfg: &EngineConfig,
        url: &str,
        ctx: &RequestContext,
    ) -> Result<ProbeInfo> {
        probe::probe(&self.client, url, ctx, &cfg.user_agent).await
    }

    /// To'liq yuklash. Muvaffaqiyatli bo'lsa — yakuniy fayl yo'li.
    ///
    /// `cancel` bekor qilinsa `EngineError::Cancelled` qaytadi va (Range
    /// qo'llansa) holat `.mjfg.meta` ga saqlanadi — keyin davom ettirish mumkin.
    pub async fn run(
        &self,
        cfg: &EngineConfig,
        req: DownloadRequest,
        on_progress: ProgressFn,
        cancel: CancellationToken,
    ) -> Result<PathBuf> {
        let cfg = cfg.clone().validated();
        let info = self.probe(&cfg, &req.url, &req.ctx).await?;
        let name = req
            .file_name
            .as_deref()
            .map(filename::sanitize)
            .unwrap_or_else(|| info.file_name.clone());

        tokio::fs::create_dir_all(&req.dest_dir).await?;
        let part = req.dest_dir.join(format!("{name}{PART_EXT}"));
        let meta = req.dest_dir.join(format!("{name}{META_EXT}"));
        info!(url = %req.url, file = %name, size = ?info.size, ranges = info.accept_ranges, "yuklash boshlandi");

        match info.size {
            Some(size) if info.accept_ranges && size > 0 => {
                self.run_segmented(
                    &cfg,
                    &req,
                    &info,
                    &name,
                    &part,
                    &meta,
                    size,
                    on_progress,
                    cancel,
                )
                .await
            }
            _ => {
                self.run_single(&cfg, &req, &info, &name, &part, on_progress, cancel)
                    .await
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn run_segmented(
        &self,
        cfg: &EngineConfig,
        req: &DownloadRequest,
        info: &ProbeInfo,
        name: &str,
        part: &Path,
        meta_path: &Path,
        size: u64,
        on_progress: ProgressFn,
        cancel: CancellationToken,
    ) -> Result<PathBuf> {
        // 1. Resume yoki yangi boshlash
        let existing = MetaFile::load(meta_path).await.unwrap_or_else(|e| {
            warn!(error = %e, "meta fayl o'qilmadi, yangidan boshlanadi");
            None
        });
        let table = match existing {
            Some(m) if m.matches(info) && part.exists() => {
                info!(
                    downloaded = m.table.downloaded(),
                    "davom ettirilmoqda (resume)"
                );
                let mut t = m.table;
                t.release_all();
                t
            }
            other => {
                if other.is_some() {
                    warn!("serverdagi fayl o'zgargan — yuklash boshidan boshlanadi");
                }
                let _ = tokio::fs::remove_file(part).await;
                writer::preallocate(part, size).await?;
                let parts = SegmentTable::initial_parts(size, cfg.connections, cfg.min_split_bytes);
                SegmentTable::new(size, parts)
            }
        };

        let table = Arc::new(Mutex::new(table));
        let mut meta = MetaFile::new(&req.url, info, name, SegmentTable::default());
        save_meta(&mut meta, &table, meta_path).await?;

        // 2. Progress + meta saqlash vazifasi
        let stop_progress = CancellationToken::new();
        let progress_task = tokio::spawn(progress_loop(
            ProgressSource::Table(table.clone()),
            name.to_string(),
            Some(size),
            true,
            on_progress.clone(),
            Some((meta.clone(), meta_path.to_path_buf())),
            stop_progress.clone(),
        ));

        // 3. Worker'lar
        let ctx = WorkerCtx {
            client: self.client.clone(),
            url: info.final_url.clone(),
            req_ctx: req.ctx.clone(),
            user_agent: cfg.user_agent.clone(),
            part: part.to_path_buf(),
            table: table.clone(),
            limiter: self.limiter.clone(),
            cancel: cancel.clone(),
            min_split: cfg.min_split_bytes,
            max_retries: cfg.max_retries,
        };
        let mut handles = Vec::with_capacity(cfg.connections);
        for id in 0..cfg.connections {
            handles.push(tokio::spawn(worker(id, ctx.clone())));
        }
        let mut first_err: Option<EngineError> = None;
        for h in handles {
            match h.await {
                Ok(Ok(())) => {}
                Ok(Err(e)) => {
                    if first_err.is_none() {
                        first_err = Some(e);
                    }
                }
                Err(join) => {
                    if first_err.is_none() {
                        first_err = Some(EngineError::Io(std::io::Error::other(join.to_string())));
                    }
                }
            }
        }

        // 4. Yakunlash
        stop_progress.cancel();
        let _ = progress_task.await;
        save_meta(&mut meta, &table, meta_path).await?;

        if cancel.is_cancelled() {
            return Err(EngineError::Cancelled);
        }
        let (complete, downloaded) = {
            let t = lock(&table);
            (t.is_complete(), t.downloaded())
        };
        if !complete {
            return Err(first_err.unwrap_or(EngineError::Incomplete {
                downloaded,
                total: size,
            }));
        }

        let final_path = finalize(part, &req.dest_dir, name).await?;
        let _ = tokio::fs::remove_file(meta_path).await;
        let view = lock(&table).view();
        on_progress(Progress {
            file_name: name.to_string(),
            downloaded: size,
            total: Some(size),
            speed_bps: 0,
            active_connections: 0,
            resumable: true,
            segments: view,
        });
        info!(path = %final_path.display(), "yuklash tugadi");
        Ok(final_path)
    }

    #[allow(clippy::too_many_arguments)]
    async fn run_single(
        &self,
        cfg: &EngineConfig,
        req: &DownloadRequest,
        info: &ProbeInfo,
        name: &str,
        part: &Path,
        on_progress: ProgressFn,
        cancel: CancellationToken,
    ) -> Result<PathBuf> {
        info!("server Range'ni qo'llamaydi — bitta oqim rejimi (resume imkonsiz)");
        let counter = Arc::new(AtomicU64::new(0));
        let stop_progress = CancellationToken::new();
        let progress_task = tokio::spawn(progress_loop(
            ProgressSource::Counter(counter.clone()),
            name.to_string(),
            info.size,
            false,
            on_progress.clone(),
            None,
            stop_progress.clone(),
        ));

        let result = async {
            let mut w = PartWriter::create_truncated(part).await?;
            let resp = req
                .ctx
                .apply(self.client.get(&info.final_url), &cfg.user_agent)
                .send()
                .await?;
            if !resp.status().is_success() {
                return Err(EngineError::BadStatus(resp.status().as_u16()));
            }
            let mut stream = resp.bytes_stream();
            let mut pos = 0u64;
            loop {
                let next = tokio::select! {
                    _ = cancel.cancelled() => return Err(EngineError::Cancelled),
                    n = stream.next() => n,
                };
                let Some(chunk) = next else { break };
                let chunk = chunk?;
                for piece in chunk.chunks(MAX_WRITE) {
                    self.limiter.acquire(piece.len()).await;
                    w.write_at(pos, piece).await?;
                    pos += piece.len() as u64;
                    counter.store(pos, Ordering::Relaxed);
                }
            }
            w.flush().await?;
            if let Some(expected) = info.size {
                if pos != expected {
                    return Err(EngineError::Incomplete {
                        downloaded: pos,
                        total: expected,
                    });
                }
            }
            Ok(pos)
        }
        .await;

        stop_progress.cancel();
        let _ = progress_task.await;

        let total = result?;
        let final_path = finalize(part, &req.dest_dir, name).await?;
        on_progress(Progress {
            file_name: name.to_string(),
            downloaded: total,
            total: Some(total),
            speed_bps: 0,
            active_connections: 0,
            resumable: false,
            segments: Vec::new(),
        });
        Ok(final_path)
    }
}

// ───────────────────────────── worker ─────────────────────────────

#[derive(Clone)]
struct WorkerCtx {
    client: reqwest::Client,
    url: String,
    req_ctx: RequestContext,
    user_agent: String,
    part: PathBuf,
    table: Arc<Mutex<SegmentTable>>,
    limiter: Arc<RateLimiter>,
    cancel: CancellationToken,
    min_split: u64,
    max_retries: u32,
}

fn lock(t: &Arc<Mutex<SegmentTable>>) -> std::sync::MutexGuard<'_, SegmentTable> {
    // Zaharlangan mutex — panic bo'lgan worker; ma'lumot baribir izchil.
    t.lock().unwrap_or_else(|p| p.into_inner())
}

async fn worker(id: usize, ctx: WorkerCtx) -> Result<()> {
    let mut file = PartWriter::open(&ctx.part).await?;
    loop {
        if ctx.cancel.is_cancelled() {
            return Err(EngineError::Cancelled);
        }
        let Some(a) = lock(&ctx.table).assign(id, ctx.min_split) else {
            debug!(worker = id, "ish qolmadi");
            file.flush().await?;
            return Ok(());
        };
        debug!(
            worker = id,
            seg = a.seg_id,
            from = a.from,
            to = a.to,
            "segment olindi"
        );

        let mut attempt = 0u32;
        loop {
            let before = lock(&ctx.table).cursor_of(a.seg_id).map(|c| c.0);
            match fetch_segment(&ctx, a.seg_id, &mut file).await {
                Ok(()) => break,
                Err(EngineError::Cancelled) => {
                    lock(&ctx.table).release(a.seg_id);
                    file.flush().await?;
                    return Err(EngineError::Cancelled);
                }
                Err(e) => {
                    let after = lock(&ctx.table).cursor_of(a.seg_id).map(|c| c.0);
                    if after != before {
                        attempt = 0; // oldinga siljidi — hisoblagichni nollash
                    }
                    attempt += 1;
                    if attempt > ctx.max_retries {
                        warn!(worker = id, error = %e, "urinishlar tugadi");
                        lock(&ctx.table).release(a.seg_id);
                        file.flush().await?;
                        return Err(e);
                    }
                    let backoff = Duration::from_millis(250 * 2u64.pow(attempt.min(5)))
                        .min(Duration::from_secs(8));
                    debug!(worker = id, attempt, ?backoff, error = %e, "qayta urinish");
                    tokio::select! {
                        _ = ctx.cancel.cancelled() => {
                            lock(&ctx.table).release(a.seg_id);
                            return Err(EngineError::Cancelled);
                        }
                        _ = tokio::time::sleep(backoff) => {}
                    }
                }
            }
        }
        lock(&ctx.table).release(a.seg_id);
    }
}

/// Segmentni joriy cursor'dan oxirigacha yuklaydi.
async fn fetch_segment(ctx: &WorkerCtx, seg_id: usize, file: &mut PartWriter) -> Result<()> {
    let Some((from, to)) = lock(&ctx.table).cursor_of(seg_id) else {
        return Ok(());
    };
    if from > to {
        return Ok(());
    }
    let resp = ctx
        .req_ctx
        .apply(ctx.client.get(&ctx.url), &ctx.user_agent)
        .header(RANGE, format!("bytes={from}-{to}"))
        .send()
        .await?;
    if resp.status() != StatusCode::PARTIAL_CONTENT {
        return Err(EngineError::BadStatus(resp.status().as_u16()));
    }

    let mut stream = resp.bytes_stream();
    let mut pos = from;
    loop {
        let next = tokio::select! {
            _ = ctx.cancel.cancelled() => return Err(EngineError::Cancelled),
            n = stream.next() => n,
        };
        let Some(chunk) = next else { break };
        let chunk = chunk?;
        for piece in chunk.chunks(MAX_WRITE) {
            ctx.limiter.acquire(piece.len()).await;
            let allowed = lock(&ctx.table).reserve(seg_id, pos, piece.len());
            if allowed == 0 {
                return Ok(()); // segment boshqa worker tomonidan qisqartirildi
            }
            file.write_at(pos, &piece[..allowed]).await?;
            lock(&ctx.table).advance(seg_id, allowed as u64);
            pos += allowed as u64;
            if allowed < piece.len() {
                return Ok(());
            }
        }
    }

    let (cursor, end) = lock(&ctx.table).cursor_of(seg_id).unwrap_or((pos, pos));
    if cursor <= end {
        // Server ulanishni erta yopdi
        return Err(EngineError::Incomplete {
            downloaded: cursor,
            total: end + 1,
        });
    }
    Ok(())
}

// ───────────────────────────── progress ─────────────────────────────

enum ProgressSource {
    Table(Arc<Mutex<SegmentTable>>),
    Counter(Arc<AtomicU64>),
}

impl ProgressSource {
    fn snapshot(&self) -> (u64, usize, Vec<SegmentView>) {
        match self {
            Self::Table(t) => {
                let t = lock(t);
                let view = t.view();
                let active = view.iter().filter(|s| s.active).count();
                (t.downloaded(), active, view)
            }
            Self::Counter(c) => (c.load(Ordering::Relaxed), 1, Vec::new()),
        }
    }
}

async fn progress_loop(
    source: ProgressSource,
    file_name: String,
    total: Option<u64>,
    resumable: bool,
    on_progress: ProgressFn,
    meta: Option<(MetaFile, PathBuf)>,
    stop: CancellationToken,
) {
    let mut last_bytes = source.snapshot().0;
    let mut last_t = Instant::now();
    let mut speed = 0f64;
    let mut tick = 0u64;
    let mut meta = meta;
    loop {
        tokio::select! {
            _ = stop.cancelled() => return,
            _ = tokio::time::sleep(PROGRESS_TICK) => {}
        }
        tick += 1;
        let (bytes, active, segments) = source.snapshot();
        let dt = last_t.elapsed().as_secs_f64().max(1e-3);
        let inst = bytes.saturating_sub(last_bytes) as f64 / dt;
        speed = if speed == 0.0 {
            inst
        } else {
            0.7 * speed + 0.3 * inst
        };
        last_bytes = bytes;
        last_t = Instant::now();

        on_progress(Progress {
            file_name: file_name.clone(),
            downloaded: bytes,
            total,
            speed_bps: speed as u64,
            active_connections: active,
            resumable,
            segments,
        });

        if tick % 2 == 0 {
            if let (Some((m, path)), ProgressSource::Table(t)) = (meta.as_mut(), &source) {
                if let Err(e) = save_meta(m, t, path).await {
                    warn!(error = %e, "meta saqlanmadi");
                }
            }
        }
    }
}

async fn save_meta(
    meta: &mut MetaFile,
    table: &Arc<Mutex<SegmentTable>>,
    path: &Path,
) -> Result<()> {
    meta.table = lock(table).clone();
    meta.save_atomic(path).await
}

/// `.part` faylni asl nomga o'zgartiradi (band bo'lsa `name (1).ext`).
async fn finalize(part: &Path, dir: &Path, name: &str) -> Result<PathBuf> {
    let target = filename::unique_path(dir, name);
    tokio::fs::rename(part, &target).await?;
    Ok(target)
}
