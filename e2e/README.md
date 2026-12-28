# @databuddy/e2e

`@databuddy/e2e` runs Playwright end-to-end (browser-to-server) tests against the built Databuddy API, mock agent service, and Next.js web server. The global setup script (`helpers/global-setup.ts`) starts all three processes with an isolated temporary SQLite database.

## Suites and Helpers

- `helpers/global-setup.ts`: Starts `target/debug/api` (or `E2E_API_BIN`), `apps/agent/dist/index.js`, and `apps/web` on ports `8080`, `8081`, and `3000`. Supports `E2E_STORAGE_BACKEND=local` (default) and `E2E_STORAGE_BACKEND=s3` (Docker MinIO).
- `helpers/env.ts`: Reads `E2E_API_PORT`, `E2E_AGENT_PORT`, `E2E_WEB_PORT`, `E2E_STORAGE_BACKEND`, and `E2E_S3_*` environment variables and defines test secrets.
- `helpers/minio.ts`: Zero-dependency Node `node:crypto` AWS SigV4 client for verifying MinIO bucket health, object listings, SHA-256 digests, and cleanup.
- `specs/auth-and-onboarding.spec.ts`: Verifies unauthenticated redirects, signup, sidebar navigation, logout, and login.
- `specs/data-stats-cleaning.spec.ts`: Verifies CSV upload, statistics inspection, trim clean-up with diff preview, Parquet export, and raw revert.
- `specs/column-versioning.spec.ts`: Verifies immutable column version history, historical diff preview, single-column restore, row-filter revert conflict handling, and Dataset Commit Log time-travel restore.
- `specs/minio-s3-storage.spec.ts`: Verifies real MinIO `STORAGE_BACKEND=s3` object persistence, bit-for-bit SHA-256 immutability of base and historical sidecars, external S3 bucket connections via UI, and full object cleanup on dataset deletion.
- `specs/agent-mcp-credits.spec.ts`: Verifies SQLite chat session persistence, Model Context Protocol (tool interface for AI agents) streams, credit deductions, and 402 credit blocks.

## Usage

Build the Rust API binary (`target/debug/api`), `apps/agent`, and `apps/web` before you start the suite.

```bash
pnpm --filter @databuddy/e2e exec playwright test specs/auth-and-onboarding.spec.ts
```

## Verification

Run the typecheck and full browser suite from the repository root.

```bash
pnpm --filter @databuddy/e2e typecheck
pnpm --filter @databuddy/e2e test:e2e

# Run full E2E suite against real Docker MinIO (STORAGE_BACKEND=s3)
docker compose -f docker-compose.dev.yml up -d minio minio-init
pnpm e2e:minio
```
