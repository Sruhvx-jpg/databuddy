# Databuddy Agile Backlog & Sprint Tracker

Single-writer master backlog owned strictly by the Tech Lead / Sprint Orchestrator.

## Sprint Status Overview

| Sprint     | Goal                                                                               | User Stories                                   | Status | Verified Commit |
| ---------- | ---------------------------------------------------------------------------------- | ---------------------------------------------- | ------ | --------------- |
| Sprint 0   | Workspace Bootstrap, Contracts, Figma Design System, Local Dev, Husky & Modular CI | Bootstrap                                      | DONE   | `d06c584`       |
| Sprint 1   | Telemetry, Hardened Auth, Credits Foundation & Reusable UI Primitives              | US-1.1, US-1.2, US-7.1                         | DONE   | `312dda9`       |
| Sprint 2   | Secure Data Ingestion, SSRF-Safe Connections & Parquet Storage                     | US-3.1, US-3.2, US-3.3, US-3.4                 | DONE   | `2c13baf`       |
| Sprint 3   | Bounded DataFusion Statistics, Sidecar Cleaning & Hardened MCP Server              | US-4.1, US-4.2, US-5.1, US-5.2, US-5.3, US-6.1 | DONE   | `fde8f3b`       |
| Sprint 4   | Vercel AI SDK Agent Runtime & Next.js Frontend                                     | US-2.1, US-2.2, US-4._, US-5._, US-6.1, US-7.2 | DONE   | `6db6868`       |
| Sprint 5   | End-to-End Verification, Security Penetration & Coverage Audit                     | All v1 Stories                                 | DONE   | `f377241`       |
| Post-v1    | Persistent SQLite Chat Sessions & Claude-Style Desktop Agent UX                    | Persistent multi-session Agent + Sidebar Chats | DONE   | `f2d2c24`       |
| Modular    | Rename `db-http` -> `db-res-err-msg`, Split `db-stats`, Add All Crate/Pkg READMEs  | Crate Modularity & STE100 Documentation        | DONE   | `1411b9f`       |
| Versioning | Delta-Style Dataset Commit Log & Column Versioning (Maker/Breaker Hardened)        | Column Versioning, Time-Travel & Audit Trail   | DONE   | pending-commit  |

## Completed Milestones

- **Sprint 0** (`d06c584`, `67ccfb8`): Workspace bootstrap, `@databuddy/contracts`, Figma Design System (`I0pumVKkJMeOJ5Oh7OkWsE`), `.husky/*`, 8 modular CI workflows.
- **Sprint 1** (`6110677`, `211531c`, `312dda9`): `db-config`, `db-telemetry`, `db-http` (later renamed `db-res-err-msg`), `db-crypto`, `db-db`, `apps/api` (`/health`, `/auth/*`, `/credits/*`), `@databuddy/logger`, `@databuddy/ui` tokens & 14 primitives.
- **Sprint 2** (`33c2a86`, `3a64e00`, `2c13baf`): `@databuddy/ui` 10 composites, `crates/db-storage`, `apps/api` `/api/v1/data` upload/connect/list/delete/export + SSRF/IDOR/path-traversal tests.
- **Sprint 3** (`a5ad281`, `fde8f3b`): `crates/db-stats` (DataFusion 56.0 bounded stats & cleaning), `crates/db-mcp` (Streamable HTTP MCP server), `apps/api` `/api/v1/statistics`, `/api/v1/cleaning`, `/mcp` + 72/72 Rust tests.
- **Sprint 4** (`5fb4e66`, `6db6868`): `apps/agent` (Vercel AI SDK v7 + `@ai-sdk/mcp` + idempotent credit metering + prompt-injection defense), `apps/web` (Next.js 16 rewrites, HttpOnly cookie middleware, Auth, 3-Tab Shell, `/agent`, `/data`, `/statistics` + Cleaning Drawer composed strictly from `@databuddy/ui`).
- **Sprint 5** (`f377241`): Live full-stack Playwright E2E (`e2e/`, 3/3 specs PASS), Rust `crates/*` coverage **81.3%** (`>= 80%` CI gate active), full security audit (0 Rust CVEs, 0 npm CVEs, `#![forbid(unsafe_code)]`, 0 sourcemaps, `publint` + `attw` green), Next.js `proxyTimeout: 180_000` for local Ollama turns.
- **Post-v1 Persistent Chat Sessions & Agent UX v2** (`f2d2c24`): SQLite `0002_chat_sessions.sql` (`chat_sessions`, `chat_messages`), tenant-scoped `/api/v1/sessions` CRUD + message persistence & auto-titling, `@databuddy/contracts` session DTOs, upgraded `@databuddy/ui` `SidebarNav`, live `/agent` SQLite session hydration & expandable tool JSON rail.
- **Workspace Modularization & Crate Documentation** (`de30efe..1411b9f`): Renamed `db-http` -> `db-res-err-msg`; split `crates/db-stats` into `db-dataset`, `db-data-ops`, and pure `db-stats`; added ASD-STE100 `README.md` to all 10 `crates/*`, 3 `packages/*`, and `e2e/` sequentially.
- **Delta-Style Dataset Commit Log & Column Versioning** (`81e6c70`, `93c31b6`, `695936b`, `3b688be`, `5272a02`, `e2e` commit): SQLite `0003_dataset_commit_log.sql` (`datasets.head_commit_version`, `dataset_commits`, `dataset_commit_columns`, immutable per-column versions & lineage), atomic `BEGIN IMMEDIATE` commits/restores with row-filter dependency guards, `db-mcp` + `/api/v1/cleaning` (`history`, `restore-column`, `restore-commit`, `preview?version=N`), `@databuddy/contracts` DTOs, `/statistics` Column Version History drawer + Dataset Commit Log UI, hardened via adversarial Maker/Breaker loop (13 bugs caught & fixed), 113 Rust + 66 Vitest + 4 Playwright E2E PASS.
