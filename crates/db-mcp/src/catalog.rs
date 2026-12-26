use db_stats::CleaningOperation;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{ALLOWED_MCP_TOOLS, McpToolDescriptor};

/// Streamable HTTP MCP protocol version advertised during `initialize`.
pub const MCP_PROTOCOL_VERSION: &str = "2025-03-26";

/// MCP server name advertised during `initialize`.
pub const MCP_SERVER_NAME: &str = "databuddy-mcp";

/// MCP server version advertised during `initialize`.
pub const MCP_SERVER_VERSION: &str = "0.1.0";

/// Hard upper bound (in UTF-8 bytes) for serialized JSON text returned in `content[0].text`.
pub const MAX_MCP_OUTPUT_BYTES: usize = 16_384;

/// Allowed non-destructive cleaning transform identifiers aligned 1:1 with `@databuddy/contracts`.
pub const ALLOWED_CLEANING_TRANSFORMS: [&str; 10] = [
    "trim_whitespace",
    "to_lowercase",
    "to_uppercase",
    "fill_null_constant",
    "fill_null_mean",
    "fill_null_median",
    "drop_null_rows",
    "cast_type",
    "flag_duplicates",
    "remove_duplicates",
];

/// Allowed cast target types for `cast_type` aligned 1:1 with `@databuddy/contracts`.
pub const ALLOWED_CAST_TARGETS: [&str; 4] = ["int64", "float64", "utf8", "boolean"];

/// Flat small-LLM-friendly MCP tool definition exposed by `tools/list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpToolDefinition {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
}

/// Returns the strictly non-destructive 7-tool MCP catalog with flat JSON Schemas
/// (`additionalProperties: false`, 0–5 scalar properties, strict enums) for 3B–8B LLMs.
#[must_use]
pub fn tool_definitions() -> Vec<McpToolDefinition> {
    vec![
        McpToolDefinition {
            name: "list_datasets".to_owned(),
            description: "List datasets owned by the authenticated user.".to_owned(),
            input_schema: json!({
                "type": "object",
                "properties": {},
                "required": [],
                "additionalProperties": false
            }),
        },
        McpToolDefinition {
            name: "profile_dataset".to_owned(),
            description: "Compute row count, column count, schema, duplicates, and missing percentage for a dataset.".to_owned(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "dataset_id": {
                        "type": "string",
                        "description": "UUID of the dataset to profile."
                    }
                },
                "required": ["dataset_id"],
                "additionalProperties": false
            }),
        },
        McpToolDefinition {
            name: "column_statistics".to_owned(),
            description: "Compute distribution, top values, and numeric summary statistics for one dataset column.".to_owned(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "dataset_id": {
                        "type": "string",
                        "description": "UUID of the dataset."
                    },
                    "column_name": {
                        "type": "string",
                        "description": "Name of the column to analyze."
                    },
                    "top_n": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 50,
                        "description": "Maximum number of frequent values to return (default 10)."
                    }
                },
                "required": ["dataset_id", "column_name"],
                "additionalProperties": false
            }),
        },
        McpToolDefinition {
            name: "detect_outliers".to_owned(),
            description: "Detect z-score outliers in a single numeric column.".to_owned(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "dataset_id": {
                        "type": "string",
                        "description": "UUID of the dataset."
                    },
                    "column_name": {
                        "type": "string",
                        "description": "Name of the numeric column to inspect."
                    },
                    "z_threshold": {
                        "type": "number",
                        "exclusiveMinimum": 0,
                        "description": "Positive z-score threshold above which rows are flagged as outliers (default 3.0)."
                    }
                },
                "required": ["dataset_id", "column_name"],
                "additionalProperties": false
            }),
        },
        McpToolDefinition {
            name: "find_duplicates".to_owned(),
            description: "Find duplicate rows across all columns or within a single column.".to_owned(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "dataset_id": {
                        "type": "string",
                        "description": "UUID of the dataset."
                    },
                    "column_name": {
                        "type": "string",
                        "description": "Optional column name to check for duplicates; omit to check full rows."
                    }
                },
                "required": ["dataset_id"],
                "additionalProperties": false
            }),
        },
        McpToolDefinition {
            name: "clean_column".to_owned(),
            description: "Apply a non-destructive single-column cleaning transform stored as an overlay sidecar.".to_owned(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "dataset_id": {
                        "type": "string",
                        "description": "UUID of the dataset."
                    },
                    "column_name": {
                        "type": "string",
                        "description": "Name of the column to clean."
                    },
                    "transform": {
                        "type": "string",
                        "enum": ALLOWED_CLEANING_TRANSFORMS,
                        "description": "Non-destructive cleaning transform to apply."
                    },
                    "fill_value": {
                        "type": "string",
                        "description": "Constant replacement value required only when transform is fill_null_constant."
                    },
                    "cast_target": {
                        "type": "string",
                        "enum": ALLOWED_CAST_TARGETS,
                        "description": "Target data type required only when transform is cast_type."
                    }
                },
                "required": ["dataset_id", "column_name", "transform"],
                "additionalProperties": false
            }),
        },
        McpToolDefinition {
            name: "revert_column_cleaning".to_owned(),
            description: "Deactivate the active cleaning sidecar for a column to restore raw values.".to_owned(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "dataset_id": {
                        "type": "string",
                        "description": "UUID of the dataset."
                    },
                    "column_name": {
                        "type": "string",
                        "description": "Name of the column to revert to raw base values."
                    }
                },
                "required": ["dataset_id", "column_name"],
                "additionalProperties": false
            }),
        },
    ]
}

