use std::path::{Component, Path, PathBuf};
use std::str::FromStr;
use std::time::Duration;

use db_crypto::{CryptoError, SsrfValidator};
use db_res_err_msg::ApiError;
use db_storage::{ROW_ID_COLUMN, StorageError, csv_bytes_to_parquet};
use serde::{Deserialize, Serialize};
use sqlx::mysql::{MySqlConnectOptions, MySqlConnection, MySqlRow};
use sqlx::postgres::{PgConnectOptions, PgConnection, PgRow};
use sqlx::sqlite::{SqliteConnectOptions, SqliteConnection, SqliteRow};
use sqlx::{AssertSqlSafe, Column, Connection, Row, TypeInfo, ValueRef};
use time::format_description::well_known::Rfc3339;
use url::Url;
use uuid::Uuid;

const MAX_TABLE_NAME_LEN: usize = 128;

/// Supported external SQL database kinds for read-only snapshot ingestion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SqlConnectorKind {
    Postgres,
    Mysql,
    Sqlite,
}

impl SqlConnectorKind {
    /// Canonical lowercase storage identifier matching `@databuddy/contracts` `ConnectionKind`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Postgres => "postgres",
            Self::Mysql => "mysql",
            Self::Sqlite => "sqlite",
        }
    }
}

/// Execution limits enforced on every read-only external SQL snapshot.
#[derive(Debug, Clone, Copy)]
pub struct SqlSnapshotConfig {
    pub max_rows: usize,
    pub timeout_ms: u64,
    pub max_bytes: usize,
}

/// Output of a read-only external SQL table snapshot encoded as base Parquet with `__row_id`.
#[derive(Debug, Clone)]
pub struct SqlSnapshotResult {
    pub parquet_bytes: Vec<u8>,
    pub row_count: usize,
}

/// Validates a SQL table identifier against `^[A-Za-z_][A-Za-z0-9_]{0,127}$`.
pub fn validate_sql_table_name(table_name: &str) -> Result<&str, ApiError> {
    if table_name.is_empty() || table_name.len() > MAX_TABLE_NAME_LEN {
        return Err(ApiError::bad_request(
            "Table name must be between 1 and 128 characters.",
        ));
    }

    let mut bytes = table_name.bytes();
    let Some(first) = bytes.next() else {
        return Err(ApiError::bad_request("Table name must not be empty."));
    };
    if !(first.is_ascii_alphabetic() || first == b'_') {
        return Err(ApiError::bad_request(
            "Table name must start with an ASCII letter or underscore.",
        ));
    }

    if !bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        return Err(ApiError::bad_request(
            "Table name may only contain ASCII letters, digits, and underscores.",
        ));
    }

    Ok(table_name)
}

/// Validates target endpoint/path security, connects read-only with timeout and row limit,
/// and converts the external SQL table snapshot into base Parquet bytes with `__row_id`.
pub async fn snapshot_sql_table(
    kind: SqlConnectorKind,
    uri: &str,
    table_name: &str,
    ssrf: &SsrfValidator,
    cfg: SqlSnapshotConfig,
) -> Result<SqlSnapshotResult, ApiError> {
    let valid_table = validate_sql_table_name(table_name)?;
    let trimmed_uri = uri.trim();
    if trimmed_uri.is_empty() {
        return Err(ApiError::bad_request("Connection URI must not be empty."));
    }

    match kind {
        SqlConnectorKind::Postgres => {
            validate_remote_sql_uri(trimmed_uri, &["postgres", "postgresql"], ssrf)?;
        }
        SqlConnectorKind::Mysql => {
            validate_remote_sql_uri(trimmed_uri, &["mysql"], ssrf)?;
        }
        SqlConnectorKind::Sqlite => {
            let path = validate_sqlite_uri_path(trimmed_uri, ssrf.allow_private_endpoints())?;
            let timeout = Duration::from_millis(cfg.timeout_ms);
            let (csv_bytes, row_count) = tokio::time::timeout(
                timeout,
                snapshot_sqlite_to_csv(&path, valid_table, cfg.max_rows, cfg.max_bytes),
            )
            .await
            .map_err(|_| ApiError::unprocessable("SQL snapshot timed out."))??;

            let parquet_bytes = csv_snapshot_to_parquet(csv_bytes, cfg.max_bytes).await?;
            return Ok(SqlSnapshotResult {
                parquet_bytes,
                row_count,
            });
        }
    }

    let timeout = Duration::from_millis(cfg.timeout_ms);
    let (csv_bytes, row_count) = match kind {
        SqlConnectorKind::Postgres => tokio::time::timeout(
            timeout,
            snapshot_postgres_to_csv(trimmed_uri, valid_table, cfg.max_rows, cfg.max_bytes),
        )
        .await
        .map_err(|_| ApiError::unprocessable("SQL snapshot timed out."))??,
        SqlConnectorKind::Mysql => tokio::time::timeout(
            timeout,
            snapshot_mysql_to_csv(trimmed_uri, valid_table, cfg.max_rows, cfg.max_bytes),
        )
        .await
        .map_err(|_| ApiError::unprocessable("SQL snapshot timed out."))??,
        SqlConnectorKind::Sqlite => {
            return Err(ApiError::internal());
        }
    };

    let parquet_bytes = csv_snapshot_to_parquet(csv_bytes, cfg.max_bytes).await?;
    Ok(SqlSnapshotResult {
        parquet_bytes,
        row_count,
    })
}

