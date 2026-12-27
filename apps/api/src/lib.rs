#![forbid(unsafe_code)]

pub mod connectors;
pub mod middleware;
pub mod routes;
pub mod state;

use actix_cors::Cors;
use actix_web::body::MessageBody;
use actix_web::dev::{ServiceFactory, ServiceRequest, ServiceResponse};
use actix_web::error::JsonPayloadError;
use actix_web::http::header::{self, HeaderName};
use actix_web::{App, web};
use db_config::AppConfig;
use db_res_err_msg::ApiError;
use db_telemetry::{DatabuddyRootSpanBuilder, REQUEST_ID_HEADER, RequestIdHeaderMiddleware};
use tracing_actix_web::TracingLogger;

use crate::middleware::SecurityHeadersMiddleware;
use crate::state::{AppState, INTERNAL_SERVICE_SECRET_HEADER};

const MAX_JSON_BODY_BYTES: usize = 65_536;

/// Builds the explicit credentialed CORS middleware from `config.cors_allowed_origins`.
pub fn build_cors(config: &AppConfig) -> Cors {
    let mut cors = Cors::default()
        .allowed_methods(vec!["GET", "POST", "PUT", "PATCH", "DELETE", "OPTIONS"])
        .allowed_headers(vec![
            header::AUTHORIZATION,
            header::CONTENT_TYPE,
            header::ACCEPT,
            HeaderName::from_static(REQUEST_ID_HEADER),
            HeaderName::from_static(INTERNAL_SERVICE_SECRET_HEADER),
        ])
        .expose_headers(vec![HeaderName::from_static(REQUEST_ID_HEADER)])
        .supports_credentials()
        .max_age(3_600);

    for origin in &config.cors_allowed_origins {
        if origin == "*" && !config.is_production() {
            cors = cors.allow_any_origin();
        } else {
            cors = cors.allowed_origin(origin.as_str());
        }
    }

    cors
}

/// Registers shared state, JSON/query error envelopes, and all `/api/v1` routes on an Actix app.
pub fn configure_app(cfg: &mut web::ServiceConfig, state: web::Data<AppState>) {
    let json_cfg = web::JsonConfig::default()
        .limit(MAX_JSON_BODY_BYTES)
        .error_handler(|err, _req| {
            let api_err = match err {
                JsonPayloadError::Overflow { .. }
                | JsonPayloadError::OverflowKnownLength { .. } => {
                    ApiError::payload_too_large("Request payload exceeds maximum allowed size.")
                }
                _ => ApiError::bad_request("Malformed JSON request payload."),
            };
            actix_web::Error::from(api_err)
        });

    let query_cfg = web::QueryConfig::default().error_handler(|_err, _req| {
        actix_web::Error::from(ApiError::bad_request("Invalid query parameters."))
    });

    cfg.app_data(state)
        .app_data(json_cfg)
        .app_data(query_cfg)
        .configure(routes::configure_routes)
        .configure(routes::mcp::configure);
}

/// Constructs the full Actix application with tracing, request-id correlation, security headers, CORS, and routes.
pub fn create_app_factory(
    state: web::Data<AppState>,
) -> App<
    impl ServiceFactory<
        ServiceRequest,
        Config = (),
        Response = ServiceResponse<impl MessageBody>,
        Error = actix_web::Error,
        InitError = (),
    >,
> {
    let cors = build_cors(&state.config);
    App::new()
        .wrap(cors)
        .wrap(SecurityHeadersMiddleware)
        .wrap(RequestIdHeaderMiddleware)
        .wrap(TracingLogger::<DatabuddyRootSpanBuilder>::new())
        .configure(move |cfg| configure_app(cfg, state))
}
