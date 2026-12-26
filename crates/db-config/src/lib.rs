#![forbid(unsafe_code)]

use std::collections::HashMap;
use std::fmt;

use serde::{Deserialize, Serialize};
use thiserror::Error;
use url::Url;

const MIN_SECRET_LENGTH: usize = 32;
const MASTER_KEY_BYTES: usize = 32;

const DEFAULT_API_HOST: &str = "127.0.0.1";
const DEFAULT_API_PORT: u16 = 8080;
const DEFAULT_CORS_ORIGINS: &str = "http://localhost:3000,http://127.0.0.1:3000";
const DEFAULT_STORAGE_LOCAL_DIR: &str = "./data/storage";
const DEFAULT_MAX_UPLOAD_BYTES: usize = 52_428_800;
const DEFAULT_DATAFUSION_MEMORY_LIMIT_BYTES: usize = 268_435_456;
const DEFAULT_DATAFUSION_QUERY_TIMEOUT_MS: u64 = 15_000;
const DEFAULT_SQL_SNAPSHOT_MAX_ROWS: usize = 250_000;
const DEFAULT_SQL_SNAPSHOT_TIMEOUT_MS: u64 = 15_000;
const DEFAULT_STARTER_AI_CREDITS: i64 = 100;
const DEFAULT_CREDIT_TURN_RESERVE_DEPOSIT: i64 = 5;
const DEFAULT_JWT_TTL_SECONDS: u64 = 86_400;
const DEFAULT_RUST_LOG_DEV: &str = "info,databuddy=debug";
const DEFAULT_RUST_LOG_PROD: &str = "info";

/// Frozen configuration error boundary implemented in Sprint 1.
#[derive(Debug, Error, PartialEq, Eq)]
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

/// Redacted secret string wrapper that never exposes raw material in `Debug` or `Display`.
#[derive(Clone, PartialEq, Eq)]
pub struct SecretString(String);

/// Alias for [`SecretString`] for ergonomics across modules.
pub type RedactedString = SecretString;

impl SecretString {
    #[must_use]
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    #[must_use]
    pub fn expose(&self) -> &str {
        self.0.as_str()
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.0.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl fmt::Debug for SecretString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}

impl fmt::Display for SecretString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}

/// Validated 32-byte master encryption key decoded from `MASTER_ENCRYPTION_KEY_HEX`.
#[derive(Clone, PartialEq, Eq)]
pub struct MasterKey([u8; MASTER_KEY_BYTES]);

impl MasterKey {
    /// Decodes a 64-character hex string into a validated 32-byte key.
    pub fn from_hex(raw: &str) -> Result<Self, ConfigError> {
        let trimmed = raw.trim();
        let bytes = hex::decode(trimmed).map_err(|err| ConfigError::InvalidVar {
            name: "MASTER_ENCRYPTION_KEY_HEX",
            reason: format!("invalid hexadecimal encoding: {err}"),
        })?;

        let key: [u8; MASTER_KEY_BYTES] =
            bytes
                .try_into()
                .map_err(|vec: Vec<u8>| ConfigError::InvalidVar {
                    name: "MASTER_ENCRYPTION_KEY_HEX",
                    reason: format!(
                        "expected {MASTER_KEY_BYTES} bytes (64 hex chars), got {} bytes",
                        vec.len()
                    ),
                })?;

        Ok(Self(key))
    }

    #[must_use]
    pub fn as_bytes(&self) -> &[u8; MASTER_KEY_BYTES] {
        &self.0
    }
}

impl fmt::Debug for MasterKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}

impl fmt::Display for MasterKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}

