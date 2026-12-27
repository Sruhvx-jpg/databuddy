use serde::{Deserialize, Serialize};
use sqlx::Row;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::pool::{format_timestamp, map_sqlx_error, parse_timestamp, parse_uuid};
use crate::{Database, DbError};

/// Persistent chat session record scoped strictly to `user_id`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatSessionRecord {
    pub id: Uuid,
    pub user_id: Uuid,
    pub dataset_id: Option<Uuid>,
    pub dataset_name: Option<String>,
    pub title: String,
    pub message_count: i64,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: OffsetDateTime,
}

/// Persistent chat message record scoped strictly to `(session_id, user_id)`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatMessageRecord {
    pub id: Uuid,
    pub session_id: Uuid,
    pub user_id: Uuid,
    pub role: String,
    pub content: String,
    pub tool_calls_json: String,
    pub credits_used: Option<i64>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

const LIST_SESSIONS_SQL: &str = "
    SELECT
        s.id,
        s.user_id,
        s.dataset_id,
        d.name AS dataset_name,
        s.title,
        (SELECT COUNT(*) FROM chat_messages m WHERE m.session_id = s.id) AS message_count,
        s.created_at,
        s.updated_at
    FROM chat_sessions s
    LEFT JOIN datasets d ON d.id = s.dataset_id AND d.user_id = s.user_id
    WHERE s.user_id = ?1
    ORDER BY s.updated_at DESC, s.rowid DESC
";

const GET_SESSION_SQL: &str = "
    SELECT
        s.id,
        s.user_id,
        s.dataset_id,
        d.name AS dataset_name,
        s.title,
        (SELECT COUNT(*) FROM chat_messages m WHERE m.session_id = s.id) AS message_count,
        s.created_at,
        s.updated_at
    FROM chat_sessions s
    LEFT JOIN datasets d ON d.id = s.dataset_id AND d.user_id = s.user_id
    WHERE s.id = ?1 AND s.user_id = ?2
";

