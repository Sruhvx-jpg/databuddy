use thiserror::Error;

/// Shared dataset overlay, schema validation, and execution error boundary.
#[derive(Debug, Error)]
pub enum DatasetError {
    #[error("column `{0}` does not exist in dataset schema")]
    UnknownColumn(String),
    #[error("invalid operation: {0}")]
    InvalidOperation(String),
    #[error("query execution timed out")]
    Timeout,
    #[error("dataset engine error: {0}")]
    Engine(String),
}
