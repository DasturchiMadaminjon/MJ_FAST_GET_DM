//! Yuklashlar menejeri: navbat, holatlar, parallel yuklashlar chegarasi,
//! UI uchun hodisalar.
//!
//! Holatlar mashinasi:
//! ```text
//!  Queued ──pump──► Downloading ──ok──► Completed
//!    ▲                 │  │
//!    │ resume          │  └──err──► Failed ──resume──► Queued
//!    └──── Paused ◄────┘ pause
//! ```

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::config::{EngineConfig, RequestContext};
use crate::downloader::{DownloadRequest, Downloader, Progress, META_EXT, PART_EXT};
use crate::error::{EngineError, Result};
use crate::probe::validate_url;
use crate::rate_limiter::RateLimiter;
use crate::segmenter::SegmentView;

/// Yuklash holati.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum JobStatus {
    Queued,
    Downloading,
    Paused,
    Completed,
    Failed,
}

/// Bitta yuklash haqida ma'lumot (UI va saqlash uchun).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct JobInfo {
    pub id: Uuid,
    pub url: String,
    pub file_name: Option<String>,
    pub dest_dir: PathBuf,
    pub status: JobStatus,
    pub downloaded: u64,
    pub total: Option<u64>,
    pub speed_bps: u64,
    pub resumable: bool,
    pub error: Option<String>,
    pub saved_path: Option<PathBuf>,
    pub created_at: u64,
    #[serde(default)]
    pub ctx: RequestContext,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub segments: Vec<SegmentView>,
}

/// Menejer hodisalari.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", content = "job", rename_all = "snake_case")]
pub enum ManagerEvent {
    Updated(Box<JobInfo>),
    Removed(Uuid),
}

struct Entry {
    info: JobInfo,
    cancel: Option<CancellationToken>,
}

struct Inner {
    jobs: Mutex<HashMap<Uuid, Entry>>,
    downloader: Downloader,
    config: RwLock<EngineConfig>,
    max_concurrent: AtomicUsize,
    events: broadcast::Sender<ManagerEvent>,
    rt: tokio::runtime::Handle,
}

/// Yuklashlar menejeri. Arzon klonlanadi (`Arc`).
#[derive(Clone)]
pub struct DownloadManager {
    inner: Arc<Inner>,
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

impl DownloadManager {
    /// Yangi menejer. `rt` — tokio runtime (vazifalar shu yerda ishga tushadi).
    pub fn new(
        config: EngineConfig,
        max_concurrent: usize,
        speed_limit_bps: u64,
        rt: tokio::runtime::Handle,
    ) -> Result<Self> {
        let config = config.validated();
        let limiter = Arc::new(RateLimiter::new(speed_limit_bps));
        let downloader = Downloader::new(&config, limiter)?;
        let (events, _) = broadcast::channel(1024);
        Ok(Self {
            inner: Arc::new(Inner {
                jobs: Mutex::new(HashMap::new()),
                downloader,
                config: RwLock::new(config),
                max_concurrent: AtomicUsize::new(max_concurrent.clamp(1, 16)),
                events,
                rt,
            }),
        })
    }

    /// Hodisalarga obuna bo'lish.
    pub fn subscribe(&self) -> broadcast::Receiver<ManagerEvent> {
        self.inner.events.subscribe()
    }

    /// Yangi yuklash qo'shadi va navbatni ishga tushiradi.
    pub fn add(
        &self,
        url: &str,
        dest_dir: PathBuf,
        file_name: Option<String>,
        ctx: RequestContext,
    ) -> Result<JobInfo> {
        validate_url(url)?;
        let info = JobInfo {
            id: Uuid::new_v4(),
            url: url.trim().to_string(),
            file_name: file_name.filter(|s| !s.trim().is_empty()),
            dest_dir,
            status: JobStatus::Queued,
            downloaded: 0,
            total: None,
            speed_bps: 0,
            resumable: false,
            error: None,
            saved_path: None,
            created_at: now_secs(),
            ctx,
            segments: Vec::new(),
        };
        self.with_jobs(|jobs| {
            jobs.insert(
                info.id,
                Entry {
                    info: info.clone(),
                    cancel: None,
                },
            );
        });
        self.emit(ManagerEvent::Updated(Box::new(info.clone())));
        pump(&self.inner);
        Ok(info)
    }

