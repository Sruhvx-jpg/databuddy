#![forbid(unsafe_code)]

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

/// Frozen DataFusion statistics & sidecar cleaning error boundary (implemented in Sprint 3).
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

/// Non-destructive single-column cleaning operations (US-5.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "transform", rename_all = "snake_case")]
pub enum CleaningOperation {
    TrimWhitespace,
    ToLowercase,
    ToUppercase,
    FillNullConstant { fill_value: String },
    FillNullMean,
    FillNullMedian,
    DropNullRows,
    CastType { cast_target: String },
    FlagDuplicates,
    RemoveDuplicates,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleaning_operation_serializes_with_tagged_transform() {
        let op = CleaningOperation::TrimWhitespace;
        let json = serde_json::to_string(&op);
        assert!(json.is_ok());
        assert_eq!(
            json.unwrap_or_default(),
            r#"{"transform":"trim_whitespace"}"#
        );
    }
}
