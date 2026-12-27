# Databuddy Resume Pointer (Quota-Proof Master State)

Single-writer checkpoint owned strictly by the Tech Lead / Sprint Orchestrator.

- **Repo Root**: `/home/dron/Documents/programming/databuddy`
- **GitHub Remote**: `https://github.com/Sruhvx-jpg/databuddy` (public)
- **Current State**: v1 Complete + Persistent SQLite Chat Sessions & Upgraded Claude-Style Desktop Agent UX
- **Figma Design System**: `https://www.figma.com/design/I0pumVKkJMeOJ5Oh7OkWsE` (`fileKey: I0pumVKkJMeOJ5Oh7OkWsE`)

## Latest Verified Totals

- **Rust Workspace (`apps/api` + 8 `crates/*`)**: 75/75 tests PASS (49 unit + 8 integration + 4 regression + 14 security), `crates/*` line coverage `>= 80%`, 0 clippy warnings, 0 `cargo audit` CVEs, `#![forbid(unsafe_code)]`.
- **TypeScript Workspace (`packages/*`, `apps/agent`, `apps/web`)**: 60/60 Vitest tests PASS (`contracts` 4, `logger` 3, `ui` 28, `agent` 7, `web` 18), Next.js 16 production build (0 `.map` sourcemaps), 0 ESLint errors/warnings, `publint` + `attw` PASS, 0 `pnpm audit` CVEs.
- **Full-Stack Playwright E2E (`e2e/`)**: 3/3 specs PASS against live Rust `api` + Node `agent` (`AGENT_MODE=mock`) + Next.js `web`, covering sidebar order (`Upload / Connect` -> `Statistics` -> `Agent` + nested scrollable Chats list), SQLite session persistence across page reloads, new/delete sessions, sidecar cleaning, MCP stats, and `402` credit lockout.
