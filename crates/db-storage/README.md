# `db-storage`

## Overview

`db-storage` handles dataset object storage, traversal-proof key paths, CSV-to-Parquet conversion, Parquet checks, and non-destructive sidecar exports for Databuddy. It keeps raw base Parquet files immutable while separate 2-column sidecar Parquet objects hold transformed column values.

## Features

### Cargo Features

None (all capabilities are compiled by default).

### Functional Capabilities

- **Unified object store backend**: Wraps `object_store` for local disk directories (`ObjectStoreBackend::local`), ephemeral tests (`ObjectStoreBackend::in_memory`), and S3 buckets (`ObjectStoreBackend::s3`).
- **Traversal-proof storage keys**: Generates scoped paths (`base_parquet_key`, `sidecar_parquet_key`, `export_parquet_key`). `validate_storage_key` rejects slashes, backslashes, `.` or `..` segments, null bytes, and control characters.
- **CSV-to-Parquet conversion**: Infers Arrow schemas from UTF-8 CSV payloads (up to 1000 sample records), prepends `UInt64` `__row_id` (`0..N`), and writes Snappy-compressed Parquet bytes.
- **Parquet validation and bounded reads**: Checks payload size, `PAR1` magic bytes, row counts, and Arrow buffer memory bounds (5,000,000 rows and 512 MiB default).
- **Non-destructive column sidecars**: Writes compact `(__row_id, <clean_col_name>)` Parquet sidecars via `write_column_sidecar` and aligns them onto base Parquet files via `materialize_merged_parquet`.
- **Integrity metadata and probes**: Computes SHA-256 checksums and `__row_id` presence on `put_bytes`, and exposes `head_check` and `test_connection`.

## Prerequisites

- **Rust toolchain**: Requires Rust `1.95` or newer with the `2024` edition.
- **Local or S3 target**: Local mode requires a writable directory path. S3 mode requires endpoint, region, bucket, and access credentials.

## Example Usage

```rust
use std::sync::Arc;
use arrow::array::{ArrayRef, StringArray};
use uuid::Uuid;
use db_storage::{
    base_parquet_key, csv_bytes_to_parquet, materialize_merged_parquet, read_parquet_batches,
    sidecar_parquet_key, write_column_sidecar, DatasetObjectStore, ObjectStoreBackend,
    SidecarInput, StorageError,
};

async fn storage_pipeline_example() -> Result<(), StorageError> {
    let store = ObjectStoreBackend::in_memory();
    let user_id = Uuid::new_v4();
    let dataset_id = Uuid::new_v4();
    let sidecar_id = Uuid::new_v4();

    // 1. Convert CSV bytes into immutable Snappy-compressed Parquet with `__row_id`.
    let csv = b"city,revenue\n  nyc ,100\nLA,200\n";
    let base_bytes = csv_bytes_to_parquet(csv, 1024 * 1024)?;
    let base_key = base_parquet_key(user_id, dataset_id);
    let base_meta = store.put_bytes(&base_key, base_bytes).await?;
    assert!(base_meta.has_row_id);

    // 2. Write a 2-column cleaning sidecar (`__row_id`, `city_clean`) under a separate key.
    let clean_vals: ArrayRef = Arc::new(StringArray::from(vec![Some("NYC"), Some("LA")]));
    let sidecar_bytes = write_column_sidecar(vec![0, 1], "city_clean", clean_vals)?;
    let sidecar_key = sidecar_parquet_key(user_id, dataset_id, sidecar_id);
    let _sc_meta = store.put_bytes(&sidecar_key, sidecar_bytes).await?;

    // 3. Materialize an opt-in merged export without mutating the base Parquet object.
    let fetched_base = store.get_bytes(&base_key).await?;
    let fetched_sidecar = store.get_bytes(&sidecar_key).await?;
    let merged_bytes = materialize_merged_parquet(
        &fetched_base,
        &[SidecarInput {
            original_column: "city".to_owned(),
            clean_column: "city_clean".to_owned(),
            parquet_bytes: fetched_sidecar,
        }],
    )?;

    let (schema, batches) = read_parquet_batches(&merged_bytes)?;
    assert_eq!(schema.fields().len(), 4);
    assert_eq!(batches[0].num_rows(), 2);
    Ok(())
}
```

## Public API Reference

