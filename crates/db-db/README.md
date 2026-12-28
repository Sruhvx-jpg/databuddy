# `db-db`

## Overview

`db-db` is the SQLite control-plane persistence crate for Databuddy. It owns connection pools, embedded SQL migrations, user accounts, atomic AI credit ledgers, tenant-scoped resources, chat sessions, and hash-chained audit logs.

## Features

### Cargo Features

None (all capabilities are compiled by default).

### Functional Capabilities

- **SQLite pool and migrations**: Enables Write-Ahead Log mode (append-only transaction log), foreign keys, a 5-second busy timeout, and embedded schema migrations.
- **User creation and lookup**: Creates users atomically with a `starter_grant` ledger row. It finds accounts by case-insensitive email, case-insensitive username, or identifier.
- **Idempotent credit ledger**: Implements `CreditRepository` with `BEGIN IMMEDIATE` transactions so `reserve`, `settle`, and `refund` operations never double-apply or drop balances below zero.
- **Tenant-scoped resource records**: Manages `data_connections`, `datasets`, and `cleaning_sidecars` with ownership filters (`WHERE user_id = ?`) on every query and mutation.
- **Dataset commit log and column versioning**: Appends immutable `dataset_commits` and `dataset_commit_columns` snapshots inside `BEGIN IMMEDIATE` transactions, maintains `datasets.head_commit_version`, and supports single-column restore or full-commit time travel while blocking unsafe partial row-filter restores.
- **Chat persistence**: Stores `chat_sessions` and `chat_messages` with dataset ownership checks, updated timestamps, and automatic message cascade on session delete.
- **Tamper-evident audit chain**: Appends SHA-256 hash-chained `audit_logs` records from a 64-zero genesis hash and verifies full chain integrity via `verify_audit_chain`.

## Prerequisites

- **Rust toolchain**: Requires Rust `1.95` or newer with the `2024` edition.
- **SQLite runtime**: Uses `sqlx` (`0.9`) with the `sqlite` driver and Tokio async runtime.
- **Database URL**: Requires a valid SQLite connection string (for example, `sqlite://./data/databuddy.db?mode=rwc` or `sqlite://:memory:`).

## Example Usage

```rust
use uuid::Uuid;
use db_db::{
    AuditAction, CreditRepository, Database, DbError, NewDataset, STARTER_AI_CREDITS,
};

async fn control_plane_example() -> Result<(), DbError> {
    // 1. Connect to SQLite, apply WAL/FK pragmas, and run embedded migrations.
    let db = Database::connect("sqlite://:memory:").await?;

    // 2. Register a user with starter AI credits.
    let user = db
        .create_user_with_starter_credits(
            "alice@example.com",
            "alice",
            "$argon2id$v=19$m=19456,t=2,p=1$salt$hash",
            STARTER_AI_CREDITS,
        )
        .await?;

    // 3. Reserve and settle AI credits idempotently by reservation_id.
    let reservation_id = Uuid::new_v4();
    let after_reserve = db.reserve(user.id, reservation_id, 5).await?;
    let after_settle = db.settle(user.id, reservation_id, 5, 2, 800, 250).await?;
    assert_eq!(after_reserve, 95);
    assert_eq!(after_settle, 98);

    // 4. Create a dataset and link a chat session owned by the same user.
    let dataset_id = Uuid::new_v4();
    let _dataset = db
        .create_dataset(NewDataset {
            id: dataset_id,
            user_id: user.id,
            connection_id: None,
            name: "sales.csv".to_owned(),
            source_type: "upload_csv".to_owned(),
            storage_key: format!("users/{}/datasets/{dataset_id}/base.parquet", user.id),
            sha256_checksum: "e3b0c44298fc1c14".to_owned(),
            size_bytes: 2048,
            has_row_id: true,
        })
        .await?;

    let session = db
        .create_chat_session(user.id, Some(dataset_id), "Q4 Sales Review")
        .await?;
    let _msg = db
        .append_chat_message(user.id, session.id, "user", "Summarize sales", "[]", None)
        .await?;

    // 5. Append an audit event and verify the SHA-256 chain.
    let _entry = db
        .append_audit_log(
            Some(user.id),
            AuditAction::DataUpload,
            Some(&dataset_id.to_string()),
            r#"{"rows":100}"#,
        )
        .await?;
    assert!(db.verify_audit_chain().await?);
    Ok(())
}
```

## Public API Reference

### Core Facade, Trait, and Constants

| Symbol               | Role                                        | Key Exports                                          |
| :------------------- | :------------------------------------------ | :--------------------------------------------------- |
| `Database`           | Control-plane repository struct             | `new(pool)`, `connect(url)`, `pool()`                |
| `DbPool`             | Type alias for `sqlx::SqlitePool`           | `init_pool(database_url: &str)`                      |
| `CreditRepository`   | Async credit mutation trait (`Send + Sync`) | `get_balance()`, `reserve()`, `settle()`, `refund()` |
| `STARTER_AI_CREDITS` | `i64` constant (`100`)                      | Default starter grant amount                         |

### Domain Methods on `Database`

