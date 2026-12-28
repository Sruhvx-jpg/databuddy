# db-mcp

`db-mcp` provides the Streamable HTTP (HTTP POST transport for JSON-RPC messages) server for MCP (Model Context Protocol, a JSON-RPC tool interface) in Databuddy.
It exposes read and non-destructive transform tools for datasets to external language models over JSON-RPC 2.0 (a JSON remote procedure call protocol).
This crate enforces request authentication, dataset ownership checks, strict tool allow-lists, audit log records, and byte-level output limits at the server boundary.

`db-mcp` does not bind network sockets or terminate TLS (Transport Layer Security).
The API host (`apps/api`) passes bearer tokens and raw HTTP bodies into `McpServer::handle_jsonrpc_request` and returns `McpHttpResponse` to the client.
The crate delegates dataset queries to `db-stats` (`DataFusionStatsEngine`) and column transforms to `db-data-ops` (`DataOpsEngine`).
Both engines share exact behavior with the REST API.

## Features and Components

### Cargo Features

`Cargo.toml` defines no optional Cargo features:

- `None (all capabilities are compiled by default)`

### Functional Capabilities

- **Streamable HTTP Server for JSON-RPC**: `McpServer` processes `initialize`, `notifications/initialized`, `ping`, `tools/list`, and `tools/call` methods over JSON-RPC 2.0.
- **Per-Request JWT Verification**: `McpServer::authenticate` verifies each JWT (JSON Web Token, a signed bearer credential) and confirms an active user in `Database`.
- **Dataset Ownership Isolation**: `McpDatasetProvider` and `McpServer` verify that the authenticated `user_id` owns every requested `dataset_id` before any read or write.
- **Strict 7-Tool Allow-List**: `ALLOWED_MCP_TOOLS` permits seven read and overlay (non-destructive column replacement) tools and rejects destructive tools such as `delete_dataset` or `connect_database`.
- **Flat Scalar Schemas**: `tool_definitions` returns JSON Schema objects with `additionalProperties: false` and zero to five scalar properties for small language models.
- **Audit Log Persistence**: Every `tools/call` request writes an `AuditAction::McpToolCall` record, every `clean_column` call writes an `AuditAction::CleanApply` record (with `commitVersion` and `columnVersion`), and every `revert_column_cleaning` call writes an `AuditAction::CleanRevert` record.
- **16 KiB Output Limit (UTF-8 Safe)**: `cap_mcp_output` limits serialized tool text to `MAX_MCP_OUTPUT_BYTES` (`16_384` bytes) at valid UTF-8 (variable-width character encoding) boundaries.

When a tool result exceeds `MAX_MCP_OUTPUT_BYTES` (`16_384` bytes), `cap_mcp_output` uses binary search over UTF-8 character boundaries to build a valid JSON envelope.
That envelope contains `{"truncated": true, "originalBytes": <usize>, "preview": "<utf8-prefix>"}` and fits within `16_384` bytes.
If even an empty envelope exceeds `max_bytes` in `cap_mcp_output_with_limit`, the function returns `{"truncated":true}`.

### Allow-Listed MCP Tools

| Tool Name                | Purpose                                                                                               | Required Arguments                                                                   | Optional Arguments                                     |
| :----------------------- | :---------------------------------------------------------------------------------------------------- | :----------------------------------------------------------------------------------- | :----------------------------------------------------- |
| `list_datasets`          | List datasets owned by the authenticated user.                                                        | None                                                                                 | None                                                   |
| `profile_dataset`        | Compute row count, column count, schema, duplicates, and null percentage.                             | `dataset_id` (`string`, UUID)                                                        | None                                                   |
| `column_statistics`      | Compute distribution, top values, and numeric summary for one column.                                 | `dataset_id` (`string`, UUID), `column_name` (`string`)                              | `top_n` (`integer`, `1` to `50`, default `10`)         |
| `detect_outliers`        | Detect z-score (standard deviations from mean) outliers in one numeric column.                        | `dataset_id` (`string`, UUID), `column_name` (`string`)                              | `z_threshold` (`number`, `> 0`, default `3.0`)         |
| `find_duplicates`        | Find duplicate rows across all columns or within one column.                                          | `dataset_id` (`string`, UUID)                                                        | `column_name` (`string`, omit for full rows)           |
| `clean_column`           | Apply a single-column transform to an overlay sidecar (separate Parquet file for transformed values). | `dataset_id` (`string`, UUID), `column_name` (`string`), `transform` (`string` enum) | `fill_value` (`string`), `cast_target` (`string` enum) |
| `revert_column_cleaning` | Deactivate active sidecars for one column to restore raw base values.                                 | `dataset_id` (`string`, UUID), `column_name` (`string`)                              | None                                                   |

