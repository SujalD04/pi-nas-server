use std::time::Instant;

use axum::body::Body;
use axum::http::{Request, StatusCode};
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
