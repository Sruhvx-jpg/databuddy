use std::sync::Arc;

use actix_web::http::header;
use actix_web::{HttpRequest, HttpResponse, web};
use bytes::Bytes;
use cookie::Cookie;
use db_mcp::{
    BoxFuture, LoadedMcpDataset, McpDatasetProvider, McpError, McpHttpResponse, McpServer,
};
use db_res_err_msg::{ApiError, ErrorCode};
use uuid::Uuid;

use crate::middleware::validate_mutating_origin;
use crate::routes::data::load_owned_dataset_and_sidecars;
use crate::state::{AUTH_COOKIE_NAME, AppState};

const MAX_MCP_BODY_BYTES: usize = 65_536;

/// Tenant-scoped dataset loader bridging `db-mcp` with `apps/api`'s internal & external-S3 loaders.
#[derive(Debug, Clone)]
struct ApiMcpDatasetProvider {
    state: AppState,
}

impl McpDatasetProvider for ApiMcpDatasetProvider {
    fn load_dataset<'a>(
        &'a self,
        user_id: Uuid,
        dataset_id: Uuid,
    ) -> BoxFuture<'a, Result<LoadedMcpDataset, McpError>> {
        Box::pin(async move {
            let (dataset, base_parquet, active_sidecars) =
                load_owned_dataset_and_sidecars(&self.state, user_id, dataset_id)
                    .await
                    .map_err(|api_err| match api_err.code {
                        ErrorCode::NotFound => McpError::DatasetNotFound,
                        ErrorCode::BadRequest | ErrorCode::UnprocessableEntity => {
                            McpError::InvalidParams(api_err.message)
                        }
                        ErrorCode::Unauthorized | ErrorCode::InvalidToken => McpError::Unauthorized,
                        _ => McpError::Internal(api_err.message),
                    })?;

            Ok(LoadedMcpDataset {
                dataset,
                base_parquet,
                active_sidecars,
            })
        })
    }
}

/// Mounts the hardened Streamable HTTP `/mcp` endpoint at application root.
pub fn configure(cfg: &mut web::ServiceConfig) {
    cfg.service(
        web::resource("/mcp")
            .route(web::post().to(mcp_post))
            .route(web::delete().to(mcp_delete))
            .route(web::get().to(mcp_method_not_allowed)),
    );
}

fn build_mcp_server(state: &AppState) -> McpServer {
    let provider = Arc::new(ApiMcpDatasetProvider {
        state: state.clone(),
    });
    McpServer::new(
        state.db.clone(),
        Arc::clone(&state.storage),
        Arc::clone(&state.stats),
        Arc::clone(&state.data_ops),
        Arc::clone(&state.jwt),
        provider,
    )
}

async fn mcp_post(
    req: HttpRequest,
    body: Bytes,
    state: web::Data<AppState>,
) -> Result<HttpResponse, ApiError> {
    if body.len() > MAX_MCP_BODY_BYTES {
        return Err(ApiError::payload_too_large(
            "MCP request payload exceeds maximum allowed size.",
        ));
    }

    let token = extract_mcp_token(&req);
    let server = build_mcp_server(state.get_ref());

    // Authenticate JWT first so unauthenticated/tampered tokens always return 401.
    let _user_id = server
        .authenticate(token.as_deref())
        .await
        .map_err(|_| ApiError::unauthorized("Authentication required."))?;

    validate_mutating_origin(&req, &state.config)?;

    let response = server
        .handle_jsonrpc_request(token.as_deref(), &body)
        .await
        .map_err(|err| match err {
            McpError::Unauthorized => ApiError::unauthorized("Authentication required."),
            McpError::DatasetNotFound => ApiError::not_found("Requested dataset was not found."),
            McpError::InvalidParams(msg) => ApiError::bad_request(msg),
            McpError::DisallowedTool(name) => {
                ApiError::bad_request(format!("Unknown or disallowed MCP tool: {name}"))
            }
            McpError::Internal(msg) => {
                tracing::error!(error = %msg, "MCP request handling error");
                ApiError::internal()
            }
        })?;

    match response {
        McpHttpResponse::Accepted => Ok(HttpResponse::Accepted().finish()),
        McpHttpResponse::Json(payload) => Ok(HttpResponse::Ok()
            .content_type("application/json")
            .json(payload)),
    }
}

async fn mcp_delete(
    req: HttpRequest,
    state: web::Data<AppState>,
) -> Result<HttpResponse, ApiError> {
    let token = extract_mcp_token(&req);
    let server = build_mcp_server(state.get_ref());

    let _user_id = server
        .authenticate(token.as_deref())
        .await
        .map_err(|_| ApiError::unauthorized("Authentication required."))?;

    validate_mutating_origin(&req, &state.config)?;

    Ok(HttpResponse::Ok()
        .content_type("application/json")
        .json(serde_json::json!({ "closed": true })))
}

async fn mcp_method_not_allowed() -> HttpResponse {
    HttpResponse::MethodNotAllowed()
        .insert_header((header::ALLOW, "POST, DELETE"))
        .json(serde_json::json!({
            "success": false,
            "status": 405,
            "code": "METHOD_NOT_ALLOWED",
            "message": "Use POST or DELETE for Streamable HTTP MCP requests."
        }))
}

/// Extracts a JWT token from `Authorization: Bearer <token>` or the `databuddy_session` cookie.
///
/// If an `Authorization` header is present and malformed, returns `None` (causing `401`).
fn extract_mcp_token(req: &HttpRequest) -> Option<String> {
    if let Some(auth_header) = req.headers().get(header::AUTHORIZATION) {
        let raw = auth_header.to_str().ok()?;
        let (scheme, credentials) = raw.split_once(' ')?;
        if !scheme.eq_ignore_ascii_case("bearer") {
            return None;
        }
        let token = credentials.trim();
        if token.is_empty() {
            return None;
        }
        return Some(token.to_owned());
    }

    for header_val in req.headers().get_all(header::COOKIE) {
        if let Ok(cookie_header) = header_val.to_str() {
            for parsed in Cookie::split_parse(cookie_header) {
                if let Ok(cookie) = parsed
                    && cookie.name() == AUTH_COOKIE_NAME
                {
                    let value = cookie.value().trim();
                    if !value.is_empty() {
                        return Some(value.to_owned());
                    }
                }
            }
        }
    }

    None
}