/// Frozen application configuration contract loaded at startup.
#[derive(Debug, Clone)]
pub struct AppConfig {
    pub app_env: AppEnv,
    pub rust_log: String,
    pub api_host: String,
    pub api_port: u16,
    pub database_url: String,
    pub cors_allowed_origins: Vec<String>,
    pub cookie_secure: bool,
    pub allow_private_endpoints: bool,
    pub storage_backend: StorageBackend,
    pub storage_local_dir: String,
    pub s3_endpoint: Option<String>,
    pub s3_region: Option<String>,
    pub s3_bucket: Option<String>,
    pub s3_access_key_id: Option<SecretString>,
    pub s3_secret_access_key: Option<SecretString>,
    pub max_upload_bytes: usize,
    pub datafusion_memory_limit_bytes: usize,
    pub datafusion_query_timeout_ms: u64,
    pub sql_snapshot_max_rows: usize,
    pub sql_snapshot_timeout_ms: u64,
    pub starter_ai_credits: i64,
    pub credit_turn_reserve_deposit: i64,
    pub jwt_ttl_seconds: u64,
    pub master_encryption_key: MasterKey,
    pub jwt_secret: SecretString,
    pub internal_service_secret: SecretString,
}

impl AppConfig {
    /// Loads configuration from `.env` (if present) and process environment variables.
    pub fn from_env() -> Result<Self, ConfigError> {
        let _ = dotenvy::dotenv();
        let vars: HashMap<String, String> = std::env::vars().collect();
        Self::from_map(&vars)
    }

