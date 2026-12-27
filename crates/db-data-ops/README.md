# db-data-ops

## Overview

`db-data-ops` executes non-destructive single-column clean operations on base Parquet datasets and computes row-level diff previews (before-and-after cell comparisons). It sits above `db-dataset` and `db-storage` and serves both REST handlers and MCP tools (Model Context Protocol server tools) with zero mutation of base Parquet bytes. Every transform produces a two-column sidecar Parquet payload `(__row_id, <column_name>_clean)` bounded by an asynchronous timeout.

## Features

### Cargo Features

- `None (all capabilities are compiled by default)`

### Functional Capabilities

- **String normalization transforms**: Executes `TrimWhitespace`, `ToLowercase`, and `ToUppercase` on string columns and preserves null cells.
- **Null imputation transforms**: Executes `FillNullConstant`, `FillNullMean`, and `FillNullMedian` across supported typed columns.
- **Row-filter clean transforms**: Executes `DropNullRows` and `RemoveDuplicates` by omitted `__row_id` entries in the output sidecar.
- **Duplicate flags (`FlagDuplicates`)**: Writes a boolean sidecar column where `false` marks first occurrences and `true` marks duplicates.
- **Safe type casts (`CastType`)**: Casts columns to `int64`, `float64`, `utf8`, or `boolean` and converts unparseable values to null.
- **Sidecar diff preview (`preview_sidecar_diff`)**: Compares raw base column values against a clean sidecar aligned by `__row_id` up to `500` rows.
- **Timeout-bounded execution (`DataOpsEngine::run_bounded`)**: Enforces `query_timeout_ms` via `tokio::time::timeout` and returns `DataOpsError::Timeout` on expiry.

## Prerequisites

- **Rust toolchain**: Version `1.95` or later with Rust edition `2024`.
- **Workspace crates**: Depends on internal crates `db-dataset` and `db-storage`, plus `arrow`, `serde`, `thiserror`, `tokio`, and `uuid`.

## Example Usage

```rust
use db_data_ops::{CleaningOperation, DataOpsEngine, parse_cleaning_operation};
use db_dataset::ActiveSidecar;
use db_storage::csv_bytes_to_parquet;
use uuid::Uuid;

async fn clean_and_preview() -> Result<(), Box<dyn std::error::Error>> {
    let engine = DataOpsEngine::new(5_000);
    let base_bytes = csv_bytes_to_parquet(
        b"email,score\n  ALICE@EXAMPLE.COM ,10\nbob@example.com,\n",
        1024 * 1024,
    )?;

    // Parse a transform request using the shared REST/MCP validator.
    let op = parse_cleaning_operation("trim_whitespace", None, None)?;
    assert_eq!(op, CleaningOperation::TrimWhitespace);

    // Execute the transform against the base Parquet bytes without sidecars.
    let outcome = engine
        .clean_column(&base_bytes, &[], "email", &op)
        .await?;
    assert_eq!(outcome.changed_row_count, 1);

    // Preview up to 500 rows comparing the raw base column to the generated sidecar.
    let preview = engine
        .preview_sidecar_diff(
            Uuid::new_v4(),
            &base_bytes,
            "email",
            Uuid::new_v4(),
            op.transform_name(),
            &outcome.sidecar_parquet_bytes,
            50,
        )
        .await?;
    assert_eq!(preview.total_rows_sampled, 2);

    // Overlay the trimmed email sidecar while filling null numeric scores with 0.
    let active = ActiveSidecar {
        original_column: "email".to_owned(),
        clean_column: "email_clean".to_owned(),
        parquet_bytes: outcome.sidecar_parquet_bytes,
    };
    let fill_op = CleaningOperation::FillNullConstant {
        fill_value: "0".to_owned(),
    };
    let filled = engine
        .clean_column(&base_bytes, &[active], "score", &fill_op)
        .await?;
    assert_eq!(filled.changed_row_count, 1);
    Ok(())
}
```

## Public API Reference

### Constants and Parsers (`types` module)