### Constants and Core Traits

| Symbol                             | Type or Role                             | Value or Methods                             |
| :--------------------------------- | :--------------------------------------- | :------------------------------------------- |
| `ROW_ID_COLUMN`                    | `&str`                                   | `"__row_id"`                                 |
| `DEFAULT_MAX_PARQUET_ROWS`         | `usize`                                  | `5_000_000`                                  |
| `DEFAULT_MAX_PARQUET_MEMORY_BYTES` | `usize`                                  | `536_870_912` (512 MiB)                      |
| `DatasetObjectStore`               | Async object store trait (`Send + Sync`) | `put_bytes()`, `get_bytes()`, `delete_key()` |

### Modules and Symbols

| Module       | Symbol                                                                                  | Purpose                                                                                                     |
| :----------- | :-------------------------------------------------------------------------------------- | :---------------------------------------------------------------------------------------------------------- |
| `store`      | `ObjectStoreBackend`                                                                    | `local(dir)`, `in_memory()`, `s3(cfg)`, `object_store()`, `base_url()`, `head_check()`, `test_connection()` |
| `store`      | `S3StoreConfig`                                                                         | `endpoint`, `region`, `bucket`, `access_key_id`, `secret_access_key`, `allow_http`                          |
| `lib`        | `StoredObjectMeta`                                                                      | `storage_key`, `sha256_checksum`, `size_bytes`, `has_row_id`                                                |
| `keys`       | `base_parquet_key`, `sidecar_parquet_key`, `export_parquet_key`                         | Build `users/{user_id}/datasets/{dataset_id}/...` paths                                                     |
| `keys`       | `validate_storage_key`                                                                  | Parses and validates an `object_store::path::Path`                                                          |
| `parquet_io` | `ParquetInspection`                                                                     | `has_row_id`, `row_count`, `column_names`                                                                   |
| `parquet_io` | `validate_size`, `inspect_and_validate_parquet`                                         | Validates payload bounds and Parquet `PAR1` header/footer metadata                                          |
| `parquet_io` | `csv_bytes_to_parquet`, `record_batches_to_parquet_with_row_id`, `read_parquet_batches` | Converts, enriches, and decodes Arrow `RecordBatch` slices                                                  |
| `sidecar`    | `SidecarInput`                                                                          | `original_column`, `clean_column`, `parquet_bytes`                                                          |
| `sidecar`    | `write_column_sidecar`, `materialize_merged_parquet`                                    | Creates sidecars and builds merged Parquet exports aligned by `__row_id`                                    |

### Error Reference (`StorageError`)

| Variant                                       | Trigger Condition                                                                                                         |
| :-------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------ |
| `StorageError::PayloadTooLarge { max_bytes }` | Input payload or decoded Arrow buffers exceed `max_bytes` or 512 MiB.                                                     |
| `StorageError::InvalidFormat(String)`         | Key traversal fails, UTF-8 or CSV syntax fails, `PAR1` magic is invalid, row bounds overflow, or sidecar alignment fails. |
| `StorageError::NotFound(String)`              | Requested key does not exist in `get_bytes` or `head_check`.                                                              |
| `StorageError::Backend(String)`               | Local directory setup, S3 client construction, or `object_store` I/O fails.                                               |

## Security and Safety Guarantees

- **Zero unsafe code**: The crate sets `#![forbid(unsafe_code)]` and inherits workspace Clippy denials against `unwrap`, `expect`, and `panic`.
- **Immutable base datasets**: `write_column_sidecar` and `materialize_merged_parquet` never overwrite `base.parquet`. External Parquet files without `__row_id` receive synthetic scan IDs `0..N` in memory.
- **Credential redaction and TLS checks**: `S3StoreConfig` and `ObjectStoreBackend` redact `access_key_id` and `secret_access_key` in `Debug`. `ObjectStoreBackend::s3` rejects `http://` endpoints unless `allow_http` is `true`.
- **Path traversal prevention**: Every `put_bytes`, `get_bytes`, `delete_key`, `head_check`, and `test_connection` call validates keys via `validate_storage_key` before backend I/O.
- **Bounded memory reads**: `read_parquet_batches` rejects Parquet payloads that exceed `DEFAULT_MAX_PARQUET_ROWS` or `DEFAULT_MAX_PARQUET_MEMORY_BYTES`.
