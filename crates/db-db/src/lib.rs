#![forbid(unsafe_code)]

mod audit;
mod credits;
mod pool;
mod resources;
mod sessions;
mod users;
mod versioning;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use time::OffsetDateTime;
use uuid::Uuid;

pub use crate::audit::AuditLogRecord;
pub use crate::credits::CreditLedgerRecord;
pub use crate::pool::{DbPool, init_pool};
pub use crate::resources::{
    CleaningSidecarRecord, DataConnectionRecord, NewCleaningSidecar, NewDataConnection, NewDataset,
};
pub use crate::sessions::{ChatMessageRecord, ChatSessionRecord};
pub use crate::versioning::{
    CommitCleanColumnInput, DatasetCommitAction, DatasetCommitColumnEntry, DatasetCommitRecord,
    DatasetHistoryRecord,
};

/// Starter AI credits granted to every newly registered user (US-7.1).
pub const STARTER_AI_CREDITS: i64 = 100;

/// Frozen control-plane persistence error boundary (implemented in Sprint 1).
#[derive(Debug, Error)]
pub enum DbError {
    #[error("record not found")]
    NotFound,
    #[error("email already exists")]
    EmailConflict,
    #[error("username already exists")]
    UsernameConflict,
    #[error("insufficient AI credits")]
    InsufficientCredits,
    #[error("invalid state: {0}")]
    InvalidState(String),
    #[error("database error: {0}")]
    Internal(String),
}

/// Credit ledger entry type matching `@databuddy/contracts`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CreditEntryType {
    StarterGrant,
    Reserve,
    Settle,
    Refund,
}

impl CreditEntryType {
    /// Returns the canonical SQLite storage representation.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::StarterGrant => "starter_grant",
            Self::Reserve => "reserve",
            Self::Settle => "settle",
            Self::Refund => "refund",
        }
    }

    /// Parses a stored SQLite `entry_type` value.
    pub fn from_db_str(raw: &str) -> Result<Self, DbError> {
        match raw {
            "starter_grant" => Ok(Self::StarterGrant),
            "reserve" => Ok(Self::Reserve),
            "settle" => Ok(Self::Settle),
            "refund" => Ok(Self::Refund),
            other => Err(DbError::Internal(format!(
                "unknown credit entry_type `{other}`"
            ))),
        }
    }
}

/// Security audit action taxonomy (hash-chained append-only `audit_logs`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AuditAction {
    AuthSignup,
    AuthLogin,
    DataConnect,
    DataUpload,
    DataDelete,
    CleanApply,
    CleanRevert,
    CleanRestoreColumn,
    CleanRestoreCommit,
    DataExport,
    McpToolCall,
    CreditSettle,
}

impl AuditAction {
    /// Returns the canonical SQLite storage representation.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::AuthSignup => "AUTH_SIGNUP",
            Self::AuthLogin => "AUTH_LOGIN",
            Self::DataConnect => "DATA_CONNECT",
            Self::DataUpload => "DATA_UPLOAD",
            Self::DataDelete => "DATA_DELETE",
            Self::CleanApply => "CLEAN_APPLY",
            Self::CleanRevert => "CLEAN_REVERT",
            Self::CleanRestoreColumn => "CLEAN_RESTORE_COLUMN",
            Self::CleanRestoreCommit => "CLEAN_RESTORE_COMMIT",
            Self::DataExport => "DATA_EXPORT",
            Self::McpToolCall => "MCP_TOOL_CALL",
            Self::CreditSettle => "CREDIT_SETTLE",
        }
    }

    /// Parses a stored SQLite `action` value.
    pub fn from_db_str(raw: &str) -> Result<Self, DbError> {
        match raw {
            "AUTH_SIGNUP" => Ok(Self::AuthSignup),
            "AUTH_LOGIN" => Ok(Self::AuthLogin),
            "DATA_CONNECT" => Ok(Self::DataConnect),
            "DATA_UPLOAD" => Ok(Self::DataUpload),
            "DATA_DELETE" => Ok(Self::DataDelete),
            "CLEAN_APPLY" => Ok(Self::CleanApply),
            "CLEAN_REVERT" => Ok(Self::CleanRevert),
            "CLEAN_RESTORE_COLUMN" => Ok(Self::CleanRestoreColumn),
            "CLEAN_RESTORE_COMMIT" => Ok(Self::CleanRestoreCommit),
            "DATA_EXPORT" => Ok(Self::DataExport),
            "MCP_TOOL_CALL" => Ok(Self::McpToolCall),
            "CREDIT_SETTLE" => Ok(Self::CreditSettle),
            other => Err(DbError::Internal(format!("unknown audit action `{other}`"))),
        }
    }
}

/// Control-plane user record (password hash intentionally excluded from public DTOs).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserRecord {
    pub id: Uuid,
    pub email: String,
    pub username: String,
    pub credits_balance: i64,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

/// Control-plane dataset record scoped strictly to `user_id`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DatasetRecord {
    pub id: Uuid,
    pub user_id: Uuid,
    pub name: String,
    pub source_type: String,
    pub storage_key: String,
    pub sha256_checksum: String,
    pub size_bytes: i64,
    pub has_row_id: bool,
    pub head_commit_version: i64,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

/// Frozen repository trait for atomic, idempotent credit mutations (US-7.2).
#[async_trait]
pub trait CreditRepository: Send + Sync {
    async fn get_balance(&self, user_id: Uuid) -> Result<i64, DbError>;
    async fn reserve(
        &self,
        user_id: Uuid,
        reservation_id: Uuid,
        amount: i64,
    ) -> Result<i64, DbError>;
    async fn settle(
        &self,
        user_id: Uuid,
        reservation_id: Uuid,
        reserved_amount: i64,
        credits_used: i64,
        tokens_in: i64,
        tokens_out: i64,
    ) -> Result<i64, DbError>;
    async fn refund(
        &self,
        user_id: Uuid,
        reservation_id: Uuid,
        amount: i64,
    ) -> Result<i64, DbError>;
}

/// Control-plane SQLite repository facade wrapping `DbPool`.
#[derive(Debug, Clone)]
pub struct Database {
    pub(crate) pool: DbPool,
}

impl Database {
    /// Wraps an already initialized `DbPool`.
    #[must_use]
    pub const fn new(pool: DbPool) -> Self {
        Self { pool }
    }

    /// Initializes the SQLite WAL pool, runs migrations, and returns a ready `Database`.
    pub async fn connect(database_url: &str) -> Result<Self, DbError> {
        let pool = init_pool(database_url).await?;
        Ok(Self::new(pool))
    }

