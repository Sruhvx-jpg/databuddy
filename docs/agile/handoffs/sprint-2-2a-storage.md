# Sprint 2A Handoff — `db-storage`

## Files Created / Updated

- `crates/db-storage/src/lib.rs` (crate root exports + 8 unit & immutability regression tests)
- `crates/db-storage/src/keys.rs` (UUID-scoped key builders + traversal-proof `validate_storage_key`)
- `crates/db-storage/src/store.rs` (`S3StoreConfig` with redacted `Debug` + `ObjectStoreBackend`)
- `crates/db-storage/src/parquet_io.rs` (size/magic validation, CSV & `RecordBatch` -> Parquet with `__row_id`, bounded reader)
- `crates/db-storage/src/sidecar.rs` (1-column sidecar writer + opt-in `materialize_merged_parquet` export)

## Exported API for Subagents 2B & 3A

- **Keys**: `base_parquet_key`, `sidecar_parquet_key`, `export_parquet_key`, `validate_storage_key(key) -> Result<object_store::path::Path, StorageError>`.
- **Backends**: `S3StoreConfig` (`Debug` redacts `access_key_id`/`secret_access_key`), `ObjectStoreBackend` (`local`, `in_memory`, `s3`, `object_store() -> Arc<dyn ObjectStore>`, `base_url() -> &Url`, `head_check`, `test_connection(Option<&str>)`) implementing `DatasetObjectStore`.
- **Parquet / CSV I/O**: `ParquetInspection`, `validate_size`, `inspect_and_validate_parquet`, `csv_bytes_to_parquet`, `record_batches_to_parquet_with_row_id`, `read_parquet_batches`, `DEFAULT_MAX_PARQUET_ROWS`, `DEFAULT_MAX_PARQUET_MEMORY_BYTES`.
- **Sidecar & Export**: `write_column_sidecar(row_ids, clean_col_name, values)`, `SidecarInput`, `materialize_merged_parquet(base_bytes, sidecars)` (preserves raw base columns, synthesizes scan-order `0..N` for external Parquet without `__row_id`, fills `NULL` for missing row IDs).

## Verification Results

- `cargo fmt --all -- --check`: **PASS**
- `cargo clippy --locked -p db-storage --all-targets -- -D warnings`: **PASS**
- `cargo test --locked -p db-storage`: **PASS** (8 unit/immutability tests passed, 0 failed)