    /// Loads and validates configuration deterministically from an explicit key-value map.
    pub fn from_map(vars: &HashMap<String, String>) -> Result<Self, ConfigError> {
        let app_env = parse_app_env(vars)?;

        let default_log = match app_env {
            AppEnv::Production => DEFAULT_RUST_LOG_PROD,
            AppEnv::Development | AppEnv::Test => DEFAULT_RUST_LOG_DEV,
        };
        let rust_log = get_non_empty(vars, "RUST_LOG")
            .or_else(|| get_non_empty(vars, "LOG_LEVEL"))
            .unwrap_or_else(|| default_log.to_owned());

        let api_host =
            get_non_empty(vars, "API_HOST").unwrap_or_else(|| DEFAULT_API_HOST.to_owned());
        let api_port = parse_u16_or(vars, "API_PORT", DEFAULT_API_PORT)?;

        let database_url = require_var(vars, "DATABASE_URL")?;
        validate_url_like("DATABASE_URL", &database_url)?;

        let master_key_hex = require_var(vars, "MASTER_ENCRYPTION_KEY_HEX")?;
        let master_encryption_key = MasterKey::from_hex(&master_key_hex)?;

        let jwt_secret = require_secret(vars, "JWT_SECRET", MIN_SECRET_LENGTH)?;
        let internal_service_secret =
            require_secret(vars, "INTERNAL_SERVICE_SECRET", MIN_SECRET_LENGTH)?;

        let cors_raw = get_non_empty(vars, "CORS_ALLOWED_ORIGINS")
            .unwrap_or_else(|| DEFAULT_CORS_ORIGINS.to_owned());
        let cors_allowed_origins = parse_cors_origins(&cors_raw)?;

        let cookie_secure_default = app_env == AppEnv::Production;
        let cookie_secure = parse_bool_or(vars, "COOKIE_SECURE", cookie_secure_default)?;
        let allow_private_endpoints = parse_bool_or(vars, "ALLOW_PRIVATE_ENDPOINTS", false)?;

        if app_env == AppEnv::Production {
            if allow_private_endpoints {
                return Err(ConfigError::InvalidVar {
                    name: "ALLOW_PRIVATE_ENDPOINTS",
                    reason: "must be false in production".to_owned(),
                });
            }
            if !cookie_secure {
                return Err(ConfigError::InvalidVar {
                    name: "COOKIE_SECURE",
                    reason: "must be true in production".to_owned(),
                });
            }
            if cors_allowed_origins
                .iter()
                .any(|origin| origin == "*" || origin.contains('*'))
            {
                return Err(ConfigError::InvalidVar {
                    name: "CORS_ALLOWED_ORIGINS",
                    reason: "wildcard origin `*` is forbidden in production".to_owned(),
                });
            }
        }

        let storage_backend = parse_storage_backend(vars)?;
        let storage_local_dir = get_non_empty(vars, "STORAGE_LOCAL_DIR")
            .unwrap_or_else(|| DEFAULT_STORAGE_LOCAL_DIR.to_owned());

        let s3_endpoint = get_non_empty(vars, "S3_ENDPOINT");
        if let Some(ref endpoint) = s3_endpoint {
            validate_http_url("S3_ENDPOINT", endpoint)?;
        }
        let s3_region = get_non_empty(vars, "S3_REGION");
        let s3_bucket = get_non_empty(vars, "S3_BUCKET");
        let s3_access_key_id = get_non_empty(vars, "S3_ACCESS_KEY_ID").map(SecretString::new);
        let s3_secret_access_key =
            get_non_empty(vars, "S3_SECRET_ACCESS_KEY").map(SecretString::new);

        if storage_backend == StorageBackend::S3 && s3_bucket.is_none() {
            return Err(ConfigError::MissingVar("S3_BUCKET"));
        }

        let max_upload_bytes =
            parse_positive_usize_or(vars, "MAX_UPLOAD_BYTES", DEFAULT_MAX_UPLOAD_BYTES)?;
        let datafusion_memory_limit_bytes = parse_positive_usize_or(
            vars,
            "DATAFUSION_MEMORY_LIMIT_BYTES",
            DEFAULT_DATAFUSION_MEMORY_LIMIT_BYTES,
        )?;
        let datafusion_query_timeout_ms = parse_positive_u64_or(
            vars,
            "DATAFUSION_QUERY_TIMEOUT_MS",
            DEFAULT_DATAFUSION_QUERY_TIMEOUT_MS,
        )?;
        let sql_snapshot_max_rows =
            parse_positive_usize_or(vars, "SQL_SNAPSHOT_MAX_ROWS", DEFAULT_SQL_SNAPSHOT_MAX_ROWS)?;
        let sql_snapshot_timeout_ms = parse_positive_u64_or(
            vars,
            "SQL_SNAPSHOT_TIMEOUT_MS",
            DEFAULT_SQL_SNAPSHOT_TIMEOUT_MS,
        )?;
        let starter_ai_credits =
            parse_non_negative_i64_or(vars, "STARTER_AI_CREDITS", DEFAULT_STARTER_AI_CREDITS)?;
        let credit_turn_reserve_deposit = parse_positive_i64_or(
            vars,
            "CREDIT_TURN_RESERVE_DEPOSIT",
            DEFAULT_CREDIT_TURN_RESERVE_DEPOSIT,
        )?;
        let jwt_ttl_seconds =
            parse_positive_u64_or(vars, "JWT_TTL_SECONDS", DEFAULT_JWT_TTL_SECONDS)?;

        Ok(Self {
            app_env,
            rust_log,
            api_host,
            api_port,
            database_url,
            cors_allowed_origins,
            cookie_secure,
            allow_private_endpoints,
            storage_backend,
            storage_local_dir,
            s3_endpoint,
            s3_region,
            s3_bucket,
            s3_access_key_id,
            s3_secret_access_key,
            max_upload_bytes,
            datafusion_memory_limit_bytes,
            datafusion_query_timeout_ms,
            sql_snapshot_max_rows,
            sql_snapshot_timeout_ms,
            starter_ai_credits,
            credit_turn_reserve_deposit,
            jwt_ttl_seconds,
            master_encryption_key,
            jwt_secret,
            internal_service_secret,
        })
    }

    #[must_use]
    pub fn bind_addr(&self) -> String {
        format!("{}:{}", self.api_host, self.api_port)
    }

    #[must_use]
    pub const fn is_production(&self) -> bool {
        matches!(self.app_env, AppEnv::Production)
    }
}