impl Database {
    /// Creates a new chat session owned by `user_id`.
    ///
    /// If `dataset_id` is `Some(did)`, verifies the dataset exists and belongs to `user_id`
    /// (`DbError::NotFound` otherwise).
    pub async fn create_chat_session(
        &self,
        user_id: Uuid,
        dataset_id: Option<Uuid>,
        title: &str,
    ) -> Result<ChatSessionRecord, DbError> {
        let id = Uuid::new_v4();
        let now = OffsetDateTime::now_utc();
        let now_str = format_timestamp(now)?;

        let mut tx = self
            .pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(map_sqlx_error)?;

        let dataset_name = if let Some(did) = dataset_id {
            let row = sqlx::query("SELECT name FROM datasets WHERE id = ?1 AND user_id = ?2")
                .bind(did.to_string())
                .bind(user_id.to_string())
                .fetch_optional(&mut *tx)
                .await
                .map_err(map_sqlx_error)?;

            let Some(row) = row else {
                return Err(DbError::NotFound);
            };
            let name: String = row.try_get("name").map_err(map_sqlx_error)?;
            Some(name)
        } else {
            None
        };

        sqlx::query(
            "INSERT INTO chat_sessions (id, user_id, dataset_id, title, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        )
        .bind(id.to_string())
        .bind(user_id.to_string())
        .bind(dataset_id.map(|did| did.to_string()))
        .bind(title)
        .bind(&now_str)
        .bind(&now_str)
        .execute(&mut *tx)
        .await
        .map_err(map_sqlx_error)?;

        tx.commit().await.map_err(map_sqlx_error)?;

        Ok(ChatSessionRecord {
            id,
            user_id,
            dataset_id,
            dataset_name,
            title: title.to_owned(),
            message_count: 0,
            created_at: now,
            updated_at: now,
        })
    }

    /// Lists all chat sessions owned by `user_id`, ordered by `updated_at DESC`.
    pub async fn list_chat_sessions(
        &self,
        user_id: Uuid,
    ) -> Result<Vec<ChatSessionRecord>, DbError> {
        let rows = sqlx::query(LIST_SESSIONS_SQL)
            .bind(user_id.to_string())
            .fetch_all(&self.pool)
            .await
            .map_err(map_sqlx_error)?;

        rows.iter().map(chat_session_from_row).collect()
    }

    /// Fetches a single chat session only if owned by `user_id` (`Ok(None)` otherwise).
    pub async fn get_chat_session(
        &self,
        user_id: Uuid,
        session_id: Uuid,
    ) -> Result<Option<ChatSessionRecord>, DbError> {
        let row = sqlx::query(GET_SESSION_SQL)
            .bind(session_id.to_string())
            .bind(user_id.to_string())
            .fetch_optional(&self.pool)
            .await
            .map_err(map_sqlx_error)?;

        row.as_ref().map(chat_session_from_row).transpose()
    }

    /// Updates a chat session's `title` and/or linked `dataset_id` if owned by `user_id`.
    ///
    /// - `dataset_id == None` leaves the current dataset link unchanged.
    /// - `dataset_id == Some(None)` clears the dataset link (`NULL`).
    /// - `dataset_id == Some(Some(did))` validates ownership of `did` by `user_id` (`DbError::NotFound` otherwise).
    pub async fn update_chat_session(
        &self,
        user_id: Uuid,
        session_id: Uuid,
        title: Option<&str>,
        dataset_id: Option<Option<Uuid>>,
    ) -> Result<ChatSessionRecord, DbError> {
        let now = OffsetDateTime::now_utc();
        let now_str = format_timestamp(now)?;

        let mut tx = self
            .pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(map_sqlx_error)?;

        let existing_row = sqlx::query(
            "SELECT title, dataset_id FROM chat_sessions WHERE id = ?1 AND user_id = ?2",
        )
        .bind(session_id.to_string())
        .bind(user_id.to_string())
        .fetch_optional(&mut *tx)
        .await
        .map_err(map_sqlx_error)?;

        let Some(existing_row) = existing_row else {
            return Err(DbError::NotFound);
        };

        let existing_title: String = existing_row.try_get("title").map_err(map_sqlx_error)?;
        let existing_dataset_id: Option<String> =
            existing_row.try_get("dataset_id").map_err(map_sqlx_error)?;

        let next_title = title.map_or(existing_title, str::to_owned);
        let next_dataset_id: Option<String> = match dataset_id {
            None => existing_dataset_id,
            Some(None) => None,
            Some(Some(did)) => {
                let owned = sqlx::query("SELECT 1 FROM datasets WHERE id = ?1 AND user_id = ?2")
                    .bind(did.to_string())
                    .bind(user_id.to_string())
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(map_sqlx_error)?;
                if owned.is_none() {
                    return Err(DbError::NotFound);
                }
                Some(did.to_string())
            }
        };

        sqlx::query(
            "UPDATE chat_sessions
             SET title = ?1, dataset_id = ?2, updated_at = ?3
             WHERE id = ?4 AND user_id = ?5",
        )
        .bind(&next_title)
        .bind(&next_dataset_id)
        .bind(&now_str)
        .bind(session_id.to_string())
        .bind(user_id.to_string())
        .execute(&mut *tx)
        .await
        .map_err(map_sqlx_error)?;

        let updated_row = sqlx::query(GET_SESSION_SQL)
            .bind(session_id.to_string())
            .bind(user_id.to_string())
            .fetch_optional(&mut *tx)
            .await
            .map_err(map_sqlx_error)?;

        let Some(updated_row) = updated_row else {
            return Err(DbError::NotFound);
        };
        let record = chat_session_from_row(&updated_row)?;

        tx.commit().await.map_err(map_sqlx_error)?;
        Ok(record)
    }

    /// Deletes a chat session (and cascades its messages) only if owned by `user_id`.
    /// Returns `Ok(true)` if deleted, `Ok(false)` if not found or not owned.
    pub async fn delete_chat_session(
        &self,
        user_id: Uuid,
        session_id: Uuid,
    ) -> Result<bool, DbError> {
        let res = sqlx::query("DELETE FROM chat_sessions WHERE id = ?1 AND user_id = ?2")
            .bind(session_id.to_string())
            .bind(user_id.to_string())
            .execute(&self.pool)
            .await
            .map_err(map_sqlx_error)?;

        Ok(res.rows_affected() > 0)
    }

    /// Lists all messages for a chat session owned by `user_id`, ordered chronologically.
    /// Returns `DbError::NotFound` if the session does not exist or is not owned by `user_id`.
    pub async fn list_chat_messages(
        &self,
        user_id: Uuid,
        session_id: Uuid,
    ) -> Result<Vec<ChatMessageRecord>, DbError> {
        let owned = sqlx::query("SELECT 1 FROM chat_sessions WHERE id = ?1 AND user_id = ?2")
            .bind(session_id.to_string())
            .bind(user_id.to_string())
            .fetch_optional(&self.pool)
            .await
            .map_err(map_sqlx_error)?;

        if owned.is_none() {
            return Err(DbError::NotFound);
        }

        let rows = sqlx::query(
            "SELECT id, session_id, user_id, role, content, tool_calls_json, credits_used, created_at
             FROM chat_messages
             WHERE session_id = ?1 AND user_id = ?2
             ORDER BY created_at ASC, rowid ASC",
        )
        .bind(session_id.to_string())
        .bind(user_id.to_string())
        .fetch_all(&self.pool)
        .await
        .map_err(map_sqlx_error)?;

        rows.iter().map(chat_message_from_row).collect()
    }

    /// Appends a message to a chat session owned by `user_id` and bumps `chat_sessions.updated_at`.
    /// Returns `DbError::NotFound` if the session does not exist or is not owned by `user_id`.
    pub async fn append_chat_message(
        &self,
        user_id: Uuid,
        session_id: Uuid,
        role: &str,
        content: &str,
        tool_calls_json: &str,
        credits_used: Option<i64>,
    ) -> Result<ChatMessageRecord, DbError> {
        if role != "user" && role != "assistant" {
            return Err(DbError::Internal(format!("invalid chat role `{role}`")));
        }

        let id = Uuid::new_v4();
        let now = OffsetDateTime::now_utc();
        let now_str = format_timestamp(now)?;

        let mut tx = self
            .pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(map_sqlx_error)?;

        let owned = sqlx::query("SELECT 1 FROM chat_sessions WHERE id = ?1 AND user_id = ?2")
            .bind(session_id.to_string())
            .bind(user_id.to_string())
            .fetch_optional(&mut *tx)
            .await
            .map_err(map_sqlx_error)?;

        if owned.is_none() {
            return Err(DbError::NotFound);
        }

        sqlx::query(
            "INSERT INTO chat_messages (id, session_id, user_id, role, content, tool_calls_json, credits_used, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        )
        .bind(id.to_string())
        .bind(session_id.to_string())
        .bind(user_id.to_string())
        .bind(role)
        .bind(content)
        .bind(tool_calls_json)
        .bind(credits_used)
        .bind(&now_str)
        .execute(&mut *tx)
        .await
        .map_err(map_sqlx_error)?;

        sqlx::query("UPDATE chat_sessions SET updated_at = ?1 WHERE id = ?2 AND user_id = ?3")
            .bind(&now_str)
            .bind(session_id.to_string())
            .bind(user_id.to_string())
            .execute(&mut *tx)
            .await
            .map_err(map_sqlx_error)?;

        tx.commit().await.map_err(map_sqlx_error)?;

        Ok(ChatMessageRecord {
            id,
            session_id,
            user_id,
            role: role.to_owned(),
            content: content.to_owned(),
            tool_calls_json: tool_calls_json.to_owned(),
            credits_used,
            created_at: now,
        })
    }
}

fn chat_session_from_row(row: &sqlx::sqlite::SqliteRow) -> Result<ChatSessionRecord, DbError> {
    let id_str: String = row.try_get("id").map_err(map_sqlx_error)?;
    let user_id_str: String = row.try_get("user_id").map_err(map_sqlx_error)?;
    let dataset_id_opt: Option<String> = row.try_get("dataset_id").map_err(map_sqlx_error)?;
    let dataset_name: Option<String> = row.try_get("dataset_name").map_err(map_sqlx_error)?;
    let title: String = row.try_get("title").map_err(map_sqlx_error)?;
    let message_count: i64 = row.try_get("message_count").map_err(map_sqlx_error)?;
    let created_at_str: String = row.try_get("created_at").map_err(map_sqlx_error)?;
    let updated_at_str: String = row.try_get("updated_at").map_err(map_sqlx_error)?;

    let dataset_id = dataset_id_opt.as_deref().map(parse_uuid).transpose()?;

    Ok(ChatSessionRecord {
        id: parse_uuid(&id_str)?,
        user_id: parse_uuid(&user_id_str)?,
        dataset_id,
        dataset_name,
        title,
        message_count,
        created_at: parse_timestamp(&created_at_str)?,
        updated_at: parse_timestamp(&updated_at_str)?,
    })
}

fn chat_message_from_row(row: &sqlx::sqlite::SqliteRow) -> Result<ChatMessageRecord, DbError> {
    let id_str: String = row.try_get("id").map_err(map_sqlx_error)?;
    let session_id_str: String = row.try_get("session_id").map_err(map_sqlx_error)?;
    let user_id_str: String = row.try_get("user_id").map_err(map_sqlx_error)?;
    let role: String = row.try_get("role").map_err(map_sqlx_error)?;
    let content: String = row.try_get("content").map_err(map_sqlx_error)?;
    let tool_calls_json: String = row.try_get("tool_calls_json").map_err(map_sqlx_error)?;
    let credits_used: Option<i64> = row.try_get("credits_used").map_err(map_sqlx_error)?;
    let created_at_str: String = row.try_get("created_at").map_err(map_sqlx_error)?;

    Ok(ChatMessageRecord {
        id: parse_uuid(&id_str)?,
        session_id: parse_uuid(&session_id_str)?,
        user_id: parse_uuid(&user_id_str)?,
        role,
        content,
        tool_calls_json,
        credits_used,
        created_at: parse_timestamp(&created_at_str)?,
    })
}
