use actix_web::web;
use db_res_err_msg::{ApiError, ApiResponse};
use db_stats::{
    ColumnStatistics, CorrelationMatrix, DatasetProfile, DuplicateSummary, OutlierSummary,
    StatsError,
};
use serde::Deserialize;

use crate::middleware::AuthUser;
use crate::routes::data::{load_owned_dataset_and_sidecars, parse_dataset_uuid};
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

/// Maps `db_stats::StatsError` to the frozen Databuddy HTTP error taxonomy.
fn map_stats_error(err: StatsError) -> ApiError {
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
