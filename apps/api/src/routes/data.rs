use std::fmt;
use std::sync::atomic::{Ordering, compiler_fence};
use std::time::Duration;

use actix_multipart::Multipart;
use actix_web::http::header;
use actix_web::{HttpRequest, HttpResponse, web};
use db_crypto::{CryptoError, EncryptedPayload, SecretCipher, build_connection_aad, sha256_hex};
use db_dataset::ActiveSidecar;
use db_db::{
    AuditAction, DataConnectionRecord, DatasetRecord, DbError, NewDataConnection, NewDataset,
};
use db_res_err_msg::{ApiError, ApiResponse};
use db_storage::{
    DatasetObjectStore, ObjectStoreBackend, ROW_ID_COLUMN, S3StoreConfig, StorageError,
    base_parquet_key, csv_bytes_to_parquet, export_parquet_key, inspect_and_validate_parquet,
    materialize_merged_parquet, validate_storage_key,
};
use futures_util::TryStreamExt;
use serde::{Deserialize, Serialize};
use sqlx::Row;
use time::OffsetDateTime;
use url::Url;
use uuid::Uuid;

use crate::connectors::{SqlConnectorKind, SqlSnapshotConfig, snapshot_sql_table};
use crate::middleware::{AuthUser, client_ip_from_request, validate_mutating_origin};
use crate::state::AppState;

const CONNECT_RATE_LIMIT_BUCKET: &str = "connect";
const MAX_DISPLAY_NAME_LEN: usize = 128;
const MAX_MULTIPART_META_BYTES: usize = 65_536;
const PARQUET_MAGIC: &[u8; 4] = b"PAR1";

/// Dataset metadata DTO aligned 1:1 with `@databuddy/contracts` `DatasetSummary`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DatasetSummaryDto {
    pub id: Uuid,
    pub user_id: Uuid,
    pub name: String,
    pub source_type: String,
    pub storage_key: String,
    pub sha256_checksum: String,
    pub size_bytes: i64,
    pub has_row_id: bool,
    pub head_commit_version: i64,
    pub active_sidecar_count: usize,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

impl DatasetSummaryDto {
    fn from_record(record: DatasetRecord, active_sidecar_count: usize) -> Self {
        Self {
            id: record.id,
            user_id: record.user_id,
            name: record.name,
            source_type: record.source_type,
            storage_key: record.storage_key,
            sha256_checksum: record.sha256_checksum,
            size_bytes: record.size_bytes,
            has_row_id: record.has_row_id,
            head_commit_version: record.head_commit_version,
            active_sidecar_count,
            created_at: record.created_at,
        }
    }
}

/// Dataset listing response envelope.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListDatasetsResponse {
    pub datasets: Vec<DatasetSummaryDto>,
}

/// Request payload for `POST /api/v1/data/connect/s3` aligned with `@databuddy/contracts` `ConnectS3Request`.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectS3Request {
    pub name: String,
    pub endpoint: String,
    pub bucket: String,
    pub region: String,
    pub access_key_id: String,
    pub secret_access_key: String,
    pub object_key: String,
}

impl fmt::Debug for ConnectS3Request {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ConnectS3Request")
            .field("name", &self.name)
            .field("endpoint", &self.endpoint)
            .field("bucket", &self.bucket)
            .field("region", &self.region)
            .field("access_key_id", &"[REDACTED]")
            .field("secret_access_key", &"[REDACTED]")
            .field("object_key", &self.object_key)
            .finish()
    }
}

/// Request payload for `POST /api/v1/data/connect/sql` aligned with `@databuddy/contracts` `ConnectSqlRequest`.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectSqlRequest {
    pub name: String,
    pub kind: SqlConnectorKind,
    pub uri: String,
    pub table_name: String,
}

impl fmt::Debug for ConnectSqlRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ConnectSqlRequest")
            .field("name", &self.name)
            .field("kind", &self.kind)
            .field("uri", &"[REDACTED]")
            .field("table_name", &self.table_name)
            .finish()
    }
}

/// Public data connection DTO aligned 1:1 with `@databuddy/contracts` `DataConnectionSummary`.
/// Never contains plaintext or encrypted credentials.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DataConnectionSummaryDto {
    pub id: Uuid,
    pub user_id: Uuid,
    pub name: String,
    pub kind: String,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

impl From<DataConnectionRecord> for DataConnectionSummaryDto {
    fn from(record: DataConnectionRecord) -> Self {
        Self {
            id: record.id,
            user_id: record.user_id,
            name: record.name,
            kind: record.kind,
            created_at: record.created_at,
        }
    }
}

/// Response returned when creating an external S3 or SQL connection + dataset.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectDataResponse {
    pub connection: DataConnectionSummaryDto,
    pub dataset: DatasetSummaryDto,
}

/// Connection listing response envelope.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListConnectionsResponse {
    pub connections: Vec<DataConnectionSummaryDto>,
}

/// Delete dataset confirmation payload.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeleteDatasetResponse {
    pub deleted: bool,
    pub dataset_id: Uuid,
}

/// Opt-in merged Parquet export response aligned 1:1 with `@databuddy/contracts` `ExportDatasetResponse`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportDatasetResponse {
    pub dataset_id: Uuid,
    pub export_key: String,
    pub size_bytes: u64,
    pub sha256_checksum: String,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

#[derive(Serialize, Deserialize)]
struct StoredS3Credentials {
    endpoint: String,
    bucket: String,
    region: String,
    access_key_id: String,
    secret_access_key: String,
    allow_http: bool,
}

