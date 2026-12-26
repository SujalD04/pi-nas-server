pub mod config;
pub mod error;
pub mod routes;
pub mod storage;

use std::sync::Arc;

use config::Config;
use storage::Storage;

/// Shared application state injected into every Axum handler.
#[derive(Clone)]
pub struct AppState {
    pub config: Arc<Config>,
    pub storage: Arc<Storage>,
}

impl AppState {
    pub fn new(config: Config) -> std::io::Result<Self> {
        let storage = Storage::new(&config.storage_dir, config.max_upload_bytes())?;
        Ok(Self {
            config: Arc::new(config),
            storage: Arc::new(storage),
        })
    }
}
