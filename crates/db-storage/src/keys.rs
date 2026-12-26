use object_store::path::Path as ObjectPath;
use uuid::Uuid;

use crate::StorageError;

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

/// Builds a traversal-proof UUID-scoped storage key for an opt-in merged Parquet export.
#[must_use]
pub fn export_parquet_key(user_id: Uuid, dataset_id: Uuid, export_id: Uuid) -> String {
    format!("users/{user_id}/datasets/{dataset_id}/exports/{export_id}.parquet")
}

/// Strictly validates a storage key and converts it into an `object_store::path::Path`.
///
/// Rejects empty keys, leading/trailing slashes, empty segments, `.` or `..` traversal
/// segments, backslashes, null bytes, and any ASCII/Unicode control characters.
pub fn validate_storage_key(key: &str) -> Result<ObjectPath, StorageError> {
    if key.is_empty() || key.trim().is_empty() {
        return Err(StorageError::InvalidFormat(
            "storage key must not be empty".to_owned(),
        ));
    }
    if key.starts_with('/') || key.ends_with('/') {
        return Err(StorageError::InvalidFormat(
            "storage key must not start or end with '/'".to_owned(),
        ));
    }
    if key.contains('\\') {
        return Err(StorageError::InvalidFormat(
            "storage key must not contain backslashes".to_owned(),
        ));
    }
    if key.bytes().any(|b| b == 0) || key.chars().any(char::is_control) {
        return Err(StorageError::InvalidFormat(
            "storage key must not contain null bytes or control characters".to_owned(),
        ));
    }

    for segment in key.split('/') {
        if segment.is_empty() {
            return Err(StorageError::InvalidFormat(
                "storage key must not contain empty path segments".to_owned(),
            ));
        }
        if segment == "." || segment == ".." {
            return Err(StorageError::InvalidFormat(
                "storage key must not contain path traversal segments".to_owned(),
            ));
        }
    }

    ObjectPath::parse(key)
        .map_err(|err| StorageError::InvalidFormat(format!("invalid storage key '{key}': {err}")))
}
