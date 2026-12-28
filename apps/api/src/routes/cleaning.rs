use actix_web::{HttpRequest, web};
use db_data_ops::{CleaningOperation, CleaningPreview, DataOpsError, parse_cleaning_operation};
use db_dataset::{DatasetError, load_base_dataset};
use db_db::{
    AuditAction, CleaningSidecarRecord, CommitCleanColumnInput, DatasetCommitAction,
    DatasetCommitColumnEntry, DatasetCommitRecord, DatasetHistoryRecord, DbError,
};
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
    pub column_version: i64,
    pub parent_column_version: i64,
    pub params_json: String,
    pub is_row_filter: bool,
    pub created_commit_version: i64,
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
            column_version: record.column_version,
            parent_column_version: record.parent_column_version,
            params_json: record.params_json,
            is_row_filter: record.is_row_filter,
            created_commit_version: record.created_commit_version,
            created_at: record.created_at,
        }
    }
}

/// Active column entry inside a dataset commit snapshot manifest.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DatasetCommitColumnDto {
    pub column_name: String,
    pub sidecar_id: Uuid,
    pub column_version: i64,
    pub is_row_filter: bool,
    pub applied_at_commit: i64,
}

impl From<DatasetCommitColumnEntry> for DatasetCommitColumnDto {
    fn from(entry: DatasetCommitColumnEntry) -> Self {
        Self {
            column_name: entry.column_name,
            sidecar_id: entry.sidecar_id,
            column_version: entry.column_version,
            is_row_filter: entry.is_row_filter,
            applied_at_commit: entry.applied_at_commit,
        }
    }
}

/// Append-only dataset commit log DTO with its active column manifest snapshot.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DatasetCommitDto {
    pub id: Uuid,
    pub dataset_id: Uuid,
    pub commit_version: i64,
    pub parent_commit_version: i64,
    pub action: DatasetCommitAction,
    pub target_column: Option<String>,
    pub sidecar_id: Option<Uuid>,
    pub restored_from_commit: Option<i64>,
    pub restored_from_column_version: Option<i64>,
    pub summary_json: String,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    pub columns: Vec<DatasetCommitColumnDto>,
}

impl From<DatasetCommitRecord> for DatasetCommitDto {
    fn from(record: DatasetCommitRecord) -> Self {
        Self {
            id: record.id,
            dataset_id: record.dataset_id,
            commit_version: record.commit_version,
            parent_commit_version: record.parent_commit_version,
            action: record.action,
            target_column: record.target_column,
            sidecar_id: record.sidecar_id,
            restored_from_commit: record.restored_from_commit,
            restored_from_column_version: record.restored_from_column_version,
            summary_json: record.summary_json,
            created_at: record.created_at,
            columns: record
                .columns
                .into_iter()
                .map(DatasetCommitColumnDto::from)
                .collect(),
        }
    }
}

/// Response payload for `GET /api/v1/cleaning/{dataset_id}/history` (`200 OK`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DatasetHistoryResponse {
    pub dataset_id: Uuid,
    pub head_commit_version: i64,
    pub commits: Vec<DatasetCommitDto>,
    pub sidecars: Vec<CleaningSidecarSummaryDto>,
}

impl From<DatasetHistoryRecord> for DatasetHistoryResponse {
    fn from(record: DatasetHistoryRecord) -> Self {
        Self {
            dataset_id: record.dataset_id,
            head_commit_version: record.head_commit_version,
            commits: record
                .commits
                .into_iter()
                .map(DatasetCommitDto::from)
                .collect(),
            sidecars: record
                .sidecars
                .into_iter()
                .map(CleaningSidecarSummaryDto::from)
                .collect(),
        }
    }
}

/// Response payload for `POST /api/v1/cleaning/apply` (`201 Created`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplyCleaningResponse {
    pub sidecar: CleaningSidecarSummaryDto,
    pub preview: CleaningPreview,
    pub commit: DatasetCommitDto,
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
    pub version: Option<i64>,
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
    pub commit: DatasetCommitDto,
}

/// Request payload for `POST /api/v1/cleaning/restore-column`.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoreColumnRequest {
    pub dataset_id: Uuid,
    pub column_name: String,
    pub target_column_version: i64,
}

/// Response payload for `POST /api/v1/cleaning/restore-column` (`200 OK`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoreColumnResponse {
    pub restored: bool,
    pub dataset_id: Uuid,
    pub column_name: String,
    pub target_column_version: i64,
    pub commit: DatasetCommitDto,
}

