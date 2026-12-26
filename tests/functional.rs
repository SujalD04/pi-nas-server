use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use http_body_util::BodyExt;
use pi_nas_server::{config::Config, routes::build_router, AppState};
use tempfile::TempDir;
use tower::ServiceExt;

fn setup(auth: Option<&str>, max_mb: u64) -> (axum::Router, TempDir) {
    let tmp = TempDir::new().unwrap();
    let cfg = Config {
        host: "127.0.0.1".to_string(),
        port: 0,
        storage_dir: tmp.path().to_path_buf(),
        max_upload_mb: max_mb,
        auth_token: auth.map(str::to_string),
        allow_cors: true,
    };
    (build_router(AppState::new(cfg).unwrap()), tmp)
}

async fn bytes(resp: axum::response::Response) -> Vec<u8> {
    resp.into_body()
        .collect()
        .await
        .unwrap()
        .to_bytes()
        .to_vec()
}

#[tokio::test]
async fn dashboard_html_is_served() {
    let (app, _tmp) = setup(None, 10);
    let res = app
        .oneshot(Request::builder().uri("/").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let html = String::from_utf8(bytes(res).await).unwrap();
    assert!(html.contains("Pi NAS Server"));
    // Single Upload button (no duplicate Browse files dropzone button)
    assert!(html.contains("id=\"uploadBtn\""));
    assert!(!html.contains("Browse files"));
    // Built-in multi-file viewer wiring
    assert!(html.contains("inline=1"));
    assert!(html.contains("mountObjViewer"));
}

#[tokio::test]
async fn overwrite_existing_file_replaces_content() {
    let (app, _tmp) = setup(None, 10);

    for content in ["version-1", "version-2-updated"] {
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri("/api/files/doc.txt")
                    .body(Body::from(content))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::CREATED);
    }

    let dl = app
        .oneshot(
            Request::builder()
                .uri("/api/download/doc.txt")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(dl.status(), StatusCode::OK);
    assert_eq!(bytes(dl).await, b"version-2-updated");
}

#[tokio::test]
async fn empty_multipart_upload_returns_400() {
    let (app, _tmp) = setup(None, 10);
    let boundary = "----emptyBoundary";
    let body = format!("--{boundary}--\r\n");

    let res = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/upload")
                .header(
                    header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={boundary}"),
                )
                .body(Body::from(body))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn cannot_download_directory_or_delete_missing_path() {
    let (app, _tmp) = setup(None, 10);

    let mk = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/mkdir")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"path":"folder"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(mk.status(), StatusCode::CREATED);

    let dl_dir = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/download/folder")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(dl_dir.status(), StatusCode::BAD_REQUEST);

    let del_missing = app
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri("/api/files/does-not-exist.txt")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(del_missing.status(), StatusCode::NOT_FOUND);
}