#[derive(Serialize, Deserialize)]
struct StoredSqlCredentials {
    uri: String,
    table_name: String,
}

/// RAII buffer that wipes secret plaintext bytes on drop without `unsafe`.
struct ZeroizingBytes(Vec<u8>);

impl ZeroizingBytes {
    fn as_slice(&self) -> &[u8] {
        self.0.as_slice()
    }
}

impl Drop for ZeroizingBytes {
    fn drop(&mut self) {
        self.0.fill(0);
        std::hint::black_box(self.0.as_slice());
        compiler_fence(Ordering::SeqCst);
    }
}

/// Mounts all `/api/v1/data` routes.
pub fn configure(cfg: &mut web::ServiceConfig) {
    cfg.service(
        web::scope("/data")
            .route("/upload", web::post().to(upload_dataset))
            .route("/connect/s3", web::post().to(connect_s3))
            .route("/connect/sql", web::post().to(connect_sql))
            .route("/datasets", web::get().to(list_datasets))
            .route("/datasets/{id}", web::get().to(get_dataset))
            .route("/datasets/{id}", web::delete().to(delete_dataset))
            .route("/connections", web::get().to(list_connections))
            .route("/{id}/export", web::post().to(export_dataset))
            .route(
                "/{id}/export/{export_id}",
                web::get().to(download_exported_dataset),
            ),
    );
}

/// Sanitizes an untrusted display name or client filename: keeps basename only, strips traversal,
/// path separators, and control characters, and falls back to `"dataset"`.
#[must_use]
pub fn sanitize_display_name(raw: &str) -> String {
    let basename = raw
        .rsplit(['/', '\\'])
        .find(|segment| !segment.trim().is_empty())
        .unwrap_or("");

    let cleaned: String = basename
        .chars()
        .filter(|ch| !ch.is_control() && *ch != '\0')
        .collect();
    let without_traversal = cleaned.replace("..", "");
    let trimmed = without_traversal.trim().trim_start_matches('.').trim();

    if trimmed.is_empty() {
        return "dataset".to_owned();
    }

    trimmed.chars().take(MAX_DISPLAY_NAME_LEN).collect()
}

/// Loads raw base Parquet bytes for a dataset owned by `user_id`.
///
/// For `external_s3` datasets, decrypts the stored S3 credentials using per-connection AAD,
/// re-validates SSRF policy, and fetches the external object read-only.
pub async fn load_dataset_base_parquet(
    state: &AppState,
    user_id: Uuid,
    dataset: &DatasetRecord,
) -> Result<Vec<u8>, ApiError> {
    if dataset.source_type != "external_s3" {
        return state
            .storage
            .get_bytes(&dataset.storage_key)
            .await
            .map_err(|err| match err {
                StorageError::NotFound(_) => ApiError::not_found("Dataset object not found."),
                other => {
                    tracing::error!(
                        error = %other,
                        dataset_id = %dataset.id,
                        "failed to read base dataset parquet from storage"
                    );
                    ApiError::internal()
                }
            });
    }

    let conn_id_row = sqlx::query(
        "SELECT connection_id FROM datasets WHERE id = ?1 AND user_id = ?2",
    )
    .bind(dataset.id.to_string())
    .bind(user_id.to_string())
    .fetch_optional(state.db.pool())
    .await
    .map_err(|err| {
        tracing::error!(error = %err, dataset_id = %dataset.id, "failed to load dataset connection_id");
        ApiError::internal()
    })?;

    let Some(row) = conn_id_row else {
        return Err(ApiError::not_found("Requested dataset was not found."));
    };

    let conn_id_str: Option<String> = row.try_get("connection_id").map_err(|err| {
        tracing::error!(error = %err, dataset_id = %dataset.id, "failed to decode dataset connection_id");
        ApiError::internal()
    })?;
    let Some(conn_id_str) = conn_id_str else {
        return Err(ApiError::unprocessable(
            "External S3 dataset is missing its associated connection credentials.",
        ));
    };
    let conn_id = Uuid::parse_str(&conn_id_str).map_err(|_| ApiError::internal())?;

    let conn = state
        .db
        .get_connection(user_id, conn_id)
        .await
        .map_err(|err| match err {
            DbError::NotFound => ApiError::not_found("Associated data connection was not found."),
            other => {
                tracing::error!(error = %other, connection_id = %conn_id, "failed to load connection");
                ApiError::internal()
            }
        })?;

    let nonce: [u8; 12] = conn.encrypted_nonce.try_into().map_err(|_| {
        tracing::error!(connection_id = %conn_id, "corrupt stored encryption nonce length");
        ApiError::internal()
    })?;
    let payload = EncryptedPayload {
        nonce,
        ciphertext: conn.encrypted_credentials,
    };
    let aad = build_connection_aad(user_id, conn_id);
    let decrypted = state
        .cipher
        .decrypt_zeroizing(&payload, &aad)
        .map_err(|err| {
            tracing::error!(error = %err, connection_id = %conn_id, "failed to decrypt S3 connection credentials");
            ApiError::internal()
        })?;

    let creds: StoredS3Credentials = serde_json::from_slice(&decrypted).map_err(|err| {
        tracing::error!(error = %err, connection_id = %conn_id, "failed to deserialize S3 credentials");
        ApiError::internal()
    })?;

    validate_s3_endpoint(&creds.endpoint, &state.ssrf)?;

    let s3_cfg = S3StoreConfig {
        endpoint: creds.endpoint,
        region: creds.region,
        bucket: creds.bucket,
        access_key_id: creds.access_key_id,
        secret_access_key: creds.secret_access_key,
        allow_http: creds.allow_http && state.config.allow_private_endpoints,
    };
    let external_store = ObjectStoreBackend::s3(&s3_cfg).map_err(|err| {
        tracing::warn!(error = %err, connection_id = %conn_id, "failed to initialize external S3 store");
        ApiError::unprocessable("Unable to initialize external S3 storage client.")
    })?;

    let timeout = Duration::from_millis(state.config.sql_snapshot_timeout_ms);
    tokio::time::timeout(timeout, external_store.get_bytes(&dataset.storage_key))
        .await
        .map_err(|_| ApiError::unprocessable("External S3 read timed out."))?
        .map_err(|err| match err {
            StorageError::NotFound(_) => {
                ApiError::not_found("External S3 object was not found.")
            }
            other => {
                tracing::warn!(error = %other, dataset_id = %dataset.id, "failed to read external S3 parquet");
                ApiError::unprocessable("Unable to read dataset from external S3 bucket.")
            }
        })
}