/// Request payload for `POST /api/v1/cleaning/restore-commit`.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoreCommitRequest {
    pub dataset_id: Uuid,
    pub target_commit_version: i64,
}

/// Response payload for `POST /api/v1/cleaning/restore-commit` (`200 OK`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoreCommitResponse {
    pub restored: bool,
    pub dataset_id: Uuid,
    pub target_commit_version: i64,
    pub commit: DatasetCommitDto,
}

/// Mounts all `/api/v1/cleaning` routes (authenticated, zero AI credits).
pub fn configure(cfg: &mut web::ServiceConfig) {
    cfg.service(
        web::scope("/cleaning")
            .route("/apply", web::post().to(apply_cleaning))
            .route("/revert", web::post().to(revert_cleaning))
            .route("/restore-column", web::post().to(restore_column))
            .route("/restore-commit", web::post().to(restore_commit))
            .route("/{dataset_id}/sidecars", web::get().to(list_sidecars))
            .route("/{dataset_id}/history", web::get().to(get_history))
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

    let params_json = cleaning_operation_params_json(&op);
    let is_row_filter = matches!(
        op,
        CleaningOperation::DropNullRows | CleaningOperation::RemoveDuplicates
    );
    let summary_json = serde_json::json!({
        "changedRowCount": outcome.changed_row_count,
        "totalRowsSampled": outcome.total_rows_sampled,
        "source": "rest",
    })
    .to_string();

    let (saved, commit) = match state
        .db
        .commit_clean_column(CommitCleanColumnInput {
            sidecar_id,
            dataset_id: dataset.id,
            user_id: auth.id,
            column_name: column_name.clone(),
            transform: op.transform_name().to_owned(),
            params_json,
            storage_key: storage_key.clone(),
            is_row_filter,
            summary_json,
        })
        .await
    {
        Ok(pair) => pair,
        Err(err) => {
            let _ = state.storage.delete_key(&storage_key).await;
            return Err(match err {
                DbError::NotFound => ApiError::not_found("Requested dataset was not found."),
                DbError::InvalidState(msg) => ApiError::unprocessable(msg),
                other => {
                    tracing::error!(error = %other, dataset_id = %dataset.id, "failed to commit cleaning sidecar");
                    ApiError::internal()
                }
            });
        }
    };

    let audit_meta = serde_json::json!({
        "sidecarId": saved.id,
        "columnName": saved.column_name,
        "transform": saved.transform,
        "changedRowCount": outcome.changed_row_count,
        "commitVersion": commit.commit_version,
        "columnVersion": saved.column_version,
        "isRowFilter": saved.is_row_filter,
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
        commit: DatasetCommitDto::from(commit),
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

async fn get_history(
    auth: AuthUser,
    path: web::Path<String>,
    state: web::Data<AppState>,
) -> Result<ApiResponse<DatasetHistoryResponse>, ApiError> {
    let dataset_id = parse_dataset_uuid(&path)?;
    let history = state
        .db
        .get_dataset_history(auth.id, dataset_id)
        .await
        .map_err(|err| match err {
            DbError::NotFound => ApiError::not_found("Requested dataset was not found."),
            other => {
                tracing::error!(error = %other, dataset_id = %dataset_id, "failed to load dataset history");
                ApiError::internal()
            }
        })?;

    Ok(ApiResponse::ok(DatasetHistoryResponse::from(history)))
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

    let target_sidecar = if let Some(version) = query.version {
        if version <= 0 {
            return Err(ApiError::bad_request(
                "Query parameter `version` must be >= 1.",
            ));
        }
        state
            .db
            .get_sidecar_by_column_version(auth.id, dataset_id, &column_name, version)
            .await
            .map_err(|err| match err {
                DbError::NotFound => ApiError::not_found(
                    "Requested historical cleaning sidecar version was not found.",
                ),
                DbError::InvalidState(msg) => ApiError::bad_request(msg),
                other => {
                    tracing::error!(error = %other, dataset_id = %dataset_id, "failed to load historical sidecar for preview");
                    ApiError::internal()
                }
            })?
    } else {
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
        active
    };

    let base_bytes = load_dataset_base_parquet(&state, auth.id, &dataset).await?;
    let sidecar_bytes = state
        .storage
        .get_bytes(&target_sidecar.storage_key)
        .await
        .map_err(|err| match err {
            StorageError::NotFound(_) => {
                ApiError::not_found("Cleaning sidecar object was not found.")
            }
            other => {
                tracing::error!(error = %other, sidecar_id = %target_sidecar.id, "failed to load sidecar parquet for preview");
                ApiError::internal()
            }
        })?;

    let preview = state
        .data_ops
        .preview_sidecar_diff(
            dataset.id,
            &base_bytes,
            &column_name,
            target_sidecar.id,
            &target_sidecar.transform,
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

    let dataset = state
        .db
        .get_dataset(auth.id, payload.dataset_id)
        .await
        .map_err(|err| match err {
            DbError::NotFound => ApiError::not_found("Requested dataset was not found."),
            other => {
                tracing::error!(error = %other, dataset_id = %payload.dataset_id, "failed to load dataset for revert");
                ApiError::internal()
            }
        })?;

    let column_name = payload.column_name.trim().to_owned();
    if column_name.is_empty() {
        return Err(ApiError::bad_request("Column name must not be empty."));
    }

    let base_bytes = load_dataset_base_parquet(&state, auth.id, &dataset).await?;
    let base_dataset = load_base_dataset(&base_bytes).map_err(map_dataset_error)?;
    let _ = base_dataset
        .resolve_visible_column(&column_name)
        .map_err(map_dataset_error)?;

    let active_sidecars = state
        .db
        .list_active_sidecars(auth.id, dataset.id)
        .await
        .map_err(|err| match err {
            DbError::NotFound => ApiError::not_found("Requested dataset was not found."),
            other => {
                tracing::error!(error = %other, dataset_id = %dataset.id, "failed to list active sidecars for revert");
                ApiError::internal()
            }
        })?;

    if !active_sidecars
        .iter()
        .any(|sidecar| sidecar.column_name == column_name)
    {
        return Err(ApiError::unprocessable(format!(
            "Column `{column_name}` has no active cleaning overlay to revert."
        )));
    }

    let commit = state
        .db
        .restore_column_version(auth.id, dataset.id, &column_name, 0)
        .await
        .map_err(|err| match err {
            DbError::NotFound => ApiError::not_found("Requested dataset was not found."),
            DbError::InvalidState(msg) => ApiError::unprocessable(msg),
            other => {
                tracing::error!(error = %other, dataset_id = %dataset.id, "failed to revert column cleaning");
                ApiError::internal()
            }
        })?;

    let audit_meta = serde_json::json!({
        "columnName": column_name,
        "commitVersion": commit.commit_version,
        "restoredFromColumnVersion": 0,
        "source": "rest",
    })
    .to_string();

    if let Err(err) = state
        .db
        .append_audit_log(
            Some(auth.id),
            AuditAction::CleanRevert,
            Some(&dataset.id.to_string()),
            &audit_meta,
        )
        .await
    {
        tracing::error!(error = %err, dataset_id = %dataset.id, "failed to append CLEAN_REVERT audit log");
        return Err(ApiError::internal());
    }

    Ok(ApiResponse::ok(RevertCleaningResponse {
        reverted: true,
        dataset_id: dataset.id,
        column_name,
        commit: DatasetCommitDto::from(commit),
    }))
}

async fn restore_column(
    req: HttpRequest,
    auth: AuthUser,
    body: web::Json<RestoreColumnRequest>,
    state: web::Data<AppState>,
) -> Result<ApiResponse<RestoreColumnResponse>, ApiError> {
    validate_mutating_origin(&req, &state.config)?;

    let payload = body.into_inner();

    // Verify tenant ownership FIRST so cross-tenant probes always return 404.
    let dataset = state
        .db
        .get_dataset(auth.id, payload.dataset_id)
        .await
        .map_err(|err| match err {
            DbError::NotFound => ApiError::not_found("Requested dataset was not found."),
            other => {
                tracing::error!(error = %other, dataset_id = %payload.dataset_id, "failed to load dataset for column restore");
                ApiError::internal()
            }
        })?;

    let column_name = payload.column_name.trim().to_owned();
    if column_name.is_empty() {
        return Err(ApiError::bad_request("Column name must not be empty."));
    }

    if payload.target_column_version < 0 {
        return Err(ApiError::unprocessable(
            "Target column version must be >= 0.",
        ));
    }

    let base_bytes = load_dataset_base_parquet(&state, auth.id, &dataset).await?;
    let base_dataset = load_base_dataset(&base_bytes).map_err(map_dataset_error)?;
    let _ = base_dataset
        .resolve_visible_column(&column_name)
        .map_err(map_dataset_error)?;

    if payload.target_column_version == 0 {
        let active_sidecars = state
            .db
            .list_active_sidecars(auth.id, dataset.id)
            .await
            .map_err(|err| match err {
                DbError::NotFound => ApiError::not_found("Requested dataset was not found."),
                other => {
                    tracing::error!(error = %other, dataset_id = %dataset.id, "failed to list active sidecars for column restore");
                    ApiError::internal()
                }
            })?;

        if !active_sidecars
            .iter()
            .any(|sidecar| sidecar.column_name == column_name)
        {
            return Err(ApiError::unprocessable(format!(
                "Column `{column_name}` has no active cleaning overlay to revert."
            )));
        }
    }

    let commit = state
        .db
        .restore_column_version(
            auth.id,
            dataset.id,
            &column_name,
            payload.target_column_version,
        )
        .await
        .map_err(|err| match err {
            DbError::NotFound => {
                ApiError::not_found("Requested dataset or column version was not found.")
            }
            DbError::InvalidState(msg) => ApiError::unprocessable(msg),
            other => {
                tracing::error!(error = %other, dataset_id = %dataset.id, "failed to restore column version");
                ApiError::internal()
            }
        })?;

    let audit_meta = serde_json::json!({
        "columnName": column_name,
        "targetColumnVersion": payload.target_column_version,
        "commitVersion": commit.commit_version,
        "sidecarId": commit.sidecar_id,
        "source": "rest",
    })
    .to_string();

    if let Err(err) = state
        .db
        .append_audit_log(
            Some(auth.id),
            AuditAction::CleanRestoreColumn,
            Some(&dataset.id.to_string()),
            &audit_meta,
        )
        .await
    {
        tracing::error!(error = %err, dataset_id = %dataset.id, "failed to append CLEAN_RESTORE_COLUMN audit log");
        return Err(ApiError::internal());
    }

    Ok(ApiResponse::ok(RestoreColumnResponse {
        restored: true,
        dataset_id: dataset.id,
        column_name,
        target_column_version: payload.target_column_version,
        commit: DatasetCommitDto::from(commit),
    }))
}

async fn restore_commit(
    req: HttpRequest,
    auth: AuthUser,
    body: web::Json<RestoreCommitRequest>,
    state: web::Data<AppState>,
) -> Result<ApiResponse<RestoreCommitResponse>, ApiError> {
    validate_mutating_origin(&req, &state.config)?;

    let payload = body.into_inner();

    let commit = state
        .db
        .restore_dataset_commit(auth.id, payload.dataset_id, payload.target_commit_version)
        .await
        .map_err(|err| match err {
            DbError::NotFound => {
                ApiError::not_found("Requested dataset or commit version was not found.")
            }
            DbError::InvalidState(msg) => ApiError::unprocessable(msg),
            other => {
                tracing::error!(error = %other, dataset_id = %payload.dataset_id, "failed to restore dataset commit");
                ApiError::internal()
            }
        })?;

    let audit_meta = serde_json::json!({
        "targetCommitVersion": payload.target_commit_version,
        "commitVersion": commit.commit_version,
        "activeColumnCount": commit.columns.len(),
        "source": "rest",
    })
    .to_string();

    if let Err(err) = state
        .db
        .append_audit_log(
            Some(auth.id),
            AuditAction::CleanRestoreCommit,
            Some(&payload.dataset_id.to_string()),
            &audit_meta,
        )
        .await
    {
        tracing::error!(error = %err, dataset_id = %payload.dataset_id, "failed to append CLEAN_RESTORE_COMMIT audit log");
        return Err(ApiError::internal());
    }

    Ok(ApiResponse::ok(RestoreCommitResponse {
        restored: true,
        dataset_id: payload.dataset_id,
        target_commit_version: payload.target_commit_version,
        commit: DatasetCommitDto::from(commit),
    }))
}

fn cleaning_operation_params_json(op: &CleaningOperation) -> String {
    match op {
        CleaningOperation::FillNullConstant { fill_value } => {
            serde_json::json!({ "fillValue": fill_value }).to_string()
        }
        CleaningOperation::CastType { cast_target } => {
            serde_json::json!({ "castTarget": cast_target }).to_string()
        }
        _ => "{}".to_owned(),
    }
}

/// Maps `db_dataset::DatasetError` to the frozen Databuddy HTTP error taxonomy.
fn map_dataset_error(err: DatasetError) -> ApiError {
    match err {
        DatasetError::UnknownColumn(col) => {
            ApiError::bad_request(format!("Column `{col}` does not exist in dataset schema."))
        }
        DatasetError::InvalidOperation(msg) => ApiError::unprocessable(msg),
        DatasetError::Timeout => ApiError::unprocessable("Dataset validation timed out."),
        DatasetError::Engine(msg) => {
            tracing::error!(error = %msg, "dataset loader failure");
            ApiError::internal()
        }
    }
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
