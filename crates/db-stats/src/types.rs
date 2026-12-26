use arrow::datatypes::DataType;
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

/// Frozen DataFusion statistics & sidecar cleaning error boundary.
#[derive(Debug, Error)]
pub enum StatsError {
    #[error("column `{0}` does not exist in dataset schema")]
    UnknownColumn(String),
    #[error("invalid cleaning operation: {0}")]
    InvalidOperation(String),
    #[error("query execution timed out")]
    Timeout,
    #[error("statistics engine error: {0}")]
    Engine(String),
}

/// Column type category aligned with `@databuddy/contracts`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColumnTypeCategory {
    Numeric,
    String,
    Boolean,
    Temporal,
    Other,
}

/// Maps an Arrow runtime `DataType` into a high-level `ColumnTypeCategory`.
#[must_use]
pub fn categorize_arrow_type(data_type: &DataType) -> ColumnTypeCategory {
    match data_type {
        DataType::Int8
        | DataType::Int16
        | DataType::Int32
        | DataType::Int64
        | DataType::UInt8
        | DataType::UInt16
        | DataType::UInt32
        | DataType::UInt64
        | DataType::Float16
        | DataType::Float32
        | DataType::Float64
        | DataType::Decimal32(_, _)
        | DataType::Decimal64(_, _)
        | DataType::Decimal128(_, _)
        | DataType::Decimal256(_, _) => ColumnTypeCategory::Numeric,
        DataType::Utf8 | DataType::LargeUtf8 | DataType::Utf8View => ColumnTypeCategory::String,
        DataType::Boolean => ColumnTypeCategory::Boolean,
        DataType::Date32
        | DataType::Date64
        | DataType::Time32(_)
        | DataType::Time64(_)
        | DataType::Timestamp(_, _)
        | DataType::Duration(_)
        | DataType::Interval(_) => ColumnTypeCategory::Temporal,
        _ => ColumnTypeCategory::Other,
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

/// Non-destructive single-column cleaning operations (US-5.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "transform", rename_all = "snake_case")]
pub enum CleaningOperation {
    TrimWhitespace,
    ToLowercase,
    ToUppercase,
    FillNullConstant {
        #[serde(rename = "fillValue", alias = "fill_value")]
        fill_value: String,
    },
    FillNullMean,
    FillNullMedian,
    DropNullRows,
    CastType {
        #[serde(rename = "castTarget", alias = "cast_target")]
        cast_target: String,
    },
    FlagDuplicates,
    RemoveDuplicates,
}

impl CleaningOperation {
    /// Returns the canonical snake_case transform identifier matching `@databuddy/contracts`.
    #[must_use]
    pub fn transform_name(&self) -> &'static str {
        match self {
            Self::TrimWhitespace => "trim_whitespace",
            Self::ToLowercase => "to_lowercase",
            Self::ToUppercase => "to_uppercase",
            Self::FillNullConstant { .. } => "fill_null_constant",
            Self::FillNullMean => "fill_null_mean",
            Self::FillNullMedian => "fill_null_median",
            Self::DropNullRows => "drop_null_rows",
            Self::CastType { .. } => "cast_type",
            Self::FlagDuplicates => "flag_duplicates",
            Self::RemoveDuplicates => "remove_duplicates",
        }
    }
}

/// Row-level diff entry comparing a raw base value against a cleaned sidecar value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CleaningDiffRow {
    pub row_id: u64,
    pub raw_value: Option<String>,
    pub cleaned_value: Option<String>,
    pub changed: bool,
}

/// Preview response comparing raw base Parquet column values against an active cleaning sidecar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CleaningPreview {
    pub dataset_id: Uuid,
    pub column_name: String,
    pub sidecar_id: Uuid,
    pub transform: String,
    pub changed_row_count: u64,
    pub total_rows_sampled: usize,
    pub rows: Vec<CleaningDiffRow>,
}

/// Result of executing a non-destructive single-column cleaning operation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CleaningOutcome {
    pub sidecar_parquet_bytes: Vec<u8>,
    pub changed_row_count: u64,
    pub total_rows_sampled: usize,
    pub preview_rows: Vec<CleaningDiffRow>,
}

/// Active 1-column sidecar descriptor overlaid onto a base Parquet dataset at query time.
#[derive(Debug, Clone)]
pub struct ActiveSidecar {
    pub original_column: String,
    pub clean_column: String,
    pub parquet_bytes: Vec<u8>,
}

/// Single Source of Truth statistics & sidecar cleaning engine trait shared by REST and MCP.
#[async_trait]
pub trait StatsEngine: Send + Sync {
    async fn profile_dataset(
        &self,
        dataset_id: Uuid,
        base_storage_key: &str,
        sidecar_keys: &[String],
    ) -> Result<DatasetProfile, StatsError>;
}
