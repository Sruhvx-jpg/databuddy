#![forbid(unsafe_code)]

pub mod keys;
pub mod parquet_io;
pub mod sidecar;
pub mod store;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use thiserror::Error;

pub use keys::{base_parquet_key, export_parquet_key, sidecar_parquet_key, validate_storage_key};
pub use parquet_io::{
    DEFAULT_MAX_PARQUET_MEMORY_BYTES, DEFAULT_MAX_PARQUET_ROWS, ParquetInspection,
    csv_bytes_to_parquet, inspect_and_validate_parquet, read_parquet_batches,
    record_batches_to_parquet_with_row_id, validate_size,
};
pub use sidecar::{SidecarInput, materialize_merged_parquet, write_column_sidecar};
pub use store::{ObjectStoreBackend, S3StoreConfig};

/// Deterministic row-identity column embedded in uploaded/snapshotted base Parquet files.
pub const ROW_ID_COLUMN: &str = "__row_id";

/// Frozen storage error boundary (implemented in Sprint 2).
#[derive(Debug, Error)]
pub enum StorageError {
    #[error("payload exceeds maximum allowed size of {max_bytes} bytes")]
    PayloadTooLarge { max_bytes: usize },
    #[error("invalid file format: {0}")]
    InvalidFormat(String),
    #[error("object not found: {0}")]
    NotFound(String),
    #[error("storage backend failure: {0}")]
    Backend(String),
}

/// Metadata returned when writing a base Parquet, sidecar, or opt-in merged export.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredObjectMeta {
    pub storage_key: String,
    pub sha256_checksum: String,
    pub size_bytes: u64,
    pub has_row_id: bool,
}

/// Frozen object storage abstraction (S3/R2/MinIO/local via `object_store` in Sprint 2).
#[async_trait]
pub trait DatasetObjectStore: Send + Sync {
    async fn put_bytes(&self, key: &str, bytes: Vec<u8>) -> Result<StoredObjectMeta, StorageError>;
    async fn get_bytes(&self, key: &str) -> Result<Vec<u8>, StorageError>;
    async fn delete_key(&self, key: &str) -> Result<(), StorageError>;
}

#[cfg(test)]
mod tests {
    use std::error::Error;
    use std::sync::Arc;

    use arrow::array::{Array, ArrayRef, Int64Array, StringArray, UInt64Array};
    use arrow::datatypes::{DataType, Field, Schema};
    use arrow::record_batch::RecordBatch;
    use parquet::arrow::ArrowWriter;
    use sha2::{Digest, Sha256};
    use uuid::Uuid;

    use super::*;

    type TestResult = Result<(), Box<dyn Error>>;

    fn make_external_parquet_without_row_id() -> Result<Vec<u8>, Box<dyn Error>> {
        let schema = Arc::new(Schema::new(vec![
            Field::new("email", DataType::Utf8, true),
            Field::new("score", DataType::Int64, true),
        ]));
        let emails: ArrayRef = Arc::new(StringArray::from(vec![
            Some("  ALICE@EXAMPLE.COM "),
            Some("bob@example.com"),
            Some("  CAROL@EXAMPLE.COM"),
        ]));
        let scores: ArrayRef = Arc::new(Int64Array::from(vec![Some(10), Some(20), Some(30)]));
        let batch = RecordBatch::try_new(Arc::clone(&schema), vec![emails, scores])?;

        let mut buf = Vec::new();
        let mut writer = ArrowWriter::try_new(&mut buf, schema, None)?;
        writer.write(&batch)?;
        writer.close()?;
        Ok(buf)
    }

    #[test]
    fn uuid_scoped_keys_contain_no_traversal_segments() -> TestResult {
        let uid = Uuid::nil();
        let did = Uuid::nil();
        let sid = Uuid::nil();
        let eid = Uuid::nil();

        let base = base_parquet_key(uid, did);
        let sidecar = sidecar_parquet_key(uid, did, sid);
        let export = export_parquet_key(uid, did, eid);

        assert!(base.ends_with("/base.parquet"));
        assert!(sidecar.contains("/sidecars/"));
        assert!(export.contains("/exports/"));
        assert!(!base.contains(".."));
        assert!(!sidecar.contains(".."));
        assert!(!export.contains(".."));

        validate_storage_key(&base)?;
        validate_storage_key(&sidecar)?;
        validate_storage_key(&export)?;
        Ok(())
    }

