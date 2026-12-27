#![forbid(unsafe_code)]

use actix_web::body::BoxBody;
use actix_web::http::StatusCode;
use actix_web::{HttpRequest, HttpResponse, Responder, ResponseError};
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Safe generic message returned to clients for all `INTERNAL_ERROR` responses.
pub const INTERNAL_ERROR_MESSAGE: &str = "An internal server error occurred.";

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

    #[must_use]
    pub const fn status_code(self) -> StatusCode {
        match self {
            Self::BadRequest => StatusCode::BAD_REQUEST,
            Self::Unauthorized | Self::InvalidCredentials | Self::InvalidToken => {
                StatusCode::UNAUTHORIZED
            }
            Self::InsufficientCredits => StatusCode::PAYMENT_REQUIRED,
            Self::Forbidden => StatusCode::FORBIDDEN,
            Self::NotFound => StatusCode::NOT_FOUND,
            Self::EmailConflict | Self::UsernameConflict => StatusCode::CONFLICT,
            Self::PayloadTooLarge => StatusCode::PAYLOAD_TOO_LARGE,
            Self::UnprocessableEntity => StatusCode::UNPROCESSABLE_ENTITY,
            Self::TooManyRequests => StatusCode::TOO_MANY_REQUESTS,
            Self::InternalError => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::BadRequest => "BAD_REQUEST",
            Self::Unauthorized => "UNAUTHORIZED",
            Self::InvalidCredentials => "INVALID_CREDENTIALS",
            Self::InvalidToken => "INVALID_TOKEN",
            Self::InsufficientCredits => "INSUFFICIENT_CREDITS",
            Self::Forbidden => "FORBIDDEN",
            Self::NotFound => "NOT_FOUND",
            Self::EmailConflict => "EMAIL_CONFLICT",
            Self::UsernameConflict => "USERNAME_CONFLICT",
            Self::PayloadTooLarge => "PAYLOAD_TOO_LARGE",
            Self::UnprocessableEntity => "UNPROCESSABLE_ENTITY",
            Self::TooManyRequests => "TOO_MANY_REQUESTS",
            Self::InternalError => "INTERNAL_ERROR",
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

/// Core API error type implementing [`actix_web::ResponseError`].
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
        let safe_message = if matches!(code, ErrorCode::InternalError) {
            INTERNAL_ERROR_MESSAGE.to_owned()
        } else {
            message.into()
        };

        Self {
            status: code.http_status(),
            code,
            message: safe_message,
        }
    }

    #[must_use]
    pub fn bad_request(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::BadRequest, message)
    }

    #[must_use]
    pub fn unauthorized(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::Unauthorized, message)
    }

    #[must_use]
    pub fn invalid_credentials(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::InvalidCredentials, message)
    }

    #[must_use]
    pub fn invalid_token(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::InvalidToken, message)
    }

    #[must_use]
    pub fn insufficient_credits(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::InsufficientCredits, message)
    }

    #[must_use]
    pub fn forbidden(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::Forbidden, message)
    }

    #[must_use]
    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::NotFound, message)
    }

    #[must_use]
    pub fn email_conflict(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::EmailConflict, message)
    }

    #[must_use]
    pub fn username_conflict(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::UsernameConflict, message)
    }

    #[must_use]
    pub fn payload_too_large(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::PayloadTooLarge, message)
    }

    #[must_use]
    pub fn unprocessable(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::UnprocessableEntity, message)
    }

    #[must_use]
    pub fn too_many_requests(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::TooManyRequests, message)
    }

    /// Always emits a generic safe client message so internal details never leak.
    #[must_use]
    pub fn internal() -> Self {
        Self::new(ErrorCode::InternalError, INTERNAL_ERROR_MESSAGE)
    }

    #[must_use]
    pub fn to_body(&self) -> ApiErrorBody {
        let safe_message = if matches!(self.code, ErrorCode::InternalError) {
            INTERNAL_ERROR_MESSAGE.to_owned()
        } else {
            self.message.clone()
        };

        ApiErrorBody {
            success: false,
            status: self.code.http_status(),
            code: self.code,
            message: safe_message,
        }
    }
}

