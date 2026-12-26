#![forbid(unsafe_code)]

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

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

/// Builds a traversal-proof UUID-scoped storage key for a base Parquet file.
#[must_use]
pub fn base_parquet_key(user_id: Uuid, dataset_id: Uuid) -> String {
    format!("users/{user_id}/datasets/{dataset_id}/base.parquet")
}

/// Builds a traversal-proof UUID-scoped storage key for a 1-column cleaning sidecar.
#[must_use]
pub fn sidecar_parquet_key(user_id: Uuid, dataset_id: Uuid, sidecar_id: Uuid) -> String {
    format!("users/{user_id}/datasets/{dataset_id}/sidecars/{sidecar_id}.parquet")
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
    use super::*;

    #[test]
    fn uuid_scoped_keys_contain_no_traversal_segments() {
        let uid = Uuid::nil();
        let did = Uuid::nil();
        let sid = Uuid::nil();
        let base = base_parquet_key(uid, did);
        let sidecar = sidecar_parquet_key(uid, did, sid);
        assert!(base.ends_with("/base.parquet"));
        assert!(sidecar.contains("/sidecars/"));
        assert!(!base.contains(".."));
        assert!(!sidecar.contains(".."));
    }
}
