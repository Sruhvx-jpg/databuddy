# Sprint 2B Handoff — `apps/api` Data Ingestion, Connectors & Export

## Files Created / Modified

- `apps/api/src/{lib,main,state}.rs` (`AppState.storage: Arc<ObjectStoreBackend>`, `StorageBackend::Local|S3` startup wiring, `connectors` module)
- `apps/api/src/connectors/{mod,sql_snapshot}.rs` (strict `table_name` validation, SSRF/path-guarded read-only Postgres/MySQL/SQLite snapshotter with timeout + `LIMIT` -> base Parquet with `__row_id`)
- `apps/api/src/routes/{mod,data}.rs` (mounted `/api/v1/data` routes + camelCase DTOs aligned 1:1 with `@databuddy/contracts/src/data.ts`)
- `apps/api/tests/{common,integration,regression,security}/mod.rs` (in-memory storage + configurable `TestEnvOptions` + 8 new Sprint 2 tests preserving all 11 Sprint 1 tests)

## Exported Helpers & Routes for Sprint 3 (`apps/api` + `db-mcp`)

- **Dataset Loaders**: `api::routes::data::{load_dataset_base_parquet, load_active_sidecar_inputs, sanitize_display_name}` (reusable read-only loader handling both internal storage and AAD-decrypted `external_s3` with post-DNS SSRF re-validation, plus active sidecar resolution).
- **SQL Connector**: `api::connectors::{SqlConnectorKind, SqlSnapshotConfig, SqlSnapshotResult, snapshot_sql_table, validate_sql_table_name}`.
- **Mounted `/api/v1/data` Endpoints** (`AuthUser`, origin-checked on mutations, rate-limited on `connect` bucket):
  - `POST /api/v1/data/upload` (streaming chunk size cap `413`, CSV->Parquet w/ `__row_id` or Parquet magic/footer validation, 0 AI credits, `DATA_UPLOAD` audit)
  - `POST /api/v1/data/connect/{s3,sql}` (SSRF-checked before socket open, AES-256-GCM+AAD encrypted credentials, zero secrets in responses, `DATA_CONNECT` audit)
  - `GET /api/v1/data/{datasets,datasets/{id},connections}` (strictly `auth.id`-scoped, `404` on cross-tenant)
  - `DELETE /api/v1/data/datasets/{id}` (deletes sidecars + internal base object, `DATA_DELETE` audit)
  - `POST /api/v1/data/{id}/export` & `GET /api/v1/data/{id}/export/{export_id}` (opt-in merged Parquet export preserving raw + cleaned columns, `DATA_EXPORT` audit, attachment download)

## Verification Results

- `cargo fmt --all -- --check`: **PASS**
- `cargo clippy --locked --workspace --all-targets -- -D warnings`: **PASS** (0 warnings)
- `cargo test --locked --workspace`: **PASS** (58/58: `api` 19/19 [5 integration, 3 regression, 11 security] + crates 39/39)
