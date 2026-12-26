use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::Row;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::pool::{format_timestamp, map_sqlx_error, parse_timestamp, parse_uuid};
use crate::{AuditAction, Database, DbError};

const GENESIS_PREV_HASH: &str = "0000000000000000000000000000000000000000000000000000000000000000";

/// Append-only hash-chained security audit log entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditLogRecord {
    pub seq: i64,
    pub id: Uuid,
    pub user_id: Option<Uuid>,
    pub action: AuditAction,
    pub resource_id: Option<String>,
    pub metadata_json: String,
    pub prev_hash: String,
    pub entry_hash: String,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

impl Database {
    /// Appends a hash-chained entry to `audit_logs` inside a serialized immediate transaction.
    pub async fn append_audit_log(
        &self,
        user_id: Option<Uuid>,
        action: AuditAction,
        resource_id: Option<&str>,
        metadata_json: &str,
    ) -> Result<AuditLogRecord, DbError> {
        let id = Uuid::new_v4();
        let id_str = id.to_string();
        let now = OffsetDateTime::now_utc();
        let created_at_str = format_timestamp(now)?;
        let action_str = action.as_str();

        let mut tx = self
            .pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(map_sqlx_error)?;

        let prev_row = sqlx::query("SELECT entry_hash FROM audit_logs ORDER BY seq DESC LIMIT 1")
            .fetch_optional(&mut *tx)
            .await
            .map_err(map_sqlx_error)?;

        let prev_hash = match prev_row {
            Some(row) => row
                .try_get::<String, _>("entry_hash")
                .map_err(map_sqlx_error)?,
            None => GENESIS_PREV_HASH.to_owned(),
        };

        let entry_hash = compute_audit_entry_hash(
            &prev_hash,
            &id_str,
            action_str,
            metadata_json,
            &created_at_str,
        );

        let inserted = sqlx::query(
            "INSERT INTO audit_logs (id, user_id, action, resource_id, metadata_json, prev_hash, entry_hash, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             RETURNING seq",
        )
        .bind(&id_str)
        .bind(user_id.map(|u| u.to_string()))
        .bind(action_str)
        .bind(resource_id)
        .bind(metadata_json)
        .bind(&prev_hash)
        .bind(&entry_hash)
        .bind(&created_at_str)
        .fetch_one(&mut *tx)
        .await
        .map_err(map_sqlx_error)?;

        let seq: i64 = inserted.try_get("seq").map_err(map_sqlx_error)?;
        tx.commit().await.map_err(map_sqlx_error)?;

        Ok(AuditLogRecord {
            seq,
            id,
            user_id,
            action,
            resource_id: resource_id.map(str::to_owned),
            metadata_json: metadata_json.to_owned(),
            prev_hash,
            entry_hash,
            created_at: now,
        })
    }

    /// Lists audit logs for a specific user ordered newest-first.
    pub async fn list_audit_logs_for_user(
        &self,
        user_id: Uuid,
        limit: i64,
    ) -> Result<Vec<AuditLogRecord>, DbError> {
        let clamped_limit = limit.clamp(1, 500);
        let rows = sqlx::query(
            "SELECT seq, id, user_id, action, resource_id, metadata_json, prev_hash, entry_hash, created_at
             FROM audit_logs
             WHERE user_id = ?1
             ORDER BY seq DESC
             LIMIT ?2",
        )
        .bind(user_id.to_string())
        .bind(clamped_limit)
        .fetch_all(&self.pool)
        .await
        .map_err(map_sqlx_error)?;

        rows.iter().map(audit_from_row).collect()
    }

    /// Walks the entire `audit_logs` table in `seq ASC` order and verifies the SHA-256 hash chain.
    pub async fn verify_audit_chain(&self) -> Result<bool, DbError> {
        let rows = sqlx::query(
            "SELECT id, action, metadata_json, prev_hash, entry_hash, created_at
             FROM audit_logs
             ORDER BY seq ASC",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(map_sqlx_error)?;

        let mut expected_prev = GENESIS_PREV_HASH.to_owned();
        for row in rows {
            let id: String = row.try_get("id").map_err(map_sqlx_error)?;
            let action: String = row.try_get("action").map_err(map_sqlx_error)?;
            let metadata_json: String = row.try_get("metadata_json").map_err(map_sqlx_error)?;
            let prev_hash: String = row.try_get("prev_hash").map_err(map_sqlx_error)?;
            let entry_hash: String = row.try_get("entry_hash").map_err(map_sqlx_error)?;
            let created_at: String = row.try_get("created_at").map_err(map_sqlx_error)?;

            if prev_hash != expected_prev {
                return Ok(false);
            }

            let recomputed =
                compute_audit_entry_hash(&prev_hash, &id, &action, &metadata_json, &created_at);
            if entry_hash != recomputed {
                return Ok(false);
            }

            expected_prev = entry_hash;
        }

        Ok(true)
    }
}

fn compute_audit_entry_hash(
    prev_hash: &str,
    id: &str,
    action: &str,
    metadata_json: &str,
    created_at: &str,
) -> String {
    let mut hasher = Sha256::new();
    hasher.update(prev_hash.as_bytes());
    hasher.update(b"|");
    hasher.update(id.as_bytes());
    hasher.update(b"|");
    hasher.update(action.as_bytes());
    hasher.update(b"|");
    hasher.update(metadata_json.as_bytes());
    hasher.update(b"|");
    hasher.update(created_at.as_bytes());
    hex::encode(hasher.finalize())
}

fn audit_from_row(row: &sqlx::sqlite::SqliteRow) -> Result<AuditLogRecord, DbError> {
    let seq: i64 = row.try_get("seq").map_err(map_sqlx_error)?;
    let id_str: String = row.try_get("id").map_err(map_sqlx_error)?;
    let user_id_opt: Option<String> = row.try_get("user_id").map_err(map_sqlx_error)?;
    let action_str: String = row.try_get("action").map_err(map_sqlx_error)?;
    let resource_id: Option<String> = row.try_get("resource_id").map_err(map_sqlx_error)?;
    let metadata_json: String = row.try_get("metadata_json").map_err(map_sqlx_error)?;
    let prev_hash: String = row.try_get("prev_hash").map_err(map_sqlx_error)?;
    let entry_hash: String = row.try_get("entry_hash").map_err(map_sqlx_error)?;
    let created_at_str: String = row.try_get("created_at").map_err(map_sqlx_error)?;

    Ok(AuditLogRecord {
        seq,
        id: parse_uuid(&id_str)?,
        user_id: user_id_opt.as_deref().map(parse_uuid).transpose()?,
        action: AuditAction::from_db_str(&action_str)?,
        resource_id,
        metadata_json,
        prev_hash,
        entry_hash,
        created_at: parse_timestamp(&created_at_str)?,
    })
}