/// Contract for loading validated configuration from process environment.
pub trait ConfigLoader: Send + Sync {
    fn load(&self) -> Result<AppConfig, ConfigError>;
}

/// Environment-backed implementation of [`ConfigLoader`].
#[derive(Debug, Default, Clone, Copy)]
pub struct EnvConfigLoader;

impl ConfigLoader for EnvConfigLoader {
    fn load(&self) -> Result<AppConfig, ConfigError> {
        AppConfig::from_env()
    }
}

fn get_non_empty(vars: &HashMap<String, String>, key: &str) -> Option<String> {
    vars.get(key)
        .map(|val| val.trim())
        .filter(|val| !val.is_empty())
        .map(ToOwned::to_owned)
}

fn require_var(vars: &HashMap<String, String>, key: &'static str) -> Result<String, ConfigError> {
    get_non_empty(vars, key).ok_or(ConfigError::MissingVar(key))
}

fn require_secret(
    vars: &HashMap<String, String>,
    key: &'static str,
    min_len: usize,
) -> Result<SecretString, ConfigError> {
    let raw = require_var(vars, key)?;
    let char_count = raw.chars().count();
    if char_count < min_len || raw.len() < min_len {
        return Err(ConfigError::InvalidVar {
            name: key,
            reason: format!("must be at least {min_len} characters, got {char_count}"),
        });
    }
    Ok(SecretString::new(raw))
}

fn parse_app_env(vars: &HashMap<String, String>) -> Result<AppEnv, ConfigError> {
    match get_non_empty(vars, "APP_ENV") {
        None => Ok(AppEnv::Development),
        Some(raw) => match raw.to_ascii_lowercase().as_str() {
            "development" | "dev" => Ok(AppEnv::Development),
            "test" => Ok(AppEnv::Test),
            "production" | "prod" => Ok(AppEnv::Production),
            other => Err(ConfigError::InvalidVar {
                name: "APP_ENV",
                reason: format!("expected development|test|production, got `{other}`"),
            }),
        },
    }
}

fn parse_storage_backend(vars: &HashMap<String, String>) -> Result<StorageBackend, ConfigError> {
    match get_non_empty(vars, "STORAGE_BACKEND") {
        None => Ok(StorageBackend::Local),
        Some(raw) => match raw.to_ascii_lowercase().as_str() {
            "local" => Ok(StorageBackend::Local),
            "s3" => Ok(StorageBackend::S3),
            other => Err(ConfigError::InvalidVar {
                name: "STORAGE_BACKEND",
                reason: format!("expected local|s3, got `{other}`"),
            }),
        },
    }
}

fn parse_cors_origins(raw: &str) -> Result<Vec<String>, ConfigError> {
    let origins: Vec<String> = raw
        .split(',')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .map(ToOwned::to_owned)
        .collect();

    if origins.is_empty() {
        return Err(ConfigError::InvalidVar {
            name: "CORS_ALLOWED_ORIGINS",
            reason: "must contain at least one origin".to_owned(),
        });
    }

    for origin in &origins {
        if origin != "*" {
            validate_http_url("CORS_ALLOWED_ORIGINS", origin)?;
        }
    }

    Ok(origins)
}

fn validate_url_like(name: &'static str, raw: &str) -> Result<(), ConfigError> {
    Url::parse(raw).map_err(|err| ConfigError::InvalidVar {
        name,
        reason: format!("invalid URL: {err}"),
    })?;
    Ok(())
}

fn validate_http_url(name: &'static str, raw: &str) -> Result<(), ConfigError> {
    let parsed = Url::parse(raw).map_err(|err| ConfigError::InvalidVar {
        name,
        reason: format!("invalid URL `{raw}`: {err}"),
    })?;
    if parsed.scheme() != "http" && parsed.scheme() != "https" {
        return Err(ConfigError::InvalidVar {
            name,
            reason: format!("URL `{raw}` must use http or https scheme"),
        });
    }
    Ok(())
}

