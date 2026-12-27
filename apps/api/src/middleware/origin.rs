use actix_web::HttpRequest;
use actix_web::http::header;
use db_config::AppConfig;
use db_res_err_msg::ApiError;

/// Validates the `Origin` header on mutating browser endpoints against `config.cors_allowed_origins`.
///
/// Requests without an `Origin` header (e.g. non-browser clients or same-origin calls) are permitted.
/// Cross-origin browser requests with an untrusted `Origin` receive `403 FORBIDDEN`.
pub fn validate_mutating_origin(req: &HttpRequest, config: &AppConfig) -> Result<(), ApiError> {
    let Some(origin_header) = req.headers().get(header::ORIGIN) else {
        return Ok(());
    };

    let Ok(origin_raw) = origin_header.to_str() else {
        return Err(ApiError::forbidden("Untrusted request origin."));
    };

    let normalized_origin = origin_raw.trim().trim_end_matches('/');
    if normalized_origin.is_empty() {
        return Err(ApiError::forbidden("Untrusted request origin."));
    }

    let allowed = config.cors_allowed_origins.iter().any(|allowed_origin| {
        let normalized_allowed = allowed_origin.trim().trim_end_matches('/');
        (!config.is_production() && normalized_allowed == "*")
            || normalized_allowed.eq_ignore_ascii_case(normalized_origin)
    });

    if !allowed {
        return Err(ApiError::forbidden("Untrusted request origin."));
    }

    Ok(())
}
