//! To'liq yuklash oqimining integratsion testlari (lokal HTTP server bilan).

mod common;

use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::{random_data, sha256, ServerOpts, TestServer};
use mjfg_engine::downloader::{META_EXT, PART_EXT};
use mjfg_engine::{
    DownloadManager, DownloadRequest, Downloader, EngineConfig, EngineError, JobStatus,
    ManagerEvent, Progress, RateLimiter, RequestContext,
};
use tokio_util::sync::CancellationToken;

const MB: usize = 1024 * 1024;

fn cfg(connections: usize) -> EngineConfig {
    EngineConfig {
        connections,
        min_split_bytes: 1024 * 1024,
        max_retries: 5,
        ..Default::default()
    }
}

fn downloader(c: &EngineConfig, limit: u64) -> Downloader {
    Downloader::new(c, Arc::new(RateLimiter::new(limit))).unwrap()
}

fn req(server: &TestServer, dir: &std::path::Path) -> DownloadRequest {
    DownloadRequest {
        url: server.url.clone(),
        dest_dir: dir.to_path_buf(),
        file_name: None,
        ctx: RequestContext::default(),
    }
}

fn noop() -> Arc<dyn Fn(Progress) + Send + Sync> {
    Arc::new(|_| {})
}

#[tokio::test]
async fn segmented_download_produces_identical_file() {
    let data = random_data(5 * MB + 123, 1);
    let server = TestServer::start(data.clone(), ServerOpts::default()).await;
    let dir = tempfile::tempdir().unwrap();
    let c = cfg(8);

    let path = downloader(&c, 0)
        .run(
            &c,
            req(&server, dir.path()),
            noop(),
            CancellationToken::new(),
        )
        .await
        .unwrap();

    assert_eq!(path.file_name().unwrap(), "test file.bin");
    assert_eq!(sha256(&std::fs::read(&path).unwrap()), sha256(&data));
    assert!(!dir.path().join(format!("test file.bin{META_EXT}")).exists());
    assert!(!dir.path().join(format!("test file.bin{PART_EXT}")).exists());
    assert!(
        server.requests.load(Ordering::SeqCst) > 2,
        "ko'p ulanish ishlatilmadi"
    );
}

#[tokio::test]
async fn uses_content_disposition_name_and_avoids_overwrite() {
    let data = random_data(100_000, 2);
    let opts = ServerOpts {
        disposition: Some("hisobot.pdf".into()),
        ..Default::default()
    };
    let server = TestServer::start(data.clone(), opts).await;
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("hisobot.pdf"), b"old").unwrap();
    let c = cfg(4);

    let path = downloader(&c, 0)
        .run(
            &c,
            req(&server, dir.path()),
            noop(),
            CancellationToken::new(),
        )
        .await
        .unwrap();

    assert_eq!(path.file_name().unwrap(), "hisobot (1).pdf");
    assert_eq!(
        std::fs::read(dir.path().join("hisobot.pdf")).unwrap(),
        b"old"
    );
    assert_eq!(std::fs::read(&path).unwrap(), data);
}

#[tokio::test]
async fn single_stream_when_server_has_no_range_support() {
    let data = random_data(2 * MB, 3);
    let server = TestServer::start(
        data.clone(),
        ServerOpts {
            no_range: true,
            ..Default::default()
        },
    )
    .await;
    let dir = tempfile::tempdir().unwrap();
    let c = cfg(8);

    let path = downloader(&c, 0)
        .run(
            &c,
            req(&server, dir.path()),
            noop(),
            CancellationToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), data);
}

