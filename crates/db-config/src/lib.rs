#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Frozen configuration error boundary implemented in Sprint 1.
#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("missing required environment variable: {0}")]
    MissingVar(&'static str),
    #[error("invalid environment variable `{name}`: {reason}")]
    InvalidVar { name: &'static str, reason: String },
}

/// Runtime deployment mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AppEnv {
    Development,
    Test,
    Production,
}

/// Object storage backend selector.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StorageBackend {
    Local,
    S3,
}

/// Frozen application configuration contract loaded at startup.
#[derive(Debug, Clone)]
pub struct AppConfig {
    pub app_env: AppEnv,
    pub api_host: String,
    pub api_port: u16,
    pub database_url: String,
    pub cors_allowed_origins: Vec<String>,
    pub cookie_secure: bool,
    pub allow_private_endpoints: bool,
    pub storage_backend: StorageBackend,
    pub max_upload_bytes: usize,
    pub datafusion_memory_limit_bytes: usize,
    pub datafusion_query_timeout_ms: u64,
    pub starter_ai_credits: i64,
    pub credit_turn_reserve_deposit: i64,
    pub jwt_ttl_seconds: u64,
}

/// Contract for loading validated configuration from process environment.
pub trait ConfigLoader: Send + Sync {
    fn load(&self) -> Result<AppConfig, ConfigError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_error_formats_clearly() {
        let err = ConfigError::MissingVar("JWT_SECRET");
        assert!(err.to_string().contains("JWT_SECRET"));
    }
}
