#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};
use thiserror::Error;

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
    use super::*;

    #[test]
    fn disallowed_destructive_tools_are_rejected() {
        assert!(validate_tool_name("profile_dataset").is_ok());
        assert!(validate_tool_name("clean_column").is_ok());
        assert!(validate_tool_name("delete_dataset").is_err());
        assert!(validate_tool_name("connect_database").is_err());
    }
}
