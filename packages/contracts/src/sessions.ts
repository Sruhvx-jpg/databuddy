export type ChatMessageRole = "user" | "assistant";

export type ChatToolCallStatus = "running" | "completed" | "error";

export interface ChatToolCallRecord {
  readonly toolName: string;
  readonly status: ChatToolCallStatus;
  readonly summary?: string;
  readonly outputJson?: unknown;
}

export interface ChatSessionSummary {
  readonly id: string;
  readonly userId: string;
  readonly datasetId: string | null;
  readonly datasetName: string | null;
  readonly title: string;
  readonly messageCount: number;
  readonly createdAt: string;
  readonly updatedAt: string;
}

export interface ChatMessageRecord {
  readonly id: string;
  readonly sessionId: string;
  readonly role: ChatMessageRole;
  readonly content: string;
  readonly toolCalls: readonly ChatToolCallRecord[];
  readonly creditsUsed: number | null;
  readonly createdAt: string;
}

export interface ChatSessionDetail {
  readonly session: ChatSessionSummary;
  readonly messages: readonly ChatMessageRecord[];
}

export interface ListChatSessionsResponse {
  readonly sessions: readonly ChatSessionSummary[];
}

export interface DeleteChatSessionResponse {
  readonly deleted: boolean;
  readonly sessionId: string;
}

export interface CreateChatSessionRequest {
  readonly title?: string;
  readonly datasetId?: string | null;
}

export interface UpdateChatSessionRequest {
  readonly title?: string;
  readonly datasetId?: string | null;
}

export interface AppendChatMessageRequest {
  readonly role: ChatMessageRole;
  readonly content: string;
  readonly toolCalls?: readonly ChatToolCallRecord[];
  readonly creditsUsed?: number;
  readonly autoTitle?: boolean;
}

export interface AppendChatMessageResponse {
  readonly message: ChatMessageRecord;
  readonly session: ChatSessionSummary;
}
