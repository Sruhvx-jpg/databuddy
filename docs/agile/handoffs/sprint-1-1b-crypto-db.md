# Sprint 1B Handoff — `db-crypto` & `db-db`

## Files Created / Updated

- `crates/db-crypto/src/{lib,password,cipher,jwt,hash,ssrf}.rs`
- `crates/db-db/migrations/0001_init.sql`
- `crates/db-db/src/{lib,pool,users,credits,resources,audit}.rs`

## Exported API for Subagent 1C

- **`db_crypto`**:
  - `Argon2PasswordHasher` (`new()`, `new_with_params(m, t, p)`) impl `PasswordHasher`.
  - `Aes256GcmCipher` (`new([u8; 32])`, `from_slice(&[u8])`, `from_hex(&str)`, `decrypt_zeroizing`) impl `SecretCipher`; `build_connection_aad(user_id, connection_id) -> Vec<u8>`.
  - `JwtService` (`new(secret)`, `issue(user_id, ttl)`, `issue_at`, `verify(token)`, `verify_at`) — pure-Rust HS256 rejecting `alg: none` & expired/tampered tokens.
  - `constant_time_eq(&[u8], &[u8]) -> bool`, `sha256_hex(&[u8]) -> String`.
  - `SsrfValidator::new(allow_private)` impl `EndpointValidator` (`validate_url`, `validate_host`, `validate_ip` incl. IPv4-mapped IPv6).
- **`db_db`**:
  - `DbPool`, `init_pool(database_url)`, `Database` (`connect`, `new`, `pool`).
  - Users: `create_user_with_starter_credits`, `find_user_for_login`, `find_user_by_id`.
  - Credits: `impl CreditRepository for Database` (`get_balance`, `reserve`, `settle`, `refund` via `BEGIN IMMEDIATE`), `list_credit_ledger`, `CreditLedgerRecord`.
  - Resources (strictly `user_id`-scoped): `create/get/list/delete_connection`, `create/get/list/delete_dataset`, `create/list/list_active/set_active/delete_sidecar` + `DataConnectionRecord`, `NewDataConnection`, `NewDataset`, `CleaningSidecarRecord`, `NewCleaningSidecar`.
  - Audit: `append_audit_log`, `list_audit_logs_for_user`, `verify_audit_chain`, `AuditLogRecord`.

## Verification Results

- `cargo fmt --all -- --check`: **PASS**
- `cargo clippy --locked -p db-crypto -p db-db --all-targets -- -D warnings`: **PASS**
- `cargo test --locked -p db-crypto -p db-db`: **PASS** (6 `db-crypto` + 7 `db-db` unit tests passed)
