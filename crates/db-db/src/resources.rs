use serde::{Deserialize, Serialize};
use sqlx::Row;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::pool::{format_timestamp, map_sqlx_error, parse_timestamp, parse_uuid};
use crate::{Database, DatasetRecord, DbError};

/// Encrypted external data connection owned by a specific user.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DataConnectionRecord {
    pub id: Uuid,
    pub user_id: Uuid,
    pub name: String,
    pub kind: String,
    pub encrypted_nonce: Vec<u8>,
    pub encrypted_credentials: Vec<u8>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

/// Parameters for inserting an encrypted data connection.
#[derive(Debug, Clone)]
pub struct NewDataConnection {
    pub id: Uuid,
    pub user_id: Uuid,
    pub name: String,
    pub kind: String,
    pub encrypted_nonce: Vec<u8>,
    pub encrypted_credentials: Vec<u8>,
}

/// Parameters for inserting a dataset record scoped to `user_id`.
#[derive(Debug, Clone)]
pub struct NewDataset {
    pub id: Uuid,
    pub user_id: Uuid,
    pub connection_id: Option<Uuid>,
    pub name: String,
    pub source_type: String,
    pub storage_key: String,
    pub sha256_checksum: String,
    pub size_bytes: i64,
    pub has_row_id: bool,
}

/// Cleaning sidecar overlay record scoped strictly to `(dataset_id, user_id)`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CleaningSidecarRecord {
    pub id: Uuid,
    pub dataset_id: Uuid,
    pub user_id: Uuid,
    pub column_name: String,
    pub transform: String,
    pub storage_key: String,
    pub active: bool,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    pub column_version: i64,
    pub parent_column_version: i64,
    pub params_json: String,
    pub is_row_filter: bool,
    pub created_commit_version: i64,
}

/// Parameters for inserting a cleaning sidecar overlay.
#[derive(Debug, Clone)]
pub struct NewCleaningSidecar {
    pub id: Uuid,
    pub dataset_id: Uuid,
    pub user_id: Uuid,
    pub column_name: String,
    pub transform: String,
    pub storage_key: String,
}

impl Database {
    // -------------------------------------------------------------------------
    // Data Connections (strictly scoped by user_id)
    // -------------------------------------------------------------------------

