use arrow::datatypes::DataType;
use serde::{Deserialize, Serialize};

/// Active 1-column sidecar descriptor overlaid onto a base Parquet dataset at query time.
pub type ActiveSidecar = db_storage::SidecarInput;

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
