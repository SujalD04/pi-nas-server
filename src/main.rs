use std::net::SocketAddr;

use pi_nas_server::{config::Config, routes, AppState};
use tokio::net::TcpListener;
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt, EnvFilter};

#[tokio::main]
async fn main() {
    tracing_subscriber::registry()
        .with(EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")))
        .with(tracing_subscriber::fmt::layer())
        .init();

    let config = Config::from_env().unwrap_or_else(|err| {
        eprintln!("Configuration error: {err}");
        std::process::exit(1);
    });

    let addr: SocketAddr = config.socket_addr().unwrap_or_else(|err| {
        eprintln!("Invalid bind address: {err}");
        std::process::exit(1);
    });

    let storage_dir_display = config.storage_dir.display().to_string();
    let max_mb = config.max_upload_mb;
    let auth_enabled = config.auth_token.is_some();

    let state = AppState::new(config).unwrap_or_else(|err| {
        eprintln!("Failed to initialize storage at '{storage_dir_display}': {err}");
        std::process::exit(1);
    });

    let app = routes::build_router(state);

    let listener = TcpListener::bind(addr).await.unwrap_or_else(|err| {
        eprintln!("Failed to bind to {addr}: {err}");
        std::process::exit(1);
    });

    tracing::info!(
        "pi-nas-server listening on http://{addr} | storage={storage_dir_display} | max_upload={max_mb}MB | auth={auth_enabled}"
    );

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .unwrap_or_else(|err| {
            tracing::error!("Server error: {err}");
            std::process::exit(1);
        });

    tracing::info!("Server shut down cleanly.");
}

async fn shutdown_signal() {
    let ctrl_c = async {
        tokio::signal::ctrl_c()
            .await
            .expect("failed to install Ctrl+C handler");
    };

    #[cfg(unix)]
    let terminate = async {
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("failed to install SIGTERM handler")
            .recv()
            .await;
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }

    tracing::info!("Shutdown signal received");
}
