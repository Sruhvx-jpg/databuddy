use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use sqlx::{Row, SqliteConnection};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::pool::{format_timestamp, map_sqlx_error, parse_timestamp, parse_uuid};
use crate::resources::{CleaningSidecarRecord, sidecar_from_row};
use crate::{Database, DbError};

const ROW_FILTER_RESTORE_CONFLICT_MSG: &str = "Cannot restore a row-filtering column independently while other cleaned columns depend on its row set. Use restore-commit to roll back the full dataset snapshot safely.";

/// Canonical append-only action recorded in `dataset_commits`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DatasetCommitAction {
    ApplyClean,
    RestoreColumn,
    RestoreCommit,
    RevertColumn,
}

impl DatasetCommitAction {
    /// Returns the canonical SQLite storage representation.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ApplyClean => "APPLY_CLEAN",
            Self::RestoreColumn => "RESTORE_COLUMN",
            Self::RestoreCommit => "RESTORE_COMMIT",
            Self::RevertColumn => "REVERT_COLUMN",
        }
    }

    /// Parses a stored SQLite `dataset_commits.action` value.
    pub fn from_db_str(raw: &str) -> Result<Self, DbError> {
        match raw {
            "APPLY_CLEAN" => Ok(Self::ApplyClean),
            "RESTORE_COLUMN" => Ok(Self::RestoreColumn),
            "RESTORE_COMMIT" => Ok(Self::RestoreCommit),
            "REVERT_COLUMN" => Ok(Self::RevertColumn),
            other => Err(DbError::Internal(format!(
                "unknown dataset commit action `{other}`"
            ))),
        }
    }
}

/// Snapshot manifest entry recording which immutable sidecar is active for a column at a commit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DatasetCommitColumnEntry {
    pub dataset_id: Uuid,
    pub commit_version: i64,
    pub column_name: String,
    pub sidecar_id: Uuid,
    pub column_version: i64,
    pub is_row_filter: bool,
    pub applied_at_commit: i64,
}

/// Append-only dataset commit record with its exact active column manifest snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DatasetCommitRecord {
    pub id: Uuid,
    pub dataset_id: Uuid,
    pub user_id: Uuid,
    pub commit_version: i64,
    pub parent_commit_version: i64,
    pub action: DatasetCommitAction,
    pub target_column: Option<String>,
    pub sidecar_id: Option<Uuid>,
    pub restored_from_commit: Option<i64>,
    pub restored_from_column_version: Option<i64>,
    pub summary_json: String,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    pub columns: Vec<DatasetCommitColumnEntry>,
}

/// Full dataset version history: atomic HEAD pointer, commits (`commit_version DESC`),
/// and immutable sidecars (`column_name ASC, column_version ASC`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DatasetHistoryRecord {
    pub dataset_id: Uuid,
    pub head_commit_version: i64,
    pub commits: Vec<DatasetCommitRecord>,
    pub sidecars: Vec<CleaningSidecarRecord>,
}

/// Input parameters for atomically committing a new immutable column cleaning sidecar.
#[derive(Debug, Clone)]
pub struct CommitCleanColumnInput {
    pub sidecar_id: Uuid,
    pub dataset_id: Uuid,
    pub user_id: Uuid,
    pub column_name: String,
    pub transform: String,
    pub params_json: String,
    pub storage_key: String,
    pub is_row_filter: bool,
    pub summary_json: String,
}

