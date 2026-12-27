# db-res-err-msg

## Overview

`db-res-err-msg` defines the shared HTTP response and error envelope (a fixed JSON wrapper structure) for Databuddy web handlers. It sits at the HTTP serialization boundary between `apps/api` route handlers and external JSON clients. The crate forbids `unsafe` Rust code via `#![forbid(unsafe_code)]` and aligns its 13 error codes 1:1 with `@databuddy/contracts`.

## Features

### Cargo Features

- `None (all capabilities are compiled by default)`

### Functional Capabilities

- **Success response envelope (`ApiResponse<T>`)**: Wraps `200 OK`, `201 Created`, `202 Accepted`, and `204 No Content` payloads in a typed JSON responder.
- **Error response envelope (`ApiError` and `ApiErrorBody`)**: Converts service failures into `actix_web::ResponseError` HTTP responses with uniform JSON fields.
- **Frozen error taxonomy (`ErrorCode`)**: Maps 13 `SCREAMING_SNAKE_CASE` (uppercase words joined by underscores) variants to exact HTTP status codes from `400` to `500`.
- **Internal error sanitization**: Replaces caller-supplied error text with `INTERNAL_ERROR_MESSAGE` whenever the error code is `ErrorCode::InternalError`.

## Prerequisites

- **Rust toolchain**: Version `1.95` or later with Rust edition `2024`.
- **Workspace crates**: This crate is internal (`publish = false`) and depends on `actix-web`, `serde`, `serde_json`, and `thiserror`.

## Example Usage

```rust
use actix_web::{App, HttpResponse, Responder, web};
use db_res_err_msg::{ApiError, ApiResponse, ErrorCode};
use serde::Serialize;

#[derive(Serialize)]
struct DatasetCreated {
    id: &'static str,
}

async fn create_dataset() -> Result<impl Responder, ApiError> {
    let payload = DatasetCreated { id: "ds-01" };
    Ok(ApiResponse::created(payload))
}

async fn get_dataset(found: bool) -> Result<ApiResponse<&'static str>, ApiError> {
    if !found {
        return Err(ApiError::not_found("Dataset does not exist."));
    }
    Ok(ApiResponse::ok("ready"))
}

async fn fail_safely() -> Result<HttpResponse, ApiError> {
    // `ApiError::new` replaces the raw SQL text with `INTERNAL_ERROR_MESSAGE`.
    Err(ApiError::new(
        ErrorCode::InternalError,
        "SELECT * FROM users",
    ))
}

pub fn configure_routes(cfg: &mut web::ServiceConfig) {
    cfg.route("/datasets", web::post().to(create_dataset))
        .route("/datasets/{id}", web::get().to(|| get_dataset(true)))
        .route("/health/error", web::get().to(fail_safely));
}
```

## Public API Reference

### Constants

- `INTERNAL_ERROR_MESSAGE: &str`: Stores `"An internal server error occurred."` for all `500` responses.

### `ErrorCode`

`ErrorCode` derives `Debug`, `Clone`, `Copy`, `PartialEq`, `Eq`, `Serialize`, and `Deserialize` with `#[serde(rename_all = "SCREAMING_SNAKE_CASE")]`.

| Variant                          | Serialized String        | HTTP Status |
| :------------------------------- | :----------------------- | :---------- |
| `ErrorCode::BadRequest`          | `"BAD_REQUEST"`          | `400`       |
| `ErrorCode::Unauthorized`        | `"UNAUTHORIZED"`         | `401`       |
| `ErrorCode::InvalidCredentials`  | `"INVALID_CREDENTIALS"`  | `401`       |
| `ErrorCode::InvalidToken`        | `"INVALID_TOKEN"`        | `401`       |
| `ErrorCode::InsufficientCredits` | `"INSUFFICIENT_CREDITS"` | `402`       |
| `ErrorCode::Forbidden`           | `"FORBIDDEN"`            | `403`       |
| `ErrorCode::NotFound`            | `"NOT_FOUND"`            | `404`       |
| `ErrorCode::EmailConflict`       | `"EMAIL_CONFLICT"`       | `409`       |
| `ErrorCode::UsernameConflict`    | `"USERNAME_CONFLICT"`    | `409`       |
| `ErrorCode::PayloadTooLarge`     | `"PAYLOAD_TOO_LARGE"`    | `413`       |
| `ErrorCode::UnprocessableEntity` | `"UNPROCESSABLE_ENTITY"` | `422`       |
| `ErrorCode::TooManyRequests`     | `"TOO_MANY_REQUESTS"`    | `429`       |
| `ErrorCode::InternalError`       | `"INTERNAL_ERROR"`       | `500`       |