impl ResponseError for ApiError {
    fn status_code(&self) -> StatusCode {
        self.code.status_code()
    }

    fn error_response(&self) -> HttpResponse<BoxBody> {
        HttpResponse::build(self.status_code()).json(self.to_body())
    }
}

/// Standard JSON success envelope implementing [`actix_web::Responder`].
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

impl ApiResponse<serde_json::Value> {
    /// Represents a 204 No Content response with no payload.
    #[must_use]
    pub const fn empty() -> Self {
        Self {
            success: true,
            status: 204,
            data: serde_json::Value::Null,
        }
    }
}

impl<T: Serialize> Responder for ApiResponse<T> {
    type Body = BoxBody;

    fn respond_to(self, _req: &HttpRequest) -> HttpResponse<Self::Body> {
        let status = StatusCode::from_u16(self.status).unwrap_or(StatusCode::OK);
        if status == StatusCode::NO_CONTENT {
            return HttpResponse::NoContent().finish();
        }
        HttpResponse::build(status).json(self)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use actix_web::{App, test as actix_test, web};
    use serde_json::Value;

    use super::*;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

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
        assert_eq!(ApiResponse::empty().status, 204);
    }

    #[actix_web::test]
    async fn all_13_error_codes_serialize_exact_http_status_and_json_envelope() -> TestResult {
        let cases: Vec<(ApiError, u16, &str)> = vec![
            (
                ApiError::bad_request("Request parameters are malformed."),
                400,
                "BAD_REQUEST",
            ),
            (
                ApiError::unauthorized("Authentication is required."),
                401,
                "UNAUTHORIZED",
            ),
            (
                ApiError::invalid_credentials("Email or password is incorrect."),
                401,
                "INVALID_CREDENTIALS",
            ),
            (
                ApiError::invalid_token("Session token is expired or invalid."),
                401,
                "INVALID_TOKEN",
            ),
            (
                ApiError::insufficient_credits("Insufficient AI credits remaining."),
                402,
                "INSUFFICIENT_CREDITS",
            ),
            (
                ApiError::forbidden("You do not have access to this workspace."),
                403,
                "FORBIDDEN",
            ),
            (
                ApiError::not_found("Requested dataset was not found."),
                404,
                "NOT_FOUND",
            ),
            (
                ApiError::email_conflict("An account with this email already exists."),
                409,
                "EMAIL_CONFLICT",
            ),
            (
                ApiError::username_conflict("That username is already taken."),
                409,
                "USERNAME_CONFLICT",
            ),
            (
                ApiError::payload_too_large("Uploaded file exceeds the maximum allowed size."),
                413,
                "PAYLOAD_TOO_LARGE",
            ),
            (
                ApiError::unprocessable("CSV header could not be parsed."),
                422,
                "UNPROCESSABLE_ENTITY",
            ),
            (
                ApiError::too_many_requests("Rate limit exceeded; retry shortly."),
                429,
                "TOO_MANY_REQUESTS",
            ),
            (ApiError::internal(), 500, "INTERNAL_ERROR"),
        ];

        assert_eq!(cases.len(), 13);

        let mut seen_messages = HashSet::new();
        for (err, expected_status, expected_code) in cases {
            assert_eq!(err.code.as_str(), expected_code);
            assert_eq!(err.status_code().as_u16(), expected_status);
            assert_ne!(expected_status, 0);

            let resp = err.error_response();
            assert_eq!(resp.status().as_u16(), expected_status);

            let body_bytes = actix_web::body::to_bytes(resp.into_body()).await?;
            let json: Value = serde_json::from_slice(&body_bytes)?;
            assert_eq!(json.get("success"), Some(&Value::Bool(false)));
            assert_eq!(
                json.get("status"),
                Some(&Value::Number(serde_json::Number::from(expected_status)))
            );
            assert_eq!(
                json.get("code"),
                Some(&Value::String(expected_code.to_owned()))
            );
            let msg = json
                .get("message")
                .and_then(Value::as_str)
                .ok_or("missing error message field")?;
            assert!(!msg.is_empty());
            assert!(
                seen_messages.insert(msg.to_owned()),
                "duplicate message detected: {msg}"
            );
        }

        let leaked_attempt = ApiError::new(
            ErrorCode::InternalError,
            "SELECT * FROM secrets WHERE token = 'abc'",
        );
        let resp = leaked_attempt.error_response();
        assert_eq!(resp.status(), StatusCode::INTERNAL_SERVER_ERROR);
        let body_bytes = actix_web::body::to_bytes(resp.into_body()).await?;
        let json: Value = serde_json::from_slice(&body_bytes)?;
        assert_eq!(
            json.get("message"),
            Some(&Value::String(INTERNAL_ERROR_MESSAGE.to_owned()))
        );

        Ok(())
    }

