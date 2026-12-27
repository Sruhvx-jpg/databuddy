use async_trait::async_trait;
use db_dataset::DatasetError;
pub use db_dataset::{ActiveSidecar, ColumnTypeCategory, categorize_arrow_type};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

/// Frozen DataFusion statistics error boundary.
#[derive(Debug, Error)]
pub enum StatsError {
    #[error("column `{0}` does not exist in dataset schema")]
    UnknownColumn(String),
    #[error("invalid statistics operation: {0}")]
    InvalidOperation(String),
    #[error("query execution timed out")]
    Timeout,
    #[error("statistics engine error: {0}")]
    Engine(String),
}

impl From<DatasetError> for StatsError {
    fn from(err: DatasetError) -> Self {
        match err {
            DatasetError::UnknownColumn(col) => Self::UnknownColumn(col),
            DatasetError::InvalidOperation(msg) => Self::InvalidOperation(msg),
            DatasetError::Timeout => Self::Timeout,
            DatasetError::Engine(msg) => Self::Engine(msg),
        }
    }
}

/// Runtime-inferred field descriptor extracted directly from the Parquet footer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SchemaField {
    pub name: String,
    pub arrow_type: String,
    pub category: ColumnTypeCategory,
    pub nullable: bool,
    pub has_active_cleaning: bool,
}

/// High-level dataset overview (US-4.1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DatasetProfile {
    pub dataset_id: Uuid,
    pub row_count: u64,
    pub column_count: usize,
    pub duplicate_row_count: u64,
    pub overall_missing_percent: f64,
    pub schema: Vec<SchemaField>,
}

/// Frequency entry for the most common non-null values in a column.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TopValueEntry {
    pub value: String,
    pub count: u64,
    pub percent: f64,
}

/// Summary statistics for numeric columns.
///
/// `std_dev` uses population standard deviation (`sqrt(sum((x - mean)^2) / n)`),
/// yielding `Some(0.0)` for single-value distributions and `None` when no finite values exist.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NumericColumnStats {
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub mean: Option<f64>,
    pub median: Option<f64>,
    pub std_dev: Option<f64>,
    pub p25: Option<f64>,
    pub p50: Option<f64>,
    pub p75: Option<f64>,
    pub outlier_count: u64,
}

/// Per-column distribution and optional numeric statistics.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ColumnStatistics {
    pub dataset_id: Uuid,
    pub column_name: String,
    pub arrow_type: String,
    pub category: ColumnTypeCategory,
    pub total_count: u64,
    pub null_count: u64,
    pub null_percent: f64,
    pub distinct_count: u64,
    pub top_values: Vec<TopValueEntry>,
    pub numeric: Option<NumericColumnStats>,
}

/// Pairwise Pearson correlation coefficient between two numeric columns.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CorrelationPair {
    pub column_a: String,
    pub column_b: String,
    pub pearson_r: Option<f64>,
}

/// Pairwise Pearson correlation matrix across all numeric columns in a dataset.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CorrelationMatrix {
    pub dataset_id: Uuid,
    pub columns: Vec<String>,
    pub pairs: Vec<CorrelationPair>,
}

/// Z-score outlier detection summary for a single numeric column.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutlierSummary {
    pub dataset_id: Uuid,
    pub column_name: String,
    pub z_score_threshold: f64,
    pub outlier_count: u64,
    pub sample_row_ids: Vec<u64>,
}

/// Duplicate row summary across all visible columns or a single validated column.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DuplicateSummary {
    pub dataset_id: Uuid,
    pub column_name: Option<String>,
    pub total_rows: u64,
    pub duplicate_row_count: u64,
    pub sample_row_ids: Vec<u64>,
}

/// Single Source of Truth statistics engine trait shared by REST and MCP.
#[async_trait]
pub trait StatsEngine: Send + Sync {
    async fn profile_dataset(
        &self,
        dataset_id: Uuid,
        base_storage_key: &str,
        sidecar_keys: &[String],
    ) -> Result<DatasetProfile, StatsError>;
}
