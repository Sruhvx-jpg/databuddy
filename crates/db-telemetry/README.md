# `db-telemetry`

## Overview

`db-telemetry` initializes structured logs for Databuddy, provides redacted credential wrappers, and correlates HTTP requests with `X-Request-Id` headers across Actix-web spans (units of traced execution). It isolates log setup and secret redaction from application business logic.

## Features

### Cargo Features

None (all capabilities are compiled by default).

### Functional Capabilities

- **Idempotent subscriber setup**: Calls `try_init` in `init_telemetry` so repeated calls in tests never panic.
- **Dual log formats**: Switches between `LogFormat::Pretty` for local development and `LogFormat::Json` with flattened fields for production.
- **Secret redaction wrappers**: Provides `Redacted<T>`, `S3Credentials`, and four string newtypes (`Password`, `DbUri`, `JwtToken`, `InternalSecret`) that print `[REDACTED]`.
- **Request identifier sanitization**: Keeps valid `x-request-id` values (1 to 128 visible ASCII bytes). It replaces absent or malformed headers with a UUID v4 (random 128-bit unique identifier).
- **Actix-web span and header integration**: Attaches `request_id` to root spans via `DatabuddyRootSpanBuilder` and echoes `x-request-id` on HTTP responses via `RequestIdHeaderMiddleware`.

## Prerequisites

- **Rust toolchain**: Requires Rust `1.95` or newer with the `2024` edition.
- **Web framework**: Request span builders and response middleware target `actix-web` services.

## Example Usage

```rust
use actix_web::{web, App, HttpResponse};
use tracing_actix_web::TracingLogger;
use db_telemetry::{
    init_telemetry, sanitize_request_id, DatabuddyRootSpanBuilder, LogFormat, Password, Redacted,
    RequestIdHeaderMiddleware, S3Credentials,
};

fn build_app_example() {
    // 1. Initialize global structured tracing once (safe to call multiple times in tests).
    init_telemetry(LogFormat::Json, "info,databuddy=debug");

    // 2. Wrap sensitive values so accidental `{:?}` or `{}` logs never leak secrets.
    let api_key = Redacted::new("sk-live-secret-value");
    let password = Password::new("correct-horse-battery-staple");
    let s3_creds = S3Credentials::new("AKIA_KEY_ID", "S3_SECRET_KEY");
    assert_eq!(format!("{api_key:?}"), "[REDACTED]");
    assert_eq!(format!("{password}"), "[REDACTED]");
    assert_eq!(format!("{s3_creds:?}"), "[REDACTED]");
    assert_eq!(s3_creds.access_key_id(), "AKIA_KEY_ID");

    // 3. Sanitize incoming request identifiers before logs or downstream calls.
    let safe_id = sanitize_request_id(Some("req-123"));
    let generated_id = sanitize_request_id(Some("bad\r\nid"));
    assert_eq!(safe_id, "req-123");
    assert_ne!(generated_id, "bad\r\nid");

    // 4. Attach request ID spans and response headers to an Actix-web application.
    let _app = App::new()
        .wrap(RequestIdHeaderMiddleware)
        .wrap(TracingLogger::<DatabuddyRootSpanBuilder>::new())
        .route("/health", web::get().to(|| async { HttpResponse::Ok().finish() }));
}
```

## Public API Reference

### Constants and Enums

| Symbol               | Type or Variants          | Description                                          |
| :------------------- | :------------------------ | :--------------------------------------------------- |
| `REQUEST_ID_HEADER`  | `&str` (`"x-request-id"`) | Canonical HTTP header name for request correlation   |
| `MAX_REQUEST_ID_LEN` | `usize` (`128`)           | Maximum byte length accepted for request identifiers |
| `LogFormat`          | `Pretty`, `Json`          | Output layout selector for `tracing_subscriber`      |

### Redaction Wrappers

| Symbol           | Methods                                                     | Purpose                                                        |
| :--------------- | :---------------------------------------------------------- | :------------------------------------------------------------- |
| `Redacted<T>`    | `new(inner: T)`, `expose(&self) -> &T`                      | Generic wrapper with `[REDACTED]` `Debug` and `Display`        |
| `Password`       | `new()`, `expose()`, `From<String>`, `From<&str>`           | Redacted password string wrapper                               |
| `DbUri`          | `new()`, `expose()`, `From<String>`, `From<&str>`           | Redacted database connection string wrapper                    |
| `JwtToken`       | `new()`, `expose()`, `From<String>`, `From<&str>`           | Redacted JSON Web Token wrapper                                |
| `InternalSecret` | `new()`, `expose()`, `From<String>`, `From<&str>`           | Redacted internal service secret wrapper                       |
| `S3Credentials`  | `new(id, secret)`, `access_key_id()`, `secret_access_key()` | Redacted S3 key pair (`access_key_id` and `secret_access_key`) |

### Telemetry and Middleware Exports

| Symbol                           | Signature or Role                                                       |
| :------------------------------- | :---------------------------------------------------------------------- |
| `init_telemetry`                 | `fn init_telemetry(format: LogFormat, default_filter: &str)`            |
| `sanitize_request_id`            | `fn sanitize_request_id(raw: Option<&str>) -> String`                   |
| `extract_or_generate_request_id` | `fn extract_or_generate_request_id(request: &ServiceRequest) -> String` |
| `RequestId`                      | `pub struct RequestId(pub String)` with `as_str(&self) -> &str`         |
| `DatabuddyRootSpanBuilder`       | `RootSpanBuilder` implementation that records `request_id`              |
| `RequestIdHeaderMiddleware`      | Actix `Transform` factory for `RequestIdHeaderService<S>`               |
| `RequestIdHeaderService<S>`      | Actix `Service` that writes `x-request-id` on responses                 |

### Error Behavior

This crate defines no custom error enum. `init_telemetry` ignores duplicate subscriber errors with `try_init` and falls back to `"info"` when `RUST_LOG` and `default_filter` both fail to parse.

## Security and Safety Guarantees

- **Zero unsafe code**: The crate sets `#![forbid(unsafe_code)]` and enforces workspace Clippy denials against `unwrap`, `expect`, and `panic`.
- **Log injection defense**: `sanitize_request_id` accepts only bytes in `0x21..=0x7E` (visible ASCII without spaces, newlines, or control characters) up to 128 bytes.
- **Explicit secret opt-in**: Redacted wrappers hide inner values in format traits. Callers read raw text only via `expose()`, `access_key_id()`, or `secret_access_key()`.
