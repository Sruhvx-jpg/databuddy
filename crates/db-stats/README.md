# db-stats

## Overview

`db-stats` computes dataset profiles, column distributions, Pearson correlations (linear correlation coefficients from `-1.0` to `1.0`), z-score outliers, and duplicate summaries over Parquet datasets. It sits above `db-dataset` and `db-storage` as the single statistics engine shared by REST handlers and MCP tools (Model Context Protocol server tools). Every query runs inside a fresh Apache DataFusion `SessionContext` with strict memory and timeout bounds, zero raw SQL string construction, and `#![forbid(unsafe_code)]`.

## Features

### Cargo Features

- `None (all capabilities are compiled by default)`

### Functional Capabilities

- **Dataset profile queries (`profile_dataset_bytes` and `StatsEngine::profile_dataset`)**: Infers runtime Parquet schema fields, row counts, duplicate row counts, and null-cell percentages.
- **Per-column statistics (`column_statistics`)**: Computes null counts, distinct counts, top-N value frequencies (clamped from `1` to `20`), and numeric summary metrics.
- **Population statistics and quartiles (`NumericColumnStats`)**: Computes `min`, `max`, `mean`, `median`, population `std_dev`, `p25`, `p50`, `p75`, and outlier counts.
- **Correlation matrix (`correlation_matrix`)**: Computes pairwise Pearson `r` across all visible numeric columns and returns `None` when variance is zero.
- **Outlier detection (`detect_outliers`)**: Identifies values where `|x - mean| / std_dev > z_threshold` and returns up to `50` sample `__row_id` values.
- **Duplicate detection (`find_duplicates`)**: Scans all visible columns or one validated column and returns up to `50` sample duplicate `__row_id` values.
- **Object-store adapter (`ObjectStoreStatsEngine`)**: Fetches base Parquet bytes and sidecar Parquet bytes from `db_storage::DatasetObjectStore` via `StatsEngine`.

## Prerequisites

- **Rust toolchain**: Version `1.95` or later with Rust edition `2024`.
- **Workspace crates**: Depends on internal crates `db-dataset` and `db-storage`, plus `arrow`, `async-trait`, `datafusion`, `serde`, `thiserror`, `tokio`, and `uuid`.

## Example Usage

```rust
use std::sync::Arc;

use db_stats::{DataFusionStatsEngine, ObjectStoreStatsEngine, StatsEngine};
use db_storage::{DatasetObjectStore, ObjectStoreBackend, base_parquet_key, csv_bytes_to_parquet};
use uuid::Uuid;

async fn run_stats() -> Result<(), Box<dyn std::error::Error>> {
    let engine = DataFusionStatsEngine::new(64 * 1024 * 1024, 5_000);
    let dataset_id = Uuid::new_v4();
    let base_bytes = csv_bytes_to_parquet(
        b"city,price\nNYC,10.0\nLA,20.0\nNYC,30.0\n",
        1024 * 1024,
    )?;

    // Run direct in-memory profiling and column statistics.
    let profile = engine
        .profile_dataset_bytes(dataset_id, &base_bytes, &[])
        .await?;
    assert_eq!(profile.row_count, 3);

    let price_stats = engine
        .column_statistics(dataset_id, &base_bytes, &[], "price", 5)
        .await?;
    assert_eq!(price_stats.numeric.and_then(|n| n.mean), Some(20.0));

    let corr = engine
        .correlation_matrix(dataset_id, &base_bytes, &[])
        .await?;
    assert_eq!(corr.columns, vec!["price"]);

    // Use `ObjectStoreStatsEngine` with an in-memory `DatasetObjectStore`.
    let store = Arc::new(ObjectStoreBackend::in_memory());
    let key = base_parquet_key(Uuid::new_v4(), dataset_id);
    store.put_bytes(&key, base_bytes).await?;

    let os_engine = ObjectStoreStatsEngine::new(engine, store);
    let stored_profile = os_engine.profile_dataset(dataset_id, &key, &[]).await?;
    assert_eq!(stored_profile.column_count, 2);
    Ok(())
}
```

## Public API Reference

### Engines and Traits (`engine` and `types` modules)

