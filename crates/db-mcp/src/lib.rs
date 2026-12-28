#![forbid(unsafe_code)]

mod catalog;
mod server;

use serde::{Deserialize, Serialize};
use thiserror::Error;

pub use crate::catalog::{
    ALLOWED_CAST_TARGETS, ALLOWED_CLEANING_TRANSFORMS, MAX_MCP_OUTPUT_BYTES, MCP_PROTOCOL_VERSION,
    MCP_SERVER_NAME, MCP_SERVER_VERSION, McpToolDefinition, cap_mcp_output,
    cap_mcp_output_with_limit, parse_cleaning_operation, tool_definitions, tool_descriptors,
};
pub use crate::server::{
    BoxFuture, LoadedMcpDataset, McpDatasetProvider, McpHttpResponse, McpServer,
    ObjectStoreDatasetProvider,
};

/// Strict allow-list of non-destructive MCP tools exposed to small LLMs (US-6.1).
/// NEVER expose destructive tools (`delete_dataset`, `connect_database`, or credential tools).
pub const ALLOWED_MCP_TOOLS: [&str; 7] = [
    "list_datasets",
    "profile_dataset",
    "column_statistics",
    "detect_outliers",
    "find_duplicates",
    "clean_column",
    "revert_column_cleaning",
];

/// Frozen MCP server error boundary (implemented in Sprint 3).
#[derive(Debug, Error)]
pub enum McpError {
    #[error("unauthorized MCP tool invocation")]
    Unauthorized,
    #[error("unknown or disallowed MCP tool: {0}")]
    DisallowedTool(String),
    #[error("invalid MCP tool parameters: {0}")]
    InvalidParams(String),
    #[error("dataset not found")]
    DatasetNotFound,
    #[error("internal MCP error: {0}")]
    Internal(String),
}

/// Validates that a requested tool name belongs strictly to the non-destructive allow-list.
pub fn validate_tool_name(name: &str) -> Result<(), McpError> {
    if ALLOWED_MCP_TOOLS.contains(&name) {
        Ok(())
    } else {
        Err(McpError::DisallowedTool(name.to_owned()))
    }
}

