# Handoff: Sessions S3 (`apps/web` + E2E Specs)

## Files Created / Modified / Deleted

- Modified: `apps/web/src/lib/api-client.ts` (added typed `listSessions`, `createSession`, `getSession`, `updateSession`, `deleteSession`, `appendSessionMessage`)
- Modified: `apps/web/src/features/workspace/WorkspaceProvider.tsx`, `apps/web/src/features/workspace/WorkspaceShell.tsx` (session state, `Ctrl/Cmd+K` filter ref, `SidebarNav` session list/create/delete wiring)
- Created: `apps/web/src/features/agent/{starter-prompts.ts,EmptySessionView.tsx,ToolExecutionRail.tsx,AgentMessageStream.tsx}`
- Modified: `apps/web/src/features/agent/AgentWorkspace.tsx` (desktop 56px session bar, 2x2 starter cards + `"Add / Connect Data"` CTA, SQLite hydration + live streaming persistence, expandable tool JSON rail, docked composer, `402` zero-credit guard)
- Deleted: `apps/web/src/app/test/page.tsx`, `apps/web/src/features/agent-preview/**`
- Modified: `apps/web/tests/auth-and-shell.test.tsx`, `apps/web/tests/workspace-views.test.tsx`, `e2e/specs/auth-and-onboarding.spec.ts`, `e2e/specs/agent-mcp-credits.spec.ts`

## Key Wiring Notes

- Uses `HttpOnly` cookie auth (`credentials: "include"`), strict Light Mode 4-color solid palette, zero gradients/emojis/`any`.
- Auto-creates a SQLite session on first prompt, persists user message (`autoTitle: true`) + assistant text/toolCalls on finish, and updates sidebar + `CreditBalancePill` live.
- `e2e/specs/agent-mcp-credits.spec.ts` covers session creation, reload hydration, expandable `column_statistics` JSON, `+ New chat` + delete, credit deduction (`100 -> 98`), and `402` lockout.

## Verification Results (`unset NODE_COMPILE_CACHE`)

- `pnpm --filter @databuddy/web typecheck && pnpm --filter @databuddy/e2e typecheck`: PASS
- `pnpm exec eslint --max-warnings=0 apps/web e2e && pnpm exec prettier --check apps/web e2e`: PASS
- `pnpm --filter @databuddy/web build`: PASS (8/8 static pages, `/test` removed)
- `pnpm --filter @databuddy/web test`: PASS (2 test files, 18/18 tests passed)
