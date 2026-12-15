//! # mjfg-engine
//!
//! MJ Fast Get DM'ning yuklab olish dvigateli.
//!
//! Asosiy g'oya — **dinamik segmentatsiya**: fayl bir nechta bo'lakka
//! (segment) bo'linadi va har birini alohida HTTP ulanish (`Range`) yuklaydi.
//! Ulanish o'z bo'lagini tugatsa, eng katta qolgan bo'lakni teng ikkiga bo'lib,
//! ikkinchi yarmini o'zi oladi. Shu sababli sekin ulanish butun yuklashni
//! ushlab turmaydi.
//!
//! Modullar:
//! - [`probe`]       — server va fayl haqida ma'lumot olish
//! - [`segmenter`]   — segmentlar jadvali (sof mantiq, IO yo'q)
//! - [`rate_limiter`]— token bucket tezlik cheklovchi
//! - [`meta`]        — davom ettirish (resume) uchun `.mjfg.meta` fayli
//! - [`writer`]      — diskka offset bo'yicha yozish
//! - [`downloader`]  — barcha qismlarni boshqaruvchi orkestrator
//! - [`manager`]     — navbat, holatlar, hodisalar (UI uchun)

pub mod config;
pub mod downloader;
pub mod error;
pub mod filename;
pub mod manager;
pub mod meta;
pub mod probe;
pub mod rate_limiter;
pub mod segmenter;
pub mod writer;

pub use config::{EngineConfig, RequestContext};
pub use downloader::{DownloadRequest, Downloader, Progress};
pub use error::{EngineError, Result};
pub use manager::{DownloadManager, JobInfo, JobStatus, ManagerEvent};
pub use rate_limiter::RateLimiter;
pub use segmenter::{SegmentTable, SegmentView};