- `ALLOWED_CLEANING_TRANSFORMS: [&str; 10]`: Lists `"trim_whitespace"`, `"to_lowercase"`, `"to_uppercase"`, `"fill_null_constant"`, `"fill_null_mean"`, `"fill_null_median"`, `"drop_null_rows"`, `"cast_type"`, `"flag_duplicates"`, and `"remove_duplicates"`.
- `ALLOWED_CAST_TARGETS: [&str; 4]`: Lists `"int64"`, `"float64"`, `"utf8"`, and `"boolean"`.
- `parse_cleaning_operation(transform: &str, fill_value: Option<String>, cast_target: Option<String>) -> Result<CleaningOperation, String>`: Trims and validates transform names and required parameters.

### `CleaningOperation`

`CleaningOperation` uses `#[serde(tag = "transform", rename_all = "snake_case")]`.

- `TrimWhitespace`: Trims spaces from string cells.
- `ToLowercase`: Converts string cells to lowercase.
- `ToUppercase`: Converts string cells to uppercase.
- `FillNullConstant { fill_value: String }`: Replaces null cells with a parsed constant (JSON field `fillValue`, alias `fill_value`).
- `FillNullMean`: Replaces numeric nulls with the finite arithmetic mean.
- `FillNullMedian`: Replaces numeric nulls with the finite median.
- `DropNullRows`: Omits rows with null values in the target column.
- `CastType { cast_target: String }`: Safely casts values to `cast_target` (JSON field `castTarget`, alias `cast_target`).
- `FlagDuplicates`: Outputs `Boolean` flags (`true` on duplicate rows).
- `RemoveDuplicates`: Omits duplicate rows after the first occurrence.
- `transform_name(&self) -> &'static str`: Returns the canonical `snake_case` transform string.

### Response Models (`types` module)

All DTO structs (data transfer object structs) serialize in `camelCase`:

- `CleaningDiffRow`: Contains `row_id: u64`, `raw_value: Option<String>`, `cleaned_value: Option<String>`, and `changed: bool`.
- `CleaningPreview`: Contains `dataset_id: Uuid`, `column_name: String`, `sidecar_id: Uuid`, `transform: String`, `changed_row_count: u64`, `total_rows_sampled: usize`, and `rows: Vec<CleaningDiffRow>`.
- `CleaningOutcome`: Contains `sidecar_parquet_bytes: Vec<u8>`, `changed_row_count: u64`, `total_rows_sampled: usize`, and `preview_rows: Vec<CleaningDiffRow>` (capped at `50` preview rows).

### `DataOpsEngine` (`engine` module)

- `DataOpsEngine::new(query_timeout_ms: u64) -> Self`: Constructs an engine with a millisecond operation timeout.
- `query_timeout_ms(&self) -> u64`: Returns the configured timeout limit.
- `run_bounded<F, T>(&self, fut: F) -> Result<T, DataOpsError>`: Runs an asynchronous future within `query_timeout_ms`.
- `clean_column(&self, base_bytes: &[u8], sidecars: &[ActiveSidecar], column_name: &str, op: &CleaningOperation) -> Result<CleaningOutcome, DataOpsError>`: Loads the overlaid dataset and generates a two-column clean sidecar.
- `preview_sidecar_diff(&self, dataset_id: Uuid, base_bytes: &[u8], column_name: &str, sidecar_id: Uuid, transform: &str, sidecar_bytes: &[u8], limit: usize) -> Result<CleaningPreview, DataOpsError>`: Computes row diffs capped at `limit.min(500)`.

### `DataOpsError`

`DataOpsError` implements `From<DatasetError>`:

- `DataOpsError::UnknownColumn(String)`: Target column does not exist or matches `__row_id`.
- `DataOpsError::InvalidOperation(String)`: Transform is incompatible with the column type or parameter format.
- `DataOpsError::Timeout`: Execution exceeded `query_timeout_ms`.
- `DataOpsError::Engine(String)`: Parquet read, Parquet write, or Arrow compute step failed.

## Security & Safety Guarantees

`DataOpsEngine` delegates all column lookups to `EffectiveDataset::resolve_visible_column`, so SQL-like strings and `__row_id` always fail with `DataOpsError::UnknownColumn`. Type-specific checks reject numeric fills on non-numeric columns, string operations on non-string columns, and non-finite float constants. Safe Arrow casts convert invalid cast inputs to null and avoid panic or process abort paths. The crate enables `#![forbid(unsafe_code)]` and inherits workspace Clippy rules that forbid `unwrap_used`, `expect_used`, `panic`, `todo`, and `unimplemented`.
