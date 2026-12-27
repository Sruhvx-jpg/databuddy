use std::future::Future;
use std::pin::Pin;

use actix_web::dev::Payload;
use actix_web::http::header;
use actix_web::{FromRequest, HttpRequest, web};
use cookie::Cookie;
use db_res_err_msg::ApiError;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::state::{AUTH_COOKIE_NAME, AppState};

/// Authenticated user identity extracted from the `databuddy_session` `HttpOnly` cookie or `Authorization: Bearer` header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthUser {
    pub id: Uuid,
    pub email: String,
    pub username: String,
    pub credits_balance: i64,
    pub created_at: OffsetDateTime,
}

impl FromRequest for AuthUser {
    type Error = ApiError;
    type Future = Pin<Box<dyn Future<Output = Result<Self, Self::Error>>>>;

    fn from_request(req: &HttpRequest, _payload: &mut Payload) -> Self::Future {
        let Some(state) = req.app_data::<web::Data<AppState>>().cloned() else {
            return Box::pin(async { Err(ApiError::internal()) });
        };

        let extracted = extract_session_token(req);

        Box::pin(async move {
            let token = match extracted {
                TokenExtraction::Found(token) => token,
                TokenExtraction::Missing => {
                    return Err(ApiError::unauthorized("Authentication required."));
                }
                TokenExtraction::Malformed => {
                    return Err(ApiError::invalid_token("Invalid or expired token."));
                }
            };

            let claims = state
                .jwt
                .verify(&token)
                .map_err(|_| ApiError::invalid_token("Invalid or expired token."))?;

            let user = state
                .db
                .find_user_by_id(claims.sub)
                .await
                .map_err(|err| {
                    tracing::error!(error = %err, "failed to look up authenticated user");
                    ApiError::internal()
                })?
                .ok_or_else(|| ApiError::invalid_token("Invalid or expired token."))?;

            Ok(Self {
                id: user.id,
                email: user.email,
                username: user.username,
                credits_balance: user.credits_balance,
                created_at: user.created_at,
            })
        })
    }
}

enum TokenExtraction {
    Found(String),
    Missing,
    Malformed,
}

fn extract_session_token(req: &HttpRequest) -> TokenExtraction {
    for header_val in req.headers().get_all(header::COOKIE) {
        if let Ok(cookie_header) = header_val.to_str() {
            for parsed in Cookie::split_parse(cookie_header) {
                if let Ok(cookie) = parsed
                    && cookie.name() == AUTH_COOKIE_NAME
                {
                    let value = cookie.value().trim();
                    if !value.is_empty() {
                        return TokenExtraction::Found(value.to_owned());
                    }
                }
            }
        }
    }

    if let Some(auth_header) = req.headers().get(header::AUTHORIZATION) {
        let Ok(raw) = auth_header.to_str() else {
            return TokenExtraction::Malformed;
        };
        let mut parts = raw.splitn(2, ' ');
        let Some(scheme) = parts.next() else {
            return TokenExtraction::Malformed;
        };
        let Some(credentials) = parts.next() else {
            return TokenExtraction::Malformed;
        };
        if !scheme.eq_ignore_ascii_case("bearer") {
            return TokenExtraction::Malformed;
        }
        let token = credentials.trim();
        if token.is_empty() {
            return TokenExtraction::Malformed;
        }
        return TokenExtraction::Found(token.to_owned());
    }

    TokenExtraction::Missing
}