impl Database {
    /// Atomically persists a new immutable column sidecar, appends a `dataset_commits` entry,
    /// writes the full active manifest snapshot into `dataset_commit_columns`, and advances
    /// `datasets.head_commit_version` inside one `BEGIN IMMEDIATE` transaction.
    pub async fn commit_clean_column(
        &self,
        input: CommitCleanColumnInput,
    ) -> Result<(CleaningSidecarRecord, DatasetCommitRecord), DbError> {
        let now = OffsetDateTime::now_utc();
        let now_str = format_timestamp(now)?;
        let commit_id = Uuid::new_v4();

        let mut tx = self
            .pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(map_sqlx_error)?;

        let head_commit_version =
            fetch_dataset_head_tx(&mut tx, input.user_id, input.dataset_id).await?;

        if input.column_name.trim().is_empty() {
            return Err(DbError::InvalidState(
                "column_name cannot be empty".to_owned(),
            ));
        }
        if input.transform.trim().is_empty() {
            return Err(DbError::InvalidState(
                "transform cannot be empty".to_owned(),
            ));
        }
        if input.storage_key.trim().is_empty() {
            return Err(DbError::InvalidState(
                "storage_key cannot be empty".to_owned(),
            ));
        }

        let next_commit_version = head_commit_version + 1;

        let current_manifest =
            load_manifest_at_commit_tx(&mut tx, input.dataset_id, head_commit_version).await?;

        let max_col_ver: i64 = sqlx::query(
            "SELECT COALESCE(MAX(column_version), 0) AS max_ver
             FROM cleaning_sidecars
             WHERE dataset_id = ?1 AND column_name = ?2",
        )
        .bind(input.dataset_id.to_string())
        .bind(&input.column_name)
        .fetch_one(&mut *tx)
        .await
        .map_err(map_sqlx_error)?
        .try_get("max_ver")
        .map_err(map_sqlx_error)?;

        let next_column_version = max_col_ver + 1;
        let parent_entry = current_manifest
            .iter()
            .find(|entry| entry.column_name == input.column_name);
        let parent_column_version = parent_entry.map_or(0, |entry| entry.column_version);
        let parent_is_row_filter = parent_entry.is_some_and(|entry| entry.is_row_filter);
        let effective_is_row_filter = input.is_row_filter
            || matches!(
                input.transform.trim(),
                "drop_null_rows" | "remove_duplicates"
            )
            || parent_is_row_filter;
        let is_row_filter_int = i64::from(effective_is_row_filter);

        sqlx::query(
            "UPDATE cleaning_sidecars
             SET active = 0
             WHERE dataset_id = ?1 AND user_id = ?2 AND column_name = ?3 AND active = 1",
        )
        .bind(input.dataset_id.to_string())
        .bind(input.user_id.to_string())
        .bind(&input.column_name)
        .execute(&mut *tx)
        .await
        .map_err(map_sqlx_error)?;

        sqlx::query(
            "INSERT INTO cleaning_sidecars (
                 id, dataset_id, user_id, column_name, transform, storage_key, active, created_at,
                 column_version, parent_column_version, params_json, is_row_filter, created_commit_version
             )
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, ?7, ?8, ?9, ?10, ?11, ?12)",
        )
        .bind(input.sidecar_id.to_string())
        .bind(input.dataset_id.to_string())
        .bind(input.user_id.to_string())
        .bind(&input.column_name)
        .bind(&input.transform)
        .bind(&input.storage_key)
        .bind(&now_str)
        .bind(next_column_version)
        .bind(parent_column_version)
        .bind(&input.params_json)
        .bind(is_row_filter_int)
        .bind(next_commit_version)
        .execute(&mut *tx)
        .await
        .map_err(map_sqlx_error)?;

        sqlx::query(
            "INSERT INTO dataset_commits (
                 id, dataset_id, user_id, commit_version, parent_commit_version,
                 action, target_column, sidecar_id, restored_from_commit,
                 restored_from_column_version, summary_json, created_at
             )
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, NULL, NULL, ?9, ?10)",
        )
        .bind(commit_id.to_string())
        .bind(input.dataset_id.to_string())
        .bind(input.user_id.to_string())
        .bind(next_commit_version)
        .bind(head_commit_version)
        .bind(DatasetCommitAction::ApplyClean.as_str())
        .bind(&input.column_name)
        .bind(input.sidecar_id.to_string())
        .bind(&input.summary_json)
        .bind(&now_str)
        .execute(&mut *tx)
        .await
        .map_err(map_sqlx_error)?;

        let mut next_manifest: Vec<DatasetCommitColumnEntry> = current_manifest
            .into_iter()
            .filter(|entry| entry.column_name != input.column_name)
            .map(|mut entry| {
                entry.commit_version = next_commit_version;
                entry
            })
            .collect();

        next_manifest.push(DatasetCommitColumnEntry {
            dataset_id: input.dataset_id,
            commit_version: next_commit_version,
            column_name: input.column_name.clone(),
            sidecar_id: input.sidecar_id,
            column_version: next_column_version,
            is_row_filter: effective_is_row_filter,
            applied_at_commit: next_commit_version,
        });

        next_manifest.sort_by(|a, b| {
            a.applied_at_commit
                .cmp(&b.applied_at_commit)
                .then_with(|| a.column_name.cmp(&b.column_name))
        });

        write_manifest_tx(&mut tx, &next_manifest).await?;
        update_dataset_head_tx(
            &mut tx,
            input.user_id,
            input.dataset_id,
            next_commit_version,
        )
        .await?;

        tx.commit().await.map_err(map_sqlx_error)?;

        let sidecar = CleaningSidecarRecord {
            id: input.sidecar_id,
            dataset_id: input.dataset_id,
            user_id: input.user_id,
            column_name: input.column_name.clone(),
            transform: input.transform,
            storage_key: input.storage_key,
            active: true,
            created_at: now,
            column_version: next_column_version,
            parent_column_version,
            params_json: input.params_json,
            is_row_filter: effective_is_row_filter,
            created_commit_version: next_commit_version,
        };

        let commit = DatasetCommitRecord {
            id: commit_id,
            dataset_id: input.dataset_id,
            user_id: input.user_id,
            commit_version: next_commit_version,
            parent_commit_version: head_commit_version,
            action: DatasetCommitAction::ApplyClean,
            target_column: Some(input.column_name),
            sidecar_id: Some(input.sidecar_id),
            restored_from_commit: None,
            restored_from_column_version: None,
            summary_json: input.summary_json,
            created_at: now,
            columns: next_manifest,
        };

        Ok((sidecar, commit))
    }

    /// Restores a single column to an immutable historical `target_column_version` (`>= 1`) or
    /// reverts it to the raw base (`0`) by appending a new forward commit inside `BEGIN IMMEDIATE`.
    ///
    /// Rejects independent restoration of row-filtering columns when other active cleaned columns
    /// depend on the row set with `DbError::InvalidState`.
    pub async fn restore_column_version(
        &self,
        user_id: Uuid,
        dataset_id: Uuid,
        column_name: &str,
        target_column_version: i64,
    ) -> Result<DatasetCommitRecord, DbError> {
        let now = OffsetDateTime::now_utc();
        let now_str = format_timestamp(now)?;
        let commit_id = Uuid::new_v4();

        let mut tx = self
            .pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(map_sqlx_error)?;

        let head_commit_version = fetch_dataset_head_tx(&mut tx, user_id, dataset_id).await?;

        if column_name.trim().is_empty() {
            return Err(DbError::InvalidState(
                "column_name cannot be empty".to_owned(),
            ));
        }

        if target_column_version < 0 {
            return Err(DbError::InvalidState(
                "target_column_version must be >= 0".to_owned(),
            ));
        }

        let target_sidecar = if target_column_version > 0 {
            let row = sqlx::query(
                "SELECT id, dataset_id, user_id, column_name, transform, storage_key, active, created_at,
                        column_version, parent_column_version, params_json, is_row_filter, created_commit_version
                 FROM cleaning_sidecars
                 WHERE dataset_id = ?1 AND user_id = ?2 AND column_name = ?3 AND column_version = ?4",
            )
            .bind(dataset_id.to_string())
            .bind(user_id.to_string())
            .bind(column_name)
            .bind(target_column_version)
            .fetch_optional(&mut *tx)
            .await
            .map_err(map_sqlx_error)?;

            let Some(row) = row else {
                return Err(DbError::NotFound);
            };
            Some(sidecar_from_row(&row)?)
        } else {
            None
        };

        let current_manifest =
            load_manifest_at_commit_tx(&mut tx, dataset_id, head_commit_version).await?;

        let current_entry = current_manifest
            .iter()
            .find(|entry| entry.column_name == column_name);
        let current_col_version = current_entry.map_or(0, |entry| entry.column_version);
        let current_is_row_filter = current_entry.is_some_and(|entry| entry.is_row_filter);
        let target_is_row_filter = target_sidecar
            .as_ref()
            .is_some_and(|sidecar| sidecar.is_row_filter);

        // Guard 1 (Case F): If restoring a historical version created under another column's active
        // row-filter, verify that exact row-filter sidecar is still active at HEAD.
        if let Some(tgt) = target_sidecar.as_ref()
            && tgt.created_commit_version > 0
        {
            let origin_manifest =
                load_manifest_at_commit_tx(&mut tx, dataset_id, tgt.created_commit_version).await?;
            for origin_entry in origin_manifest
                .iter()
                .filter(|entry| entry.column_name != column_name && entry.is_row_filter)
            {
                let still_active_same_filter = current_manifest.iter().any(|head_entry| {
                    head_entry.column_name == origin_entry.column_name
                        && head_entry.sidecar_id == origin_entry.sidecar_id
                });
                if !still_active_same_filter {
                    return Err(DbError::InvalidState(
                        ROW_FILTER_RESTORE_CONFLICT_MSG.to_owned(),
                    ));
                }
            }
        }

        // Guard 2 (Cases A-E): If changing this column's active row-filter state, walk back to the
        // earliest row-filter ancestor commit and block if any other active column depends on it.
        if current_col_version != target_column_version
            && (current_is_row_filter || target_is_row_filter)
        {
            let other_columns: Vec<&DatasetCommitColumnEntry> = current_manifest
                .iter()
                .filter(|entry| entry.column_name != column_name)
                .collect();

            let cur_rf_commit = match current_entry {
                Some(cur) if cur.is_row_filter => Some(
                    earliest_row_filter_ancestor_commit_tx(
                        &mut tx,
                        dataset_id,
                        column_name,
                        cur.column_version,
                        cur.applied_at_commit,
                    )
                    .await?,
                ),
                _ => None,
            };

            let tgt_rf_commit = match target_sidecar.as_ref() {
                Some(tgt) if tgt.is_row_filter => Some(
                    earliest_row_filter_ancestor_commit_tx(
                        &mut tx,
                        dataset_id,
                        column_name,
                        tgt.column_version,
                        tgt.created_commit_version,
                    )
                    .await?,
                ),
                _ => None,
            };

            let earlier_rf_commit = match (cur_rf_commit, tgt_rf_commit) {
                (Some(a), Some(b)) => a.min(b),
                (Some(a), None) => a,
                (None, Some(b)) => b,
                (None, None) => 0,
            };

            let has_dependent_column = other_columns.iter().any(|other| {
                other.applied_at_commit >= earlier_rf_commit
                    || (target_is_row_filter && other.is_row_filter)
            });

            if has_dependent_column {
                return Err(DbError::InvalidState(
                    ROW_FILTER_RESTORE_CONFLICT_MSG.to_owned(),
                ));
            }
        }

        let next_commit_version = head_commit_version + 1;
        let action = if target_column_version == 0 {
            DatasetCommitAction::RevertColumn
        } else {
            DatasetCommitAction::RestoreColumn
        };

        let summary_json = match target_sidecar.as_ref() {
            Some(sidecar) => serde_json::json!({
                "columnName": column_name,
                "targetColumnVersion": target_column_version,
                "sidecarId": sidecar.id,
                "transform": sidecar.transform,
            })
            .to_string(),
            None => serde_json::json!({
                "columnName": column_name,
                "targetColumnVersion": 0,
            })
            .to_string(),
        };

        sqlx::query(
            "INSERT INTO dataset_commits (
                 id, dataset_id, user_id, commit_version, parent_commit_version,
                 action, target_column, sidecar_id, restored_from_commit,
                 restored_from_column_version, summary_json, created_at
             )
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, NULL, ?9, ?10, ?11)",
        )
        .bind(commit_id.to_string())
        .bind(dataset_id.to_string())
        .bind(user_id.to_string())
        .bind(next_commit_version)
        .bind(head_commit_version)
        .bind(action.as_str())
        .bind(column_name)
        .bind(target_sidecar.as_ref().map(|s| s.id.to_string()))
        .bind(target_column_version)
        .bind(&summary_json)
        .bind(&now_str)
        .execute(&mut *tx)
        .await
        .map_err(map_sqlx_error)?;

        let mut next_manifest: Vec<DatasetCommitColumnEntry> = current_manifest
            .into_iter()
            .filter(|entry| entry.column_name != column_name)
            .map(|mut entry| {
                entry.commit_version = next_commit_version;
                entry
            })
            .collect();

        if let Some(sidecar) = target_sidecar.as_ref() {
            let applied_at = if sidecar.created_commit_version > 0 {
                sidecar.created_commit_version
            } else {
                next_commit_version
            };
            next_manifest.push(DatasetCommitColumnEntry {
                dataset_id,
                commit_version: next_commit_version,
                column_name: column_name.to_owned(),
                sidecar_id: sidecar.id,
                column_version: sidecar.column_version,
                is_row_filter: sidecar.is_row_filter,
                applied_at_commit: applied_at,
            });
        }

        next_manifest.sort_by(|a, b| {
            a.applied_at_commit
                .cmp(&b.applied_at_commit)
                .then_with(|| a.column_name.cmp(&b.column_name))
        });

        write_manifest_tx(&mut tx, &next_manifest).await?;
        sync_active_sidecars_tx(&mut tx, user_id, dataset_id, &next_manifest).await?;
        update_dataset_head_tx(&mut tx, user_id, dataset_id, next_commit_version).await?;

        tx.commit().await.map_err(map_sqlx_error)?;

        Ok(DatasetCommitRecord {
            id: commit_id,
            dataset_id,
            user_id,
            commit_version: next_commit_version,
            parent_commit_version: head_commit_version,
            action,
            target_column: Some(column_name.to_owned()),
            sidecar_id: target_sidecar.map(|s| s.id),
            restored_from_commit: None,
            restored_from_column_version: Some(target_column_version),
            summary_json,
            created_at: now,
            columns: next_manifest,
        })
    }

    /// Atomically restores the entire dataset snapshot to `target_commit_version` (`0` = raw base)
    /// by appending a new forward `RESTORE_COMMIT` commit and syncing all active sidecar flags.
    pub async fn restore_dataset_commit(
        &self,
        user_id: Uuid,
        dataset_id: Uuid,
        target_commit_version: i64,
    ) -> Result<DatasetCommitRecord, DbError> {
        let now = OffsetDateTime::now_utc();
        let now_str = format_timestamp(now)?;
        let commit_id = Uuid::new_v4();

        let mut tx = self
            .pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(map_sqlx_error)?;

        let head_commit_version = fetch_dataset_head_tx(&mut tx, user_id, dataset_id).await?;

        if target_commit_version < 0 {
            return Err(DbError::InvalidState(
                "target_commit_version must be >= 0".to_owned(),
            ));
        }

        if target_commit_version > head_commit_version {
            return Err(DbError::NotFound);
        }

        let target_manifest = if target_commit_version == 0 {
            Vec::new()
        } else {
            let exists = sqlx::query(
                "SELECT 1 FROM dataset_commits
                 WHERE dataset_id = ?1 AND user_id = ?2 AND commit_version = ?3",
            )
            .bind(dataset_id.to_string())
            .bind(user_id.to_string())
            .bind(target_commit_version)
            .fetch_optional(&mut *tx)
            .await
            .map_err(map_sqlx_error)?;

            if exists.is_none() {
                return Err(DbError::NotFound);
            }

            load_manifest_at_commit_tx(&mut tx, dataset_id, target_commit_version).await?
        };

        let next_commit_version = head_commit_version + 1;
        let mut next_manifest: Vec<DatasetCommitColumnEntry> = target_manifest
            .into_iter()
            .map(|mut entry| {
                entry.commit_version = next_commit_version;
                entry
            })
            .collect();

        next_manifest.sort_by(|a, b| {
            a.applied_at_commit
                .cmp(&b.applied_at_commit)
                .then_with(|| a.column_name.cmp(&b.column_name))
        });

        let summary_json = serde_json::json!({
            "restoredFromCommit": target_commit_version,
            "activeColumnCount": next_manifest.len(),
        })
        .to_string();

        sqlx::query(
            "INSERT INTO dataset_commits (
                 id, dataset_id, user_id, commit_version, parent_commit_version,
                 action, target_column, sidecar_id, restored_from_commit,
                 restored_from_column_version, summary_json, created_at
             )
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL, NULL, ?7, NULL, ?8, ?9)",
        )
        .bind(commit_id.to_string())
        .bind(dataset_id.to_string())
        .bind(user_id.to_string())
        .bind(next_commit_version)
        .bind(head_commit_version)
        .bind(DatasetCommitAction::RestoreCommit.as_str())
        .bind(target_commit_version)
        .bind(&summary_json)
        .bind(&now_str)
        .execute(&mut *tx)
        .await
        .map_err(map_sqlx_error)?;

        write_manifest_tx(&mut tx, &next_manifest).await?;
        sync_active_sidecars_tx(&mut tx, user_id, dataset_id, &next_manifest).await?;
        update_dataset_head_tx(&mut tx, user_id, dataset_id, next_commit_version).await?;

        tx.commit().await.map_err(map_sqlx_error)?;

        Ok(DatasetCommitRecord {
            id: commit_id,
            dataset_id,
            user_id,
            commit_version: next_commit_version,
            parent_commit_version: head_commit_version,
            action: DatasetCommitAction::RestoreCommit,
            target_column: None,
            sidecar_id: None,
            restored_from_commit: Some(target_commit_version),
            restored_from_column_version: None,
            summary_json,
            created_at: now,
            columns: next_manifest,
        })
    }

    /// Reads the complete dataset commit history (`commit_version DESC`) and immutable column
    /// sidecars (`column_name ASC, column_version ASC`) from a consistent snapshot.
    pub async fn get_dataset_history(
        &self,
        user_id: Uuid,
        dataset_id: Uuid,
    ) -> Result<DatasetHistoryRecord, DbError> {
        let mut tx = self.pool.begin().await.map_err(map_sqlx_error)?;

        let head_commit_version = fetch_dataset_head_tx(&mut tx, user_id, dataset_id).await?;

        let commit_rows = sqlx::query(
            "SELECT id, dataset_id, user_id, commit_version, parent_commit_version,
                    action, target_column, sidecar_id, restored_from_commit,
                    restored_from_column_version, summary_json, created_at
             FROM dataset_commits
             WHERE dataset_id = ?1 AND user_id = ?2
             ORDER BY commit_version DESC",
        )
        .bind(dataset_id.to_string())
        .bind(user_id.to_string())
        .fetch_all(&mut *tx)
        .await
        .map_err(map_sqlx_error)?;

        let manifest_rows = sqlx::query(
            "SELECT dataset_id, commit_version, column_name, sidecar_id,
                    column_version, is_row_filter, applied_at_commit
             FROM dataset_commit_columns
             WHERE dataset_id = ?1
             ORDER BY commit_version DESC, applied_at_commit ASC, column_name ASC",
        )
        .bind(dataset_id.to_string())
        .fetch_all(&mut *tx)
        .await
        .map_err(map_sqlx_error)?;

        let mut columns_by_commit: HashMap<i64, Vec<DatasetCommitColumnEntry>> = HashMap::new();
        for row in &manifest_rows {
            let entry = commit_column_from_row(row)?;
            columns_by_commit
                .entry(entry.commit_version)
                .or_default()
                .push(entry);
        }

        let mut commits = Vec::with_capacity(commit_rows.len());
        for row in &commit_rows {
            let mut commit = commit_from_row(row)?;
            if let Some(cols) = columns_by_commit.remove(&commit.commit_version) {
                commit.columns = cols;
            }
            commits.push(commit);
        }

        let sidecar_rows = sqlx::query(
            "SELECT id, dataset_id, user_id, column_name, transform, storage_key, active, created_at,
                    column_version, parent_column_version, params_json, is_row_filter, created_commit_version
             FROM cleaning_sidecars
             WHERE dataset_id = ?1 AND user_id = ?2
             ORDER BY column_name ASC, column_version ASC",
        )
        .bind(dataset_id.to_string())
        .bind(user_id.to_string())
        .fetch_all(&mut *tx)
        .await
        .map_err(map_sqlx_error)?;

        let sidecars = sidecar_rows
            .iter()
            .map(sidecar_from_row)
            .collect::<Result<Vec<_>, _>>()?;

        tx.commit().await.map_err(map_sqlx_error)?;

        Ok(DatasetHistoryRecord {
            dataset_id,
            head_commit_version,
            commits,
            sidecars,
        })
    }

    /// Fetches a specific immutable historical column sidecar (`column_version >= 1`) scoped to `user_id`.
    pub async fn get_sidecar_by_column_version(
        &self,
        user_id: Uuid,
        dataset_id: Uuid,
        column_name: &str,
        column_version: i64,
    ) -> Result<CleaningSidecarRecord, DbError> {
        let _ = self.get_dataset(user_id, dataset_id).await?;

        if column_name.trim().is_empty() {
            return Err(DbError::InvalidState(
                "column_name cannot be empty".to_owned(),
            ));
        }

        if column_version <= 0 {
            return Err(DbError::InvalidState(
                "column_version must be >= 1".to_owned(),
            ));
        }

        let row = sqlx::query(
            "SELECT id, dataset_id, user_id, column_name, transform, storage_key, active, created_at,
                    column_version, parent_column_version, params_json, is_row_filter, created_commit_version
             FROM cleaning_sidecars
             WHERE dataset_id = ?1 AND user_id = ?2 AND column_name = ?3 AND column_version = ?4",
        )
        .bind(dataset_id.to_string())
        .bind(user_id.to_string())
        .bind(column_name)
        .bind(column_version)
        .fetch_optional(&self.pool)
        .await
        .map_err(map_sqlx_error)?;

        let Some(row) = row else {
            return Err(DbError::NotFound);
        };
        sidecar_from_row(&row)
    }
}

