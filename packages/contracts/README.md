# @databuddy/contracts

`@databuddy/contracts` defines shared TypeScript types, HTTP constants, and credit helpers for all Databuddy services. It keeps request payloads, response envelopes (standardized JSON wrappers), and error codes identical across packages.

## Modules

- `auth`: Exports `SignupRequest`, `LoginRequest`, `AuthUser`, and `AuthSessionResponse`.
- `cleaning`: Exports `CleanColumnRequest`, `CleaningSidecarSummary`, `CleaningPreviewResponse`, `RevertCleaningRequest`, `CleaningTransformKind`, `DatasetCommitAction`, `DatasetCommitColumnEntry`, `DatasetCommitRecord`, `DatasetHistoryResponse`, `RestoreColumnRequest`, `RestoreColumnResponse`, `RestoreCommitRequest`, and `RestoreCommitResponse`.
- `credits`: Exports `STARTER_AI_CREDITS`, `calculateCreditsUsed`, and credit ledger types (`CreditBalance`, `CreditReserveRequest`, `CreditSettleRequest`, `CreditRefundRequest`).
- `data`: Exports `DatasetSummary`, `ConnectS3Request`, `ConnectSqlRequest`, `DataConnectionSummary`, and `ExportDatasetResponse`.
- `http`: Exports `ERROR_STATUS_MAP`, `ApiEnvelope`, `HealthStatus`, `REQUEST_ID_HEADER`, and `INTERNAL_SERVICE_SECRET_HEADER`.
- `mcp`: Exports `MCP_TOOL_NAMES`, `McpToolName`, `AgentChatMessage`, and `AgentChatRequest` for Model Context Protocol (tool interface for AI agents) calls.
- `sessions`: Exports `ChatSessionSummary`, `ChatSessionDetail`, `ChatMessageRecord`, and `ChatToolCallRecord`.
- `stats`: Exports `DatasetProfile`, `ColumnStatistics`, `CorrelationMatrix`, and `OutlierSummary`.

## Usage

Import types and helpers from the root package entry point.

```ts
import {
  ERROR_STATUS_MAP,
  calculateCreditsUsed,
  type ApiEnvelope,
  type HealthStatus,
} from "@databuddy/contracts";

const credits = calculateCreditsUsed(1200, 400);
const status: number = ERROR_STATUS_MAP.INSUFFICIENT_CREDITS;
const envelope: ApiEnvelope<HealthStatus> = {
  success: true,
  status: 200,
  data: { status: "ok", service: "api", version: "0.1.0" },
};
```

## Verification

Run the package checks from the repository root.

```bash
pnpm --filter @databuddy/contracts typecheck
pnpm --filter @databuddy/contracts test
pnpm --filter @databuddy/contracts build
```