fn validate_remote_sql_uri(
    uri: &str,
    allowed_schemes: &[&str],
    ssrf: &SsrfValidator,
) -> Result<(), ApiError> {
    let parsed =
        Url::parse(uri).map_err(|_| ApiError::bad_request("Invalid SQL connection URI."))?;
    if !allowed_schemes.contains(&parsed.scheme()) {
        return Err(ApiError::bad_request(
            "SQL connection URI scheme does not match the selected connector kind.",
        ));
    }

    ssrf.validate_url(uri).map_err(|err| match err {
        CryptoError::SsrfBlocked(_) => {
            ApiError::forbidden("Target endpoint is blocked by security policy.")
        }
        _ => ApiError::bad_request("Invalid SQL connection URI."),
    })?;

    Ok(())
}

fn validate_sqlite_uri_path(uri: &str, allow_private_endpoints: bool) -> Result<PathBuf, ApiError> {
    if !allow_private_endpoints {
        return Err(ApiError::forbidden(
            "Local SQLite connections are disabled by security policy.",
        ));
    }

    let raw_after_scheme = if let Some(rest) = uri.strip_prefix("sqlite://") {
        rest
    } else if let Some(rest) = uri.strip_prefix("sqlite:") {
        rest
    } else {
        return Err(ApiError::bad_request(
            "SQLite URI must start with sqlite:// or sqlite:.",
        ));
    };

    let raw_path = raw_after_scheme
        .split('?')
        .next()
        .unwrap_or(raw_after_scheme)
        .trim();

    if raw_path.is_empty()
        || raw_path.eq_ignore_ascii_case(":memory:")
        || raw_path.contains('\0')
        || raw_path.chars().any(char::is_control)
        || raw_path.contains("..")
    {
        return Err(ApiError::bad_request(
            "SQLite URI must point to a valid local database file without path traversal.",
        ));
    }

    let path = PathBuf::from(raw_path);
    if path
        .components()
        .any(|component| matches!(component, Component::ParentDir))
    {
        return Err(ApiError::bad_request(
            "SQLite file path must not contain parent directory traversal.",
        ));
    }

    let meta = std::fs::metadata(&path).map_err(|_| {
        ApiError::bad_request("SQLite database file does not exist or is unreadable.")
    })?;
    if !meta.is_file() {
        return Err(ApiError::bad_request(
            "SQLite connection path must point to a regular file.",
        ));
    }

    Ok(path)
}