    #[test]
    fn rejects_traversal_and_malformed_storage_keys() {
        let bad_keys = [
            "",
            "   ",
            "/leading/slash.parquet",
            "trailing/slash/",
            "../../etc/passwd",
            "users/abc/../def/base.parquet",
            "users/./base.parquet",
            "users\\evil\\base.parquet",
            "users/a//b.parquet",
            "users/null\0byte.parquet",
            "users/ctrl\nchar.parquet",
        ];

        for key in bad_keys {
            let err = validate_storage_key(key);
            assert!(
                matches!(err, Err(StorageError::InvalidFormat(_))),
                "expected InvalidFormat for key {key:?}, got {err:?}"
            );
        }
    }

    #[test]
    fn csv_bytes_to_parquet_embeds_deterministic_row_ids() -> TestResult {
        let csv = b"name,amount\n  Alice ,100\nBob,250\nCarol,300\n";
        let parquet_bytes = csv_bytes_to_parquet(csv, 1024 * 1024)?;

        assert!(parquet_bytes.len() >= 12);
        assert_eq!(&parquet_bytes[..4], b"PAR1");
        assert_eq!(&parquet_bytes[parquet_bytes.len() - 4..], b"PAR1");

        let inspection = inspect_and_validate_parquet(&parquet_bytes, 1024 * 1024)?;
        assert!(inspection.has_row_id);
        assert_eq!(inspection.row_count, 3);
        assert_eq!(
            inspection.column_names,
            vec![ROW_ID_COLUMN, "name", "amount"]
        );

        let (_schema, batches) = read_parquet_batches(&parquet_bytes)?;
        let mut seen_ids = Vec::new();
        for batch in &batches {
            let col = batch
                .column_by_name(ROW_ID_COLUMN)
                .ok_or("missing __row_id column")?;
            let ids = col
                .as_any()
                .downcast_ref::<UInt64Array>()
                .ok_or("__row_id is not UInt64Array")?;
            seen_ids.extend_from_slice(ids.values());
        }
        assert_eq!(seen_ids, vec![0, 1, 2]);
        Ok(())
    }

    #[test]
    fn external_parquet_without_row_id_overlays_sidecar_by_scan_order() -> TestResult {
        let external_bytes = make_external_parquet_without_row_id()?;
        let inspection = inspect_and_validate_parquet(&external_bytes, 1024 * 1024)?;
        assert!(!inspection.has_row_id);
        assert_eq!(inspection.row_count, 3);

        // Sidecar intentionally omits row_id 1 (dropped/missing) to verify NULL alignment.
        let clean_values: ArrayRef = Arc::new(StringArray::from(vec![
            Some("alice@example.com"),
            Some("carol@example.com"),
        ]));
        let sidecar_bytes = write_column_sidecar(vec![0, 2], "email_clean", clean_values)?;

        let merged_bytes = materialize_merged_parquet(
            &external_bytes,
            &[SidecarInput {
                original_column: "email".to_owned(),
                clean_column: "email_clean".to_owned(),
                parquet_bytes: sidecar_bytes,
            }],
        )?;

        let (merged_schema, merged_batches) = read_parquet_batches(&merged_bytes)?;
        let names: Vec<&str> = merged_schema
            .fields()
            .iter()
            .map(|f| f.name().as_str())
            .collect();
        assert_eq!(names, vec!["email", "score", "email_clean"]);
        assert_eq!(merged_batches.len(), 1);

        let batch = &merged_batches[0];
        let raw_col = batch
            .column_by_name("email")
            .ok_or("missing raw email column")?
            .as_any()
            .downcast_ref::<StringArray>()
            .ok_or("email is not StringArray")?;
        let clean_col = batch
            .column_by_name("email_clean")
            .ok_or("missing email_clean column")?
            .as_any()
            .downcast_ref::<StringArray>()
            .ok_or("email_clean is not StringArray")?;

        assert_eq!(raw_col.value(0), "  ALICE@EXAMPLE.COM ");
        assert_eq!(raw_col.value(1), "bob@example.com");
        assert_eq!(raw_col.value(2), "  CAROL@EXAMPLE.COM");

        assert_eq!(clean_col.value(0), "alice@example.com");
        assert!(clean_col.is_null(1));
        assert_eq!(clean_col.value(2), "carol@example.com");
        Ok(())
    }

