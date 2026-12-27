# db-dataset

## Overview

`db-dataset` loads immutable base Parquet datasets (columnar binary table files) into memory and overlays active clean sidecars (separate two-column Parquet files with transformed column values). It sits between `db-storage` byte access and higher-level execution crates (`db-data-ops` and `db-stats`). The crate forbids `unsafe` Rust code via `#![forbid(unsafe_code)]` and never modifies the input base Parquet bytes.

## Features

### Cargo Features

- `None (all capabilities are compiled by default)`

### Functional Capabilities

- **Base Parquet normalization (`load_base_dataset`)**: Reads base Parquet bytes, builds an empty batch for zero-row schemas, and places non-null `UInt64` `__row_id` at column zero.
- **Deterministic row identity synthesis**: Generates sequential `0..N` `__row_id` values in memory when external Parquet inputs omit `__row_id`.
- **Non-destructive sidecar overlay (`load_effective_dataset`)**: Replaces target column values and Arrow types with active sidecar values aligned by `__row_id`.
- **Row filter propagation**: Filters all columns to match kept `__row_id` values when a sidecar omits dropped or deduplicated rows.
- **Sidecar inspection (`read_sidecar_columns` and `infer_sidecar_from_bytes`)**: Extracts `(__row_id, <clean_column>)` arrays and infers `original_column` from the `_clean` suffix.
- **Column type categorization (`categorize_arrow_type`)**: Maps Apache Arrow `DataType` values into `Numeric`, `String`, `Boolean`, `Temporal`, or `Other`.
- **Duplicate detection and percentiles (`detect_duplicate_mask` and `percentile_linear`)**: Computes first-occurrence duplicate masks and linear-interpolated percentiles for sorted float slices.

## Prerequisites

- **Rust toolchain**: Version `1.95` or later with Rust edition `2024`.
- **Workspace crates**: Depends on internal sibling crate `db-storage`, plus `arrow`, `serde`, `thiserror`, and `uuid`.

## Example Usage

```rust
use std::sync::Arc;

use arrow::array::{ArrayRef, StringArray};
use db_dataset::{
    ActiveSidecar, DatasetError, categorize_arrow_type, format_array_value,
    load_effective_dataset, percentile_linear,
};
use db_storage::{csv_bytes_to_parquet, write_column_sidecar};

fn inspect_dataset() -> Result<(), Box<dyn std::error::Error>> {
    // Create an immutable base Parquet payload in memory.
    let base_bytes = csv_bytes_to_parquet(b"name,score\n  Alice ,10\nBob,20\n", 1024 * 1024)?;

    // Build a two-column cleaning sidecar (`__row_id`, `name_clean`) for row 0 and row 1.
    let clean_names: ArrayRef = Arc::new(StringArray::from(vec![Some("Alice"), Some("Bob")]));
    let sidecar_bytes = write_column_sidecar(vec![0, 1], "name_clean", clean_names)?;

    let sidecar = ActiveSidecar {
        original_column: "name".to_owned(),
        clean_column: "name_clean".to_owned(),
        parquet_bytes: sidecar_bytes,
    };

    // Load the overlaid view without altering `base_bytes`.
    let effective = load_effective_dataset(&base_bytes, &[sidecar])?;
    let name_idx = effective.resolve_visible_column("name")?;
    let first_value = format_array_value(effective.batch.column(name_idx).as_ref(), 0)?;
    assert_eq!(first_value.as_deref(), Some("Alice"));

    // Categorize the Arrow type of each visible column.
    for field in effective.visible_fields() {
        let _category = categorize_arrow_type(field.data_type());
    }

    // Reject access to the internal `__row_id` column.
    assert!(matches!(
        effective.resolve_visible_column("__row_id"),
        Err(DatasetError::UnknownColumn(_))
    ));

    let median = percentile_linear(&[10.0, 20.0, 30.0], 0.50);
    assert!((median - 20.0).abs() < 1e-12);
    Ok(())
}
```

## Public API Reference

### Types (`types` module)

- `ActiveSidecar`: Type alias for `db_storage::SidecarInput` with fields `original_column: String`, `clean_column: String`, and `parquet_bytes: Vec<u8>`.
- `ColumnTypeCategory`: Serializes in `snake_case` with variants `Numeric`, `String`, `Boolean`, `Temporal`, and `Other`.
- `categorize_arrow_type(data_type: &DataType) -> ColumnTypeCategory`: Maps numeric, string, boolean, and temporal Arrow types to `ColumnTypeCategory`.

### Dataset Loader (`loader` module)

- `EffectiveDataset`: Holds `schema: SchemaRef`, `batch: RecordBatch`, and `active_cleaned_columns: HashSet<String>`.
  - `visible_fields(&self) -> Vec<&Arc<Field>>`: Returns all fields except the internal `__row_id` column.
  - `resolve_visible_column(&self, column_name: &str) -> Result<usize, DatasetError>`: Validates a visible column name and returns its index in `self.schema`.
  - `row_ids(&self) -> Result<&[u64], DatasetError>`: Returns the non-null `UInt64` `__row_id` slice.
- `load_base_dataset(base_bytes: &[u8]) -> Result<EffectiveDataset, DatasetError>`: Loads base Parquet bytes and normalizes `__row_id` at column zero.
- `load_effective_dataset(base_bytes: &[u8], sidecars: &[ActiveSidecar]) -> Result<EffectiveDataset, DatasetError>`: Applies active sidecars in slice order onto the base dataset.
- `read_sidecar_columns(sidecar_bytes: &[u8], clean_column: &str) -> Result<(Vec<u64>, ArrayRef), DatasetError>`: Reads `__row_id` values and the clean value array from a sidecar.
- `infer_sidecar_from_bytes(parquet_bytes: Vec<u8>) -> Result<ActiveSidecar, DatasetError>`: Validates a single `_clean` column in the sidecar schema and constructs `ActiveSidecar`.
- `format_array_value(array: &dyn Array, row_idx: usize) -> Result<Option<String>, DatasetError>`: Formats one cell as `Some(String)` or returns `None` for null values.

### Arrow Utilities (`arrow_utils` module)

- `detect_duplicate_mask(columns: &[ArrayRef]) -> Result<Vec<bool>, DatasetError>`: Returns `false` for first occurrences and `true` for duplicate rows across `columns`.
- `percentile_linear(sorted: &[f64], p: f64) -> f64`: Computes the linear-interpolated percentile for `p` clamped to `[0.0, 1.0]`.

### Errors (`error` module)

- `DatasetError::UnknownColumn(String)`: Returned when a requested column does not exist or equals `__row_id`.
- `DatasetError::InvalidOperation(String)`: Returned when a caller requests an invalid dataset operation.
- `DatasetError::Timeout`: Returned when bounded dataset execution exceeds its deadline.
- `DatasetError::Engine(String)`: Returned on Parquet decode, schema, duplicate-ID, null-ID, or Arrow compute errors.

## Security & Safety Guarantees

`EffectiveDataset::resolve_visible_column` blocks access to `__row_id` and rejects unvalidated names with `DatasetError::UnknownColumn`. Both `load_base_dataset` and `read_sidecar_columns` reject nullable or non-`UInt64` `__row_id` columns, and `load_effective_dataset` rejects duplicate `__row_id` entries in sidecars. When `arrow::row::RowConverter` rejects nested types, `detect_duplicate_mask` falls back to cell-by-cell formatted string keys. The crate enforces `#![forbid(unsafe_code)]` and workspace Clippy lints that forbid `unwrap_used`, `expect_used`, `panic`, `todo`, and `unimplemented`.
