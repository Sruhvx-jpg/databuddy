use actix_web::{HttpRequest, web};
use db_data_ops::{CleaningPreview, DataOpsError, parse_cleaning_operation};
use db_db::{AuditAction, CleaningSidecarRecord, DbError, NewCleaningSidecar};
use db_res_err_msg::{ApiError, ApiResponse};
use db_storage::{DatasetObjectStore, StorageError, sidecar_parquet_key};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::middleware::{AuthUser, validate_mutating_origin};
use crate::routes::data::{
    load_dataset_base_parquet, load_owned_dataset_and_sidecars, parse_dataset_uuid,
};
use crate::state::AppState;

const DEFAULT_PREVIEW_LIMIT: usize = 50;
const MAX_PREVIEW_LIMIT: usize = 500;

/// Request payload for `POST /api/v1/cleaning/apply` aligned 1:1 with `@databuddy/contracts`.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanColumnRequest {
    pub dataset_id: Uuid,
    pub column_name: String,
    pub transform: String,
    pub fill_value: Option<String>,
    pub cast_target: Option<String>,
}

/// Cleaning sidecar summary DTO aligned 1:1 with `@databuddy/contracts` `CleaningSidecarSummary`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CleaningSidecarSummaryDto {
    pub id: Uuid,
    pub dataset_id: Uuid,
    pub column_name: String,
    pub transform: String,
    pub storage_key: String,
    pub active: bool,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

impl From<CleaningSidecarRecord> for CleaningSidecarSummaryDto {
    fn from(record: CleaningSidecarRecord) -> Self {
        Self {
            id: record.id,
            dataset_id: record.dataset_id,
            column_name: record.column_name,
            transform: record.transform,
            storage_key: record.storage_key,
            active: record.active,
            created_at: record.created_at,
        }
    }
}

/// Response payload for `POST /api/v1/cleaning/apply` (`201 Created`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplyCleaningResponse {
    pub sidecar: CleaningSidecarSummaryDto,
    pub preview: CleaningPreview,
}

/// Response payload for `GET /api/v1/cleaning/{dataset_id}/sidecars`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListSidecarsResponse {
    pub sidecars: Vec<CleaningSidecarSummaryDto>,
}

/// Query parameters for `GET /api/v1/cleaning/{dataset_id}/preview/{column_name}`.
#[derive(Debug, Clone, Deserialize)]
pub struct PreviewQuery {
    pub limit: Option<usize>,
}

/// Request payload for `POST /api/v1/cleaning/revert` aligned 1:1 with `@databuddy/contracts`.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RevertCleaningRequest {
    pub dataset_id: Uuid,
    pub column_name: String,
}

/// Response payload for `POST /api/v1/cleaning/revert` (`200 OK`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RevertCleaningResponse {
    pub reverted: bool,
    pub dataset_id: Uuid,
    pub column_name: String,
}

/// Mounts all `/api/v1/cleaning` routes (authenticated, zero AI credits).
pub fn configure(cfg: &mut web::ServiceConfig) {
    cfg.service(
        web::scope("/cleaning")
            .route("/apply", web::post().to(apply_cleaning))
            .route("/revert", web::post().to(revert_cleaning))
            .route("/{dataset_id}/sidecars", web::get().to(list_sidecars))
            .route(
                "/{dataset_id}/preview/{column_name}",
                web::get().to(preview_cleaning),
            ),
    );
}