    /// Exposes the underlying `DbPool`.
    #[must_use]
    pub const fn pool(&self) -> &DbPool {
        &self.pool
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use sqlx::Row;

    use super::*;

    struct TempSqliteDb {
        _dir: tempfile::TempDir,
        db: Database,
    }

    impl TempSqliteDb {
        async fn create() -> Result<Self, DbError> {
            let dir = tempfile::tempdir()
                .map_err(|e| DbError::Internal(format!("tempdir error: {e}")))?;
            let path = dir.path().join("databuddy-db-test.sqlite");
            let url = format!("sqlite://{}", path.display());
            let db = Database::connect(&url).await?;
            Ok(Self { _dir: dir, db })
        }
    }

    #[test]
    fn starter_credits_constant_is_pinned() {
        assert_eq!(STARTER_AI_CREDITS, 100);
    }

    #[tokio::test]
    async fn pool_enforces_wal_foreign_keys_and_busy_timeout() -> Result<(), DbError> {
        let env = TempSqliteDb::create().await?;
        let pool = env.db.pool();

        let journal_mode: String = sqlx::query("PRAGMA journal_mode;")
            .fetch_one(pool)
            .await
            .map_err(|e| DbError::Internal(e.to_string()))?
            .try_get(0)
            .map_err(|e| DbError::Internal(e.to_string()))?;
        assert_eq!(journal_mode.to_ascii_lowercase(), "wal");

        let foreign_keys: i64 = sqlx::query("PRAGMA foreign_keys;")
            .fetch_one(pool)
            .await
            .map_err(|e| DbError::Internal(e.to_string()))?
            .try_get(0)
            .map_err(|e| DbError::Internal(e.to_string()))?;
        assert_eq!(foreign_keys, 1);

        let busy_timeout: i64 = sqlx::query("PRAGMA busy_timeout;")
            .fetch_one(pool)
            .await
            .map_err(|e| DbError::Internal(e.to_string()))?
            .try_get(0)
            .map_err(|e| DbError::Internal(e.to_string()))?;
        assert_eq!(busy_timeout, 5_000);

        Ok(())
    }

    #[tokio::test]
    async fn signup_grants_starter_credits_and_detects_conflicts() -> Result<(), DbError> {
        let env = TempSqliteDb::create().await?;
        let db = &env.db;

        let user = db
            .create_user_with_starter_credits(
                "Alice@Example.com",
                "AliceDev",
                "$argon2id$v=19$m=1024,t=1,p=1$salt$hash",
                STARTER_AI_CREDITS,
            )
            .await?;

        assert_eq!(user.credits_balance, 100);
        assert_eq!(db.get_balance(user.id).await?, 100);

        let ledger = db.list_credit_ledger(user.id, 10).await?;
        assert_eq!(ledger.len(), 1);
        assert_eq!(ledger[0].entry_type, CreditEntryType::StarterGrant);
        assert_eq!(ledger[0].delta, 100);
        assert_eq!(ledger[0].balance_after, 100);

        // Case-insensitive login lookup by email and username
        let by_email = db.find_user_for_login("alice@example.com").await?;
        assert!(by_email.is_some());
        if let Some((found, hash)) = by_email {
            assert_eq!(found.id, user.id);
            assert!(hash.starts_with("$argon2id$"));
        }

        let by_username = db.find_user_for_login("alicedev").await?;
        assert!(by_username.is_some());

        let by_id = db.find_user_by_id(user.id).await?;
        assert_eq!(by_id, Some(user));

        // Duplicate email (case-insensitive) -> EmailConflict
        let email_dup = db
            .create_user_with_starter_credits("alice@example.com", "otheruser", "hash", 100)
            .await;
        assert!(matches!(email_dup, Err(DbError::EmailConflict)));

        // Duplicate username (case-insensitive) -> UsernameConflict
        let username_dup = db
            .create_user_with_starter_credits("other@example.com", "alicedev", "hash", 100)
            .await;
        assert!(matches!(username_dup, Err(DbError::UsernameConflict)));

        Ok(())
    }

    #[tokio::test]
    async fn concurrent_credit_double_spend_never_goes_negative() -> Result<(), DbError> {
        let env = TempSqliteDb::create().await?;
        let db = Arc::new(env.db.clone());

        let user = db
            .create_user_with_starter_credits("race@example.com", "racer", "hash", 3)
            .await?;

        let mut handles = Vec::with_capacity(10);
        for _ in 0..10 {
            let db_clone = Arc::clone(&db);
            let uid = user.id;
            handles.push(tokio::spawn(async move {
                db_clone.reserve(uid, Uuid::new_v4(), 1).await
            }));
        }

        let mut succeeded = 0_usize;
        let mut insufficient = 0_usize;

        for handle in handles {
            let outcome = handle
                .await
                .map_err(|e| DbError::Internal(format!("join error: {e}")))?;
            match outcome {
                Ok(bal) => {
                    assert!(bal >= 0);
                    succeeded += 1;
                }
                Err(DbError::InsufficientCredits) => {
                    insufficient += 1;
                }
                Err(other) => return Err(other),
            }
        }

        assert_eq!(succeeded, 3);
        assert_eq!(insufficient, 7);
        assert_eq!(db.get_balance(user.id).await?, 0);

        Ok(())
    }

    #[tokio::test]
    async fn idempotent_reserve_settle_and_refund_never_double_apply() -> Result<(), DbError> {
        let env = TempSqliteDb::create().await?;
        let db = &env.db;

        let user = db
            .create_user_with_starter_credits("idemp@example.com", "idemp", "hash", 100)
            .await?;

        // Reserve 10, replay reserve -> still 90
        let res_settle = Uuid::new_v4();
        let bal1 = db.reserve(user.id, res_settle, 10).await?;
        let bal1_replay = db.reserve(user.id, res_settle, 10).await?;
        assert_eq!(bal1, 90);
        assert_eq!(bal1_replay, 90);

        // Settle used 4 of 10 (returns 6) -> 96, replay settle -> still 96
        let bal2 = db.settle(user.id, res_settle, 10, 4, 1_200, 400).await?;
        let bal2_replay = db.settle(user.id, res_settle, 10, 4, 1_200, 400).await?;
        assert_eq!(bal2, 96);
        assert_eq!(bal2_replay, 96);

        // Reserve 15 -> 81, refund 15 -> 96, replay refund -> still 96 (never double-credits!)
        let res_refund = Uuid::new_v4();
        let bal3 = db.reserve(user.id, res_refund, 15).await?;
        assert_eq!(bal3, 81);
        let bal4 = db.refund(user.id, res_refund, 15).await?;
        let bal4_replay = db.refund(user.id, res_refund, 15).await?;
        assert_eq!(bal4, 96);
        assert_eq!(bal4_replay, 96);

        assert_eq!(db.get_balance(user.id).await?, 96);

        // Verify ledger rows (1 starter_grant + 2 reserve + 1 settle + 1 refund = 5)
        let ledger = db.list_credit_ledger(user.id, 20).await?;
        assert_eq!(ledger.len(), 5);

        Ok(())
    }

    #[tokio::test]
    async fn cross_tenant_resources_return_not_found() -> Result<(), DbError> {
        let env = TempSqliteDb::create().await?;
        let db = &env.db;

        let alice = db
            .create_user_with_starter_credits("a@example.com", "alice", "h", 100)
            .await?;
        let bob = db
            .create_user_with_starter_credits("b@example.com", "bob", "h", 100)
            .await?;

        let conn_id = Uuid::new_v4();
        let _conn = db
            .create_connection(NewDataConnection {
                id: conn_id,
                user_id: alice.id,
                name: "prod-pg".to_owned(),
                kind: "postgres".to_owned(),
                encrypted_nonce: vec![1_u8; 12],
                encrypted_credentials: vec![2_u8; 32],
            })
            .await?;

        assert!(matches!(
            db.get_connection(bob.id, conn_id).await,
            Err(DbError::NotFound)
        ));
        assert!(matches!(
            db.delete_connection(bob.id, conn_id).await,
            Err(DbError::NotFound)
        ));

        let ds_id = Uuid::new_v4();
        let _ds = db
            .create_dataset(NewDataset {
                id: ds_id,
                user_id: alice.id,
                connection_id: Some(conn_id),
                name: "sales.parquet".to_owned(),
                source_type: "upload".to_owned(),
                storage_key: "datasets/sales.parquet".to_owned(),
                sha256_checksum: "abc123".to_owned(),
                size_bytes: 1024,
                has_row_id: true,
            })
            .await?;

        assert!(matches!(
            db.get_dataset(bob.id, ds_id).await,
            Err(DbError::NotFound)
        ));
        assert!(matches!(
            db.delete_dataset(bob.id, ds_id).await,
            Err(DbError::NotFound)
        ));

        // Bob cannot attach a sidecar to Alice's dataset
        let bad_sidecar = db
            .create_sidecar(NewCleaningSidecar {
                id: Uuid::new_v4(),
                dataset_id: ds_id,
                user_id: bob.id,
                column_name: "price".to_owned(),
                transform: "fill_median".to_owned(),
                storage_key: "sidecars/bad.parquet".to_owned(),
            })
            .await;
        assert!(matches!(bad_sidecar, Err(DbError::NotFound)));

        // Alice can create, list, deactivate, and delete her own sidecar
        let sidecar_id = Uuid::new_v4();
        let sidecar = db
            .create_sidecar(NewCleaningSidecar {
                id: sidecar_id,
                dataset_id: ds_id,
                user_id: alice.id,
                column_name: "price".to_owned(),
                transform: "fill_median".to_owned(),
                storage_key: "sidecars/good.parquet".to_owned(),
            })
            .await?;
        assert!(sidecar.active);
        assert_eq!(db.list_active_sidecars(alice.id, ds_id).await?.len(), 1);
        assert!(matches!(
            db.set_sidecar_active(bob.id, sidecar_id, false).await,
            Err(DbError::NotFound)
        ));
        db.set_sidecar_active(alice.id, sidecar_id, false).await?;
        assert!(db.list_active_sidecars(alice.id, ds_id).await?.is_empty());
        assert_eq!(db.list_sidecars(alice.id, ds_id).await?.len(), 1);

        Ok(())
    }

    #[tokio::test]
    async fn audit_log_hash_chain_verifies_and_detects_tampering() -> Result<(), DbError> {
        let env = TempSqliteDb::create().await?;
        let db = &env.db;

        let uid = Uuid::new_v4();
        let e1 = db
            .append_audit_log(
                Some(uid),
                AuditAction::AuthSignup,
                None,
                r#"{"method":"password"}"#,
            )
            .await?;
        let e2 = db
            .append_audit_log(
                Some(uid),
                AuditAction::DataUpload,
                Some("ds-1"),
                r#"{"bytes":2048}"#,
            )
            .await?;
        let e3 = db
            .append_audit_log(
                Some(uid),
                AuditAction::CreditSettle,
                Some("res-1"),
                r#"{"credits":4}"#,
            )
            .await?;

        assert_eq!(e2.prev_hash, e1.entry_hash);
        assert_eq!(e3.prev_hash, e2.entry_hash);
        assert!(db.verify_audit_chain().await?);

        // Tamper with middle row directly via SQL UPDATE
        sqlx::query("UPDATE audit_logs SET metadata_json = ?1 WHERE seq = ?2")
            .bind(r#"{"bytes":999999}"#)
            .bind(e2.seq)
            .execute(db.pool())
            .await
            .map_err(|e| DbError::Internal(e.to_string()))?;

        assert!(!db.verify_audit_chain().await?);
        Ok(())
    }

    #[tokio::test]
    async fn chat_sessions_crud_messages_cascade_and_cross_tenant_isolation() -> Result<(), DbError>
    {
        let env = TempSqliteDb::create().await?;
        let db = &env.db;

        let alice = db
            .create_user_with_starter_credits("chat-a@example.com", "chata", "h", 100)
            .await?;
        let bob = db
            .create_user_with_starter_credits("chat-b@example.com", "chatb", "h", 100)
            .await?;

        let ds_id = Uuid::new_v4();
        let _ds = db
            .create_dataset(NewDataset {
                id: ds_id,
                user_id: alice.id,
                connection_id: None,
                name: "revenue.csv".to_owned(),
                source_type: "upload_csv".to_owned(),
                storage_key: "datasets/revenue.parquet".to_owned(),
                sha256_checksum: "deadbeef".to_owned(),
                size_bytes: 512,
                has_row_id: true,
            })
            .await?;

        // Bob cannot create a session linked to Alice's dataset
        assert!(matches!(
            db.create_chat_session(bob.id, Some(ds_id), "Stolen").await,
            Err(DbError::NotFound)
        ));

        // Alice creates two sessions: one unlinked, one linked to her dataset
        let s1 = db.create_chat_session(alice.id, None, "New Chat").await?;
        assert_eq!(s1.dataset_id, None);
        assert_eq!(s1.dataset_name, None);
        assert_eq!(s1.message_count, 0);

        let s2 = db
            .create_chat_session(alice.id, Some(ds_id), "Revenue Analysis")
            .await?;
        assert_eq!(s2.dataset_id, Some(ds_id));
        assert_eq!(s2.dataset_name.as_deref(), Some("revenue.csv"));
        assert_eq!(s2.message_count, 0);

        // Append messages to s1 -> bumps message_count and updated_at
        let m1 = db
            .append_chat_message(alice.id, s1.id, "user", "Summarize revenue", "[]", None)
            .await?;
        let m2 = db
            .append_chat_message(
                alice.id,
                s1.id,
                "assistant",
                "Total revenue is $1M.",
                r#"[{"toolName":"dataset_summary","status":"completed"}]"#,
                Some(2),
            )
            .await?;
        assert_eq!(m1.role, "user");
        assert_eq!(m2.credits_used, Some(2));

        let msgs = db.list_chat_messages(alice.id, s1.id).await?;
        assert_eq!(msgs.len(), 2);
        assert_eq!(msgs[0].id, m1.id);
        assert_eq!(msgs[1].id, m2.id);

        // Listing sessions reflects message_count and updated_at DESC ordering (s1 most recent)
        let listed = db.list_chat_sessions(alice.id).await?;
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[0].id, s1.id);
        assert_eq!(listed[0].message_count, 2);
        assert_eq!(listed[1].id, s2.id);
        assert_eq!(listed[1].dataset_name.as_deref(), Some("revenue.csv"));

        // Update session title while leaving dataset_id unchanged, then link & clear dataset_id
        let renamed = db
            .update_chat_session(alice.id, s2.id, Some("Renamed Analysis"), None)
            .await?;
        assert_eq!(renamed.title, "Renamed Analysis");
        assert_eq!(renamed.dataset_id, Some(ds_id));
        assert_eq!(renamed.dataset_name.as_deref(), Some("revenue.csv"));

        let unlinked = db
            .update_chat_session(alice.id, s2.id, None, Some(None))
            .await?;
        assert_eq!(unlinked.title, "Renamed Analysis");
        assert_eq!(unlinked.dataset_id, None);
        assert_eq!(unlinked.dataset_name, None);

        // Cross-tenant isolation: Bob cannot read, update, delete, list messages, or append to Alice's session
        assert_eq!(db.get_chat_session(bob.id, s1.id).await?, None);
        assert!(matches!(
            db.update_chat_session(bob.id, s1.id, Some("Hacked"), None)
                .await,
            Err(DbError::NotFound)
        ));
        assert!(!db.delete_chat_session(bob.id, s1.id).await?);
        assert!(matches!(
            db.list_chat_messages(bob.id, s1.id).await,
            Err(DbError::NotFound)
        ));
        assert!(matches!(
            db.append_chat_message(bob.id, s1.id, "user", "hi", "[]", None)
                .await,
            Err(DbError::NotFound)
        ));

        // Bob cannot update his own session to link Alice's dataset
        let bob_session = db.create_chat_session(bob.id, None, "Bob Chat").await?;
        assert!(matches!(
            db.update_chat_session(bob.id, bob_session.id, None, Some(Some(ds_id)))
                .await,
            Err(DbError::NotFound)
        ));

        // Delete Alice's s1 -> cascades chat_messages
        assert!(db.delete_chat_session(alice.id, s1.id).await?);
        assert!(!db.delete_chat_session(alice.id, s1.id).await?);
        assert_eq!(db.get_chat_session(alice.id, s1.id).await?, None);

        let remaining_msgs: i64 =
            sqlx::query("SELECT COUNT(*) FROM chat_messages WHERE session_id = ?1")
                .bind(s1.id.to_string())
                .fetch_one(db.pool())
                .await
                .map_err(|e| DbError::Internal(e.to_string()))?
                .try_get(0)
                .map_err(|e| DbError::Internal(e.to_string()))?;
        assert_eq!(remaining_msgs, 0);

        Ok(())
    }

    #[tokio::test]
    async fn commit_log_full_lineage_and_time_travel_restore() -> Result<(), DbError> {
        let env = TempSqliteDb::create().await?;
        let db = &env.db;

        let alice = db
            .create_user_with_starter_credits("ver@example.com", "veruser", "h", 100)
            .await?;

        let ds_id = Uuid::new_v4();
        let ds = db
            .create_dataset(NewDataset {
                id: ds_id,
                user_id: alice.id,
                connection_id: None,
                name: "orders.parquet".to_owned(),
                source_type: "upload_csv".to_owned(),
                storage_key: "datasets/orders.parquet".to_owned(),
                sha256_checksum: "abc".to_owned(),
                size_bytes: 2048,
                has_row_id: true,
            })
            .await?;
        assert_eq!(ds.head_commit_version, 0);

        // v1: clean `name` (trim_whitespace) -> column_version 1, parent 0
        let s1_id = Uuid::new_v4();
        let (s1, c1) = db
            .commit_clean_column(CommitCleanColumnInput {
                sidecar_id: s1_id,
                dataset_id: ds_id,
                user_id: alice.id,
                column_name: "name".to_owned(),
                transform: "trim_whitespace".to_owned(),
                params_json: "{}".to_owned(),
                storage_key: "sidecars/name_v1.parquet".to_owned(),
                is_row_filter: false,
                summary_json: r#"{"changed":10}"#.to_owned(),
            })
            .await?;
        assert_eq!(s1.column_version, 1);
        assert_eq!(s1.parent_column_version, 0);
        assert_eq!(s1.created_commit_version, 1);
        assert!(s1.active);
        assert_eq!(c1.commit_version, 1);
        assert_eq!(c1.parent_commit_version, 0);
        assert_eq!(c1.action, DatasetCommitAction::ApplyClean);
        assert_eq!(c1.columns.len(), 1);

        // v2: clean `name` again (to_uppercase) -> column_version 2, parent 1
        let s2_id = Uuid::new_v4();
        let (s2, c2) = db
            .commit_clean_column(CommitCleanColumnInput {
                sidecar_id: s2_id,
                dataset_id: ds_id,
                user_id: alice.id,
                column_name: "name".to_owned(),
                transform: "to_uppercase".to_owned(),
                params_json: "{}".to_owned(),
                storage_key: "sidecars/name_v2.parquet".to_owned(),
                is_row_filter: false,
                summary_json: r#"{"changed":12}"#.to_owned(),
            })
            .await?;
        assert_eq!(s2.column_version, 2);
        assert_eq!(s2.parent_column_version, 1);
        assert_eq!(c2.commit_version, 2);
        assert_eq!(c2.parent_commit_version, 1);
        assert_eq!(c2.columns.len(), 1);
        assert_eq!(c2.columns[0].sidecar_id, s2_id);

        // v3: clean `price` (fill_null_median) -> column_version 1, parent 0
        let s3_id = Uuid::new_v4();
        let (s3, c3) = db
            .commit_clean_column(CommitCleanColumnInput {
                sidecar_id: s3_id,
                dataset_id: ds_id,
                user_id: alice.id,
                column_name: "price".to_owned(),
                transform: "fill_null_median".to_owned(),
                params_json: "{}".to_owned(),
                storage_key: "sidecars/price_v1.parquet".to_owned(),
                is_row_filter: false,
                summary_json: r#"{"changed":3}"#.to_owned(),
            })
            .await?;
        assert_eq!(s3.column_version, 1);
        assert_eq!(c3.commit_version, 3);
        assert_eq!(c3.columns.len(), 2);

        let active_at_v3 = db.list_active_sidecars(alice.id, ds_id).await?;
        assert_eq!(active_at_v3.len(), 2);
        assert_eq!(active_at_v3[0].id, s2_id);
        assert_eq!(active_at_v3[1].id, s3_id);

        // v4: restore column `name` to v1 -> keeps `price` v1 active and switches `name` to s1
        let c4 = db
            .restore_column_version(alice.id, ds_id, "name", 1)
            .await?;
        assert_eq!(c4.commit_version, 4);
        assert_eq!(c4.parent_commit_version, 3);
        assert_eq!(c4.action, DatasetCommitAction::RestoreColumn);
        assert_eq!(c4.target_column.as_deref(), Some("name"));
        assert_eq!(c4.sidecar_id, Some(s1_id));
        assert_eq!(c4.restored_from_column_version, Some(1));
        assert_eq!(c4.columns.len(), 2);

        let active_at_v4 = db.list_active_sidecars(alice.id, ds_id).await?;
        assert_eq!(active_at_v4.len(), 2);
        assert_eq!(active_at_v4[0].id, s1_id);
        assert_eq!(active_at_v4[1].id, s3_id);

        // Historical sidecar lookup still fetches both v1 and v2 cleanly
        let fetched_v1 = db
            .get_sidecar_by_column_version(alice.id, ds_id, "name", 1)
            .await?;
        let fetched_v2 = db
            .get_sidecar_by_column_version(alice.id, ds_id, "name", 2)
            .await?;
        assert_eq!(fetched_v1.id, s1_id);
        assert!(fetched_v1.active);
        assert_eq!(fetched_v2.id, s2_id);
        assert!(!fetched_v2.active);

        // v5: restore entire dataset commit to v0 (immutable raw base)
        let c5 = db.restore_dataset_commit(alice.id, ds_id, 0).await?;
        assert_eq!(c5.commit_version, 5);
        assert_eq!(c5.parent_commit_version, 4);
        assert_eq!(c5.action, DatasetCommitAction::RestoreCommit);
        assert_eq!(c5.restored_from_commit, Some(0));
        assert!(c5.columns.is_empty());
        assert!(db.list_active_sidecars(alice.id, ds_id).await?.is_empty());

        // v6: time-travel forward back to commit v3 (restores name v2 + price v1)
        let c6 = db.restore_dataset_commit(alice.id, ds_id, 3).await?;
        assert_eq!(c6.commit_version, 6);
        assert_eq!(c6.parent_commit_version, 5);
        assert_eq!(c6.action, DatasetCommitAction::RestoreCommit);
        assert_eq!(c6.restored_from_commit, Some(3));
        assert_eq!(c6.columns.len(), 2);

        let active_at_v6 = db.list_active_sidecars(alice.id, ds_id).await?;
        assert_eq!(active_at_v6.len(), 2);
        assert_eq!(active_at_v6[0].id, s2_id);
        assert_eq!(active_at_v6[1].id, s3_id);

        // v7: revert single column `price` to raw base (0)
        let c7 = db
            .restore_column_version(alice.id, ds_id, "price", 0)
            .await?;
        assert_eq!(c7.commit_version, 7);
        assert_eq!(c7.action, DatasetCommitAction::RevertColumn);
        assert_eq!(c7.restored_from_column_version, Some(0));
        assert_eq!(c7.sidecar_id, None);
        assert_eq!(c7.columns.len(), 1);
        assert_eq!(c7.columns[0].column_name, "name");

        // Verify get_dataset_history ordering (commits DESC, sidecars col ASC + ver ASC)
        let history = db.get_dataset_history(alice.id, ds_id).await?;
        assert_eq!(history.dataset_id, ds_id);
        assert_eq!(history.head_commit_version, 7);
        assert_eq!(history.commits.len(), 7);
        assert_eq!(history.commits[0].commit_version, 7);
        assert_eq!(history.commits[6].commit_version, 1);
        assert_eq!(history.sidecars.len(), 3);
        assert_eq!(history.sidecars[0].column_name, "name");
        assert_eq!(history.sidecars[0].column_version, 1);
        assert_eq!(history.sidecars[1].column_name, "name");
        assert_eq!(history.sidecars[1].column_version, 2);
        assert_eq!(history.sidecars[2].column_name, "price");
        assert_eq!(history.sidecars[2].column_version, 1);

        // Verify dataset head_commit_version updated atomically
        let ds_after = db.get_dataset(alice.id, ds_id).await?;
        assert_eq!(ds_after.head_commit_version, 7);

        // Verify new audit actions round-trip
        for action in [
            AuditAction::CleanRevert,
            AuditAction::CleanRestoreColumn,
            AuditAction::CleanRestoreCommit,
        ] {
            assert_eq!(AuditAction::from_db_str(action.as_str())?, action);
        }

        Ok(())
    }

    #[tokio::test]
    async fn legacy_migration_backfills_duplicate_columns_and_reverted_columns_safely()
    -> Result<(), DbError> {
        let dir =
            tempfile::tempdir().map_err(|e| DbError::Internal(format!("tempdir error: {e}")))?;
        let path = dir.path().join("legacy-databuddy.sqlite");
        let url = format!("sqlite://{}", path.display());

        // Manually bootstrap pre-0003 schema (0001 + 0002) and populate legacy sidecars
        let opts = std::str::FromStr::from_str(&url)
            .map_err(|e: sqlx::Error| DbError::Internal(e.to_string()))?;
        let raw_pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(sqlx::sqlite::SqliteConnectOptions::create_if_missing(
                opts, true,
            ))
            .await
            .map_err(|e| DbError::Internal(e.to_string()))?;

        // Run 0001 and 0002 migrations directly and record them in _sqlx_migrations
        let m1_sql = include_str!("../migrations/0001_init.sql");
        let m2_sql = include_str!("../migrations/0002_chat_sessions.sql");
        let migrator = sqlx::migrate!("./migrations");

        sqlx::query(
            "CREATE TABLE IF NOT EXISTS _sqlx_migrations (
                version BIGINT PRIMARY KEY,
                description TEXT NOT NULL,
                installed_on TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
                success BOOLEAN NOT NULL,
                checksum BLOB NOT NULL,
                execution_time BIGINT NOT NULL
            );",
        )
        .execute(&raw_pool)
        .await
        .map_err(|e| DbError::Internal(e.to_string()))?;

        sqlx::raw_sql(m1_sql)
            .execute(&raw_pool)
            .await
            .map_err(|e| DbError::Internal(e.to_string()))?;
        sqlx::raw_sql(m2_sql)
            .execute(&raw_pool)
            .await
            .map_err(|e| DbError::Internal(e.to_string()))?;

        for migration in migrator.iter().take(2) {
            sqlx::query(
                "INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time)
                 VALUES (?1, ?2, 1, ?3, 1)",
            )
            .bind(migration.version)
            .bind(migration.description.as_ref())
            .bind(migration.checksum.as_ref())
            .execute(&raw_pool)
            .await
            .map_err(|e| DbError::Internal(e.to_string()))?;
        }

        let user_id = Uuid::new_v4();
        let ds_id = Uuid::new_v4();
        let s1_id = Uuid::new_v4();
        let s2_id = Uuid::new_v4();
        let s3_id = Uuid::new_v4();

        sqlx::query(
            "INSERT INTO users (id, email, username, password_hash, credits_balance, created_at, updated_at)
             VALUES (?1, 'leg@example.com', 'legacy', 'hash', 100, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
        )
        .bind(user_id.to_string())
        .execute(&raw_pool)
        .await
        .map_err(|e| DbError::Internal(e.to_string()))?;

        sqlx::query(
            "INSERT INTO datasets (id, user_id, connection_id, name, source_type, storage_key, sha256_checksum, size_bytes, has_row_id, created_at)
             VALUES (?1, ?2, NULL, 'legacy.csv', 'upload_csv', 'datasets/legacy.parquet', 'abc', 100, 1, '2026-01-01T00:00:00Z')",
        )
        .bind(ds_id.to_string())
        .bind(user_id.to_string())
        .execute(&raw_pool)
        .await
        .map_err(|e| DbError::Internal(e.to_string()))?;

        // Two legacy sidecars for the SAME column `price` (both erroneously active=1) + one reverted column `city` (active=0)
        for (sid, col, tr, active, ts) in [
            (
                s1_id,
                "price",
                "fill_null_mean",
                1_i64,
                "2026-01-01T00:01:00Z",
            ),
            (
                s2_id,
                "price",
                "fill_null_median",
                1_i64,
                "2026-01-01T00:02:00Z",
            ),
            (
                s3_id,
                "city",
                "drop_null_rows",
                0_i64,
                "2026-01-01T00:03:00Z",
            ),
        ] {
            sqlx::query(
                "INSERT INTO cleaning_sidecars (id, dataset_id, user_id, column_name, transform, storage_key, active, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, 'sidecars/leg.parquet', ?6, ?7)",
            )
            .bind(sid.to_string())
            .bind(ds_id.to_string())
            .bind(user_id.to_string())
            .bind(col)
            .bind(tr)
            .bind(active)
            .bind(ts)
            .execute(&raw_pool)
            .await
            .map_err(|e| DbError::Internal(e.to_string()))?;
        }
        raw_pool.close().await;

        // Now connect via Database::connect -> applies 0003_dataset_commit_log.sql!
        let db = Database::connect(&url).await?;
        let history = db.get_dataset_history(user_id, ds_id).await?;

        // 3 APPLY_CLEAN commits + 1 synthetic REVERT_COLUMN commit for `city` = 4
        assert_eq!(history.head_commit_version, 4);
        assert_eq!(history.commits.len(), 4);
        assert_eq!(history.commits[0].action, DatasetCommitAction::RevertColumn);
        assert_eq!(history.commits[0].target_column.as_deref(), Some("city"));
        assert_eq!(history.commits[0].columns.len(), 1);
        assert_eq!(history.commits[0].columns[0].sidecar_id, s2_id);

        // Exactly 1 active sidecar (`price` v2), `city` marked is_row_filter = true
        let active = db.list_active_sidecars(user_id, ds_id).await?;
        assert_eq!(active.len(), 1);
        assert_eq!(active[0].id, s2_id);
        assert_eq!(active[0].column_version, 2);
        assert_eq!(active[0].parent_column_version, 1);

        let city_v1 = db
            .get_sidecar_by_column_version(user_id, ds_id, "city", 1)
            .await?;
        assert!(city_v1.is_row_filter);
        assert!(!city_v1.active);

        // Subsequent commit_clean_column advances cleanly to commit 5, price v3
        let s4_id = Uuid::new_v4();
        let (s4, c5) = db
            .commit_clean_column(CommitCleanColumnInput {
                sidecar_id: s4_id,
                dataset_id: ds_id,
                user_id,
                column_name: "price".to_owned(),
                transform: "cast_type".to_owned(),
                params_json: r#"{"castTarget":"float64"}"#.to_owned(),
                storage_key: "sidecars/price_v3.parquet".to_owned(),
                is_row_filter: false,
                summary_json: "{}".to_owned(),
            })
            .await?;
        assert_eq!(s4.column_version, 3);
        assert_eq!(s4.parent_column_version, 2);
        assert_eq!(c5.commit_version, 5);

        Ok(())
    }

    #[tokio::test]
    async fn row_filter_single_column_restore_rejected_while_full_commit_restore_succeeds()
    -> Result<(), DbError> {
        let env = TempSqliteDb::create().await?;
        let db = &env.db;

        let alice = db
            .create_user_with_starter_credits("rf@example.com", "rfuser", "h", 100)
            .await?;
        let ds_id = Uuid::new_v4();
        let _ = db
            .create_dataset(NewDataset {
                id: ds_id,
                user_id: alice.id,
                connection_id: None,
                name: "rf.parquet".to_owned(),
                source_type: "upload_csv".to_owned(),
                storage_key: "datasets/rf.parquet".to_owned(),
                sha256_checksum: "123".to_owned(),
                size_bytes: 512,
                has_row_id: true,
            })
            .await?;

        // v1: row-filtering clean on `email`
        let rf_sidecar_id = Uuid::new_v4();
        let _ = db
            .commit_clean_column(CommitCleanColumnInput {
                sidecar_id: rf_sidecar_id,
                dataset_id: ds_id,
                user_id: alice.id,
                column_name: "email".to_owned(),
                transform: "drop_null_rows".to_owned(),
                params_json: "{}".to_owned(),
                storage_key: "sidecars/email_v1.parquet".to_owned(),
                is_row_filter: true,
                summary_json: "{}".to_owned(),
            })
            .await?;

        // v2: dependent column clean on `score` computed on post-filter row set
        let dep_sidecar_id = Uuid::new_v4();
        let _ = db
            .commit_clean_column(CommitCleanColumnInput {
                sidecar_id: dep_sidecar_id,
                dataset_id: ds_id,
                user_id: alice.id,
                column_name: "score".to_owned(),
                transform: "fill_null_mean".to_owned(),
                params_json: "{}".to_owned(),
                storage_key: "sidecars/score_v1.parquet".to_owned(),
                is_row_filter: false,
                summary_json: "{}".to_owned(),
            })
            .await?;

        // Attempting to independently revert `email` to v0 MUST fail with DbError::InvalidState
        let err = db.restore_column_version(alice.id, ds_id, "email", 0).await;
        assert!(matches!(err, Err(DbError::InvalidState(_))));
        if let Err(DbError::InvalidState(msg)) = err {
            assert!(msg.contains("restore-commit"));
        }

        // Full snapshot restore to commit 0 MUST succeed cleanly
        let c3 = db.restore_dataset_commit(alice.id, ds_id, 0).await?;
        assert_eq!(c3.commit_version, 3);
        assert!(c3.columns.is_empty());
        assert!(db.list_active_sidecars(alice.id, ds_id).await?.is_empty());

        // v4: clean `score` on unfiltered raw rows (commit 4), then attempt to restore `email` v1 (row-filter)
        let _ = db
            .commit_clean_column(CommitCleanColumnInput {
                sidecar_id: Uuid::new_v4(),
                dataset_id: ds_id,
                user_id: alice.id,
                column_name: "score".to_owned(),
                transform: "fill_null_median".to_owned(),
                params_json: "{}".to_owned(),
                storage_key: "sidecars/score_v2.parquet".to_owned(),
                is_row_filter: false,
                summary_json: "{}".to_owned(),
            })
            .await?;

        let err2 = db.restore_column_version(alice.id, ds_id, "email", 1).await;
        assert!(matches!(err2, Err(DbError::InvalidState(_))));

        // Restoring full snapshot commit 2 (email v1 + score v1) succeeds atomically
        let c5 = db.restore_dataset_commit(alice.id, ds_id, 2).await?;
        assert_eq!(c5.commit_version, 5);
        assert_eq!(c5.columns.len(), 2);
        let active = db.list_active_sidecars(alice.id, ds_id).await?;
        assert_eq!(active[0].id, rf_sidecar_id);
        assert_eq!(active[1].id, dep_sidecar_id);

        Ok(())
    }

    #[tokio::test]
    async fn versioning_cross_tenant_isolation_and_invalid_version_targets() -> Result<(), DbError>
    {
        let env = TempSqliteDb::create().await?;
        let db = &env.db;

        let alice = db
            .create_user_with_starter_credits("iso-a@example.com", "isoa", "h", 100)
            .await?;
        let bob = db
            .create_user_with_starter_credits("iso-b@example.com", "isob", "h", 100)
            .await?;

        let ds_id = Uuid::new_v4();
        let _ = db
            .create_dataset(NewDataset {
                id: ds_id,
                user_id: alice.id,
                connection_id: None,
                name: "private.parquet".to_owned(),
                source_type: "upload_csv".to_owned(),
                storage_key: "datasets/private.parquet".to_owned(),
                sha256_checksum: "xyz".to_owned(),
                size_bytes: 256,
                has_row_id: true,
            })
            .await?;

        let _ = db
            .commit_clean_column(CommitCleanColumnInput {
                sidecar_id: Uuid::new_v4(),
                dataset_id: ds_id,
                user_id: alice.id,
                column_name: "title".to_owned(),
                transform: "trim_whitespace".to_owned(),
                params_json: "{}".to_owned(),
                storage_key: "sidecars/title_v1.parquet".to_owned(),
                is_row_filter: false,
                summary_json: "{}".to_owned(),
            })
            .await?;

        // Bob ALWAYS gets NotFound on every versioning operation (even with negative targets!)
        assert!(matches!(
            db.get_dataset_history(bob.id, ds_id).await,
            Err(DbError::NotFound)
        ));
        assert!(matches!(
            db.get_sidecar_by_column_version(bob.id, ds_id, "title", 1)
                .await,
            Err(DbError::NotFound)
        ));
        assert!(matches!(
            db.restore_column_version(bob.id, ds_id, "title", 0).await,
            Err(DbError::NotFound)
        ));
        assert!(matches!(
            db.restore_column_version(bob.id, ds_id, "title", -1).await,
            Err(DbError::NotFound)
        ));
        assert!(matches!(
            db.restore_dataset_commit(bob.id, ds_id, 0).await,
            Err(DbError::NotFound)
        ));
        assert!(matches!(
            db.restore_dataset_commit(bob.id, ds_id, -1).await,
            Err(DbError::NotFound)
        ));
        assert!(matches!(
            db.commit_clean_column(CommitCleanColumnInput {
                sidecar_id: Uuid::new_v4(),
                dataset_id: ds_id,
                user_id: bob.id,
                column_name: "title".to_owned(),
                transform: "to_lowercase".to_owned(),
                params_json: "{}".to_owned(),
                storage_key: "sidecars/hijack.parquet".to_owned(),
                is_row_filter: false,
                summary_json: "{}".to_owned(),
            })
            .await,
            Err(DbError::NotFound)
        ));

        // Alice invalid targets: negative -> InvalidState, out-of-range -> NotFound
        assert!(matches!(
            db.restore_column_version(alice.id, ds_id, "title", -1)
                .await,
            Err(DbError::InvalidState(_))
        ));
        assert!(matches!(
            db.restore_column_version(alice.id, ds_id, "title", 99)
                .await,
            Err(DbError::NotFound)
        ));
        assert!(matches!(
            db.restore_dataset_commit(alice.id, ds_id, -1).await,
            Err(DbError::InvalidState(_))
        ));
        assert!(matches!(
            db.restore_dataset_commit(alice.id, ds_id, 99).await,
            Err(DbError::NotFound)
        ));
        assert!(matches!(
            db.get_sidecar_by_column_version(alice.id, ds_id, "title", 0)
                .await,
            Err(DbError::InvalidState(_))
        ));
        assert!(matches!(
            db.get_sidecar_by_column_version(alice.id, ds_id, "title", 99)
                .await,
            Err(DbError::NotFound)
        ));

        Ok(())
    }

    #[tokio::test]
    async fn concurrent_commit_clean_column_preserves_monotonic_versions_and_single_active()
    -> Result<(), DbError> {
        let env = TempSqliteDb::create().await?;
        let db = Arc::new(env.db.clone());

        let alice = db
            .create_user_with_starter_credits("conc@example.com", "concuser", "h", 100)
            .await?;
        let ds_id = Uuid::new_v4();
        let _ = db
            .create_dataset(NewDataset {
                id: ds_id,
                user_id: alice.id,
                connection_id: None,
                name: "conc.parquet".to_owned(),
                source_type: "upload_csv".to_owned(),
                storage_key: "datasets/conc.parquet".to_owned(),
                sha256_checksum: "999".to_owned(),
                size_bytes: 1024,
                has_row_id: true,
            })
            .await?;

        let mut handles = Vec::with_capacity(5);
        for idx in 0..5 {
            let db_clone = Arc::clone(&db);
            let uid = alice.id;
            handles.push(tokio::spawn(async move {
                db_clone
                    .commit_clean_column(CommitCleanColumnInput {
                        sidecar_id: Uuid::new_v4(),
                        dataset_id: ds_id,
                        user_id: uid,
                        column_name: "notes".to_owned(),
                        transform: "trim_whitespace".to_owned(),
                        params_json: "{}".to_owned(),
                        storage_key: format!("sidecars/notes_{idx}.parquet"),
                        is_row_filter: false,
                        summary_json: format!(r#"{{"idx":{idx}}}"#),
                    })
                    .await
            }));
        }

        let mut commit_versions = Vec::with_capacity(5);
        let mut column_versions = Vec::with_capacity(5);

        for handle in handles {
            let (sidecar, commit) = handle
                .await
                .map_err(|e| DbError::Internal(format!("join error: {e}")))??;
            commit_versions.push(commit.commit_version);
            column_versions.push(sidecar.column_version);
        }

        commit_versions.sort_unstable();
        column_versions.sort_unstable();
        assert_eq!(commit_versions, vec![1, 2, 3, 4, 5]);
        assert_eq!(column_versions, vec![1, 2, 3, 4, 5]);

        let active = db.list_active_sidecars(alice.id, ds_id).await?;
        assert_eq!(active.len(), 1);
        assert_eq!(active[0].column_version, 5);
        assert_eq!(active[0].created_commit_version, 5);

        let history = db.get_dataset_history(alice.id, ds_id).await?;
        assert_eq!(history.head_commit_version, 5);
        assert_eq!(history.commits.len(), 5);
        assert_eq!(history.sidecars.len(), 5);

        Ok(())
    }

    // -------------------------------------------------------------------------
    // Adversarial Breaker Tests (Slice 1: crates/db-db)
    // -------------------------------------------------------------------------

    #[tokio::test]
    async fn breaker_concurrent_wal_mixed_commits_restores_and_reads() -> Result<(), DbError> {
        let env = TempSqliteDb::create().await?;
        let db = Arc::new(env.db.clone());

        let alice = db
            .create_user_with_starter_credits("wal-race@example.com", "walrace", "h", 100)
            .await?;
        let ds_id = Uuid::new_v4();
        let _ = db
            .create_dataset(NewDataset {
                id: ds_id,
                user_id: alice.id,
                connection_id: None,
                name: "wal_race.parquet".to_owned(),
                source_type: "upload_csv".to_owned(),
                storage_key: "datasets/wal_race.parquet".to_owned(),
                sha256_checksum: "deadbeef".to_owned(),
                size_bytes: 4096,
                has_row_id: true,
            })
            .await?;

        // Seed commits 1 and 2 so restore tasks always have valid targets
        let _ = db
            .commit_clean_column(CommitCleanColumnInput {
                sidecar_id: Uuid::new_v4(),
                dataset_id: ds_id,
                user_id: alice.id,
                column_name: "col_a".to_owned(),
                transform: "trim_whitespace".to_owned(),
                params_json: "{}".to_owned(),
                storage_key: "sidecars/col_a_seed.parquet".to_owned(),
                is_row_filter: false,
                summary_json: "{}".to_owned(),
            })
            .await?;
        let _ = db
            .commit_clean_column(CommitCleanColumnInput {
                sidecar_id: Uuid::new_v4(),
                dataset_id: ds_id,
                user_id: alice.id,
                column_name: "col_b".to_owned(),
                transform: "to_lowercase".to_owned(),
                params_json: "{}".to_owned(),
                storage_key: "sidecars/col_b_seed.parquet".to_owned(),
                is_row_filter: false,
                summary_json: "{}".to_owned(),
            })
            .await?;

        let total_tasks = 24;
        let barrier = Arc::new(tokio::sync::Barrier::new(total_tasks));
        let mut handles = Vec::with_capacity(total_tasks);

        // 8 concurrent commits on col_a
        for idx in 0..8 {
            let db_clone = Arc::clone(&db);
            let bar = Arc::clone(&barrier);
            let uid = alice.id;
            handles.push(tokio::spawn(async move {
                bar.wait().await;
                db_clone
                    .commit_clean_column(CommitCleanColumnInput {
                        sidecar_id: Uuid::new_v4(),
                        dataset_id: ds_id,
                        user_id: uid,
                        column_name: "col_a".to_owned(),
                        transform: "trim_whitespace".to_owned(),
                        params_json: "{}".to_owned(),
                        storage_key: format!("sidecars/col_a_{idx}.parquet"),
                        is_row_filter: false,
                        summary_json: format!(r#"{{"w":{idx}}}"#),
                    })
                    .await
                    .map(|(_, c)| Some(c.commit_version))
            }));
        }

        // 4 concurrent commits on col_b
        for idx in 0..4 {
            let db_clone = Arc::clone(&db);
            let bar = Arc::clone(&barrier);
            let uid = alice.id;
            handles.push(tokio::spawn(async move {
                bar.wait().await;
                db_clone
                    .commit_clean_column(CommitCleanColumnInput {
                        sidecar_id: Uuid::new_v4(),
                        dataset_id: ds_id,
                        user_id: uid,
                        column_name: "col_b".to_owned(),
                        transform: "to_uppercase".to_owned(),
                        params_json: "{}".to_owned(),
                        storage_key: format!("sidecars/col_b_{idx}.parquet"),
                        is_row_filter: false,
                        summary_json: format!(r#"{{"b":{idx}}}"#),
                    })
                    .await
                    .map(|(_, c)| Some(c.commit_version))
            }));
        }

        // 4 concurrent single-column restores on col_a (alternating v1 and v0)
        for idx in 0..4 {
            let db_clone = Arc::clone(&db);
            let bar = Arc::clone(&barrier);
            let uid = alice.id;
            let target_ver = i64::from(idx % 2);
            handles.push(tokio::spawn(async move {
                bar.wait().await;
                db_clone
                    .restore_column_version(uid, ds_id, "col_a", target_ver)
                    .await
                    .map(|c| Some(c.commit_version))
            }));
        }

        // 4 concurrent full-dataset commit restores (commits 0, 1, 2, 1)
        for idx in 0..4 {
            let db_clone = Arc::clone(&db);
            let bar = Arc::clone(&barrier);
            let uid = alice.id;
            let target_commit = i64::from(idx % 3);
            handles.push(tokio::spawn(async move {
                bar.wait().await;
                db_clone
                    .restore_dataset_commit(uid, ds_id, target_commit)
                    .await
                    .map(|c| Some(c.commit_version))
            }));
        }

        // 4 concurrent readers hammering get_dataset_history + list_active_sidecars
        for _ in 0..4 {
            let db_clone = Arc::clone(&db);
            let bar = Arc::clone(&barrier);
            let uid = alice.id;
            handles.push(tokio::spawn(async move {
                bar.wait().await;
                let history = db_clone.get_dataset_history(uid, ds_id).await?;
                assert_eq!(
                    history.commits.len(),
                    usize::try_from(history.head_commit_version).unwrap_or(0)
                );
                let _ = db_clone.list_active_sidecars(uid, ds_id).await?;
                Ok(None)
            }));
        }

        let mut seen_commit_versions = Vec::new();
        for handle in handles {
            let res = handle
                .await
                .map_err(|e| DbError::Internal(format!("join error: {e}")))??;
            if let Some(cv) = res {
                seen_commit_versions.push(cv);
            }
        }

        // 2 seed commits + 20 concurrent write commits = 22 total commits, strictly contiguous 3..=22
        seen_commit_versions.sort_unstable();
        let expected_new: Vec<i64> = (3..=22).collect();
        assert_eq!(seen_commit_versions, expected_new);

        let history = db.get_dataset_history(alice.id, ds_id).await?;
        assert_eq!(history.head_commit_version, 22);
        assert_eq!(history.commits.len(), 22);

        let ds = db.get_dataset(alice.id, ds_id).await?;
        assert_eq!(ds.head_commit_version, 22);

        // Verify per-column versions are contiguous with zero duplicates
        let mut col_a_vers: Vec<i64> = history
            .sidecars
            .iter()
            .filter(|s| s.column_name == "col_a")
            .map(|s| s.column_version)
            .collect();
        col_a_vers.sort_unstable();
        assert_eq!(col_a_vers, (1..=9).collect::<Vec<i64>>());

        let mut col_b_vers: Vec<i64> = history
            .sidecars
            .iter()
            .filter(|s| s.column_name == "col_b")
            .map(|s| s.column_version)
            .collect();
        col_b_vers.sort_unstable();
        assert_eq!(col_b_vers, (1..=5).collect::<Vec<i64>>());

        // Active sidecars MUST match HEAD manifest exactly (IDs and order), at most 1 per column
        let active = db.list_active_sidecars(alice.id, ds_id).await?;
        let head_manifest = &history.commits[0].columns;
        assert_eq!(active.len(), head_manifest.len());
        let active_ids: Vec<Uuid> = active.iter().map(|s| s.id).collect();
        let manifest_ids: Vec<Uuid> = head_manifest.iter().map(|c| c.sidecar_id).collect();
        assert_eq!(active_ids, manifest_ids);

        Ok(())
    }

    #[tokio::test]
    async fn breaker_row_filter_guard_cases_a_b_c() -> Result<(), DbError> {
        let env = TempSqliteDb::create().await?;
        let db = &env.db;

        let alice = db
            .create_user_with_starter_credits("rf-abc@example.com", "rfabc", "h", 100)
            .await?;

        let make_ds = |name: &str| NewDataset {
            id: Uuid::new_v4(),
            user_id: alice.id,
            connection_id: None,
            name: name.to_owned(),
            source_type: "upload_csv".to_owned(),
            storage_key: format!("datasets/{name}"),
            sha256_checksum: "abc".to_owned(),
            size_bytes: 512,
            has_row_id: true,
        };

        // Case A: col A (drop_null_rows) c1 -> col B (trim) c2 -> restore col A to 0 MUST fail
        let ds_a = db.create_dataset(make_ds("case_a.parquet")).await?.id;
        let _ = db
            .commit_clean_column(CommitCleanColumnInput {
                sidecar_id: Uuid::new_v4(),
                dataset_id: ds_a,
                user_id: alice.id,
                column_name: "col_a".to_owned(),
                transform: "drop_null_rows".to_owned(),
                params_json: "{}".to_owned(),
                storage_key: "sidecars/a1.parquet".to_owned(),
                is_row_filter: true,
                summary_json: "{}".to_owned(),
            })
            .await?;
        let _ = db
            .commit_clean_column(CommitCleanColumnInput {
                sidecar_id: Uuid::new_v4(),
                dataset_id: ds_a,
                user_id: alice.id,
                column_name: "col_b".to_owned(),
                transform: "trim_whitespace".to_owned(),
                params_json: "{}".to_owned(),
                storage_key: "sidecars/b1.parquet".to_owned(),
                is_row_filter: false,
                summary_json: "{}".to_owned(),
            })
            .await?;
        assert!(
            matches!(
                db.restore_column_version(alice.id, ds_a, "col_a", 0).await,
                Err(DbError::InvalidState(_))
            ),
            "Case A: reverting row-filter col_a while dependent col_b exists MUST fail"
        );

        // Case B: col B (trim) c1 -> col A (drop_null_rows) c2 -> restore col A to 0 succeeds cleanly
        let ds_b = db.create_dataset(make_ds("case_b.parquet")).await?.id;
        let b_s1 = Uuid::new_v4();
        let _ = db
            .commit_clean_column(CommitCleanColumnInput {
                sidecar_id: b_s1,
                dataset_id: ds_b,
                user_id: alice.id,
                column_name: "col_b".to_owned(),
                transform: "trim_whitespace".to_owned(),
                params_json: "{}".to_owned(),
                storage_key: "sidecars/cb1.parquet".to_owned(),
                is_row_filter: false,
                summary_json: "{}".to_owned(),
            })
            .await?;
        let _ = db
            .commit_clean_column(CommitCleanColumnInput {
                sidecar_id: Uuid::new_v4(),
                dataset_id: ds_b,
                user_id: alice.id,
                column_name: "col_a".to_owned(),
                transform: "drop_null_rows".to_owned(),
                params_json: "{}".to_owned(),
                storage_key: "sidecars/ca1.parquet".to_owned(),
                is_row_filter: true,
                summary_json: "{}".to_owned(),
            })
            .await?;
        let c3 = db
            .restore_column_version(alice.id, ds_b, "col_a", 0)
            .await?;
        assert_eq!(c3.columns.len(), 1);
        assert_eq!(c3.columns[0].sidecar_id, b_s1);

        // Case C: col A (drop_null_rows v1) c1 -> revert col A to v0 c2 -> col B (fill_null_mean v1) c3 -> restore col A to v1 MUST fail
        let ds_c = db.create_dataset(make_ds("case_c.parquet")).await?.id;
        let _ = db
            .commit_clean_column(CommitCleanColumnInput {
                sidecar_id: Uuid::new_v4(),
                dataset_id: ds_c,
                user_id: alice.id,
                column_name: "col_a".to_owned(),
                transform: "drop_null_rows".to_owned(),
                params_json: "{}".to_owned(),
                storage_key: "sidecars/cc_a1.parquet".to_owned(),
                is_row_filter: true,
                summary_json: "{}".to_owned(),
            })
            .await?;
        let _ = db
            .restore_column_version(alice.id, ds_c, "col_a", 0)
            .await?;
        let _ = db
            .commit_clean_column(CommitCleanColumnInput {
                sidecar_id: Uuid::new_v4(),
                dataset_id: ds_c,
                user_id: alice.id,
                column_name: "col_b".to_owned(),
                transform: "fill_null_mean".to_owned(),
                params_json: "{}".to_owned(),
                storage_key: "sidecars/cc_b1.parquet".to_owned(),
                is_row_filter: false,
                summary_json: "{}".to_owned(),
            })
            .await?;
        assert!(
            matches!(
                db.restore_column_version(alice.id, ds_c, "col_a", 1).await,
                Err(DbError::InvalidState(_))
            ),
            "Case C: re-applying old row-filter col_a v1 after col_b was built on unfiltered rows MUST fail"
        );

        Ok(())
    }

    #[tokio::test]
    async fn breaker_row_filter_case_d_lineage_inheritance_on_same_column() -> Result<(), DbError> {
        let env = TempSqliteDb::create().await?;
        let db = &env.db;

        let alice = db
            .create_user_with_starter_credits("rf-d@example.com", "rfd", "h", 100)
            .await?;
        let ds_d = db
            .create_dataset(NewDataset {
                id: Uuid::new_v4(),
                user_id: alice.id,
                connection_id: None,
                name: "case_d.parquet".to_owned(),
                source_type: "upload_csv".to_owned(),
                storage_key: "datasets/case_d.parquet".to_owned(),
                sha256_checksum: "abc".to_owned(),
                size_bytes: 512,
                has_row_id: true,
            })
            .await?
            .id;

        // c1: col_a drop_null_rows (v1, is_row_filter=true)
        let _ = db
            .commit_clean_column(CommitCleanColumnInput {
                sidecar_id: Uuid::new_v4(),
                dataset_id: ds_d,
                user_id: alice.id,
                column_name: "col_a".to_owned(),
                transform: "drop_null_rows".to_owned(),
                params_json: "{}".to_owned(),
                storage_key: "sidecars/cd_a1.parquet".to_owned(),
                is_row_filter: true,
                summary_json: "{}".to_owned(),
            })
            .await?;
        // c2: col_a trim_whitespace (v2, built on v1's filtered row set)
        let (cd_a2, _) = db
            .commit_clean_column(CommitCleanColumnInput {
                sidecar_id: Uuid::new_v4(),
                dataset_id: ds_d,
                user_id: alice.id,
                column_name: "col_a".to_owned(),
                transform: "trim_whitespace".to_owned(),
                params_json: "{}".to_owned(),
                storage_key: "sidecars/cd_a2.parquet".to_owned(),
                is_row_filter: false,
                summary_json: "{}".to_owned(),
            })
            .await?;
        // c3: col_b trim_whitespace (v1, built on filtered row set)
        let _ = db
            .commit_clean_column(CommitCleanColumnInput {
                sidecar_id: Uuid::new_v4(),
                dataset_id: ds_d,
                user_id: alice.id,
                column_name: "col_b".to_owned(),
                transform: "trim_whitespace".to_owned(),
                params_json: "{}".to_owned(),
                storage_key: "sidecars/cd_b1.parquet".to_owned(),
                is_row_filter: false,
                summary_json: "{}".to_owned(),
            })
            .await?;

        assert!(
            cd_a2.is_row_filter,
            "Case D: col_a v2 built on top of row-filter parent v1 MUST inherit is_row_filter = true"
        );
        assert!(
            matches!(
                db.restore_column_version(alice.id, ds_d, "col_a", 0).await,
                Err(DbError::InvalidState(_))
            ),
            "Case D: reverting col_a v2 (whose parent v1 was a row-filter) while col_b exists MUST fail"
        );

        Ok(())
    }

    #[tokio::test]
    async fn breaker_row_filter_case_e_multi_version_earlier_rf_bypass() -> Result<(), DbError> {
        let env = TempSqliteDb::create().await?;
        let db = &env.db;

        let alice = db
            .create_user_with_starter_credits("rf-e@example.com", "rfe", "h", 100)
            .await?;
        let ds_e = db
            .create_dataset(NewDataset {
                id: Uuid::new_v4(),
                user_id: alice.id,
                connection_id: None,
                name: "case_e.parquet".to_owned(),
                source_type: "upload_csv".to_owned(),
                storage_key: "datasets/case_e.parquet".to_owned(),
                sha256_checksum: "abc".to_owned(),
                size_bytes: 512,
                has_row_id: true,
            })
            .await?
            .id;

        // c1: col_a drop_null_rows (v1, rf) -> drops 20 rows
        let _ = db
            .commit_clean_column(CommitCleanColumnInput {
                sidecar_id: Uuid::new_v4(),
                dataset_id: ds_e,
                user_id: alice.id,
                column_name: "col_a".to_owned(),
                transform: "drop_null_rows".to_owned(),
                params_json: "{}".to_owned(),
                storage_key: "sidecars/ce_a1.parquet".to_owned(),
                is_row_filter: true,
                summary_json: "{}".to_owned(),
            })
            .await?;
        // c2: col_b fill_null_mean (v1) -> computed on c1's 80 filtered rows!
        let _ = db
            .commit_clean_column(CommitCleanColumnInput {
                sidecar_id: Uuid::new_v4(),
                dataset_id: ds_e,
                user_id: alice.id,
                column_name: "col_b".to_owned(),
                transform: "fill_null_mean".to_owned(),
                params_json: "{}".to_owned(),
                storage_key: "sidecars/ce_b1.parquet".to_owned(),
                is_row_filter: false,
                summary_json: "{}".to_owned(),
            })
            .await?;
        // c3: col_a remove_duplicates (v2, rf) -> applied_at_commit becomes 3 (> col_b's 2)!
        let _ = db
            .commit_clean_column(CommitCleanColumnInput {
                sidecar_id: Uuid::new_v4(),
                dataset_id: ds_e,
                user_id: alice.id,
                column_name: "col_a".to_owned(),
                transform: "remove_duplicates".to_owned(),
                params_json: "{}".to_owned(),
                storage_key: "sidecars/ce_a2.parquet".to_owned(),
                is_row_filter: true,
                summary_json: "{}".to_owned(),
            })
            .await?;

        // Reverting col_a to 0 MUST fail because col_b at c2 depends on col_a v1 from c1!
        assert!(
            matches!(
                db.restore_column_version(alice.id, ds_e, "col_a", 0).await,
                Err(DbError::InvalidState(_))
            ),
            "Case E: reverting col_a v2 to 0 bypassed row-filter guard because cur.applied_at_commit (3) > col_b (2)"
        );

        Ok(())
    }

    #[tokio::test]
    async fn breaker_row_filter_case_f_cross_column_ghost_filter_restore() -> Result<(), DbError> {
        let env = TempSqliteDb::create().await?;
        let db = &env.db;

        let alice = db
            .create_user_with_starter_credits("rf-f@example.com", "rff", "h", 100)
            .await?;
        let ds_f = db
            .create_dataset(NewDataset {
                id: Uuid::new_v4(),
                user_id: alice.id,
                connection_id: None,
                name: "case_f.parquet".to_owned(),
                source_type: "upload_csv".to_owned(),
                storage_key: "datasets/case_f.parquet".to_owned(),
                sha256_checksum: "abc".to_owned(),
                size_bytes: 512,
                has_row_id: true,
            })
            .await?
            .id;

        // c1: col_a drop_null_rows (v1, rf) -> 80 rows
        let _ = db
            .commit_clean_column(CommitCleanColumnInput {
                sidecar_id: Uuid::new_v4(),
                dataset_id: ds_f,
                user_id: alice.id,
                column_name: "col_a".to_owned(),
                transform: "drop_null_rows".to_owned(),
                params_json: "{}".to_owned(),
                storage_key: "sidecars/cf_a1.parquet".to_owned(),
                is_row_filter: true,
                summary_json: "{}".to_owned(),
            })
            .await?;
        // c2: col_b fill_null_mean (v1) -> Parquet only has col_a's 80 filtered __row_ids!
        let _ = db
            .commit_clean_column(CommitCleanColumnInput {
                sidecar_id: Uuid::new_v4(),
                dataset_id: ds_f,
                user_id: alice.id,
                column_name: "col_b".to_owned(),
                transform: "fill_null_mean".to_owned(),
                params_json: "{}".to_owned(),
                storage_key: "sidecars/cf_b1.parquet".to_owned(),
                is_row_filter: false,
                summary_json: "{}".to_owned(),
            })
            .await?;
        // c3: restore full dataset to raw base (100 rows)
        let _ = db.restore_dataset_commit(alice.id, ds_f, 0).await?;
        // c4: clean col_c on 100 unfiltered rows
        let _ = db
            .commit_clean_column(CommitCleanColumnInput {
                sidecar_id: Uuid::new_v4(),
                dataset_id: ds_f,
                user_id: alice.id,
                column_name: "col_c".to_owned(),
                transform: "trim_whitespace".to_owned(),
                params_json: "{}".to_owned(),
                storage_key: "sidecars/cf_c1.parquet".to_owned(),
                is_row_filter: false,
                summary_json: "{}".to_owned(),
            })
            .await?;

        // Restoring col_b v1 (which only contains 80 filtered __row_ids!) onto unfiltered col_c MUST fail!
        assert!(
            matches!(
                db.restore_column_version(alice.id, ds_f, "col_b", 1).await,
                Err(DbError::InvalidState(_))
            ),
            "Case F: restoring col_b v1 (built under col_a's active row-filter) silently filters col_c / base rows"
        );

        Ok(())
    }

    #[tokio::test]
    async fn breaker_parent_column_version_lineage_after_time_travel() -> Result<(), DbError> {
        let env = TempSqliteDb::create().await?;
        let db = &env.db;

        let alice = db
            .create_user_with_starter_credits("lin@example.com", "linuser", "h", 100)
            .await?;
        let ds_id = Uuid::new_v4();
        let _ = db
            .create_dataset(NewDataset {
                id: ds_id,
                user_id: alice.id,
                connection_id: None,
                name: "lin.parquet".to_owned(),
                source_type: "upload_csv".to_owned(),
                storage_key: "datasets/lin.parquet".to_owned(),
                sha256_checksum: "abc".to_owned(),
                size_bytes: 512,
                has_row_id: true,
            })
            .await?;

        let (v1, _) = db
            .commit_clean_column(CommitCleanColumnInput {
                sidecar_id: Uuid::new_v4(),
                dataset_id: ds_id,
                user_id: alice.id,
                column_name: "city".to_owned(),
                transform: "trim_whitespace".to_owned(),
                params_json: "{}".to_owned(),
                storage_key: "sidecars/city_v1.parquet".to_owned(),
                is_row_filter: false,
                summary_json: "{}".to_owned(),
            })
            .await?;
        assert_eq!(v1.column_version, 1);
        assert_eq!(v1.parent_column_version, 0);

        let (v2, _) = db
            .commit_clean_column(CommitCleanColumnInput {
                sidecar_id: Uuid::new_v4(),
                dataset_id: ds_id,
                user_id: alice.id,
                column_name: "city".to_owned(),
                transform: "to_uppercase".to_owned(),
                params_json: "{}".to_owned(),
                storage_key: "sidecars/city_v2.parquet".to_owned(),
                is_row_filter: false,
                summary_json: "{}".to_owned(),
            })
            .await?;
        assert_eq!(v2.column_version, 2);
        assert_eq!(v2.parent_column_version, 1);

        // Commit 3: restore city to v1
        let _ = db
            .restore_column_version(alice.id, ds_id, "city", 1)
            .await?;

        // Commit 4: apply new clean v3 -> parent MUST be 1, NOT 2!
        let (v3, _) = db
            .commit_clean_column(CommitCleanColumnInput {
                sidecar_id: Uuid::new_v4(),
                dataset_id: ds_id,
                user_id: alice.id,
                column_name: "city".to_owned(),
                transform: "to_lowercase".to_owned(),
                params_json: "{}".to_owned(),
                storage_key: "sidecars/city_v3.parquet".to_owned(),
                is_row_filter: false,
                summary_json: "{}".to_owned(),
            })
            .await?;
        assert_eq!(v3.column_version, 3);
        assert_eq!(v3.parent_column_version, 1);

        // Commit 5: revert city to raw base (0)
        let _ = db
            .restore_column_version(alice.id, ds_id, "city", 0)
            .await?;

        // Commit 6: apply new clean v4 -> parent MUST be 0, NOT 3!
        let (v4, _) = db
            .commit_clean_column(CommitCleanColumnInput {
                sidecar_id: Uuid::new_v4(),
                dataset_id: ds_id,
                user_id: alice.id,
                column_name: "city".to_owned(),
                transform: "trim_whitespace".to_owned(),
                params_json: "{}".to_owned(),
                storage_key: "sidecars/city_v4.parquet".to_owned(),
                is_row_filter: false,
                summary_json: "{}".to_owned(),
            })
            .await?;
        assert_eq!(v4.column_version, 4);
        assert_eq!(v4.parent_column_version, 0);

        Ok(())
    }

    #[tokio::test]
    async fn breaker_list_active_sidecars_matches_head_manifest_order_with_legacy_sidecar()
    -> Result<(), DbError> {
        let env = TempSqliteDb::create().await?;
        let db = &env.db;

        let alice = db
            .create_user_with_starter_credits("ord@example.com", "orduser", "h", 100)
            .await?;
        let ds_id = Uuid::new_v4();
        let _ = db
            .create_dataset(NewDataset {
                id: ds_id,
                user_id: alice.id,
                connection_id: None,
                name: "ord.parquet".to_owned(),
                source_type: "upload_csv".to_owned(),
                storage_key: "datasets/ord.parquet".to_owned(),
                sha256_checksum: "abc".to_owned(),
                size_bytes: 512,
                has_row_id: true,
            })
            .await?;

        // Create a legacy sidecar (created_commit_version == 0) via create_sidecar, then deactivate it
        let legacy_id = Uuid::new_v4();
        let _ = db
            .create_sidecar(NewCleaningSidecar {
                id: legacy_id,
                dataset_id: ds_id,
                user_id: alice.id,
                column_name: "col_legacy".to_owned(),
                transform: "trim_whitespace".to_owned(),
                storage_key: "sidecars/legacy.parquet".to_owned(),
            })
            .await?;
        db.set_sidecar_active(alice.id, legacy_id, false).await?;

        // Commit col_new at commit 1
        let new_id = Uuid::new_v4();
        let _ = db
            .commit_clean_column(CommitCleanColumnInput {
                sidecar_id: new_id,
                dataset_id: ds_id,
                user_id: alice.id,
                column_name: "col_new".to_owned(),
                transform: "to_uppercase".to_owned(),
                params_json: "{}".to_owned(),
                storage_key: "sidecars/new.parquet".to_owned(),
                is_row_filter: false,
                summary_json: "{}".to_owned(),
            })
            .await?;

        // Restore col_legacy v1 at commit 2 -> manifest sets applied_at_commit = 2 (AFTER col_new at 1)
        let c2 = db
            .restore_column_version(alice.id, ds_id, "col_legacy", 1)
            .await?;
        let manifest_ids: Vec<Uuid> = c2.columns.iter().map(|c| c.sidecar_id).collect();
        assert_eq!(manifest_ids, vec![new_id, legacy_id]);

        // list_active_sidecars MUST return sidecars in the exact same manifest application order!
        let active = db.list_active_sidecars(alice.id, ds_id).await?;
        let active_ids: Vec<Uuid> = active.iter().map(|s| s.id).collect();
        assert_eq!(
            active_ids, manifest_ids,
            "list_active_sidecars order disagrees with HEAD dataset_commit_columns applied_at_commit order"
        );

        Ok(())
    }

    #[tokio::test]
    async fn breaker_legacy_migration_v1_active_v2_inactive_no_split_brain() -> Result<(), DbError>
    {
        let dir =
            tempfile::tempdir().map_err(|e| DbError::Internal(format!("tempdir error: {e}")))?;
        let path = dir.path().join("legacy-splitbrain.sqlite");
        let url = format!("sqlite://{}", path.display());

        let opts = std::str::FromStr::from_str(&url)
            .map_err(|e: sqlx::Error| DbError::Internal(e.to_string()))?;
        let raw_pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(sqlx::sqlite::SqliteConnectOptions::create_if_missing(
                opts, true,
            ))
            .await
            .map_err(|e| DbError::Internal(e.to_string()))?;

        let m1_sql = include_str!("../migrations/0001_init.sql");
        let m2_sql = include_str!("../migrations/0002_chat_sessions.sql");
        let migrator = sqlx::migrate!("./migrations");

        sqlx::query(
            "CREATE TABLE IF NOT EXISTS _sqlx_migrations (
                version BIGINT PRIMARY KEY,
                description TEXT NOT NULL,
                installed_on TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
                success BOOLEAN NOT NULL,
                checksum BLOB NOT NULL,
                execution_time BIGINT NOT NULL
            );",
        )
        .execute(&raw_pool)
        .await
        .map_err(|e| DbError::Internal(e.to_string()))?;

        sqlx::raw_sql(m1_sql)
            .execute(&raw_pool)
            .await
            .map_err(|e| DbError::Internal(e.to_string()))?;
        sqlx::raw_sql(m2_sql)
            .execute(&raw_pool)
            .await
            .map_err(|e| DbError::Internal(e.to_string()))?;

        for migration in migrator.iter().take(2) {
            sqlx::query(
                "INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time)
                 VALUES (?1, ?2, 1, ?3, 1)",
            )
            .bind(migration.version)
            .bind(migration.description.as_ref())
            .bind(migration.checksum.as_ref())
            .execute(&raw_pool)
            .await
            .map_err(|e| DbError::Internal(e.to_string()))?;
        }

        let user_id = Uuid::new_v4();
        let ds_id = Uuid::new_v4();
        let price_v1 = Uuid::new_v4();
        let price_v2 = Uuid::new_v4();
        let email_v1 = Uuid::new_v4();
        let email_v2 = Uuid::new_v4();

        sqlx::query(
            "INSERT INTO users (id, email, username, password_hash, credits_balance, created_at, updated_at)
             VALUES (?1, 'sb@example.com', 'sbuser', 'hash', 100, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
        )
        .bind(user_id.to_string())
        .execute(&raw_pool)
        .await
        .map_err(|e| DbError::Internal(e.to_string()))?;

        sqlx::query(
            "INSERT INTO datasets (id, user_id, connection_id, name, source_type, storage_key, sha256_checksum, size_bytes, has_row_id, created_at)
             VALUES (?1, ?2, NULL, 'sb.csv', 'upload_csv', 'datasets/sb.parquet', 'abc', 100, 1, '2026-01-01T00:00:00Z')",
        )
        .bind(ds_id.to_string())
        .bind(user_id.to_string())
        .execute(&raw_pool)
        .await
        .map_err(|e| DbError::Internal(e.to_string()))?;

        // price: v1 is ACTIVE (1), v2 is INACTIVE (0)!
        // email: v1 is remove_duplicates (inactive), v2 is trim_whitespace (active)
        for (sid, col, tr, active, ts) in [
            (
                price_v1,
                "price",
                "fill_null_mean",
                1_i64,
                "2026-01-01T00:01:00Z",
            ),
            (
                price_v2,
                "price",
                "fill_null_median",
                0_i64,
                "2026-01-01T00:02:00Z",
            ),
            (
                email_v1,
                "email",
                "remove_duplicates",
                0_i64,
                "2026-01-01T00:03:00Z",
            ),
            (
                email_v2,
                "email",
                "trim_whitespace",
                1_i64,
                "2026-01-01T00:04:00Z",
            ),
        ] {
            sqlx::query(
                "INSERT INTO cleaning_sidecars (id, dataset_id, user_id, column_name, transform, storage_key, active, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, 'sidecars/leg.parquet', ?6, ?7)",
            )
            .bind(sid.to_string())
            .bind(ds_id.to_string())
            .bind(user_id.to_string())
            .bind(col)
            .bind(tr)
            .bind(active)
            .bind(ts)
            .execute(&raw_pool)
            .await
            .map_err(|e| DbError::Internal(e.to_string()))?;
        }
        raw_pool.close().await;

        let db = Database::connect(&url).await?;
        let history = db.get_dataset_history(user_id, ds_id).await?;
        let active = db.list_active_sidecars(user_id, ds_id).await?;

        // `remove_duplicates` MUST be marked is_row_filter = true
        let fetched_email_v1 = db
            .get_sidecar_by_column_version(user_id, ds_id, "email", 1)
            .await?;
        assert!(fetched_email_v1.is_row_filter);

        // HEAD manifest MUST match list_active_sidecars with ZERO split-brain!
        let head_manifest = &history.commits[0].columns;
        let active_ids: Vec<Uuid> = active.iter().map(|s| s.id).collect();
        let head_manifest_ids: Vec<Uuid> = head_manifest.iter().map(|c| c.sidecar_id).collect();
        assert_eq!(
            head_manifest_ids, active_ids,
            "Migration 0003 created split-brain: HEAD manifest sidecars != active cleaning_sidecars"
        );

        Ok(())
    }

    #[tokio::test]
    async fn breaker_input_validation_rejects_empty_and_whitespace_inputs() -> Result<(), DbError> {
        let env = TempSqliteDb::create().await?;
        let db = &env.db;

        let alice = db
            .create_user_with_starter_credits("val@example.com", "valuser", "h", 100)
            .await?;
        let bob = db
            .create_user_with_starter_credits("val-bob@example.com", "valbob", "h", 100)
            .await?;

        let ds_id = Uuid::new_v4();
        let _ = db
            .create_dataset(NewDataset {
                id: ds_id,
                user_id: alice.id,
                connection_id: None,
                name: "val.parquet".to_owned(),
                source_type: "upload_csv".to_owned(),
                storage_key: "datasets/val.parquet".to_owned(),
                sha256_checksum: "abc".to_owned(),
                size_bytes: 512,
                has_row_id: true,
            })
            .await?;

        // Cross-tenant with empty column_name MUST still return NotFound (never leak existence)
        assert!(matches!(
            db.commit_clean_column(CommitCleanColumnInput {
                sidecar_id: Uuid::new_v4(),
                dataset_id: ds_id,
                user_id: bob.id,
                column_name: String::new(),
                transform: "trim_whitespace".to_owned(),
                params_json: "{}".to_owned(),
                storage_key: "sidecars/x.parquet".to_owned(),
                is_row_filter: false,
                summary_json: "{}".to_owned(),
            })
            .await,
            Err(DbError::NotFound)
        ));
        assert!(matches!(
            db.restore_column_version(bob.id, ds_id, "", 0).await,
            Err(DbError::NotFound)
        ));

        // Empty / whitespace column_name, transform, storage_key MUST be rejected with InvalidState
        assert!(
            matches!(
                db.commit_clean_column(CommitCleanColumnInput {
                    sidecar_id: Uuid::new_v4(),
                    dataset_id: ds_id,
                    user_id: alice.id,
                    column_name: String::new(),
                    transform: "trim_whitespace".to_owned(),
                    params_json: "{}".to_owned(),
                    storage_key: "sidecars/empty.parquet".to_owned(),
                    is_row_filter: false,
                    summary_json: "{}".to_owned(),
                })
                .await,
                Err(DbError::InvalidState(_))
            ),
            "commit_clean_column MUST reject empty column_name"
        );
        assert!(
            matches!(
                db.commit_clean_column(CommitCleanColumnInput {
                    sidecar_id: Uuid::new_v4(),
                    dataset_id: ds_id,
                    user_id: alice.id,
                    column_name: "   ".to_owned(),
                    transform: "trim_whitespace".to_owned(),
                    params_json: "{}".to_owned(),
                    storage_key: "sidecars/ws.parquet".to_owned(),
                    is_row_filter: false,
                    summary_json: "{}".to_owned(),
                })
                .await,
                Err(DbError::InvalidState(_))
            ),
            "commit_clean_column MUST reject whitespace-only column_name"
        );
        assert!(
            matches!(
                db.commit_clean_column(CommitCleanColumnInput {
                    sidecar_id: Uuid::new_v4(),
                    dataset_id: ds_id,
                    user_id: alice.id,
                    column_name: "city".to_owned(),
                    transform: "   ".to_owned(),
                    params_json: "{}".to_owned(),
                    storage_key: "sidecars/ws_tr.parquet".to_owned(),
                    is_row_filter: false,
                    summary_json: "{}".to_owned(),
                })
                .await,
                Err(DbError::InvalidState(_))
            ),
            "commit_clean_column MUST reject blank transform"
        );
        assert!(
            matches!(
                db.commit_clean_column(CommitCleanColumnInput {
                    sidecar_id: Uuid::new_v4(),
                    dataset_id: ds_id,
                    user_id: alice.id,
                    column_name: "city".to_owned(),
                    transform: "trim_whitespace".to_owned(),
                    params_json: "{}".to_owned(),
                    storage_key: "  ".to_owned(),
                    is_row_filter: false,
                    summary_json: "{}".to_owned(),
                })
                .await,
                Err(DbError::InvalidState(_))
            ),
            "commit_clean_column MUST reject blank storage_key"
        );
        assert!(
            matches!(
                db.restore_column_version(alice.id, ds_id, "", 0).await,
                Err(DbError::InvalidState(_))
            ),
            "restore_column_version MUST reject empty column_name instead of appending a phantom REVERT_COLUMN commit"
        );
        assert!(
            matches!(
                db.restore_column_version(alice.id, ds_id, "   ", 0).await,
                Err(DbError::InvalidState(_))
            ),
            "restore_column_version MUST reject whitespace column_name"
        );
        assert!(
            matches!(
                db.get_sidecar_by_column_version(alice.id, ds_id, "   ", 1)
                    .await,
                Err(DbError::InvalidState(_))
            ),
            "get_sidecar_by_column_version MUST reject whitespace column_name"
        );

        Ok(())
    }

    #[tokio::test]
    async fn breaker_transform_row_filter_enforcement_sqli_and_audit_chain() -> Result<(), DbError>
    {
        let env = TempSqliteDb::create().await?;
        let db = &env.db;

        let alice = db
            .create_user_with_starter_credits("sec@example.com", "secuser", "h", 100)
            .await?;

        let ds_id = Uuid::new_v4();
        let _ = db
            .create_dataset(NewDataset {
                id: ds_id,
                user_id: alice.id,
                connection_id: None,
                name: "sec.parquet".to_owned(),
                source_type: "upload_csv".to_owned(),
                storage_key: "datasets/sec.parquet".to_owned(),
                sha256_checksum: "abc".to_owned(),
                size_bytes: 512,
                has_row_id: true,
            })
            .await?;

        // SQLi payload as column_name MUST be parameterized safely (tables remain intact)
        let sqli_col = "col'; DROP TABLE datasets; --";
        let _ = db
            .commit_clean_column(CommitCleanColumnInput {
                sidecar_id: Uuid::new_v4(),
                dataset_id: ds_id,
                user_id: alice.id,
                column_name: sqli_col.to_owned(),
                transform: "trim_whitespace".to_owned(),
                params_json: "{}".to_owned(),
                storage_key: "sidecars/sqli.parquet".to_owned(),
                is_row_filter: false,
                summary_json: "{}".to_owned(),
            })
            .await?;
        assert_eq!(db.get_dataset(alice.id, ds_id).await?.id, ds_id);

        // Audit chain round-trip for all new versioning AuditAction variants
        for action in [
            AuditAction::CleanApply,
            AuditAction::CleanRevert,
            AuditAction::CleanRestoreColumn,
            AuditAction::CleanRestoreCommit,
        ] {
            let rec = db
                .append_audit_log(
                    Some(alice.id),
                    action,
                    Some(&ds_id.to_string()),
                    r#"{"commit":1}"#,
                )
                .await?;
            assert_eq!(rec.action, action);
        }
        let logs = db.list_audit_logs_for_user(alice.id, 10).await?;
        assert_eq!(logs.len(), 4);
        assert!(db.verify_audit_chain().await?);

        // Passing transform = "drop_null_rows" with is_row_filter = false MUST NOT bypass row-filter flag!
        let (rf_sidecar, _) = db
            .commit_clean_column(CommitCleanColumnInput {
                sidecar_id: Uuid::new_v4(),
                dataset_id: ds_id,
                user_id: alice.id,
                column_name: "email".to_owned(),
                transform: "drop_null_rows".to_owned(),
                params_json: "{}".to_owned(),
                storage_key: "sidecars/rf_lie.parquet".to_owned(),
                is_row_filter: false,
                summary_json: "{}".to_owned(),
            })
            .await?;
        assert!(
            rf_sidecar.is_row_filter,
            "commit_clean_column MUST enforce is_row_filter = true for drop_null_rows/remove_duplicates"
        );

        Ok(())
    }

    #[tokio::test]
    async fn breaker_delete_sidecar_cannot_corrupt_immutable_commit_history() -> Result<(), DbError>
    {
        let env = TempSqliteDb::create().await?;
        let db = &env.db;

        let alice = db
            .create_user_with_starter_credits("immut@example.com", "immutuser", "h", 100)
            .await?;
        let ds_id = Uuid::new_v4();
        let _ = db
            .create_dataset(NewDataset {
                id: ds_id,
                user_id: alice.id,
                connection_id: None,
                name: "immut.parquet".to_owned(),
                source_type: "upload_csv".to_owned(),
                storage_key: "datasets/immut.parquet".to_owned(),
                sha256_checksum: "abc".to_owned(),
                size_bytes: 512,
                has_row_id: true,
            })
            .await?;

        let s1_id = Uuid::new_v4();
        let _ = db
            .commit_clean_column(CommitCleanColumnInput {
                sidecar_id: s1_id,
                dataset_id: ds_id,
                user_id: alice.id,
                column_name: "name".to_owned(),
                transform: "trim_whitespace".to_owned(),
                params_json: "{}".to_owned(),
                storage_key: "sidecars/name_v1.parquet".to_owned(),
                is_row_filter: false,
                summary_json: "{}".to_owned(),
            })
            .await?;
        let _ = db
            .commit_clean_column(CommitCleanColumnInput {
                sidecar_id: Uuid::new_v4(),
                dataset_id: ds_id,
                user_id: alice.id,
                column_name: "name".to_owned(),
                transform: "to_uppercase".to_owned(),
                params_json: "{}".to_owned(),
                storage_key: "sidecars/name_v2.parquet".to_owned(),
                is_row_filter: false,
                summary_json: "{}".to_owned(),
            })
            .await?;

        // Deleting a committed historical sidecar MUST fail instead of ON DELETE CASCADE wiping commit 1's manifest!
        let del_res = db.delete_sidecar(alice.id, s1_id).await;
        assert!(
            matches!(del_res, Err(DbError::InvalidState(_))),
            "delete_sidecar MUST reject deleting committed historical sidecars; got {del_res:?}"
        );

        let c3 = db.restore_dataset_commit(alice.id, ds_id, 1).await?;
        assert_eq!(c3.columns.len(), 1);
        assert_eq!(c3.columns[0].sidecar_id, s1_id);

        Ok(())
    }

    #[tokio::test]
    async fn breaker_reaudit_branching_rf_lineage_and_combined_legacy_migration()
    -> Result<(), DbError> {
        let env = TempSqliteDb::create().await?;
        let db = &env.db;

        let alice = db
            .create_user_with_starter_credits("reaudit@example.com", "reaudit", "h", 100)
            .await?;

        // 1. Branching lineage: col_a v1 (rf) -> revert col_a to v0 -> col_a v2 (non-rf) MUST NOT inherit is_row_filter!
        let ds_branch = db
            .create_dataset(NewDataset {
                id: Uuid::new_v4(),
                user_id: alice.id,
                connection_id: None,
                name: "branch.parquet".to_owned(),
                source_type: "upload_csv".to_owned(),
                storage_key: "datasets/branch.parquet".to_owned(),
                sha256_checksum: "abc".to_owned(),
                size_bytes: 512,
                has_row_id: true,
            })
            .await?
            .id;

        let _ = db
            .commit_clean_column(CommitCleanColumnInput {
                sidecar_id: Uuid::new_v4(),
                dataset_id: ds_branch,
                user_id: alice.id,
                column_name: "col_a".to_owned(),
                transform: "drop_null_rows".to_owned(),
                params_json: "{}".to_owned(),
                storage_key: "sidecars/br_a1.parquet".to_owned(),
                is_row_filter: true,
                summary_json: "{}".to_owned(),
            })
            .await?;
        let _ = db
            .restore_column_version(alice.id, ds_branch, "col_a", 0)
            .await?;
        let (a2, _) = db
            .commit_clean_column(CommitCleanColumnInput {
                sidecar_id: Uuid::new_v4(),
                dataset_id: ds_branch,
                user_id: alice.id,
                column_name: "col_a".to_owned(),
                transform: "trim_whitespace".to_owned(),
                params_json: "{}".to_owned(),
                storage_key: "sidecars/br_a2.parquet".to_owned(),
                is_row_filter: false,
                summary_json: "{}".to_owned(),
            })
            .await?;
        assert_eq!(a2.parent_column_version, 0);
        assert!(
            !a2.is_row_filter,
            "col_a v2 branched from raw base (0) MUST NOT inherit v1's is_row_filter"
        );

        // 2. Restoring col_b v1 (created under col_a rf v1) after col_a advanced to rf v2 MUST fail!
        let ds_rf_ver = db
            .create_dataset(NewDataset {
                id: Uuid::new_v4(),
                user_id: alice.id,
                connection_id: None,
                name: "rf_ver.parquet".to_owned(),
                source_type: "upload_csv".to_owned(),
                storage_key: "datasets/rf_ver.parquet".to_owned(),
                sha256_checksum: "abc".to_owned(),
                size_bytes: 512,
                has_row_id: true,
            })
            .await?
            .id;
        let _ = db
            .commit_clean_column(CommitCleanColumnInput {
                sidecar_id: Uuid::new_v4(),
                dataset_id: ds_rf_ver,
                user_id: alice.id,
                column_name: "col_a".to_owned(),
                transform: "drop_null_rows".to_owned(),
                params_json: "{}".to_owned(),
                storage_key: "sidecars/rfv_a1.parquet".to_owned(),
                is_row_filter: true,
                summary_json: "{}".to_owned(),
            })
            .await?;
        let _ = db
            .commit_clean_column(CommitCleanColumnInput {
                sidecar_id: Uuid::new_v4(),
                dataset_id: ds_rf_ver,
                user_id: alice.id,
                column_name: "col_b".to_owned(),
                transform: "fill_null_mean".to_owned(),
                params_json: "{}".to_owned(),
                storage_key: "sidecars/rfv_b1.parquet".to_owned(),
                is_row_filter: false,
                summary_json: "{}".to_owned(),
            })
            .await?;
        let _ = db
            .commit_clean_column(CommitCleanColumnInput {
                sidecar_id: Uuid::new_v4(),
                dataset_id: ds_rf_ver,
                user_id: alice.id,
                column_name: "col_a".to_owned(),
                transform: "remove_duplicates".to_owned(),
                params_json: "{}".to_owned(),
                storage_key: "sidecars/rfv_a2.parquet".to_owned(),
                is_row_filter: true,
                summary_json: "{}".to_owned(),
            })
            .await?;
        let _ = db
            .restore_column_version(alice.id, ds_rf_ver, "col_b", 0)
            .await?;
        assert!(
            matches!(
                db.restore_column_version(alice.id, ds_rf_ver, "col_b", 1)
                    .await,
                Err(DbError::InvalidState(_))
            ),
            "Restoring col_b v1 onto a different active row-filter version (col_a v2 != v1) MUST fail"
        );

        // 3. Legacy migration 0003 with BOTH an inactive-latest column AND a fully-reverted column coexisting
        let dir =
            tempfile::tempdir().map_err(|e| DbError::Internal(format!("tempdir error: {e}")))?;
        let path = dir.path().join("legacy-combined.sqlite");
        let url = format!("sqlite://{}", path.display());

        let opts = std::str::FromStr::from_str(&url)
            .map_err(|e: sqlx::Error| DbError::Internal(e.to_string()))?;
        let raw_pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(sqlx::sqlite::SqliteConnectOptions::create_if_missing(
                opts, true,
            ))
            .await
            .map_err(|e| DbError::Internal(e.to_string()))?;

        let m1_sql = include_str!("../migrations/0001_init.sql");
        let m2_sql = include_str!("../migrations/0002_chat_sessions.sql");
        let migrator = sqlx::migrate!("./migrations");

        sqlx::query(
            "CREATE TABLE IF NOT EXISTS _sqlx_migrations (
                version BIGINT PRIMARY KEY,
                description TEXT NOT NULL,
                installed_on TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
                success BOOLEAN NOT NULL,
                checksum BLOB NOT NULL,
                execution_time BIGINT NOT NULL
            );",
        )
        .execute(&raw_pool)
        .await
        .map_err(|e| DbError::Internal(e.to_string()))?;
        sqlx::raw_sql(m1_sql)
            .execute(&raw_pool)
            .await
            .map_err(|e| DbError::Internal(e.to_string()))?;
        sqlx::raw_sql(m2_sql)
            .execute(&raw_pool)
            .await
            .map_err(|e| DbError::Internal(e.to_string()))?;
        for migration in migrator.iter().take(2) {
            sqlx::query(
                "INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time)
                 VALUES (?1, ?2, 1, ?3, 1)",
            )
            .bind(migration.version)
            .bind(migration.description.as_ref())
            .bind(migration.checksum.as_ref())
            .execute(&raw_pool)
            .await
            .map_err(|e| DbError::Internal(e.to_string()))?;
        }

        let uid = Uuid::new_v4();
        let did = Uuid::new_v4();
        let p1 = Uuid::new_v4();
        let p2 = Uuid::new_v4();
        let city1 = Uuid::new_v4();
        let e1 = Uuid::new_v4();
        let e2 = Uuid::new_v4();

        sqlx::query(
            "INSERT INTO users (id, email, username, password_hash, credits_balance, created_at, updated_at)
             VALUES (?1, 'comb@example.com', 'combuser', 'hash', 100, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
        )
        .bind(uid.to_string())
        .execute(&raw_pool)
        .await
        .map_err(|e| DbError::Internal(e.to_string()))?;
        sqlx::query(
            "INSERT INTO datasets (id, user_id, connection_id, name, source_type, storage_key, sha256_checksum, size_bytes, has_row_id, created_at)
             VALUES (?1, ?2, NULL, 'comb.csv', 'upload_csv', 'datasets/comb.parquet', 'abc', 100, 1, '2026-01-01T00:00:00Z')",
        )
        .bind(did.to_string())
        .bind(uid.to_string())
        .execute(&raw_pool)
        .await
        .map_err(|e| DbError::Internal(e.to_string()))?;

        for (sid, col, tr, active, ts) in [
            (p1, "price", "fill_null_mean", 1_i64, "2026-01-01T00:01:00Z"),
            (
                p2,
                "price",
                "fill_null_median",
                0_i64,
                "2026-01-01T00:02:00Z",
            ),
            (
                city1,
                "city",
                "drop_null_rows",
                0_i64,
                "2026-01-01T00:03:00Z",
            ),
            (
                e1,
                "email",
                "remove_duplicates",
                0_i64,
                "2026-01-01T00:04:00Z",
            ),
            (
                e2,
                "email",
                "trim_whitespace",
                1_i64,
                "2026-01-01T00:05:00Z",
            ),
        ] {
            sqlx::query(
                "INSERT INTO cleaning_sidecars (id, dataset_id, user_id, column_name, transform, storage_key, active, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, 'sidecars/comb.parquet', ?6, ?7)",
            )
            .bind(sid.to_string())
            .bind(did.to_string())
            .bind(uid.to_string())
            .bind(col)
            .bind(tr)
            .bind(active)
            .bind(ts)
            .execute(&raw_pool)
            .await
            .map_err(|e| DbError::Internal(e.to_string()))?;
        }
        raw_pool.close().await;

        let migrated_db = Database::connect(&url).await?;
        let history = migrated_db.get_dataset_history(uid, did).await?;
        let active = migrated_db.list_active_sidecars(uid, did).await?;

        // Expected active set: price -> p1, email -> e2 (city reverted; p2 inactive)
        let active_ids: Vec<Uuid> = active.iter().map(|s| s.id).collect();
        let head_ids: Vec<Uuid> = history.commits[0]
            .columns
            .iter()
            .map(|c| c.sidecar_id)
            .collect();
        assert_eq!(active_ids, vec![p1, e2]);
        assert_eq!(head_ids, vec![p1, e2]);

        // email v2 MUST inherit is_row_filter = true from email v1 (remove_duplicates)
        let email_v2 = migrated_db
            .get_sidecar_by_column_version(uid, did, "email", 2)
            .await?;
        assert!(email_v2.is_row_filter);

        Ok(())
    }
}
