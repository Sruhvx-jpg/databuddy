# Sprint 4 Handoff — 4C Workspace Views (`/agent`, `/data`, `/statistics`)

- **Scope**: Interactive workspace pages composed strictly from `@databuddy/ui` (`US-2.2`, `US-3.*`, `US-4.*`, `US-5.*`, `US-6.1`, `US-7.2`), Light Mode solid 4-color palette, zero emojis, zero `any`.

## Files Created

- Routes: `apps/web/src/app/(workspace)/{agent/page.tsx,data/page.tsx,statistics/page.tsx}`
- Agent: `apps/web/src/features/agent/AgentWorkspace.tsx` (`@ai-sdk/react` v4 `useChat` + `DefaultChatTransport` -> `/api/agent/chat`, `EmptyState` CTA -> `/data`, `AgentMessageBubble`, `ToolCallChip`, `refreshCredits()` on finish, `402`/0-credit `AlertBanner` + disabled send)
- Data: `apps/web/src/features/data/{schemas.ts,DataWorkspace.tsx}` (`FileDropzone` upload, `Tabs` for S3 & SQL external connectors clearing secrets on submit, `DataTable` + `Modal` delete + `/statistics?datasetId=...` routing)
- Statistics & Cleaning: `apps/web/src/features/statistics/{StatisticsWorkspace.tsx,CleaningDrawer.tsx}` (`Suspense`-wrapped `useSearchParams`, 4 `StatMetricCard` overview, schema `DataTable`, column stats + `SolidBarChart`, `CorrelationMatrix`, 10-transform `Drawer` + `DiffPreviewTable` + Revert, opt-in Parquet export + SHA-256 `Toast`)
- Tests: `apps/web/tests/workspace-views.test.tsx` (6 tests across `/agent`, `/data`, `/statistics`)

## Orchestrator Note

- `.gitignore:21` currently has unanchored `data/`, which hides `apps/web/src/app/(workspace)/data/` and `apps/web/src/features/data/` from `git status` and default Prettier scans; anchor it to `/data/` before committing (explicit Prettier `--ignore-path /dev/null` and ESLint checks both PASS on those 3 files).

## Verification Results

- `pnpm --filter @databuddy/web typecheck`: **PASS** (0 errors)
- `pnpm --filter @databuddy/web build`: **PASS** (Next.js 16.5.3 Turbopack, 8/8 routes built, `MAP_FILES_IN_STATIC=0`)
- `pnpm exec eslint --max-warnings=0 apps/web && pnpm exec prettier --check apps/web`: **PASS** (0 errors, 0 warnings)
- `pnpm --filter @databuddy/web test`: **PASS** (2 test files, 17/17 tests passed: 11 shell/auth + 6 workspace views)
