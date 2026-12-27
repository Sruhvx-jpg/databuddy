# Agent UX v2 — `/test` Desktop Preview Handoff

- **Route**: `http://localhost:3000/test` (client-side cosmetic preview, zero backend/auth calls)
- **Guardrails**: Desktop-web first (`1440px+`), Light Mode only, solid 4-color palette (`#fbf7ee`/`#fcf9f2`/`#134e4a`/`#115e59`/`#0f766e`/`#ea580c`/`#d97706`), zero gradients, zero emojis (`lucide-react` only), strict TS (`zero any`).

## Created Files

- `apps/web/src/app/test/page.tsx` — App Router entry rendering `AgentPreviewWorkbench`.
- `apps/web/src/features/agent-preview/AgentPreviewWorkbench.tsx` — `240px` `SidebarNav` (`96` live credits, `dron`, 3 tabs), `56px` Top Session Control Bar (`SessionsDropdown`, `+ New Chat`, Dataset `Select`, `Open Statistics`), scrollable main canvas, sticky `840px` desktop composer (`Enter` send, `Shift+Enter` newline, `350ms` `"Running MCP tools..."` turn cycle, `-2` credits/turn).
- `apps/web/src/features/agent-preview/SessionsDropdown.tsx` — `360px` popover (`4px 4px 0 #0f766e` offset shadow), `Ctrl/Cmd+K` toggle, `Esc` & outside-click close, live filter input, Sharp Orange `+ New Session`, active `3px` orange bar, delete (`Trash2`) actions.
- `apps/web/src/features/agent-preview/MessageStream.tsx` — Editorial chat stream with 3-col `StatMetricCard` KPI strip, grounded bullets, inline `DiffPreviewTable`, and clickable follow-up chips.
- `apps/web/src/features/agent-preview/ToolExecutionRail.tsx` — Collapsible `ToolCallChip` rail with Gold `#d97706` verified dot and expandable JSON output inspector.
- `apps/web/src/features/agent-preview/EmptySessionView.tsx` — Centered `680px` empty session view with 2×2 starter prompt cards and Sharp Orange `"Add / Connect Data"` (`/data`) CTA.
- `apps/web/src/features/agent-preview/mock-data.ts` — 4 datasets (`titanic.csv`, `bananas_q4.csv`, `penguins.csv`, `messy_orders.csv`), 4 pre-populated sessions (`Titanic Fare Outliers`, `Q4 Banana Inventory Audit`, `Penguin Beak Geometry`, `Messy Orders Cleanup`), and deterministic cosmetic reply generator.
- `apps/web/src/features/agent-preview/types.ts` — Strict readonly domain types.

## Verification Results (`unset NODE_COMPILE_CACHE`)

- `pnpm --filter @databuddy/web typecheck` — **PASS** (`tsc --noEmit`, exit 0)
- `pnpm exec eslint --max-warnings=0 apps/web && pnpm exec prettier --check apps/web` — **PASS** (0 warnings, all files formatted)
- `pnpm --filter @databuddy/web build` — **PASS** (`next build` prerendered `/test` static route cleanly)
- `pnpm --filter @databuddy/web test` — **PASS** (2 test files, 17/17 tests passed)
