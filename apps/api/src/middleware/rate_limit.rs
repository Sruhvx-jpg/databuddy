use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use actix_web::HttpRequest;
use db_res_err_msg::ApiError;

/// Default maximum authentication requests per sliding window per IP.
pub const DEFAULT_AUTH_MAX_REQUESTS: usize = 10;

/// Default sliding window duration for authentication endpoints.
pub const DEFAULT_AUTH_WINDOW_SECONDS: u64 = 60;

/// Maximum tracked IP+bucket keys before pruning stale entries.
const MAX_TRACKED_KEYS_BEFORE_PRUNE: usize = 4_096;

/// Rate-limiting policy for a single sliding window bucket.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RateLimitConfig {
    pub max_requests: usize,
    pub window: Duration,
}

impl Default for RateLimitConfig {
    fn default() -> Self {
        Self {
            max_requests: DEFAULT_AUTH_MAX_REQUESTS,
            window: Duration::from_secs(DEFAULT_AUTH_WINDOW_SECONDS),
        }
    }
}

/// Thread-safe in-memory sliding-window rate limiter keyed by `(bucket, client_ip)`.
#[derive(Debug)]
pub struct RateLimiter {
    default_config: RateLimitConfig,
    buckets: Mutex<HashMap<String, VecDeque<Instant>>>,
}

impl Default for RateLimiter {
    fn default() -> Self {
        Self::new(RateLimitConfig::default())
    }
}

impl RateLimiter {
    /// Creates a new sliding-window rate limiter with the specified default policy.
    #[must_use]
    pub fn new(default_config: RateLimitConfig) -> Self {
        Self {
            default_config,
            buckets: Mutex::new(HashMap::new()),
        }
    }

    /// Checks and records one request against the default policy for `(bucket, client_key)`.
    pub fn check_default(&self, bucket: &str, client_key: &str) -> Result<(), ApiError> {
        self.check(
            bucket,
            client_key,
            self.default_config.max_requests,
            self.default_config.window,
        )
    }

    /// Checks and records one request against an explicit `(max_requests, window)` policy.
    pub fn check(
        &self,
        bucket: &str,
        client_key: &str,
        max_requests: usize,
        window: Duration,
    ) -> Result<(), ApiError> {
        let now = Instant::now();
        let composite_key = format!("{bucket}:{client_key}");

        let mut map = self.buckets.lock().unwrap_or_else(PoisonError::into_inner);

        if map.len() > MAX_TRACKED_KEYS_BEFORE_PRUNE {
            map.retain(|_, timestamps| {
                while let Some(&front) = timestamps.front() {
                    if now.saturating_duration_since(front) >= window {
                        timestamps.pop_front();
                    } else {
                        break;
                    }
                }
                !timestamps.is_empty()
            });
        }

        let entry = map.entry(composite_key).or_default();
        while let Some(&front) = entry.front() {
            if now.saturating_duration_since(front) >= window {
                entry.pop_front();
            } else {
                break;
            }
        }

        if entry.len() >= max_requests {
            return Err(ApiError::too_many_requests(
                "Too many requests. Please try again shortly.",
            ));
        }

        entry.push_back(now);
        Ok(())
    }
}

/// Extracts a stable client IP identifier for rate-limiting purposes.
#[must_use]
pub fn client_ip_from_request(req: &HttpRequest) -> String {
    let conn = req.connection_info();
    if let Some(real_ip) = conn.realip_remote_addr() {
        let trimmed = real_ip.trim();
        if !trimmed.is_empty() {
            return trimmed.to_owned();
        }
    }
    if let Some(peer) = conn.peer_addr() {
        let trimmed = peer.trim();
        if !trimmed.is_empty() {
            return trimmed.to_owned();
        }
    }
    "unknown".to_owned()
}
