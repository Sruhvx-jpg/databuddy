# `db-config`

## Overview

`db-config` loads, parses, and validates startup configuration for Databuddy from environment variables or an explicit key-value map. It sits at the process startup boundary so downstream crates receive typed settings and redacted secret wrappers instead of raw strings.

## Features

### Cargo Features

None (all capabilities are compiled by default).

### Functional Capabilities

- **Environment and map input**: Reads `.env` files with `dotenvy` or accepts a `HashMap<String, String>` for deterministic tests.
- **Fail-fast validation**: Rejects absent required variables, malformed URLs, zero or negative limits, and invalid integers or booleans at startup.
- **Master key decode**: Converts `MASTER_ENCRYPTION_KEY_HEX` into a 32-byte `MasterKey` and verifies exact hexadecimal length.
- **Secret redaction**: Wraps sensitive values in `SecretString` (aliased as `RedactedString`) and `MasterKey` so `Debug` and `Display` print `[REDACTED]`.
- **Production guardrails**: Rejects `ALLOW_PRIVATE_ENDPOINTS=true`, `COOKIE_SECURE=false`, and wildcard `*` origins when `APP_ENV` equals `production`.
- **Backend selection**: Parses `AppEnv` (`development`, `test`, `production`) and `StorageBackend` (`local`, `s3`) with typed defaults.

## Prerequisites

- **Rust toolchain**: Requires Rust `1.95` or newer with the `2024` edition.
- **Required environment variables**: `DATABASE_URL`, `MASTER_ENCRYPTION_KEY_HEX` (64 hexadecimal characters), `JWT_SECRET` (at least 32 characters), and `INTERNAL_SERVICE_SECRET` (at least 32 characters).
- **Conditional S3 variable**: `S3_BUCKET` is required when `STORAGE_BACKEND` equals `s3`.

## Example Usage

```rust
use std::collections::HashMap;
use db_config::{AppConfig, ConfigError, ConfigLoader, EnvConfigLoader, MasterKey, SecretString};

fn main() -> Result<(), ConfigError> {
    // 1. Load directly from process environment variables or a `.env` file.
    let loader = EnvConfigLoader;
    if let Ok(env_cfg) = loader.load() {
        println!("Listening on {}", env_cfg.bind_addr());
    }

    // 2. Load deterministically from an explicit map in tests or isolated runners.
    let mut vars = HashMap::new();
    vars.insert("APP_ENV".to_owned(), "development".to_owned());
    vars.insert(
        "DATABASE_URL".to_owned(),
        "sqlite://./data/databuddy.db?mode=rwc".to_owned(),
    );
    vars.insert(
        "MASTER_ENCRYPTION_KEY_HEX".to_owned(),
        "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".to_owned(),
    );
    vars.insert(
        "JWT_SECRET".to_owned(),
        "super-secret-jwt-signing-key-at-least-32-chars".to_owned(),
    );
    vars.insert(
        "INTERNAL_SERVICE_SECRET".to_owned(),
        "super-secret-internal-service-key-at-least-32".to_owned(),
    );

    let cfg = AppConfig::from_map(&vars)?;
    let master_key: &MasterKey = &cfg.master_encryption_key;
    let jwt_secret: &SecretString = &cfg.jwt_secret;

    assert_eq!(master_key.as_bytes().len(), 32);
    assert!(!jwt_secret.is_empty());
    assert_eq!(format!("{jwt_secret}"), "[REDACTED]");
    Ok(())
}
```

## Public API Reference

### Structs and Traits

| Symbol            | Role                                             | Key Methods or Fields                                        |
| :---------------- | :----------------------------------------------- | :----------------------------------------------------------- |
| `AppConfig`       | Validated startup configuration struct           | `from_env()`, `from_map()`, `bind_addr()`, `is_production()` |
| `MasterKey`       | Validated 32-byte encryption key                 | `from_hex()`, `as_bytes()`                                   |
| `SecretString`    | Redacted secret string wrapper                   | `new()`, `expose()`, `len()`, `is_empty()`                   |
| `RedactedString`  | Type alias for `SecretString`                    | Same methods as `SecretString`                               |
| `ConfigLoader`    | Configuration loader trait (`Send + Sync`)       | `load(&self) -> Result<AppConfig, ConfigError>`              |
| `EnvConfigLoader` | Environment-backed `ConfigLoader` implementation | Default unit struct                                          |