    /// Inserts a new encrypted data connection owned by `input.user_id`.
    pub async fn create_connection(
        &self,
        input: NewDataConnection,
    ) -> Result<DataConnectionRecord, DbError> {
        let now = OffsetDateTime::now_utc();
        let now_str = format_timestamp(now)?;

        sqlx::query(
            "INSERT INTO data_connections (id, user_id, name, kind, encrypted_nonce, encrypted_credentials, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        )
        .bind(input.id.to_string())
        .bind(input.user_id.to_string())
        .bind(&input.name)
        .bind(&input.kind)
        .bind(&input.encrypted_nonce)
        .bind(&input.encrypted_credentials)
        .bind(&now_str)
        .execute(&self.pool)
        .await
        .map_err(map_sqlx_error)?;

        Ok(DataConnectionRecord {
            id: input.id,
            user_id: input.user_id,
            name: input.name,
            kind: input.kind,
            encrypted_nonce: input.encrypted_nonce,
            encrypted_credentials: input.encrypted_credentials,
            created_at: now,
        })
    }

    /// Fetches a connection only if owned by `user_id` (cross-tenant access returns `DbError::NotFound`).
    pub async fn get_connection(
        &self,
        user_id: Uuid,
        connection_id: Uuid,
    ) -> Result<DataConnectionRecord, DbError> {
        let row = sqlx::query(
            "SELECT id, user_id, name, kind, encrypted_nonce, encrypted_credentials, created_at
             FROM data_connections
             WHERE id = ?1 AND user_id = ?2",
        )
        .bind(connection_id.to_string())
        .bind(user_id.to_string())
        .fetch_optional(&self.pool)
        .await
        .map_err(map_sqlx_error)?;

        let Some(row) = row else {
            return Err(DbError::NotFound);
        };
        connection_from_row(&row)
    }

    /// Lists all connections belonging to `user_id`.
    pub async fn list_connections(
        &self,
        user_id: Uuid,
    ) -> Result<Vec<DataConnectionRecord>, DbError> {
        let rows = sqlx::query(
            "SELECT id, user_id, name, kind, encrypted_nonce, encrypted_credentials, created_at
             FROM data_connections
             WHERE user_id = ?1
             ORDER BY created_at DESC",
        )
        .bind(user_id.to_string())
        .fetch_all(&self.pool)
        .await
        .map_err(map_sqlx_error)?;

        rows.iter().map(connection_from_row).collect()
    }

    /// Deletes a connection only if owned by `user_id` (`DbError::NotFound` otherwise).
    pub async fn delete_connection(
        &self,
        user_id: Uuid,
        connection_id: Uuid,
    ) -> Result<(), DbError> {
        let res = sqlx::query("DELETE FROM data_connections WHERE id = ?1 AND user_id = ?2")
            .bind(connection_id.to_string())
            .bind(user_id.to_string())
            .execute(&self.pool)
            .await
            .map_err(map_sqlx_error)?;

        if res.rows_affected() == 0 {
            return Err(DbError::NotFound);
        }
        Ok(())
    }

    // -------------------------------------------------------------------------
    // Datasets (strictly scoped by user_id)
    // -------------------------------------------------------------------------

    /// Inserts a dataset owned by `input.user_id`. Verifies `connection_id` ownership if present.
    pub async fn create_dataset(&self, input: NewDataset) -> Result<DatasetRecord, DbError> {
        let now = OffsetDateTime::now_utc();
        let now_str = format_timestamp(now)?;
        let has_row_id_int: i64 = i64::from(input.has_row_id);

        let mut tx = self
            .pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(map_sqlx_error)?;

        if let Some(conn_id) = input.connection_id {
            let owned =
                sqlx::query("SELECT 1 FROM data_connections WHERE id = ?1 AND user_id = ?2")
                    .bind(conn_id.to_string())
                    .bind(input.user_id.to_string())
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
            if owned.is_none() {
                return Err(DbError::NotFound);
            }
        }

        sqlx::query(
            "INSERT INTO datasets (id, user_id, connection_id, name, source_type, storage_key, sha256_checksum, size_bytes, has_row_id, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        )
        .bind(input.id.to_string())
        .bind(input.user_id.to_string())
        .bind(input.connection_id.map(|id| id.to_string()))
        .bind(&input.name)
        .bind(&input.source_type)
        .bind(&input.storage_key)
        .bind(&input.sha256_checksum)
        .bind(input.size_bytes)
        .bind(has_row_id_int)
        .bind(&now_str)
        .execute(&mut *tx)
        .await
        .map_err(map_sqlx_error)?;

        tx.commit().await.map_err(map_sqlx_error)?;

        Ok(DatasetRecord {
            id: input.id,
            user_id: input.user_id,
            name: input.name,
            source_type: input.source_type,
            storage_key: input.storage_key,
            sha256_checksum: input.sha256_checksum,
            size_bytes: input.size_bytes,
            has_row_id: input.has_row_id,
            head_commit_version: 0,
            created_at: now,
        })
    }

    /// Fetches a dataset only if owned by `user_id` (`DbError::NotFound` on cross-tenant access).
    pub async fn get_dataset(
        &self,
        user_id: Uuid,
        dataset_id: Uuid,
    ) -> Result<DatasetRecord, DbError> {
        let row = sqlx::query(
            "SELECT id, user_id, name, source_type, storage_key, sha256_checksum, size_bytes, has_row_id, head_commit_version, created_at
             FROM datasets
             WHERE id = ?1 AND user_id = ?2",
        )
        .bind(dataset_id.to_string())
        .bind(user_id.to_string())
        .fetch_optional(&self.pool)
        .await
        .map_err(map_sqlx_error)?;

        let Some(row) = row else {
            return Err(DbError::NotFound);
        };
        dataset_from_row(&row)
    }

    /// Lists all datasets belonging to `user_id`.
    pub async fn list_datasets(&self, user_id: Uuid) -> Result<Vec<DatasetRecord>, DbError> {
        let rows = sqlx::query(
            "SELECT id, user_id, name, source_type, storage_key, sha256_checksum, size_bytes, has_row_id, head_commit_version, created_at
             FROM datasets
             WHERE user_id = ?1
             ORDER BY created_at DESC",
        )
        .bind(user_id.to_string())
        .fetch_all(&self.pool)
        .await
        .map_err(map_sqlx_error)?;

        rows.iter().map(dataset_from_row).collect()
    }

    /// Deletes a dataset only if owned by `user_id` (`DbError::NotFound` otherwise).
    pub async fn delete_dataset(&self, user_id: Uuid, dataset_id: Uuid) -> Result<(), DbError> {
        let res = sqlx::query("DELETE FROM datasets WHERE id = ?1 AND user_id = ?2")
            .bind(dataset_id.to_string())
            .bind(user_id.to_string())
            .execute(&self.pool)
            .await
            .map_err(map_sqlx_error)?;

        if res.rows_affected() == 0 {
            return Err(DbError::NotFound);
        }
        Ok(())
    }

    // -------------------------------------------------------------------------
    // Cleaning Sidecars (strictly scoped by user_id + dataset_id)
    // -------------------------------------------------------------------------

    /// Inserts a cleaning sidecar overlay after verifying dataset ownership by `input.user_id`.
    pub async fn create_sidecar(
        &self,
        input: NewCleaningSidecar,
    ) -> Result<CleaningSidecarRecord, DbError> {
        let now = OffsetDateTime::now_utc();
        let now_str = format_timestamp(now)?;

        let mut tx = self
            .pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(map_sqlx_error)?;

        let dataset_owned = sqlx::query("SELECT 1 FROM datasets WHERE id = ?1 AND user_id = ?2")
            .bind(input.dataset_id.to_string())
            .bind(input.user_id.to_string())
            .fetch_optional(&mut *tx)
            .await
            .map_err(map_sqlx_error)?;

        if dataset_owned.is_none() {
            return Err(DbError::NotFound);
        }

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

        let parent_col_ver: i64 = sqlx::query(
            "SELECT COALESCE(MAX(column_version), 0) AS active_ver
             FROM cleaning_sidecars
             WHERE dataset_id = ?1 AND column_name = ?2 AND active = 1",
        )
        .bind(input.dataset_id.to_string())
        .bind(&input.column_name)
        .fetch_one(&mut *tx)
        .await
        .map_err(map_sqlx_error)?
        .try_get("active_ver")
        .map_err(map_sqlx_error)?;

        let next_col_ver = max_col_ver + 1;
        let is_row_filter = matches!(
            input.transform.as_str(),
            "drop_null_rows" | "remove_duplicates"
        );
        let params_json = "{}".to_owned();

        sqlx::query(
            "INSERT INTO cleaning_sidecars (
                 id, dataset_id, user_id, column_name, transform, storage_key, active, created_at,
                 column_version, parent_column_version, params_json, is_row_filter, created_commit_version
             )
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, ?7, ?8, ?9, ?10, ?11, 0)",
        )
        .bind(input.id.to_string())
        .bind(input.dataset_id.to_string())
        .bind(input.user_id.to_string())
        .bind(&input.column_name)
        .bind(&input.transform)
        .bind(&input.storage_key)
        .bind(&now_str)
        .bind(next_col_ver)
        .bind(parent_col_ver)
        .bind(&params_json)
        .bind(i64::from(is_row_filter))
        .execute(&mut *tx)
        .await
        .map_err(map_sqlx_error)?;

        tx.commit().await.map_err(map_sqlx_error)?;

        Ok(CleaningSidecarRecord {
            id: input.id,
            dataset_id: input.dataset_id,
            user_id: input.user_id,
            column_name: input.column_name,
            transform: input.transform,
            storage_key: input.storage_key,
            active: true,
            created_at: now,
            column_version: next_col_ver,
            parent_column_version: parent_col_ver,
            params_json,
            is_row_filter,
            created_commit_version: 0,
        })
    }

