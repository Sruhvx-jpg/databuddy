import { describe, expect, it } from "vitest";
import {
  calculateCreditsUsed,
  ERROR_STATUS_MAP,
  MCP_TOOL_NAMES,
  STARTER_AI_CREDITS,
  type AppendChatMessageRequest,
  type AppendChatMessageResponse,
  type ChatMessageRecord,
  type ChatMessageRole,
  type ChatSessionDetail,
  type ChatSessionSummary,
  type ChatToolCallRecord,
  type CreateChatSessionRequest,
  type DeleteChatSessionResponse,
  type ListChatSessionsResponse,
  type UpdateChatSessionRequest,
} from "../src/index.js";

describe("@databuddy/contracts", () => {
  it("pins exact starter AI credit grant and weighted token formula", () => {
    expect(STARTER_AI_CREDITS).toBe(100);
    expect(calculateCreditsUsed(0, 0)).toBe(1);
    expect(calculateCreditsUsed(500, 100)).toBe(1);
    expect(calculateCreditsUsed(1000, 1)).toBe(2);
    expect(calculateCreditsUsed(700, 500)).toBe(3);
  });

  it("maps every frozen ApiError code to its exact HTTP status", () => {
    expect(ERROR_STATUS_MAP.BAD_REQUEST).toBe(400);
    expect(ERROR_STATUS_MAP.UNAUTHORIZED).toBe(401);
    expect(ERROR_STATUS_MAP.INVALID_CREDENTIALS).toBe(401);
    expect(ERROR_STATUS_MAP.INVALID_TOKEN).toBe(401);
    expect(ERROR_STATUS_MAP.INSUFFICIENT_CREDITS).toBe(402);
    expect(ERROR_STATUS_MAP.FORBIDDEN).toBe(403);
    expect(ERROR_STATUS_MAP.NOT_FOUND).toBe(404);
    expect(ERROR_STATUS_MAP.EMAIL_CONFLICT).toBe(409);
    expect(ERROR_STATUS_MAP.USERNAME_CONFLICT).toBe(409);
    expect(ERROR_STATUS_MAP.PAYLOAD_TOO_LARGE).toBe(413);
    expect(ERROR_STATUS_MAP.UNPROCESSABLE_ENTITY).toBe(422);
    expect(ERROR_STATUS_MAP.TOO_MANY_REQUESTS).toBe(429);
    expect(ERROR_STATUS_MAP.INTERNAL_ERROR).toBe(500);
  });

  it("exposes strictly non-destructive MCP tools only", () => {
    expect(MCP_TOOL_NAMES).toEqual([
      "list_datasets",
      "profile_dataset",
      "column_statistics",
      "detect_outliers",
      "find_duplicates",
      "clean_column",
      "revert_column_cleaning",
    ]);
    expect(MCP_TOOL_NAMES).not.toContain("delete_dataset");
    expect(MCP_TOOL_NAMES).not.toContain("connect_database");
  });

  it("models camelCase chat session and message DTOs with strict types", () => {
    const role: ChatMessageRole = "assistant";
    const toolCall: ChatToolCallRecord = {
      toolName: "profile_dataset",
      status: "completed",
      summary: "Profiled 1,200 rows across 6 columns",
      outputJson: { rowCount: 1200 },
    };

    const session: ChatSessionSummary = {
      id: "sess-1",
      userId: "usr-1",
      datasetId: "ds-1",
      datasetName: "orders.csv",
      title: "Inspect order revenue outliers",
      messageCount: 2,
      createdAt: "2026-12-27T10:00:00Z",
      updatedAt: "2026-12-27T10:02:00Z",
    };

    const message: ChatMessageRecord = {
      id: "msg-2",
      sessionId: session.id,
      role,
      content: "Found 4 outliers in revenue.",
      toolCalls: [toolCall],
      creditsUsed: 2,
      createdAt: "2026-12-27T10:02:00Z",
    };

    const detail: ChatSessionDetail = {
      session,
      messages: [message],
    };

    const listRes: ListChatSessionsResponse = {
      sessions: [session],
    };

    const deleteRes: DeleteChatSessionResponse = {
      deleted: true,
      sessionId: session.id,
    };

    const createReq: CreateChatSessionRequest = {
      title: "New chat",
      datasetId: null,
    };

    const updateReq: UpdateChatSessionRequest = {
      title: "Renamed chat",
      datasetId: "ds-1",
    };

    const appendReq: AppendChatMessageRequest = {
      role: "user",
      content: "Profile orders.csv",
      toolCalls: [],
      creditsUsed: 1,
      autoTitle: true,
    };

    const appendRes: AppendChatMessageResponse = {
      message,
      session,
    };

    expect(detail.session.id).toBe("sess-1");
    expect(detail.messages[0]?.toolCalls[0]?.toolName).toBe("profile_dataset");
    expect(listRes.sessions).toHaveLength(1);
    expect(deleteRes.deleted).toBe(true);
    expect(createReq.datasetId).toBeNull();
    expect(updateReq.title).toBe("Renamed chat");
    expect(appendReq.autoTitle).toBe(true);
    expect(appendRes.message.creditsUsed).toBe(2);
  });
});