async fn fetch_dataset_head_tx(
    conn: &mut SqliteConnection,
    user_id: Uuid,
    dataset_id: Uuid,
) -> Result<i64, DbError> {
    let row = sqlx::query(
        "SELECT head_commit_version
         FROM datasets
         WHERE id = ?1 AND user_id = ?2",
    )
    .bind(dataset_id.to_string())
    .bind(user_id.to_string())
    .fetch_optional(&mut *conn)
    .await
    .map_err(map_sqlx_error)?;

    let Some(row) = row else {
        return Err(DbError::NotFound);
    };

    row.try_get("head_commit_version").map_err(map_sqlx_error)
}

async fn update_dataset_head_tx(
    conn: &mut SqliteConnection,
    user_id: Uuid,
    dataset_id: Uuid,
    head_commit_version: i64,
) -> Result<(), DbError> {
    let res = sqlx::query(
        "UPDATE datasets
         SET head_commit_version = ?1
         WHERE id = ?2 AND user_id = ?3",
    )
    .bind(head_commit_version)
    .bind(dataset_id.to_string())
    .bind(user_id.to_string())
    .execute(&mut *conn)
    .await
    .map_err(map_sqlx_error)?;

    if res.rows_affected() == 0 {
        return Err(DbError::NotFound);
    }
    Ok(())
}