/// Parses a dataset UUID path parameter or returns `400 BAD_REQUEST`.
pub(crate) fn parse_dataset_uuid(raw: &str) -> Result<Uuid, ApiError> {
    parse_uuid_param(raw, "dataset ID")
}

/// Loads a dataset record strictly owned by `user_id`, its base Parquet bytes (including
/// AAD-decrypted `external_s3`), and all active cleaning sidecar overlays.
pub(crate) async fn load_owned_dataset_and_sidecars(
    state: &AppState,
    user_id: Uuid,
    dataset_id: Uuid,
) -> Result<(DatasetRecord, Vec<u8>, Vec<ActiveSidecar>), ApiError> {
    let dataset = state
        .db
        .get_dataset(user_id, dataset_id)
        .await
        .map_err(|err| match err {
            DbError::NotFound => ApiError::not_found("Requested dataset was not found."),
            other => {
                tracing::error!(error = %other, dataset_id = %dataset_id, "failed to load dataset");
                ApiError::internal()
            }
        })?;

    if dataset.user_id != user_id {
        return Err(ApiError::not_found("Requested dataset was not found."));
    }

    let base_bytes = load_dataset_base_parquet(state, user_id, &dataset).await?;
    let sidecars = load_active_sidecars(state, user_id, dataset_id).await?;

    Ok((dataset, base_bytes, sidecars))
}

/// Loads all active cleaning sidecar overlays for `dataset_id` owned by `user_id`.
pub async fn load_active_sidecars(
    state: &AppState,
    user_id: Uuid,
    dataset_id: Uuid,
) -> Result<Vec<ActiveSidecar>, ApiError> {
    let sidecars = state
        .db
        .list_active_sidecars(user_id, dataset_id)
        .await
        .map_err(|err| match err {
            DbError::NotFound => ApiError::not_found("Requested dataset was not found."),
            other => {
                tracing::error!(error = %other, dataset_id = %dataset_id, "failed to list active sidecars");
                ApiError::internal()
            }
        })?;

    let mut inputs = Vec::with_capacity(sidecars.len());
    let max_bytes = state.config.max_upload_bytes;

    for sidecar in sidecars {
        let parquet_bytes = state
            .storage
            .get_bytes(&sidecar.storage_key)
            .await
            .map_err(|err| {
                tracing::error!(
                    error = %err,
                    sidecar_id = %sidecar.id,
                    "failed to read sidecar parquet from storage"
                );
                ApiError::internal()
            })?;

        let inspection =
            inspect_and_validate_parquet(&parquet_bytes, max_bytes).map_err(|err| {
                tracing::error!(
                    error = %err,
                    sidecar_id = %sidecar.id,
                    "stored sidecar parquet failed validation"
                );
                ApiError::internal()
            })?;

        let preferred_clean = format!("{}_clean", sidecar.column_name);
        let clean_column = if inspection.column_names.contains(&preferred_clean) {
            preferred_clean
        } else {
            inspection
                .column_names
                .into_iter()
                .find(|name| name != ROW_ID_COLUMN)
                .ok_or_else(ApiError::internal)?
        };

        inputs.push(ActiveSidecar {
            original_column: sidecar.column_name,
            clean_column,
            parquet_bytes,
        });
    }

    Ok(inputs)
}

