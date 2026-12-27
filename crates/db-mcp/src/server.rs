use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use db_crypto::JwtService;
use db_data_ops::{CleaningPreview, DataOpsEngine, DataOpsError};
use db_dataset::ActiveSidecar;
use db_db::{
    AuditAction, CleaningSidecarRecord, Database, DatasetRecord, DbError, NewCleaningSidecar,
};
use db_stats::{DataFusionStatsEngine, StatsError};
use db_storage::{
    DatasetObjectStore, ObjectStoreBackend, ROW_ID_COLUMN, inspect_and_validate_parquet,
    sidecar_parquet_key,
};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::catalog::{
    MCP_PROTOCOL_VERSION, MCP_SERVER_NAME, MCP_SERVER_VERSION, cap_mcp_output,
    parse_cleaning_operation, tool_definitions,
};
use crate::{McpError, validate_tool_name};

const JSONRPC_VERSION: &str = "2.0";
const JSONRPC_PARSE_ERROR: i64 = -32700;
const JSONRPC_INVALID_REQUEST: i64 = -32600;
const JSONRPC_METHOD_NOT_FOUND: i64 = -32601;
const JSONRPC_INVALID_PARAMS: i64 = -32602;

const DEFAULT_TOP_N: usize = 10;
const MAX_TOP_N: usize = 50;
const DEFAULT_Z_THRESHOLD: f64 = 3.0;
const DEFAULT_SIDECAR_MAX_BYTES: usize = 52_428_800;

/// Heap-allocated `Send` future alias used by [`McpDatasetProvider`].
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Verified dataset payload and active cleaning sidecar overlays loaded for an authenticated user.
#[derive(Debug, Clone)]
pub struct LoadedMcpDataset {
    pub dataset: DatasetRecord,
    pub base_parquet: Vec<u8>,
    pub active_sidecars: Vec<ActiveSidecar>,
}

/// Async dataset loader trait allowing `apps/api` to supply both internal storage and AAD-decrypted
/// `external_s3` base Parquet bytes alongside active sidecar overlays.
pub trait McpDatasetProvider: Send + Sync + fmt::Debug {
    fn load_dataset<'a>(
        &'a self,
        user_id: Uuid,
        dataset_id: Uuid,
    ) -> BoxFuture<'a, Result<LoadedMcpDataset, McpError>>;
}

/// Default internal object-store dataset provider (supports internal datasets without external S3).
#[derive(Debug, Clone)]
pub struct ObjectStoreDatasetProvider {
    db: Database,
    storage: Arc<ObjectStoreBackend>,
    max_sidecar_bytes: usize,
}

impl ObjectStoreDatasetProvider {
    /// Creates a new internal object-store dataset provider.
    #[must_use]
    pub fn new(db: Database, storage: Arc<ObjectStoreBackend>) -> Self {
        Self {
            db,
            storage,
            max_sidecar_bytes: DEFAULT_SIDECAR_MAX_BYTES,
        }
    }
}