async fn earliest_row_filter_ancestor_commit_tx(
    conn: &mut SqliteConnection,
    dataset_id: Uuid,
    column_name: &str,
    start_column_version: i64,
    fallback_commit: i64,
) -> Result<i64, DbError> {
    let rows = sqlx::query(
        "SELECT column_version, parent_column_version, is_row_filter, created_commit_version
         FROM cleaning_sidecars
         WHERE dataset_id = ?1 AND column_name = ?2",
    )
    .bind(dataset_id.to_string())
    .bind(column_name)
    .fetch_all(&mut *conn)
    .await
    .map_err(map_sqlx_error)?;

    let mut versions: HashMap<i64, (i64, bool, i64)> = HashMap::with_capacity(rows.len());
    for row in &rows {
        let col_ver: i64 = row.try_get("column_version").map_err(map_sqlx_error)?;
        let parent_ver: i64 = row
            .try_get("parent_column_version")
            .map_err(map_sqlx_error)?;
        let is_rf_int: i64 = row.try_get("is_row_filter").map_err(map_sqlx_error)?;
        let created_commit: i64 = row
            .try_get("created_commit_version")
            .map_err(map_sqlx_error)?;
        versions.insert(col_ver, (parent_ver, is_rf_int != 0, created_commit));
    }

    let mut earliest = fallback_commit;
    let mut current_ver = start_column_version;
    let max_hops = versions.len().saturating_add(1);

    for _ in 0..max_hops {
        let Some(&(parent_ver, is_rf, created_commit)) = versions.get(&current_ver) else {
            break;
        };
        if !is_rf {
            break;
        }
        if created_commit > 0 {
            earliest = earliest.min(created_commit);
        }
        if parent_ver <= 0 || parent_ver == current_ver {
            break;
        }
        current_ver = parent_ver;
    }

    Ok(earliest)
}

