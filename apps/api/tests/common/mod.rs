#![allow(dead_code)]

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use actix_web::http::header;
use actix_web::web;
use api::middleware::{RateLimitConfig, RateLimiter};
use api::state::AppState;
use db_config::AppConfig;
use db_crypto::Argon2PasswordHasher;
use db_db::Database;
use db_storage::ObjectStoreBackend;
use uuid::Uuid;

pub type TestResult = Result<(), Box<dyn std::error::Error>>;

pub const TEST_MASTER_KEY_HEX: &str =
    "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
pub const TEST_JWT_SECRET: &str = "test-jwt-secret-key-with-at-least-32-characters";
pub const TEST_INTERNAL_SECRET: &str = "test-internal-service-secret-at-least-32-chars";
pub const TEST_ALLOWED_ORIGIN: &str = "http://localhost:3000";

/// Customizable options for constructing an isolated `TestEnv`.
#[derive(Debug, Clone)]
pub struct TestEnvOptions {
    pub rate_limit_config: RateLimitConfig,
    pub allow_private_endpoints: bool,
    pub max_upload_bytes: Option<usize>,
}

impl Default for TestEnvOptions {
    fn default() -> Self {
        Self {
            rate_limit_config: RateLimitConfig {
                max_requests: 1_000,
                window: Duration::from_secs(60),
            },
            allow_private_endpoints: false,
            max_upload_bytes: None,
        }
    }
}

/// Isolated temporary SQLite WAL database + in-memory storage + `AppState` cleaned up on drop.
pub struct TestEnv {
    pub db_path: PathBuf,
    pub db: Database,
    pub state: web::Data<AppState>,
}

impl TestEnv {
    /// Creates an isolated test environment with high rate limits and strict SSRF policy.
    pub async fn create() -> Result<Self, Box<dyn std::error::Error>> {
        Self::create_with_options(TestEnvOptions::default()).await
    }

    /// Creates an isolated test environment with a custom rate-limit policy.
    pub async fn create_with_rate_limit(
        rate_limit_config: RateLimitConfig,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        Self::create_with_options(TestEnvOptions {
            rate_limit_config,
            ..TestEnvOptions::default()
        })
        .await
    }

    /// Creates an isolated test environment with explicit rate-limit, SSRF, and upload-size options.
    pub async fn create_with_options(
        options: TestEnvOptions,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let filename = format!("databuddy-api-test-{}.sqlite", Uuid::new_v4());
        let db_path = std::env::temp_dir().join(filename);
        let db_url = format!("sqlite://{}", db_path.display());

        let mut env_vars = HashMap::new();
        env_vars.insert("APP_ENV".to_owned(), "test".to_owned());
        env_vars.insert("DATABASE_URL".to_owned(), db_url.clone());
        env_vars.insert(
            "MASTER_ENCRYPTION_KEY_HEX".to_owned(),
            TEST_MASTER_KEY_HEX.to_owned(),
        );
        env_vars.insert("JWT_SECRET".to_owned(), TEST_JWT_SECRET.to_owned());
        env_vars.insert(
            "INTERNAL_SERVICE_SECRET".to_owned(),
            TEST_INTERNAL_SECRET.to_owned(),
        );
        env_vars.insert(
            "CORS_ALLOWED_ORIGINS".to_owned(),
            TEST_ALLOWED_ORIGIN.to_owned(),
        );
        env_vars.insert("COOKIE_SECURE".to_owned(), "false".to_owned());
        env_vars.insert(
            "ALLOW_PRIVATE_ENDPOINTS".to_owned(),
            if options.allow_private_endpoints {
                "true".to_owned()
            } else {
                "false".to_owned()
            },
        );
        if let Some(max_bytes) = options.max_upload_bytes {
            env_vars.insert("MAX_UPLOAD_BYTES".to_owned(), max_bytes.to_string());
        }

        let config = AppConfig::from_map(&env_vars)?;
        let db = Database::connect(&db_url).await?;
        let storage = ObjectStoreBackend::in_memory();
        let hasher = Argon2PasswordHasher::new_with_params(1024, 1, 1)?;
        let rate_limiter = RateLimiter::new(options.rate_limit_config);
        let state = web::Data::new(AppState::new(
            config,
            db.clone(),
            storage,
            hasher,
            rate_limiter,
        )?);

        Ok(Self { db_path, db, state })
    }
}

impl Drop for TestEnv {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.db_path);
        let wal = PathBuf::from(format!("{}-wal", self.db_path.display()));
        let shm = PathBuf::from(format!("{}-shm", self.db_path.display()));
        let _ = std::fs::remove_file(wal);
        let _ = std::fs::remove_file(shm);
    }
}

/// Extracts the raw `Set-Cookie` header string from a service response.
pub fn extract_set_cookie_header<B>(
    resp: &actix_web::dev::ServiceResponse<B>,
) -> Result<String, Box<dyn std::error::Error>> {
    let header_val = resp
        .headers()
        .get(header::SET_COOKIE)
        .ok_or("missing Set-Cookie header")?;
    Ok(header_val.to_str()?.to_owned())
}

/// Extracts the `name=value` pair and raw token value from a `Set-Cookie` header string.
pub fn parse_cookie_pair_and_value(
    set_cookie: &str,
) -> Result<(String, String), Box<dyn std::error::Error>> {
    let parsed = cookie::Cookie::parse(set_cookie)?;
    let pair = format!("{}={}", parsed.name(), parsed.value());
    let value = parsed.value().to_owned();
    Ok((pair, value))
}

/// Builds a `multipart/form-data` request body with an optional `name` text field and `file` part.
pub fn build_multipart_upload(
    boundary: &str,
    name: Option<&str>,
    filename: &str,
    file_bytes: &[u8],
) -> Vec<u8> {
    let mut body = Vec::new();
    if let Some(dataset_name) = name {
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        body.extend_from_slice(b"Content-Disposition: form-data; name=\"name\"\r\n\r\n");
        body.extend_from_slice(dataset_name.as_bytes());
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    body.extend_from_slice(
        format!(
            "Content-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\n\
             Content-Type: application/octet-stream\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(file_bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    body
}