async fn upload_dataset(
    req: HttpRequest,
    auth: AuthUser,
    state: web::Data<AppState>,
    mut payload: Multipart,
) -> Result<ApiResponse<DatasetSummaryDto>, ApiError> {
    validate_mutating_origin(&req, &state.config)?;

    let max_upload_bytes = state.config.max_upload_bytes;
    let mut explicit_name: Option<String> = None;
    let mut original_filename: Option<String> = None;
    let mut file_bytes: Option<Vec<u8>> = None;
    let mut total_meta_bytes: usize = 0;

    while let Some(mut field) = payload
        .try_next()
        .await
        .map_err(|_| ApiError::bad_request("Malformed multipart upload payload."))?
    {
        let field_name = field
            .content_disposition()
            .and_then(|cd| cd.get_name())
            .unwrap_or("")
            .to_owned();

        if field_name == "file" {
            if file_bytes.is_some() {
                return Err(ApiError::bad_request(
                    "Only a single file part is supported per upload.",
                ));
            }
            if let Some(filename) = field.content_disposition().and_then(|cd| cd.get_filename()) {
                original_filename = Some(filename.to_owned());
            }

            let mut buf = Vec::new();
            while let Some(chunk) = field
                .try_next()
                .await
                .map_err(|_| ApiError::bad_request("Malformed file stream in multipart upload."))?
            {
                if buf.len().saturating_add(chunk.len()) > max_upload_bytes {
                    return Err(ApiError::payload_too_large(
                        "Uploaded file exceeds the maximum allowed size.",
                    ));
                }
                buf.extend_from_slice(&chunk);
            }
            file_bytes = Some(buf);
        } else if field_name == "name" {
            let mut buf = Vec::new();
            while let Some(chunk) = field
                .try_next()
                .await
                .map_err(|_| ApiError::bad_request("Malformed name field in multipart upload."))?
            {
                total_meta_bytes = total_meta_bytes.saturating_add(chunk.len());
                if total_meta_bytes > MAX_MULTIPART_META_BYTES {
                    return Err(ApiError::payload_too_large(
                        "Multipart form metadata exceeds maximum allowed size.",
                    ));
                }
                buf.extend_from_slice(&chunk);
            }
            let raw_name = std::str::from_utf8(&buf)
                .map_err(|_| ApiError::bad_request("Dataset name must be valid UTF-8."))?;
            if !raw_name.trim().is_empty() {
                explicit_name = Some(raw_name.to_owned());
            }
        } else {
            while let Some(chunk) = field
                .try_next()
                .await
                .map_err(|_| ApiError::bad_request("Malformed multipart form field."))?
            {
                total_meta_bytes = total_meta_bytes.saturating_add(chunk.len());
                if total_meta_bytes > MAX_MULTIPART_META_BYTES {
                    return Err(ApiError::payload_too_large(
                        "Multipart form metadata exceeds maximum allowed size.",
                    ));
                }
            }
        }
    }

    let raw_bytes = file_bytes
        .filter(|bytes| !bytes.is_empty())
        .ok_or_else(|| ApiError::bad_request("A non-empty `file` part is required."))?;

    let display_name = explicit_name
        .as_deref()
        .or(original_filename.as_deref())
        .map_or_else(|| "dataset".to_owned(), sanitize_display_name);

    let filename_lower = original_filename
        .as_deref()
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    let is_parquet_upload = filename_lower.ends_with(".parquet")
        || filename_lower.ends_with(".pq")
        || (!filename_lower.ends_with(".csv")
            && raw_bytes.len() >= PARQUET_MAGIC.len()
            && &raw_bytes[..PARQUET_MAGIC.len()] == PARQUET_MAGIC);

    let (source_type, parquet_bytes, has_row_id) = tokio::task::spawn_blocking(move || {
        if is_parquet_upload {
            let inspection = inspect_and_validate_parquet(&raw_bytes, max_upload_bytes)?;
            Ok::<_, StorageError>(("upload_parquet", raw_bytes, inspection.has_row_id))
        } else {
            let converted = csv_bytes_to_parquet(&raw_bytes, max_upload_bytes)?;
            let inspection = inspect_and_validate_parquet(&converted, max_upload_bytes)?;
            Ok::<_, StorageError>(("upload_csv", converted, inspection.has_row_id))
        }
    })
    .await
    .map_err(|err| {
        tracing::error!(error = %err, "dataset upload processing task failed");
        ApiError::internal()
    })?
    .map_err(map_storage_upload_error)?;

    let dataset_id = Uuid::new_v4();
    let storage_key = base_parquet_key(auth.id, dataset_id);
    let stored_meta = state
        .storage
        .put_bytes(&storage_key, parquet_bytes)
        .await
        .map_err(|err| {
            tracing::error!(error = %err, dataset_id = %dataset_id, "failed to persist uploaded dataset");
            ApiError::internal()
        })?;

    let size_bytes = i64::try_from(stored_meta.size_bytes).map_err(|_| ApiError::internal())?;
    let record = match state
        .db
        .create_dataset(NewDataset {
            id: dataset_id,
            user_id: auth.id,
            connection_id: None,
            name: display_name,
            source_type: source_type.to_owned(),
            storage_key: stored_meta.storage_key.clone(),
            sha256_checksum: stored_meta.sha256_checksum.clone(),
            size_bytes,
            has_row_id,
        })
        .await
    {
        Ok(record) => record,
        Err(err) => {
            let _ = state.storage.delete_key(&storage_key).await;
            tracing::error!(error = %err, dataset_id = %dataset_id, "failed to save uploaded dataset metadata");
            return Err(ApiError::internal());
        }
    };

    let audit_meta = serde_json::json!({
        "sourceType": source_type,
        "sizeBytes": stored_meta.size_bytes,
        "hasRowId": has_row_id,
    })
    .to_string();

    if let Err(err) = state
        .db
        .append_audit_log(
            Some(auth.id),
            AuditAction::DataUpload,
            Some(&dataset_id.to_string()),
            &audit_meta,
        )
        .await
    {
        tracing::error!(error = %err, dataset_id = %dataset_id, "failed to append DATA_UPLOAD audit log");
        return Err(ApiError::internal());
    }

    Ok(ApiResponse::created(DatasetSummaryDto::from_record(
        record, 0,
    )))
}