    #[test]
    fn rejects_oversized_bogus_magic_and_invalid_utf8_payloads() {
        let too_large = vec![0_u8; 64];
        assert!(matches!(
            validate_size(&too_large, 32),
            Err(StorageError::PayloadTooLarge { max_bytes: 32 })
        ));
        assert!(matches!(
            inspect_and_validate_parquet(&too_large, 32),
            Err(StorageError::PayloadTooLarge { max_bytes: 32 })
        ));
        assert!(matches!(
            csv_bytes_to_parquet(&too_large, 32),
            Err(StorageError::PayloadTooLarge { max_bytes: 32 })
        ));

        let bogus = b"NOT_A_PARQUET_FILE_AT_ALL";
        assert!(matches!(
            inspect_and_validate_parquet(bogus, 1024),
            Err(StorageError::InvalidFormat(_))
        ));

        let bad_footer = b"PAR1_corrupted_tail_NOPE";
        assert!(matches!(
            inspect_and_validate_parquet(bad_footer, 1024),
            Err(StorageError::InvalidFormat(_))
        ));

        let invalid_utf8 = vec![0xff, 0xfe, 0xfd];
        assert!(matches!(
            csv_bytes_to_parquet(&invalid_utf8, 1024),
            Err(StorageError::InvalidFormat(_))
        ));

        let empty_csv = b"   \n\t\n";
        assert!(matches!(
            csv_bytes_to_parquet(empty_csv, 1024),
            Err(StorageError::InvalidFormat(_))
        ));
    }

    async fn run_immutability_regression(backend: &ObjectStoreBackend) -> TestResult {
        let user_id = Uuid::new_v4();
        let dataset_id = Uuid::new_v4();
        let sidecar_id = Uuid::new_v4();

        let csv = b"city,revenue\n  nyc ,100\nLA,200\n  chicago ,300\n";
        let base_parquet = csv_bytes_to_parquet(csv, 1024 * 1024)?;
        let expected_base_sha = hex::encode(Sha256::digest(&base_parquet));

        let base_key = base_parquet_key(user_id, dataset_id);
        let base_meta = backend.put_bytes(&base_key, base_parquet).await?;
        assert_eq!(base_meta.sha256_checksum, expected_base_sha);
        assert!(base_meta.has_row_id);

        // Write a 1-column cleaning sidecar under its isolated UUID-scoped key.
        let clean_cities: ArrayRef = Arc::new(StringArray::from(vec![
            Some("NYC"),
            Some("LA"),
            Some("CHICAGO"),
        ]));
        let sidecar_parquet = write_column_sidecar(vec![0, 1, 2], "city_clean", clean_cities)?;
        let sidecar_key = sidecar_parquet_key(user_id, dataset_id, sidecar_id);
        let sidecar_meta = backend.put_bytes(&sidecar_key, sidecar_parquet).await?;
        assert!(sidecar_meta.has_row_id);

        // Verify base Parquet bytes and SHA-256 are strictly byte-for-byte unchanged.
        let fetched_base = backend.get_bytes(&base_key).await?;
        let fetched_base_sha = hex::encode(Sha256::digest(&fetched_base));
        assert_eq!(fetched_base_sha, expected_base_sha);

        // Verify opt-in merged export retains both raw `city` and `city_clean`.
        let fetched_sidecar = backend.get_bytes(&sidecar_key).await?;
        let merged_parquet = materialize_merged_parquet(
            &fetched_base,
            &[SidecarInput {
                original_column: "city".to_owned(),
                clean_column: "city_clean".to_owned(),
                parquet_bytes: fetched_sidecar,
            }],
        )?;

        let (merged_schema, merged_batches) = read_parquet_batches(&merged_parquet)?;
        let col_names: Vec<&str> = merged_schema
            .fields()
            .iter()
            .map(|f| f.name().as_str())
            .collect();
        assert_eq!(
            col_names,
            vec![ROW_ID_COLUMN, "city", "revenue", "city_clean"]
        );
        assert_eq!(merged_batches.len(), 1);

        let batch = &merged_batches[0];
        let raw_city = batch
            .column_by_name("city")
            .ok_or("missing raw city")?
            .as_any()
            .downcast_ref::<StringArray>()
            .ok_or("city is not StringArray")?;
        let clean_city = batch
            .column_by_name("city_clean")
            .ok_or("missing city_clean")?
            .as_any()
            .downcast_ref::<StringArray>()
            .ok_or("city_clean is not StringArray")?;

        assert_eq!(raw_city.value(0), "  nyc ");
        assert_eq!(raw_city.value(1), "LA");
        assert_eq!(raw_city.value(2), "  chicago ");

        assert_eq!(clean_city.value(0), "NYC");
        assert_eq!(clean_city.value(1), "LA");
        assert_eq!(clean_city.value(2), "CHICAGO");

        // Verify head_check, test_connection, delete_key idempotency, and NotFound handling.
        let meta = backend.head_check(&base_key).await?;
        assert_eq!(meta.size, base_meta.size_bytes);
        backend.test_connection(None).await?;
        backend.test_connection(Some(&base_key)).await?;
        backend.delete_key(&sidecar_key).await?;
        backend.delete_key(&sidecar_key).await?;
        assert!(matches!(
            backend.get_bytes(&sidecar_key).await,
            Err(StorageError::NotFound(_))
        ));

        Ok(())
    }

