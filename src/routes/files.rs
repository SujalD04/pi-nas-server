use std::io::SeekFrom;

use axum::body::Body;
use axum::extract::{Multipart, Path, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::Json;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio_util::io::ReaderStream;

use crate::error::{AppError, AppResult};
use crate::storage::{FileEntry, SavedFile};
use crate::AppState;

// Axum/Hyper encapsulates the raw TCP socket fd, so direct fd-to-fd sendfile(2)
// is not exposed inside a handler; instead we pair Linux posix_fadvise(SEQUENTIAL)
// in storage.rs with a 512 KB aligned ReaderStream for high-throughput streaming.
const STREAM_BUFFER_BYTES: usize = 512 * 1024;

#[derive(Deserialize, Default)]
pub struct PathQuery {
    #[serde(default)]
    pub path: String,
}

#[derive(Deserialize, Default)]
pub struct DownloadQuery {
    #[serde(default)]
    pub inline: Option<String>,
}

impl DownloadQuery {
    fn is_inline(&self) -> bool {
        matches!(
            self.inline
                .as_deref()
                .map(|s| s.trim().to_ascii_lowercase())
                .as_deref(),
            Some("1") | Some("true") | Some("yes")
        )
    }
}

#[derive(Serialize)]
pub struct ListResponse {
    pub path: String,
    pub entries: Vec<FileEntry>,
}

#[derive(Serialize)]
pub struct UploadResponse {
    pub uploaded: Vec<SavedFile>,
}

#[derive(Deserialize)]
pub struct MkdirRequest {
    pub path: String,
}

#[derive(Serialize)]
pub struct MkdirResponse {
    pub created: String,
}

#[derive(Serialize)]
pub struct DeleteResponse {
    pub deleted: String,
}

/// GET /api/files?path=subdir
pub async fn list_files(
    State(state): State<AppState>,
    Query(query): Query<PathQuery>,
) -> AppResult<Json<ListResponse>> {
    let entries = state.storage.list_dir(&query.path).await?;
    let clean_path = query.path.trim().trim_matches('/').to_string();
    Ok(Json(ListResponse {
        path: clean_path,
        entries,
    }))
}

/// POST /api/upload?path=subdir (multipart/form-data streaming directly to USB drive)
pub async fn upload_multipart(
    State(state): State<AppState>,
    Query(query): Query<PathQuery>,
    mut multipart: Multipart,
) -> AppResult<(StatusCode, Json<UploadResponse>)> {
    let base_dir = query.path.trim().trim_matches(['/', '\\']).to_string();
    let mut uploaded = Vec::new();

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| AppError::BadRequest(format!("Invalid multipart payload: {e}")))?
    {
        let raw_name = match field.file_name() {
            Some(n) if !n.trim().is_empty() => n.trim().to_string(),
            _ => continue,
        };

        // Strip any client-side directory prefixes from the uploaded filename.
        let filename = raw_name
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(&raw_name)
            .to_string();

        if filename.is_empty() || filename == "." || filename == ".." {
            return Err(AppError::BadRequest("Invalid upload filename".into()));
        }

        let target_rel = if base_dir.is_empty() {
            filename
        } else {
            format!("{base_dir}/{filename}")
        };

        let saved = state.storage.save_stream(&target_rel, field).await?;
        tracing::info!("Uploaded '{}' ({} bytes)", saved.path, saved.size);
        uploaded.push(saved);
    }

    if uploaded.is_empty() {
        return Err(AppError::BadRequest(
            "No file fields found in multipart upload".into(),
        ));
    }

    Ok((StatusCode::CREATED, Json(UploadResponse { uploaded })))
}

/// PUT /api/files/*path (raw streaming upload, ideal for `curl -T` or programmatic clients)
pub async fn upload_raw(
    State(state): State<AppState>,
    Path(path): Path<String>,
    body: Body,
) -> AppResult<(StatusCode, Json<SavedFile>)> {
    let stream = body.into_data_stream();
    let saved = state.storage.save_stream(&path, stream).await?;
    tracing::info!("PUT uploaded '{}' ({} bytes)", saved.path, saved.size);
    Ok((StatusCode::CREATED, Json(saved)))
}

