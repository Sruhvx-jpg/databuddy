#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Frozen HTTP error code taxonomy aligned 1:1 with `@databuddy/contracts`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ErrorCode {
    BadRequest,
    Unauthorized,
    InvalidCredentials,
    InvalidToken,
    InsufficientCredits,
    Forbidden,
    NotFound,
    EmailConflict,
    UsernameConflict,
    PayloadTooLarge,
    UnprocessableEntity,
    TooManyRequests,
    InternalError,
}

impl ErrorCode {
    #[must_use]
    pub const fn http_status(self) -> u16 {
        match self {
            Self::BadRequest => 400,
            Self::Unauthorized | Self::InvalidCredentials | Self::InvalidToken => 401,
            Self::InsufficientCredits => 402,
            Self::Forbidden => 403,
            Self::NotFound => 404,
            Self::EmailConflict | Self::UsernameConflict => 409,
            Self::PayloadTooLarge => 413,
            Self::UnprocessableEntity => 422,
            Self::TooManyRequests => 429,
            Self::InternalError => 500,
        }
    }
}

/// Standard JSON error envelope (zero stack traces, SQL, or secret leaks).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiErrorBody {
    pub success: bool,
    pub status: u16,
    pub code: ErrorCode,
    pub message: String,
}

/// Core API error type; `actix_web::ResponseError` impl lands in Sprint 1.
#[derive(Debug, Error)]
#[error("{code:?} ({status}): {message}")]
pub struct ApiError {
    pub status: u16,
    pub code: ErrorCode,
    pub message: String,
}

impl ApiError {
    #[must_use]
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            status: code.http_status(),
            code,
            message: message.into(),
        }
    }

    #[must_use]
    pub fn to_body(&self) -> ApiErrorBody {
        ApiErrorBody {
            success: false,
            status: self.status,
            code: self.code,
            message: self.message.clone(),
        }
    }
}

/// Standard JSON success envelope.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiResponse<T> {
    pub success: bool,
    pub status: u16,
    pub data: T,
}

impl<T> ApiResponse<T> {
    #[must_use]
    pub const fn ok(data: T) -> Self {
        Self {
            success: true,
            status: 200,
            data,
        }
    }

    #[must_use]
    pub const fn created(data: T) -> Self {
        Self {
            success: true,
            status: 201,
            data,
        }
    }

    #[must_use]
    pub const fn accepted(data: T) -> Self {
        Self {
            success: true,
            status: 202,
            data,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_codes_map_to_frozen_statuses() {
        assert_eq!(ErrorCode::BadRequest.http_status(), 400);
        assert_eq!(ErrorCode::Unauthorized.http_status(), 401);
        assert_eq!(ErrorCode::InvalidCredentials.http_status(), 401);
        assert_eq!(ErrorCode::InvalidToken.http_status(), 401);
        assert_eq!(ErrorCode::InsufficientCredits.http_status(), 402);
        assert_eq!(ErrorCode::Forbidden.http_status(), 403);
        assert_eq!(ErrorCode::NotFound.http_status(), 404);
        assert_eq!(ErrorCode::EmailConflict.http_status(), 409);
        assert_eq!(ErrorCode::UsernameConflict.http_status(), 409);
        assert_eq!(ErrorCode::PayloadTooLarge.http_status(), 413);
        assert_eq!(ErrorCode::UnprocessableEntity.http_status(), 422);
        assert_eq!(ErrorCode::TooManyRequests.http_status(), 429);
        assert_eq!(ErrorCode::InternalError.http_status(), 500);
    }

    #[test]
    fn api_response_helpers_set_exact_statuses() {
        assert_eq!(ApiResponse::ok("ping").status, 200);
        assert_eq!(ApiResponse::created("id").status, 201);
        assert_eq!(ApiResponse::accepted("job").status, 202);
    }
}
