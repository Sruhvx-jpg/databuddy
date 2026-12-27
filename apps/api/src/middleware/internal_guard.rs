use std::future::{Ready, ready};

use actix_web::dev::Payload;
use actix_web::{FromRequest, HttpRequest, web};
use db_crypto::constant_time_eq;
use db_res_err_msg::ApiError;

use crate::state::{AppState, INTERNAL_SERVICE_SECRET_HEADER};

/// Service-to-service authentication guard verifying `X-Internal-Service-Secret` in constant time.
///
/// Normal browser JWTs and missing/mismatched headers ALWAYS receive `403 FORBIDDEN`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InternalServiceAuth;

impl FromRequest for InternalServiceAuth {
    type Error = ApiError;
    type Future = Ready<Result<Self, Self::Error>>;

    fn from_request(req: &HttpRequest, _payload: &mut Payload) -> Self::Future {
        let Some(state) = req.app_data::<web::Data<AppState>>() else {
            return ready(Err(ApiError::internal()));
        };

        let Some(provided_header) = req.headers().get(INTERNAL_SERVICE_SECRET_HEADER) else {
            return ready(Err(ApiError::forbidden("Forbidden.")));
        };

        let Ok(provided) = provided_header.to_str() else {
            return ready(Err(ApiError::forbidden("Forbidden.")));
        };

        let expected = state.config.internal_service_secret.expose().as_bytes();
        if !constant_time_eq(provided.as_bytes(), expected) {
            return ready(Err(ApiError::forbidden("Forbidden.")));
        }

        ready(Ok(Self))
    }
}
