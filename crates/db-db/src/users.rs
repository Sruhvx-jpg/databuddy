use sqlx::Row;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::pool::{format_timestamp, map_sqlx_error, parse_timestamp, parse_uuid};
use crate::{CreditEntryType, Database, DbError, UserRecord};

impl Database {
    /// Atomically creates a user and writes their `starter_grant` credit ledger row.
    pub async fn create_user_with_starter_credits(
        &self,
        email: &str,
        username: &str,
        password_hash: &str,
        starter_credits: i64,
    ) -> Result<UserRecord, DbError> {
        if starter_credits < 0 {
            return Err(DbError::Internal(
                "starter_credits must be non-negative".to_owned(),
            ));
        }

        let user_id = Uuid::new_v4();
        let ledger_id = Uuid::new_v4();
        let now = OffsetDateTime::now_utc();
        let now_str = format_timestamp(now)?;
        let email_trimmed = email.trim();
        let username_trimmed = username.trim();

        let mut tx = self
            .pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(map_sqlx_error)?;

        let insert_result = sqlx::query(
            "INSERT INTO users (id, email, username, password_hash, credits_balance, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        )
        .bind(user_id.to_string())
        .bind(email_trimmed)
        .bind(username_trimmed)
        .bind(password_hash)
        .bind(starter_credits)
        .bind(&now_str)
        .bind(&now_str)
        .execute(&mut *tx)
        .await;

        if let Err(err) = insert_result {
            return Err(map_user_insert_error(err));
        }

        sqlx::query(
            "INSERT INTO credit_ledger (id, user_id, reservation_id, entry_type, delta, balance_after, tokens_in, tokens_out, created_at)
             VALUES (?1, ?2, NULL, ?3, ?4, ?5, NULL, NULL, ?6)",
        )
        .bind(ledger_id.to_string())
        .bind(user_id.to_string())
        .bind(CreditEntryType::StarterGrant.as_str())
        .bind(starter_credits)
        .bind(starter_credits)
        .bind(&now_str)
        .execute(&mut *tx)
        .await
        .map_err(map_sqlx_error)?;

        tx.commit().await.map_err(map_sqlx_error)?;

        Ok(UserRecord {
            id: user_id,
            email: email_trimmed.to_owned(),
            username: username_trimmed.to_owned(),
            credits_balance: starter_credits,
            created_at: now,
        })
    }

    /// Finds a user and their PHC password hash by case-insensitive email or username.
    pub async fn find_user_for_login(
        &self,
        identifier: &str,
    ) -> Result<Option<(UserRecord, String)>, DbError> {
        let trimmed = identifier.trim();
        let row = sqlx::query(
            "SELECT id, email, username, password_hash, credits_balance, created_at
             FROM users
             WHERE lower(email) = lower(?1) OR lower(username) = lower(?1)
             LIMIT 1",
        )
        .bind(trimmed)
        .fetch_optional(&self.pool)
        .await
        .map_err(map_sqlx_error)?;

        let Some(row) = row else {
            return Ok(None);
        };

        let user = user_from_row(&row)?;
        let password_hash: String = row.try_get("password_hash").map_err(map_sqlx_error)?;
        Ok(Some((user, password_hash)))
    }

    /// Finds a user by primary UUID.
    pub async fn find_user_by_id(&self, user_id: Uuid) -> Result<Option<UserRecord>, DbError> {
        let row = sqlx::query(
            "SELECT id, email, username, credits_balance, created_at
             FROM users
             WHERE id = ?1",
        )
        .bind(user_id.to_string())
        .fetch_optional(&self.pool)
        .await
        .map_err(map_sqlx_error)?;

        row.as_ref().map(user_from_row).transpose()
    }
}

fn user_from_row(row: &sqlx::sqlite::SqliteRow) -> Result<UserRecord, DbError> {
    let id_str: String = row.try_get("id").map_err(map_sqlx_error)?;
    let email: String = row.try_get("email").map_err(map_sqlx_error)?;
    let username: String = row.try_get("username").map_err(map_sqlx_error)?;
    let credits_balance: i64 = row.try_get("credits_balance").map_err(map_sqlx_error)?;
    let created_at_str: String = row.try_get("created_at").map_err(map_sqlx_error)?;

    Ok(UserRecord {
        id: parse_uuid(&id_str)?,
        email,
        username,
        credits_balance,
        created_at: parse_timestamp(&created_at_str)?,
    })
}

fn map_user_insert_error(err: sqlx::Error) -> DbError {
    if let sqlx::Error::Database(ref db_err) = err {
        let msg = db_err.message().to_ascii_lowercase();
        if msg.contains("unique constraint failed") {
            if msg.contains("users.email") || msg.contains("idx_users_email_lower") {
                return DbError::EmailConflict;
            }
            if msg.contains("users.username") || msg.contains("idx_users_username_lower") {
                return DbError::UsernameConflict;
            }
        }
    }
    map_sqlx_error(err)
}
