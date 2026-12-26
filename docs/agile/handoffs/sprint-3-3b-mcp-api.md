# Sprint 3B Handoff — `db-mcp` & `apps/api` Stats / Cleaning / MCP

## Files Created / Modified

- `.cargo/config.toml` (`jobs = 1`) & `Cargo.toml` (`[profile.dev/test.package."*"] debug = false` to keep DataFusion linker RAM low)
- `crates/db-mcp/src/{lib,catalog,server}.rs` (Streamable HTTP MCP JSON-RPC 2.0 server, 7 flat non-destructive tools, per-call JWT + ownership enforcement, 16 KiB output cap, audit logging)
- `apps/api/src/{lib,state}.rs` (`AppState.stats: Arc<DataFusionStatsEngine>`, root `/mcp` mount)
- `apps/api/src/routes/{mod,statistics,cleaning,mcp}.rs`
- `apps/api/tests/{integration,regression,security}/mod.rs` & `apps/api/tests/regression/messy_no_row_id.parquet`

## Exported Contracts for Sprint 4 (`apps/agent` & `apps/web`)

- **Statistics (`/api/v1/statistics`, `AuthUser`, 0 AI credits)**: `GET /{id}/profile`, `GET /{id}/columns/{col}?topN=10`, `GET /{id}/correlations`, `GET /{id}/outliers/{col}?zThreshold=3.0`, `GET /{id}/duplicates?column=...`.
- **Cleaning (`/api/v1/cleaning`, `AuthUser`, 0 AI credits)**: `POST /apply` (`201`, returns `{ sidecar, preview }`), `GET /{id}/sidecars`, `GET /{id}/preview/{col}`, `POST /revert` (`200`).
- **MCP (`/mcp`, Streamable HTTP JSON-RPC 2.0)**: `POST /mcp` (JWT via `Authorization: Bearer` or `databuddy_session` cookie; supports `initialize`, `notifications/initialized` `202`, `ping`, `tools/list`, `tools/call`), `DELETE /mcp` (`200`), `GET /mcp` (`405`). Strictly 7 non-destructive tools (`list_datasets`, `profile_dataset`, `column_statistics`, `detect_outliers`, `find_duplicates`, `clean_column`, `revert_column_cleaning`).

## Verification Results

- `cargo fmt --all -- --check`: **PASS**
- `cargo clippy --locked --workspace --all-targets -- -D warnings`: **PASS** (0 warnings)
- `cargo test --locked --workspace -- --test-threads=2`: **PASS** (72/72: `api` 24/24 [7 integration, 4 regression, 13 security] + crates 48/48)
