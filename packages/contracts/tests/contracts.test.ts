import { describe, expect, it } from "vitest";
import {
  calculateCreditsUsed,
  ERROR_STATUS_MAP,
  MCP_TOOL_NAMES,
  STARTER_AI_CREDITS,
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
});
