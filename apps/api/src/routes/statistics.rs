use actix_web::web;
use db_db::{DatasetRecord, DbError};
use db_res_err_msg::{ApiError, ApiResponse};
use db_stats::{
    ActiveSidecar, ColumnStatistics, CorrelationMatrix, DatasetProfile, DuplicateSummary,
    OutlierSummary, StatsError,
};
use serde::Deserialize;
use uuid::Uuid;

use crate::middleware::AuthUser;
use crate::routes::data::{load_active_sidecar_inputs, load_dataset_base_parquet};
use crate::state::AppState;

const DEFAULT_TOP_N: usize = 10;
const MAX_TOP_N: usize = 100;
const DEFAULT_Z_THRESHOLD: f64 = 3.0;

/// Query parameters for `GET /api/v1/statistics/{dataset_id}/columns/{column_name}`.
#[derive(Debug, Clone, Deserialize)]
pub struct ColumnStatsQuery {
    #[serde(rename = "topN", alias = "top_n")]
    pub top_n: Option<usize>,
}

/// Query parameters for `GET /api/v1/statistics/{dataset_id}/outliers/{column_name}`.
#[derive(Debug, Clone, Deserialize)]
pub struct OutliersQuery {
    #[serde(rename = "zThreshold", alias = "z_threshold")]
    pub z_threshold: Option<f64>,
}

/// Query parameters for `GET /api/v1/statistics/{dataset_id}/duplicates`.
#[derive(Debug, Clone, Deserialize)]
pub struct DuplicatesQuery {
    pub column: Option<String>,
}

/// Mounts all `/api/v1/statistics` routes (authenticated, zero AI credits).
pub fn configure(cfg: &mut web::ServiceConfig) {
    cfg.service(
        web::scope("/statistics")
            .route("/{dataset_id}/profile", web::get().to(dataset_profile))
            .route(
                "/{dataset_id}/columns/{column_name}",
                web::get().to(column_statistics),
            )
            .route(
                "/{dataset_id}/correlations",
                web::get().to(correlation_matrix),
            )
            .route(
                "/{dataset_id}/outliers/{column_name}",
                web::get().to(detect_outliers),
            )
            .route("/{dataset_id}/duplicates", web::get().to(find_duplicates)),
    );
}

async fn dataset_profile(
    auth: AuthUser,
    path: web::Path<String>,
    state: web::Data<AppState>,
) -> Result<ApiResponse<DatasetProfile>, ApiError> {
    let dataset_id = parse_dataset_uuid(&path)?;
    let (dataset, base_bytes, sidecars) =
        load_owned_dataset_and_sidecars(&state, auth.id, dataset_id).await?;

    let profile = state
        .stats
        .profile_dataset_bytes(dataset.id, &base_bytes, &sidecars)
        .await
        .map_err(map_stats_error)?;

    Ok(ApiResponse::ok(profile))
}

async fn column_statistics(
    auth: AuthUser,
    path: web::Path<(String, String)>,
    query: web::Query<ColumnStatsQuery>,
    state: web::Data<AppState>,
) -> Result<ApiResponse<ColumnStatistics>, ApiError> {
    let (raw_dataset_id, column_name) = path.into_inner();
    let dataset_id = parse_dataset_uuid(&raw_dataset_id)?;

    let top_n = query.top_n.unwrap_or(DEFAULT_TOP_N);
    if top_n == 0 || top_n > MAX_TOP_N {
        return Err(ApiError::bad_request(format!(
            "Query parameter `topN` must be between 1 and {MAX_TOP_N}."
        )));
    }

    let (dataset, base_bytes, sidecars) =
        load_owned_dataset_and_sidecars(&state, auth.id, dataset_id).await?;

    let stats = state
        .stats
        .column_statistics(dataset.id, &base_bytes, &sidecars, &column_name, top_n)
        .await
        .map_err(map_stats_error)?;

    Ok(ApiResponse::ok(stats))
}

async fn correlation_matrix(
    auth: AuthUser,
    path: web::Path<String>,
    state: web::Data<AppState>,
) -> Result<ApiResponse<CorrelationMatrix>, ApiError> {
    let dataset_id = parse_dataset_uuid(&path)?;
    let (dataset, base_bytes, sidecars) =
        load_owned_dataset_and_sidecars(&state, auth.id, dataset_id).await?;

    let matrix = state
        .stats
        .correlation_matrix(dataset.id, &base_bytes, &sidecars)
        .await
        .map_err(map_stats_error)?;

    Ok(ApiResponse::ok(matrix))
}

