use std::fmt;
use std::path::Path;
use std::sync::Arc;

use async_trait::async_trait;
use object_store::aws::AmazonS3Builder;
use object_store::local::LocalFileSystem;
use object_store::memory::InMemory;
use object_store::{ObjectMeta, ObjectStore, ObjectStoreExt, PutPayload};
use sha2::{Digest, Sha256};
use url::Url;

use crate::keys::validate_storage_key;
use crate::parquet_io::{inspect_and_validate_parquet, looks_like_parquet};
use crate::{DatasetObjectStore, StorageError, StoredObjectMeta};

/// Configuration for S3-compatible object storage backends (AWS S3, Cloudflare R2, MinIO).
#[derive(Clone, PartialEq, Eq)]
pub struct S3StoreConfig {
    pub endpoint: String,
    pub region: String,
    pub bucket: String,
    pub access_key_id: String,
    pub secret_access_key: String,
    pub allow_http: bool,
}

impl fmt::Debug for S3StoreConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("S3StoreConfig")
            .field("endpoint", &self.endpoint)
            .field("region", &self.region)
            .field("bucket", &self.bucket)
            .field("access_key_id", &"[REDACTED]")
            .field("secret_access_key", &"[REDACTED]")
            .field("allow_http", &self.allow_http)
            .finish()
    }
}

/// Unified `object_store`-backed storage implementation for local disk, in-memory tests,
/// and S3/R2/MinIO buckets.
#[derive(Clone)]
pub struct ObjectStoreBackend {
    store: Arc<dyn ObjectStore>,
    base_url: Url,
}

impl fmt::Debug for ObjectStoreBackend {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ObjectStoreBackend")
            .field("base_url", &self.base_url.as_str())
            .field("backend", &self.store.to_string())
            .finish()
    }
}

impl ObjectStoreBackend {
    /// Mounts a local filesystem directory as an object store, creating the directory if missing.
    pub fn local(dir: impl AsRef<Path>) -> Result<Self, StorageError> {
        let dir = dir.as_ref();
        std::fs::create_dir_all(dir).map_err(|err| {
            StorageError::Backend(format!(
                "failed to create local storage directory '{}': {err}",
                dir.display()
            ))
        })?;

        let store = LocalFileSystem::new_with_prefix(dir).map_err(|err| {
            StorageError::Backend(format!(
                "failed to mount local filesystem store at '{}': {err}",
                dir.display()
            ))
        })?;

        let base_url = Url::parse("local://databuddy/").map_err(|err| {
            StorageError::Backend(format!("failed to build local base URL: {err}"))
        })?;

        Ok(Self {
            store: Arc::new(store),
            base_url,
        })
    }

    /// Creates an ephemeral in-memory object store backend for testing.
    #[must_use]
    pub fn in_memory() -> Self {
        let base_url = parse_static_url("memory://databuddy/");
        Self {
            store: Arc::new(InMemory::new()),
            base_url,
        }
    }

    /// Creates an S3-compatible object store backend (AWS S3, Cloudflare R2, MinIO).
    pub fn s3(cfg: &S3StoreConfig) -> Result<Self, StorageError> {
        if cfg.endpoint.trim().is_empty() {
            return Err(StorageError::InvalidFormat(
                "S3 endpoint must not be empty".to_owned(),
            ));
        }
        if cfg.region.trim().is_empty() {
            return Err(StorageError::InvalidFormat(
                "S3 region must not be empty".to_owned(),
            ));
        }
        if cfg.bucket.trim().is_empty() {
            return Err(StorageError::InvalidFormat(
                "S3 bucket must not be empty".to_owned(),
            ));
        }
        if cfg.access_key_id.trim().is_empty() || cfg.secret_access_key.trim().is_empty() {
            return Err(StorageError::InvalidFormat(
                "S3 credentials must not be empty".to_owned(),
            ));
        }

        let endpoint_url = Url::parse(&cfg.endpoint).map_err(|err| {
            StorageError::InvalidFormat(format!("invalid S3 endpoint URL: {err}"))
        })?;
        if !cfg.allow_http && endpoint_url.scheme() == "http" {
            return Err(StorageError::InvalidFormat(
                "HTTP S3 endpoint requires allow_http = true".to_owned(),
            ));
        }

        let virtual_hosted = endpoint_url
            .host_str()
            .is_some_and(|host| host.starts_with(&format!("{}.", cfg.bucket)));

        let store = AmazonS3Builder::new()
            .with_endpoint(&cfg.endpoint)
            .with_region(&cfg.region)
            .with_bucket_name(&cfg.bucket)
            .with_access_key_id(&cfg.access_key_id)
            .with_secret_access_key(&cfg.secret_access_key)
            .with_allow_http(cfg.allow_http)
            .with_virtual_hosted_style_request(virtual_hosted)
            .build()
            .map_err(|err| StorageError::Backend(format!("failed to build S3 backend: {err}")))?;

        let base_url = Url::parse(&format!("s3://{}/", cfg.bucket)).map_err(|err| {
            StorageError::InvalidFormat(format!("invalid S3 bucket name '{}': {err}", cfg.bucket))
        })?;

        Ok(Self {
            store: Arc::new(store),
            base_url,
        })
    }

