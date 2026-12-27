use std::time::Instant;

use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use http_body_util::BodyExt;
use pi_nas_server::{config::Config, routes::build_router, AppState};
use tempfile::TempDir;
use tower::ServiceExt;

fn setup(max_mb: u64) -> (axum::Router, TempDir) {
    let tmp = TempDir::new().unwrap();
    let cfg = Config {
        host: "127.0.0.1".to_string(),
        port: 0,
        storage_dir: tmp.path().to_path_buf(),
        max_upload_mb: max_mb,
        auth_token: None,
        allow_cors: true,
    };
    (build_router(AppState::new(cfg).unwrap()), tmp)
}

#[tokio::test]
async fn stream_20mb_upload_and_download_throughput() {
    let (app, _tmp) = setup(100);
    let size_mb: usize = 20;
    let payload = vec![42u8; size_mb * 1024 * 1024];

    let t_up = Instant::now();
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri("/api/files/bench.bin")
                .body(Body::from(payload))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::CREATED);
    let up_elapsed = t_up.elapsed();
    let up_mbps = (size_mb as f64) / up_elapsed.as_secs_f64();

    let t_dl = Instant::now();
    let dl = app
        .oneshot(
            Request::builder()
                .uri("/api/download/bench.bin")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(dl.status(), StatusCode::OK);
    let received = dl.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(received.len(), size_mb * 1024 * 1024);
    let dl_elapsed = t_dl.elapsed();
    let dl_mbps = (size_mb as f64) / dl_elapsed.as_secs_f64();

    println!(
        "Upload {size_mb} MB: {:.2} MB/s ({:?})",
        up_mbps, up_elapsed
    );
    println!(
        "Download {size_mb} MB: {:.2} MB/s ({:?})",
        dl_mbps, dl_elapsed
    );
}

#[tokio::test]
async fn concurrent_health_requests() {
    let (app, _tmp) = setup(10);
    let mut handles = Vec::new();
    let start = Instant::now();

    for _ in 0..50 {
        let app = app.clone();
        handles.push(tokio::spawn(async move {
            let r = app
                .oneshot(
                    Request::builder()
                        .uri("/api/health")
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(r.status(), StatusCode::OK);
        }));
    }

    for h in handles {
        h.await.unwrap();
    }
    println!(
        "50 concurrent /api/health completed in {:?}",
        start.elapsed()
    );
}

#[tokio::test]
async fn parallel_4way_range_download_vs_single_stream() {
    let (app, _tmp) = setup(100);
    let size_mb: usize = 20;
    let total = size_mb * 1024 * 1024;
    let payload = vec![7u8; total];

    let up = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri("/api/files/parallel.bin")
                .body(Body::from(payload))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(up.status(), StatusCode::CREATED);

    let t_single = Instant::now();
    let single = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/download/parallel.bin")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(single.status(), StatusCode::OK);
    let single_bytes = single.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(single_bytes.len(), total);
    let single_elapsed = t_single.elapsed();

    let t_par = Instant::now();
    let parts: usize = 4;
    let chunk = total / parts;
    let mut handles = Vec::new();
    for i in 0..parts {
        let start = i * chunk;
        let end = if i + 1 == parts {
            total - 1
        } else {
            (i + 1) * chunk - 1
        };
        let app = app.clone();
        handles.push(tokio::spawn(async move {
            let r = app
                .oneshot(
                    Request::builder()
                        .uri("/api/download/parallel.bin")
                        .header(header::RANGE, format!("bytes={start}-{end}"))
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(r.status(), StatusCode::PARTIAL_CONTENT);
            r.into_body().collect().await.unwrap().to_bytes().len()
        }));
    }
    let mut received = 0usize;
    for h in handles {
        received += h.await.unwrap();
    }
    assert_eq!(received, total);
    let par_elapsed = t_par.elapsed();

    println!(
        "Single stream {size_mb} MB: {:.2} MB/s ({:?})",
        size_mb as f64 / single_elapsed.as_secs_f64(),
        single_elapsed
    );
    println!(
        "4-way Range   {size_mb} MB: {:.2} MB/s ({:?})",
        size_mb as f64 / par_elapsed.as_secs_f64(),
        par_elapsed
    );
}

#[tokio::test]
async fn cached_storage_stats_latency() {
    let (app, _tmp) = setup(10);
    let start = Instant::now();

    for _ in 0..50 {
        let r = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/storage")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(r.status(), StatusCode::OK);
    }

    println!(
        "50 sequential /api/storage (5s TTL cache) completed in {:?}",
        start.elapsed()
    );
}