async fn apply_cleaning(
    req: HttpRequest,
    auth: AuthUser,
    body: web::Json<CleanColumnRequest>,
    state: web::Data<AppState>,
) -> Result<ApiResponse<ApplyCleaningResponse>, ApiError> {
    validate_mutating_origin(&req, &state.config)?;

    let payload = body.into_inner();
    let column_name = payload.column_name.trim().to_owned();
    if column_name.is_empty() {
        return Err(ApiError::bad_request("Column name must not be empty."));
    }

    let op = parse_cleaning_operation(&payload.transform, payload.fill_value, payload.cast_target)
        .map_err(ApiError::unprocessable)?;

    let (dataset, base_bytes, sidecars) =
        load_owned_dataset_and_sidecars(&state, auth.id, payload.dataset_id).await?;

    let outcome = state
        .data_ops
        .clean_column(&base_bytes, &sidecars, &column_name, &op)
        .await
        .map_err(map_data_ops_error)?;

    let sidecar_id = Uuid::new_v4();
    let storage_key = sidecar_parquet_key(auth.id, dataset.id, sidecar_id);
    state
        .storage
        .put_bytes(&storage_key, outcome.sidecar_parquet_bytes)
        .await
        .map_err(|err| {
            tracing::error!(
                error = %err,
                dataset_id = %dataset.id,
                sidecar_id = %sidecar_id,
                "failed to persist cleaning sidecar parquet"
            );
            ApiError::internal()
        })?;

    let existing_active = state
        .db
        .list_active_sidecars(auth.id, dataset.id)
        .await
        .map_err(|err| match err {
            DbError::NotFound => ApiError::not_found("Requested dataset was not found."),
            other => {
                tracing::error!(error = %other, dataset_id = %dataset.id, "failed to list active sidecars");
                ApiError::internal()
            }
        })?;

    for prior in existing_active
        .into_iter()
        .filter(|s| s.column_name == column_name)
    {
        state
            .db
            .set_sidecar_active(auth.id, prior.id, false)
            .await
            .map_err(|err| {
                tracing::error!(error = %err, sidecar_id = %prior.id, "failed to deactivate prior sidecar");
                ApiError::internal()
            })?;
    }

    let saved = state
        .db
        .create_sidecar(NewCleaningSidecar {
            id: sidecar_id,
            dataset_id: dataset.id,
            user_id: auth.id,
            column_name: column_name.clone(),
            transform: op.transform_name().to_owned(),
            storage_key,
        })
        .await
        .map_err(|err| match err {
            DbError::NotFound => ApiError::not_found("Requested dataset was not found."),
            other => {
                tracing::error!(error = %other, dataset_id = %dataset.id, "failed to persist cleaning sidecar row");
                ApiError::internal()
            }
        })?;

    let audit_meta = serde_json::json!({
        "sidecarId": saved.id,
        "columnName": saved.column_name,
        "transform": saved.transform,
        "changedRowCount": outcome.changed_row_count,
        "source": "rest",
    })
    .to_string();

    if let Err(err) = state
        .db
        .append_audit_log(
            Some(auth.id),
            AuditAction::CleanApply,
            Some(&dataset.id.to_string()),
            &audit_meta,
        )
        .await
    {
        tracing::error!(error = %err, dataset_id = %dataset.id, "failed to append CLEAN_APPLY audit log");
        return Err(ApiError::internal());
    }

    let preview = CleaningPreview {
        dataset_id: dataset.id,
        column_name: saved.column_name.clone(),
        sidecar_id: saved.id,
        transform: saved.transform.clone(),
        changed_row_count: outcome.changed_row_count,
        total_rows_sampled: outcome.total_rows_sampled,
        rows: outcome.preview_rows,
    };

    Ok(ApiResponse::created(ApplyCleaningResponse {
        sidecar: CleaningSidecarSummaryDto::from(saved),
        preview,
    }))
}

async fn list_sidecars(
    auth: AuthUser,
    path: web::Path<String>,
    state: web::Data<AppState>,
) -> Result<ApiResponse<ListSidecarsResponse>, ApiError> {
    let dataset_id = parse_dataset_uuid(&path)?;
    let records = state
        .db
        .list_sidecars(auth.id, dataset_id)
        .await
        .map_err(|err| match err {
            DbError::NotFound => ApiError::not_found("Requested dataset was not found."),
            other => {
                tracing::error!(error = %other, dataset_id = %dataset_id, "failed to list cleaning sidecars");
                ApiError::internal()
            }
        })?;

    let sidecars = records
        .into_iter()
        .map(CleaningSidecarSummaryDto::from)
        .collect();
    Ok(ApiResponse::ok(ListSidecarsResponse { sidecars }))
}

