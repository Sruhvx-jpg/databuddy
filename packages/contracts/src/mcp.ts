export const MCP_TOOL_NAMES = [
  "list_datasets",
  "profile_dataset",
  "column_statistics",
  "detect_outliers",
  "find_duplicates",
  "clean_column",
  "revert_column_cleaning",
] as const;

export type McpToolName = (typeof MCP_TOOL_NAMES)[number];

export type AgentRole = "user" | "assistant";

export interface AgentChatMessage {
  readonly id: string;
  readonly role: AgentRole;
  readonly content: string;
}

export interface AgentChatRequest {
  readonly datasetId: string | null;
  readonly messages: readonly AgentChatMessage[];
}
