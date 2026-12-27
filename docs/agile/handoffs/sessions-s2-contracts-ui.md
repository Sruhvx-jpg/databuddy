# Handoff: Sessions S2 (`@databuddy/contracts` + `@databuddy/ui`)

## Files Modified

- `packages/contracts/src/sessions.ts` (new), `packages/contracts/src/index.ts`, `packages/contracts/tests/contracts.test.ts`
- `packages/ui/src/composites/SidebarNav.tsx`, `packages/ui/src/index.ts`, `packages/ui/tests/composites.test.tsx`

## Exported APIs for S3

- `@databuddy/contracts`:
  - Types: `ChatMessageRole`, `ChatToolCallStatus`, `ChatToolCallRecord`, `ChatSessionSummary`, `ChatMessageRecord`, `ChatSessionDetail`, `ListChatSessionsResponse`, `DeleteChatSessionResponse`, `CreateChatSessionRequest`, `UpdateChatSessionRequest`, `AppendChatMessageRequest`, `AppendChatMessageResponse` (1:1 camelCase parity with `apps/api/src/routes/sessions.rs`).
- `@databuddy/ui`:
  - `SIDEBAR_NAV_ITEMS` order: `Upload / Connect` (`/data`) -> `Statistics` (`/statistics`) -> `Agent` (`/agent`).
  - Type: `SidebarChatSession { readonly id: string; readonly title: string; readonly subtitle?: string | undefined }`.
  - New optional `SidebarNavProps`: `sessions`, `activeSessionId`, `onSelectSession`, `onCreateSession` (renders inline `+` button beside `Agent`), `onDeleteSession` (hover/focus-revealed `Trash2`), `sessionFilterQuery`, `onSessionFilterChange`, `sessionSearchInputRef`. Internal filter state works out-of-the-box when `sessionFilterQuery` is omitted.
  - Strict Light Mode solid 4-color palette (`DATABUDDY_TOKENS`), `3px` Sharp Orange active bar, zero gradients/emojis/dark mode.

## Verification (all passed with `unset NODE_COMPILE_CACHE`)

- `build` + `typecheck` (`@databuddy/contracts`, `@databuddy/ui`): PASS
- `eslint --max-warnings=0` + `prettier --check` (`packages/contracts`, `packages/ui`): PASS
- `vitest`: `@databuddy/contracts` 4/4 PASS, `@databuddy/ui` 28/28 PASS
- `publint` + `attw --profile esm-only` (`@databuddy/contracts`, `@databuddy/ui`): PASS
