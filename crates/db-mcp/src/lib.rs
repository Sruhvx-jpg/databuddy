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
    use std::path::PathBuf;
    use std::sync::Arc;

    use db_crypto::JwtService;
    use db_db::{Database, STARTER_AI_CREDITS};
    use db_stats::DataFusionStatsEngine;
    use db_storage::ObjectStoreBackend;
    use serde_json::{Value, json};
    use uuid::Uuid;

    use super::*;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    struct TempMcpEnv {
        db_path: PathBuf,
        db: Database,
        jwt: Arc<JwtService>,
        server: McpServer,
    }

    impl TempMcpEnv {
        async fn create() -> Result<Self, Box<dyn std::error::Error>> {
            let db_path =
                std::env::temp_dir().join(format!("databuddy-mcp-unit-{}.sqlite", Uuid::new_v4()));
            let url = format!("sqlite://{}", db_path.display());
            let db = Database::connect(&url).await?;
            let storage = Arc::new(ObjectStoreBackend::in_memory());
            let stats = Arc::new(DataFusionStatsEngine::new(64 * 1024 * 1024, 10_000));
            let jwt = Arc::new(JwtService::new(
                b"unit-test-mcp-jwt-secret-key-32bytes!".to_vec(),
            )?);
            let provider = Arc::new(ObjectStoreDatasetProvider::new(
                db.clone(),
                Arc::clone(&storage),
            ));
            let server = McpServer::new(db.clone(), storage, stats, Arc::clone(&jwt), provider);
            Ok(Self {
                db_path,
                db,
                jwt,
                server,
            })
        }
    }

    impl Drop for TempMcpEnv {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.db_path);
            let _ = std::fs::remove_file(format!("{}-wal", self.db_path.display()));
            let _ = std::fs::remove_file(format!("{}-shm", self.db_path.display()));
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
}
