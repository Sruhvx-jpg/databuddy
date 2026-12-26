import {
  createServer,
  type IncomingMessage,
  type Server,
  type ServerResponse,
} from "node:http";
import type { AddressInfo } from "node:net";
import { fileURLToPath } from "node:url";
import { REQUEST_ID_HEADER } from "@databuddy/contracts";
import {
  createLogger,
  extractOrCreateRequestId,
  withRequestId,
  type Logger,
} from "@databuddy/logger";
import { loadConfig, safeConfigSummary, type AgentConfig } from "./config.js";
import {
  createCreditMeterClient,
  type CreditMeterClient,
} from "./credits/meter.js";
import {
  handleChatRequest,
  writeJsonError,
  type ConnectMcpFn,
  type CreateModelFn,
} from "./routes/chat.js";

export interface AgentServerDependencies {
  readonly logger?: Logger | undefined;
  readonly creditMeter?: CreditMeterClient | undefined;
  readonly createModel?: CreateModelFn | undefined;
  readonly connectMcp?: ConnectMcpFn | undefined;
  readonly fetchFn?: typeof fetch | undefined;
}

export interface AgentServerHandle {
  readonly server: Server;
  readonly logger: Logger;
  start(): Promise<AddressInfo>;
  close(): Promise<void>;
}

const HEALTH_PATHS = new Set<string>(["/api/agent/health", "/health"]);
const CHAT_PATHS = new Set<string>(["/api/agent/chat", "/chat"]);

function buildCorsHeaders(
  req: IncomingMessage,
  allowedOrigins: readonly string[],
  requestId: string,
): Record<string, string> {
  const headers: Record<string, string> = {
    [REQUEST_ID_HEADER]: requestId,
  };

  const originHeader = req.headers.origin;
  if (
    typeof originHeader === "string" &&
    allowedOrigins.includes(originHeader)
  ) {
    headers["access-control-allow-origin"] = originHeader;
    headers["access-control-allow-credentials"] = "true";
    headers["access-control-allow-methods"] = "GET, POST, OPTIONS";
    headers["access-control-allow-headers"] =
      "Content-Type, Authorization, X-Request-Id";
    headers["access-control-expose-headers"] = "X-Request-Id";
    headers["vary"] = "Origin";
  }

  return headers;
}

function resolvePathname(req: IncomingMessage): string {
  const rawUrl = req.url ?? "/";
  try {
    return new URL(rawUrl, "http://localhost").pathname;
  } catch {
    return rawUrl;
  }
}