#[tokio::test]
async fn retries_when_server_drops_connections() {
    let data = random_data(4 * MB, 4);
    let server = TestServer::start(
        data.clone(),
        ServerOpts {
            drop_first_n: 5,
            ..Default::default()
        },
    )
    .await;
    let dir = tempfile::tempdir().unwrap();
    let c = cfg(4);

    let path = downloader(&c, 0)
        .run(
            &c,
            req(&server, dir.path()),
            noop(),
            CancellationToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(sha256(&std::fs::read(&path).unwrap()), sha256(&data));
}

#[tokio::test]
async fn pause_then_resume_continues_without_redownloading() {
    let data = random_data(6 * MB, 5);
    let server = TestServer::start(
        data.clone(),
        ServerOpts {
            chunk_delay: Some(Duration::from_millis(60)),
            ..Default::default()
        },
    )
    .await;
    let dir = tempfile::tempdir().unwrap();
    let c = cfg(4);
    let dl = downloader(&c, 0);

    // 1-bosqich: ~1.5 MB dan keyin bekor qilamiz
    let cancel = CancellationToken::new();
    let c2 = cancel.clone();
    let cb: Arc<dyn Fn(Progress) + Send + Sync> = Arc::new(move |p: Progress| {
        if p.downloaded > 3 * MB as u64 / 2 {
            c2.cancel();
        }
    });
    let err = dl
        .run(&c, req(&server, dir.path()), cb, cancel)
        .await
        .unwrap_err();
    assert!(matches!(err, EngineError::Cancelled), "{err:?}");
    assert!(dir.path().join(format!("test file.bin{META_EXT}")).exists());
    let served_first = server.bytes_served.load(Ordering::SeqCst);

    // 2-bosqich: davom ettirish
    let path = dl
        .run(
            &c,
            req(&server, dir.path()),
            noop(),
            CancellationToken::new(),
        )
        .await
        .unwrap();
    let served_total = server.bytes_served.load(Ordering::SeqCst);
    assert_eq!(sha256(&std::fs::read(&path).unwrap()), sha256(&data));
    let second = served_total - served_first;
    assert!(
        second < data.len() as u64,
        "resume ishlamadi: ikkinchi bosqichda {second} bayt yuklandi"
    );
}

#[tokio::test]
async fn restarts_from_scratch_when_remote_file_changes() {
    let old = random_data(3 * MB, 6);
    let server = TestServer::start(
        old,
        ServerOpts {
            chunk_delay: Some(Duration::from_millis(60)),
            ..Default::default()
        },
    )
    .await;
    let dir = tempfile::tempdir().unwrap();
    let c = cfg(2);
    let dl = downloader(&c, 0);

    let cancel = CancellationToken::new();
    let c2 = cancel.clone();
    let cb: Arc<dyn Fn(Progress) + Send + Sync> = Arc::new(move |p: Progress| {
        if p.downloaded > 500_000 {
            c2.cancel();
        }
    });
    let _ = dl.run(&c, req(&server, dir.path()), cb, cancel).await;

    let new = random_data(3 * MB, 7);
    server.set_data(new.clone(), "\"v2\"");
    let path = dl
        .run(
            &c,
            req(&server, dir.path()),
            noop(),
            CancellationToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(sha256(&std::fs::read(&path).unwrap()), sha256(&new));
}

#[tokio::test]
async fn invalid_url_is_rejected() {
    let c = cfg(1);
    let dir = tempfile::tempdir().unwrap();
    let r = DownloadRequest {
        url: "file:///etc/passwd".into(),
        dest_dir: dir.path().to_path_buf(),
        ..Default::default()
    };
    let err = downloader(&c, 0)
        .run(&c, r, noop(), CancellationToken::new())
        .await
        .unwrap_err();
    assert!(matches!(err, EngineError::InvalidUrl(_)));
}

#[tokio::test]
async fn progress_reports_segments_and_speed() {
    let data = random_data(4 * MB, 8);
    let server = TestServer::start(
        data,
        ServerOpts {
            chunk_delay: Some(Duration::from_millis(60)),
            ..Default::default()
        },
    )
    .await;
    let dir = tempfile::tempdir().unwrap();
    let c = cfg(4);
    let seen: Arc<Mutex<Vec<Progress>>> = Arc::default();
    let s2 = seen.clone();
    dl_run(
        &c,
        &server,
        dir.path(),
        Arc::new(move |p| s2.lock().unwrap().push(p)),
    )
    .await;

    let seen = seen.lock().unwrap();
    let last = seen.last().unwrap();
    assert_eq!(last.downloaded, 4 * MB as u64);
    assert!(seen.iter().any(|p| p.speed_bps > 0));
    assert!(seen.iter().any(|p| p.segments.len() >= 2));
}

async fn dl_run(
    c: &EngineConfig,
    server: &TestServer,
    dir: &std::path::Path,
    cb: Arc<dyn Fn(Progress) + Send + Sync>,
) {
    downloader(c, 0)
        .run(c, req(server, dir), cb, CancellationToken::new())
        .await
        .unwrap();
}

#[tokio::test]
async fn manager_runs_job_to_completion_and_emits_events() {
    let data = random_data(2 * MB, 9);
    let server = TestServer::start(data.clone(), ServerOpts::default()).await;
    let dir = tempfile::tempdir().unwrap();
    let mgr = DownloadManager::new(cfg(4), 2, 0, tokio::runtime::Handle::current()).unwrap();
    let mut rx = mgr.subscribe();

    let job = mgr
        .add(
            &server.url,
            dir.path().to_path_buf(),
            None,
            RequestContext::default(),
        )
        .unwrap();

    let done = tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            if let Ok(ManagerEvent::Updated(j)) = rx.recv().await {
                if j.id == job.id && matches!(j.status, JobStatus::Completed | JobStatus::Failed) {
                    return j;
                }
            }
        }
    })
    .await
    .unwrap();

    assert_eq!(done.status, JobStatus::Completed, "{:?}", done.error);
    let path = done.saved_path.unwrap();
    assert_eq!(std::fs::read(path).unwrap(), data);
    assert_eq!(mgr.list().len(), 1);
}

#[tokio::test]
async fn manager_respects_max_concurrent() {
    let data = random_data(3 * MB, 10);
    let server = TestServer::start(
        data,
        ServerOpts {
            chunk_delay: Some(Duration::from_millis(20)),
            ..Default::default()
        },
    )
    .await;
    let mgr = DownloadManager::new(cfg(2), 1, 0, tokio::runtime::Handle::current()).unwrap();
    let dirs: Vec<_> = (0..3).map(|_| tempfile::tempdir().unwrap()).collect();
    for d in &dirs {
        mgr.add(
            &server.url,
            d.path().to_path_buf(),
            None,
            RequestContext::default(),
        )
        .unwrap();
    }
    let statuses: Vec<_> = mgr.list().iter().map(|j| j.status).collect();
    assert_eq!(
        statuses
            .iter()
            .filter(|s| **s == JobStatus::Downloading)
            .count(),
        1
    );
    assert_eq!(
        statuses.iter().filter(|s| **s == JobStatus::Queued).count(),
        2
    );

    let first = mgr.list()[0].id;
    let paused = mgr.pause(first).unwrap();
    assert_eq!(paused.status, JobStatus::Paused);
    assert_eq!(
        mgr.list()
            .iter()
            .filter(|j| j.status == JobStatus::Downloading)
            .count(),
        1,
        "pauzadan keyin navbatdagi ishga tushmadi"
    );
    for j in mgr.list() {
        let _ = mgr.pause(j.id);
    }
}