    #[tokio::test]
    async fn immutability_regression_in_memory_and_local() -> TestResult {
        let mem = ObjectStoreBackend::in_memory();
        assert_eq!(mem.base_url().as_str(), "memory://databuddy/");
        let _ = mem.object_store();
        run_immutability_regression(&mem).await?;

        let temp_dir = std::env::temp_dir().join(format!("databuddy-storage-{}", Uuid::new_v4()));
        let local = ObjectStoreBackend::local(&temp_dir)?;
        assert_eq!(local.base_url().as_str(), "local://databuddy/");
        let result = run_immutability_regression(&local).await;
        let _ = std::fs::remove_dir_all(&temp_dir);
        result
    }

    #[test]
    fn s3_config_debug_redacts_credentials() -> TestResult {
        let cfg = S3StoreConfig {
            endpoint: "http://127.0.0.1:9000".to_owned(),
            region: "us-east-1".to_owned(),
            bucket: "databuddy-test".to_owned(),
            access_key_id: "AKIA_SUPER_SECRET_KEY".to_owned(),
            secret_access_key: "TOP_SECRET_VALUE_9999".to_owned(),
            allow_http: true,
        };

        let dbg = format!("{cfg:?}");
        assert!(!dbg.contains("AKIA_SUPER_SECRET_KEY"));
        assert!(!dbg.contains("TOP_SECRET_VALUE_9999"));
        assert!(dbg.contains("[REDACTED]"));

        let backend = ObjectStoreBackend::s3(&cfg)?;
        assert_eq!(backend.base_url().as_str(), "s3://databuddy-test/");
        let backend_dbg = format!("{backend:?}");
        assert!(!backend_dbg.contains("AKIA_SUPER_SECRET_KEY"));
        assert!(!backend_dbg.contains("TOP_SECRET_VALUE_9999"));
        Ok(())
    }

    #[test]
    fn record_batches_to_parquet_with_row_id_preserves_existing_row_id() -> TestResult {
        let schema = Arc::new(Schema::new(vec![
            Field::new(ROW_ID_COLUMN, DataType::UInt64, false),
            Field::new("val", DataType::Int64, false),
        ]));
        let batch = RecordBatch::try_new(
            Arc::clone(&schema),
            vec![
                Arc::new(UInt64Array::from(vec![10, 20])),
                Arc::new(Int64Array::from(vec![1, 2])),
            ],
        )?;

        let bytes = record_batches_to_parquet_with_row_id(schema, &[batch])?;
        let inspection = inspect_and_validate_parquet(&bytes, 1024 * 1024)?;
        assert!(inspection.has_row_id);
        assert_eq!(inspection.row_count, 2);
        assert_eq!(inspection.column_names, vec![ROW_ID_COLUMN, "val"]);
        Ok(())
    }
}
