# Sprint 5 Handoff — 5B Security & Coverage Audit

## Coverage Results

- **Rust `crates/*` line coverage (`cargo-llvm-cov` LCOV)**: **81.3%** (`5184 / 6375` >= `80%` gate enforced in `ci.yml` + `_rust-test-coverage.yml`):
  - `db-http` 99.4%, `db-db` 94.2%, `db-telemetry` 92.4%, `db-crypto` 88.6%, `db-config` 82.3%, `db-mcp` 78.8%, `db-stats` 75.2%, `db-storage` 73.5%.
- **TypeScript Vitest coverage (`pnpm test:coverage`)**: **PASS** (57/57 tests across `@databuddy/contracts`, `@databuddy/logger`, `@databuddy/ui`, `@databuddy/agent`, `@databuddy/web`).

## Security Controls Verified

- `#![forbid(unsafe_code)]` verified across every `crates/*/src/lib.rs` and `apps/api/src/{lib,main}.rs`.
- `cargo audit`: **0 vulnerabilities** (479 locked crates); `deny.toml` (`publish = false` on internal crates, `"bzip2-1.0.6"` allowed).
- `pnpm audit --audit-level=moderate`: **0 vulnerabilities**; `.npmrc` (`ignore-scripts=true`, `min-release-age=7`) & `pnpm-workspace.yaml` (`trustPolicy: no-downgrade`, `minimumReleaseAge: 10080`, `blockExoticSubdeps: true`).
- `publint` + `attw --profile esm-only` PASS on `packages/{contracts,logger,ui}`; `apps/web/.next/static/` verified **0 `.map` sourcemaps**.
- Automated security tests PASS (`apps/api/tests/security/`: 13/13 covering cross-tenant IDOR `404`, unauthorized `/credits/{reserve,settle,refund}` `403`, concurrent credit double-spend & duplicate refund idempotency, post-DNS SSRF blocking, AES-256-GCM AAD tampering, path traversal sanitization, `413` upload cap, login `429` brute-force limit, SQLi table-name rejection, untrusted Origin `403`, SHA-256 audit hash-chain tamper detection; `apps/agent/tests/`: prompt-injection containment & `MCP_TOOL_NAMES` allow-list).
- Live full-stack Playwright E2E (`pnpm e2e`): **3/3 PASS** against real Rust `api` + Node `agent` (`AGENT_MODE=mock`) + Next.js `web`.
