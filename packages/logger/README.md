# @databuddy/logger

`@databuddy/logger` wraps `pino` (a JSON logger for Node.js) to emit structured logs with automatic secret redaction (replacement of sensitive values with a fixed string) and request correlation.

## Exports

- `createLogger`: Builds a `Logger` instance for a named service with redaction enabled for `REDACT_PATHS`.
- `withRequestId`: Attaches a `requestId` field to a child logger.
- `extractOrCreateRequestId`: Reads `x-request-id` from `IncomingHeaders` when valid, or generates a UUID (universally unique identifier).
- `REDACT_CENSOR` and `REDACT_PATHS`: Defines the `"[REDACTED]"` mask string and redacted field paths (`authorization`, `cookie`, `password`, `secret`, `apiKey`, `token`, `uri`).
- `CreateLoggerOptions`, `IncomingHeaders`, `Logger`, and `DestinationStream`: Exports TypeScript configuration and stream types.

## Usage

Create a service logger and bind a request identifier before you log request events.

```ts
import {
  createLogger,
  extractOrCreateRequestId,
  withRequestId,
} from "@databuddy/logger";

const baseLogger = createLogger({ service: "agent", level: "info" });
const requestId = extractOrCreateRequestId({ "x-request-id": "req-101" });
const reqLogger = withRequestId(baseLogger, requestId);

reqLogger.info({ route: "/api/agent/health" }, "request complete");
```

## Verification

Run the package checks from the repository root.

```bash
pnpm --filter @databuddy/logger typecheck
pnpm --filter @databuddy/logger test
pnpm --filter @databuddy/logger build
```