async fn connect_s3(
    req: HttpRequest,
    auth: AuthUser,
    state: web::Data<AppState>,
    body: web::Json<ConnectS3Request>,
) -> Result<ApiResponse<ConnectDataResponse>, ApiError> {
    validate_mutating_origin(&req, &state.config)?;

    let client_ip = client_ip_from_request(&req);
    state
        .rate_limiter
        .check_default(CONNECT_RATE_LIMIT_BUCKET, &client_ip)?;

    let display_name = sanitize_display_name(&body.name);
    let endpoint = body.endpoint.trim();
    let bucket = body.bucket.trim();
    let region = body.region.trim();
    let object_key = body.object_key.trim();

    if endpoint.is_empty()
        || bucket.is_empty()
        || region.is_empty()
        || body.access_key_id.trim().is_empty()
        || body.secret_access_key.trim().is_empty()
        || object_key.is_empty()
    {
        return Err(ApiError::bad_request(
            "S3 endpoint, bucket, region, credentials, and objectKey are all required.",
        ));
    }

    // Strict SSRF validation BEFORE any network socket is opened.
    let parsed_endpoint = validate_s3_endpoint(endpoint, &state.ssrf)?;

    validate_storage_key(object_key).map_err(|_| {
        ApiError::bad_request("S3 objectKey contains invalid characters or path traversal.")
    })?;

    let allow_http = parsed_endpoint.scheme() == "http" && state.config.allow_private_endpoints;
    if parsed_endpoint.scheme() == "http" && !allow_http {
        return Err(ApiError::forbidden(
            "Plaintext HTTP S3 endpoints are disabled by security policy.",
        ));
    }

    let s3_cfg = S3StoreConfig {
        endpoint: endpoint.to_owned(),
        region: region.to_owned(),
        bucket: bucket.to_owned(),
        access_key_id: body.access_key_id.clone(),
        secret_access_key: body.secret_access_key.clone(),
        allow_http,
    };

    let external_store = ObjectStoreBackend::s3(&s3_cfg).map_err(|err| {
        tracing::warn!(error = %err, "invalid S3 connector configuration");
        ApiError::bad_request("Invalid S3 connector configuration.")
    })?;

    let timeout = Duration::from_millis(state.config.sql_snapshot_timeout_ms);
    tokio::time::timeout(timeout, external_store.test_connection(Some(object_key)))
        .await
        .map_err(|_| ApiError::unprocessable("S3 connection test timed out."))?
        .map_err(|err| {
            tracing::warn!(error = %err, "S3 connection test failed");
            ApiError::unprocessable("Unable to connect to the target S3 bucket or object.")
        })?;

    let head_meta = tokio::time::timeout(timeout, external_store.head_check(object_key))
        .await
        .map_err(|_| ApiError::unprocessable("S3 object inspection timed out."))?
        .map_err(|err| match err {
            StorageError::NotFound(_) => {
                ApiError::not_found("Target Parquet object was not found in the S3 bucket.")
            }
            other => {
                tracing::warn!(error = %other, "S3 head_check failed");
                ApiError::unprocessable("Unable to inspect the target S3 object.")
            }
        })?;

    let max_bytes_u64 = u64::try_from(state.config.max_upload_bytes).unwrap_or(u64::MAX);
    if head_meta.size > max_bytes_u64 {
        return Err(ApiError::payload_too_large(
            "Target S3 Parquet object exceeds the maximum allowed size.",
        ));
    }

    let object_bytes = tokio::time::timeout(timeout, external_store.get_bytes(object_key))
        .await
        .map_err(|_| ApiError::unprocessable("S3 object read timed out."))?
        .map_err(|err| match err {
            StorageError::NotFound(_) => {
                ApiError::not_found("Target Parquet object was not found in the S3 bucket.")
            }
            other => {
                tracing::warn!(error = %other, "S3 get_bytes failed");
                ApiError::unprocessable("Unable to read the target Parquet object from S3.")
            }
        })?;

    let max_upload_bytes = state.config.max_upload_bytes;
    let (sha256_checksum, size_bytes_u64, has_row_id) = tokio::task::spawn_blocking(move || {
        let inspection = inspect_and_validate_parquet(&object_bytes, max_upload_bytes)?;
        let checksum = sha256_hex(&object_bytes);
        let size = u64::try_from(object_bytes.len())
            .map_err(|_| StorageError::Backend("object size overflow".to_owned()))?;
        Ok::<_, StorageError>((checksum, size, inspection.has_row_id))
    })
    .await
    .map_err(|err| {
        tracing::error!(error = %err, "S3 Parquet validation task failed");
        ApiError::internal()
    })?
    .map_err(map_storage_upload_error)?;

    let connection_id = Uuid::new_v4();
    let dataset_id = Uuid::new_v4();

    let creds_payload = StoredS3Credentials {
        endpoint: endpoint.to_owned(),
        bucket: bucket.to_owned(),
        region: region.to_owned(),
        access_key_id: body.access_key_id.clone(),
        secret_access_key: body.secret_access_key.clone(),
        allow_http,
    };
    let encrypted = encrypt_json_secret(&state, auth.id, connection_id, &creds_payload)?;

    let conn_record = state
        .db
        .create_connection(NewDataConnection {
            id: connection_id,
            user_id: auth.id,
            name: display_name.clone(),
            kind: "s3".to_owned(),
            encrypted_nonce: encrypted.nonce.to_vec(),
            encrypted_credentials: encrypted.ciphertext,
        })
        .await
        .map_err(|err| {
            tracing::error!(error = %err, user_id = %auth.id, "failed to store S3 connection");
            ApiError::internal()
        })?;

    let size_bytes = i64::try_from(size_bytes_u64).map_err(|_| ApiError::internal())?;
    let ds_record = match state
        .db
        .create_dataset(NewDataset {
            id: dataset_id,
            user_id: auth.id,
            connection_id: Some(connection_id),
            name: display_name,
            source_type: "external_s3".to_owned(),
            storage_key: object_key.to_owned(),
            sha256_checksum,
            size_bytes,
            has_row_id,
        })
        .await
    {
        Ok(record) => record,
        Err(err) => {
            let _ = state.db.delete_connection(auth.id, connection_id).await;
            tracing::error!(error = %err, dataset_id = %dataset_id, "failed to store external S3 dataset");
            return Err(ApiError::internal());
        }
    };

    let audit_meta = serde_json::json!({
        "kind": "s3",
        "datasetId": dataset_id,
        "hasRowId": has_row_id,
    })
    .to_string();

    if let Err(err) = state
        .db
        .append_audit_log(
            Some(auth.id),
            AuditAction::DataConnect,
            Some(&connection_id.to_string()),
            &audit_meta,
        )
        .await
    {
        tracing::error!(error = %err, connection_id = %connection_id, "failed to append DATA_CONNECT audit log");
        return Err(ApiError::internal());
    }

    Ok(ApiResponse::created(ConnectDataResponse {
        connection: conn_record.into(),
        dataset: DatasetSummaryDto::from_record(ds_record, 0),
    }))
}