impl McpDatasetProvider for ObjectStoreDatasetProvider {
    fn load_dataset<'a>(
        &'a self,
        user_id: Uuid,
        dataset_id: Uuid,
    ) -> BoxFuture<'a, Result<LoadedMcpDataset, McpError>> {
        Box::pin(async move {
            let dataset =
                self.db
                    .get_dataset(user_id, dataset_id)
                    .await
                    .map_err(|err| match err {
                        DbError::NotFound => McpError::DatasetNotFound,
                        other => McpError::Internal(other.to_string()),
                    })?;

            if dataset.user_id != user_id {
                return Err(McpError::DatasetNotFound);
            }

            let base_parquet = self
                .storage
                .get_bytes(&dataset.storage_key)
                .await
                .map_err(|err| McpError::Internal(err.to_string()))?;

            let records = self
                .db
                .list_active_sidecars(user_id, dataset_id)
                .await
                .map_err(|err| match err {
                    DbError::NotFound => McpError::DatasetNotFound,
                    other => McpError::Internal(other.to_string()),
                })?;

            let mut active_sidecars = Vec::with_capacity(records.len());
            for record in records {
                let parquet_bytes = self
                    .storage
                    .get_bytes(&record.storage_key)
                    .await
                    .map_err(|err| McpError::Internal(err.to_string()))?;
                let inspection =
                    inspect_and_validate_parquet(&parquet_bytes, self.max_sidecar_bytes)
                        .map_err(|err| McpError::Internal(err.to_string()))?;

                let preferred_clean = format!("{}_clean", record.column_name);
                let clean_column = if inspection.column_names.contains(&preferred_clean) {
                    preferred_clean
                } else {
                    inspection
                        .column_names
                        .into_iter()
                        .find(|name| name != ROW_ID_COLUMN)
                        .ok_or_else(|| {
                            McpError::Internal("sidecar missing cleaned column".to_owned())
                        })?
                };

                active_sidecars.push(ActiveSidecar {
                    original_column: record.column_name,
                    clean_column,
                    parquet_bytes,
                });
            }

            Ok(LoadedMcpDataset {
                dataset,
                base_parquet,
                active_sidecars,
            })
        })
    }
}

/// Streamable HTTP response outcome returned by [`McpServer::handle_jsonrpc_request`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum McpHttpResponse {
    /// HTTP `202 Accepted` with empty body (for JSON-RPC notifications without an `id`).
    Accepted,
    /// HTTP `200 OK` with `application/json` JSON-RPC 2.0 response payload.
    Json(Value),
}

/// Hardened Streamable HTTP MCP server sharing `DataFusionStatsEngine` and `DataOpsEngine`
/// as Single Source of Truth.
#[derive(Debug, Clone)]
pub struct McpServer {
    db: Database,
    storage: Arc<ObjectStoreBackend>,
    stats: Arc<DataFusionStatsEngine>,
    data_ops: Arc<DataOpsEngine>,
    jwt: Arc<JwtService>,
    provider: Arc<dyn McpDatasetProvider>,
}

impl McpServer {
    /// Constructs a new `McpServer` wired to the shared database, object store, stats engine,
    /// data ops engine, JWT verifier, and tenant-scoped dataset loader.
    #[must_use]
    pub fn new(
        db: Database,
        storage: Arc<ObjectStoreBackend>,
        stats: Arc<DataFusionStatsEngine>,
        data_ops: Arc<DataOpsEngine>,
        jwt: Arc<JwtService>,
        provider: Arc<dyn McpDatasetProvider>,
    ) -> Self {
        Self {
            db,
            storage,
            stats,
            data_ops,
            jwt,
            provider,
        }
    }

    /// Validates a JWT token and resolves the active user ID.
    ///
    /// Returns [`McpError::Unauthorized`] if the token is missing, invalid, expired, or does not
    /// map to an existing user record.
    pub async fn authenticate(&self, bearer_token: Option<&str>) -> Result<Uuid, McpError> {
        let Some(token) = bearer_token.map(str::trim).filter(|t| !t.is_empty()) else {
            return Err(McpError::Unauthorized);
        };

        let claims = self.jwt.verify(token).map_err(|_| McpError::Unauthorized)?;
        let user = self
            .db
            .find_user_by_id(claims.sub)
            .await
            .map_err(|_| McpError::Unauthorized)?
            .ok_or(McpError::Unauthorized)?;

        Ok(user.id)
    }