    /// Returns a cloned handle to the underlying `object_store::ObjectStore` (for DataFusion registration).
    #[must_use]
    pub fn object_store(&self) -> Arc<dyn ObjectStore> {
        Arc::clone(&self.store)
    }

    /// Returns the logical base URL of this store (e.g., `local://databuddy/` or `s3://<bucket>/`).
    #[must_use]
    pub fn base_url(&self) -> &Url {
        &self.base_url
    }

    /// Checks object existence and metadata using `HEAD`.
    pub async fn head_check(&self, key: &str) -> Result<ObjectMeta, StorageError> {
        let path = validate_storage_key(key)?;
        self.store.head(&path).await.map_err(|err| match err {
            object_store::Error::NotFound { .. } => StorageError::NotFound(key.to_owned()),
            other => StorageError::Backend(format!("head_check failed for '{key}': {other}")),
        })
    }

    /// Verifies bucket/store connectivity and credentials, optionally scoped to a prefix or key.
    pub async fn test_connection(&self, prefix_or_key: Option<&str>) -> Result<(), StorageError> {
        let Some(raw) = prefix_or_key.map(str::trim).filter(|s| !s.is_empty()) else {
            self.store
                .list_with_delimiter(None)
                .await
                .map_err(|err| StorageError::Backend(format!("connection test failed: {err}")))?;
            return Ok(());
        };

        let is_explicit_prefix = raw.ends_with('/');
        let normalized = raw.strip_suffix('/').unwrap_or(raw);
        let path = validate_storage_key(normalized)?;

        if !is_explicit_prefix {
            match self.store.head(&path).await {
                Ok(_) => return Ok(()),
                Err(object_store::Error::NotFound { .. }) => {}
                Err(err) => {
                    return Err(StorageError::Backend(format!(
                        "connection test failed for '{raw}': {err}"
                    )));
                }
            }
        }

        self.store
            .list_with_delimiter(Some(&path))
            .await
            .map_err(|err| {
                StorageError::Backend(format!("connection test failed for '{raw}': {err}"))
            })?;
        Ok(())
    }
}

#[async_trait]
impl DatasetObjectStore for ObjectStoreBackend {
    async fn put_bytes(&self, key: &str, bytes: Vec<u8>) -> Result<StoredObjectMeta, StorageError> {
        let path = validate_storage_key(key)?;
        let size_bytes = u64::try_from(bytes.len())
            .map_err(|_| StorageError::Backend("object payload size overflow".to_owned()))?;
        let sha256_checksum = hex::encode(Sha256::digest(&bytes));
        let has_row_id = if looks_like_parquet(&bytes) {
            inspect_and_validate_parquet(&bytes, bytes.len())
                .is_ok_and(|inspection| inspection.has_row_id)
        } else {
            false
        };

        self.store
            .put(&path, PutPayload::from(bytes))
            .await
            .map_err(|err| StorageError::Backend(format!("put failed for '{key}': {err}")))?;

        Ok(StoredObjectMeta {
            storage_key: key.to_owned(),
            sha256_checksum,
            size_bytes,
            has_row_id,
        })
    }

    async fn get_bytes(&self, key: &str) -> Result<Vec<u8>, StorageError> {
        let path = validate_storage_key(key)?;
        let result = self.store.get(&path).await.map_err(|err| match err {
            object_store::Error::NotFound { .. } => StorageError::NotFound(key.to_owned()),
            other => StorageError::Backend(format!("get failed for '{key}': {other}")),
        })?;

        let bytes = result
            .bytes()
            .await
            .map_err(|err| StorageError::Backend(format!("read failed for '{key}': {err}")))?;
        Ok(bytes.to_vec())
    }

    async fn delete_key(&self, key: &str) -> Result<(), StorageError> {
        let path = validate_storage_key(key)?;
        match self.store.delete(&path).await {
            Ok(()) | Err(object_store::Error::NotFound { .. }) => Ok(()),
            Err(err) => Err(StorageError::Backend(format!(
                "delete failed for '{key}': {err}"
            ))),
        }
    }
}

fn parse_static_url(raw: &str) -> Url {
    match Url::parse(raw) {
        Ok(url) => url,
        Err(_) => unreachable!("compile-time constant URL is always valid"),
    }
}
