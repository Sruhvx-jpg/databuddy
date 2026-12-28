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
  type CleaningSidecarSummary,
  type CreateChatSessionRequest,
  type DatasetCommitAction,
  type DatasetCommitColumnEntry,
  type DatasetCommitRecord,
  type DatasetHistoryResponse,
  type DatasetSummary,
  type DeleteChatSessionResponse,
  type ListChatSessionsResponse,
  type RestoreColumnRequest,
  type RestoreColumnResponse,
  type RestoreCommitRequest,
  type RestoreCommitResponse,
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

  it("models camelCase dataset commit log and column versioning DTOs", () => {
    const actions: readonly DatasetCommitAction[] = [
      "APPLY_CLEAN",
      "RESTORE_COLUMN",
      "RESTORE_COMMIT",
      "REVERT_COLUMN",
    ];

    const dataset: DatasetSummary = {
      id: "ds-1",
      userId: "usr-1",
      name: "orders.csv",
      sourceType: "upload_csv",
      storageKey: "users/usr-1/datasets/ds-1/base.parquet",
      sha256Checksum: "abc123",
      sizeBytes: 2048,
      hasRowId: true,
      headCommitVersion: 2,
      activeSidecarCount: 1,
      createdAt: "2026-12-28T06:00:00Z",
    };

    const sidecar: CleaningSidecarSummary = {
      id: "sc-2",
      datasetId: dataset.id,
      columnName: "city",
      transform: "to_lowercase",
      storageKey: "users/usr-1/datasets/ds-1/sidecars/sc-2.parquet",
      active: true,
      columnVersion: 2,
      parentColumnVersion: 1,
      paramsJson: "{}",
      isRowFilter: false,
      createdCommitVersion: 2,
      createdAt: "2026-12-28T06:02:00Z",
    };

    const colEntry: DatasetCommitColumnEntry = {
      columnName: "city",
      sidecarId: sidecar.id,
      columnVersion: 2,
      isRowFilter: false,
      appliedAtCommit: 2,
    };

    const commit: DatasetCommitRecord = {
      id: "cm-2",
      datasetId: dataset.id,
      commitVersion: 2,
      parentCommitVersion: 1,
      action: "APPLY_CLEAN",
      targetColumn: "city",
      sidecarId: sidecar.id,
      restoredFromCommit: null,
      restoredFromColumnVersion: null,
      summaryJson: '{"changedRowCount":3}',
      createdAt: "2026-12-28T06:02:00Z",
      columns: [colEntry],
    };

    const history: DatasetHistoryResponse = {
      datasetId: dataset.id,
      headCommitVersion: 2,
      commits: [commit],
      sidecars: [sidecar],
    };

    const restoreColReq: RestoreColumnRequest = {
      datasetId: dataset.id,
      columnName: "city",
      targetColumnVersion: 1,
    };

    const restoreColRes: RestoreColumnResponse = {
      restored: true,
      datasetId: dataset.id,
      columnName: "city",
      targetColumnVersion: 1,
      commit: {
        ...commit,
        id: "cm-3",
        commitVersion: 3,
        parentCommitVersion: 2,
        action: "RESTORE_COLUMN",
        restoredFromColumnVersion: 1,
      },
    };

    const restoreCommitReq: RestoreCommitRequest = {
      datasetId: dataset.id,
      targetCommitVersion: 0,
    };

    const restoreCommitRes: RestoreCommitResponse = {
      restored: true,
      datasetId: dataset.id,
      targetCommitVersion: 0,
      commit: {
        ...commit,
        id: "cm-4",
        commitVersion: 4,
        parentCommitVersion: 3,
        action: "RESTORE_COMMIT",
        targetColumn: null,
        sidecarId: null,
        restoredFromCommit: 0,
        columns: [],
      },
    };

    expect(actions).toHaveLength(4);
    expect(dataset.headCommitVersion).toBe(2);
    expect(history.headCommitVersion).toBe(2);
    expect(history.commits[0]?.columns[0]?.columnVersion).toBe(2);
    expect(restoreColReq.targetColumnVersion).toBe(1);
    expect(restoreColRes.commit.action).toBe("RESTORE_COLUMN");
    expect(restoreCommitReq.targetCommitVersion).toBe(0);
    expect(restoreCommitRes.commit.action).toBe("RESTORE_COMMIT");
    expect(restoreCommitRes.commit.columns).toHaveLength(0);
  });
});