    /// Handles a Streamable HTTP JSON-RPC 2.0 MCP request with mandatory per-call JWT auth.
    pub async fn handle_jsonrpc_request(
        &self,
        bearer_token: Option<&str>,
        raw_body: &[u8],
    ) -> Result<McpHttpResponse, McpError> {
        let auth_user_id = self.authenticate(bearer_token).await?;

        let req: JsonRpcRequest = match serde_json::from_slice(raw_body) {
            Ok(parsed) => parsed,
            Err(_) => {
                return Ok(McpHttpResponse::Json(jsonrpc_error(
                    Value::Null,
                    JSONRPC_PARSE_ERROR,
                    "Parse error: malformed JSON payload",
                )));
            }
        };

        let req_id = req.id.clone().unwrap_or(Value::Null);
        if req.jsonrpc != JSONRPC_VERSION {
            return Ok(McpHttpResponse::Json(jsonrpc_error(
                req_id,
                JSONRPC_INVALID_REQUEST,
                "Invalid Request: jsonrpc must be \"2.0\"",
            )));
        }

        // Notifications carry no `id` and receive HTTP 202 Accepted with empty body.
        if req.method == "notifications/initialized" && req.id.is_none() {
            return Ok(McpHttpResponse::Accepted);
        }

        match req.method.as_str() {
            "initialize" => Ok(McpHttpResponse::Json(jsonrpc_result(
                req_id,
                json!({
                    "protocolVersion": MCP_PROTOCOL_VERSION,
                    "capabilities": {
                        "tools": {
                            "listChanged": false
                        }
                    },
                    "serverInfo": {
                        "name": MCP_SERVER_NAME,
                        "version": MCP_SERVER_VERSION
                    }
                }),
            ))),
            "notifications/initialized" => Ok(McpHttpResponse::Accepted),
            "ping" => Ok(McpHttpResponse::Json(jsonrpc_result(req_id, json!({})))),
            "tools/list" => Ok(McpHttpResponse::Json(jsonrpc_result(
                req_id,
                json!({
                    "tools": tool_definitions()
                }),
            ))),
            "tools/call" => {
                let response = self
                    .handle_tools_call(auth_user_id, req_id, req.params)
                    .await;
                Ok(McpHttpResponse::Json(response))
            }
            other => Ok(McpHttpResponse::Json(jsonrpc_error(
                req_id,
                JSONRPC_METHOD_NOT_FOUND,
                &format!("Method not found: {other}"),
            ))),
        }
    }

