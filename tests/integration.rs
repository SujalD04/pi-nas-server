use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use http_body_util::BodyExt;
use pi_nas_server::{config::Config, routes::build_router, AppState};
use serde_json::Value;
use tempfile::TempDir;
use tower::ServiceExt;

fn setup_test_app(auth_token: Option<&str>, max_upload_mb: u64) -> (axum::Router, TempDir) {
    let tmp = TempDir::new().expect("create temp storage dir");
    let config = Config {
        host: "127.0.0.1".to_string(),
        port: 0,
        storage_dir: tmp.path().to_path_buf(),
        max_upload_mb,
        auth_token: auth_token.map(str::to_string),
        allow_cors: true,
    };
    let state = AppState::new(config).expect("init app state");
    (build_router(state), tmp)
}

async fn body_bytes(resp: axum::response::Response) -> Vec<u8> {
    resp.into_body()
        .collect()
        .await
        .expect("read body")
        .to_bytes()
        .to_vec()
}

#[tokio::test]
async fn health_and_storage_endpoints_work() {
    let (app, _tmp) = setup_test_app(None, 10);

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/health")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let json: Value = serde_json::from_slice(&body_bytes(res).await).unwrap();
    assert_eq!(json["status"], "ok");
    assert_eq!(json["service"], "pi-nas-server");

    let res = app
        .oneshot(
            Request::builder()
                .uri("/api/storage")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let json: Value = serde_json::from_slice(&body_bytes(res).await).unwrap();
    assert!(json["total_bytes"].as_u64().unwrap_or(0) > 0);
}

#[tokio::test]
async fn put_list_download_delete_roundtrip() {
    let (app, _tmp) = setup_test_app(None, 10);

    // Create directory
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/mkdir")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"path":"photos/2026"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::CREATED);

    // Upload raw file via PUT
    let payload = b"hello raspberry pi seagate drive";
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri("/api/files/photos/2026/note.txt")
                .body(Body::from(payload.as_slice()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::CREATED);
    let json: Value = serde_json::from_slice(&body_bytes(res).await).unwrap();
    assert_eq!(json["path"], "photos/2026/note.txt");
    assert_eq!(json["size"], payload.len() as u64);

    // List directory
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/files?path=photos/2026")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let json: Value = serde_json::from_slice(&body_bytes(res).await).unwrap();
    assert_eq!(json["entries"].as_array().unwrap().len(), 1);
    assert_eq!(json["entries"][0]["name"], "note.txt");

    // Download file
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/download/photos/2026/note.txt")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(body_bytes(res).await, payload);

    // Delete file
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri("/api/files/photos/2026/note.txt")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    // Confirm download now returns 404
    let res = app
        .oneshot(
            Request::builder()
                .uri("/api/download/photos/2026/note.txt")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn multipart_upload_works() {
    let (app, _tmp) = setup_test_app(None, 10);

    let boundary = "----piNasBoundary";
    let body = format!(
        "--{boundary}\r\n\
         Content-Disposition: form-data; name=\"file\"; filename=\"backup.txt\"\r\n\
         Content-Type: text/plain\r\n\r\n\
         seagate-multipart-data\r\n\
         --{boundary}--\r\n"
    );

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/upload?path=backups")
                .header(
                    header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={boundary}"),
                )
                .body(Body::from(body))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::CREATED);
    let json: Value = serde_json::from_slice(&body_bytes(res).await).unwrap();
    assert_eq!(json["uploaded"][0]["path"], "backups/backup.txt");

    let dl = app
        .oneshot(
            Request::builder()
                .uri("/api/download/backups/backup.txt")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(dl.status(), StatusCode::OK);
    assert_eq!(body_bytes(dl).await, b"seagate-multipart-data");
}

#[tokio::test]
async fn path_traversal_is_blocked() {
    let (app, _tmp) = setup_test_app(None, 10);

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/files?path=../../etc")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);

    let res = app
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri("/api/files/..%2F..%2Fevil.txt")
                .body(Body::from("nope"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn upload_size_limit_is_enforced() {
    // 1 MB limit
    let (app, _tmp) = setup_test_app(None, 1);
    let oversized = vec![0u8; 2 * 1024 * 1024];

    let res = app
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri("/api/files/too-big.bin")
                .body(Body::from(oversized))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::PAYLOAD_TOO_LARGE);
}

#[tokio::test]
async fn optional_auth_protects_api_but_keeps_health_open() {
    let (app, _tmp) = setup_test_app(Some("secret-token"), 10);

    // Health stays open for Docker healthchecks
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/health")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    // Missing token -> 401
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/files")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);

    // Bearer header -> 200
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/files")
                .header(header::AUTHORIZATION, "Bearer secret-token")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    // Query param token (used by browser downloads) -> 200
    let res = app
        .oneshot(
            Request::builder()
                .uri("/api/files?token=secret-token")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
}

#[tokio::test]
async fn inline_disposition_and_http_range_seeking_work() {
    let (app, _tmp) = setup_test_app(None, 10);
    let data = b"0123456789abcdef";

    let up = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri("/api/files/media/sample.bin")
                .body(Body::from(data.as_slice()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(up.status(), StatusCode::CREATED);

    // Default -> attachment + Accept-Ranges: bytes
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/download/media/sample.bin")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(res.headers().get(header::ACCEPT_RANGES).unwrap(), "bytes");
    assert!(res
        .headers()
        .get(header::CONTENT_DISPOSITION)
        .unwrap()
        .to_str()
        .unwrap()
        .starts_with("attachment;"));

    // ?inline=1 -> inline disposition
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/download/media/sample.bin?inline=1")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert!(res
        .headers()
        .get(header::CONTENT_DISPOSITION)
        .unwrap()
        .to_str()
        .unwrap()
        .starts_with("inline;"));

    // Range: bytes=2-6 -> 206 Partial Content with "23456"
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/download/media/sample.bin?inline=1")
                .header(header::RANGE, "bytes=2-6")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(
        res.headers().get(header::CONTENT_RANGE).unwrap(),
        "bytes 2-6/16"
    );
    assert_eq!(body_bytes(res).await, b"23456");

    // Out-of-bounds range -> 416 Range Not Satisfiable
    let res = app
        .oneshot(
            Request::builder()
                .uri("/api/download/media/sample.bin")
                .header(header::RANGE, "bytes=9999-")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::RANGE_NOT_SATISFIABLE);
}