| Domain      | Methods                                                                                                                                                    |
| :---------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Users       | `create_user_with_starter_credits`, `find_user_for_login`, `find_user_by_id`                                                                               |
| Credits     | `get_balance`, `reserve`, `settle`, `refund`, `list_credit_ledger`                                                                                         |
| Connections | `create_connection`, `get_connection`, `list_connections`, `delete_connection`                                                                             |
| Datasets    | `create_dataset`, `get_dataset`, `list_datasets`, `delete_dataset`                                                                                         |
| Sidecars    | `create_sidecar`, `list_sidecars`, `list_active_sidecars`, `set_sidecar_active`, `delete_sidecar`                                                          |
| Versioning  | `commit_clean_column`, `restore_column_version`, `restore_dataset_commit`, `get_dataset_history`, `get_sidecar_by_column_version`                          |
| Chat        | `create_chat_session`, `list_chat_sessions`, `get_chat_session`, `update_chat_session`, `delete_chat_session`, `list_chat_messages`, `append_chat_message` |
| Audit       | `append_audit_log`, `list_audit_logs_for_user`, `verify_audit_chain`                                                                                       |

### Record Types and Enums

| Symbol                                         | Purpose                                                                                                                                                                                    |
| :--------------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `UserRecord`                                   | Public user record (`id`, `email`, `username`, `credits_balance`, `created_at`) without password hash                                                                                      |
| `CreditLedgerRecord`                           | Immutable credit transaction row with `delta`, `balance_after`, and token counts                                                                                                           |
| `CreditEntryType`                              | `StarterGrant`, `Reserve`, `Settle`, `Refund` (`as_str`, `from_db_str`)                                                                                                                    |
| `DataConnectionRecord` / `NewDataConnection`   | Encrypted external connection metadata (`encrypted_nonce`, `encrypted_credentials`)                                                                                                        |
| `DatasetRecord` / `NewDataset`                 | Dataset metadata (`storage_key`, `sha256_checksum`, `size_bytes`, `has_row_id`, `head_commit_version`)                                                                                     |
| `CleaningSidecarRecord` / `NewCleaningSidecar` | Column overlay metadata (`column_name`, `transform`, `storage_key`, `active`, `column_version`, `parent_column_version`, `params_json`, `is_row_filter`, `created_commit_version`)         |
| `CommitCleanColumnInput`                       | Atomic commit input for creating a versioned sidecar and advancing `head_commit_version`                                                                                                   |
| `DatasetCommitAction`                          | `ApplyClean`, `RestoreColumn`, `RestoreCommit`, `RevertColumn` (`as_str`, `from_db_str`)                                                                                                   |
| `DatasetCommitColumnEntry`                     | Per-column manifest snapshot row (`column_name`, `sidecar_id`, `column_version`, `is_row_filter`, `applied_at_commit`)                                                                     |
| `DatasetCommitRecord`                          | Append-only commit log row (`commit_version`, `parent_commit_version`, `action`, `columns`)                                                                                                |
| `DatasetHistoryRecord`                         | Point-in-time dataset history (`head_commit_version`, commits `DESC`, sidecars `column_name ASC, column_version ASC`)                                                                      |
| `ChatSessionRecord`                            | Session metadata (`id`, `user_id`, `dataset_id`, `dataset_name`, `title`, `message_count`, `created_at`, `updated_at`)                                                                     |
| `ChatMessageRecord`                            | Persisted message (`id`, `session_id`, `user_id`, `role`, `content`, `tool_calls_json`, `credits_used`, `created_at`)                                                                      |
| `AuditLogRecord`                               | Hash-chained audit row (`seq`, `prev_hash`, `entry_hash`, `action`, `metadata_json`)                                                                                                       |
| `AuditAction`                                  | `AuthSignup`, `AuthLogin`, `DataConnect`, `DataUpload`, `DataDelete`, `CleanApply`, `CleanRevert`, `CleanRestoreColumn`, `CleanRestoreCommit`, `DataExport`, `McpToolCall`, `CreditSettle` |

### Error Reference (`DbError`)

| Variant                         | Trigger Condition                                                                                        |
| :------------------------------ | :------------------------------------------------------------------------------------------------------- |
| `DbError::NotFound`             | Record is absent or belongs to a different `user_id`.                                                    |
| `DbError::EmailConflict`        | Case-insensitive email violates unique constraint on `users`.                                            |
| `DbError::UsernameConflict`     | Case-insensitive username violates unique constraint on `users`.                                         |
| `DbError::InsufficientCredits`  | `credits_balance < amount` in `reserve`.                                                                 |
| `DbError::InvalidState(String)` | Negative or invalid version target, or partial restore of a row-filtering column with dependent columns. |
| `DbError::Internal(String)`     | SQLx error, invalid input invariant, or malformed stored identifier or timestamp.                        |

## Security and Safety Guarantees

- **Zero unsafe code**: The crate sets `#![forbid(unsafe_code)]` and inherits workspace Clippy denials against `unwrap`, `expect`, and `panic`.
- **Cross-tenant isolation**: Every resource query, update, delete, sidecar attach, and chat operation filters by `user_id`. Ownership mismatches return `DbError::NotFound` (or `None` or `false`).
- **Database-level balance floor**: Schema constraint `CHECK (credits_balance >= 0)` and conditional `UPDATE` statements prevent negative balances under concurrency.
- **Serialized audit chain**: `append_audit_log` runs inside `BEGIN IMMEDIATE` and hashes `prev_hash|id|action|metadata_json|created_at` with SHA-256. Any post-write alteration makes `verify_audit_chain` return `false`.
- **Private in-memory pool cap**: `init_pool` limits private `:memory:` URLs (without `cache=shared`) to 1 connection so separate connections never see empty schemas.