export function createAgentServer(
  config: AgentConfig,
  deps: AgentServerDependencies = {},
): AgentServerHandle {
  const logger =
    deps.logger ??
    createLogger({
      service: "databuddy-agent",
      level: config.logLevel,
    });

  const creditMeter =
    deps.creditMeter ??
    createCreditMeterClient({
      apiInternalUrl: config.apiInternalUrl,
      internalServiceSecret: config.internalServiceSecret,
      logger,
      fetchFn: deps.fetchFn,
    });

  const handleRequest = async (
    req: IncomingMessage,
    res: ServerResponse,
  ): Promise<void> => {
    const requestId = extractOrCreateRequestId(req.headers);
    const reqLogger = withRequestId(logger, requestId);
    const method = (req.method ?? "GET").toUpperCase();
    const pathname = resolvePathname(req);
    const baseHeaders = buildCorsHeaders(
      req,
      config.corsAllowedOrigins,
      requestId,
    );

    if (method === "OPTIONS") {
      res.writeHead(204, baseHeaders);
      res.end();
      return;
    }

    if (method === "GET" && HEALTH_PATHS.has(pathname)) {
      res.writeHead(200, {
        ...baseHeaders,
        "content-type": "application/json; charset=utf-8",
      });
      res.end(
        JSON.stringify({
          success: true,
          status: 200,
          data: {
            status: "ok",
            service: "databuddy-agent",
            mode: config.agentMode,
          },
        }),
      );
      return;
    }

    if (method === "POST" && CHAT_PATHS.has(pathname)) {
      reqLogger.info({ method, pathname }, "Handling agent chat request");
      await handleChatRequest(req, res, requestId, baseHeaders, reqLogger, {
        config,
        creditMeter,
        createModel: deps.createModel,
        connectMcp: deps.connectMcp,
      });
      return;
    }

    writeJsonError(res, 404, "NOT_FOUND", "Endpoint not found.", baseHeaders);
  };

  const server = createServer((req, res) => {
    void handleRequest(req, res).catch((error: unknown) => {
      logger.error({ err: error }, "Unhandled HTTP request error");
      if (!res.headersSent) {
        const requestId = extractOrCreateRequestId(req.headers);
        writeJsonError(res, 500, "INTERNAL_ERROR", "Internal server error.", {
          [REQUEST_ID_HEADER]: requestId,
        });
      } else if (!res.writableEnded) {
        res.end();
      }
    });
  });

  return {
    server,
    logger,
    start(): Promise<AddressInfo> {
      return new Promise<AddressInfo>((resolve, reject) => {
        const onError = (error: Error): void => {
          server.off("listening", onListening);
          reject(error);
        };
        const onListening = (): void => {
          server.off("error", onError);
          const address = server.address();
          if (address === null || typeof address === "string") {
            reject(new Error("Agent server did not bind to a TCP address."));
            return;
          }
          logger.info(
            {
              ...safeConfigSummary(config),
              boundPort: address.port,
            },
            "Databuddy agent server listening",
          );
          resolve(address);
        };

        server.once("error", onError);
        server.once("listening", onListening);
        server.listen(config.agentPort, config.agentHost);
      });
    },
    close(): Promise<void> {
      return new Promise<void>((resolve, reject) => {
        if (!server.listening) {
          resolve();
          return;
        }
        server.close((error) => {
          if (error !== undefined) {
            reject(error);
            return;
          }
          resolve();
        });
      });
    },
  };
}

function isMainModule(): boolean {
  const entry = process.argv[1];
  if (entry === undefined) {
    return false;
  }
  return fileURLToPath(import.meta.url) === entry;
}

if (isMainModule()) {
  const config = loadConfig();
  const handle = createAgentServer(config);

  let shuttingDown = false;
  const shutdown = (signal: NodeJS.Signals): void => {
    if (shuttingDown) {
      return;
    }
    shuttingDown = true;
    handle.logger.info({ signal }, "Shutting down databuddy-agent server");

    const forceExitTimer = setTimeout(() => {
      handle.logger.error("Graceful shutdown timed out; forcing exit");
      process.exit(1);
    }, 10_000);
    forceExitTimer.unref();

    void handle
      .close()
      .then(() => {
        clearTimeout(forceExitTimer);
        handle.logger.info("Databuddy agent server closed cleanly");
        process.exit(0);
      })
      .catch((error: unknown) => {
        clearTimeout(forceExitTimer);
        handle.logger.error({ err: error }, "Error during graceful shutdown");
        process.exit(1);
      });
  };

  process.once("SIGINT", () => {
    shutdown("SIGINT");
  });
  process.once("SIGTERM", () => {
    shutdown("SIGTERM");
  });

  void handle.start().catch((error: unknown) => {
    handle.logger.fatal({ err: error }, "Failed to start databuddy-agent");
    process.exit(1);
  });
}

export { loadConfig, safeConfigSummary, type AgentConfig } from "./config.js";
export {
  AgentAuthError,
  CreditMeterError,
  InsufficientCreditsError,
  createCreditMeterClient,
  type CreditMeterClient,
} from "./credits/meter.js";
export {
  ALLOWED_MCP_TOOL_SET,
  connectMcpTools,
  filterAllowedTools,
  isAllowedMcpToolName,
  type McpToolConnection,
} from "./mcp/client.js";
export {
  createLanguageModel,
  createMockDatasetLanguageModel,
} from "./providers/model.js";
export { buildSystemPrompt, normalizeHistoryWindow } from "./routes/chat.js";