Methods on `ErrorCode`:

- `pub const fn http_status(self) -> u16`: Returns the numeric HTTP status code.
- `pub const fn status_code(self) -> actix_web::http::StatusCode`: Returns the typed `actix_web` status value.
- `pub const fn as_str(self) -> &'static str`: Returns the uppercase wire code string.

### `ApiErrorBody`

`ApiErrorBody` serializes to JSON with fields `success: bool`, `status: u16`, `code: ErrorCode`, and `message: String`.

### `ApiError`

`ApiError` holds `status: u16`, `code: ErrorCode`, and `message: String`, and implements `actix_web::ResponseError`.

- `ApiError::new(code: ErrorCode, message: impl Into<String>) -> Self`: Constructs an error and masks `InternalError` text.
- `ApiError::bad_request(message: impl Into<String>) -> Self`: Creates a `400` error.
- `ApiError::unauthorized(message: impl Into<String>) -> Self`: Creates a `401` `UNAUTHORIZED` error.
- `ApiError::invalid_credentials(message: impl Into<String>) -> Self`: Creates a `401` `INVALID_CREDENTIALS` error.
- `ApiError::invalid_token(message: impl Into<String>) -> Self`: Creates a `401` `INVALID_TOKEN` error.
- `ApiError::insufficient_credits(message: impl Into<String>) -> Self`: Creates a `402` error.
- `ApiError::forbidden(message: impl Into<String>) -> Self`: Creates a `403` error.
- `ApiError::not_found(message: impl Into<String>) -> Self`: Creates a `404` error.
- `ApiError::email_conflict(message: impl Into<String>) -> Self`: Creates a `409` `EMAIL_CONFLICT` error.
- `ApiError::username_conflict(message: impl Into<String>) -> Self`: Creates a `409` `USERNAME_CONFLICT` error.
- `ApiError::payload_too_large(message: impl Into<String>) -> Self`: Creates a `413` error.
- `ApiError::unprocessable(message: impl Into<String>) -> Self`: Creates a `422` error.
- `ApiError::too_many_requests(message: impl Into<String>) -> Self`: Creates a `429` error.
- `ApiError::internal() -> Self`: Creates a `500` error with `INTERNAL_ERROR_MESSAGE`.
- `to_body(&self) -> ApiErrorBody`: Builds the client-safe JSON body struct.

### `ApiResponse<T>`

`ApiResponse<T>` holds `success: bool`, `status: u16`, and `data: T`, and implements `actix_web::Responder` when `T` implements `Serialize`.

- `ApiResponse::ok(data: T) -> Self`: Sets `success = true` and `status = 200`.
- `ApiResponse::created(data: T) -> Self`: Sets `success = true` and `status = 201`.
- `ApiResponse::accepted(data: T) -> Self`: Sets `success = true` and `status = 202`.
- `ApiResponse::empty() -> ApiResponse<serde_json::Value>`: Sets `status = 204` and emits an empty HTTP body in `respond_to`.

## Security & Safety Guarantees

Both `ApiError::new` and `ApiError::to_body` overwrite any custom text with `INTERNAL_ERROR_MESSAGE` when `code` equals `ErrorCode::InternalError`. This guarantee blocks accidental leaks of database queries, stack traces, or secrets across HTTP `500` responses. The crate also enables `#![forbid(unsafe_code)]` and inherits workspace Clippy lints that deny `unwrap_used`, `expect_used`, `panic`, `todo`, and `unimplemented`.
