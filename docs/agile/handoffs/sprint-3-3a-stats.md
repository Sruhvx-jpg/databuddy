# Sprint 3A Handoff — `db-stats`

## Files Created / Updated

- `crates/db-stats/src/lib.rs` (`#![forbid(unsafe_code)]`, crate-root re-exports, 7 unit/integration/security tests)
- `crates/db-stats/src/types.rs` (camelCase DTOs aligned 1:1 with `@databuddy/contracts`, `StatsError`, `CleaningOperation`, `StatsEngine`, `categorize_arrow_type`)
- `crates/db-stats/src/loader.rs` (runtime Parquet footer schema loader, scan-order `0..N` `__row_id` synthesis, non-destructive sidecar overlay)
- `crates/db-stats/src/stats.rs` (bounded DataFusion 56.0 DataFrame/Expr stats, correlations, z-score outliers, duplicates; zero raw SQL)
- `crates/db-stats/src/cleaning.rs` (all 10 non-destructive single-column `CleaningOperation` variants + `preview_sidecar_diff`)
- `crates/db-stats/src/engine.rs` (`DataFusionStatsEngine` with `GreedyMemoryPool` + `tokio::time::timeout`, `ObjectStoreStatsEngine` implementing `StatsEngine`)

## Exported API for Subagent 3B (`db-mcp` + `apps/api`)

- **DTOs & Types**: `StatsError`, `ColumnTypeCategory`, `SchemaField`, `DatasetProfile`, `TopValueEntry`, `NumericColumnStats`, `ColumnStatistics`, `CorrelationPair`, `CorrelationMatrix`, `OutlierSummary`, `DuplicateSummary`, `CleaningOperation` (+ `transform_name()`), `CleaningDiffRow`, `CleaningPreview`, `CleaningOutcome`, `ActiveSidecar`, `StatsEngine`, `categorize_arrow_type`.
- **`DataFusionStatsEngine`**: `new(memory_limit_bytes: usize, query_timeout_ms: u64)`, `profile_dataset_bytes(dataset_id, base_bytes, sidecars)`, `column_statistics(dataset_id, base_bytes, sidecars, column_name, top_n)`, `correlation_matrix(dataset_id, base_bytes, sidecars)`, `detect_outliers(dataset_id, base_bytes, sidecars, column_name, z_threshold)`, `find_duplicates(dataset_id, base_bytes, sidecars, column_name: Option<&str>)`, `clean_column(base_bytes, sidecars, column_name, op)`, `preview_sidecar_diff(dataset_id, base_bytes, column_name, sidecar_id, transform, sidecar_bytes, limit)`.
- **`ObjectStoreStatsEngine`**: `new(engine: DataFusionStatsEngine, store: Arc<dyn DatasetObjectStore>)` implementing `StatsEngine::profile_dataset`.
- **Notes**: `std_dev` uses population std dev (`sqrt(sum((x - mean)^2) / n)`); `FlagDuplicates`/`RemoveDuplicates`/`find_duplicates` use first-occurrence semantics; `__row_id` is excluded from visible columns and rejected with `StatsError::UnknownColumn`.

## Verification Results

- `cargo fmt --all -- --check`: **PASS**
- `cargo clippy --locked -p db-stats --all-targets -- -D warnings`: **PASS**
- `cargo test --locked -p db-stats`: **PASS** (7 tests passed, 0 failed)
