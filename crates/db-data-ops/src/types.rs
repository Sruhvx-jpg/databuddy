use db_dataset::DatasetError;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

/// Allowed non-destructive cleaning transform identifiers aligned 1:1 with `@databuddy/contracts`.
pub const ALLOWED_CLEANING_TRANSFORMS: [&str; 10] = [
    "trim_whitespace",
    "to_lowercase",
    "to_uppercase",
    "fill_null_constant",
    "fill_null_mean",
    "fill_null_median",
    "drop_null_rows",
    "cast_type",
    "flag_duplicates",
    "remove_duplicates",
];

/// Allowed cast target types for `cast_type` aligned 1:1 with `@databuddy/contracts`.
pub const ALLOWED_CAST_TARGETS: [&str; 4] = ["int64", "float64", "utf8", "boolean"];

/// Non-destructive data operations error boundary.
#[derive(Debug, Error)]
pub enum DataOpsError {
    #[error("column `{0}` does not exist in dataset schema")]
    UnknownColumn(String),
    #[error("invalid cleaning operation: {0}")]
    InvalidOperation(String),
    #[error("query execution timed out")]
    Timeout,
    #[error("data operations engine error: {0}")]
    Engine(String),
}

impl From<DatasetError> for DataOpsError {
    fn from(err: DatasetError) -> Self {
        match err {
            DatasetError::UnknownColumn(col) => Self::UnknownColumn(col),
            DatasetError::InvalidOperation(msg) => Self::InvalidOperation(msg),
            DatasetError::Timeout => Self::Timeout,
            DatasetError::Engine(msg) => Self::Engine(msg),
        }
    }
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

/// Parses and validates a non-destructive cleaning transform specification shared by REST & MCP.
pub fn parse_cleaning_operation(
    transform: &str,
    fill_value: Option<String>,
    cast_target: Option<String>,
) -> Result<CleaningOperation, String> {
    match transform.trim() {
        "trim_whitespace" => Ok(CleaningOperation::TrimWhitespace),
        "to_lowercase" => Ok(CleaningOperation::ToLowercase),
        "to_uppercase" => Ok(CleaningOperation::ToUppercase),
        "fill_null_constant" => {
            let value = fill_value.ok_or_else(|| {
                "fill_value is required when transform is `fill_null_constant`".to_owned()
            })?;
            Ok(CleaningOperation::FillNullConstant { fill_value: value })
        }
        "fill_null_mean" => Ok(CleaningOperation::FillNullMean),
        "fill_null_median" => Ok(CleaningOperation::FillNullMedian),
        "drop_null_rows" => Ok(CleaningOperation::DropNullRows),
        "cast_type" => {
            let target = cast_target.ok_or_else(|| {
                "cast_target is required when transform is `cast_type`".to_owned()
            })?;
            let normalized = target.trim().to_ascii_lowercase();
            if !ALLOWED_CAST_TARGETS.contains(&normalized.as_str()) {
                return Err(format!(
                    "unsupported cast_target `{target}`; expected one of: {}",
                    ALLOWED_CAST_TARGETS.join(", ")
                ));
            }
            Ok(CleaningOperation::CastType {
                cast_target: normalized,
            })
        }
        "flag_duplicates" => Ok(CleaningOperation::FlagDuplicates),
        "remove_duplicates" => Ok(CleaningOperation::RemoveDuplicates),
        other => Err(format!(
            "unsupported cleaning transform `{other}`; expected one of: {}",
            ALLOWED_CLEANING_TRANSFORMS.join(", ")
        )),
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