fn parse_bool_or(
    vars: &HashMap<String, String>,
    key: &'static str,
    default: bool,
) -> Result<bool, ConfigError> {
    match get_non_empty(vars, key) {
        None => Ok(default),
        Some(raw) => match raw.to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" => Ok(true),
            "false" | "0" | "no" => Ok(false),
            other => Err(ConfigError::InvalidVar {
                name: key,
                reason: format!("expected boolean, got `{other}`"),
            }),
        },
    }
}

fn parse_u16_or(
    vars: &HashMap<String, String>,
    key: &'static str,
    default: u16,
) -> Result<u16, ConfigError> {
    match get_non_empty(vars, key) {
        None => Ok(default),
        Some(raw) => raw.parse::<u16>().map_err(|err| ConfigError::InvalidVar {
            name: key,
            reason: format!("invalid u16 `{raw}`: {err}"),
        }),
    }
}

fn parse_positive_usize_or(
    vars: &HashMap<String, String>,
    key: &'static str,
    default: usize,
) -> Result<usize, ConfigError> {
    let val = match get_non_empty(vars, key) {
        None => default,
        Some(raw) => raw
            .parse::<usize>()
            .map_err(|err| ConfigError::InvalidVar {
                name: key,
                reason: format!("invalid usize `{raw}`: {err}"),
            })?,
    };
    if val == 0 {
        return Err(ConfigError::InvalidVar {
            name: key,
            reason: "must be greater than zero".to_owned(),
        });
    }
    Ok(val)
}

fn parse_positive_u64_or(
    vars: &HashMap<String, String>,
    key: &'static str,
    default: u64,
) -> Result<u64, ConfigError> {
    let val = match get_non_empty(vars, key) {
        None => default,
        Some(raw) => raw.parse::<u64>().map_err(|err| ConfigError::InvalidVar {
            name: key,
            reason: format!("invalid u64 `{raw}`: {err}"),
        })?,
    };
    if val == 0 {
        return Err(ConfigError::InvalidVar {
            name: key,
            reason: "must be greater than zero".to_owned(),
        });
    }
    Ok(val)
}

fn parse_positive_i64_or(
    vars: &HashMap<String, String>,
    key: &'static str,
    default: i64,
) -> Result<i64, ConfigError> {
    let val = match get_non_empty(vars, key) {
        None => default,
        Some(raw) => raw.parse::<i64>().map_err(|err| ConfigError::InvalidVar {
            name: key,
            reason: format!("invalid i64 `{raw}`: {err}"),
        })?,
    };
    if val <= 0 {
        return Err(ConfigError::InvalidVar {
            name: key,
            reason: "must be greater than zero".to_owned(),
        });
    }
    Ok(val)
}

fn parse_non_negative_i64_or(
    vars: &HashMap<String, String>,
    key: &'static str,
    default: i64,
) -> Result<i64, ConfigError> {
    let val = match get_non_empty(vars, key) {
        None => default,
        Some(raw) => raw.parse::<i64>().map_err(|err| ConfigError::InvalidVar {
            name: key,
            reason: format!("invalid i64 `{raw}`: {err}"),
        })?,
    };
    if val < 0 {
        return Err(ConfigError::InvalidVar {
            name: key,
            reason: "must be non-negative".to_owned(),
        });
    }
    Ok(val)
}

#[cfg(test)]
mod tests {
    use super::*;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    const VALID_MASTER_KEY_HEX: &str =
        "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    const VALID_JWT_SECRET: &str = "super-secret-jwt-signing-key-at-least-32-chars";
    const VALID_INTERNAL_SECRET: &str = "super-secret-internal-service-key-at-least-32";