async fn connect_sql(
    req: HttpRequest,
    auth: AuthUser,
    state: web::Data<AppState>,
    body: web::Json<ConnectSqlRequest>,
) -> Result<ApiResponse<ConnectDataResponse>, ApiError> {
    validate_mutating_origin(&req, &state.config)?;

    let client_ip = client_ip_from_request(&req);
    state
        .rate_limiter
        .check_default(CONNECT_RATE_LIMIT_BUCKET, &client_ip)?;

    let display_name = sanitize_display_name(&body.name);
    let snapshot_cfg = SqlSnapshotConfig {
        max_rows: state.config.sql_snapshot_max_rows,
        timeout_ms: state.config.sql_snapshot_timeout_ms,
        max_bytes: state.config.max_upload_bytes,
    };

    let snapshot = snapshot_sql_table(
        body.kind,
        &body.uri,
        &body.table_name,
        &state.ssrf,
        snapshot_cfg,
    )
    .await?;

    let connection_id = Uuid::new_v4();
    let dataset_id = Uuid::new_v4();
    let storage_key = base_parquet_key(auth.id, dataset_id);

    let stored_meta = state
        .storage
        .put_bytes(&storage_key, snapshot.parquet_bytes)
        .await
        .map_err(|err| {
            tracing::error!(error = %err, dataset_id = %dataset_id, "failed to store SQL snapshot parquet");
            ApiError::internal()
        })?;

    let creds_payload = StoredSqlCredentials {
        uri: body.uri.clone(),
        table_name: body.table_name.clone(),
    };
    let encrypted = encrypt_json_secret(&state, auth.id, connection_id, &creds_payload)?;

    let conn_record = match state
        .db
        .create_connection(NewDataConnection {
            id: connection_id,
            user_id: auth.id,
            name: display_name.clone(),
            kind: body.kind.as_str().to_owned(),
            encrypted_nonce: encrypted.nonce.to_vec(),
            encrypted_credentials: encrypted.ciphertext,
        })
        .await
    {
        Ok(record) => record,
        Err(err) => {
            let _ = state.storage.delete_key(&storage_key).await;
            tracing::error!(error = %err, user_id = %auth.id, "failed to store SQL connection");
            return Err(ApiError::internal());
        }
    };

    let size_bytes = i64::try_from(stored_meta.size_bytes).map_err(|_| ApiError::internal())?;
    let ds_record = match state
        .db
        .create_dataset(NewDataset {
            id: dataset_id,
            user_id: auth.id,
            connection_id: Some(connection_id),
            name: display_name,
            source_type: "external_sql".to_owned(),
            storage_key: stored_meta.storage_key,
            sha256_checksum: stored_meta.sha256_checksum,
            size_bytes,
            has_row_id: stored_meta.has_row_id,
        })
        .await
    {
        Ok(record) => record,
        Err(err) => {
            let _ = state.storage.delete_key(&storage_key).await;
            let _ = state.db.delete_connection(auth.id, connection_id).await;
            tracing::error!(error = %err, dataset_id = %dataset_id, "failed to store SQL snapshot dataset");
            return Err(ApiError::internal());
        }
    };

    let audit_meta = serde_json::json!({
        "kind": body.kind.as_str(),
        "datasetId": dataset_id,
        "rowCount": snapshot.row_count,
    })
    .to_string();

    if let Err(err) = state
        .db
        .append_audit_log(
            Some(auth.id),
            AuditAction::DataConnect,
            Some(&connection_id.to_string()),
            &audit_meta,
        )
        .await
    {
        tracing::error!(error = %err, connection_id = %connection_id, "failed to append DATA_CONNECT audit log");
        return Err(ApiError::internal());
    }

    Ok(ApiResponse::created(ConnectDataResponse {
        connection: conn_record.into(),
        dataset: DatasetSummaryDto::from_record(ds_record, 0),
    }))
}

async fn list_datasets(
    auth: AuthUser,
    state: web::Data<AppState>,
) -> Result<ApiResponse<ListDatasetsResponse>, ApiError> {
    let records = state.db.list_datasets(auth.id).await.map_err(|err| {
        tracing::error!(error = %err, user_id = %auth.id, "failed to list datasets");
        ApiError::internal()
    })?;

    let mut datasets = Vec::with_capacity(records.len());
    for record in records {
        let active_sidecars = state
            .db
            .list_active_sidecars(auth.id, record.id)
            .await
            .map_err(|err| {
                tracing::error!(error = %err, dataset_id = %record.id, "failed to count active sidecars");
                ApiError::internal()
            })?;
        datasets.push(DatasetSummaryDto::from_record(
            record,
            active_sidecars.len(),
        ));
    }

    Ok(ApiResponse::ok(ListDatasetsResponse { datasets }))
}