    async fn handle_tools_call(&self, auth_user_id: Uuid, req_id: Value, params: Value) -> Value {
        let call: ToolCallParams = match serde_json::from_value(params) {
            Ok(parsed) => parsed,
            Err(err) => {
                return jsonrpc_error(
                    req_id,
                    JSONRPC_INVALID_PARAMS,
                    &format!("Invalid tools/call parameters: {err}"),
                );
            }
        };

        if let Err(err) = validate_tool_name(&call.name) {
            return jsonrpc_error(req_id, JSONRPC_METHOD_NOT_FOUND, &err.to_string());
        }

        let arguments = match call.arguments {
            Some(Value::Null) | None => json!({}),
            Some(val @ Value::Object(_)) => val,
            Some(_) => {
                return jsonrpc_error(
                    req_id,
                    JSONRPC_INVALID_PARAMS,
                    "Invalid tools/call arguments: expected JSON object",
                );
            }
        };

        let extracted_dataset_id = arguments
            .get("dataset_id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);

        let tool_outcome = self
            .dispatch_allowed_tool(auth_user_id, &call.name, arguments)
            .await;

        let is_error = tool_outcome.is_err();
        let audit_meta = json!({
            "tool": call.name,
            "datasetId": extracted_dataset_id,
            "isError": is_error,
        })
        .to_string();

        if self
            .db
            .append_audit_log(
                Some(auth_user_id),
                AuditAction::McpToolCall,
                extracted_dataset_id.as_deref(),
                &audit_meta,
            )
            .await
            .is_err()
        {
            return jsonrpc_result(req_id, tool_error_result("internal audit logging error"));
        }

        match tool_outcome {
            Ok(payload) => {
                let capped = cap_mcp_output(&payload);
                jsonrpc_result(
                    req_id,
                    json!({
                        "content": [{ "type": "text", "text": capped }],
                        "isError": false
                    }),
                )
            }
            Err(err) => {
                let safe_message = match err {
                    McpError::DatasetNotFound => "dataset not found".to_owned(),
                    McpError::InvalidParams(msg) => msg,
                    McpError::DisallowedTool(name) => {
                        return jsonrpc_error(
                            req_id,
                            JSONRPC_METHOD_NOT_FOUND,
                            &format!("unknown or disallowed MCP tool: {name}"),
                        );
                    }
                    McpError::Unauthorized => "unauthorized MCP tool invocation".to_owned(),
                    McpError::Internal(_) => "internal tool execution error".to_owned(),
                };
                jsonrpc_result(req_id, tool_error_result(&safe_message))
            }
        }
    }

    async fn dispatch_allowed_tool(
        &self,
        auth_user_id: Uuid,
        tool_name: &str,
        arguments: Value,
    ) -> Result<Value, McpError> {
        match tool_name {
            "list_datasets" => {
                let _args: ListDatasetsArgs = parse_tool_args(arguments)?;
                self.exec_list_datasets(auth_user_id).await
            }
            "profile_dataset" => {
                let args: ProfileDatasetArgs = parse_tool_args(arguments)?;
                self.exec_profile_dataset(auth_user_id, args).await
            }
            "column_statistics" => {
                let args: ColumnStatisticsArgs = parse_tool_args(arguments)?;
                self.exec_column_statistics(auth_user_id, args).await
            }
            "detect_outliers" => {
                let args: DetectOutliersArgs = parse_tool_args(arguments)?;
                self.exec_detect_outliers(auth_user_id, args).await
            }
            "find_duplicates" => {
                let args: FindDuplicatesArgs = parse_tool_args(arguments)?;
                self.exec_find_duplicates(auth_user_id, args).await
            }
            "clean_column" => {
                let args: CleanColumnArgs = parse_tool_args(arguments)?;
                self.exec_clean_column(auth_user_id, args).await
            }
            "revert_column_cleaning" => {
                let args: RevertColumnCleaningArgs = parse_tool_args(arguments)?;
                self.exec_revert_column_cleaning(auth_user_id, args).await
            }
            other => Err(McpError::DisallowedTool(other.to_owned())),
        }
    }

    async fn load_verified_dataset(
        &self,
        auth_user_id: Uuid,
        dataset_id: Uuid,
    ) -> Result<LoadedMcpDataset, McpError> {
        let loaded = self.provider.load_dataset(auth_user_id, dataset_id).await?;
        if loaded.dataset.user_id != auth_user_id {
            return Err(McpError::DatasetNotFound);
        }
        Ok(loaded)
    }

    async fn exec_list_datasets(&self, auth_user_id: Uuid) -> Result<Value, McpError> {
        let records = self
            .db
            .list_datasets(auth_user_id)
            .await
            .map_err(|err| McpError::Internal(err.to_string()))?;

        let mut datasets = Vec::with_capacity(records.len());
        for record in records {
            let active_sidecars = self
                .db
                .list_active_sidecars(auth_user_id, record.id)
                .await
                .map_err(|err| McpError::Internal(err.to_string()))?;
            let created_at = extract_created_at(&record)?;
            datasets.push(json!({
                "id": record.id,
                "name": record.name,
                "sourceType": record.source_type,
                "sizeBytes": record.size_bytes,
                "hasRowId": record.has_row_id,
                "activeSidecarCount": active_sidecars.len(),
                "createdAt": created_at,
            }));
        }

        Ok(json!({ "datasets": datasets }))
    }

    async fn exec_profile_dataset(
        &self,
        auth_user_id: Uuid,
        args: ProfileDatasetArgs,
    ) -> Result<Value, McpError> {
        let dataset_id = parse_dataset_id(&args.dataset_id)?;
        let loaded = self.load_verified_dataset(auth_user_id, dataset_id).await?;

        let profile = self
            .stats
            .profile_dataset_bytes(dataset_id, &loaded.base_parquet, &loaded.active_sidecars)
            .await
            .map_err(map_stats_error)?;

        serde_json::to_value(profile).map_err(|err| McpError::Internal(err.to_string()))
    }

    async fn exec_column_statistics(
        &self,
        auth_user_id: Uuid,
        args: ColumnStatisticsArgs,
    ) -> Result<Value, McpError> {
        let dataset_id = parse_dataset_id(&args.dataset_id)?;
        let column_name = validate_non_empty_column(&args.column_name)?;
        let top_n = args.top_n.unwrap_or(DEFAULT_TOP_N);
        if top_n == 0 || top_n > MAX_TOP_N {
            return Err(McpError::InvalidParams(format!(
                "top_n must be between 1 and {MAX_TOP_N}"
            )));
        }

        let loaded = self.load_verified_dataset(auth_user_id, dataset_id).await?;
        let stats = self
            .stats
            .column_statistics(
                dataset_id,
                &loaded.base_parquet,
                &loaded.active_sidecars,
                column_name,
                top_n,
            )
            .await
            .map_err(map_stats_error)?;

        serde_json::to_value(stats).map_err(|err| McpError::Internal(err.to_string()))
    }

    async fn exec_detect_outliers(
        &self,
        auth_user_id: Uuid,
        args: DetectOutliersArgs,
    ) -> Result<Value, McpError> {
        let dataset_id = parse_dataset_id(&args.dataset_id)?;
        let column_name = validate_non_empty_column(&args.column_name)?;
        let z_threshold = args.z_threshold.unwrap_or(DEFAULT_Z_THRESHOLD);
        if !z_threshold.is_finite() || z_threshold <= 0.0 {
            return Err(McpError::InvalidParams(
                "z_threshold must be a finite positive number".to_owned(),
            ));
        }

        let loaded = self.load_verified_dataset(auth_user_id, dataset_id).await?;
        let summary = self
            .stats
            .detect_outliers(
                dataset_id,
                &loaded.base_parquet,
                &loaded.active_sidecars,
                column_name,
                z_threshold,
            )
            .await
            .map_err(map_stats_error)?;

        serde_json::to_value(summary).map_err(|err| McpError::Internal(err.to_string()))
    }

    async fn exec_find_duplicates(
        &self,
        auth_user_id: Uuid,
        args: FindDuplicatesArgs,
    ) -> Result<Value, McpError> {
        let dataset_id = parse_dataset_id(&args.dataset_id)?;
        let column_name = args
            .column_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());

        let loaded = self.load_verified_dataset(auth_user_id, dataset_id).await?;
        let summary = self
            .stats
            .find_duplicates(
                dataset_id,
                &loaded.base_parquet,
                &loaded.active_sidecars,
                column_name,
            )
            .await
            .map_err(map_stats_error)?;

        serde_json::to_value(summary).map_err(|err| McpError::Internal(err.to_string()))
    }

