# Handoff: S1 Rust Persistent Chat Sessions & `/api/v1/sessions`

## Owned Files Created / Modified

- `crates/db-db/migrations/0002_chat_sessions.sql` (new `chat_sessions`, `chat_messages`, indexes, `ON DELETE CASCADE` / `SET NULL`)
- `crates/db-db/src/sessions.rs` (new `ChatSessionRecord`, `ChatMessageRecord`, tenant-scoped `Database` CRUD + message methods)
- `crates/db-db/src/lib.rs` (exported session records + added DB CRUD/cascade/IDOR unit test)
- `apps/api/src/routes/sessions.rs` (new `/api/v1/sessions` handlers, origin checks, camelCase DTOs)
- `apps/api/src/routes/mod.rs` (mounted `sessions::configure` under `/api/v1`)
- `apps/api/tests/integration/mod.rs` (added full CRUD, auto-title, dataset linking, cascade test)
- `apps/api/tests/security/mod.rs` (added 401, origin 403, and cross-tenant 404 IDOR test)

## Exact REST & DTO Contracts for S3 (`ApiResponse<T>` envelope `{ success, status, data }`)

- `ChatToolCallDto`: `{ toolName, status, summary?, outputJson? }`
- `ChatSessionSummaryDto`: `{ id, userId, datasetId, datasetName, title, messageCount, createdAt, updatedAt }`
- `ChatMessageDto`: `{ id, sessionId, role, content, toolCalls: ChatToolCallDto[], creditsUsed, createdAt }`
- `GET /api/v1/sessions` -> `200 { sessions: ChatSessionSummaryDto[] }`
- `POST /api/v1/sessions` (origin) `{ title?, datasetId? }` -> `201 ChatSessionSummaryDto` (default `"New Chat"`, max 120 chars)
- `GET /api/v1/sessions/{id}` -> `200 { session: ChatSessionSummaryDto, messages: ChatMessageDto[] }` (`404` if not owned)
- `PATCH /api/v1/sessions/{id}` (origin) `{ title?, datasetId?: uuid | null }` -> `200 ChatSessionSummaryDto` (omit `datasetId` keeps link; `null` clears)
- `DELETE /api/v1/sessions/{id}` (origin) -> `200 { deleted: true, sessionId }` (`404` if not owned)
- `POST /api/v1/sessions/{id}/messages` (origin) `{ role, content, toolCalls?, creditsUsed?, autoTitle? }` -> `201 { message, session }` (auto-titles `"New Chat"` on user msg to <=60 chars)

## Verification Results

- `cargo fmt --all -- --check`: PASS
- `cargo clippy --locked --workspace --all-targets -- -D warnings`: PASS (0 warnings)
- `cargo test --locked --workspace -- --test-threads=2`: PASS (75 passed, 0 failed)
