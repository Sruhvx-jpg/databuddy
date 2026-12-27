use std::sync::Arc;

use db_config::AppConfig;
use db_crypto::{
    Aes256GcmCipher, Argon2PasswordHasher, CryptoError, JwtService, PasswordHasher, SsrfValidator,
};
use db_data_ops::DataOpsEngine;
use db_db::Database;
use db_stats::DataFusionStatsEngine;
use db_storage::ObjectStoreBackend;

use crate::middleware::RateLimiter;

/// Cookie name used to store the `HttpOnly` JWT session token.
pub const AUTH_COOKIE_NAME: &str = "databuddy_session";

/// Header name required for internal service-to-service endpoints (e.g. credit reserve/settle/refund).
pub const INTERNAL_SERVICE_SECRET_HEADER: &str = "x-internal-service-secret";

/// Shared immutable application state injected via `actix_web::web::Data<AppState>`.
#[derive(Debug, Clone)]
pub struct AppState {
    pub config: Arc<AppConfig>,
    pub db: Database,
    pub storage: Arc<ObjectStoreBackend>,
    pub stats: Arc<DataFusionStatsEngine>,
    pub data_ops: Arc<DataOpsEngine>,
    pub hasher: Arc<Argon2PasswordHasher>,
    pub jwt: Arc<JwtService>,
    pub cipher: Arc<Aes256GcmCipher>,
    pub ssrf: Arc<SsrfValidator>,
    pub rate_limiter: Arc<RateLimiter>,
    dummy_password_hash: String,
}

impl AppState {
    /// Builds production `AppState` using default Argon2id parameters and default rate limits.
    pub fn from_config(
        config: AppConfig,
        db: Database,
        storage: ObjectStoreBackend,
    ) -> Result<Self, CryptoError> {
        Self::new(
            config,
            db,
            storage,
            Argon2PasswordHasher::new(),
            RateLimiter::default(),
        )
    }

    /// Builds `AppState` with explicit storage backend, password hasher, and rate limiter (useful for fast deterministic tests).
    pub fn new(
        config: AppConfig,
        db: Database,
        storage: ObjectStoreBackend,
        hasher: Argon2PasswordHasher,
        rate_limiter: RateLimiter,
    ) -> Result<Self, CryptoError> {
        let jwt = JwtService::new(config.jwt_secret.expose().as_bytes().to_vec())?;
        let cipher = Aes256GcmCipher::new(*config.master_encryption_key.as_bytes());
        let ssrf = SsrfValidator::new(config.allow_private_endpoints);
        let stats = DataFusionStatsEngine::new(
            config.datafusion_memory_limit_bytes,
            config.datafusion_query_timeout_ms,
        );
        let data_ops = DataOpsEngine::new(config.datafusion_query_timeout_ms);
        let dummy_password_hash = hasher.hash_password("databuddy-dummy-timing-shield-password")?;

        Ok(Self {
            config: Arc::new(config),
            db,
            storage: Arc::new(storage),
            stats: Arc::new(stats),
            data_ops: Arc::new(data_ops),
            hasher: Arc::new(hasher),
            jwt: Arc::new(jwt),
            cipher: Arc::new(cipher),
            ssrf: Arc::new(ssrf),
            rate_limiter: Arc::new(rate_limiter),
            dummy_password_hash,
        })
    }

    /// Pre-hashed dummy Argon2id PHC string used during login to prevent user-enumeration timing leaks.
    #[must_use]
    pub fn dummy_password_hash(&self) -> &str {
        self.dummy_password_hash.as_str()
    }
}