    /// Saqlangan yuklashlarni tiklaydi (dastur qayta ishga tushganda).
    /// `Downloading`/`Queued` holatlari `Paused` ga o'tkaziladi.
    pub fn restore(&self, jobs: Vec<JobInfo>) {
        self.with_jobs(|map| {
            for mut j in jobs {
                if matches!(j.status, JobStatus::Downloading | JobStatus::Queued) {
                    j.status = JobStatus::Paused;
                }
                j.speed_bps = 0;
                map.insert(
                    j.id,
                    Entry {
                        info: j,
                        cancel: None,
                    },
                );
            }
        });
    }

    /// Pauza.
    pub fn pause(&self, id: Uuid) -> Result<JobInfo> {
        let info = self.with_jobs(|jobs| -> Result<JobInfo> {
            let e = jobs
                .get_mut(&id)
                .ok_or_else(|| EngineError::NotFound(id.to_string()))?;
            if let Some(c) = e.cancel.take() {
                c.cancel();
            }
            if matches!(e.info.status, JobStatus::Downloading | JobStatus::Queued) {
                e.info.status = JobStatus::Paused;
                e.info.speed_bps = 0;
            }
            Ok(e.info.clone())
        })?;
        self.emit(ManagerEvent::Updated(Box::new(info.clone())));
        pump(&self.inner);
        Ok(info)
    }

    /// Davom ettirish (Paused yoki Failed → Queued).
    pub fn resume(&self, id: Uuid) -> Result<JobInfo> {
        let info = self.with_jobs(|jobs| -> Result<JobInfo> {
            let e = jobs
                .get_mut(&id)
                .ok_or_else(|| EngineError::NotFound(id.to_string()))?;
            if matches!(e.info.status, JobStatus::Paused | JobStatus::Failed) {
                e.info.status = JobStatus::Queued;
                e.info.error = None;
            }
            Ok(e.info.clone())
        })?;
        self.emit(ManagerEvent::Updated(Box::new(info.clone())));
        pump(&self.inner);
        Ok(info)
    }

    /// O'chirish. `delete_files` — tugallanmagan `.part`/`.meta` ni ham o'chiradi.
    pub fn remove(&self, id: Uuid, delete_files: bool) -> Result<()> {
        let entry = self.with_jobs(|jobs| jobs.remove(&id));
        let Some(entry) = entry else {
            return Err(EngineError::NotFound(id.to_string()));
        };
        if let Some(c) = entry.cancel {
            c.cancel();
        }
        if delete_files && entry.info.status != JobStatus::Completed {
            if let Some(name) = entry.info.file_name.as_deref() {
                let dir = entry.info.dest_dir.clone();
                let name = name.to_string();
                self.inner.rt.spawn(async move {
                    // Worker'lar fayl deskriptorlarini yopishiga vaqt beramiz
                    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
                    let _ = tokio::fs::remove_file(dir.join(format!("{name}{PART_EXT}"))).await;
                    let _ = tokio::fs::remove_file(dir.join(format!("{name}{META_EXT}"))).await;
                });
            }
        }
        self.emit(ManagerEvent::Removed(id));
        pump(&self.inner);
        Ok(())
    }

    /// Barcha yuklashlar (yaratilgan vaqt bo'yicha).
    pub fn list(&self) -> Vec<JobInfo> {
        let mut v: Vec<JobInfo> = self.with_jobs(|j| j.values().map(|e| e.info.clone()).collect());
        v.sort_by_key(|j| (j.created_at, j.id));
        v
    }

    /// Bitta yuklash.
    pub fn get(&self, id: Uuid) -> Option<JobInfo> {
        self.with_jobs(|j| j.get(&id).map(|e| e.info.clone()))
    }

    /// Umumiy tezlik limiti (bayt/s, 0 — cheklovsiz).
    pub fn set_speed_limit(&self, bps: u64) {
        self.inner.downloader.limiter().set_rate(bps);
    }

    /// Bir vaqtdagi yuklashlar soni.
    pub fn set_max_concurrent(&self, n: usize) {
        self.inner
            .max_concurrent
            .store(n.clamp(1, 16), Ordering::SeqCst);
        pump(&self.inner);
    }

    /// Dvigatel sozlamalari (keyingi yuklashlarga ta'sir qiladi).
    pub fn set_engine_config(&self, cfg: EngineConfig) {
        if let Ok(mut c) = self.inner.config.write() {
            *c = cfg.validated();
        }
    }

