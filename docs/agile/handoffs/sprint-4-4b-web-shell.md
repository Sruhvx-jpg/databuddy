# Sprint 4 Handoff — 4B Web Foundation, Auth & 3-Tab Shell

- **Scope**: `apps/web` Next.js 16 foundation, HttpOnly cookie auth screens (US-1.1, US-1.2), typed API client, middleware, and 3-tab workspace shell (US-2.1, US-7.1).

## Created Files

- Config & tests: `apps/web/{next.config.ts,postcss.config.mjs,tsconfig.json,vitest.config.mjs}`, `apps/web/tests/{setup.ts,auth-and-shell.test.tsx}`
- Core & routing: `apps/web/src/middleware.ts`, `apps/web/src/lib/api-client.ts`, `apps/web/src/app/{layout.tsx,globals.css,page.tsx}`
- Auth: `apps/web/src/app/(auth)/{layout.tsx,login/page.tsx,signup/page.tsx}`, `apps/web/src/features/auth/{schemas.ts,LoginForm.tsx,SignupForm.tsx}`
- Workspace shell: `apps/web/src/app/(workspace)/layout.tsx`, `apps/web/src/features/workspace/{WorkspaceProvider.tsx,WorkspaceShell.tsx}`

## Exports for Subagent 4C

- `@/lib/api-client`: `ApiClientError`, `isApiClientError`, `apiClient` + named functions:
  - Auth & Credits: `signup`, `login`, `getMe`, `logout`, `getCreditBalance`, `getCreditLedger`
  - Data: `uploadDataset`, `connectS3`, `connectSql`, `listDatasets`, `getDataset`, `listConnections`, `deleteDataset`, `exportDataset`, `getExportDownloadUrl`
  - Statistics & Cleaning: `getDatasetProfile`, `getColumnStatistics`, `getCorrelationMatrix`, `getOutliers`, `getDuplicates`, `applyCleaning`, `listSidecars`, `getCleaningPreview`, `revertCleaning`
- `@/features/workspace/WorkspaceProvider`: `WorkspaceProvider`, `useWorkspace()` -> `{ user, creditsBalance, loading, loggingOut, error, refreshCredits, setCreditsBalance, logout }`

## Verification Results

- `pnpm --filter @databuddy/web typecheck`: **PASS** (0 errors)
- `pnpm exec eslint apps/web && pnpm exec prettier --check apps/web docs/agile/handoffs/sprint-4-4b-web-shell.md`: **PASS** (0 errors, 0 warnings; full `pnpm lint` currently reports unrelated WIP errors in `apps/agent` owned by 4A)
- `pnpm --filter @databuddy/web test`: **PASS** (1 test file, 11/11 tests passed: Signup, Login, WorkspaceLayout, Middleware)