    /// Lists all sidecars for a dataset owned by `user_id` (`DbError::NotFound` if dataset isn't owned).
    pub async fn list_sidecars(
        &self,
        user_id: Uuid,
        dataset_id: Uuid,
    ) -> Result<Vec<CleaningSidecarRecord>, DbError> {
        let _ = self.get_dataset(user_id, dataset_id).await?;

        let rows = sqlx::query(
            "SELECT id, dataset_id, user_id, column_name, transform, storage_key, active, created_at,
                    column_version, parent_column_version, params_json, is_row_filter, created_commit_version
             FROM cleaning_sidecars
             WHERE dataset_id = ?1 AND user_id = ?2
             ORDER BY created_commit_version ASC, created_at ASC",
        )
        .bind(dataset_id.to_string())
        .bind(user_id.to_string())
        .fetch_all(&self.pool)
        .await
        .map_err(map_sqlx_error)?;

        rows.iter().map(sidecar_from_row).collect()
    }

    /// Lists only active sidecars for a dataset owned by `user_id`.
    ///
    /// When `datasets.head_commit_version > 0`, reads directly from the HEAD snapshot in
    /// `dataset_commit_columns` ordered by `applied_at_commit ASC, column_name ASC` inside a
    /// single consistent transaction. Falls back to `cleaning_sidecars WHERE active = 1`
    /// only when `head_commit_version == 0`.
    pub async fn list_active_sidecars(
        &self,
        user_id: Uuid,
        dataset_id: Uuid,
    ) -> Result<Vec<CleaningSidecarRecord>, DbError> {
        let mut tx = self.pool.begin().await.map_err(map_sqlx_error)?;

        let head_row = sqlx::query(
            "SELECT head_commit_version
             FROM datasets
             WHERE id = ?1 AND user_id = ?2",
        )
        .bind(dataset_id.to_string())
        .bind(user_id.to_string())
        .fetch_optional(&mut *tx)
        .await
        .map_err(map_sqlx_error)?;

        let Some(head_row) = head_row else {
            return Err(DbError::NotFound);
        };
        let head_commit_version: i64 = head_row
            .try_get("head_commit_version")
            .map_err(map_sqlx_error)?;

        let rows = if head_commit_version > 0 {
            sqlx::query(
                "SELECT s.id, s.dataset_id, s.user_id, s.column_name, s.transform, s.storage_key,
                        s.active, s.created_at, s.column_version, s.parent_column_version,
                        s.params_json, s.is_row_filter, s.created_commit_version
                 FROM dataset_commit_columns AS dcc
                 JOIN cleaning_sidecars AS s
                   ON s.id = dcc.sidecar_id
                  AND s.dataset_id = dcc.dataset_id
                 WHERE dcc.dataset_id = ?1
                   AND dcc.commit_version = ?2
                   AND s.user_id = ?3
                 ORDER BY dcc.applied_at_commit ASC, dcc.column_name ASC",
            )
            .bind(dataset_id.to_string())
            .bind(head_commit_version)
            .bind(user_id.to_string())
            .fetch_all(&mut *tx)
            .await
            .map_err(map_sqlx_error)?
        } else {
            sqlx::query(
                "SELECT id, dataset_id, user_id, column_name, transform, storage_key, active, created_at,
                        column_version, parent_column_version, params_json, is_row_filter, created_commit_version
                 FROM cleaning_sidecars
                 WHERE dataset_id = ?1 AND user_id = ?2 AND active = 1
                 ORDER BY created_commit_version ASC, created_at ASC",
            )
            .bind(dataset_id.to_string())
            .bind(user_id.to_string())
            .fetch_all(&mut *tx)
            .await
            .map_err(map_sqlx_error)?
        };

        tx.commit().await.map_err(map_sqlx_error)?;

        rows.iter().map(sidecar_from_row).collect()
    }