async fn get_dataset(
    auth: AuthUser,
    path: web::Path<String>,
    state: web::Data<AppState>,
) -> Result<ApiResponse<DatasetSummaryDto>, ApiError> {
    let dataset_id = parse_uuid_param(&path, "dataset ID")?;
    let record = state
        .db
        .get_dataset(auth.id, dataset_id)
        .await
        .map_err(|err| match err {
            DbError::NotFound => ApiError::not_found("Requested dataset was not found."),
            other => {
                tracing::error!(error = %other, dataset_id = %dataset_id, "failed to get dataset");
                ApiError::internal()
            }
        })?;

    let active_sidecars = state
        .db
        .list_active_sidecars(auth.id, dataset_id)
        .await
        .map_err(|err| {
            tracing::error!(error = %err, dataset_id = %dataset_id, "failed to count active sidecars");
            ApiError::internal()
        })?;

    Ok(ApiResponse::ok(DatasetSummaryDto::from_record(
        record,
        active_sidecars.len(),
    )))
}

async fn list_connections(
    auth: AuthUser,
    state: web::Data<AppState>,
) -> Result<ApiResponse<ListConnectionsResponse>, ApiError> {
    let records = state.db.list_connections(auth.id).await.map_err(|err| {
        tracing::error!(error = %err, user_id = %auth.id, "failed to list data connections");
        ApiError::internal()
    })?;

    let connections = records
        .into_iter()
        .map(DataConnectionSummaryDto::from)
        .collect();
    Ok(ApiResponse::ok(ListConnectionsResponse { connections }))
}

async fn delete_dataset(
    req: HttpRequest,
    auth: AuthUser,
    path: web::Path<String>,
    state: web::Data<AppState>,
) -> Result<ApiResponse<DeleteDatasetResponse>, ApiError> {
    validate_mutating_origin(&req, &state.config)?;

    let dataset_id = parse_uuid_param(&path, "dataset ID")?;
    let dataset = state
        .db
        .get_dataset(auth.id, dataset_id)
        .await
        .map_err(|err| match err {
            DbError::NotFound => ApiError::not_found("Requested dataset was not found."),
            other => {
                tracing::error!(error = %other, dataset_id = %dataset_id, "failed to load dataset for delete");
                ApiError::internal()
            }
        })?;

    let sidecars = state
        .db
        .list_sidecars(auth.id, dataset_id)
        .await
        .map_err(|err| {
            tracing::error!(error = %err, dataset_id = %dataset_id, "failed to list sidecars for delete");
            ApiError::internal()
        })?;

    for sidecar in &sidecars {
        state
            .storage
            .delete_key(&sidecar.storage_key)
            .await
            .map_err(|err| {
                tracing::error!(
                    error = %err,
                    sidecar_id = %sidecar.id,
                    "failed to delete sidecar object from storage"
                );
                ApiError::internal()
            })?;
    }

    if dataset.source_type != "external_s3" {
        state
            .storage
            .delete_key(&dataset.storage_key)
            .await
            .map_err(|err| {
                tracing::error!(
                    error = %err,
                    dataset_id = %dataset_id,
                    "failed to delete base dataset object from storage"
                );
                ApiError::internal()
            })?;
    }

    state
        .db
        .delete_dataset(auth.id, dataset_id)
        .await
        .map_err(|err| match err {
            DbError::NotFound => ApiError::not_found("Requested dataset was not found."),
            other => {
                tracing::error!(error = %other, dataset_id = %dataset_id, "failed to delete dataset row");
                ApiError::internal()
            }
        })?;

    let audit_meta = serde_json::json!({
        "sourceType": dataset.source_type,
        "deletedSidecars": sidecars.len(),
    })
    .to_string();

    if let Err(err) = state
        .db
        .append_audit_log(
            Some(auth.id),
            AuditAction::DataDelete,
            Some(&dataset_id.to_string()),
            &audit_meta,
        )
        .await
    {
        tracing::error!(error = %err, dataset_id = %dataset_id, "failed to append DATA_DELETE audit log");
        return Err(ApiError::internal());
    }

    Ok(ApiResponse::ok(DeleteDatasetResponse {
        deleted: true,
        dataset_id,
    }))
}