    fn valid_dev_map() -> HashMap<String, String> {
        let mut map = HashMap::new();
        map.insert("APP_ENV".to_owned(), "development".to_owned());
        map.insert(
            "DATABASE_URL".to_owned(),
            "sqlite://./data/databuddy.db?mode=rwc".to_owned(),
        );
        map.insert(
            "MASTER_ENCRYPTION_KEY_HEX".to_owned(),
            VALID_MASTER_KEY_HEX.to_owned(),
        );
        map.insert("JWT_SECRET".to_owned(), VALID_JWT_SECRET.to_owned());
        map.insert(
            "INTERNAL_SERVICE_SECRET".to_owned(),
            VALID_INTERNAL_SECRET.to_owned(),
        );
        map.insert("COOKIE_SECURE".to_owned(), "false".to_owned());
        map.insert("ALLOW_PRIVATE_ENDPOINTS".to_owned(), "true".to_owned());
        map.insert("S3_ENDPOINT".to_owned(), "http://127.0.0.1:9000".to_owned());
        map.insert("S3_REGION".to_owned(), "us-east-1".to_owned());
        map.insert("S3_BUCKET".to_owned(), "databuddy-dev".to_owned());
        map.insert(
            "S3_ACCESS_KEY_ID".to_owned(),
            "minio-access-secret-key".to_owned(),
        );
        map.insert(
            "S3_SECRET_ACCESS_KEY".to_owned(),
            "minio-super-secret-access".to_owned(),
        );
        map
    }

    fn valid_prod_map() -> HashMap<String, String> {
        let mut map = valid_dev_map();
        map.insert("APP_ENV".to_owned(), "production".to_owned());
        map.insert("COOKIE_SECURE".to_owned(), "true".to_owned());
        map.insert("ALLOW_PRIVATE_ENDPOINTS".to_owned(), "false".to_owned());
        map.insert(
            "CORS_ALLOWED_ORIGINS".to_owned(),
            "https://app.databuddy.example".to_owned(),
        );
        map
    }

    #[test]
    fn config_error_formats_clearly() {
        let err = ConfigError::MissingVar("JWT_SECRET");
        assert!(err.to_string().contains("JWT_SECRET"));
    }

    #[test]
    fn loads_valid_dev_config_with_defaults() -> TestResult {
        let cfg = AppConfig::from_map(&valid_dev_map())?;
        assert_eq!(cfg.app_env, AppEnv::Development);
        assert_eq!(cfg.api_host, "127.0.0.1");
        assert_eq!(cfg.api_port, 8080);
        assert_eq!(cfg.bind_addr(), "127.0.0.1:8080");
        assert!(!cfg.cookie_secure);
        assert!(cfg.allow_private_endpoints);
        assert_eq!(cfg.storage_backend, StorageBackend::Local);
        assert_eq!(cfg.storage_local_dir, "./data/storage");
        assert_eq!(cfg.sql_snapshot_max_rows, 250_000);
        assert_eq!(cfg.sql_snapshot_timeout_ms, 15_000);
        assert_eq!(cfg.master_encryption_key.as_bytes().len(), 32);
        assert_eq!(cfg.jwt_secret.expose(), VALID_JWT_SECRET);
        assert_eq!(cfg.internal_service_secret.expose(), VALID_INTERNAL_SECRET);
        Ok(())
    }

    #[test]
    fn loads_valid_prod_config() -> TestResult {
        let cfg = AppConfig::from_map(&valid_prod_map())?;
        assert!(cfg.is_production());
        assert!(cfg.cookie_secure);
        assert!(!cfg.allow_private_endpoints);
        assert_eq!(
            cfg.cors_allowed_origins,
            vec!["https://app.databuddy.example".to_owned()]
        );
        Ok(())
    }

    #[test]
    fn missing_required_vars_fail_fast() {
        for key in [
            "DATABASE_URL",
            "MASTER_ENCRYPTION_KEY_HEX",
            "JWT_SECRET",
            "INTERNAL_SERVICE_SECRET",
        ] {
            let mut map = valid_dev_map();
            map.remove(key);
            let err = AppConfig::from_map(&map);
            assert_eq!(err.err(), Some(ConfigError::MissingVar(key)));
        }
    }