    /// Toggles a sidecar's `active` flag if owned by `user_id` (`DbError::NotFound` otherwise).
    pub async fn set_sidecar_active(
        &self,
        user_id: Uuid,
        sidecar_id: Uuid,
        active: bool,
    ) -> Result<(), DbError> {
        let active_int: i64 = i64::from(active);
        let res =
            sqlx::query("UPDATE cleaning_sidecars SET active = ?1 WHERE id = ?2 AND user_id = ?3")
                .bind(active_int)
                .bind(sidecar_id.to_string())
                .bind(user_id.to_string())
                .execute(&self.pool)
                .await
                .map_err(map_sqlx_error)?;

        if res.rows_affected() == 0 {
            return Err(DbError::NotFound);
        }
        Ok(())
    }

    /// Deletes an uncommitted sidecar if owned by `user_id` (`DbError::NotFound` otherwise).
    ///
    /// Rejects deleting any sidecar referenced by `dataset_commits` or `dataset_commit_columns`
    /// (or created as part of a commit) with `DbError::InvalidState` to preserve commit immutability.
    pub async fn delete_sidecar(&self, user_id: Uuid, sidecar_id: Uuid) -> Result<(), DbError> {
        let sidecar_id_str = sidecar_id.to_string();
        let user_id_str = user_id.to_string();

        let mut tx = self
            .pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(map_sqlx_error)?;

        let row = sqlx::query(
            "SELECT created_commit_version
             FROM cleaning_sidecars
             WHERE id = ?1 AND user_id = ?2",
        )
        .bind(&sidecar_id_str)
        .bind(&user_id_str)
        .fetch_optional(&mut *tx)
        .await
        .map_err(map_sqlx_error)?;

        let Some(row) = row else {
            return Err(DbError::NotFound);
        };

        let created_commit_version: i64 = row
            .try_get("created_commit_version")
            .map_err(map_sqlx_error)?;

        let referenced_in_commit =
            sqlx::query("SELECT 1 FROM dataset_commits WHERE sidecar_id = ?1 LIMIT 1")
                .bind(&sidecar_id_str)
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .is_some();

        let referenced_in_manifest =
            sqlx::query("SELECT 1 FROM dataset_commit_columns WHERE sidecar_id = ?1 LIMIT 1")
                .bind(&sidecar_id_str)
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_sqlx_error)?
                .is_some();

