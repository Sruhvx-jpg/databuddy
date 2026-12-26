# Sprint 1 Handoff — Subagent 1A (`db-config`, `db-telemetry`, `db-http`)

## Files Modified

- `crates/db-config/src/lib.rs`
- `crates/db-telemetry/src/lib.rs`
- `crates/db-http/src/lib.rs`

## Exported Contracts for Subagent 1C (`apps/api`)

- **`db_config`**: `AppConfig::{from_env(), from_map(&HashMap<String, String>), bind_addr(), is_production()}`, `EnvConfigLoader` (`impl ConfigLoader`), `ConfigError::{MissingVar, InvalidVar}`, `AppEnv`, `StorageBackend`, `MasterKey::{from_hex, as_bytes -> &[u8; 32]}`, `SecretString` / `RedactedString::{new, expose -> &str}`.
  - Secrets (`master_encryption_key`, `jwt_secret`, `internal_service_secret`, `s3_access_key_id`, `s3_secret_access_key`) render `[REDACTED]` in `Debug`/`Display`.
  - Production guardrails fail fast on `ALLOW_PRIVATE_ENDPOINTS=true`, `COOKIE_SECURE=false`, or `*` in `CORS_ALLOWED_ORIGINS`.
- **`db_telemetry`**: `REQUEST_ID_HEADER` (`"x-request-id"`), `LogFormat::{Pretty, Json}`, `init_telemetry(LogFormat, &str)`, `DatabuddyRootSpanBuilder` (`impl RootSpanBuilder`), `RequestIdHeaderMiddleware`, `RequestId(pub String)`, `extract_or_generate_request_id(&ServiceRequest)`, `sanitize_request_id(Option<&str>)`.
  - Redacted types: `Redacted<T>`, `Password`, `DbUri`, `JwtToken`, `InternalSecret`, `S3Credentials { access_key_id, secret_access_key }`.
- **`db_http`**: `ErrorCode` (13 variants, `http_status()`, `status_code()`, `as_str()`), `ApiErrorBody`, `ApiError` (`impl ResponseError`) with constructors `bad_request`, `unauthorized`, `invalid_credentials`, `invalid_token`, `insufficient_credits`, `forbidden`, `not_found`, `email_conflict`, `username_conflict`, `payload_too_large`, `unprocessable`, `too_many_requests`, `internal()` (always safe generic message).
  - `ApiResponse<T>` (`impl Responder` for `T: Serialize`): `ok`, `created`, `accepted`, `empty()` (204 No Content).

## Verification Results

- `cargo fmt -p db-config -p db-telemetry -p db-http -- --check`: **PASS** (note: `cargo fmt --all -- --check` flagged an unowned parallel edit in `crates/db-crypto/src/password.rs`, zero diffs in 1A crates).
- `cargo clippy --locked -p db-config -p db-telemetry -p db-http --all-targets -- -D warnings`: **PASS** (0 warnings).
- `cargo test --locked -p db-config -p db-telemetry -p db-http`: **PASS** (`db-config` 8/8, `db-http` 4/4, `db-telemetry` 4/4; 16/16 total).