/// Parses a single HTTP `Range: bytes=...` header against a file of `total` bytes.
/// Returns `Some(Ok((start, end)))` (inclusive), `Some(Err(()))` if unsatisfiable, or `None`.
fn parse_byte_range(header_val: &str, total: u64) -> Option<Result<(u64, u64), ()>> {
    let spec = header_val.trim().strip_prefix("bytes=")?;
    if spec.contains(',') {
        return None;
    }
    if total == 0 {
        return Some(Err(()));
    }

    let (start_str, end_str) = spec.split_once('-')?;
    let start_str = start_str.trim();
    let end_str = end_str.trim();

    if start_str.is_empty() {
        let suffix: u64 = end_str.parse().ok()?;
        if suffix == 0 {
            return Some(Err(()));
        }
        let start = total.saturating_sub(suffix);
        return Some(Ok((start, total - 1)));
    }

    let start: u64 = start_str.parse().ok()?;
    if start >= total {
        return Some(Err(()));
    }

    let end = if end_str.is_empty() {
        total - 1
    } else {
        let parsed: u64 = end_str.parse().ok()?;
        if parsed < start {
            return Some(Err(()));
        }
        parsed.min(total - 1)
    };

    Some(Ok((start, end)))
}

/// GET /api/download/*path (supports `?inline=1` for browser viewers & HTTP `Range` seeking)
pub async fn download_file(
    State(state): State<AppState>,
    Path(path): Path<String>,
    Query(query): Query<DownloadQuery>,
    req_headers: HeaderMap,
) -> AppResult<(StatusCode, HeaderMap, Body)> {
    let (mut file, size, filename, mime) = state.storage.open_file(&path).await?;
    let safe_filename = filename.replace(['"', '\r', '\n'], "_");
    let disposition = if query.is_inline() {
        "inline"
    } else {
        "attachment"
    };

    let mut headers = HeaderMap::new();
    headers.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    if let Ok(ct) = HeaderValue::from_str(&mime) {
        headers.insert(header::CONTENT_TYPE, ct);
    }
    if let Ok(cd) = HeaderValue::from_str(&format!("{disposition}; filename=\"{safe_filename}\"")) {
        headers.insert(header::CONTENT_DISPOSITION, cd);
    }

    if let Some(range_raw) = req_headers.get(header::RANGE).and_then(|v| v.to_str().ok()) {
        if let Some(range_res) = parse_byte_range(range_raw, size) {
            match range_res {
                Ok((start, end)) => {
                    let length = end - start + 1;
                    file.seek(SeekFrom::Start(start))
                        .await
                        .map_err(|e| AppError::from_io(e, "seek file for range"))?;

                    let stream =
                        ReaderStream::with_capacity(file.take(length), STREAM_BUFFER_BYTES);
                    let body = Body::from_stream(stream);

                    if let Ok(cr) = HeaderValue::from_str(&format!("bytes {start}-{end}/{size}")) {
                        headers.insert(header::CONTENT_RANGE, cr);
                    }
                    if let Ok(cl) = HeaderValue::from_str(&length.to_string()) {
                        headers.insert(header::CONTENT_LENGTH, cl);
                    }
                    return Ok((StatusCode::PARTIAL_CONTENT, headers, body));
                }
                Err(()) => {
                    if let Ok(cr) = HeaderValue::from_str(&format!("bytes */{size}")) {
                        headers.insert(header::CONTENT_RANGE, cr);
                    }
                    return Ok((StatusCode::RANGE_NOT_SATISFIABLE, headers, Body::empty()));
                }
            }
        }
    }

    let stream = ReaderStream::with_capacity(file, STREAM_BUFFER_BYTES);
    let body = Body::from_stream(stream);
    if let Ok(cl) = HeaderValue::from_str(&size.to_string()) {
        headers.insert(header::CONTENT_LENGTH, cl);
    }

    Ok((StatusCode::OK, headers, body))
}

/// POST /api/mkdir
pub async fn create_directory(
    State(state): State<AppState>,
    Json(req): Json<MkdirRequest>,
) -> AppResult<(StatusCode, Json<MkdirResponse>)> {
    let created = state.storage.mkdir(&req.path).await?;
    tracing::info!("Created directory '{created}'");
    Ok((StatusCode::CREATED, Json(MkdirResponse { created })))
}

/// DELETE /api/files/*path
pub async fn delete_path(
    State(state): State<AppState>,
    Path(path): Path<String>,
) -> AppResult<Json<DeleteResponse>> {
    state.storage.delete(&path).await?;
    let cleaned = path.trim().trim_matches('/').to_string();
    tracing::info!("Deleted '{cleaned}'");
    Ok(Json(DeleteResponse { deleted: cleaned }))
}
