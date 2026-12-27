use std::future::Future;
use std::time::Duration;

use db_dataset::{ActiveSidecar, load_effective_dataset};
use uuid::Uuid;

use crate::cleaning::{apply_cleaning_operation, compute_sidecar_diff};
use crate::types::{CleaningOperation, CleaningOutcome, CleaningPreview, DataOpsError};

/// Bounded non-destructive data operations engine executing Arrow/Parquet sidecar transforms
/// and row-level diff previews with timeout isolation.
#[derive(Debug, Clone)]
pub struct DataOpsEngine {
    query_timeout_ms: u64,
}

impl DataOpsEngine {
    /// Creates a new bounded data operations engine with an explicit timeout limit in milliseconds.
    #[must_use]
    pub fn new(query_timeout_ms: u64) -> Self {
        Self { query_timeout_ms }
    }

    /// Configured execution timeout per operation in milliseconds.
    #[must_use]
    pub fn query_timeout_ms(&self) -> u64 {
        self.query_timeout_ms
    }

    /// Executes an async operation bounded by `self.query_timeout_ms`.
    pub async fn run_bounded<F, T>(&self, fut: F) -> Result<T, DataOpsError>
    where
        F: Future<Output = Result<T, DataOpsError>>,
    {
        tokio::time::timeout(Duration::from_millis(self.query_timeout_ms), fut)
            .await
            .map_err(|_| DataOpsError::Timeout)?
    }

    /// Executes a non-destructive single-column cleaning operation and produces compact 2-column
    /// sidecar Parquet bytes `(__row_id, <column_name>_clean)` plus a diff preview.
    pub async fn clean_column(
        &self,
        base_bytes: &[u8],
        sidecars: &[ActiveSidecar],
        column_name: &str,
        op: &CleaningOperation,
    ) -> Result<CleaningOutcome, DataOpsError> {
        self.run_bounded(async {
            let dataset = load_effective_dataset(base_bytes, sidecars)?;
            apply_cleaning_operation(&dataset, column_name, op)
        })
        .await
    }

    /// Compares raw base Parquet column values against a cleaning sidecar aligned by `__row_id`
    /// (synthesizing deterministic scan-order `0..N` for external Parquet without `__row_id`).
    #[allow(clippy::too_many_arguments)]
    pub async fn preview_sidecar_diff(
        &self,
        dataset_id: Uuid,
        base_bytes: &[u8],
        column_name: &str,
        sidecar_id: Uuid,
        transform: &str,
        sidecar_bytes: &[u8],
        limit: usize,
    ) -> Result<CleaningPreview, DataOpsError> {
        self.run_bounded(async {
            compute_sidecar_diff(
                dataset_id,
                base_bytes,
                column_name,
                sidecar_id,
                transform,
                sidecar_bytes,
                limit,
            )
        })
        .await
    }
}
