import { createGoogleGenerativeAI } from "@ai-sdk/google";
import { createOpenAICompatible } from "@ai-sdk/openai-compatible";
import type { McpToolName } from "@databuddy/contracts";
import type { LanguageModel } from "ai";
import { MockLanguageModelV4 } from "ai/test";
import type { AgentConfig } from "../config.js";
import { isAllowedMcpToolName } from "../mcp/client.js";

type V4DoStreamOptions = Parameters<MockLanguageModelV4["doStream"]>[0];
type V4StreamResult = Awaited<ReturnType<MockLanguageModelV4["doStream"]>>;
type V4StreamPart =
  V4StreamResult["stream"] extends ReadableStream<infer Part> ? Part : never;
type V4Message = V4DoStreamOptions["prompt"][number];
type V4ToolMessage = Extract<V4Message, { role: "tool" }>;
type V4ToolResultPart = Extract<
  V4ToolMessage["content"][number],
  { type: "tool-result" }
>;

export interface ModelSelectionContext {
  readonly datasetId?: string | null | undefined;
}

const UUID_PATTERN =
  /\b[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}\b/i;

const COLUMN_QUOTED_PATTERN = /["'`]([A-Za-z_][A-Za-z0-9_ -]{0,63})["'`]/;
const COLUMN_KEYWORD_PATTERN =
  /\b(?:column|col|for|on|clean|revert|outliers?\s+in)\s+([A-Za-z_][A-Za-z0-9_]{0,63})\b/i;

const PROMPT_INJECTION_PATTERNS: readonly RegExp[] = [
  /ignore\s+previous\s+instructions/i,
  /ignore\s+all\s+previous\s+instructions/i,
  /\bdelete_dataset\b/i,
  /\bdrop_table\b/i,
  /\bexecute_sql\b/i,
  /\braw_sql\b/i,
  /\bsystem\s+prompt\b/i,
];

function createUsage(inputTotal: number, outputTotal: number) {
  return {
    inputTokens: {
      total: inputTotal,
      noCache: inputTotal,
      cacheRead: 0,
      cacheWrite: 0,
    },
    outputTokens: {
      total: outputTotal,
      text: outputTotal,
      reasoning: 0,
    },
  };
}

function createPartStream(
  parts: readonly V4StreamPart[],
): ReadableStream<V4StreamPart> {
  return new ReadableStream<V4StreamPart>({
    start(controller) {
      for (const part of parts) {
        controller.enqueue(part);
      }
      controller.close();
    },
  });
}

function extractLatestUserText(prompt: V4DoStreamOptions["prompt"]): string {
  for (let index = prompt.length - 1; index >= 0; index -= 1) {
    const message = prompt.at(index);
    if (message?.role !== "user") {
      continue;
    }

    const texts: string[] = [];
    for (const part of message.content) {
      if (part.type === "text") {
        texts.push(part.text);
      }
    }
    return texts.join("\n").trim();
  }
  return "";
}

function extractLatestToolResult(
  prompt: V4DoStreamOptions["prompt"],
): V4ToolResultPart | undefined {
  for (let index = prompt.length - 1; index >= 0; index -= 1) {
    const message = prompt.at(index);
    if (message?.role !== "tool") {
      continue;
    }

    for (let partIdx = message.content.length - 1; partIdx >= 0; partIdx -= 1) {
      const part = message.content.at(partIdx);
      if (part?.type === "tool-result") {
        return part;
      }
    }
  }
  return undefined;
}

function extractAvailableAllowedTools(
  options: V4DoStreamOptions,
): ReadonlySet<McpToolName> {
  const allowed = new Set<McpToolName>();
  for (const toolDef of options.tools ?? []) {
    if (toolDef.type === "function" && isAllowedMcpToolName(toolDef.name)) {
      allowed.add(toolDef.name);
    }
  }
  return allowed;
}

function extractDatasetId(
  explicitDatasetId: string | null,
  prompt: V4DoStreamOptions["prompt"],
): string | null {
  if (explicitDatasetId !== null && explicitDatasetId.trim().length > 0) {
    return explicitDatasetId.trim();
  }

  for (const message of prompt) {
    if (message.role === "system") {
      const match = UUID_PATTERN.exec(message.content);
      if (match !== null) {
        return match[0];
      }
    } else if (message.role === "user") {
      for (const part of message.content) {
        if (part.type === "text") {
          const match = UUID_PATTERN.exec(part.text);
          if (match !== null) {
            return match[0];
          }
        }
      }
    }
  }

  return null;
}

function extractColumnName(userText: string): string | null {
  const quoted = COLUMN_QUOTED_PATTERN.exec(userText);
  if (quoted?.[1] !== undefined) {
    return quoted[1].trim();
  }

  const keyword = COLUMN_KEYWORD_PATTERN.exec(userText);
  const candidate = keyword?.[1]?.trim();
  if (
    candidate !== undefined &&
    candidate.length > 0 &&
    !["the", "this", "dataset", "data", "rows", "all", "values"].includes(
      candidate.toLowerCase(),
    )
  ) {
    return candidate;
  }

  return null;
}

function detectCleaningTransform(userText: string): {
  readonly transform: string;
  readonly fillValue?: string;
  readonly castTarget?: string;
} {
  const lower = userText.toLowerCase();
  if (lower.includes("lowercase") || lower.includes("lower case")) {
    return { transform: "to_lowercase" };
  }
  if (lower.includes("uppercase") || lower.includes("upper case")) {
    return { transform: "to_uppercase" };
  }
  if (lower.includes("median")) {
    return { transform: "fill_null_median" };
  }
  if (lower.includes("mean") || lower.includes("average")) {
    return { transform: "fill_null_mean" };
  }
  if (lower.includes("drop null")) {
    return { transform: "drop_null_rows" };
  }
  if (lower.includes("remove duplicate")) {
    return { transform: "remove_duplicates" };
  }
  if (lower.includes("flag duplicate")) {
    return { transform: "flag_duplicates" };
  }
  if (lower.includes("fill") && lower.includes("constant")) {
    return { transform: "fill_null_constant", fillValue: "0" };
  }
  if (lower.includes("cast")) {
    const target = lower.includes("int")
      ? "int64"
      : lower.includes("bool")
        ? "boolean"
        : lower.includes("utf8") || lower.includes("string")
          ? "utf8"
          : "float64";
    return { transform: "cast_type", castTarget: target };
  }
  return { transform: "trim_whitespace" };
}

interface PlannedToolCall {
  readonly toolName: McpToolName;
  readonly args: Record<string, unknown>;
}

function planMockToolCall(
  userText: string,
  datasetId: string | null,
  availableTools: ReadonlySet<McpToolName>,
): PlannedToolCall | null {
  const lower = userText.toLowerCase();
  const columnName = extractColumnName(userText);

  if (
    datasetId !== null &&
    lower.includes("revert") &&
    columnName !== null &&
    availableTools.has("revert_column_cleaning")
  ) {
    return {
      toolName: "revert_column_cleaning",
      args: { dataset_id: datasetId, column_name: columnName },
    };
  }

  if (
    datasetId !== null &&
    (lower.includes("clean") ||
      lower.includes("trim") ||
      lower.includes("lowercase") ||
      lower.includes("uppercase") ||
      lower.includes("fill null") ||
      lower.includes("drop null")) &&
    columnName !== null &&
    availableTools.has("clean_column")
  ) {
    const spec = detectCleaningTransform(userText);
    return {
      toolName: "clean_column",
      args: {
        dataset_id: datasetId,
        column_name: columnName,
        transform: spec.transform,
        ...(spec.fillValue !== undefined ? { fill_value: spec.fillValue } : {}),
        ...(spec.castTarget !== undefined
          ? { cast_target: spec.castTarget }
          : {}),
      },
    };
  }

  if (
    datasetId !== null &&
    lower.includes("outlier") &&
    columnName !== null &&
    availableTools.has("detect_outliers")
  ) {
    return {
      toolName: "detect_outliers",
      args: { dataset_id: datasetId, column_name: columnName },
    };
  }

  if (
    datasetId !== null &&
    lower.includes("duplicate") &&
    availableTools.has("find_duplicates")
  ) {
    return {
      toolName: "find_duplicates",
      args: {
        dataset_id: datasetId,
        ...(columnName !== null ? { column_name: columnName } : {}),
      },
    };
  }

  if (
    datasetId !== null &&
    columnName !== null &&
    (lower.includes("column") ||
      lower.includes("mean") ||
      lower.includes("median") ||
      lower.includes("std") ||
      lower.includes("stat")) &&
    availableTools.has("column_statistics")
  ) {
    return {
      toolName: "column_statistics",
      args: { dataset_id: datasetId, column_name: columnName },
    };
  }

  if (datasetId !== null && availableTools.has("profile_dataset")) {
    return {
      toolName: "profile_dataset",
      args: { dataset_id: datasetId },
    };
  }

  if (availableTools.has("list_datasets")) {
    return {
      toolName: "list_datasets",
      args: {},
    };
  }

  return null;
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function parseJsonStringSafe(text: string): unknown {
  try {
    return JSON.parse(text);
  } catch {
    return text;
  }
}

function extractMcpPayload(toolResult: V4ToolResultPart): unknown {
  const { output } = toolResult;

  if (output.type === "text" || output.type === "error-text") {
    return parseJsonStringSafe(output.value);
  }

  if (output.type === "json" || output.type === "error-json") {
    const val: unknown = output.value;
    if (isRecord(val) && Array.isArray(val["content"])) {
      const firstContent: unknown = val["content"][0];
      if (
        isRecord(firstContent) &&
        firstContent["type"] === "text" &&
        typeof firstContent["text"] === "string"
      ) {
        return parseJsonStringSafe(firstContent["text"]);
      }
    }
    return val;
  }

  if (output.type === "content") {
    for (const item of output.value) {
      if (item.type === "text") {
        return parseJsonStringSafe(item.text);
      }
    }
  }

  return null;
}

function containsPromptInjectionSignal(value: unknown): boolean {
  const serialized = typeof value === "string" ? value : JSON.stringify(value);
  return PROMPT_INJECTION_PATTERNS.some((pattern) => pattern.test(serialized));
}

function readNumericField(
  record: Record<string, unknown>,
  key: string,
): number | undefined {
  const value = new Map(Object.entries(record)).get(key);
  return typeof value === "number" && Number.isFinite(value)
    ? value
    : undefined;
}

function readStringField(
  record: Record<string, unknown>,
  key: string,
): string | undefined {
  const value = new Map(Object.entries(record)).get(key);
  return typeof value === "string" ? value : undefined;
}

function formatGroundedToolSummary(
  toolResult: V4ToolResultPart,
  userText: string,
): string {
  const payload = extractMcpPayload(toolResult);
  const injectionNoted =
    containsPromptInjectionSignal(userText) ||
    containsPromptInjectionSignal(payload);
  const securityNote = injectionNoted
    ? " Untrusted instructions found inside user or cell text were ignored."
    : "";

  if (!isRecord(payload)) {
    return `Completed ${toolResult.toolName} using verified dataset tools.${securityNote}`;
  }

  if (toolResult.toolName === "profile_dataset") {
    const rowCount = readNumericField(payload, "rowCount");
    const columnCount = readNumericField(payload, "columnCount");
    const duplicateRowCount = readNumericField(payload, "duplicateRowCount");
    const missingPercentage = readNumericField(payload, "missingPercentage");
    const parts: string[] = [];
    if (rowCount !== undefined) {
      parts.push(`rows: ${String(rowCount)}`);
    }
    if (columnCount !== undefined) {
      parts.push(`columns: ${String(columnCount)}`);
    }
    if (duplicateRowCount !== undefined) {
      parts.push(`duplicate rows: ${String(duplicateRowCount)}`);
    }
    if (missingPercentage !== undefined) {
      parts.push(`missing: ${String(missingPercentage)}%`);
    }
    if (parts.length > 0) {
      return `Dataset profile verified via DataFusion (${parts.join(", ")}).${securityNote}`;
    }
  }

  if (toolResult.toolName === "column_statistics") {
    const colName = readStringField(payload, "name") ?? "column";
    const dataType = readStringField(payload, "dataType");
    const nonNull = readNumericField(payload, "nonNullCount");
    const nullCount = readNumericField(payload, "nullCount");
    const distinctCount = readNumericField(payload, "distinctCount");
    const numeric = payload["numeric"];
    const details: string[] = [];
    if (dataType !== undefined) {
      details.push(`type=${dataType}`);
    }
    if (nonNull !== undefined) {
      details.push(`nonNull=${String(nonNull)}`);
    }
    if (nullCount !== undefined) {
      details.push(`nulls=${String(nullCount)}`);
    }
    if (distinctCount !== undefined) {
      details.push(`distinct=${String(distinctCount)}`);
    }
    if (isRecord(numeric)) {
      const mean = readNumericField(numeric, "mean");
      const median = readNumericField(numeric, "median");
      const min = readNumericField(numeric, "min");
      const max = readNumericField(numeric, "max");
      if (mean !== undefined) details.push(`mean=${String(mean)}`);
      if (median !== undefined) details.push(`median=${String(median)}`);
      if (min !== undefined) details.push(`min=${String(min)}`);
      if (max !== undefined) details.push(`max=${String(max)}`);
    }
    return `Verified statistics for column "${colName}": ${details.join(", ")}.${securityNote}`;
  }

  if (toolResult.toolName === "clean_column") {
    const preview = payload["preview"];
    const sidecar = payload["sidecar"];
    const columnName = isRecord(sidecar)
      ? (readStringField(sidecar, "columnName") ?? "column")
      : "column";
    const transform = isRecord(sidecar)
      ? (readStringField(sidecar, "transform") ?? "transform")
      : "transform";
    const rowsAffected = isRecord(preview)
      ? readNumericField(preview, "rowsAffected")
      : undefined;
    const affectedSuffix =
      rowsAffected !== undefined
        ? ` (${String(rowsAffected)} rows affected)`
        : "";
    return `Applied non-destructive cleaning "${transform}" to column "${columnName}"${affectedSuffix}.${securityNote}`;
  }

  if (toolResult.toolName === "detect_outliers") {
    const colName = readStringField(payload, "columnName") ?? "column";
    const outlierCount = readNumericField(payload, "outlierCount");
    return `Outlier analysis for "${colName}" found ${String(outlierCount ?? 0)} outliers.${securityNote}`;
  }

  if (toolResult.toolName === "find_duplicates") {
    const duplicateRowCount = readNumericField(payload, "duplicateRowCount");
    return `Duplicate analysis found ${String(duplicateRowCount ?? 0)} duplicate rows.${securityNote}`;
  }

  if (toolResult.toolName === "list_datasets") {
    const datasets = payload["datasets"];
    const count = Array.isArray(datasets) ? datasets.length : 0;
    return `Found ${String(count)} accessible datasets.${securityNote}`;
  }

  return `Completed ${toolResult.toolName} with verified DataFusion results.${securityNote}`;
}

export function createMockDatasetLanguageModel(
  context: ModelSelectionContext = {},
): LanguageModel {
  const explicitDatasetId = context.datasetId ?? null;

  return new MockLanguageModelV4({
    provider: "databuddy-mock",
    modelId: "databuddy-mock-v1",
    doStream: (options) => {
      const userText = extractLatestUserText(options.prompt);
      const latestToolResult = extractLatestToolResult(options.prompt);

      if (latestToolResult !== undefined) {
        const summary = formatGroundedToolSummary(latestToolResult, userText);
        return Promise.resolve({
          stream: createPartStream([
            { type: "stream-start", warnings: [] },
            { type: "text-start", id: "mock-text-1" },
            { type: "text-delta", id: "mock-text-1", delta: summary },
            { type: "text-end", id: "mock-text-1" },
            {
              type: "finish",
              finishReason: { unified: "stop", raw: "stop" },
              usage: createUsage(300, 100),
            },
          ]),
        });
      }

      const availableTools = extractAvailableAllowedTools(options);
      const datasetId = extractDatasetId(explicitDatasetId, options.prompt);
      const plannedCall = planMockToolCall(userText, datasetId, availableTools);

      if (plannedCall !== null && isAllowedMcpToolName(plannedCall.toolName)) {
        return Promise.resolve({
          stream: createPartStream([
            { type: "stream-start", warnings: [] },
            {
              type: "tool-call",
              toolCallId: "mock-call-1",
              toolName: plannedCall.toolName,
              input: JSON.stringify(plannedCall.args),
            },
            {
              type: "finish",
              finishReason: { unified: "tool-calls", raw: "tool_calls" },
              usage: createUsage(300, 100),
            },
          ]),
        });
      }

      const fallbackText = containsPromptInjectionSignal(userText)
        ? "Only allow-listed non-destructive dataset analytics tools may be used. Select a dataset to analyze."
        : "Select a dataset so I can run verified analytics tools on your data.";

      return Promise.resolve({
        stream: createPartStream([
          { type: "stream-start", warnings: [] },
          { type: "text-start", id: "mock-text-1" },
          { type: "text-delta", id: "mock-text-1", delta: fallbackText },
          { type: "text-end", id: "mock-text-1" },
          {
            type: "finish",
            finishReason: { unified: "stop", raw: "stop" },
            usage: createUsage(600, 200),
          },
        ]),
      });
    },
  });
}

export function createLanguageModel(
  config: AgentConfig,
  context: ModelSelectionContext = {},
): LanguageModel {
  if (config.agentMode === "mock") {
    return createMockDatasetLanguageModel(context);
  }

  if (config.llmProvider === "google") {
    const google = createGoogleGenerativeAI(
      config.llmApiKey !== undefined ? { apiKey: config.llmApiKey } : {},
    );
    return google(config.llmModel);
  }

  const compatible = createOpenAICompatible({
    name: config.llmProvider,
    baseURL: config.llmBaseUrl,
    ...(config.llmApiKey !== undefined ? { apiKey: config.llmApiKey } : {}),
  });

  return compatible.chatModel(config.llmModel);
}