In this table, UUID means Universally Unique Identifier.
The `transform` argument in `clean_column` accepts one value from `ALLOWED_CLEANING_TRANSFORMS`: `trim_whitespace`, `to_lowercase`, `to_uppercase`, `fill_null_constant`, `fill_null_mean`, `fill_null_median`, `drop_null_rows`, `cast_type`, `flag_duplicates`, or `remove_duplicates`.
`clean_column` requires `fill_value` only when `transform` equals `fill_null_constant`.
`clean_column` requires `cast_target` only for `cast_type`, and `cast_target` accepts one value from `ALLOWED_CAST_TARGETS`: `int64`, `float64`, `utf8`, or `boolean`.
The `clean_column` handler commits each immutable sidecar atomically through `Database::commit_clean_column` and returns `commitVersion`, `columnVersion`, `parentColumnVersion`, and `isRowFilter` alongside `sidecar` and `preview`.
The `revert_column_cleaning` handler appends a `REVERT_COLUMN` commit through `Database::restore_column_version` and rejects unsafe single-column reverts of row-filtering columns when downstream cleaned columns depend on the filtered row set.

## Prerequisites

- **Rust Toolchain**: Version `1.95` or newer with Rust Edition `2024`.
- **Internal Workspace Crates**: `db-crypto`, `db-data-ops`, `db-dataset`, `db-db`, `db-stats`, and `db-storage`.
- **Tokio Runtime**: An active `tokio` asynchronous runtime (cooperative task executor).
- **Initialized State**: A connected `Database`, an `ObjectStoreBackend`, and a `JwtService` configured with a secret key.

## Quickstart and Example Usage

1. Initialize `Database`, `ObjectStoreBackend`, `DataFusionStatsEngine`, `DataOpsEngine`, and `JwtService`.
2. Wrap `Database` and `ObjectStoreBackend` in `ObjectStoreDatasetProvider`.
3. Pass all six dependencies into `McpServer::new`.
4. Issue a JWT token for a registered user with `JwtService::issue`.
5. Pass the bearer token and raw JSON-RPC request bytes to `McpServer::handle_jsonrpc_request`.
6. Match the returned `McpHttpResponse` to emit HTTP `202 Accepted` or HTTP `200 OK` JSON.

```rust
use std::sync::Arc;

use db_crypto::JwtService;
use db_data_ops::DataOpsEngine;
use db_db::{Database, STARTER_AI_CREDITS};
use db_mcp::{McpError, McpHttpResponse, McpServer, ObjectStoreDatasetProvider};
use db_stats::DataFusionStatsEngine;
use db_storage::ObjectStoreBackend;
use serde_json::json;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let db_path = std::env::temp_dir().join("databuddy-mcp-example.sqlite");
    let db_url = format!("sqlite://{}", db_path.display());
    let db = Database::connect(&db_url).await?;

    let storage = Arc::new(ObjectStoreBackend::in_memory());
    let stats = Arc::new(DataFusionStatsEngine::new(64 * 1024 * 1024, 10_000));
    let data_ops = Arc::new(DataOpsEngine::new(10_000));
    let jwt = Arc::new(JwtService::new(
        b"example-mcp-jwt-secret-key-32bytes!".to_vec(),
    )?);
    let provider = Arc::new(ObjectStoreDatasetProvider::new(
        db.clone(),
        Arc::clone(&storage),
    ));

    let server = McpServer::new(
        db.clone(),
        storage,
        stats,
        data_ops,
        Arc::clone(&jwt),
        provider,
    );

    let user = db
        .create_user_with_starter_credits(
            "analyst@example.com",
            "analyst",
            "password-hash",
            STARTER_AI_CREDITS,
        )
        .await?;
    let token = jwt.issue(user.id, 3600)?;

    let body = serde_json::to_vec(&json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/list",
        "params": {}
    }))?;

    match server.handle_jsonrpc_request(Some(&token), &body).await {
        Ok(McpHttpResponse::Json(payload)) => {
            println!("{payload}");
        }
        Ok(McpHttpResponse::Accepted) => {
            // Return HTTP 202 Accepted with an empty body for notifications.
        }
        Err(McpError::Unauthorized) => {
            return Err("unauthorized MCP request".into());
        }
        Err(err) => return Err(err.into()),
    }

    Ok(())
}
```

## Public API and Error Reference

### Core Server and Provider Types

- **`McpServer`**: Streamable HTTP JSON-RPC 2.0 server with `new`, `authenticate`, and `handle_jsonrpc_request`.
- **`McpHttpResponse`**: HTTP response enum with `Accepted` (HTTP `202`) and `Json(Value)` (HTTP `200`).
- **`McpDatasetProvider`**: Async trait with `load_dataset` that returns `BoxFuture<'a, Result<LoadedMcpDataset, McpError>>`.
- **`ObjectStoreDatasetProvider`**: Default `McpDatasetProvider` created with `ObjectStoreDatasetProvider::new` for internal datasets in `ObjectStoreBackend`.
- **`LoadedMcpDataset`**: Struct with `dataset` (`DatasetRecord`), `base_parquet` (`Vec<u8>`), and `active_sidecars` (`Vec<ActiveSidecar>`).
- **`BoxFuture<'a, T>`**: Type alias for `Pin<Box<dyn Future<Output = T> + Send + 'a>>`.