async fn snapshot_sqlite_to_csv(
    path: &Path,
    table_name: &str,
    max_rows: usize,
    max_bytes: usize,
) -> Result<(Vec<u8>, usize), ApiError> {
    let options = SqliteConnectOptions::new()
        .filename(path)
        .read_only(true)
        .create_if_missing(false);

    let mut conn = SqliteConnection::connect_with(&options)
        .await
        .map_err(|err| {
            tracing::warn!(error = %err, "failed to open read-only external SQLite connection");
            ApiError::unprocessable("Unable to connect to the external SQLite database.")
        })?;

    sqlx::query("PRAGMA query_only = ON;")
        .execute(&mut conn)
        .await
        .map_err(|err| {
            tracing::warn!(error = %err, "failed to enable SQLite query_only pragma");
            ApiError::unprocessable("Unable to configure read-only mode on SQLite database.")
        })?;

    let table_exists =
        sqlx::query("SELECT name FROM sqlite_master WHERE type = 'table' AND name = ?1 LIMIT 1")
            .bind(table_name)
            .fetch_optional(&mut conn)
            .await
            .map_err(|err| {
                tracing::warn!(error = %err, "failed to inspect sqlite_master");
                ApiError::unprocessable("Unable to inspect SQLite schema metadata.")
            })?;

    if table_exists.is_none() {
        let _ = conn.close().await;
        return Err(ApiError::not_found(
            "Requested table was not found in the SQLite database.",
        ));
    }

    let pragma_sql = AssertSqlSafe(format!(r#"PRAGMA table_info("{table_name}")"#));
    let col_rows = sqlx::query(pragma_sql)
        .fetch_all(&mut conn)
        .await
        .map_err(|err| {
            tracing::warn!(error = %err, "failed to read SQLite table_info");
            ApiError::unprocessable("Unable to read table columns from SQLite database.")
        })?;

    let mut col_names = Vec::with_capacity(col_rows.len());
    for row in &col_rows {
        let name: String = row.try_get("name").map_err(|_| {
            ApiError::unprocessable("Unable to decode SQLite table column metadata.")
        })?;
        col_names.push(sanitize_snapshot_column_name(&name));
    }

    if col_names.is_empty() {
        let _ = conn.close().await;
        return Err(ApiError::unprocessable(
            "Requested SQLite table has no readable columns.",
        ));
    }

    let limit_i64 = i64::try_from(max_rows).unwrap_or(i64::MAX);
    let select_sql = AssertSqlSafe(format!(r#"SELECT * FROM "{table_name}" LIMIT ?1"#));
    let rows = sqlx::query(select_sql)
        .bind(limit_i64)
        .fetch_all(&mut conn)
        .await
        .map_err(|err| {
            tracing::warn!(error = %err, "failed to execute read-only SQLite snapshot query");
            ApiError::unprocessable("Unable to read rows from the SQLite table.")
        })?;

    let _ = conn.close().await;

    let mut csv_buf = Vec::new();
    append_csv_row(&mut csv_buf, &col_names, max_bytes)?;

    for row in &rows {
        let mut cells = Vec::with_capacity(col_names.len());
        for idx in 0..col_names.len() {
            cells.push(extract_sqlite_cell(row, idx));
        }
        append_csv_cells(&mut csv_buf, &cells, max_bytes)?;
    }

    Ok((csv_buf, rows.len()))
}

async fn snapshot_postgres_to_csv(
    uri: &str,
    table_name: &str,
    max_rows: usize,
    max_bytes: usize,
) -> Result<(Vec<u8>, usize), ApiError> {
    let options = PgConnectOptions::from_str(uri)
        .map_err(|_| ApiError::bad_request("Invalid PostgreSQL connection URI."))?;
    let mut conn = PgConnection::connect_with(&options).await.map_err(|err| {
        tracing::warn!(error = %err, "failed to connect to external PostgreSQL database");
        ApiError::unprocessable("Unable to connect to the external PostgreSQL database.")
    })?;

    sqlx::query("BEGIN TRANSACTION READ ONLY")
        .execute(&mut conn)
        .await
        .map_err(|err| {
            tracing::warn!(error = %err, "failed to begin read-only PostgreSQL transaction");
            ApiError::unprocessable("Unable to start read-only transaction on PostgreSQL.")
        })?;

    let result = snapshot_postgres_in_tx(&mut conn, table_name, max_rows, max_bytes).await;
    let _ = sqlx::query("COMMIT").execute(&mut conn).await;
    let _ = conn.close().await;
    result
}

async fn snapshot_postgres_in_tx(
    conn: &mut PgConnection,
    table_name: &str,
    max_rows: usize,
    max_bytes: usize,
) -> Result<(Vec<u8>, usize), ApiError> {
    let schema_row = sqlx::query(
        "SELECT table_schema
         FROM information_schema.tables
         WHERE table_name = $1
           AND table_schema NOT IN ('pg_catalog', 'information_schema')
           AND table_type IN ('BASE TABLE', 'VIEW')
         ORDER BY CASE WHEN table_schema = current_schema() THEN 0 ELSE 1 END, table_schema ASC
         LIMIT 1",
    )
    .bind(table_name)
    .fetch_optional(&mut *conn)
    .await
    .map_err(|err| {
        tracing::warn!(error = %err, "failed to query PostgreSQL information_schema.tables");
        ApiError::unprocessable("Unable to inspect PostgreSQL schema metadata.")
    })?;

    let Some(schema_row) = schema_row else {
        return Err(ApiError::not_found(
            "Requested table was not found in the PostgreSQL database.",
        ));
    };

    let table_schema: String = schema_row.try_get("table_schema").map_err(|_| {
        ApiError::unprocessable("Unable to decode PostgreSQL table schema metadata.")
    })?;
    let valid_schema = validate_sql_table_name(&table_schema)?;

    let col_rows = sqlx::query(
        "SELECT column_name
         FROM information_schema.columns
         WHERE table_schema = $1 AND table_name = $2
         ORDER BY ordinal_position ASC",
    )
    .bind(valid_schema)
    .bind(table_name)
    .fetch_all(&mut *conn)
    .await
    .map_err(|err| {
        tracing::warn!(error = %err, "failed to query PostgreSQL information_schema.columns");
        ApiError::unprocessable("Unable to read PostgreSQL table columns.")
    })?;

    let mut col_names = Vec::with_capacity(col_rows.len());
    for row in &col_rows {
        let name: String = row
            .try_get("column_name")
            .map_err(|_| ApiError::unprocessable("Unable to decode PostgreSQL column name."))?;
        col_names.push(sanitize_snapshot_column_name(&name));
    }

    if col_names.is_empty() {
        return Err(ApiError::unprocessable(
            "Requested PostgreSQL table has no readable columns.",
        ));
    }

    let limit_i64 = i64::try_from(max_rows).unwrap_or(i64::MAX);
    let select_sql = AssertSqlSafe(format!(
        r#"SELECT * FROM "{valid_schema}"."{table_name}" LIMIT $1"#
    ));
    let rows = sqlx::query(select_sql)
        .bind(limit_i64)
        .fetch_all(&mut *conn)
        .await
        .map_err(|err| {
            tracing::warn!(error = %err, "failed to execute read-only PostgreSQL snapshot query");
            ApiError::unprocessable("Unable to read rows from the PostgreSQL table.")
        })?;

    let mut csv_buf = Vec::new();
    append_csv_row(&mut csv_buf, &col_names, max_bytes)?;

    for row in &rows {
        let mut cells = Vec::with_capacity(col_names.len());
        for idx in 0..col_names.len() {
            cells.push(extract_postgres_cell(row, idx));
        }
        append_csv_cells(&mut csv_buf, &cells, max_bytes)?;
    }

    Ok((csv_buf, rows.len()))
}

async fn snapshot_mysql_to_csv(
    uri: &str,
    table_name: &str,
    max_rows: usize,
    max_bytes: usize,
) -> Result<(Vec<u8>, usize), ApiError> {
    let options = MySqlConnectOptions::from_str(uri)
        .map_err(|_| ApiError::bad_request("Invalid MySQL connection URI."))?;
    let mut conn = MySqlConnection::connect_with(&options)
        .await
        .map_err(|err| {
            tracing::warn!(error = %err, "failed to connect to external MySQL database");
            ApiError::unprocessable("Unable to connect to the external MySQL database.")
        })?;

    sqlx::query("START TRANSACTION READ ONLY")
        .execute(&mut conn)
        .await
        .map_err(|err| {
            tracing::warn!(error = %err, "failed to start read-only MySQL transaction");
            ApiError::unprocessable("Unable to start read-only transaction on MySQL.")
        })?;

    let result = snapshot_mysql_in_tx(&mut conn, table_name, max_rows, max_bytes).await;
    let _ = sqlx::query("COMMIT").execute(&mut conn).await;
    let _ = conn.close().await;
    result
}

async fn snapshot_mysql_in_tx(
    conn: &mut MySqlConnection,
    table_name: &str,
    max_rows: usize,
    max_bytes: usize,
) -> Result<(Vec<u8>, usize), ApiError> {
    let table_exists = sqlx::query(
        "SELECT table_name
         FROM information_schema.tables
         WHERE table_schema = DATABASE()
           AND table_name = ?
           AND table_type IN ('BASE TABLE', 'VIEW')
         LIMIT 1",
    )
    .bind(table_name)
    .fetch_optional(&mut *conn)
    .await
    .map_err(|err| {
        tracing::warn!(error = %err, "failed to query MySQL information_schema.tables");
        ApiError::unprocessable("Unable to inspect MySQL schema metadata.")
    })?;

    if table_exists.is_none() {
        return Err(ApiError::not_found(
            "Requested table was not found in the MySQL database.",
        ));
    }

    let col_rows = sqlx::query(
        "SELECT column_name
         FROM information_schema.columns
         WHERE table_schema = DATABASE() AND table_name = ?
         ORDER BY ordinal_position ASC",
    )
    .bind(table_name)
    .fetch_all(&mut *conn)
    .await
    .map_err(|err| {
        tracing::warn!(error = %err, "failed to query MySQL information_schema.columns");
        ApiError::unprocessable("Unable to read MySQL table columns.")
    })?;

    let mut col_names = Vec::with_capacity(col_rows.len());
    for row in &col_rows {
        let name: String = row
            .try_get("column_name")
            .map_err(|_| ApiError::unprocessable("Unable to decode MySQL column name."))?;
        col_names.push(sanitize_snapshot_column_name(&name));
    }

    if col_names.is_empty() {
        return Err(ApiError::unprocessable(
            "Requested MySQL table has no readable columns.",
        ));
    }

    let limit_u64 = u64::try_from(max_rows).unwrap_or(u64::MAX);
    let select_sql = AssertSqlSafe(format!("SELECT * FROM `{table_name}` LIMIT ?"));
    let rows = sqlx::query(select_sql)
        .bind(limit_u64)
        .fetch_all(&mut *conn)
        .await
        .map_err(|err| {
            tracing::warn!(error = %err, "failed to execute read-only MySQL snapshot query");
            ApiError::unprocessable("Unable to read rows from the MySQL table.")
        })?;

    let mut csv_buf = Vec::new();
    append_csv_row(&mut csv_buf, &col_names, max_bytes)?;

    for row in &rows {
        let mut cells = Vec::with_capacity(col_names.len());
        for idx in 0..col_names.len() {
            cells.push(extract_mysql_cell(row, idx));
        }
        append_csv_cells(&mut csv_buf, &cells, max_bytes)?;
    }

    Ok((csv_buf, rows.len()))
}

async fn csv_snapshot_to_parquet(
    csv_bytes: Vec<u8>,
    max_bytes: usize,
) -> Result<Vec<u8>, ApiError> {
    tokio::task::spawn_blocking(move || csv_bytes_to_parquet(&csv_bytes, max_bytes))
        .await
        .map_err(|err| {
            tracing::error!(error = %err, "SQL snapshot Parquet encoding task failed");
            ApiError::internal()
        })?
        .map_err(|err| match err {
            StorageError::PayloadTooLarge { .. } => {
                ApiError::payload_too_large("SQL snapshot exceeds the maximum allowed size.")
            }
            StorageError::InvalidFormat(msg) => {
                tracing::warn!(error = %msg, "SQL snapshot Parquet conversion rejected");
                ApiError::unprocessable("Unable to encode SQL snapshot as Parquet.")
            }
            other => {
                tracing::error!(error = %other, "SQL snapshot Parquet encoding failed");
                ApiError::internal()
            }
        })
}

fn sanitize_snapshot_column_name(raw: &str) -> String {
    if raw == ROW_ID_COLUMN {
        return "source_row_id".to_owned();
    }
    raw.to_owned()
}

fn extract_sqlite_cell(row: &SqliteRow, idx: usize) -> Option<String> {
    let raw = row.try_get_raw(idx).ok()?;
    if raw.is_null() {
        return None;
    }

    match raw.type_info().name() {
        "INTEGER" => row.try_get::<i64, _>(idx).ok().map(|v| v.to_string()),
        "REAL" => row
            .try_get::<f64, _>(idx)
            .ok()
            .filter(|v| v.is_finite())
            .map(|v| v.to_string()),
        "BOOLEAN" => row.try_get::<bool, _>(idx).ok().map(|v| v.to_string()),
        "TEXT" => row.try_get::<String, _>(idx).ok(),
        "BLOB" => row
            .try_get::<Vec<u8>, _>(idx)
            .ok()
            .map(|b| String::from_utf8_lossy(&b).into_owned()),
        _ => row
            .try_get::<i64, _>(idx)
            .ok()
            .map(|v| v.to_string())
            .or_else(|| {
                row.try_get::<f64, _>(idx)
                    .ok()
                    .filter(|v| v.is_finite())
                    .map(|v| v.to_string())
            })
            .or_else(|| row.try_get::<bool, _>(idx).ok().map(|v| v.to_string()))
            .or_else(|| row.try_get::<String, _>(idx).ok()),
    }
}

fn extract_postgres_cell(row: &PgRow, idx: usize) -> Option<String> {
    let raw = row.try_get_raw(idx).ok()?;
    if raw.is_null() {
        return None;
    }

    let type_name = row
        .columns()
        .get(idx)
        .map_or("", |col| col.type_info().name());

    match type_name {
        "BOOL" => row.try_get::<bool, _>(idx).ok().map(|v| v.to_string()),
        "INT2" => row.try_get::<i16, _>(idx).ok().map(|v| v.to_string()),
        "INT4" => row.try_get::<i32, _>(idx).ok().map(|v| v.to_string()),
        "INT8" => row.try_get::<i64, _>(idx).ok().map(|v| v.to_string()),
        "FLOAT4" => row
            .try_get::<f32, _>(idx)
            .ok()
            .filter(|v| v.is_finite())
            .map(|v| v.to_string()),
        "FLOAT8" => row
            .try_get::<f64, _>(idx)
            .ok()
            .filter(|v| v.is_finite())
            .map(|v| v.to_string()),
        "UUID" => row.try_get::<Uuid, _>(idx).ok().map(|v| v.to_string()),
        "TIMESTAMPTZ" => row
            .try_get::<time::OffsetDateTime, _>(idx)
            .ok()
            .and_then(|v| v.format(&Rfc3339).ok()),
        "TIMESTAMP" => row
            .try_get::<time::PrimitiveDateTime, _>(idx)
            .ok()
            .map(|v| v.to_string()),
        "DATE" => row
            .try_get::<time::Date, _>(idx)
            .ok()
            .map(|v| v.to_string()),
        "TIME" => row
            .try_get::<time::Time, _>(idx)
            .ok()
            .map(|v| v.to_string()),
        "TEXT" | "VARCHAR" | "BPCHAR" | "NAME" | "CHAR" => row.try_get::<String, _>(idx).ok(),
        _ => row.try_get::<String, _>(idx).ok().or_else(|| {
            row.try_get::<Vec<u8>, _>(idx)
                .ok()
                .map(|b| String::from_utf8_lossy(&b).into_owned())
        }),
    }
}

fn extract_mysql_cell(row: &MySqlRow, idx: usize) -> Option<String> {
    let raw = row.try_get_raw(idx).ok()?;
    if raw.is_null() {
        return None;
    }

    let type_name = row
        .columns()
        .get(idx)
        .map_or("", |col| col.type_info().name());

    match type_name {
        "BOOLEAN" | "BOOL" => row.try_get::<bool, _>(idx).ok().map(|v| v.to_string()),
        "TINYINT" => row.try_get::<i8, _>(idx).ok().map(|v| v.to_string()),
        "SMALLINT" => row.try_get::<i16, _>(idx).ok().map(|v| v.to_string()),
        "INT" | "MEDIUMINT" => row.try_get::<i32, _>(idx).ok().map(|v| v.to_string()),
        "BIGINT" => row.try_get::<i64, _>(idx).ok().map(|v| v.to_string()),
        "TINYINT UNSIGNED" | "SMALLINT UNSIGNED" | "INT UNSIGNED" | "MEDIUMINT UNSIGNED"
        | "BIGINT UNSIGNED" => row.try_get::<u64, _>(idx).ok().map(|v| v.to_string()),
        "FLOAT" => row
            .try_get::<f32, _>(idx)
            .ok()
            .filter(|v| v.is_finite())
            .map(|v| v.to_string()),
        "DOUBLE" => row
            .try_get::<f64, _>(idx)
            .ok()
            .filter(|v| v.is_finite())
            .map(|v| v.to_string()),
        "TIMESTAMP" => row
            .try_get::<time::OffsetDateTime, _>(idx)
            .ok()
            .and_then(|v| v.format(&Rfc3339).ok()),
        "DATETIME" => row
            .try_get::<time::PrimitiveDateTime, _>(idx)
            .ok()
            .map(|v| v.to_string()),
        "DATE" => row
            .try_get::<time::Date, _>(idx)
            .ok()
            .map(|v| v.to_string()),
        "TIME" => row
            .try_get::<time::Time, _>(idx)
            .ok()
            .map(|v| v.to_string()),
        _ => row
            .try_get::<String, _>(idx)
            .ok()
            .or_else(|| row.try_get::<i64, _>(idx).ok().map(|v| v.to_string()))
            .or_else(|| {
                row.try_get::<f64, _>(idx)
                    .ok()
                    .filter(|v| v.is_finite())
                    .map(|v| v.to_string())
            })
            .or_else(|| {
                row.try_get::<Vec<u8>, _>(idx)
                    .ok()
                    .map(|b| String::from_utf8_lossy(&b).into_owned())
            }),
    }
}

fn append_csv_row(buf: &mut Vec<u8>, cols: &[String], max_bytes: usize) -> Result<(), ApiError> {
    let mut line = String::new();
    for (idx, col) in cols.iter().enumerate() {
        if idx > 0 {
            line.push(',');
        }
        push_csv_escaped(&mut line, col);
    }
    line.push('\n');

    if buf.len().saturating_add(line.len()) > max_bytes {
        return Err(ApiError::payload_too_large(
            "SQL snapshot exceeds the maximum allowed size.",
        ));
    }
    buf.extend_from_slice(line.as_bytes());
    Ok(())
}

fn append_csv_cells(
    buf: &mut Vec<u8>,
    cells: &[Option<String>],
    max_bytes: usize,
) -> Result<(), ApiError> {
    let mut line = String::new();
    for (idx, cell) in cells.iter().enumerate() {
        if idx > 0 {
            line.push(',');
        }
        if let Some(val) = cell {
            push_csv_escaped(&mut line, val);
        }
    }
    line.push('\n');

    if buf.len().saturating_add(line.len()) > max_bytes {
        return Err(ApiError::payload_too_large(
            "SQL snapshot exceeds the maximum allowed size.",
        ));
    }
    buf.extend_from_slice(line.as_bytes());
    Ok(())
}

fn push_csv_escaped(out: &mut String, field: &str) {
    let needs_quotes =
        field.contains(',') || field.contains('"') || field.contains('\n') || field.contains('\r');
    if !needs_quotes {
        out.push_str(field);
        return;
    }

    out.push('"');
    for ch in field.chars() {
        if ch == '"' {
            out.push_str("\"\"");
        } else {
            out.push(ch);
        }
    }
    out.push('"');
}