    /// Joriy dvigatel sozlamalari.
    pub fn engine_config(&self) -> EngineConfig {
        self.inner
            .config
            .read()
            .map(|c| c.clone())
            .unwrap_or_default()
    }

    fn with_jobs<R>(&self, f: impl FnOnce(&mut HashMap<Uuid, Entry>) -> R) -> R {
        let mut g = self.inner.jobs.lock().unwrap_or_else(|p| p.into_inner());
        f(&mut g)
    }

    fn emit(&self, ev: ManagerEvent) {
        let _ = self.inner.events.send(ev);
    }
}

/// Navbatdagi yuklashlarni bo'sh o'rinlarga ishga tushiradi.
fn pump(inner: &Arc<Inner>) {
    let max = inner.max_concurrent.load(Ordering::SeqCst);
    let cfg = inner.config.read().map(|c| c.clone()).unwrap_or_default();
    let mut to_start = Vec::new();
    {
        let mut jobs = inner.jobs.lock().unwrap_or_else(|p| p.into_inner());
        let active = jobs
            .values()
            .filter(|e| e.info.status == JobStatus::Downloading)
            .count();
        if active >= max {
            return;
        }
        let mut queued: Vec<(u64, Uuid)> = jobs
            .values()
            .filter(|e| e.info.status == JobStatus::Queued)
            .map(|e| (e.info.created_at, e.info.id))
            .collect();
        queued.sort();
        for (_, id) in queued.into_iter().take(max - active) {
            if let Some(e) = jobs.get_mut(&id) {
                let token = CancellationToken::new();
                e.info.status = JobStatus::Downloading;
                e.info.error = None;
                e.cancel = Some(token.clone());
                to_start.push((e.info.clone(), token));
            }
        }
    }

    for (info, token) in to_start {
        let _ = inner
            .events
            .send(ManagerEvent::Updated(Box::new(info.clone())));
        let inner2 = inner.clone();
        let cfg = cfg.clone();
        inner.rt.spawn(async move {
            let id = info.id;
            let progress_inner = inner2.clone();
            let on_progress = Arc::new(move |p: Progress| {
                let updated = {
                    let mut jobs = progress_inner
                        .jobs
                        .lock()
                        .unwrap_or_else(|x| x.into_inner());
                    jobs.get_mut(&id).and_then(|e| {
                        if e.info.status != JobStatus::Downloading {
                            return None;
                        }
                        e.info.downloaded = p.downloaded;
                        e.info.total = p.total;
                        e.info.speed_bps = p.speed_bps;
                        e.info.resumable = p.resumable;
                        e.info.segments = p.segments;
                        if e.info.file_name.is_none() {
                            e.info.file_name = Some(p.file_name);
                        }
                        Some(e.info.clone())
                    })
                };
                if let Some(i) = updated {
                    let _ = progress_inner
                        .events
                        .send(ManagerEvent::Updated(Box::new(i)));
                }
            });

            let req = DownloadRequest {
                url: info.url.clone(),
                dest_dir: info.dest_dir.clone(),
                file_name: info.file_name.clone(),
                ctx: info.ctx.clone(),
            };
            let result = inner2.downloader.run(&cfg, req, on_progress, token).await;

            let updated = {
                let mut jobs = inner2.jobs.lock().unwrap_or_else(|x| x.into_inner());
                jobs.get_mut(&id).map(|e| {
                    e.cancel = None;
                    e.info.speed_bps = 0;
                    match result {
                        Ok(path) => {
                            e.info.status = JobStatus::Completed;
                            e.info.file_name = path
                                .file_name()
                                .map(|n| n.to_string_lossy().to_string())
                                .or(e.info.file_name.take());
                            e.info.saved_path = Some(path);
                            if let Some(t) = e.info.total {
                                e.info.downloaded = t;
                            }
                            e.info.segments.clear();
                        }
                        Err(EngineError::Cancelled) => {
                            if e.info.status == JobStatus::Downloading {
                                e.info.status = JobStatus::Paused;
                            }
                        }
                        Err(err) => {
                            e.info.status = JobStatus::Failed;
                            e.info.error = Some(err.to_string());
                        }
                    }
                    e.info.clone()
                })
            };
            if let Some(i) = updated {
                let _ = inner2.events.send(ManagerEvent::Updated(Box::new(i)));
            }
            pump(&inner2);
        });
    }
}
