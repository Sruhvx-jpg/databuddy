# Databuddy Agile Backlog & Sprint Tracker

Single-writer master backlog owned strictly by the Tech Lead / Sprint Orchestrator.

## Sprint Status Overview

| Sprint   | Goal                                                                               | User Stories                                   | Status      | Verified Commit |
| -------- | ---------------------------------------------------------------------------------- | ---------------------------------------------- | ----------- | --------------- |
| Sprint 0 | Workspace Bootstrap, Contracts, Figma Design System, Local Dev, Husky & Modular CI | Bootstrap                                      | DONE        | `d06c584`       |
| Sprint 1 | Telemetry, Hardened Auth, Credits Foundation & Reusable UI Primitives              | US-1.1, US-1.2, US-7.1                         | DONE        | `312dda9`       |
| Sprint 2 | Secure Data Ingestion, SSRF-Safe Connections & Parquet Storage                     | US-3.1, US-3.2, US-3.3, US-3.4                 | DONE        | `2c13baf`       |
| Sprint 3 | Bounded DataFusion Statistics, Sidecar Cleaning & Hardened MCP Server              | US-4.1, US-4.2, US-5.1, US-5.2, US-5.3, US-6.1 | IN_PROGRESS | pending         |
| Sprint 4 | Vercel AI SDK Agent Runtime & Next.js Frontend                                     | US-2.1, US-2.2, US-4._, US-5._, US-6.1, US-7.2 | PENDING     | -               |
| Sprint 5 | End-to-End Verification, Security Penetration & Coverage Audit                     | All v1 Stories                                 | PENDING     | -               |

## Completed Sprints

- **Sprint 0** (`d06c584`, `67ccfb8`): Workspace bootstrap, `@databuddy/contracts`, Figma Design System (`I0pumVKkJMeOJ5Oh7OkWsE`), `.husky/*`, 8 modular CI workflows.
- **Sprint 1** (`6110677`, `211531c`, `312dda9`): `db-config`, `db-telemetry`, `db-http`, `db-crypto`, `db-db`, `apps/api` (`/health`, `/auth/*`, `/credits/*`), `@databuddy/logger`, `@databuddy/ui` tokens & 14 primitives.
- **Sprint 2** (`33c2a86`, `3a64e00`, `2c13baf`): `@databuddy/ui` 10 composites, `crates/db-storage` (`object_store`, CSV->Parquet `__row_id`, 1-col sidecars, opt-in merge), `apps/api` `/api/v1/data` upload/connect/list/delete/export + SSRF/IDOR/path-traversal tests.

## Active Sprint 3 Plan

- [ ] **Subagent 3A**: `crates/db-stats` (DataFusion 56.0 bounded `RuntimeEnv`, DataFrame-only stats & cleaning, zero raw SQL, sidecar overlay, external Parquet fallback).
- [ ] **Subagent 3B**: `crates/db-mcp` (Streamable HTTP MCP server, 7 non-destructive flat-schema tools, per-call JWT + ownership) + `apps/api` `/api/v1/statistics`, `/api/v1/cleaning`, `/mcp` mount + tests.
