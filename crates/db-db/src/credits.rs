use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use sqlx::Row;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::pool::{format_timestamp, map_sqlx_error, parse_timestamp, parse_uuid};
use crate::{CreditEntryType, CreditRepository, Database, DbError};

/// Immutable credit ledger entry recording every balance transition.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreditLedgerRecord {
    pub id: Uuid,
    pub user_id: Uuid,
    pub reservation_id: Option<Uuid>,
    pub entry_type: CreditEntryType,
    pub delta: i64,
    pub balance_after: i64,
    pub tokens_in: Option<i64>,
    pub tokens_out: Option<i64>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

impl Database {
    /// Lists a user's credit ledger entries ordered newest-first, capped at `limit`.
    pub async fn list_credit_ledger(
        &self,
        user_id: Uuid,
        limit: i64,
    ) -> Result<Vec<CreditLedgerRecord>, DbError> {
        let clamped_limit = limit.clamp(1, 500);
        let rows = sqlx::query(
            "SELECT id, user_id, reservation_id, entry_type, delta, balance_after, tokens_in, tokens_out, created_at
             FROM credit_ledger
             WHERE user_id = ?1
             ORDER BY created_at DESC, rowid DESC
             LIMIT ?2",
        )
        .bind(user_id.to_string())
        .bind(clamped_limit)
        .fetch_all(&self.pool)
        .await
        .map_err(map_sqlx_error)?;

        rows.iter().map(ledger_from_row).collect()
    }
}

#[async_trait]
impl CreditRepository for Database {
    async fn get_balance(&self, user_id: Uuid) -> Result<i64, DbError> {
        let row = sqlx::query("SELECT credits_balance FROM users WHERE id = ?1")
            .bind(user_id.to_string())
            .fetch_optional(&self.pool)
            .await
            .map_err(map_sqlx_error)?;

        let Some(row) = row else {
            return Err(DbError::NotFound);
        };

        row.try_get("credits_balance").map_err(map_sqlx_error)
    }

