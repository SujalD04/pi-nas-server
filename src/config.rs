use std::env;
use std::net::{AddrParseError, SocketAddr};
use std::path::PathBuf;

/// Runtime configuration loaded from environment variables with sensible Pi defaults.
#[derive(Debug, Clone)]
pub struct Config {
    pub host: String,
    pub port: u16,
    pub storage_dir: PathBuf,
    pub max_upload_mb: u64,
    pub auth_token: Option<String>,
    pub allow_cors: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            host: "0.0.0.0".to_string(),
            port: 8080,
            storage_dir: PathBuf::from("/data"),
            max_upload_mb: 10_240, // 10 GB default limit (streamed straight to disk)
            auth_token: None,
            allow_cors: true,
        }
    }
}

impl Config {
    pub fn from_env() -> Result<Self, String> {
        let defaults = Self::default();

        let host = env::var("BIND_HOST").unwrap_or(defaults.host);

        let port = match env::var("PORT") {
            Ok(v) if !v.trim().is_empty() => v
                .trim()
                .parse::<u16>()
                .map_err(|e| format!("PORT must be a valid u16: {e}"))?,
            _ => defaults.port,
        };

        let storage_dir = env::var("STORAGE_DIR")
            .map(PathBuf::from)
            .unwrap_or(defaults.storage_dir);

        let max_upload_mb = match env::var("MAX_UPLOAD_MB") {
            Ok(v) if !v.trim().is_empty() => v
                .trim()
                .parse::<u64>()
                .map_err(|e| format!("MAX_UPLOAD_MB must be a positive integer: {e}"))?,
            _ => defaults.max_upload_mb,
        };

        if max_upload_mb == 0 {
            return Err("MAX_UPLOAD_MB must be greater than 0".to_string());
        }

        let auth_token = env::var("AUTH_TOKEN")
            .ok()
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty());

        let allow_cors = match env::var("ALLOW_CORS") {
            Ok(v) => matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"),
            Err(_) => defaults.allow_cors,
        };

        Ok(Self {
            host,
            port,
            storage_dir,
            max_upload_mb,
            auth_token,
            allow_cors,
        })
    }

    pub fn max_upload_bytes(&self) -> u64 {
        self.max_upload_mb.saturating_mul(1024 * 1024)
    }

    pub fn socket_addr(&self) -> Result<SocketAddr, AddrParseError> {
        format!("{}:{}", self.host, self.port).parse()
    }
}
