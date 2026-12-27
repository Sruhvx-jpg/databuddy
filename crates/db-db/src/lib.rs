#![forbid(unsafe_code)]

mod audit;
mod credits;
mod pool;
mod resources;
mod sessions;
mod users;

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
}