    async fn reserve(
        &self,
        user_id: Uuid,
        reservation_id: Uuid,
        amount: i64,
    ) -> Result<i64, DbError> {
        if amount <= 0 {
            return Err(DbError::Internal(
                "reserve amount must be positive".to_owned(),
            ));
        }

        let user_id_str = user_id.to_string();
        let res_id_str = reservation_id.to_string();
        let now_str = format_timestamp(OffsetDateTime::now_utc())?;

        let mut tx = self
            .pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(map_sqlx_error)?;

        // Idempotent replay check for (reservation_id, 'reserve')
        let existing = sqlx::query(
            "SELECT user_id, balance_after
             FROM credit_ledger
             WHERE reservation_id = ?1 AND entry_type = ?2",
        )
        .bind(&res_id_str)
        .bind(CreditEntryType::Reserve.as_str())
        .fetch_optional(&mut *tx)
        .await
        .map_err(map_sqlx_error)?;

        if let Some(row) = existing {
            let owner: String = row.try_get("user_id").map_err(map_sqlx_error)?;
            if owner != user_id_str {
                return Err(DbError::NotFound);
            }
            let balance_after: i64 = row.try_get("balance_after").map_err(map_sqlx_error)?;
            tx.commit().await.map_err(map_sqlx_error)?;
            return Ok(balance_after);
        }

        // Conditional atomic balance deduction — never drops below 0
        let update_res = sqlx::query(
            "UPDATE users
             SET credits_balance = credits_balance - ?1, updated_at = ?2
             WHERE id = ?3 AND credits_balance >= ?1",
        )
        .bind(amount)
        .bind(&now_str)
        .bind(&user_id_str)
        .execute(&mut *tx)
        .await
        .map_err(map_sqlx_error)?;

        if update_res.rows_affected() == 0 {
            let user_exists = sqlx::query("SELECT 1 FROM users WHERE id = ?1")
                .bind(&user_id_str)
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

            return if user_exists.is_none() {
                Err(DbError::NotFound)
            } else {
                Err(DbError::InsufficientCredits)
            };
        }

        let balance_row = sqlx::query("SELECT credits_balance FROM users WHERE id = ?1")
            .bind(&user_id_str)
            .fetch_one(&mut *tx)
            .await
            .map_err(map_sqlx_error)?;
        let new_balance: i64 = balance_row
            .try_get("credits_balance")
            .map_err(map_sqlx_error)?;

        sqlx::query(
            "INSERT INTO credit_ledger (id, user_id, reservation_id, entry_type, delta, balance_after, tokens_in, tokens_out, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL, NULL, ?7)",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(&user_id_str)
        .bind(&res_id_str)
        .bind(CreditEntryType::Reserve.as_str())
        .bind(-amount)
        .bind(new_balance)
        .bind(&now_str)
        .execute(&mut *tx)
        .await
        .map_err(map_sqlx_error)?;

        tx.commit().await.map_err(map_sqlx_error)?;
        Ok(new_balance)
    }

    async fn settle(
        &self,
        user_id: Uuid,
        reservation_id: Uuid,
        reserved_amount: i64,
        credits_used: i64,
        tokens_in: i64,
        tokens_out: i64,
    ) -> Result<i64, DbError> {
        if reserved_amount < 0 || credits_used < 0 || tokens_in < 0 || tokens_out < 0 {
            return Err(DbError::Internal(
                "settle amounts and token counts must be non-negative".to_owned(),
            ));
        }

        let user_id_str = user_id.to_string();
        let res_id_str = reservation_id.to_string();
        let now_str = format_timestamp(OffsetDateTime::now_utc())?;

        let mut tx = self
            .pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(map_sqlx_error)?;

        // Idempotent replay check for (reservation_id, 'settle')
        let existing_settle = sqlx::query(
            "SELECT user_id, balance_after
             FROM credit_ledger
             WHERE reservation_id = ?1 AND entry_type = ?2",
        )
        .bind(&res_id_str)
        .bind(CreditEntryType::Settle.as_str())
        .fetch_optional(&mut *tx)
        .await
        .map_err(map_sqlx_error)?;

        if let Some(row) = existing_settle {
            let owner: String = row.try_get("user_id").map_err(map_sqlx_error)?;
            if owner != user_id_str {
                return Err(DbError::NotFound);
            }
            let balance_after: i64 = row.try_get("balance_after").map_err(map_sqlx_error)?;
            tx.commit().await.map_err(map_sqlx_error)?;
            return Ok(balance_after);
        }

        // Verify matching 'reserve' exists for this user
        let reserve_row = sqlx::query(
            "SELECT delta
             FROM credit_ledger
             WHERE reservation_id = ?1 AND user_id = ?2 AND entry_type = ?3",
        )
        .bind(&res_id_str)
        .bind(&user_id_str)
        .bind(CreditEntryType::Reserve.as_str())
        .fetch_optional(&mut *tx)
        .await
        .map_err(map_sqlx_error)?;

        let Some(reserve_row) = reserve_row else {
            return Err(DbError::NotFound);
        };
        let reserve_delta: i64 = reserve_row.try_get("delta").map_err(map_sqlx_error)?;
        let actual_reserved = reserve_delta.saturating_neg();

        // Ensure reservation was not already refunded
        let existing_refund = sqlx::query(
            "SELECT 1 FROM credit_ledger WHERE reservation_id = ?1 AND entry_type = ?2",
        )
        .bind(&res_id_str)
        .bind(CreditEntryType::Refund.as_str())
        .fetch_optional(&mut *tx)
        .await
        .map_err(map_sqlx_error)?;

        if existing_refund.is_some() {
            return Err(DbError::Internal(
                "cannot settle an already refunded reservation".to_owned(),
            ));
        }

        let user_row = sqlx::query("SELECT credits_balance FROM users WHERE id = ?1")
            .bind(&user_id_str)
            .fetch_optional(&mut *tx)
            .await
            .map_err(map_sqlx_error)?;
        let Some(user_row) = user_row else {
            return Err(DbError::NotFound);
        };
        let current_balance: i64 = user_row
            .try_get("credits_balance")
            .map_err(map_sqlx_error)?;

        let effective_reserved = reserved_amount.min(actual_reserved);
        let diff = effective_reserved - credits_used;
        let (net_delta, new_balance) = if diff > 0 {
            // Unused deposit returned to balance
            (diff, current_balance + diff)
        } else if diff < 0 {
            // Additional deduction clamped so balance never goes negative
            let extra_needed = diff.saturating_neg();
            let extra_deduct = extra_needed.min(current_balance);
            (-extra_deduct, current_balance - extra_deduct)
        } else {
            (0, current_balance)
        };

        sqlx::query(
            "UPDATE users
             SET credits_balance = ?1, updated_at = ?2
             WHERE id = ?3",
        )
        .bind(new_balance)
        .bind(&now_str)
        .bind(&user_id_str)
        .execute(&mut *tx)
        .await
        .map_err(map_sqlx_error)?;

        sqlx::query(
            "INSERT INTO credit_ledger (id, user_id, reservation_id, entry_type, delta, balance_after, tokens_in, tokens_out, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(&user_id_str)
        .bind(&res_id_str)
        .bind(CreditEntryType::Settle.as_str())
        .bind(net_delta)
        .bind(new_balance)
        .bind(tokens_in)
        .bind(tokens_out)
        .bind(&now_str)
        .execute(&mut *tx)
        .await
        .map_err(map_sqlx_error)?;

        tx.commit().await.map_err(map_sqlx_error)?;
        Ok(new_balance)
    }

    async fn refund(
        &self,
        user_id: Uuid,
        reservation_id: Uuid,
        amount: i64,
    ) -> Result<i64, DbError> {
        if amount < 0 {
            return Err(DbError::Internal(
                "refund amount must be non-negative".to_owned(),
            ));
        }

        let user_id_str = user_id.to_string();
        let res_id_str = reservation_id.to_string();
        let now_str = format_timestamp(OffsetDateTime::now_utc())?;

        let mut tx = self
            .pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(map_sqlx_error)?;

        // Idempotent replay check for (reservation_id, 'refund') — NEVER double-credit!
        let existing_refund = sqlx::query(
            "SELECT user_id, balance_after
             FROM credit_ledger
             WHERE reservation_id = ?1 AND entry_type = ?2",
        )
        .bind(&res_id_str)
        .bind(CreditEntryType::Refund.as_str())
        .fetch_optional(&mut *tx)
        .await
        .map_err(map_sqlx_error)?;

        if let Some(row) = existing_refund {
            let owner: String = row.try_get("user_id").map_err(map_sqlx_error)?;
            if owner != user_id_str {
                return Err(DbError::NotFound);
            }
            let balance_after: i64 = row.try_get("balance_after").map_err(map_sqlx_error)?;
            tx.commit().await.map_err(map_sqlx_error)?;
            return Ok(balance_after);
        }

        // Verify matching 'reserve' exists for this user
        let reserve_row = sqlx::query(
            "SELECT delta
             FROM credit_ledger
             WHERE reservation_id = ?1 AND user_id = ?2 AND entry_type = ?3",
        )
        .bind(&res_id_str)
        .bind(&user_id_str)
        .bind(CreditEntryType::Reserve.as_str())
        .fetch_optional(&mut *tx)
        .await
        .map_err(map_sqlx_error)?;

        let Some(reserve_row) = reserve_row else {
            return Err(DbError::NotFound);
        };
        let reserve_delta: i64 = reserve_row.try_get("delta").map_err(map_sqlx_error)?;
        let actual_reserved = reserve_delta.saturating_neg();

        // Ensure reservation has not already been settled
        let existing_settle = sqlx::query(
            "SELECT 1 FROM credit_ledger WHERE reservation_id = ?1 AND entry_type = ?2",
        )
        .bind(&res_id_str)
        .bind(CreditEntryType::Settle.as_str())
        .fetch_optional(&mut *tx)
        .await
        .map_err(map_sqlx_error)?;

        if existing_settle.is_some() {
            return Err(DbError::Internal(
                "cannot refund an already settled reservation".to_owned(),
            ));
        }

        let refund_amount = amount.min(actual_reserved);

        sqlx::query(
            "UPDATE users
             SET credits_balance = credits_balance + ?1, updated_at = ?2
             WHERE id = ?3",
        )
        .bind(refund_amount)
        .bind(&now_str)
        .bind(&user_id_str)
        .execute(&mut *tx)
        .await
        .map_err(map_sqlx_error)?;

        let balance_row = sqlx::query("SELECT credits_balance FROM users WHERE id = ?1")
            .bind(&user_id_str)
            .fetch_one(&mut *tx)
            .await
            .map_err(map_sqlx_error)?;
        let new_balance: i64 = balance_row
            .try_get("credits_balance")
            .map_err(map_sqlx_error)?;

        sqlx::query(
            "INSERT INTO credit_ledger (id, user_id, reservation_id, entry_type, delta, balance_after, tokens_in, tokens_out, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL, NULL, ?7)",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(&user_id_str)
        .bind(&res_id_str)
        .bind(CreditEntryType::Refund.as_str())
        .bind(refund_amount)
        .bind(new_balance)
        .bind(&now_str)
        .execute(&mut *tx)
        .await
        .map_err(map_sqlx_error)?;

        tx.commit().await.map_err(map_sqlx_error)?;
        Ok(new_balance)
    }
}

fn ledger_from_row(row: &sqlx::sqlite::SqliteRow) -> Result<CreditLedgerRecord, DbError> {
    let id_str: String = row.try_get("id").map_err(map_sqlx_error)?;
    let user_id_str: String = row.try_get("user_id").map_err(map_sqlx_error)?;
    let res_id_opt: Option<String> = row.try_get("reservation_id").map_err(map_sqlx_error)?;
    let entry_type_str: String = row.try_get("entry_type").map_err(map_sqlx_error)?;
    let delta: i64 = row.try_get("delta").map_err(map_sqlx_error)?;
    let balance_after: i64 = row.try_get("balance_after").map_err(map_sqlx_error)?;
    let tokens_in: Option<i64> = row.try_get("tokens_in").map_err(map_sqlx_error)?;
    let tokens_out: Option<i64> = row.try_get("tokens_out").map_err(map_sqlx_error)?;
    let created_at_str: String = row.try_get("created_at").map_err(map_sqlx_error)?;

    Ok(CreditLedgerRecord {
        id: parse_uuid(&id_str)?,
        user_id: parse_uuid(&user_id_str)?,
        reservation_id: res_id_opt.as_deref().map(parse_uuid).transpose()?,
        entry_type: CreditEntryType::from_db_str(&entry_type_str)?,
        delta,
        balance_after,
        tokens_in,
        tokens_out,
        created_at: parse_timestamp(&created_at_str)?,
    })
}