### Catalog and Output Helpers

- **`McpToolDefinition`**: Struct with `name`, `description`, and `input_schema` (camelCase JSON field names).
- **`McpToolDescriptor`**: Struct with `name` and `description` for compact tool summaries.
- **`tool_definitions()`**: Returns `Vec<McpToolDefinition>` with all seven allow-listed flat schemas.
- **`tool_descriptors()`**: Returns `Vec<McpToolDescriptor>` aligned with `ALLOWED_MCP_TOOLS`.
- **`validate_tool_name(name)`**: Returns `Ok(())` for allow-listed tools or `Err(McpError::DisallowedTool)` for all other names.
- **`cap_mcp_output(value)`**: Serializes a JSON value and truncates outputs above `MAX_MCP_OUTPUT_BYTES` at UTF-8 boundaries.
- **`cap_mcp_output_with_limit(value, max_bytes)`**: Serializes a JSON value under an explicit byte ceiling.
- **`parse_cleaning_operation`**: Re-exported parser from `db-data-ops` for scalar `clean_column` arguments.

### Exported Constants

- **`ALLOWED_MCP_TOOLS`**: `[&str; 7]` array with the seven permitted tool names.
- **`ALLOWED_CLEANING_TRANSFORMS`**: Re-exported array of ten valid `transform` values for `clean_column`.
- **`ALLOWED_CAST_TARGETS`**: Re-exported array of four valid `cast_target` values for `cast_type`.
- **`MAX_MCP_OUTPUT_BYTES`**: `16_384` bytes (`16` KiB).
- **`MCP_PROTOCOL_VERSION`**: `"2025-03-26"`.
- **`MCP_SERVER_NAME`**: `"databuddy-mcp"`.
- **`MCP_SERVER_VERSION`**: `"0.1.0"`.

### `McpError` and JSON-RPC Error Codes

| `McpError` Variant       | Trigger Condition                                                         | HTTP / JSON-RPC Behavior                                                     |
| :----------------------- | :------------------------------------------------------------------------ | :--------------------------------------------------------------------------- |
| `Unauthorized`           | Bearer token is absent, invalid, expired, or maps to no active user.      | `handle_jsonrpc_request` returns `Err(McpError::Unauthorized)`.              |
| `DisallowedTool(String)` | Tool name is not in `ALLOWED_MCP_TOOLS`.                                  | `tools/call` returns JSON-RPC error `-32601`.                                |
| `InvalidParams(String)`  | Bad UUID, empty column, invalid bounds, unknown column, or query timeout. | `tools/call` returns `isError: true` with safe message.                      |
| `DatasetNotFound`        | Dataset does not exist or belongs to another user.                        | `tools/call` returns `isError: true` with `"dataset not found"`.             |
| `Internal(String)`       | Database, object storage, or DataFusion engine error.                     | `tools/call` returns `isError: true` with `"internal tool execution error"`. |

`McpServer::handle_jsonrpc_request` also returns JSON-RPC error objects inside `McpHttpResponse::Json` for protocol failures.
Error `-32700` indicates malformed JSON input.
Error `-32600` indicates a `jsonrpc` field other than `"2.0"`.
Error `-32601` indicates an unknown JSON-RPC method or a disallowed tool name.
Error `-32602` indicates invalid `tools/call` wrapper parameters or non-object `arguments`.

## Safety and Security Invariants

> **CAUTION:** Every `McpDatasetProvider` implementation must verify `user_id` ownership before it loads bytes, or cross-tenant data exposure can occur.

`crates/db-mcp/src/lib.rs` enforces `#![forbid(unsafe_code)]`, so this crate contains zero `unsafe` Rust code.
Every call to `McpServer::handle_jsonrpc_request` runs `McpServer::authenticate` before it parses JSON or dispatches any method, even for `initialize` and `ping`.
`ObjectStoreDatasetProvider` and `McpServer` verify `dataset.user_id == auth_user_id` on every dataset access, and `clean_column` and `revert_column_cleaning` scope mutations by `auth_user_id`.
If `db.append_audit_log` fails during `tools/call`, `McpServer` discards the tool result and returns an error so unlogged executions never reach callers.
`ObjectStoreDatasetProvider` validates every active sidecar Parquet buffer up to `52_428_800` bytes with `inspect_and_validate_parquet` before query execution.