        if created_commit_version > 0 || referenced_in_commit || referenced_in_manifest {
            return Err(DbError::InvalidState(
                "Cannot delete a committed historical sidecar referenced by the dataset commit log."
                    .to_owned(),
            ));
        }

        let res = sqlx::query("DELETE FROM cleaning_sidecars WHERE id = ?1 AND user_id = ?2")
            .bind(&sidecar_id_str)
            .bind(&user_id_str)
            .execute(&mut *tx)
            .await
            .map_err(map_sqlx_error)?;

        if res.rows_affected() == 0 {
            return Err(DbError::NotFound);
        }

        tx.commit().await.map_err(map_sqlx_error)?;
        Ok(())
    }
}

fn connection_from_row(row: &sqlx::sqlite::SqliteRow) -> Result<DataConnectionRecord, DbError> {
    let id_str: String = row.try_get("id").map_err(map_sqlx_error)?;
    let user_id_str: String = row.try_get("user_id").map_err(map_sqlx_error)?;
    let name: String = row.try_get("name").map_err(map_sqlx_error)?;
    let kind: String = row.try_get("kind").map_err(map_sqlx_error)?;
    let encrypted_nonce: Vec<u8> = row.try_get("encrypted_nonce").map_err(map_sqlx_error)?;
    let encrypted_credentials: Vec<u8> = row
        .try_get("encrypted_credentials")
        .map_err(map_sqlx_error)?;
    let created_at_str: String = row.try_get("created_at").map_err(map_sqlx_error)?;

    Ok(DataConnectionRecord {
        id: parse_uuid(&id_str)?,
        user_id: parse_uuid(&user_id_str)?,
        name,
        kind,
        encrypted_nonce,
        encrypted_credentials,
        created_at: parse_timestamp(&created_at_str)?,
    })
}