- `StatsEngine`: Async trait with `profile_dataset(&self, dataset_id: Uuid, base_storage_key: &str, sidecar_keys: &[String]) -> Result<DatasetProfile, StatsError>`.
- `DataFusionStatsEngine`: Bounded DataFusion engine configured with `memory_limit_bytes` and `query_timeout_ms`.
  - `DataFusionStatsEngine::new(memory_limit_bytes: usize, query_timeout_ms: u64) -> Self`: Clamps `memory_limit_bytes` to at least `1` byte.
  - `memory_limit_bytes(&self) -> usize` and `query_timeout_ms(&self) -> u64`: Return configured limits.
  - `profile_dataset_bytes(&self, dataset_id: Uuid, base_bytes: &[u8], sidecars: &[ActiveSidecar]) -> Result<DatasetProfile, StatsError>`: Profiles base bytes plus active sidecars.
  - `column_statistics(&self, dataset_id: Uuid, base_bytes: &[u8], sidecars: &[ActiveSidecar], column_name: &str, top_n: usize) -> Result<ColumnStatistics, StatsError>`: Computes single-column stats.
  - `correlation_matrix(&self, dataset_id: Uuid, base_bytes: &[u8], sidecars: &[ActiveSidecar]) -> Result<CorrelationMatrix, StatsError>`: Computes pairwise Pearson correlations.
  - `detect_outliers(&self, dataset_id: Uuid, base_bytes: &[u8], sidecars: &[ActiveSidecar], column_name: &str, z_threshold: f64) -> Result<OutlierSummary, StatsError>`: Requires a finite positive `z_threshold`.
  - `find_duplicates(&self, dataset_id: Uuid, base_bytes: &[u8], sidecars: &[ActiveSidecar], column_name: Option<&str>) -> Result<DuplicateSummary, StatsError>`: Finds duplicate rows across visible columns or `column_name`.
- `ObjectStoreStatsEngine`: Wraps `DataFusionStatsEngine` and `Arc<dyn DatasetObjectStore>`, implements `StatsEngine`, and exposes `new`, `engine`, and `store`.

### Response Models and Re-exports (`types` module)

All response structs serialize in `camelCase`:

- `SchemaField`: `name: String`, `arrow_type: String`, `category: ColumnTypeCategory`, `nullable: bool`, and `has_active_cleaning: bool`.
- `DatasetProfile`: `dataset_id: Uuid`, `row_count: u64`, `column_count: usize`, `duplicate_row_count: u64`, `overall_missing_percent: f64`, and `schema: Vec<SchemaField>`.
- `TopValueEntry`: `value: String`, `count: u64`, and `percent: f64`.
- `NumericColumnStats`: `min`, `max`, `mean`, `median`, `std_dev`, `p25`, `p50`, and `p75` (`Option<f64>`), plus `outlier_count: u64`.
- `ColumnStatistics`: `dataset_id`, `column_name`, `arrow_type`, `category`, `total_count`, `null_count`, `null_percent`, `distinct_count`, `top_values`, and `numeric: Option<NumericColumnStats>`.
- `CorrelationPair` and `CorrelationMatrix`: Pairwise `column_a`, `column_b`, and `pearson_r: Option<f64>`, plus `dataset_id`, `columns`, and `pairs`.
- `OutlierSummary`: `dataset_id`, `column_name`, `z_score_threshold`, `outlier_count`, and `sample_row_ids: Vec<u64>`.
- `DuplicateSummary`: `dataset_id`, `column_name: Option<String>`, `total_rows`, `duplicate_row_count`, and `sample_row_ids: Vec<u64>`.
- Re-exported from `db_dataset`: `ActiveSidecar`, `ColumnTypeCategory`, and `categorize_arrow_type`.

### `StatsError`

`StatsError` implements `From<DatasetError>`:

- `StatsError::UnknownColumn(String)`: Column does not exist in visible schema or equals `__row_id`.
- `StatsError::InvalidOperation(String)`: Non-numeric column passed to `detect_outliers` or non-positive `z_threshold`.
- `StatsError::Timeout`: DataFusion query exceeded `query_timeout_ms`.
- `StatsError::Engine(String)`: Storage read, DataFusion runtime, or Arrow conversion failed.

## Security & Safety Guarantees

`DataFusionStatsEngine` executes queries only through typed DataFusion `DataFrame` and `Expr::Column(Column::new_unqualified(name))` APIs, so SQL injection through column names is impossible. Every operation validates column names with `EffectiveDataset::resolve_visible_column`, runs in an isolated `SessionContext` with a `GreedyMemoryPool` limit, and aborts on `tokio::time::timeout`. The crate forbids `unsafe` Rust code via `#![forbid(unsafe_code)]` and inherits workspace Clippy rules that forbid panic helpers.