/// Flat small-LLM-friendly tool descriptor exposed by `tools/list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpToolDescriptor {
    pub name: String,
    pub description: String,
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use db_crypto::JwtService;
    use db_data_ops::DataOpsEngine;
    use db_db::{AuditAction, Database, DatasetCommitAction, NewDataset, STARTER_AI_CREDITS};
    use db_stats::DataFusionStatsEngine;
    use db_storage::{
        DatasetObjectStore, ObjectStoreBackend, base_parquet_key, csv_bytes_to_parquet,
    };
    use serde_json::{Value, json};
    use uuid::Uuid;

    use super::*;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    struct TempMcpEnv {
        _dir: tempfile::TempDir,
        db: Database,
        storage: Arc<ObjectStoreBackend>,
        jwt: Arc<JwtService>,
        server: McpServer,
    }

    impl TempMcpEnv {
        async fn create() -> Result<Self, Box<dyn std::error::Error>> {
            let dir = tempfile::tempdir()?;
            let db_path = dir.path().join("databuddy-mcp-unit.sqlite");
            let url = format!("sqlite://{}", db_path.display());
            let db = Database::connect(&url).await?;
            let storage = Arc::new(ObjectStoreBackend::in_memory());
            let stats = Arc::new(DataFusionStatsEngine::new(64 * 1024 * 1024, 10_000));
            let data_ops = Arc::new(DataOpsEngine::new(10_000));
            let jwt = Arc::new(JwtService::new(
                b"unit-test-mcp-jwt-secret-key-32bytes!".to_vec(),
            )?);
            let provider = Arc::new(ObjectStoreDatasetProvider::new(
                db.clone(),
                Arc::clone(&storage),
            ));
            let server = McpServer::new(
                db.clone(),
                Arc::clone(&storage),
                stats,
                data_ops,
                Arc::clone(&jwt),
                provider,
            );
            Ok(Self {
                _dir: dir,
                db,
                storage,
                jwt,
                server,
            })
        }

        async fn seed_csv_dataset(
            &self,
            user_id: Uuid,
            name: &str,
            csv: &[u8],
        ) -> Result<Uuid, Box<dyn std::error::Error>> {
            let dataset_id = Uuid::new_v4();
            let parquet_bytes = csv_bytes_to_parquet(csv, 10 * 1024 * 1024)?;
            let storage_key = base_parquet_key(user_id, dataset_id);
            let meta = self.storage.put_bytes(&storage_key, parquet_bytes).await?;
            let size_bytes = i64::try_from(meta.size_bytes)?;
            let _ = self
                .db
                .create_dataset(NewDataset {
                    id: dataset_id,
                    user_id,
                    connection_id: None,
                    name: name.to_owned(),
                    source_type: "upload_csv".to_owned(),
                    storage_key,
                    sha256_checksum: meta.sha256_checksum,
                    size_bytes,
                    has_row_id: true,
                })
                .await?;
            Ok(dataset_id)
        }

        async fn call_tool(
            &self,
            token: &str,
            name: &str,
            arguments: Value,
        ) -> Result<(bool, Value), Box<dyn std::error::Error>> {
            let body = serde_json::to_vec(&json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": {
                    "name": name,
                    "arguments": arguments
                }
            }))?;
            let resp = self
                .server
                .handle_jsonrpc_request(Some(token), &body)
                .await?;
            match resp {
                McpHttpResponse::Json(val) => {
                    let result = val
                        .get("result")
                        .ok_or_else(|| format!("missing result in JSON-RPC response: {val}"))?;
                    let is_error = result["isError"].as_bool().unwrap_or(true);
                    let text = result["content"][0]["text"]
                        .as_str()
                        .ok_or("missing content[0].text")?;
                    if is_error {
                        Ok((true, Value::String(text.to_owned())))
                    } else {
                        Ok((false, serde_json::from_str(text)?))
                    }
                }
                McpHttpResponse::Accepted => Err("unexpected 202 Accepted for tools/call".into()),
            }
        }
    }

    #[test]
    fn disallowed_destructive_tools_are_rejected() {
        assert!(validate_tool_name("profile_dataset").is_ok());
        assert!(validate_tool_name("clean_column").is_ok());
        assert!(validate_tool_name("delete_dataset").is_err());
        assert!(validate_tool_name("connect_database").is_err());
    }

    #[test]
    fn tool_catalog_is_strictly_flat_non_destructive_and_allow_listed() -> TestResult {
        let defs = tool_definitions();
        assert_eq!(defs.len(), ALLOWED_MCP_TOOLS.len());

        let names: Vec<&str> = defs.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, ALLOWED_MCP_TOOLS.to_vec());
        assert_eq!(tool_descriptors().len(), ALLOWED_MCP_TOOLS.len());

        for forbidden in [
            "delete_dataset",
            "connect_database",
            "connect_s3",
            "connect_sql",
            "export_credentials",
        ] {
            assert!(!names.contains(&forbidden));
        }

        for def in &defs {
            assert!(!def.description.is_empty());
            let schema = def
                .input_schema
                .as_object()
                .ok_or("inputSchema must be an object")?;
            assert_eq!(schema.get("type"), Some(&json!("object")));
            assert_eq!(schema.get("additionalProperties"), Some(&json!(false)));

            let props = schema
                .get("properties")
                .and_then(Value::as_object)
                .ok_or("inputSchema.properties must be an object")?;
            assert!(
                props.len() <= 5,
                "tool `{}` has {} properties (max 5 for small LLMs)",
                def.name,
                props.len()
            );

            for (prop_name, prop_schema) in props {
                let prop_type = prop_schema
                    .get("type")
                    .and_then(Value::as_str)
                    .ok_or("property missing scalar type")?;
                assert!(
                    matches!(prop_type, "string" | "integer" | "number" | "boolean"),
                    "tool `{}` property `{}` must be flat scalar, got `{prop_type}`",
                    def.name,
                    prop_name
                );
                assert!(
                    prop_schema.get("properties").is_none() && prop_schema.get("items").is_none(),
                    "tool `{}` property `{}` must not be nested",
                    def.name,
                    prop_name
                );
            }
        }

        Ok(())
    }

    #[test]
    fn output_capping_enforces_byte_limit_with_valid_json_envelope() -> TestResult {
        let small = json!({ "status": "ok", "count": 42 });
        let small_out = cap_mcp_output(&small);
        assert!(small_out.len() <= MAX_MCP_OUTPUT_BYTES);
        assert_eq!(serde_json::from_str::<Value>(&small_out)?, small);

        // Oversized ASCII + multi-byte UTF-8 payload
        let huge_text = "data-value-é-日本語-".repeat(2_000);
        let huge = json!({ "rows": huge_text });
        let capped = cap_mcp_output(&huge);
        assert!(
            capped.len() <= MAX_MCP_OUTPUT_BYTES,
            "capped length {} exceeded {}",
            capped.len(),
            MAX_MCP_OUTPUT_BYTES
        );

        let parsed: Value = serde_json::from_str(&capped)?;
        assert_eq!(parsed["truncated"], json!(true));
        assert!(parsed["originalBytes"].as_u64().unwrap_or(0) > MAX_MCP_OUTPUT_BYTES as u64);
        assert!(parsed["preview"].as_str().is_some_and(|p| !p.is_empty()));

        // Tiny limit check
        let tiny_capped = cap_mcp_output_with_limit(&huge, 128);
        assert!(tiny_capped.len() <= 128);
        let parsed_tiny: Value = serde_json::from_str(&tiny_capped)?;
        assert_eq!(parsed_tiny["truncated"], json!(true));

        Ok(())
    }

    #[tokio::test]
    async fn jsonrpc_rejects_unauthenticated_calls_and_disallowed_tools() -> TestResult {
        let env = TempMcpEnv::create().await?;
        let user = env
            .db
            .create_user_with_starter_credits(
                "mcp.unit@example.com",
                "mcp_unit",
                "hash",
                STARTER_AI_CREDITS,
            )
            .await?;
        let token = env.jwt.issue(user.id, 3600)?;

        // Missing/invalid JWT fails on initialize, tools/list, and tools/call
        for method in ["initialize", "tools/list", "tools/call"] {
            let body = serde_json::to_vec(&json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": method,
                "params": {}
            }))?;
            assert!(matches!(
                env.server.handle_jsonrpc_request(None, &body).await,
                Err(McpError::Unauthorized)
            ));
            assert!(matches!(
                env.server
                    .handle_jsonrpc_request(Some("invalid.jwt.token"), &body)
                    .await,
                Err(McpError::Unauthorized)
            ));
        }

        // Disallowed destructive tools rejected cleanly with JSON-RPC error -32601
        for bad_tool in ["delete_dataset", "connect_database"] {
            let body = serde_json::to_vec(&json!({
                "jsonrpc": "2.0",
                "id": 9,
                "method": "tools/call",
                "params": {
                    "name": bad_tool,
                    "arguments": {}
                }
            }))?;
            let resp = env
                .server
                .handle_jsonrpc_request(Some(&token), &body)
                .await?;
            match resp {
                McpHttpResponse::Json(val) => {
                    assert_eq!(val["error"]["code"], json!(-32601));
                    assert!(
                        val["error"]["message"]
                            .as_str()
                            .is_some_and(|m| m.contains(bad_tool))
                    );
                }
                McpHttpResponse::Accepted => {
                    return Err("expected JSON-RPC error, got 202 Accepted".into());
                }
            }
        }

        Ok(())
    }

    #[tokio::test]
    async fn clean_column_commits_v1_v2_and_revert_creates_commit_3_with_audit_logs() -> TestResult
    {
        let env = TempMcpEnv::create().await?;
        let user = env
            .db
            .create_user_with_starter_credits(
                "mcp.ver@example.com",
                "mcp_ver",
                "hash",
                STARTER_AI_CREDITS,
            )
            .await?;
        let token = env.jwt.issue(user.id, 3600)?;
        let csv = b"region,score\n  west ,10\n  east ,20\n,30\n";
        let dataset_id = env.seed_csv_dataset(user.id, "sales.csv", csv).await?;

        // v1: trim_whitespace on `region`
        let (err1, out1) = env
            .call_tool(
                &token,
                "clean_column",
                json!({
                    "dataset_id": dataset_id,
                    "column_name": "region",
                    "transform": "trim_whitespace"
                }),
            )
            .await?;
        assert!(!err1, "expected success, got {out1}");
        assert_eq!(out1["commitVersion"], json!(1));
        assert_eq!(out1["columnVersion"], json!(1));
        assert_eq!(out1["parentColumnVersion"], json!(0));
        assert_eq!(out1["isRowFilter"], json!(false));
        assert_eq!(out1["sidecar"]["columnVersion"], json!(1));
        assert_eq!(out1["sidecar"]["createdCommitVersion"], json!(1));
        assert_eq!(out1["preview"]["changedRowCount"], json!(2));

        // v2: fill_null_constant on `region` with fill_value -> records params_json and parent_column_version = 1
        let (err2, out2) = env
            .call_tool(
                &token,
                "clean_column",
                json!({
                    "dataset_id": dataset_id,
                    "column_name": "region",
                    "transform": "fill_null_constant",
                    "fill_value": "unknown"
                }),
            )
            .await?;
        assert!(!err2, "expected success, got {out2}");
        assert_eq!(out2["commitVersion"], json!(2));
        assert_eq!(out2["columnVersion"], json!(2));
        assert_eq!(out2["parentColumnVersion"], json!(1));
        assert_eq!(out2["isRowFilter"], json!(false));

        let v2_sidecar = env
            .db
            .get_sidecar_by_column_version(user.id, dataset_id, "region", 2)
            .await?;
        assert_eq!(v2_sidecar.params_json, r#"{"fillValue":"unknown"}"#);

        // commit 3: revert_column_cleaning on `region` -> appends REVERT_COLUMN commit 3 and CleanRevert audit
        let (err3, out3) = env
            .call_tool(
                &token,
                "revert_column_cleaning",
                json!({
                    "dataset_id": dataset_id,
                    "column_name": "region"
                }),
            )
            .await?;
        assert!(!err3, "expected success, got {out3}");
        assert_eq!(out3["reverted"], json!(true));
        assert_eq!(out3["datasetId"], json!(dataset_id));
        assert_eq!(out3["columnName"], json!("region"));
        assert_eq!(out3["commitVersion"], json!(3));

        let history = env.db.get_dataset_history(user.id, dataset_id).await?;
        assert_eq!(history.head_commit_version, 3);
        assert_eq!(history.commits.len(), 3);
        assert_eq!(history.commits[0].action, DatasetCommitAction::RevertColumn);
        assert!(history.commits[0].columns.is_empty());
        assert_eq!(history.sidecars.len(), 2);

        let audits = env.db.list_audit_logs_for_user(user.id, 20).await?;
        let clean_applies: Vec<_> = audits
            .iter()
            .filter(|a| a.action == AuditAction::CleanApply)
            .collect();
        let clean_reverts: Vec<_> = audits
            .iter()
            .filter(|a| a.action == AuditAction::CleanRevert)
            .collect();
        assert_eq!(clean_applies.len(), 2);
        assert_eq!(clean_reverts.len(), 1);
        assert!(
            clean_applies[0]
                .metadata_json
                .contains(r#""commitVersion":2"#)
        );
        assert!(
            clean_applies[0]
                .metadata_json
                .contains(r#""columnVersion":2"#)
        );
        assert!(
            clean_reverts[0]
                .metadata_json
                .contains(r#""commitVersion":3"#)
        );
        assert!(env.db.verify_audit_chain().await?);

        Ok(())
    }

    #[tokio::test]
    async fn revert_column_cleaning_rejects_row_filter_conflict_via_mcp() -> TestResult {
        let env = TempMcpEnv::create().await?;
        let user = env
            .db
            .create_user_with_starter_credits(
                "mcp.rf@example.com",
                "mcp_rf",
                "hash",
                STARTER_AI_CREDITS,
            )
            .await?;
        let token = env.jwt.issue(user.id, 3600)?;
        let csv = b"email,score\na@example.com,10\n,20\nb@example.com,\n";
        let dataset_id = env.seed_csv_dataset(user.id, "users.csv", csv).await?;

        // commit 1: row-filtering drop_null_rows on `email`
        let (err1, out1) = env
            .call_tool(
                &token,
                "clean_column",
                json!({
                    "dataset_id": dataset_id,
                    "column_name": "email",
                    "transform": "drop_null_rows"
                }),
            )
            .await?;
        assert!(!err1, "expected success, got {out1}");
        assert_eq!(out1["commitVersion"], json!(1));
        assert_eq!(out1["isRowFilter"], json!(true));

        // commit 2: downstream fill_null_mean on `score` built on filtered rows
        let (err2, out2) = env
            .call_tool(
                &token,
                "clean_column",
                json!({
                    "dataset_id": dataset_id,
                    "column_name": "score",
                    "transform": "fill_null_mean"
                }),
            )
            .await?;
        assert!(!err2, "expected success, got {out2}");
        assert_eq!(out2["commitVersion"], json!(2));
        assert_eq!(out2["isRowFilter"], json!(false));

        // Attempting to revert `email` independently via MCP MUST fail cleanly without mutating HEAD
        let (err_conflict, conflict_msg) = env
            .call_tool(
                &token,
                "revert_column_cleaning",
                json!({
                    "dataset_id": dataset_id,
                    "column_name": "email"
                }),
            )
            .await?;
        assert!(
            err_conflict,
            "expected row-filter conflict error, got {conflict_msg}"
        );
        assert!(
            conflict_msg
                .as_str()
                .is_some_and(|msg| msg.contains("restore-commit")),
            "expected restore-commit guidance, got {conflict_msg}"
        );

        let history_after_conflict = env.db.get_dataset_history(user.id, dataset_id).await?;
        assert_eq!(history_after_conflict.head_commit_version, 2);
        assert_eq!(
            env.db
                .list_active_sidecars(user.id, dataset_id)
                .await?
                .len(),
            2
        );

        // Reverting downstream `score` first succeeds (commit 3), then reverting `email` succeeds (commit 4)
        let (err3, out3) = env
            .call_tool(
                &token,
                "revert_column_cleaning",
                json!({
                    "dataset_id": dataset_id,
                    "column_name": "score"
                }),
            )
            .await?;
        assert!(!err3, "expected score revert to succeed, got {out3}");
        assert_eq!(out3["commitVersion"], json!(3));

        let (err4, out4) = env
            .call_tool(
                &token,
                "revert_column_cleaning",
                json!({
                    "dataset_id": dataset_id,
                    "column_name": "email"
                }),
            )
            .await?;
        assert!(
            !err4,
            "expected email revert to succeed once unblocked, got {out4}"
        );
        assert_eq!(out4["commitVersion"], json!(4));
        assert!(
            env.db
                .list_active_sidecars(user.id, dataset_id)
                .await?
                .is_empty()
        );

        Ok(())
    }

    // -------------------------------------------------------------------------
    // Adversarial Breaker Tests (Slice 2A: crates/db-mcp)
    // -------------------------------------------------------------------------

    #[tokio::test]
    async fn breaker_mcp_phantom_revert_unknown_column_row_id_and_blank_rejected() -> TestResult {
        let env = TempMcpEnv::create().await?;
        let user = env
            .db
            .create_user_with_starter_credits(
                "mcp.phantom@example.com",
                "mcp_phantom",
                "hash",
                STARTER_AI_CREDITS,
            )
            .await?;
        let token = env.jwt.issue(user.id, 3600)?;
        let csv = b"region,score\n  west ,10\n  east ,20\n";
        let dataset_id = env.seed_csv_dataset(user.id, "phantom.csv", csv).await?;

        // Blank & whitespace column names MUST be rejected with zero commits
        for bad_col in ["", "   "] {
            let (is_err, msg) = env
                .call_tool(
                    &token,
                    "revert_column_cleaning",
                    json!({
                        "dataset_id": dataset_id,
                        "column_name": bad_col
                    }),
                )
                .await?;
            assert!(
                is_err,
                "blank column `{bad_col}` MUST fail revert_column_cleaning, got {msg}"
            );
        }

        // Unknown/nonexistent column MUST be rejected and MUST NOT advance head_commit_version!
        let (is_err_unknown, out_unknown) = env
            .call_tool(
                &token,
                "revert_column_cleaning",
                json!({
                    "dataset_id": dataset_id,
                    "column_name": "does_not_exist"
                }),
            )
            .await?;
        assert!(
            is_err_unknown,
            "revert_column_cleaning MUST reject unknown column `does_not_exist`, got {out_unknown}"
        );

        // Internal hidden column `__row_id` MUST be rejected and MUST NOT advance head_commit_version!
        let (is_err_rowid, out_rowid) = env
            .call_tool(
                &token,
                "revert_column_cleaning",
                json!({
                    "dataset_id": dataset_id,
                    "column_name": "__row_id"
                }),
            )
            .await?;
        assert!(
            is_err_rowid,
            "revert_column_cleaning MUST reject hidden `__row_id`, got {out_rowid}"
        );

        // Reverting a real column that has NO active cleaning sidecar MUST NOT pollute commit history!
        let (is_err_uncleaned, out_uncleaned) = env
            .call_tool(
                &token,
                "revert_column_cleaning",
                json!({
                    "dataset_id": dataset_id,
                    "column_name": "region"
                }),
            )
            .await?;
        assert!(
            is_err_uncleaned,
            "revert_column_cleaning on uncleaned column `region` MUST reject instead of appending phantom commit, got {out_uncleaned}"
        );

        let history = env.db.get_dataset_history(user.id, dataset_id).await?;
        assert_eq!(
            history.head_commit_version, 0,
            "rejected phantom reverts MUST leave head_commit_version at 0"
        );
        assert!(history.commits.is_empty());
        assert!(env.db.verify_audit_chain().await?);

        Ok(())
    }

    #[tokio::test]
    async fn breaker_mcp_row_filter_inherited_lineage_conflict_blocks_revert() -> TestResult {
        let env = TempMcpEnv::create().await?;
        let user = env
            .db
            .create_user_with_starter_credits(
                "mcp.rf.lin@example.com",
                "mcp_rf_lin",
                "hash",
                STARTER_AI_CREDITS,
            )
            .await?;
        let token = env.jwt.issue(user.id, 3600)?;
        let csv = b"email,score\n  a@example.com ,10\n,20\n  b@example.com ,\n";
        let dataset_id = env.seed_csv_dataset(user.id, "rf_lin.csv", csv).await?;

        // c1: email drop_null_rows (v1, isRowFilter = true)
        let (err1, out1) = env
            .call_tool(
                &token,
                "clean_column",
                json!({
                    "dataset_id": dataset_id,
                    "column_name": "email",
                    "transform": "drop_null_rows"
                }),
            )
            .await?;
        assert!(!err1, "c1 failed: {out1}");
        assert_eq!(out1["isRowFilter"], json!(true));
        assert_eq!(out1["commitVersion"], json!(1));

        // c2: email trim_whitespace (v2, MUST inherit isRowFilter = true from parent v1!)
        let (err2, out2) = env
            .call_tool(
                &token,
                "clean_column",
                json!({
                    "dataset_id": dataset_id,
                    "column_name": "email",
                    "transform": "trim_whitespace"
                }),
            )
            .await?;
        assert!(!err2, "c2 failed: {out2}");
        assert_eq!(out2["commitVersion"], json!(2));
        assert_eq!(out2["columnVersion"], json!(2));
        assert_eq!(out2["parentColumnVersion"], json!(1));
        assert_eq!(
            out2["isRowFilter"],
            json!(true),
            "v2 on row-filtered column MUST inherit isRowFilter=true"
        );

        // c3: score fill_null_mean (v1, built on email v2's filtered row set)
        let (err3, out3) = env
            .call_tool(
                &token,
                "clean_column",
                json!({
                    "dataset_id": dataset_id,
                    "column_name": "score",
                    "transform": "fill_null_mean"
                }),
            )
            .await?;
        assert!(!err3, "c3 failed: {out3}");
        assert_eq!(out3["commitVersion"], json!(3));

        // MCP revert_column_cleaning(email) MUST fail and leave head_commit_version == 3!
        let (err_rev, rev_msg) = env
            .call_tool(
                &token,
                "revert_column_cleaning",
                json!({
                    "dataset_id": dataset_id,
                    "column_name": "email"
                }),
            )
            .await?;
        assert!(
            err_rev,
            "revert_column_cleaning(email) MUST fail due to inherited row-filter conflict, got {rev_msg}"
        );
        assert!(
            rev_msg
                .as_str()
                .is_some_and(|m| m.contains("restore-commit")),
            "expected restore-commit error message, got {rev_msg}"
        );

        let history = env.db.get_dataset_history(user.id, dataset_id).await?;
        assert_eq!(history.head_commit_version, 3);
        assert_eq!(
            env.db
                .list_active_sidecars(user.id, dataset_id)
                .await?
                .len(),
            2
        );
        assert!(env.db.verify_audit_chain().await?);

        Ok(())
    }

    #[tokio::test]
    async fn breaker_mcp_cow_immutability_and_chained_transforms_bytes_unchanged() -> TestResult {
        let env = TempMcpEnv::create().await?;
        let user = env
            .db
            .create_user_with_starter_credits(
                "mcp.cow@example.com",
                "mcp_cow",
                "hash",
                STARTER_AI_CREDITS,
            )
            .await?;
        let token = env.jwt.issue(user.id, 3600)?;
        let csv = b"city,val\n  NYC ,1\n  LA ,2\n";
        let dataset_id = env.seed_csv_dataset(user.id, "cow.csv", csv).await?;

        let ds_before = env.db.get_dataset(user.id, dataset_id).await?;
        let base_bytes_before = env.storage.get_bytes(&ds_before.storage_key).await?;

        // v1: trim_whitespace on `city`
        let (err1, out1) = env
            .call_tool(
                &token,
                "clean_column",
                json!({
                    "dataset_id": dataset_id,
                    "column_name": "city",
                    "transform": "trim_whitespace"
                }),
            )
            .await?;
        assert!(!err1, "v1 failed: {out1}");
        let v1_key = out1["sidecar"]["storageKey"]
            .as_str()
            .ok_or("missing v1 storageKey")?
            .to_owned();
        let v1_bytes_before = env.storage.get_bytes(&v1_key).await?;

        // v2: to_lowercase on `city` -> MUST see trimmed values from v1 ("NYC" -> "nyc", NOT "  nyc ")
        let (err2, out2) = env
            .call_tool(
                &token,
                "clean_column",
                json!({
                    "dataset_id": dataset_id,
                    "column_name": "city",
                    "transform": "to_lowercase"
                }),
            )
            .await?;
        assert!(!err2, "v2 failed: {out2}");
        assert_eq!(out2["columnVersion"], json!(2));
        assert_eq!(out2["parentColumnVersion"], json!(1));
        let v2_key = out2["sidecar"]["storageKey"]
            .as_str()
            .ok_or("missing v2 storageKey")?
            .to_owned();
        assert_ne!(
            v1_key, v2_key,
            "CoW sidecar v2 MUST write to a distinct storage key"
        );

        let rows = out2["preview"]["rows"]
            .as_array()
            .ok_or("missing preview rows")?;
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["rawValue"], json!("NYC"));
        assert_eq!(rows[0]["cleanedValue"], json!("nyc"));
        assert_eq!(rows[1]["rawValue"], json!("LA"));
        assert_eq!(rows[1]["cleanedValue"], json!("la"));

        // Verify effective query via column_statistics reflects chained trimmed+lowercased values
        let (err_stats, stats_out) = env
            .call_tool(
                &token,
                "column_statistics",
                json!({
                    "dataset_id": dataset_id,
                    "column_name": "city"
                }),
            )
            .await?;
        assert!(!err_stats, "column_statistics failed: {stats_out}");
        let top_vals: Vec<&str> = stats_out["topValues"]
            .as_array()
            .ok_or("missing topValues")?
            .iter()
            .filter_map(|v| v["value"].as_str())
            .collect();
        assert!(top_vals.contains(&"nyc") && top_vals.contains(&"la"));

        // Verify base Parquet and v1 sidecar Parquet are bit-for-bit identical (SHA-256 unchanged!)
        let base_bytes_after = env.storage.get_bytes(&ds_before.storage_key).await?;
        let v1_bytes_after = env.storage.get_bytes(&v1_key).await?;
        assert_eq!(
            base_bytes_before, base_bytes_after,
            "base Parquet bytes MUST remain bit-for-bit immutable"
        );
        assert_eq!(
            v1_bytes_before, v1_bytes_after,
            "v1 sidecar Parquet bytes MUST remain bit-for-bit immutable after v2"
        );
        let ds_after = env.db.get_dataset(user.id, dataset_id).await?;
        assert_eq!(ds_before.sha256_checksum, ds_after.sha256_checksum);

        Ok(())
    }

    #[tokio::test]
    async fn breaker_mcp_cross_tenant_idor_clean_and_revert_zero_state_change() -> TestResult {
        let env = TempMcpEnv::create().await?;
        let alice = env
            .db
            .create_user_with_starter_credits(
                "mcp.alice@example.com",
                "mcp_alice",
                "hash",
                STARTER_AI_CREDITS,
            )
            .await?;
        let bob = env
            .db
            .create_user_with_starter_credits(
                "mcp.bob@example.com",
                "mcp_bob",
                "hash",
                STARTER_AI_CREDITS,
            )
            .await?;
        let alice_token = env.jwt.issue(alice.id, 3600)?;
        let bob_token = env.jwt.issue(bob.id, 3600)?;

        let csv = b"city,score\n  NYC ,10\n";
        let alice_ds = env.seed_csv_dataset(alice.id, "alice.csv", csv).await?;

        // Alice commits v1 on `city`
        let (err1, out1) = env
            .call_tool(
                &alice_token,
                "clean_column",
                json!({
                    "dataset_id": alice_ds,
                    "column_name": "city",
                    "transform": "trim_whitespace"
                }),
            )
            .await?;
        assert!(!err1, "alice clean failed: {out1}");

        // Bob attempts clean_column on Alice's dataset -> MUST fail with "dataset not found"
        let (bob_clean_err, bob_clean_msg) = env
            .call_tool(
                &bob_token,
                "clean_column",
                json!({
                    "dataset_id": alice_ds,
                    "column_name": "city",
                    "transform": "to_uppercase"
                }),
            )
            .await?;
        assert!(bob_clean_err);
        assert_eq!(bob_clean_msg, json!("dataset not found"));

        // Bob attempts revert_column_cleaning on Alice's dataset (existing & unknown columns) -> MUST fail with "dataset not found"
        for col in ["city", "does_not_exist"] {
            let (bob_rev_err, bob_rev_msg) = env
                .call_tool(
                    &bob_token,
                    "revert_column_cleaning",
                    json!({
                        "dataset_id": alice_ds,
                        "column_name": col
                    }),
                )
                .await?;
            assert!(bob_rev_err);
            assert_eq!(bob_rev_msg, json!("dataset not found"));
        }

        // Alice's commit history and sidecars MUST be completely untouched
        let history = env.db.get_dataset_history(alice.id, alice_ds).await?;
        assert_eq!(history.head_commit_version, 1);
        assert_eq!(history.commits.len(), 1);
        assert_eq!(history.sidecars.len(), 1);
        assert_eq!(
            env.db.list_active_sidecars(alice.id, alice_ds).await?.len(),
            1
        );
        assert!(env.db.verify_audit_chain().await?);

        Ok(())
    }

    #[tokio::test]
    async fn breaker_mcp_audit_chain_integrity_after_clean_conflict_and_revert() -> TestResult {
        let env = TempMcpEnv::create().await?;
        let user = env
            .db
            .create_user_with_starter_credits(
                "mcp.audit@example.com",
                "mcp_audit",
                "hash",
                STARTER_AI_CREDITS,
            )
            .await?;
        let token = env.jwt.issue(user.id, 3600)?;
        let csv = b"email,score\na@b.com,10\n,20\nc@d.com,\n";
        let dataset_id = env.seed_csv_dataset(user.id, "audit.csv", csv).await?;

        let (e1, _) = env
            .call_tool(
                &token,
                "clean_column",
                json!({ "dataset_id": dataset_id, "column_name": "email", "transform": "drop_null_rows" }),
            )
            .await?;
        assert!(!e1);
        let (e2, _) = env
            .call_tool(
                &token,
                "clean_column",
                json!({ "dataset_id": dataset_id, "column_name": "score", "transform": "fill_null_mean" }),
            )
            .await?;
        assert!(!e2);

        // Rejected conflict -> MUST log McpToolCall(isError: true) without CleanRevert
        let (e_conflict, _) = env
            .call_tool(
                &token,
                "revert_column_cleaning",
                json!({ "dataset_id": dataset_id, "column_name": "email" }),
            )
            .await?;
        assert!(e_conflict);

        // Valid revert of score
        let (e3, _) = env
            .call_tool(
                &token,
                "revert_column_cleaning",
                json!({ "dataset_id": dataset_id, "column_name": "score" }),
            )
            .await?;
        assert!(!e3);

        let logs = env.db.list_audit_logs_for_user(user.id, 50).await?;
        let clean_apply_count = logs
            .iter()
            .filter(|l| l.action == AuditAction::CleanApply)
            .count();
        let clean_revert_count = logs
            .iter()
            .filter(|l| l.action == AuditAction::CleanRevert)
            .count();
        let mcp_err_count = logs
            .iter()
            .filter(|l| {
                l.action == AuditAction::McpToolCall
                    && l.metadata_json.contains(r#""isError":true"#)
            })
            .count();

        assert_eq!(clean_apply_count, 2);
        assert_eq!(clean_revert_count, 1);
        assert_eq!(mcp_err_count, 1);
        assert!(
            env.db.verify_audit_chain().await?,
            "audit hash chain MUST remain valid after MCP clean + rejected conflict + revert"
        );

        Ok(())
    }
}
