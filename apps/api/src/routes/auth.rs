use std::sync::Arc;

use actix_web::http::header;
use actix_web::{HttpRequest, HttpResponse, web};
use cookie::{CookieBuilder, SameSite};
use db_crypto::PasswordHasher;
use db_db::{AuditAction, DbError, UserRecord};
use db_res_err_msg::{ApiError, ApiResponse};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::middleware::{AuthUser, client_ip_from_request, validate_mutating_origin};
use crate::state::{AUTH_COOKIE_NAME, AppState};

const AUTH_SIGNUP_BUCKET: &str = "auth_signup";
const AUTH_LOGIN_BUCKET: &str = "auth_login";
const MIN_USERNAME_LEN: usize = 3;
const MAX_USERNAME_LEN: usize = 32;
const MIN_PASSWORD_LEN: usize = 8;
const MAX_PASSWORD_LEN: usize = 128;
const MAX_EMAIL_LEN: usize = 254;
const MAX_EMAIL_LOCAL_LEN: usize = 64;

/// Signup payload aligned 1:1 with `@databuddy/contracts` `SignupRequest`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SignupRequest {
    pub email: String,
    pub username: String,
    pub password: String,
}

/// Login payload aligned 1:1 with `@databuddy/contracts` `LoginRequest`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoginRequest {
    pub identifier: String,
    pub password: String,
}

/// Public authenticated user representation aligned 1:1 with `@databuddy/contracts` `AuthUser`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthUserDto {
    pub id: Uuid,
    pub email: String,
    pub username: String,
    pub credits_balance: i64,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

impl From<UserRecord> for AuthUserDto {
    fn from(user: UserRecord) -> Self {
        Self {
            id: user.id,
            email: user.email,
            username: user.username,
            credits_balance: user.credits_balance,
            created_at: user.created_at,
        }
    }
}

impl From<AuthUser> for AuthUserDto {
    fn from(user: AuthUser) -> Self {
        Self {
            id: user.id,
            email: user.email,
            username: user.username,
            credits_balance: user.credits_balance,
            created_at: user.created_at,
        }
    }
}

/// Auth session response aligned 1:1 with `@databuddy/contracts` `AuthSessionResponse`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthSessionResponse {
    pub user: AuthUserDto,
}

/// Logout confirmation payload.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogoutResponse {
    pub logged_out: bool,
}

pub fn configure(cfg: &mut web::ServiceConfig) {
    cfg.service(
        web::scope("/auth")
            .route("/signup", web::post().to(signup))
            .route("/login", web::post().to(login))
            .route("/me", web::get().to(me))
            .route("/logout", web::post().to(logout)),
    );
}

async fn signup(
    req: HttpRequest,
    state: web::Data<AppState>,
    body: web::Json<SignupRequest>,
) -> Result<HttpResponse, ApiError> {
    validate_mutating_origin(&req, &state.config)?;

    let client_ip = client_ip_from_request(&req);
    state
        .rate_limiter
        .check_default(AUTH_SIGNUP_BUCKET, &client_ip)?;

    let email = validate_email(&body.email)?;
    let username = validate_username(&body.username)?;
    validate_password(&body.password)?;

    let password_plain = body.password.clone();
    let hasher = Arc::clone(&state.hasher);
    let password_hash = tokio::task::spawn_blocking(move || hasher.hash_password(&password_plain))
        .await
        .map_err(|err| {
            tracing::error!(error = %err, "password hashing task failed");
            ApiError::internal()
        })?
        .map_err(|err| {
            tracing::error!(error = %err, "password hashing failed");
            ApiError::internal()
        })?;

    let user = state
        .db
        .create_user_with_starter_credits(
            &email,
            &username,
            &password_hash,
            state.config.starter_ai_credits,
        )
        .await
        .map_err(|err| match err {
            DbError::EmailConflict => {
                ApiError::email_conflict("An account with this email already exists.")
            }
            DbError::UsernameConflict => {
                ApiError::username_conflict("That username is already taken.")
            }
            other => {
                tracing::error!(error = %other, "failed to create user");
                ApiError::internal()
            }
        })?;

    let token = state
        .jwt
        .issue(user.id, state.config.jwt_ttl_seconds)
        .map_err(|err| {
            tracing::error!(error = %err, "failed to issue signup session token");
            ApiError::internal()
        })?;

    if let Err(err) = state
        .db
        .append_audit_log(
            Some(user.id),
            AuditAction::AuthSignup,
            Some(&user.id.to_string()),
            r#"{"method":"password"}"#,
        )
        .await
    {
        tracing::error!(error = %err, user_id = %user.id, "failed to append AUTH_SIGNUP audit log");
        return Err(ApiError::internal());
    }

    let cookie = build_session_cookie(
        &token,
        state.config.jwt_ttl_seconds,
        state.config.cookie_secure,
    );
    let payload = AuthSessionResponse { user: user.into() };

    Ok(HttpResponse::Created()
        .insert_header((header::SET_COOKIE, cookie))
        .json(ApiResponse::created(payload)))
}