    #[test]
    fn invalid_master_key_hex_and_length_fail_fast() {
        let mut bad_hex = valid_dev_map();
        bad_hex.insert(
            "MASTER_ENCRYPTION_KEY_HEX".to_owned(),
            "zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz".to_owned(),
        );
        assert!(matches!(
            AppConfig::from_map(&bad_hex),
            Err(ConfigError::InvalidVar {
                name: "MASTER_ENCRYPTION_KEY_HEX",
                ..
            })
        ));

        let mut short_key = valid_dev_map();
        short_key.insert(
            "MASTER_ENCRYPTION_KEY_HEX".to_owned(),
            "0123456789abcdef".to_owned(),
        );
        assert!(matches!(
            AppConfig::from_map(&short_key),
            Err(ConfigError::InvalidVar {
                name: "MASTER_ENCRYPTION_KEY_HEX",
                ..
            })
        ));
    }

    #[test]
    fn short_secrets_fail_fast() {
        let mut short_jwt = valid_dev_map();
        short_jwt.insert("JWT_SECRET".to_owned(), "too-short".to_owned());
        assert!(matches!(
            AppConfig::from_map(&short_jwt),
            Err(ConfigError::InvalidVar {
                name: "JWT_SECRET",
                ..
            })
        ));

        let mut short_internal = valid_dev_map();
        short_internal.insert("INTERNAL_SERVICE_SECRET".to_owned(), "short-key".to_owned());
        assert!(matches!(
            AppConfig::from_map(&short_internal),
            Err(ConfigError::InvalidVar {
                name: "INTERNAL_SERVICE_SECRET",
                ..
            })
        ));
    }

    #[test]
    fn production_safety_guardrails_reject_insecure_settings() {
        let mut private_endpoints = valid_prod_map();
        private_endpoints.insert("ALLOW_PRIVATE_ENDPOINTS".to_owned(), "true".to_owned());
        assert!(matches!(
            AppConfig::from_map(&private_endpoints),
            Err(ConfigError::InvalidVar {
                name: "ALLOW_PRIVATE_ENDPOINTS",
                ..
            })
        ));

        let mut insecure_cookie = valid_prod_map();
        insecure_cookie.insert("COOKIE_SECURE".to_owned(), "false".to_owned());
        assert!(matches!(
            AppConfig::from_map(&insecure_cookie),
            Err(ConfigError::InvalidVar {
                name: "COOKIE_SECURE",
                ..
            })
        ));

        let mut wildcard_cors = valid_prod_map();
        wildcard_cors.insert("CORS_ALLOWED_ORIGINS".to_owned(), "*".to_owned());
        assert!(matches!(
            AppConfig::from_map(&wildcard_cors),
            Err(ConfigError::InvalidVar {
                name: "CORS_ALLOWED_ORIGINS",
                ..
            })
        ));
    }

    #[test]
    fn debug_output_never_leaks_any_secret() -> TestResult {
        let cfg = AppConfig::from_map(&valid_dev_map())?;
        let rendered = format!("{cfg:?}");

        assert!(!rendered.contains(VALID_MASTER_KEY_HEX));
        assert!(!rendered.contains(VALID_JWT_SECRET));
        assert!(!rendered.contains(VALID_INTERNAL_SECRET));
        assert!(!rendered.contains("minio-access-secret-key"));
        assert!(!rendered.contains("minio-super-secret-access"));
        assert!(rendered.contains("[REDACTED]"));
        assert_eq!(format!("{}", cfg.jwt_secret), "[REDACTED]");
        assert_eq!(format!("{}", cfg.master_encryption_key), "[REDACTED]");
        Ok(())
    }
}