    async fn exec_clean_column(
        &self,
        auth_user_id: Uuid,
        args: CleanColumnArgs,
    ) -> Result<Value, McpError> {
        let dataset_id = parse_dataset_id(&args.dataset_id)?;
        let column_name = validate_non_empty_column(&args.column_name)?.to_owned();
        let op = parse_cleaning_operation(&args.transform, args.fill_value, args.cast_target)
            .map_err(McpError::InvalidParams)?;

        let loaded = self.load_verified_dataset(auth_user_id, dataset_id).await?;
        let outcome = self
            .data_ops
            .clean_column(
                &loaded.base_parquet,
                &loaded.active_sidecars,
                &column_name,
                &op,
            )
            .await
            .map_err(map_data_ops_error)?;

        let sidecar_id = Uuid::new_v4();
        let storage_key = sidecar_parquet_key(auth_user_id, dataset_id, sidecar_id);
        self.storage
            .put_bytes(&storage_key, outcome.sidecar_parquet_bytes)
            .await
            .map_err(|err| McpError::Internal(err.to_string()))?;

        // Deactivate any prior active sidecar(s) for `(dataset_id, column_name)`.
        let existing_active = self
            .db
            .list_active_sidecars(auth_user_id, dataset_id)
            .await
            .map_err(|err| match err {
                DbError::NotFound => McpError::DatasetNotFound,
                other => McpError::Internal(other.to_string()),
            })?;
        for old in existing_active
            .into_iter()
            .filter(|s| s.column_name == column_name)
        {
            self.db
                .set_sidecar_active(auth_user_id, old.id, false)
                .await
                .map_err(|err| McpError::Internal(err.to_string()))?;
        }

        let saved = self
            .db
            .create_sidecar(NewCleaningSidecar {
                id: sidecar_id,
                dataset_id,
                user_id: auth_user_id,
                column_name: column_name.clone(),
                transform: op.transform_name().to_owned(),
                storage_key,
            })
            .await
            .map_err(|err| match err {
                DbError::NotFound => McpError::DatasetNotFound,
                other => McpError::Internal(other.to_string()),
            })?;

        let audit_meta = json!({
            "sidecarId": saved.id,
            "columnName": saved.column_name,
            "transform": saved.transform,
            "changedRowCount": outcome.changed_row_count,
            "source": "mcp",
        })
        .to_string();

        self.db
            .append_audit_log(
                Some(auth_user_id),
                AuditAction::CleanApply,
                Some(&dataset_id.to_string()),
                &audit_meta,
            )
            .await
            .map_err(|err| McpError::Internal(err.to_string()))?;

        let preview = CleaningPreview {
            dataset_id,
            column_name: saved.column_name.clone(),
            sidecar_id: saved.id,
            transform: saved.transform.clone(),
            changed_row_count: outcome.changed_row_count,
            total_rows_sampled: outcome.total_rows_sampled,
            rows: outcome.preview_rows,
        };

        let sidecar_json = sidecar_record_to_summary_json(&saved)?;
        let preview_json =
            serde_json::to_value(preview).map_err(|err| McpError::Internal(err.to_string()))?;

        Ok(json!({
            "sidecar": sidecar_json,
            "preview": preview_json,
        }))
    }

