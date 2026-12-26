#![forbid(unsafe_code)]

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use time::OffsetDateTime;
use uuid::Uuid;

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starter_credits_constant_is_pinned() {
        assert_eq!(STARTER_AI_CREDITS, 100);
    }
}
