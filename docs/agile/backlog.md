# Databuddy Agile Backlog & Sprint Tracker

Single-writer master backlog owned strictly by the Tech Lead / Sprint Orchestrator.

## Sprint Status Overview

| Sprint   | Goal                                                                               | User Stories                                   | Status      | Verified Commit |
| -------- | ---------------------------------------------------------------------------------- | ---------------------------------------------- | ----------- | --------------- |
| Sprint 0 | Workspace Bootstrap, Contracts, Figma Design System, Local Dev, Husky & Modular CI | Bootstrap                                      | DONE        | `d06c584`       |
| Sprint 1 | Telemetry, Hardened Auth, Credits Foundation & Reusable UI Primitives              | US-1.1, US-1.2, US-7.1                         | DONE        | `312dda9`       |
| Sprint 2 | Secure Data Ingestion, SSRF-Safe Connections & Parquet Storage                     | US-3.1, US-3.2, US-3.3, US-3.4                 | DONE        | `2c13baf`       |
| Sprint 3 | Bounded DataFusion Statistics, Sidecar Cleaning & Hardened MCP Server              | US-4.1, US-4.2, US-5.1, US-5.2, US-5.3, US-6.1 | DONE        | `fde8f3b`       |
| Sprint 4 | Vercel AI SDK Agent Runtime & Next.js Frontend                                     | US-2.1, US-2.2, US-4._, US-5._, US-6.1, US-7.2 | DONE        | pending         |
| Sprint 5 | End-to-End Verification, Security Penetration & Coverage Audit                     | All v1 Stories                                 | IN_PROGRESS | pending         |

## Completed Sprints

- **Sprint 0** (`d06c584`, `67ccfb8`): Workspace bootstrap, `@databuddy/contracts`, Figma Design System (`I0pumVKkJMeOJ5Oh7OkWsE`), `.husky/*`, 8 modular CI workflows.
- **Sprint 1** (`6110677`, `211531c`, `312dda9`): `db-config`, `db-telemetry`, `db-http`, `db-crypto`, `db-db`, `apps/api` (`/health`, `/auth/*`, `/credits/*`), `@databuddy/logger`, `@databuddy/ui` tokens & 14 primitives.
- **Sprint 2** (`33c2a86`, `3a64e00`, `2c13baf`): `@databuddy/ui` 10 composites, `crates/db-storage`, `apps/api` `/api/v1/data` upload/connect/list/delete/export + SSRF/IDOR/path-traversal tests.
- **Sprint 3** (`a5ad281`, `fde8f3b`): `crates/db-stats` (DataFusion 56.0 bounded stats & cleaning), `crates/db-mcp` (Streamable HTTP MCP server), `apps/api` `/api/v1/statistics`, `/api/v1/cleaning`, `/mcp` + 72/72 Rust tests.
- **Sprint 4** (`5fb4e66`, Sprint 4C commit): `apps/agent` (Vercel AI SDK v7 + `@ai-sdk/mcp` + idempotent credit metering + prompt-injection defense), `apps/web` (Next.js 16 rewrites, HttpOnly cookie middleware, Auth, 3-Tab Shell, `/agent`, `/data`, `/statistics` + Cleaning Drawer composed strictly from `@databuddy/ui`).

## Active Sprint 5 Plan

- [ ] **Subagent 5A**: `e2e/` Playwright full-stack suite against live `api` + `agent` (`AGENT_MODE=mock`) + `web` covering auth/onboarding, CSV upload/stats/sidecar cleaning/export, and Agent MCP chat + credit deduction + `402` zero-credit block.
- [ ] **Subagent 5B**: Full security & coverage audit (`cargo-llvm-cov >= 80%` on `crates/*`, Vitest coverage gate, `cargo audit`, `cargo deny`, `pnpm audit`, `publint`/`attw`, raise CI coverage threshold to `80`).