    #[actix_web::test]
    async fn api_response_responder_returns_exact_statuses_and_json_envelopes() -> TestResult {
        let app = actix_test::init_service(
            App::new()
                .route("/ok", web::get().to(|| async { ApiResponse::ok("pong") }))
                .route(
                    "/created",
                    web::post().to(|| async { ApiResponse::created(42_u64) }),
                )
                .route(
                    "/accepted",
                    web::post().to(|| async { ApiResponse::accepted("queued") }),
                )
                .route(
                    "/empty",
                    web::delete().to(|| async { ApiResponse::empty() }),
                )
                .route(
                    "/err",
                    web::get().to(|| async {
                        Result::<ApiResponse<&'static str>, ApiError>::Err(
                            ApiError::insufficient_credits("Need 5 credits."),
                        )
                    }),
                ),
        )
        .await;

        let ok_resp =
            actix_test::call_service(&app, actix_test::TestRequest::get().uri("/ok").to_request())
                .await;
        assert_eq!(ok_resp.status(), StatusCode::OK);
        let ok_json: Value = actix_test::read_body_json(ok_resp).await;
        assert_eq!(
            ok_json,
            serde_json::json!({ "success": true, "status": 200, "data": "pong" })
        );

        let created_resp = actix_test::call_service(
            &app,
            actix_test::TestRequest::post().uri("/created").to_request(),
        )
        .await;
        assert_eq!(created_resp.status(), StatusCode::CREATED);
        let created_json: Value = actix_test::read_body_json(created_resp).await;
        assert_eq!(
            created_json,
            serde_json::json!({ "success": true, "status": 201, "data": 42 })
        );

        let accepted_resp = actix_test::call_service(
            &app,
            actix_test::TestRequest::post()
                .uri("/accepted")
                .to_request(),
        )
        .await;
        assert_eq!(accepted_resp.status(), StatusCode::ACCEPTED);
        let accepted_json: Value = actix_test::read_body_json(accepted_resp).await;
        assert_eq!(
            accepted_json,
            serde_json::json!({ "success": true, "status": 202, "data": "queued" })
        );

        let empty_resp = actix_test::call_service(
            &app,
            actix_test::TestRequest::delete().uri("/empty").to_request(),
        )
        .await;
        assert_eq!(empty_resp.status(), StatusCode::NO_CONTENT);
        let empty_body = actix_test::read_body(empty_resp).await;
        assert!(empty_body.is_empty());

        let err_resp = actix_test::call_service(
            &app,
            actix_test::TestRequest::get().uri("/err").to_request(),
        )
        .await;
        assert_eq!(err_resp.status(), StatusCode::PAYMENT_REQUIRED);
        let err_json: Value = actix_test::read_body_json(err_resp).await;
        assert_eq!(
            err_json,
            serde_json::json!({
                "success": false,
                "status": 402,
                "code": "INSUFFICIENT_CREDITS",
                "message": "Need 5 credits."
            })
        );

        Ok(())
    }
}
