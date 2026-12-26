import { createMCPClient, type MCPClient } from "@ai-sdk/mcp";
import {
  MCP_TOOL_NAMES,
  REQUEST_ID_HEADER,
  type McpToolName,
} from "@databuddy/contracts";
import type { Logger } from "@databuddy/logger";
import type { ToolSet } from "ai";

export const ALLOWED_MCP_TOOL_SET: ReadonlySet<string> = new Set<string>(
  MCP_TOOL_NAMES,
);

export function isAllowedMcpToolName(name: string): name is McpToolName {
  return ALLOWED_MCP_TOOL_SET.has(name);
}

export interface McpAuthHeaders {
  readonly cookie?: string | undefined;
  readonly authorization?: string | undefined;
}

export interface ConnectMcpToolsOptions {
  readonly apiInternalUrl: string;
  readonly authHeaders: McpAuthHeaders;
  readonly requestId: string;
  readonly logger: Logger;
  readonly fetchFn?: typeof fetch | undefined;
}

export interface McpToolConnection {
  readonly tools: ToolSet;
  readonly toolNames: readonly McpToolName[];
  close(): Promise<void>;
}

export function filterAllowedTools(
  rawTools: ToolSet,
  logger?: Logger,
): { readonly tools: ToolSet; readonly toolNames: readonly McpToolName[] } {
  const allowedEntries: Array<[string, ToolSet[string]]> = [];
  const allowedNames: McpToolName[] = [];
  const rejectedNames: string[] = [];

  for (const [name, definition] of Object.entries(rawTools)) {
    if (isAllowedMcpToolName(name)) {
      allowedEntries.push([name, definition]);
      allowedNames.push(name);
    } else {
      rejectedNames.push(name);
    }
  }

  if (rejectedNames.length > 0 && logger !== undefined) {
    logger.warn(
      { rejectedTools: rejectedNames },
      "Dropped non-allow-listed MCP tools from upstream catalog",
    );
  }

  return {
    tools: Object.fromEntries(allowedEntries),
    toolNames: allowedNames,
  };
}

export async function connectMcpTools(
  options: ConnectMcpToolsOptions,
): Promise<McpToolConnection> {
  const headers: Record<string, string> = {
    [REQUEST_ID_HEADER]: options.requestId,
  };

  if (
    options.authHeaders.authorization !== undefined &&
    options.authHeaders.authorization.trim().length > 0
  ) {
    headers["authorization"] = options.authHeaders.authorization;
  }

  if (
    options.authHeaders.cookie !== undefined &&
    options.authHeaders.cookie.trim().length > 0
  ) {
    headers["cookie"] = options.authHeaders.cookie;
  }

  const mcpUrl = `${options.apiInternalUrl.replace(/\/+$/, "")}/mcp`;

  let client: MCPClient | undefined;
  try {
    client = await createMCPClient({
      transport: {
        type: "http",
        url: mcpUrl,
        headers,
        ...(options.fetchFn !== undefined ? { fetch: options.fetchFn } : {}),
      },
      protocolVersionDiscovery: false,
      clientName: "databuddy-agent",
      version: "0.1.0",
      onUncaughtError: (error) => {
        options.logger.warn(
          { err: error },
          "Uncaught MCP client transport error",
        );
      },
    });

    const rawTools = await client.tools();
    const { tools, toolNames } = filterAllowedTools(rawTools, options.logger);

    const connectedClient = client;
    let closed = false;

    return {
      tools,
      toolNames,
      async close(): Promise<void> {
        if (closed) {
          return;
        }
        closed = true;
        try {
          await connectedClient.close();
        } catch (error) {
          options.logger.warn({ err: error }, "Failed to close MCP client");
        }
      },
    };
  } catch (error) {
    if (client !== undefined) {
      try {
        await client.close();
      } catch {
        // Best-effort cleanup on failed initialization.
      }
    }
    throw error;
  }
}
