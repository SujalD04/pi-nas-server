use axum::body::Body;
use axum::extract::{Multipart, Path, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::Json;
use serde::{Deserialize, Serialize};
use tokio_util::io::ReaderStream;

use crate::error::{AppError, AppResult};
use crate::storage::{FileEntry, SavedFile};
use crate::AppState;

#[derive(Deserialize, Default)]
pub struct PathQuery {
    #[serde(default)]
    pub path: String,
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

/// GET /api/download/*path (streaming download)
pub async fn download_file(
    State(state): State<AppState>,
    Path(path): Path<String>,
) -> AppResult<(HeaderMap, Body)> {
    let (file, size, filename, mime) = state.storage.open_file(&path).await?;
    let stream = ReaderStream::with_capacity(file, 256 * 1024);
    let body = Body::from_stream(stream);

    let safe_filename = filename.replace(['"', '\r', '\n'], "_");
    let mut headers = HeaderMap::new();

    if let Ok(ct) = HeaderValue::from_str(&mime) {
        headers.insert(header::CONTENT_TYPE, ct);
    }
    if let Ok(cl) = HeaderValue::from_str(&size.to_string()) {
        headers.insert(header::CONTENT_LENGTH, cl);
    }
    if let Ok(cd) = HeaderValue::from_str(&format!("attachment; filename=\"{safe_filename}\"")) {
        headers.insert(header::CONTENT_DISPOSITION, cd);
    }

    Ok((headers, body))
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
