# Databuddy Agile Backlog & Sprint Tracker

Single-writer master backlog owned strictly by the Tech Lead / Sprint Orchestrator.

## Sprint Status Overview

| Sprint   | Goal                                                                               | User Stories                                   | Status                  | Verified Commit |
| -------- | ---------------------------------------------------------------------------------- | ---------------------------------------------- | ----------------------- | --------------- |
| Sprint 0 | Workspace Bootstrap, Contracts, Figma Design System, Local Dev, Husky & Modular CI | Bootstrap                                      | IN_PROGRESS (verifying) | pending         |
| Sprint 1 | Telemetry, Hardened Auth, Credits Foundation & Reusable UI Primitives              | US-1.1, US-1.2, US-7.1                         | PENDING                 | -               |
| Sprint 2 | Secure Data Ingestion, SSRF-Safe Connections & Parquet Storage                     | US-3.1, US-3.2, US-3.3, US-3.4                 | PENDING                 | -               |
| Sprint 3 | Bounded DataFusion Statistics, Sidecar Cleaning & Hardened MCP Server              | US-4.1, US-4.2, US-5.1, US-5.2, US-5.3, US-6.1 | PENDING                 | -               |
| Sprint 4 | Vercel AI SDK Agent Runtime & Next.js Frontend                                     | US-2.1, US-2.2, US-4._, US-5._, US-6.1, US-7.2 | PENDING                 | -               |
| Sprint 5 | End-to-End Verification, Security Penetration & Coverage Audit                     | All v1 Stories                                 | PENDING                 | -               |

## Sprint 0 Breakdown

- [x] **Orchestrator — Workspace & Contracts Bootstrap**: Root `Cargo.toml` (workspace lints `unsafe_code = "forbid"`, clippy deny rules) + 8 crates (`db-config`, `db-telemetry`, `db-http`, `db-crypto`, `db-db`, `db-storage`, `db-stats`, `db-mcp`) + `apps/api`; `pnpm-workspace.yaml`, `tsconfig.base.json`, `@databuddy/contracts`, `.env.example`, `docker-compose.dev.yml`.
- [x] **Subagent 0A — Figma Design System**: `Databuddy Design System` (`fileKey: I0pumVKkJMeOJ5Oh7OkWsE`), Light Mode 4-color solid palette tokens, 13 primitives, 10 composites, 6 desktop screens. Handoff: `docs/agile/handoffs/sprint-0-0a-figma.md`.
- [x] **Subagent 0B — Husky, Security & Modular CI**: `.npmrc`, `deny.toml`, `eslint.config.mjs`, `.prettierrc.json`, `commitlint.config.mjs`, `.lintstagedrc.mjs`, `.husky/{pre-commit,commit-msg,pre-push}`, and all 8 `.github/workflows/` files (`ci.yml` + 7 reusable `_*.yml`). Handoff: `docs/agile/handoffs/sprint-0-0b-ci-security.md`.

## Upcoming Sprint 1 Subagent Plan (Wait for User `continue`)

- **Subagent 1A**: `crates/db-config` + `crates/db-telemetry` + `crates/db-http` (`ApiError` incl. `402 INSUFFICIENT_CREDITS`, `ApiResponse<T>`).
- **Subagent 1B**: `crates/db-crypto` (Argon2id, AES-256-GCM + AAD + `zeroize`, JWT, constant-time verify, SHA-256, SSRF validator) + `crates/db-db` (SQLite WAL + `foreign_keys = ON` + `busy_timeout = 5000`, migrations, idempotent `credit_ledger`, hash-chained `audit_logs`).
- **Subagent 1C**: `apps/api` thin `main.rs`, graceful shutdown, security headers, CORS, rate limiter, `auth_guard`, `internal_guard`, `/api/v1/health`, `/api/v1/auth`, `/api/v1/credits` + integration/security tests.
- **Subagent 1D**: `packages/logger` (`pino` + redact + `X-Request-Id`) + `packages/ui` tokens & 13 atomic primitives synced 1:1 with Figma (`fileKey: I0pumVKkJMeOJ5Oh7OkWsE`) + Vitest/RTL + `publint`/`attw`.