async fn login(
    req: HttpRequest,
    state: web::Data<AppState>,
    body: web::Json<LoginRequest>,
) -> Result<HttpResponse, ApiError> {
    validate_mutating_origin(&req, &state.config)?;

    let client_ip = client_ip_from_request(&req);
    state
        .rate_limiter
        .check_default(AUTH_LOGIN_BUCKET, &client_ip)?;

    let identifier = body.identifier.trim();
    if identifier.is_empty() || body.password.is_empty() {
        return Err(ApiError::invalid_credentials(
            "Invalid email, username, or password.",
        ));
    }

    let lookup = state
        .db
        .find_user_for_login(identifier)
        .await
        .map_err(|err| {
            tracing::error!(error = %err, "failed to query user for login");
            ApiError::internal()
        })?;

    let password_plain = body.password.clone();
    let hasher = Arc::clone(&state.hasher);

    let authenticated_user = match lookup {
        Some((user, stored_hash)) => {
            let valid = tokio::task::spawn_blocking(move || {
                hasher.verify_password(&password_plain, &stored_hash)
            })
            .await
            .map_err(|err| {
                tracing::error!(error = %err, "password verification task failed");
                ApiError::internal()
            })?
            .unwrap_or(false);

            if valid { Some(user) } else { None }
        }
        None => {
            // Constant-work timing shield to resist user-enumeration via response latency.
            let dummy_hash = state.dummy_password_hash().to_owned();
            let _ = tokio::task::spawn_blocking(move || {
                hasher.verify_password(&password_plain, &dummy_hash)
            })
            .await;
            None
        }
    };

    let Some(user) = authenticated_user else {
        return Err(ApiError::invalid_credentials(
            "Invalid email, username, or password.",
        ));
    };

    let token = state
        .jwt
        .issue(user.id, state.config.jwt_ttl_seconds)
        .map_err(|err| {
            tracing::error!(error = %err, "failed to issue login session token");
            ApiError::internal()
        })?;

    if let Err(err) = state
        .db
        .append_audit_log(
            Some(user.id),
            AuditAction::AuthLogin,
            Some(&user.id.to_string()),
            r#"{"method":"password"}"#,
        )
        .await
    {
        tracing::error!(error = %err, user_id = %user.id, "failed to append AUTH_LOGIN audit log");
        return Err(ApiError::internal());
    }

    let cookie = build_session_cookie(
        &token,
        state.config.jwt_ttl_seconds,
        state.config.cookie_secure,
    );
    let payload = AuthSessionResponse { user: user.into() };

    Ok(HttpResponse::Ok()
        .insert_header((header::SET_COOKIE, cookie))
        .json(ApiResponse::ok(payload)))
}

async fn me(user: AuthUser) -> ApiResponse<AuthSessionResponse> {
    ApiResponse::ok(AuthSessionResponse { user: user.into() })
}

async fn logout(req: HttpRequest, state: web::Data<AppState>) -> Result<HttpResponse, ApiError> {
    validate_mutating_origin(&req, &state.config)?;

    let cookie = build_clear_session_cookie(state.config.cookie_secure);
    Ok(HttpResponse::Ok()
        .insert_header((header::SET_COOKIE, cookie))
        .json(ApiResponse::ok(LogoutResponse { logged_out: true })))
}

fn build_session_cookie(token: &str, ttl_seconds: u64, secure: bool) -> String {
    let max_age_secs = i64::try_from(ttl_seconds).unwrap_or(86_400);
    CookieBuilder::new(AUTH_COOKIE_NAME, token)
        .http_only(true)
        .path("/")
        .same_site(SameSite::Lax)
        .max_age(cookie::time::Duration::seconds(max_age_secs))
        .secure(secure)
        .build()
        .to_string()
}

fn build_clear_session_cookie(secure: bool) -> String {
    CookieBuilder::new(AUTH_COOKIE_NAME, "")
        .http_only(true)
        .path("/")
        .same_site(SameSite::Lax)
        .max_age(cookie::time::Duration::ZERO)
        .secure(secure)
        .build()
        .to_string()
}

fn validate_email(raw: &str) -> Result<String, ApiError> {
    let trimmed = raw.trim().to_ascii_lowercase();
    if trimmed.is_empty()
        || trimmed.len() > MAX_EMAIL_LEN
        || trimmed.chars().any(char::is_whitespace)
    {
        return Err(ApiError::bad_request(
            "Please provide a valid email address.",
        ));
    }

    let mut parts = trimmed.split('@');
    let Some(local) = parts.next() else {
        return Err(ApiError::bad_request(
            "Please provide a valid email address.",
        ));
    };
    let Some(domain) = parts.next() else {
        return Err(ApiError::bad_request(
            "Please provide a valid email address.",
        ));
    };
    if parts.next().is_some()
        || local.is_empty()
        || local.len() > MAX_EMAIL_LOCAL_LEN
        || domain.is_empty()
        || !domain.contains('.')
    {
        return Err(ApiError::bad_request(
            "Please provide a valid email address.",
        ));
    }

    let valid_labels = domain.split('.').all(|label| {
        !label.is_empty()
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '-')
    });
    if !valid_labels {
        return Err(ApiError::bad_request(
            "Please provide a valid email address.",
        ));
    }

    Ok(trimmed)
}

fn validate_username(raw: &str) -> Result<String, ApiError> {
    let trimmed = raw.trim();
    if trimmed.len() < MIN_USERNAME_LEN || trimmed.len() > MAX_USERNAME_LEN {
        return Err(ApiError::bad_request(
            "Username must be between 3 and 32 characters.",
        ));
    }
    if !trimmed
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
    {
        return Err(ApiError::bad_request(
            "Username may only contain letters, numbers, underscores, and hyphens.",
        ));
    }
    Ok(trimmed.to_owned())
}

fn validate_password(raw: &str) -> Result<(), ApiError> {
    let char_count = raw.chars().count();
    if !(MIN_PASSWORD_LEN..=MAX_PASSWORD_LEN).contains(&char_count) {
        return Err(ApiError::bad_request(
            "Password must be between 8 and 128 characters.",
        ));
    }
    let has_letter = raw.chars().any(|ch| ch.is_ascii_alphabetic());
    let has_digit = raw.chars().any(|ch| ch.is_ascii_digit());
    if !has_letter || !has_digit {
        return Err(ApiError::bad_request(
            "Password must include at least one letter and one number.",
        ));
    }
    Ok(())
}