async fn preview_cleaning(
    auth: AuthUser,
    path: web::Path<(String, String)>,
    query: web::Query<PreviewQuery>,
    state: web::Data<AppState>,
) -> Result<ApiResponse<CleaningPreview>, ApiError> {
    let (raw_dataset_id, column_name) = path.into_inner();
    let dataset_id = parse_dataset_uuid(&raw_dataset_id)?;

    let limit = query.limit.unwrap_or(DEFAULT_PREVIEW_LIMIT);
    if limit == 0 || limit > MAX_PREVIEW_LIMIT {
        return Err(ApiError::bad_request(format!(
            "Query parameter `limit` must be between 1 and {MAX_PREVIEW_LIMIT}."
        )));
    }

    let dataset = state
        .db
        .get_dataset(auth.id, dataset_id)
        .await
        .map_err(|err| match err {
            DbError::NotFound => ApiError::not_found("Requested dataset was not found."),
            other => {
                tracing::error!(error = %other, dataset_id = %dataset_id, "failed to load dataset for preview");
                ApiError::internal()
            }
        })?;

    let active_sidecars = state
        .db
        .list_active_sidecars(auth.id, dataset_id)
        .await
        .map_err(|err| match err {
            DbError::NotFound => ApiError::not_found("Requested dataset was not found."),
            other => {
                tracing::error!(error = %other, dataset_id = %dataset_id, "failed to list active sidecars for preview");
                ApiError::internal()
            }
        })?;

    let Some(active) = active_sidecars
        .into_iter()
        .rev()
        .find(|s| s.column_name == column_name)
    else {
        return Err(ApiError::not_found(
            "No active cleaning sidecar found for the requested column.",
        ));
    };

    let base_bytes = load_dataset_base_parquet(&state, auth.id, &dataset).await?;
    let sidecar_bytes = state
        .storage
        .get_bytes(&active.storage_key)
        .await
        .map_err(|err| match err {
            StorageError::NotFound(_) => {
                ApiError::not_found("Cleaning sidecar object was not found.")
            }
            other => {
                tracing::error!(error = %other, sidecar_id = %active.id, "failed to load sidecar parquet for preview");
                ApiError::internal()
            }
        })?;

    let preview = state
        .data_ops
        .preview_sidecar_diff(
            dataset.id,
            &base_bytes,
            &column_name,
            active.id,
            &active.transform,
            &sidecar_bytes,
            limit,
        )
        .await
        .map_err(map_data_ops_error)?;

    Ok(ApiResponse::ok(preview))
}

async fn revert_cleaning(
    req: HttpRequest,
    auth: AuthUser,
    body: web::Json<RevertCleaningRequest>,
    state: web::Data<AppState>,
) -> Result<ApiResponse<RevertCleaningResponse>, ApiError> {
    validate_mutating_origin(&req, &state.config)?;

    let payload = body.into_inner();
    let column_name = payload.column_name.trim().to_owned();
    if column_name.is_empty() {
        return Err(ApiError::bad_request("Column name must not be empty."));
    }

    let active_sidecars = state
        .db
        .list_active_sidecars(auth.id, payload.dataset_id)
        .await
        .map_err(|err| match err {
            DbError::NotFound => ApiError::not_found("Requested dataset was not found."),
            other => {
                tracing::error!(error = %other, dataset_id = %payload.dataset_id, "failed to list active sidecars for revert");
                ApiError::internal()
            }
        })?;

    for sidecar in active_sidecars
        .into_iter()
        .filter(|s| s.column_name == column_name)
    {
        state
            .db
            .set_sidecar_active(auth.id, sidecar.id, false)
            .await
            .map_err(|err| {
                tracing::error!(error = %err, sidecar_id = %sidecar.id, "failed to deactivate sidecar during revert");
                ApiError::internal()
            })?;
    }

    Ok(ApiResponse::ok(RevertCleaningResponse {
        reverted: true,
        dataset_id: payload.dataset_id,
        column_name,
    }))
}

/// Maps `db_data_ops::DataOpsError` to the frozen Databuddy HTTP error taxonomy.
fn map_data_ops_error(err: DataOpsError) -> ApiError {
    match err {
        DataOpsError::UnknownColumn(col) => {
            ApiError::bad_request(format!("Column `{col}` does not exist in dataset schema."))
        }
        DataOpsError::InvalidOperation(msg) => ApiError::unprocessable(msg),
        DataOpsError::Timeout => ApiError::unprocessable("Data cleaning operation timed out."),
        DataOpsError::Engine(msg) => {
            tracing::error!(error = %msg, "data ops engine failure");
            ApiError::internal()
        }
    }
}