fn dataset_from_row(row: &sqlx::sqlite::SqliteRow) -> Result<DatasetRecord, DbError> {
    let id_str: String = row.try_get("id").map_err(map_sqlx_error)?;
    let user_id_str: String = row.try_get("user_id").map_err(map_sqlx_error)?;
    let name: String = row.try_get("name").map_err(map_sqlx_error)?;
    let source_type: String = row.try_get("source_type").map_err(map_sqlx_error)?;
    let storage_key: String = row.try_get("storage_key").map_err(map_sqlx_error)?;
    let sha256_checksum: String = row.try_get("sha256_checksum").map_err(map_sqlx_error)?;
    let size_bytes: i64 = row.try_get("size_bytes").map_err(map_sqlx_error)?;
    let has_row_id_int: i64 = row.try_get("has_row_id").map_err(map_sqlx_error)?;
    let head_commit_version: i64 = row.try_get("head_commit_version").map_err(map_sqlx_error)?;
    let created_at_str: String = row.try_get("created_at").map_err(map_sqlx_error)?;

    Ok(DatasetRecord {
        id: parse_uuid(&id_str)?,
        user_id: parse_uuid(&user_id_str)?,
        name,
        source_type,
        storage_key,
        sha256_checksum,
        size_bytes,
        has_row_id: has_row_id_int != 0,
        head_commit_version,
        created_at: parse_timestamp(&created_at_str)?,
    })
}

pub(crate) fn sidecar_from_row(
    row: &sqlx::sqlite::SqliteRow,
) -> Result<CleaningSidecarRecord, DbError> {
    let id_str: String = row.try_get("id").map_err(map_sqlx_error)?;
    let dataset_id_str: String = row.try_get("dataset_id").map_err(map_sqlx_error)?;
    let user_id_str: String = row.try_get("user_id").map_err(map_sqlx_error)?;
    let column_name: String = row.try_get("column_name").map_err(map_sqlx_error)?;
    let transform: String = row.try_get("transform").map_err(map_sqlx_error)?;
    let storage_key: String = row.try_get("storage_key").map_err(map_sqlx_error)?;
    let active_int: i64 = row.try_get("active").map_err(map_sqlx_error)?;
    let created_at_str: String = row.try_get("created_at").map_err(map_sqlx_error)?;
    let column_version: i64 = row.try_get("column_version").map_err(map_sqlx_error)?;
    let parent_column_version: i64 = row
        .try_get("parent_column_version")
        .map_err(map_sqlx_error)?;
    let params_json: String = row.try_get("params_json").map_err(map_sqlx_error)?;
    let is_row_filter_int: i64 = row.try_get("is_row_filter").map_err(map_sqlx_error)?;
    let created_commit_version: i64 = row
        .try_get("created_commit_version")
        .map_err(map_sqlx_error)?;

    Ok(CleaningSidecarRecord {
        id: parse_uuid(&id_str)?,
        dataset_id: parse_uuid(&dataset_id_str)?,
        user_id: parse_uuid(&user_id_str)?,
        column_name,
        transform,
        storage_key,
        active: active_int != 0,
        created_at: parse_timestamp(&created_at_str)?,
        column_version,
        parent_column_version,
        params_json,
        is_row_filter: is_row_filter_int != 0,
        created_commit_version,
    })
}