    async fn exec_revert_column_cleaning(
        &self,
        auth_user_id: Uuid,
        args: RevertColumnCleaningArgs,
    ) -> Result<Value, McpError> {
        let dataset_id = parse_dataset_id(&args.dataset_id)?;
        let column_name = validate_non_empty_column(&args.column_name)?;

        let dataset = self
            .db
            .get_dataset(auth_user_id, dataset_id)
            .await
            .map_err(|err| match err {
                DbError::NotFound => McpError::DatasetNotFound,
                other => McpError::Internal(other.to_string()),
            })?;
        if dataset.user_id != auth_user_id {
            return Err(McpError::DatasetNotFound);
        }

        let active = self
            .db
            .list_active_sidecars(auth_user_id, dataset_id)
            .await
            .map_err(|err| match err {
                DbError::NotFound => McpError::DatasetNotFound,
                other => McpError::Internal(other.to_string()),
            })?;

        let mut deactivated_count: usize = 0;
        for sidecar in active.into_iter().filter(|s| s.column_name == column_name) {
            self.db
                .set_sidecar_active(auth_user_id, sidecar.id, false)
                .await
                .map_err(|err| McpError::Internal(err.to_string()))?;
            deactivated_count += 1;
        }

        Ok(json!({
            "reverted": true,
            "datasetId": dataset_id,
            "columnName": column_name,
            "deactivatedCount": deactivated_count,
        }))
    }
}

