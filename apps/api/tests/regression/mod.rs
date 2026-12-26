use std::collections::HashSet;

use actix_web::{App, test as actix_test, web};
use api::middleware::SecurityHeadersMiddleware;
use api::routes::credits::calculate_credits_used;
use db_http::{ApiError, ApiResponse, ErrorCode, INTERNAL_ERROR_MESSAGE};
use db_telemetry::RequestIdHeaderMiddleware;
use serde_json::{Value, json};

use crate::common::TestResult;

#[actix_web::test]
async fn every_error_code_variant_has_exact_status_code_envelope_and_distinct_message() -> TestResult
{
    let cases: Vec<(ErrorCode, u16, &'static str, &'static str)> = vec![
        (
            ErrorCode::BadRequest,
            400,
            "BAD_REQUEST",
            "Malformed request parameters.",
        ),
        (
            ErrorCode::Unauthorized,
            401,
            "UNAUTHORIZED",
            "Authentication required.",
        ),
        (
            ErrorCode::InvalidCredentials,
            401,
            "INVALID_CREDENTIALS",
            "Invalid email, username, or password.",
        ),
        (
            ErrorCode::InvalidToken,
            401,
            "INVALID_TOKEN",
            "Invalid or expired token.",
        ),
        (
            ErrorCode::InsufficientCredits,
            402,
            "INSUFFICIENT_CREDITS",
            "Insufficient AI credits remaining.",
        ),
        (
            ErrorCode::Forbidden,
            403,
            "FORBIDDEN",
            "Access to this resource is forbidden.",
        ),
        (
            ErrorCode::NotFound,
            404,
            "NOT_FOUND",
            "Requested resource was not found.",
        ),
        (
            ErrorCode::EmailConflict,
            409,
            "EMAIL_CONFLICT",
            "An account with this email already exists.",
        ),
        (
            ErrorCode::UsernameConflict,
            409,
            "USERNAME_CONFLICT",
            "That username is already taken.",
        ),
        (
            ErrorCode::PayloadTooLarge,
            413,
            "PAYLOAD_TOO_LARGE",
            "Request payload exceeds maximum allowed size.",
        ),
        (
            ErrorCode::UnprocessableEntity,
            422,
            "UNPROCESSABLE_ENTITY",
            "Request entity could not be processed.",
        ),
        (
            ErrorCode::TooManyRequests,
            429,
            "TOO_MANY_REQUESTS",
            "Too many requests. Please try again shortly.",
        ),
        (
            ErrorCode::InternalError,
            500,
            "INTERNAL_ERROR",
            INTERNAL_ERROR_MESSAGE,
        ),
    ];

    // Pin exact cardinality of the frozen ErrorCode taxonomy
    assert_eq!(cases.len(), 13);

    let app = actix_test::init_service(
        App::new()
            .wrap(SecurityHeadersMiddleware)
            .wrap(RequestIdHeaderMiddleware)
            .route(
                "/error/{variant}",
                web::get().to(|path: web::Path<String>| async move {
                    let err = match path.as_str() {
                        "BAD_REQUEST" => ApiError::bad_request("Malformed request parameters."),
                        "UNAUTHORIZED" => ApiError::unauthorized("Authentication required."),
                        "INVALID_CREDENTIALS" => {
                            ApiError::invalid_credentials("Invalid email, username, or password.")
                        }
                        "INVALID_TOKEN" => ApiError::invalid_token("Invalid or expired token."),
                        "INSUFFICIENT_CREDITS" => {
                            ApiError::insufficient_credits("Insufficient AI credits remaining.")
                        }
                        "FORBIDDEN" => ApiError::forbidden("Access to this resource is forbidden."),
                        "NOT_FOUND" => ApiError::not_found("Requested resource was not found."),
                        "EMAIL_CONFLICT" => {
                            ApiError::email_conflict("An account with this email already exists.")
                        }
                        "USERNAME_CONFLICT" => {
                            ApiError::username_conflict("That username is already taken.")
                        }
                        "PAYLOAD_TOO_LARGE" => ApiError::payload_too_large(
                            "Request payload exceeds maximum allowed size.",
                        ),
                        "UNPROCESSABLE_ENTITY" => {
                            ApiError::unprocessable("Request entity could not be processed.")
                        }
                        "TOO_MANY_REQUESTS" => ApiError::too_many_requests(
                            "Too many requests. Please try again shortly.",
                        ),
                        _ => ApiError::internal(),
                    };
                    Result::<ApiResponse<()>, ApiError>::Err(err)
                }),
            ),
    )
    .await;

    let mut seen_messages = HashSet::new();
    let mut seen_codes = HashSet::new();

    for (code_variant, expected_status, expected_code, expected_message) in cases {
        assert_eq!(code_variant.http_status(), expected_status);
        assert_eq!(code_variant.as_str(), expected_code);
        assert!(seen_codes.insert(expected_code));

        let req = actix_test::TestRequest::get()
            .uri(&format!("/error/{expected_code}"))
            .to_request();
        let resp = actix_test::call_service(&app, req).await;

        assert_eq!(resp.status().as_u16(), expected_status);
        assert_eq!(
            resp.headers()
                .get("x-content-type-options")
                .ok_or("missing security header on error response")?
                .to_str()?,
            "nosniff"
        );

        let body: Value = actix_test::read_body_json(resp).await;
        assert_eq!(body["success"], json!(false));
        assert_eq!(body["status"], json!(expected_status));
        assert_eq!(body["code"], json!(expected_code));

        let actual_msg = body["message"]
            .as_str()
            .ok_or("missing message field in error envelope")?;
        assert_eq!(actual_msg, expected_message);
        assert!(
            seen_messages.insert(actual_msg.to_owned()),
            "duplicate message found across ErrorCode variants: {actual_msg}"
        );
    }

    assert_eq!(seen_codes.len(), 13);
    assert_eq!(seen_messages.len(), 13);
    Ok(())
}

#[test]
fn credit_formula_matches_frozen_us_7_1_specification() {
    assert_eq!(calculate_credits_used(0, 0), 1);
    assert_eq!(calculate_credits_used(1, 0), 1);
    assert_eq!(calculate_credits_used(1_000, 0), 1);
    assert_eq!(calculate_credits_used(1_001, 0), 2);
    assert_eq!(calculate_credits_used(400, 200), 1);
    assert_eq!(calculate_credits_used(401, 200), 2);
    assert_eq!(calculate_credits_used(1_200, 400), 3);
    assert_eq!(calculate_credits_used(-500, -500), 1);
}