async fn load_manifest_at_commit_tx(
    conn: &mut SqliteConnection,
    dataset_id: Uuid,
    commit_version: i64,
) -> Result<Vec<DatasetCommitColumnEntry>, DbError> {
    if commit_version <= 0 {
        return Ok(Vec::new());
    }

    let rows = sqlx::query(
        "SELECT dataset_id, commit_version, column_name, sidecar_id,
                column_version, is_row_filter, applied_at_commit
         FROM dataset_commit_columns
         WHERE dataset_id = ?1 AND commit_version = ?2
         ORDER BY applied_at_commit ASC, column_name ASC",
    )
    .bind(dataset_id.to_string())
    .bind(commit_version)
    .fetch_all(&mut *conn)
    .await
    .map_err(map_sqlx_error)?;

    rows.iter().map(commit_column_from_row).collect()
}

async fn write_manifest_tx(
    conn: &mut SqliteConnection,
    entries: &[DatasetCommitColumnEntry],
) -> Result<(), DbError> {
    for entry in entries {
        sqlx::query(
            "INSERT INTO dataset_commit_columns (
                 dataset_id, commit_version, column_name, sidecar_id,
                 column_version, is_row_filter, applied_at_commit
             )
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        )
        .bind(entry.dataset_id.to_string())
        .bind(entry.commit_version)
        .bind(&entry.column_name)
        .bind(entry.sidecar_id.to_string())
        .bind(entry.column_version)
        .bind(i64::from(entry.is_row_filter))
        .bind(entry.applied_at_commit)
        .execute(&mut *conn)
        .await
        .map_err(map_sqlx_error)?;
    }
    Ok(())
}