#[derive(Debug, Deserialize)]
struct JsonRpcRequest {
    jsonrpc: String,
    #[serde(default)]
    id: Option<Value>,
    method: String,
    #[serde(default)]
    params: Value,
}

#[derive(Debug, Deserialize)]
struct ToolCallParams {
    name: String,
    #[serde(default)]
    arguments: Option<Value>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ListDatasetsArgs {}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProfileDatasetArgs {
    dataset_id: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ColumnStatisticsArgs {
    dataset_id: String,
    column_name: String,
    #[serde(default)]
    top_n: Option<usize>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct DetectOutliersArgs {
    dataset_id: String,
    column_name: String,
    #[serde(default)]
    z_threshold: Option<f64>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct FindDuplicatesArgs {
    dataset_id: String,
    #[serde(default)]
    column_name: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CleanColumnArgs {
    dataset_id: String,
    column_name: String,
    transform: String,
    #[serde(default)]
    fill_value: Option<String>,
    #[serde(default)]
    cast_target: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RevertColumnCleaningArgs {
    dataset_id: String,
    column_name: String,
}

fn parse_tool_args<T: for<'de> Deserialize<'de>>(arguments: Value) -> Result<T, McpError> {
    serde_json::from_value(arguments).map_err(|err| McpError::InvalidParams(err.to_string()))
}

fn parse_dataset_id(raw: &str) -> Result<Uuid, McpError> {
    Uuid::parse_str(raw.trim())
        .map_err(|_| McpError::InvalidParams("dataset_id must be a valid UUID".to_owned()))
}

fn validate_non_empty_column(raw: &str) -> Result<&str, McpError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(McpError::InvalidParams(
            "column_name must not be empty".to_owned(),
        ));
    }
    Ok(trimmed)
}

fn map_stats_error(err: StatsError) -> McpError {
    match err {
        StatsError::UnknownColumn(col) => {
            McpError::InvalidParams(format!("column `{col}` does not exist in dataset schema"))
        }
        StatsError::InvalidOperation(msg) => McpError::InvalidParams(msg),
        StatsError::Timeout => McpError::InvalidParams("query execution timed out".to_owned()),
        StatsError::Engine(msg) => McpError::Internal(msg),
    }
}

fn map_data_ops_error(err: DataOpsError) -> McpError {
    match err {
        DataOpsError::UnknownColumn(col) => {
            McpError::InvalidParams(format!("column `{col}` does not exist in dataset schema"))
        }
        DataOpsError::InvalidOperation(msg) => McpError::InvalidParams(msg),
        DataOpsError::Timeout => McpError::InvalidParams("query execution timed out".to_owned()),
        DataOpsError::Engine(msg) => McpError::Internal(msg),
    }
}

fn extract_created_at<T: serde::Serialize>(record: &T) -> Result<Value, McpError> {
    let val = serde_json::to_value(record).map_err(|err| McpError::Internal(err.to_string()))?;
    Ok(val.get("created_at").cloned().unwrap_or(Value::Null))
}

fn sidecar_record_to_summary_json(record: &CleaningSidecarRecord) -> Result<Value, McpError> {
    let created_at = extract_created_at(record)?;
    Ok(json!({
        "id": record.id,
        "datasetId": record.dataset_id,
        "columnName": record.column_name,
        "transform": record.transform,
        "storageKey": record.storage_key,
        "active": record.active,
        "createdAt": created_at,
    }))
}

fn jsonrpc_result(id: Value, result: Value) -> Value {
    json!({
        "jsonrpc": JSONRPC_VERSION,
        "id": id,
        "result": result
    })
}

fn jsonrpc_error(id: Value, code: i64, message: &str) -> Value {
    json!({
        "jsonrpc": JSONRPC_VERSION,
        "id": id,
        "error": {
            "code": code,
            "message": message
        }
    })
}

fn tool_error_result(message: &str) -> Value {
    json!({
        "content": [{ "type": "text", "text": message }],
        "isError": true
    })
}