/// Returns compact `McpToolDescriptor` summaries matching `ALLOWED_MCP_TOOLS`.
#[must_use]
pub fn tool_descriptors() -> Vec<McpToolDescriptor> {
    let defs = tool_definitions();
    debug_assert_eq!(defs.len(), ALLOWED_MCP_TOOLS.len());
    defs.into_iter()
        .map(|def| McpToolDescriptor {
            name: def.name,
            description: def.description,
        })
        .collect()
}

/// Parses and validates a non-destructive cleaning transform specification shared by REST & MCP.
pub fn parse_cleaning_operation(
    transform: &str,
    fill_value: Option<String>,
    cast_target: Option<String>,
) -> Result<CleaningOperation, String> {
    match transform.trim() {
        "trim_whitespace" => Ok(CleaningOperation::TrimWhitespace),
        "to_lowercase" => Ok(CleaningOperation::ToLowercase),
        "to_uppercase" => Ok(CleaningOperation::ToUppercase),
        "fill_null_constant" => {
            let value = fill_value.ok_or_else(|| {
                "fill_value is required when transform is `fill_null_constant`".to_owned()
            })?;
            Ok(CleaningOperation::FillNullConstant { fill_value: value })
        }
        "fill_null_mean" => Ok(CleaningOperation::FillNullMean),
        "fill_null_median" => Ok(CleaningOperation::FillNullMedian),
        "drop_null_rows" => Ok(CleaningOperation::DropNullRows),
        "cast_type" => {
            let target = cast_target.ok_or_else(|| {
                "cast_target is required when transform is `cast_type`".to_owned()
            })?;
            let normalized = target.trim().to_ascii_lowercase();
            if !ALLOWED_CAST_TARGETS.contains(&normalized.as_str()) {
                return Err(format!(
                    "unsupported cast_target `{target}`; expected one of: {}",
                    ALLOWED_CAST_TARGETS.join(", ")
                ));
            }
            Ok(CleaningOperation::CastType {
                cast_target: normalized,
            })
        }
        "flag_duplicates" => Ok(CleaningOperation::FlagDuplicates),
        "remove_duplicates" => Ok(CleaningOperation::RemoveDuplicates),
        other => Err(format!(
            "unsupported cleaning transform `{other}`; expected one of: {}",
            ALLOWED_CLEANING_TRANSFORMS.join(", ")
        )),
    }
}

/// Serializes `value` as compact JSON, capping output strictly to `MAX_MCP_OUTPUT_BYTES`.
///
/// If the serialized representation exceeds `MAX_MCP_OUTPUT_BYTES`, returns a valid JSON envelope
/// `{ "truncated": true, "originalBytes": <usize>, "preview": "<utf8-prefix>" }` guaranteed to
/// fit within `MAX_MCP_OUTPUT_BYTES`.
#[must_use]
pub fn cap_mcp_output(value: &Value) -> String {
    cap_mcp_output_with_limit(value, MAX_MCP_OUTPUT_BYTES)
}

/// Serializes `value` with an explicit byte limit (useful for deterministic unit tests).
#[must_use]
pub fn cap_mcp_output_with_limit(value: &Value, max_bytes: usize) -> String {
    let serialized = serde_json::to_string(value).unwrap_or_else(|_| "{}".to_owned());
    if serialized.len() <= max_bytes {
        return serialized;
    }

    let original_bytes = serialized.len();
    let empty_envelope = build_truncated_envelope(original_bytes, "");
    if empty_envelope.len() >= max_bytes {
        return r#"{"truncated":true}"#.to_owned();
    }

    // Collect valid UTF-8 byte boundary indices up to `max_bytes` so binary search never splits a char.
    let mut boundaries: Vec<usize> = serialized
        .char_indices()
        .map(|(idx, _)| idx)
        .take_while(|&idx| idx <= max_bytes)
        .collect();
    if serialized.len() <= max_bytes {
        boundaries.push(serialized.len());
    }

    let mut lo = 0_usize;
    let mut hi = boundaries.len();
    let mut best = empty_envelope;

    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        let end = boundaries[mid];
        let candidate = build_truncated_envelope(original_bytes, &serialized[..end]);
        if candidate.len() <= max_bytes {
            best = candidate;
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }

    best
}

fn build_truncated_envelope(original_bytes: usize, preview: &str) -> String {
    serde_json::to_string(&json!({
        "truncated": true,
        "originalBytes": original_bytes,
        "preview": preview
    }))
    .unwrap_or_else(|_| r#"{"truncated":true}"#.to_owned())
}