async fn detect_outliers(
    auth: AuthUser,
    path: web::Path<(String, String)>,
    query: web::Query<OutliersQuery>,
    state: web::Data<AppState>,
) -> Result<ApiResponse<OutlierSummary>, ApiError> {
    let (raw_dataset_id, column_name) = path.into_inner();
    let dataset_id = parse_dataset_uuid(&raw_dataset_id)?;
    let z_threshold = query.z_threshold.unwrap_or(DEFAULT_Z_THRESHOLD);

    let (dataset, base_bytes, sidecars) =
        load_owned_dataset_and_sidecars(&state, auth.id, dataset_id).await?;

    let summary = state
        .stats
        .detect_outliers(
            dataset.id,
            &base_bytes,
            &sidecars,
            &column_name,
            z_threshold,
        )
        .await
        .map_err(map_stats_error)?;

    Ok(ApiResponse::ok(summary))
}

async fn find_duplicates(
    auth: AuthUser,
    path: web::Path<String>,
    query: web::Query<DuplicatesQuery>,
    state: web::Data<AppState>,
) -> Result<ApiResponse<DuplicateSummary>, ApiError> {
    let dataset_id = parse_dataset_uuid(&path)?;
    let column = query
        .column
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let (dataset, base_bytes, sidecars) =
        load_owned_dataset_and_sidecars(&state, auth.id, dataset_id).await?;

    let summary = state
        .stats
        .find_duplicates(dataset.id, &base_bytes, &sidecars, column)
        .await
        .map_err(map_stats_error)?;

    Ok(ApiResponse::ok(summary))
}

/// Parses a dataset UUID path parameter or returns `400 BAD_REQUEST`.
pub(crate) fn parse_dataset_uuid(raw: &str) -> Result<Uuid, ApiError> {
    Uuid::parse_str(raw.trim()).map_err(|_| ApiError::bad_request("Invalid dataset ID."))
}

/// Loads a dataset record strictly owned by `user_id`, its base Parquet bytes (including
/// AAD-decrypted `external_s3`), and all active cleaning sidecars converted to `ActiveSidecar`.
pub(crate) async fn load_owned_dataset_and_sidecars(
    state: &AppState,
    user_id: Uuid,
    dataset_id: Uuid,
) -> Result<(DatasetRecord, Vec<u8>, Vec<ActiveSidecar>), ApiError> {
    let dataset = state
        .db
        .get_dataset(user_id, dataset_id)
        .await
        .map_err(|err| match err {
            DbError::NotFound => ApiError::not_found("Requested dataset was not found."),
            other => {
                tracing::error!(error = %other, dataset_id = %dataset_id, "failed to load dataset");
                ApiError::internal()
            }
        })?;

    if dataset.user_id != user_id {
        return Err(ApiError::not_found("Requested dataset was not found."));
    }

    let base_bytes = load_dataset_base_parquet(state, user_id, &dataset).await?;
    let sidecars = load_active_sidecars(state, user_id, dataset_id).await?;

    Ok((dataset, base_bytes, sidecars))
}

/// Converts `db_storage::SidecarInput` overlays into `db_stats::ActiveSidecar` descriptors.
pub(crate) async fn load_active_sidecars(
    state: &AppState,
    user_id: Uuid,
    dataset_id: Uuid,
) -> Result<Vec<ActiveSidecar>, ApiError> {
    let inputs = load_active_sidecar_inputs(state, user_id, dataset_id).await?;
    Ok(inputs
        .into_iter()
        .map(|input| ActiveSidecar {
            original_column: input.original_column,
            clean_column: input.clean_column,
            parquet_bytes: input.parquet_bytes,
        })
        .collect())
}

/// Maps `db_stats::StatsError` to the frozen Databuddy HTTP error taxonomy.
pub(crate) fn map_stats_error(err: StatsError) -> ApiError {
    match err {
        StatsError::UnknownColumn(col) => {
            ApiError::bad_request(format!("Column `{col}` does not exist in dataset schema."))
        }
        StatsError::InvalidOperation(msg) => ApiError::unprocessable(msg),
        StatsError::Timeout => ApiError::unprocessable("Statistics query execution timed out."),
        StatsError::Engine(msg) => {
            tracing::error!(error = %msg, "statistics engine failure");
            ApiError::internal()
        }
    }
}