### Enums and Environment Defaults

| Enum             | Variants                            | Accepted String Values                             | Default       |
| :--------------- | :---------------------------------- | :------------------------------------------------- | :------------ |
| `AppEnv`         | `Development`, `Test`, `Production` | `development`, `dev`, `test`, `production`, `prod` | `Development` |
| `StorageBackend` | `Local`, `S3`                       | `local`, `s3`                                      | `Local`       |

| Variable                        | Default Value                                    | Constraint                          |
| :------------------------------ | :----------------------------------------------- | :---------------------------------- |
| `API_HOST` / `API_PORT`         | `127.0.0.1` / `8080`                             | Valid `u16` port                    |
| `RUST_LOG`                      | `info,databuddy=debug` (dev/test), `info` (prod) | Falls back to `LOG_LEVEL`           |
| `CORS_ALLOWED_ORIGINS`          | `http://localhost:3000,http://127.0.0.1:3000`    | HTTP or HTTPS URLs (no `*` in prod) |
| `COOKIE_SECURE`                 | `false` (dev/test), `true` (prod)                | Must be `true` in prod              |
| `ALLOW_PRIVATE_ENDPOINTS`       | `false`                                          | Must be `false` in prod             |
| `STORAGE_LOCAL_DIR`             | `./data/storage`                                 | Non-empty path string               |
| `S3_ENDPOINT`                   | `None`                                           | Must use `http` or `https` if set   |
| `MAX_UPLOAD_BYTES`              | `52428800`                                       | Greater than zero                   |
| `DATAFUSION_MEMORY_LIMIT_BYTES` | `268435456`                                      | Greater than zero                   |
| `DATAFUSION_QUERY_TIMEOUT_MS`   | `15000`                                          | Greater than zero                   |
| `SQL_SNAPSHOT_MAX_ROWS`         | `250000`                                         | Greater than zero                   |
| `SQL_SNAPSHOT_TIMEOUT_MS`       | `15000`                                          | Greater than zero                   |
| `STARTER_AI_CREDITS`            | `100`                                            | Non-negative `i64`                  |
| `CREDIT_TURN_RESERVE_DEPOSIT`   | `5`                                              | Greater than zero                   |
| `JWT_TTL_SECONDS`               | `86400`                                          | Greater than zero                   |

### Error Reference (`ConfigError`)

| Variant                                    | Trigger Condition                                                         |
| :----------------------------------------- | :------------------------------------------------------------------------ |
| `ConfigError::MissingVar(&'static str)`    | A required variable or `S3_BUCKET` (for S3 mode) is absent or blank.      |
| `ConfigError::InvalidVar { name, reason }` | A value fails syntax, length, range, URL, or production guardrail checks. |

## Security and Safety Guarantees

- **Zero unsafe code**: The crate sets `#![forbid(unsafe_code)]` and inherits workspace Clippy denials against `unwrap`, `expect`, and `panic`.
- **Log leak prevention**: `MasterKey`, `SecretString`, and `AppConfig` format secret fields (`master_encryption_key`, `jwt_secret`, `internal_service_secret`, `s3_access_key_id`, `s3_secret_access_key`) as `[REDACTED]` in `Debug` and `Display`.
- **Strict production guardrails**: `AppConfig::from_map` rejects production configurations that enable private endpoints, disable secure cookies, or set a wildcard cross-origin origin (`*`).
- **Minimum secret entropy bounds**: `JWT_SECRET` and `INTERNAL_SERVICE_SECRET` require at least 32 characters. `MasterKey::from_hex` enforces an exact 32-byte key length.