async fn sync_active_sidecars_tx(
    conn: &mut SqliteConnection,
    user_id: Uuid,
    dataset_id: Uuid,
    manifest: &[DatasetCommitColumnEntry],
) -> Result<(), DbError> {
    sqlx::query(
        "UPDATE cleaning_sidecars
         SET active = 0
         WHERE dataset_id = ?1 AND user_id = ?2 AND active = 1",
    )
    .bind(dataset_id.to_string())
    .bind(user_id.to_string())
    .execute(&mut *conn)
    .await
    .map_err(map_sqlx_error)?;

    for entry in manifest {
        let res = sqlx::query(
            "UPDATE cleaning_sidecars
             SET active = 1
             WHERE id = ?1 AND dataset_id = ?2 AND user_id = ?3",
        )
        .bind(entry.sidecar_id.to_string())
        .bind(dataset_id.to_string())
        .bind(user_id.to_string())
        .execute(&mut *conn)
        .await
        .map_err(map_sqlx_error)?;

        if res.rows_affected() == 0 {
            return Err(DbError::Internal(format!(
                "manifest sidecar `{}` missing during restore sync",
                entry.sidecar_id
            )));
        }
    }

    Ok(())
}

fn commit_column_from_row(
    row: &sqlx::sqlite::SqliteRow,
) -> Result<DatasetCommitColumnEntry, DbError> {
    let dataset_id_str: String = row.try_get("dataset_id").map_err(map_sqlx_error)?;
    let commit_version: i64 = row.try_get("commit_version").map_err(map_sqlx_error)?;
    let column_name: String = row.try_get("column_name").map_err(map_sqlx_error)?;
    let sidecar_id_str: String = row.try_get("sidecar_id").map_err(map_sqlx_error)?;
    let column_version: i64 = row.try_get("column_version").map_err(map_sqlx_error)?;
    let is_row_filter_int: i64 = row.try_get("is_row_filter").map_err(map_sqlx_error)?;
    let applied_at_commit: i64 = row.try_get("applied_at_commit").map_err(map_sqlx_error)?;

    Ok(DatasetCommitColumnEntry {
        dataset_id: parse_uuid(&dataset_id_str)?,
        commit_version,
        column_name,
        sidecar_id: parse_uuid(&sidecar_id_str)?,
        column_version,
        is_row_filter: is_row_filter_int != 0,
        applied_at_commit,
    })
}

