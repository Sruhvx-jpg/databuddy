use std::str::FromStr;
use std::time::Duration;

use sqlx::SqlitePool;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

use crate::DbError;

/// SQLite connection pool alias for the Databuddy control plane.
pub type DbPool = SqlitePool;

const BUSY_TIMEOUT_MS: u64 = 5_000;
const DEFAULT_MAX_CONNECTIONS: u32 = 16;

/// Initializes a SQLite pool with WAL mode, foreign keys, 5s busy timeout, and embedded migrations.
pub async fn init_pool(database_url: &str) -> Result<DbPool, DbError> {
    let options = SqliteConnectOptions::from_str(database_url)
        .map_err(|err| DbError::Internal(format!("invalid database url: {err}")))?
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal)
        .foreign_keys(true)
        .busy_timeout(Duration::from_millis(BUSY_TIMEOUT_MS));

    let max_connections = if is_private_in_memory(database_url) {
        1
    } else {
        DEFAULT_MAX_CONNECTIONS
    };

    let pool = SqlitePoolOptions::new()
        .max_connections(max_connections)
        .connect_with(options)
        .await
        .map_err(map_sqlx_error)?;

    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .map_err(|err| DbError::Internal(format!("migration failed: {err}")))?;

    Ok(pool)
}

fn is_private_in_memory(database_url: &str) -> bool {
    database_url.contains(":memory:") && !database_url.contains("cache=shared")
}

pub(crate) fn map_sqlx_error(err: sqlx::Error) -> DbError {
    DbError::Internal(err.to_string())
}

pub(crate) fn format_timestamp(ts: OffsetDateTime) -> Result<String, DbError> {
    ts.format(&Rfc3339)
        .map_err(|err| DbError::Internal(format!("timestamp formatting failed: {err}")))
}

pub(crate) fn parse_timestamp(raw: &str) -> Result<OffsetDateTime, DbError> {
    OffsetDateTime::parse(raw, &Rfc3339)
        .map_err(|err| DbError::Internal(format!("invalid stored timestamp `{raw}`: {err}")))
}

pub(crate) fn parse_uuid(raw: &str) -> Result<Uuid, DbError> {
    Uuid::parse_str(raw)
        .map_err(|err| DbError::Internal(format!("invalid stored uuid `{raw}`: {err}")))
}
