use std::fmt;
use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use datafusion::execution::memory_pool::GreedyMemoryPool;
use datafusion::execution::runtime_env::RuntimeEnvBuilder;
use datafusion::prelude::{SessionConfig, SessionContext};
use db_storage::DatasetObjectStore;
use uuid::Uuid;

use crate::cleaning::{apply_cleaning_operation, compute_sidecar_diff};
use crate::loader::{infer_sidecar_from_bytes, load_effective_dataset};
use crate::stats::{
    compute_column_statistics, compute_correlation_matrix, compute_duplicates, compute_outliers,
    compute_profile,
};
use crate::types::{
    ActiveSidecar, CleaningOperation, CleaningOutcome, CleaningPreview, ColumnStatistics,
    CorrelationMatrix, DatasetProfile, DuplicateSummary, OutlierSummary, StatsEngine, StatsError,
};

/// Bounded Apache DataFusion 56.0 statistics and non-destructive sidecar cleaning engine.
///
/// Every query runs inside a fresh `SessionContext` bounded by a `GreedyMemoryPool` and
/// `tokio::time::timeout`, using strictly typed DataFrame / `Expr` APIs (zero raw SQL).
#[derive(Debug, Clone)]
pub struct DataFusionStatsEngine {
    memory_limit_bytes: usize,
    query_timeout_ms: u64,
}

impl DataFusionStatsEngine {
    /// Creates a new bounded statistics engine with explicit memory and timeout limits.
    #[must_use]
    pub fn new(memory_limit_bytes: usize, query_timeout_ms: u64) -> Self {
        Self {
            memory_limit_bytes: memory_limit_bytes.max(1),
            query_timeout_ms,
        }
    }

    /// Configured DataFusion `GreedyMemoryPool` limit in bytes.
    #[must_use]
    pub fn memory_limit_bytes(&self) -> usize {
        self.memory_limit_bytes
    }

    /// Configured execution timeout per operation in milliseconds.
    #[must_use]
    pub fn query_timeout_ms(&self) -> u64 {
        self.query_timeout_ms
    }

    fn build_session_context(&self) -> Result<SessionContext, StatsError> {
        let runtime_env = RuntimeEnvBuilder::new()
            .with_memory_pool(Arc::new(GreedyMemoryPool::new(self.memory_limit_bytes)))
            .build_arc()
            .map_err(|err| {
                StatsError::Engine(format!("failed to build bounded DataFusion runtime: {err}"))
            })?;
        let config = SessionConfig::new().with_target_partitions(1);
        Ok(SessionContext::new_with_config_rt(config, runtime_env))
    }

    pub(crate) async fn run_bounded<F, T>(&self, fut: F) -> Result<T, StatsError>
    where
        F: Future<Output = Result<T, StatsError>>,
    {
        tokio::time::timeout(Duration::from_millis(self.query_timeout_ms), fut)
            .await
            .map_err(|_| StatsError::Timeout)?
    }

    /// Profiles a Parquet dataset (and optional active cleaning sidecars) directly from its
    /// runtime footer schema without mutating the base Parquet bytes.
    pub async fn profile_dataset_bytes(
        &self,
        dataset_id: Uuid,
        base_bytes: &[u8],
        sidecars: &[ActiveSidecar],
    ) -> Result<DatasetProfile, StatsError> {
        self.run_bounded(async {
            let dataset = load_effective_dataset(base_bytes, sidecars)?;
            let ctx = self.build_session_context()?;
            compute_profile(&ctx, dataset_id, &dataset).await
        })
        .await
    }

    /// Computes distribution, top-N frequencies, and (when numeric) summary & outlier statistics
    /// for a validated visible column.
    pub async fn column_statistics(
        &self,
        dataset_id: Uuid,
        base_bytes: &[u8],
        sidecars: &[ActiveSidecar],
        column_name: &str,
        top_n: usize,
    ) -> Result<ColumnStatistics, StatsError> {
        self.run_bounded(async {
            let dataset = load_effective_dataset(base_bytes, sidecars)?;
            let ctx = self.build_session_context()?;
            compute_column_statistics(&ctx, dataset_id, &dataset, column_name, top_n).await
        })
        .await
    }

