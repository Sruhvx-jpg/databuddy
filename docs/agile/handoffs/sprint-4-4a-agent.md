# Sprint 4 Handoff — 4A Vercel AI SDK Agent Service (`apps/agent`)

## Files Created

- `apps/agent/{tsconfig.json,tsconfig.typecheck.json,vitest.config.mjs}`
- `apps/agent/src/{config.ts,index.ts}`
- `apps/agent/src/providers/model.ts` (provider-agnostic `ollama` | `openai-compatible` | `google` | `AGENT_MODE=mock` executing live MCP tools)
- `apps/agent/src/mcp/client.ts` (`@ai-sdk/mcp` Streamable HTTP client with strict `MCP_TOOL_NAMES` allow-list)
- `apps/agent/src/credits/meter.ts` (session verify + idempotent reserve/settle/refund via `X-Internal-Service-Secret`)
- `apps/agent/src/routes/chat.ts` (`streamText`, `stepCountIs(maxSteps)`, `maxOutputTokens`, UI message stream response, `onEnd` settlement, failure/abort refund, prompt-injection system prompt)
- `apps/agent/tests/agent.test.ts` (7 Vitest unit + HTTP integration + prompt-injection tests)

## Chat Endpoint Contract for Subagent 4C (`apps/web`)

- `GET /api/agent/health` -> `200 { success: true, status: 200, data: { status: "ok", service: "databuddy-agent", mode } }`
- `POST /api/agent/chat` (same-origin via Next.js rewrite; sends `credentials: "include"` cookie):
  - Request body: `{ datasetId?: string | null, messages: UIMessage[] }` (compatible with `@ai-sdk/react` `useChat` + `DefaultChatTransport({ api: "/api/agent/chat", body: { datasetId } })`)
  - Responses: `200` AI SDK UI message SSE stream (`x-vercel-ai-ui-message-stream: v1`, `x-request-id`), `401` JSON envelope on unauth, `402` `{ success: false, status: 402, code: "INSUFFICIENT_CREDITS", message }` when credits exhausted.

## Verification Results

- `pnpm --filter @databuddy/agent build && typecheck`: **PASS**
- `pnpm exec eslint --max-warnings=0 apps/agent && prettier --check apps/agent`: **PASS**
- `pnpm --filter @databuddy/agent test`: **PASS** (7/7 tests)
