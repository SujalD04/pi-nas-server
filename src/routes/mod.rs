pub mod files;
pub mod health;
pub mod ui;

use axum::extract::{DefaultBodyLimit, Request, State};
use axum::http::header;
use axum::middleware::{self, Next};
use axum::response::Response;
use axum::routing::{delete, get, post, put};
use axum::Router;
use tower_http::cors::{Any, CorsLayer};
use tower_http::trace::TraceLayer;

use crate::error::AppError;
use crate::AppState;

/// Builds the full Axum router with API endpoints, embedded web UI, and middleware.
pub fn build_router(state: AppState) -> Router {
    let allow_cors = state.config.allow_cors;

    let protected_api = Router::new()
        .route("/storage", get(health::storage_stats))
        .route("/files", get(files::list_files))
        .route("/files/*path", put(files::upload_raw))
        .route("/files/*path", delete(files::delete_path))
        .route("/download/*path", get(files::download_file))
        .route("/upload", post(files::upload_multipart))
        .route("/mkdir", post(files::create_directory))
        .layer(DefaultBodyLimit::disable())
        .layer(middleware::from_fn_with_state(
            state.clone(),
            optional_auth_middleware,
        ));

    let public_api = Router::new()
        .route("/health", get(health::health_check))
        .merge(protected_api);

    let mut app = Router::new()
        .route("/", get(ui::index))
        .nest("/api", public_api)
        .layer(TraceLayer::new_for_http())
        .with_state(state);

    if allow_cors {
        let cors = CorsLayer::new()
            .allow_origin(Any)
            .allow_methods(Any)
            .allow_headers(Any);
        app = app.layer(cors);
    }

    app
}

/// Optional Bearer-token or `?token=` authentication middleware.
/// When `AUTH_TOKEN` is unset, all requests pass through freely (LAN mode).
async fn optional_auth_middleware(
    State(state): State<AppState>,
    req: Request,
    next: Next,
) -> Result<Response, AppError> {
    let Some(expected) = state.config.auth_token.as_deref() else {
        return Ok(next.run(req).await);
    };

    if let Some(auth_header) = req.headers().get(header::AUTHORIZATION) {
        if let Ok(value) = auth_header.to_str() {
            if let Some(token) = value.strip_prefix("Bearer ") {
                if token.trim() == expected {
                    return Ok(next.run(req).await);
                }
            }
        }
    }

    if let Some(query) = req.uri().query() {
        for pair in query.split('&') {
            if let Some((k, v)) = pair.split_once('=') {
                if k == "token" && v == expected {
                    return Ok(next.run(req).await);
                }
            }
        }
    }

    Err(AppError::Unauthorized)
}