    /// Computes pairwise Pearson correlation coefficients across all visible numeric columns.
    pub async fn correlation_matrix(
        &self,
        dataset_id: Uuid,
        base_bytes: &[u8],
        sidecars: &[ActiveSidecar],
    ) -> Result<CorrelationMatrix, StatsError> {
        self.run_bounded(async {
            let dataset = load_effective_dataset(base_bytes, sidecars)?;
            let ctx = self.build_session_context()?;
            compute_correlation_matrix(&ctx, dataset_id, &dataset).await
        })
        .await
    }

    /// Detects z-score outliers (`|x - mean| / std_dev > z_threshold`) in a validated numeric
    /// column, returning the total outlier count and up to 50 sample `__row_id`s.
    pub async fn detect_outliers(
        &self,
        dataset_id: Uuid,
        base_bytes: &[u8],
        sidecars: &[ActiveSidecar],
        column_name: &str,
        z_threshold: f64,
    ) -> Result<OutlierSummary, StatsError> {
        self.run_bounded(async {
            let dataset = load_effective_dataset(base_bytes, sidecars)?;
            let ctx = self.build_session_context()?;
            compute_outliers(&ctx, dataset_id, &dataset, column_name, z_threshold).await
        })
        .await
    }

    /// Finds duplicate rows across all visible columns or a single validated column, returning
    /// the duplicate row count and up to 50 sample duplicate `__row_id`s.
    pub async fn find_duplicates(
        &self,
        dataset_id: Uuid,
        base_bytes: &[u8],
        sidecars: &[ActiveSidecar],
        column_name: Option<&str>,
    ) -> Result<DuplicateSummary, StatsError> {
        self.run_bounded(async {
            let dataset = load_effective_dataset(base_bytes, sidecars)?;
            let ctx = self.build_session_context()?;
            compute_duplicates(&ctx, dataset_id, &dataset, column_name).await
        })
        .await
    }

    /// Executes a non-destructive single-column cleaning operation and produces compact 2-column
    /// sidecar Parquet bytes `(__row_id, <column_name>_clean)` plus a diff preview.
    pub async fn clean_column(
        &self,
        base_bytes: &[u8],
        sidecars: &[ActiveSidecar],
        column_name: &str,
        op: &CleaningOperation,
    ) -> Result<CleaningOutcome, StatsError> {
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
    ) -> Result<CleaningPreview, StatsError> {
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

/// Object-store-backed adapter implementing `StatsEngine` over `DataFusionStatsEngine` and
/// `db_storage::DatasetObjectStore`.
#[derive(Clone)]
pub struct ObjectStoreStatsEngine {
    engine: DataFusionStatsEngine,
    store: Arc<dyn DatasetObjectStore>,
}

impl fmt::Debug for ObjectStoreStatsEngine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ObjectStoreStatsEngine")
            .field("engine", &self.engine)
            .finish_non_exhaustive()
    }
}

impl ObjectStoreStatsEngine {
    /// Creates an object-store-backed stats engine wrapping `engine` and `store`.
    #[must_use]
    pub fn new(engine: DataFusionStatsEngine, store: Arc<dyn DatasetObjectStore>) -> Self {
        Self { engine, store }
    }

    /// Returns a reference to the underlying bounded `DataFusionStatsEngine`.
    #[must_use]
    pub fn engine(&self) -> &DataFusionStatsEngine {
        &self.engine
    }

    /// Returns a reference to the underlying `DatasetObjectStore`.
    #[must_use]
    pub fn store(&self) -> &Arc<dyn DatasetObjectStore> {
        &self.store
    }
}

#[async_trait]
impl StatsEngine for ObjectStoreStatsEngine {
    async fn profile_dataset(
        &self,
        dataset_id: Uuid,
        base_storage_key: &str,
        sidecar_keys: &[String],
    ) -> Result<DatasetProfile, StatsError> {
        let base_bytes = self
            .store
            .get_bytes(base_storage_key)
            .await
            .map_err(|err| StatsError::Engine(format!("failed to fetch base dataset: {err}")))?;

        let mut sidecars = Vec::with_capacity(sidecar_keys.len());
        for key in sidecar_keys {
            let sc_bytes = self.store.get_bytes(key).await.map_err(|err| {
                StatsError::Engine(format!("failed to fetch sidecar `{key}`: {err}"))
            })?;
            sidecars.push(infer_sidecar_from_bytes(sc_bytes)?);
        }

        self.engine
            .profile_dataset_bytes(dataset_id, &base_bytes, &sidecars)
            .await
    }
}