fn commit_from_row(row: &sqlx::sqlite::SqliteRow) -> Result<DatasetCommitRecord, DbError> {
    let id_str: String = row.try_get("id").map_err(map_sqlx_error)?;
    let dataset_id_str: String = row.try_get("dataset_id").map_err(map_sqlx_error)?;
    let user_id_str: String = row.try_get("user_id").map_err(map_sqlx_error)?;
    let commit_version: i64 = row.try_get("commit_version").map_err(map_sqlx_error)?;
    let parent_commit_version: i64 = row
        .try_get("parent_commit_version")
        .map_err(map_sqlx_error)?;
    let action_str: String = row.try_get("action").map_err(map_sqlx_error)?;
    let target_column: Option<String> = row.try_get("target_column").map_err(map_sqlx_error)?;
    let sidecar_id_opt: Option<String> = row.try_get("sidecar_id").map_err(map_sqlx_error)?;
    let restored_from_commit: Option<i64> = row
        .try_get("restored_from_commit")
        .map_err(map_sqlx_error)?;
    let restored_from_column_version: Option<i64> = row
        .try_get("restored_from_column_version")
        .map_err(map_sqlx_error)?;
    let summary_json: String = row.try_get("summary_json").map_err(map_sqlx_error)?;
    let created_at_str: String = row.try_get("created_at").map_err(map_sqlx_error)?;

    Ok(DatasetCommitRecord {
        id: parse_uuid(&id_str)?,
        dataset_id: parse_uuid(&dataset_id_str)?,
        user_id: parse_uuid(&user_id_str)?,
        commit_version,
        parent_commit_version,
        action: DatasetCommitAction::from_db_str(&action_str)?,
        target_column,
        sidecar_id: sidecar_id_opt.as_deref().map(parse_uuid).transpose()?,
        restored_from_commit,
        restored_from_column_version,
        summary_json,
        created_at: parse_timestamp(&created_at_str)?,
        columns: Vec::new(),
    })
}
