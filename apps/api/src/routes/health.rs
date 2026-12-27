use actix_web::web;
use db_res_err_msg::ApiResponse;
use serde::Serialize;

/// Health status response aligned with `@databuddy/contracts` `HealthStatus`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HealthResponse {
    pub status: &'static str,
    pub service: &'static str,
    pub version: &'static str,
}

pub fn configure(cfg: &mut web::ServiceConfig) {
    cfg.route("/health", web::get().to(health));
}

async fn health() -> ApiResponse<HealthResponse> {
    ApiResponse::ok(HealthResponse {
        status: "ok",
        service: "databuddy-api",
        version: env!("CARGO_PKG_VERSION"),
    })
}