async fn export_dataset(
    req: HttpRequest,
    auth: AuthUser,
    path: web::Path<String>,
    state: web::Data<AppState>,
) -> Result<ApiResponse<ExportDatasetResponse>, ApiError> {
    validate_mutating_origin(&req, &state.config)?;

    let dataset_id = parse_uuid_param(&path, "dataset ID")?;
    let dataset = state
        .db
        .get_dataset(auth.id, dataset_id)
        .await
        .map_err(|err| match err {
            DbError::NotFound => ApiError::not_found("Requested dataset was not found."),
            other => {
                tracing::error!(error = %other, dataset_id = %dataset_id, "failed to load dataset for export");
                ApiError::internal()
            }
        })?;

    let base_bytes = load_dataset_base_parquet(&state, auth.id, &dataset).await?;
    let sidecar_inputs = load_active_sidecars(&state, auth.id, dataset_id).await?;
    let sidecar_count = sidecar_inputs.len();

    let merged_bytes = tokio::task::spawn_blocking(move || {
        materialize_merged_parquet(&base_bytes, &sidecar_inputs)
    })
    .await
    .map_err(|err| {
        tracing::error!(error = %err, dataset_id = %dataset_id, "merged parquet export task failed");
        ApiError::internal()
    })?
    .map_err(|err| match err {
        StorageError::PayloadTooLarge { .. } => {
            ApiError::payload_too_large("Merged Parquet export exceeds maximum allowed size.")
        }
        StorageError::InvalidFormat(msg) => {
            tracing::warn!(error = %msg, dataset_id = %dataset_id, "merged parquet export invalid format");
            ApiError::unprocessable("Unable to materialize merged Parquet export.")
        }
        other => {
            tracing::error!(error = %other, dataset_id = %dataset_id, "merged parquet export failed");
            ApiError::internal()
        }
    })?;

    let export_id = Uuid::new_v4();
    let export_key = export_parquet_key(auth.id, dataset_id, export_id);
    let stored_meta = state
        .storage
        .put_bytes(&export_key, merged_bytes)
        .await
        .map_err(|err| {
            tracing::error!(error = %err, dataset_id = %dataset_id, "failed to write exported parquet");
            ApiError::internal()
        })?;

    let created_at = OffsetDateTime::now_utc();
    let audit_meta = serde_json::json!({
        "exportId": export_id,
        "exportKey": stored_meta.storage_key,
        "sizeBytes": stored_meta.size_bytes,
        "sidecarCount": sidecar_count,
    })
    .to_string();

    if let Err(err) = state
        .db
        .append_audit_log(
            Some(auth.id),
            AuditAction::DataExport,
            Some(&dataset_id.to_string()),
            &audit_meta,
        )
        .await
    {
        tracing::error!(error = %err, dataset_id = %dataset_id, "failed to append DATA_EXPORT audit log");
        return Err(ApiError::internal());
    }

    Ok(ApiResponse::created(ExportDatasetResponse {
        dataset_id,
        export_key: stored_meta.storage_key,
        size_bytes: stored_meta.size_bytes,
        sha256_checksum: stored_meta.sha256_checksum,
        created_at,
    }))
}

async fn download_exported_dataset(
    auth: AuthUser,
    path: web::Path<(String, String)>,
    state: web::Data<AppState>,
) -> Result<HttpResponse, ApiError> {
    let (raw_dataset_id, raw_export_id) = path.into_inner();
    let dataset_id = parse_uuid_param(&raw_dataset_id, "dataset ID")?;
    let export_id = parse_uuid_param(&raw_export_id, "export ID")?;

    let _ = state
        .db
        .get_dataset(auth.id, dataset_id)
        .await
        .map_err(|err| match err {
            DbError::NotFound => ApiError::not_found("Requested dataset was not found."),
            other => {
                tracing::error!(error = %other, dataset_id = %dataset_id, "failed to verify dataset ownership for export download");
                ApiError::internal()
            }
        })?;

    let export_key = export_parquet_key(auth.id, dataset_id, export_id);
    let bytes = state
        .storage
        .get_bytes(&export_key)
        .await
        .map_err(|err| match err {
            StorageError::NotFound(_) => ApiError::not_found("Requested export was not found."),
            other => {
                tracing::error!(error = %other, export_key = %export_key, "failed to download exported parquet");
                ApiError::internal()
            }
        })?;

    let disposition = format!(r#"attachment; filename="{dataset_id}-{export_id}.parquet""#);
    Ok(HttpResponse::Ok()
        .insert_header((header::CONTENT_TYPE, "application/octet-stream"))
        .insert_header((header::CONTENT_DISPOSITION, disposition))
        .body(bytes))
}

fn validate_s3_endpoint(endpoint: &str, ssrf: &db_crypto::SsrfValidator) -> Result<Url, ApiError> {
    let parsed =
        Url::parse(endpoint).map_err(|_| ApiError::bad_request("Invalid S3 endpoint URL."))?;
    if parsed.scheme() != "http" && parsed.scheme() != "https" {
        return Err(ApiError::bad_request(
            "S3 endpoint must use http or https scheme.",
        ));
    }

    ssrf.validate_url(endpoint).map_err(|err| match err {
        CryptoError::SsrfBlocked(_) => {
            ApiError::forbidden("Target endpoint is blocked by security policy.")
        }
        _ => ApiError::bad_request("Invalid S3 endpoint URL."),
    })?;

    Ok(parsed)
}

fn encrypt_json_secret<T: Serialize>(
    state: &AppState,
    user_id: Uuid,
    connection_id: Uuid,
    secret: &T,
) -> Result<EncryptedPayload, ApiError> {
    let plaintext = ZeroizingBytes(serde_json::to_vec(secret).map_err(|err| {
        tracing::error!(error = %err, "failed to serialize connection credentials");
        ApiError::internal()
    })?);
    let aad = build_connection_aad(user_id, connection_id);
    state
        .cipher
        .encrypt(plaintext.as_slice(), &aad)
        .map_err(|err| {
            tracing::error!(error = %err, "failed to encrypt connection credentials");
            ApiError::internal()
        })
}

fn parse_uuid_param(raw: &str, label: &str) -> Result<Uuid, ApiError> {
    Uuid::parse_str(raw.trim()).map_err(|_| ApiError::bad_request(format!("Invalid {label}.")))
}

fn map_storage_upload_error(err: StorageError) -> ApiError {
    match err {
        StorageError::PayloadTooLarge { .. } => {
            ApiError::payload_too_large("Uploaded file exceeds the maximum allowed size.")
        }
        StorageError::InvalidFormat(msg) => {
            ApiError::unprocessable(format!("Invalid dataset file: {msg}"))
        }
        StorageError::NotFound(_) => ApiError::not_found("Requested dataset object was not found."),
        StorageError::Backend(msg) => {
            tracing::error!(error = %msg, "storage backend error during upload");
            ApiError::internal()
        }
    }
}
