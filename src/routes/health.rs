use axum::extract::State;
use axum::Json;
use serde::Serialize;

use crate::error::AppResult;
use crate::storage::DiskUsage;
use crate::AppState;

#[derive(Serialize)]
pub struct HealthResponse {
    pub status: &'static str,
    pub service: &'static str,
    pub version: &'static str,
    pub auth_enabled: bool,
}

/// GET /api/health
pub async fn health_check(State(state): State<AppState>) -> Json<HealthResponse> {
    Json(HealthResponse {
        status: "ok",
        service: "pi-nas-server",
        version: env!("CARGO_PKG_VERSION"),
        auth_enabled: state.config.auth_token.is_some(),
    })
}

/// GET /api/storage
pub async fn storage_stats(State(state): State<AppState>) -> AppResult<Json<DiskUsage>> {
    let usage = state.storage.disk_usage()?;
    Ok(Json(usage))
}
