import "@testing-library/jest-dom/vitest";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { createUIMessageStream, createUIMessageStreamResponse } from "ai";
import type { ReactNode } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import AgentPage from "@/app/(workspace)/agent/page";
import DataPage from "@/app/(workspace)/data/page";
import StatisticsPage from "@/app/(workspace)/statistics/page";
import { WorkspaceProvider } from "@/features/workspace/WorkspaceProvider";
import { WorkspaceShell } from "@/features/workspace/WorkspaceShell";

const mockPush = vi.fn<(href: string) => void>();
const mockReplace = vi.fn<(href: string) => void>();
const mockRefresh = vi.fn<() => void>();
let mockSearchParams = new URLSearchParams();

vi.mock("next/navigation", () => ({
  useRouter: () => ({
    push: mockPush,
    replace: mockReplace,
    refresh: mockRefresh,
  }),
  useSearchParams: () => mockSearchParams,
  usePathname: () => "/agent",
}));

vi.mock("next/link", () => ({
  default: ({
    href,
    children,
    ...rest
  }: {
    href: string;
    children: ReactNode;
    [key: string]: unknown;
  }) => (
    <a href={href} {...rest}>
      {children}
    </a>
  ),
}));

function jsonResponse(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "Content-Type": "application/json" },
  });
}

function getRequestUrl(input: Parameters<typeof fetch>[0]): string {
  if (typeof input === "string") {
    return input;
  }
  if (input instanceof URL) {
    return input.toString();
  }
  return input.url;
}

const SAMPLE_USER = {
  id: "11111111-1111-4111-8111-111111111111",
  email: "alice@gmail.com",
  username: "alice_dev",
  creditsBalance: 100,
  createdAt: "2026-01-01T00:00:00Z",
};

const DATASET_1 = {
  id: "22222222-2222-4222-8222-222222222222",
  userId: SAMPLE_USER.id,
  name: "sales.csv",
  sourceType: "upload_csv" as const,
  storageKey: "users/1/datasets/2/base.parquet",
  sha256Checksum: "abc123def456",
  sizeBytes: 2048,
  hasRowId: true,
  activeSidecarCount: 0,
  createdAt: "2026-02-01T00:00:00Z",
};

const SAMPLE_PROFILE = {
  datasetId: DATASET_1.id,
  rowCount: 1200,
  columnCount: 3,
  duplicateRowCount: 4,
  overallMissingPercent: 2.5,
  schema: [
    {
      name: "revenue",
      arrowType: "Float64",
      category: "numeric" as const,
      nullable: true,
      hasActiveCleaning: false,
    },
    {
      name: "cost",
      arrowType: "Float64",
      category: "numeric" as const,
      nullable: true,
      hasActiveCleaning: false,
    },
    {
      name: "region",
      arrowType: "Utf8",
      category: "string" as const,
      nullable: true,
      hasActiveCleaning: false,
    },
  ],
};

const REVENUE_STATS = {
  datasetId: DATASET_1.id,
  columnName: "revenue",
  arrowType: "Float64",
  category: "numeric" as const,
  totalCount: 1200,
  nullCount: 12,
  nullPercent: 1.0,
  distinctCount: 840,
  topValues: [
    { value: "100.0", count: 45, percent: 3.75 },
    { value: "250.0", count: 30, percent: 2.5 },
  ],
  numeric: {
    min: 10,
    max: 9800,
    mean: 412.5,
    median: 320,
    stdDev: 185.2,
    p25: 150,
    p50: 320,
    p75: 610,
    outlierCount: 3,
  },
};

const SAMPLE_CORRELATIONS = {
  datasetId: DATASET_1.id,
  columns: ["revenue", "cost"],
  pairs: [{ columnA: "revenue", columnB: "cost", pearsonR: 0.84 }],
};

describe("AgentPage (/agent)", () => {
  const fetchMock = vi.fn<typeof fetch>();

  beforeEach(() => {
    mockPush.mockReset();
    mockReplace.mockReset();
    mockRefresh.mockReset();
    mockSearchParams = new URLSearchParams();
    fetchMock.mockReset();
    vi.stubGlobal("fetch", fetchMock);
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("renders empty state with 2x2 starter prompt cards and 'Add / Connect Data' CTA routing to /data", async () => {
    const user = userEvent.setup();

    fetchMock.mockImplementation((input) => {
      const url = getRequestUrl(input);
      if (url === "/api/v1/auth/me") {
        return Promise.resolve(
          jsonResponse({
            success: true,
            status: 200,
            data: { user: SAMPLE_USER },
          }),
        );
      }
      if (url === "/api/v1/credits/balance") {
        return Promise.resolve(
          jsonResponse({
            success: true,
            status: 200,
            data: {
              userId: SAMPLE_USER.id,
              creditsBalance: 100,
              updatedAt: "2026-02-01T00:00:00Z",
            },
          }),
        );
      }
      if (url === "/api/v1/sessions") {
        return Promise.resolve(
          jsonResponse({
            success: true,
            status: 200,
            data: { sessions: [] },
          }),
        );
      }
      if (url === "/api/v1/data/datasets") {
        return Promise.resolve(
          jsonResponse({
            success: true,
            status: 200,
            data: { datasets: [] },
          }),
        );
      }
      return Promise.reject(new Error(`Unexpected URL: ${url}`));
    });

    render(
      <WorkspaceProvider>
        <AgentPage />
      </WorkspaceProvider>,
    );

    expect(
      await screen.findByText(/ask anything about your data/i),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: /profile dataset quality/i }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: /find numeric outliers/i }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: /check column correlations/i }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: /clean messy whitespace/i }),
    ).toBeInTheDocument();

    const ctaButton = screen.getByRole("button", {
      name: /add \/ connect data/i,
    });
    expect(ctaButton).toBeInTheDocument();

    await user.click(ctaButton);
    expect(mockPush).toHaveBeenCalledWith("/data");
  });

  it("creates and persists a session, streams assistant response with expandable ToolCallChip, and refreshes credits", async () => {
    const user = userEvent.setup();
    let balanceReads = 0;
    const createdSessionId = "55555555-5555-4555-8555-555555555555";
    const persistedRoles: string[] = [];

    const baseSession = {
      id: createdSessionId,
      userId: SAMPLE_USER.id,
      datasetId: DATASET_1.id,
      datasetName: DATASET_1.name,
      title: "New Chat",
      messageCount: 0,
      createdAt: "2026-02-01T00:00:00Z",
      updatedAt: "2026-02-01T00:00:00Z",
    };

    fetchMock.mockImplementation((input, init) => {
      const url = getRequestUrl(input);
      const method = (init?.method ?? "GET").toUpperCase();

      if (url === "/api/v1/auth/me") {
        return Promise.resolve(
          jsonResponse({
            success: true,
            status: 200,
            data: { user: SAMPLE_USER },
          }),
        );
      }
      if (url === "/api/v1/credits/balance") {
        balanceReads += 1;
        const nextBalance = balanceReads > 1 ? 94 : 100;
        return Promise.resolve(
          jsonResponse({
            success: true,
            status: 200,
            data: {
              userId: SAMPLE_USER.id,
              creditsBalance: nextBalance,
              updatedAt: "2026-02-01T00:00:00Z",
            },
          }),
        );
      }
      if (url === "/api/v1/sessions" && method === "GET") {
        return Promise.resolve(
          jsonResponse({
            success: true,
            status: 200,
            data: { sessions: [] },
          }),
        );
      }
      if (url === "/api/v1/sessions" && method === "POST") {
        return Promise.resolve(
          jsonResponse(
            {
              success: true,
              status: 201,
              data: baseSession,
            },
            201,
          ),
        );
      }
      if (
        url === `/api/v1/sessions/${createdSessionId}/messages` &&
        method === "POST"
      ) {
        const rawBody = typeof init?.body === "string" ? init.body : "{}";
        const parsedBody = JSON.parse(rawBody) as {
          role: "user" | "assistant";
          content: string;
          toolCalls?: readonly unknown[];
        };
        persistedRoles.push(parsedBody.role);
        return Promise.resolve(
          jsonResponse(
            {
              success: true,
              status: 201,
              data: {
                message: {
                  id: `msg-${String(persistedRoles.length)}`,
                  sessionId: createdSessionId,
                  role: parsedBody.role,
                  content: parsedBody.content,
                  toolCalls: parsedBody.toolCalls ?? [],
                  creditsUsed: null,
                  createdAt: "2026-02-01T00:01:00Z",
                },
                session: {
                  ...baseSession,
                  title: "Profile my sales dataset",
                  messageCount: persistedRoles.length,
                  updatedAt: "2026-02-01T00:01:00Z",
                },
              },
            },
            201,
          ),
        );
      }
      if (url === "/api/v1/data/datasets") {
        return Promise.resolve(
          jsonResponse({
            success: true,
            status: 200,
            data: { datasets: [DATASET_1] },
          }),
        );
      }
      if (url === "/api/agent/chat") {
        const stream = createUIMessageStream({
          execute: ({ writer }) => {
            writer.write({ type: "start", messageId: "assistant-1" });
            writer.write({
              type: "tool-input-available",
              toolCallId: "call-1",
              toolName: "get_dataset_profile",
              input: { datasetId: DATASET_1.id },
              dynamic: true,
            });
            writer.write({
              type: "tool-output-available",
              toolCallId: "call-1",
              output: { rowCount: 1200 },
              dynamic: true,
            });
            writer.write({ type: "text-start", id: "txt-1" });
            writer.write({
              type: "text-delta",
              id: "txt-1",
              delta: "Dataset sales.csv contains 1,200 verified rows.",
            });
            writer.write({ type: "text-end", id: "txt-1" });
            writer.write({ type: "finish", finishReason: "stop" });
          },
        });
        return Promise.resolve(createUIMessageStreamResponse({ stream }));
      }
      return Promise.reject(new Error(`Unexpected request: ${method} ${url}`));
    });

    render(
      <WorkspaceProvider>
        <AgentPage />
      </WorkspaceProvider>,
    );

    await screen.findByRole("option", { name: "sales.csv" });

    const input = screen.getByLabelText(/ask databuddy agent/i);
    await user.type(input, "Profile my sales dataset");
    await user.click(screen.getByRole("button", { name: /^send$/i }));

    expect(
      await screen.findByText(
        /dataset sales\.csv contains 1,200 verified rows\./i,
      ),
    ).toBeInTheDocument();

    const toolButton = screen.getByRole("button", {
      name: /inspect get_dataset_profile json output/i,
    });
    expect(toolButton).toBeInTheDocument();
    await user.click(toolButton);
    expect(await screen.findByText(/"rowCount": 1200/)).toBeInTheDocument();

    await waitFor(() => {
      expect(balanceReads).toBeGreaterThanOrEqual(2);
      expect(persistedRoles).toEqual(["user", "assistant"]);
    });
  });

  it("switches between persistent sessions in the sidebar and hydrates historical messages with tool JSON", async () => {
    const user = userEvent.setup();
    const sessionA = {
      id: "66666666-6666-4666-8666-666666666666",
      userId: SAMPLE_USER.id,
      datasetId: DATASET_1.id,
      datasetName: DATASET_1.name,
      title: "Session Alpha",
      messageCount: 2,
      createdAt: "2026-02-01T00:00:00Z",
      updatedAt: "2026-02-01T02:00:00Z",
    };
    const sessionB = {
      id: "77777777-7777-4777-8777-777777777777",
      userId: SAMPLE_USER.id,
      datasetId: DATASET_1.id,
      datasetName: DATASET_1.name,
      title: "Session Beta",
      messageCount: 2,
      createdAt: "2026-02-01T00:00:00Z",
      updatedAt: "2026-02-01T01:00:00Z",
    };

    fetchMock.mockImplementation((input) => {
      const url = getRequestUrl(input);
      if (url === "/api/v1/auth/me") {
        return Promise.resolve(
          jsonResponse({
            success: true,
            status: 200,
            data: { user: SAMPLE_USER },
          }),
        );
      }
      if (url === "/api/v1/credits/balance") {
        return Promise.resolve(
          jsonResponse({
            success: true,
            status: 200,
            data: {
              userId: SAMPLE_USER.id,
              creditsBalance: 98,
              updatedAt: "2026-02-01T02:00:00Z",
            },
          }),
        );
      }
      if (url === "/api/v1/data/datasets") {
        return Promise.resolve(
          jsonResponse({
            success: true,
            status: 200,
            data: { datasets: [DATASET_1] },
          }),
        );
      }
      if (url === "/api/v1/sessions") {
        return Promise.resolve(
          jsonResponse({
            success: true,
            status: 200,
            data: { sessions: [sessionA, sessionB] },
          }),
        );
      }
      if (url === `/api/v1/sessions/${sessionA.id}`) {
        return Promise.resolve(
          jsonResponse({
            success: true,
            status: 200,
            data: {
              session: sessionA,
              messages: [
                {
                  id: "m-a-1",
                  sessionId: sessionA.id,
                  role: "user",
                  content: "Summarize Alpha",
                  toolCalls: [],
                  creditsUsed: null,
                  createdAt: "2026-02-01T02:00:00Z",
                },
                {
                  id: "m-a-2",
                  sessionId: sessionA.id,
                  role: "assistant",
                  content: "Alpha summary verified.",
                  toolCalls: [
                    {
                      toolName: "profile_dataset",
                      status: "completed",
                      summary: "Completed",
                      outputJson: { rowCount: 1200 },
                    },
                  ],
                  creditsUsed: 2,
                  createdAt: "2026-02-01T02:00:05Z",
                },
              ],
            },
          }),
        );
      }
      if (url === `/api/v1/sessions/${sessionB.id}`) {
        return Promise.resolve(
          jsonResponse({
            success: true,
            status: 200,
            data: {
              session: sessionB,
              messages: [
                {
                  id: "m-b-1",
                  sessionId: sessionB.id,
                  role: "user",
                  content: "Check Beta outliers",
                  toolCalls: [],
                  creditsUsed: null,
                  createdAt: "2026-02-01T01:00:00Z",
                },
                {
                  id: "m-b-2",
                  sessionId: sessionB.id,
                  role: "assistant",
                  content: "Beta detected 3 outliers.",
                  toolCalls: [
                    {
                      toolName: "detect_outliers",
                      status: "completed",
                      summary: "Completed",
                      outputJson: { outlierCount: 3 },
                    },
                  ],
                  creditsUsed: 2,
                  createdAt: "2026-02-01T01:00:05Z",
                },
              ],
            },
          }),
        );
      }
      return Promise.reject(new Error(`Unexpected URL: ${url}`));
    });

    render(
      <WorkspaceProvider>
        <WorkspaceShell>
          <AgentPage />
        </WorkspaceShell>
      </WorkspaceProvider>,
    );

    expect(
      await screen.findByText("Alpha summary verified."),
    ).toBeInTheDocument();

    const sidebarList = screen.getByRole("list", {
      name: /agent chat sessions/i,
    });
    await user.click(within(sidebarList).getByText("Session Beta"));

    expect(
      await screen.findByText("Beta detected 3 outliers."),
    ).toBeInTheDocument();
    const betaToolChip = screen.getByRole("button", {
      name: /inspect detect_outliers json output/i,
    });
    await user.click(betaToolChip);
    expect(await screen.findByText(/"outlierCount": 3/)).toBeInTheDocument();
  });

  it("renders credits AlertBanner and disables Send on 402 INSUFFICIENT_CREDITS", async () => {
    const user = userEvent.setup();
    let balance = 10;
    const sessionId = "88888888-8888-4888-8888-888888888888";
    const activeSession = {
      id: sessionId,
      userId: SAMPLE_USER.id,
      datasetId: DATASET_1.id,
      datasetName: DATASET_1.name,
      title: "New Chat",
      messageCount: 0,
      createdAt: "2026-02-01T00:00:00Z",
      updatedAt: "2026-02-01T00:00:00Z",
    };

    fetchMock.mockImplementation((input, init) => {
      const url = getRequestUrl(input);
      const method = (init?.method ?? "GET").toUpperCase();

      if (url === "/api/v1/auth/me") {
        return Promise.resolve(
          jsonResponse({
            success: true,
            status: 200,
            data: { user: { ...SAMPLE_USER, creditsBalance: balance } },
          }),
        );
      }
      if (url === "/api/v1/credits/balance") {
        return Promise.resolve(
          jsonResponse({
            success: true,
            status: 200,
            data: {
              userId: SAMPLE_USER.id,
              creditsBalance: balance,
              updatedAt: "2026-02-01T00:00:00Z",
            },
          }),
        );
      }
      if (url === "/api/v1/sessions" && method === "GET") {
        return Promise.resolve(
          jsonResponse({
            success: true,
            status: 200,
            data: { sessions: [] },
          }),
        );
      }
      if (url === "/api/v1/sessions" && method === "POST") {
        return Promise.resolve(
          jsonResponse(
            {
              success: true,
              status: 201,
              data: activeSession,
            },
            201,
          ),
        );
      }
      if (
        url === `/api/v1/sessions/${sessionId}/messages` &&
        method === "POST"
      ) {
        return Promise.resolve(
          jsonResponse(
            {
              success: true,
              status: 201,
              data: {
                message: {
                  id: "m-1",
                  sessionId,
                  role: "user",
                  content: "Check outliers",
                  toolCalls: [],
                  creditsUsed: null,
                  createdAt: "2026-02-01T00:01:00Z",
                },
                session: {
                  ...activeSession,
                  title: "Check outliers",
                  messageCount: 1,
                },
              },
            },
            201,
          ),
        );
      }
      if (url === "/api/v1/data/datasets") {
        return Promise.resolve(
          jsonResponse({
            success: true,
            status: 200,
            data: { datasets: [DATASET_1] },
          }),
        );
      }
      if (url === "/api/agent/chat") {
        balance = 0;
        return Promise.resolve(
          jsonResponse(
            {
              success: false,
              status: 402,
              code: "INSUFFICIENT_CREDITS",
              message: "Insufficient AI credits to complete this request.",
            },
            402,
          ),
        );
      }
      return Promise.reject(new Error(`Unexpected request: ${method} ${url}`));
    });

    render(
      <WorkspaceProvider>
        <AgentPage />
      </WorkspaceProvider>,
    );

    await screen.findByRole("option", { name: "sales.csv" });

    await user.type(
      screen.getByLabelText(/ask databuddy agent/i),
      "Check outliers",
    );
    await user.click(screen.getByRole("button", { name: /^send$/i }));

    const alert = await screen.findByRole("alert");
    expect(alert).toHaveAttribute("data-tone", "credits");
    expect(alert).toHaveTextContent(/ai credits exhausted/i);
    expect(screen.getByRole("button", { name: /^send$/i })).toBeDisabled();
  });
});

describe("DataPage (/data)", () => {
  const fetchMock = vi.fn<typeof fetch>();

  beforeEach(() => {
    mockPush.mockReset();
    mockReplace.mockReset();
    mockSearchParams = new URLSearchParams();
    fetchMock.mockReset();
    vi.stubGlobal("fetch", fetchMock);
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("uploads a CSV via FileDropzone, displays it in DataTable, and routes to /statistics?datasetId=...", async () => {
    const user = userEvent.setup();
    let storedDatasets: (typeof DATASET_1)[] = [];

    fetchMock.mockImplementation((input, init) => {
      const url = getRequestUrl(input);
      const method = (init?.method ?? "GET").toUpperCase();

      if (url === "/api/v1/data/datasets" && method === "GET") {
        return Promise.resolve(
          jsonResponse({
            success: true,
            status: 200,
            data: { datasets: storedDatasets },
          }),
        );
      }
      if (url === "/api/v1/data/upload" && method === "POST") {
        storedDatasets = [DATASET_1];
        return Promise.resolve(
          jsonResponse(
            {
              success: true,
              status: 201,
              data: DATASET_1,
            },
            201,
          ),
        );
      }
      return Promise.reject(new Error(`Unexpected request: ${method} ${url}`));
    });

    render(<DataPage />);

    await screen.findByText(/no datasets yet/i);

    const fileInput = screen.getByLabelText(/drop a csv or parquet file here/i);
    const csvFile = new File(["revenue,cost\n100,40\n"], "sales.csv", {
      type: "text/csv",
    });

    await user.upload(fileInput, csvFile);

    expect(await screen.findByText("Dataset uploaded")).toBeInTheDocument();
    const table = screen.getByRole("table", { name: /datasets table/i });
    expect(within(table).getByText("sales.csv")).toBeInTheDocument();

    await user.click(
      within(table).getByRole("button", { name: /open in statistics/i }),
    );
    expect(mockPush).toHaveBeenCalledWith(
      `/statistics?datasetId=${encodeURIComponent(DATASET_1.id)}`,
    );
  });

  it("toggles between S3 and SQL tabs, clears secrets on submit, and displays structured error banner", async () => {
    const user = userEvent.setup();

    fetchMock.mockImplementation((input, init) => {
      const url = getRequestUrl(input);
      const method = (init?.method ?? "GET").toUpperCase();

      if (url === "/api/v1/data/datasets" && method === "GET") {
        return Promise.resolve(
          jsonResponse({
            success: true,
            status: 200,
            data: { datasets: [] },
          }),
        );
      }
      if (url === "/api/v1/data/connect/sql" && method === "POST") {
        return Promise.resolve(
          jsonResponse(
            {
              success: false,
              status: 400,
              code: "BAD_REQUEST",
              message: "Blocked private or loopback host (SSRF protection).",
            },
            400,
          ),
        );
      }
      return Promise.reject(new Error(`Unexpected request: ${method} ${url}`));
    });

    render(<DataPage />);

    expect(
      screen.getByRole("tab", {
        name: /object storage \(s3 \/ r2 \/ minio\)/i,
      }),
    ).toHaveAttribute("aria-selected", "true");
    expect(screen.getByLabelText(/secret access key/i)).toBeInTheDocument();

    const sqlTab = screen.getByRole("tab", { name: /sql database/i });
    await user.click(sqlTab);
    expect(sqlTab).toHaveAttribute("aria-selected", "true");

    await user.type(screen.getByLabelText(/^dataset name/i), "Internal DB");
    const uriInput = screen.getByLabelText(/connection uri/i);
    await user.type(uriInput, "postgres://user:secret@127.0.0.1:5432/app");
    await user.type(screen.getByLabelText(/table name/i), "orders");

    await user.click(
      screen.getByRole("button", { name: /connect sql table/i }),
    );

    expect(uriInput).toHaveValue("");
    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent(
      /blocked private or loopback host \(ssrf protection\)\./i,
    );
  });
});

describe("StatisticsPage (/statistics)", () => {
  const fetchMock = vi.fn<typeof fetch>();

  beforeEach(() => {
    mockPush.mockReset();
    mockReplace.mockReset();
    mockSearchParams = new URLSearchParams(`datasetId=${DATASET_1.id}`);
    fetchMock.mockReset();
    vi.stubGlobal("fetch", fetchMock);
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("renders overview StatMetricCards, column stats, SolidBarChart, CorrelationMatrix, Cleaning Drawer DiffPreviewTable, Revert, and Export", async () => {
    const user = userEvent.setup();
    let hasCleanedRegion = false;

    const cleaningPreview = {
      datasetId: DATASET_1.id,
      columnName: "region",
      sidecarId: "33333333-3333-4333-8333-333333333333",
      transform: "trim_whitespace" as const,
      changedRowCount: 2,
      totalRowsSampled: 3,
      rows: [
        { rowId: 1, rawValue: "  West ", cleanedValue: "West", changed: true },
        { rowId: 2, rawValue: "East", cleanedValue: "East", changed: false },
      ],
    };

    const activeSidecar = {
      id: cleaningPreview.sidecarId,
      datasetId: DATASET_1.id,
      columnName: "region",
      transform: "trim_whitespace" as const,
      storageKey: "users/1/datasets/2/sidecars/region.parquet",
      active: true,
      createdAt: "2026-02-01T01:00:00Z",
    };

    fetchMock.mockImplementation((input, init) => {
      const url = getRequestUrl(input);
      const method = (init?.method ?? "GET").toUpperCase();

      if (url === "/api/v1/data/datasets" && method === "GET") {
        return Promise.resolve(
          jsonResponse({
            success: true,
            status: 200,
            data: { datasets: [DATASET_1] },
          }),
        );
      }
      if (url === `/api/v1/statistics/${DATASET_1.id}/profile`) {
        return Promise.resolve(
          jsonResponse({
            success: true,
            status: 200,
            data: {
              ...SAMPLE_PROFILE,
              schema: SAMPLE_PROFILE.schema.map((field) =>
                field.name === "region"
                  ? { ...field, hasActiveCleaning: hasCleanedRegion }
                  : field,
              ),
            },
          }),
        );
      }
      if (url === `/api/v1/statistics/${DATASET_1.id}/correlations`) {
        return Promise.resolve(
          jsonResponse({
            success: true,
            status: 200,
            data: SAMPLE_CORRELATIONS,
          }),
        );
      }
      if (url === `/api/v1/cleaning/${DATASET_1.id}/sidecars`) {
        return Promise.resolve(
          jsonResponse({
            success: true,
            status: 200,
            data: { sidecars: hasCleanedRegion ? [activeSidecar] : [] },
          }),
        );
      }
      if (url === `/api/v1/cleaning/${DATASET_1.id}/history`) {
        return Promise.resolve(
          jsonResponse({
            success: true,
            status: 200,
            data: {
              datasetId: DATASET_1.id,
              headCommitVersion: hasCleanedRegion ? 1 : 0,
              commits: [],
              sidecars: hasCleanedRegion ? [activeSidecar] : [],
            },
          }),
        );
      }
      if (
        url.startsWith(`/api/v1/statistics/${DATASET_1.id}/columns/revenue`)
      ) {
        return Promise.resolve(
          jsonResponse({
            success: true,
            status: 200,
            data: REVENUE_STATS,
          }),
        );
      }
      if (url.startsWith(`/api/v1/statistics/${DATASET_1.id}/columns/region`)) {
        return Promise.resolve(
          jsonResponse({
            success: true,
            status: 200,
            data: {
              datasetId: DATASET_1.id,
              columnName: "region",
              arrowType: "Utf8",
              category: "string",
              totalCount: 1200,
              nullCount: 0,
              nullPercent: 0,
              distinctCount: 4,
              topValues: [{ value: "West", count: 500, percent: 41.7 }],
              numeric: null,
            },
          }),
        );
      }
      if (url === "/api/v1/cleaning/apply" && method === "POST") {
        hasCleanedRegion = true;
        return Promise.resolve(
          jsonResponse({
            success: true,
            status: 200,
            data: {
              sidecar: activeSidecar,
              preview: cleaningPreview,
            },
          }),
        );
      }
      if (url.startsWith(`/api/v1/cleaning/${DATASET_1.id}/preview/region`)) {
        return Promise.resolve(
          jsonResponse({
            success: true,
            status: 200,
            data: cleaningPreview,
          }),
        );
      }
      if (url === "/api/v1/cleaning/revert" && method === "POST") {
        hasCleanedRegion = false;
        return Promise.resolve(
          jsonResponse({
            success: true,
            status: 200,
            data: {
              reverted: true,
              datasetId: DATASET_1.id,
              columnName: "region",
            },
          }),
        );
      }
      if (url === `/api/v1/data/${DATASET_1.id}/export` && method === "POST") {
        return Promise.resolve(
          jsonResponse(
            {
              success: true,
              status: 201,
              data: {
                datasetId: DATASET_1.id,
                exportKey: `users/${SAMPLE_USER.id}/datasets/${DATASET_1.id}/exports/44444444-4444-4444-8444-444444444444.parquet`,
                sizeBytes: 4096,
                sha256Checksum: "deadbeef1234567890",
                createdAt: "2026-02-01T02:00:00Z",
              },
            },
            201,
          ),
        );
      }
      return Promise.reject(new Error(`Unexpected request: ${method} ${url}`));
    });

    render(<StatisticsPage />);

    // Overview StatMetricCards
    expect(await screen.findByText("1,200")).toBeInTheDocument();
    expect(screen.getByText("2.5%")).toBeInTheDocument();

    // Column statistics, outlier badge, SolidBarChart, CorrelationMatrix
    expect(await screen.findByText("3 outliers")).toBeInTheDocument();
    expect(
      screen.getByRole("img", { name: /top values \(revenue\)/i }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("table", { name: /pairwise correlations/i }),
    ).toBeInTheDocument();
    expect(screen.getAllByText("0.84")).toHaveLength(2);

    // Open Cleaning Drawer for "region" column
    const schemaTable = screen.getByRole("table", {
      name: /schema and column statistics table/i,
    });
    const regionRow = within(schemaTable).getByText("region").closest("tr");
    expect(regionRow).not.toBeNull();
    if (regionRow !== null) {
      await user.click(
        within(regionRow).getByRole("button", { name: /clean column/i }),
      );
    }

    const drawer = await screen.findByRole("dialog", {
      name: /clean column: region/i,
    });

    // Apply non-destructive cleaning -> renders DiffPreviewTable
    await user.click(
      within(drawer).getByRole("button", {
        name: /apply non-destructive cleaning/i,
      }),
    );

    const diffTable = await within(drawer).findByRole("table", {
      name: /raw vs cleaned diff preview for region/i,
    });
    expect(within(diffTable).getAllByText("West")).toHaveLength(2);
    expect(within(diffTable).getByText("Changed")).toBeInTheDocument();
    expect(within(drawer).getByText("2 changed")).toBeInTheDocument();

    // Revert to Raw
    const revertButton = await within(drawer).findByRole("button", {
      name: /revert to raw/i,
    });
    await user.click(revertButton);

    await waitFor(() => {
      expect(
        within(drawer).queryByRole("table", {
          name: /raw vs cleaned diff preview for region/i,
        }),
      ).not.toBeInTheDocument();
    });

    await user.click(within(drawer).getByRole("button", { name: /^close$/i }));

    // Opt-in Export Clean Parquet
    await user.click(
      screen.getByRole("button", { name: /export clean parquet/i }),
    );

    const downloadLink = await screen.findByRole("link", {
      name: /download parquet/i,
    });
    expect(downloadLink).toHaveAttribute(
      "href",
      `/api/v1/data/${DATASET_1.id}/export/44444444-4444-4444-8444-444444444444`,
    );
    expect(screen.getByText("Clean Parquet exported")).toBeInTheDocument();
  });

  it("renders Column Version History in CleaningDrawer, previews v1, restores v1, and surfaces 422 row-filter conflicts in AlertBanner", async () => {
    const user = userEvent.setup();
    const previewRequests: string[] = [];
    const restoreColumnBodies: unknown[] = [];
    let simulateConflict = false;

    const regionV1 = {
      id: "33333333-3333-4333-8333-333333333301",
      datasetId: DATASET_1.id,
      columnName: "region",
      transform: "trim_whitespace" as const,
      storageKey: "users/1/datasets/2/sidecars/region_v1.parquet",
      active: false,
      columnVersion: 1,
      parentColumnVersion: 0,
      paramsJson: "{}",
      isRowFilter: false,
      createdCommitVersion: 1,
      createdAt: "2026-02-01T01:00:00Z",
    };

    const regionV2 = {
      id: "33333333-3333-4333-8333-333333333302",
      datasetId: DATASET_1.id,
      columnName: "region",
      transform: "drop_null_rows" as const,
      storageKey: "users/1/datasets/2/sidecars/region_v2.parquet",
      active: true,
      columnVersion: 2,
      parentColumnVersion: 1,
      paramsJson: "{}",
      isRowFilter: true,
      createdCommitVersion: 2,
      createdAt: "2026-02-01T01:05:00Z",
    };

    const previewV1 = {
      datasetId: DATASET_1.id,
      columnName: "region",
      sidecarId: regionV1.id,
      transform: "trim_whitespace" as const,
      changedRowCount: 1,
      totalRowsSampled: 2,
      rows: [
        { rowId: 1, rawValue: "  West ", cleanedValue: "West", changed: true },
      ],
    };

    const previewV2 = {
      datasetId: DATASET_1.id,
      columnName: "region",
      sidecarId: regionV2.id,
      transform: "drop_null_rows" as const,
      changedRowCount: 2,
      totalRowsSampled: 3,
      rows: [
        {
          rowId: 1,
          rawValue: "  West ",
          cleanedValue: "  West ",
          changed: false,
        },
      ],
    };

    fetchMock.mockImplementation((input, init) => {
      const url = getRequestUrl(input);
      const method = (init?.method ?? "GET").toUpperCase();

      if (url === "/api/v1/data/datasets" && method === "GET") {
        return Promise.resolve(
          jsonResponse({
            success: true,
            status: 200,
            data: { datasets: [DATASET_1] },
          }),
        );
      }
      if (url === `/api/v1/statistics/${DATASET_1.id}/profile`) {
        return Promise.resolve(
          jsonResponse({
            success: true,
            status: 200,
            data: {
              ...SAMPLE_PROFILE,
              schema: SAMPLE_PROFILE.schema.map((field) =>
                field.name === "region"
                  ? { ...field, hasActiveCleaning: true }
                  : field,
              ),
            },
          }),
        );
      }
      if (url === `/api/v1/statistics/${DATASET_1.id}/correlations`) {
        return Promise.resolve(
          jsonResponse({
            success: true,
            status: 200,
            data: SAMPLE_CORRELATIONS,
          }),
        );
      }
      if (url === `/api/v1/cleaning/${DATASET_1.id}/sidecars`) {
        return Promise.resolve(
          jsonResponse({
            success: true,
            status: 200,
            data: { sidecars: [regionV1, regionV2] },
          }),
        );
      }
      if (url === `/api/v1/cleaning/${DATASET_1.id}/history`) {
        return Promise.resolve(
          jsonResponse({
            success: true,
            status: 200,
            data: {
              datasetId: DATASET_1.id,
              headCommitVersion: 2,
              commits: [
                {
                  id: "cm-2",
                  datasetId: DATASET_1.id,
                  commitVersion: 2,
                  parentCommitVersion: 1,
                  action: "APPLY_CLEAN",
                  targetColumn: "region",
                  sidecarId: regionV2.id,
                  restoredFromCommit: null,
                  restoredFromColumnVersion: null,
                  summaryJson: "{}",
                  createdAt: "2026-02-01T01:05:00Z",
                  columns: [
                    {
                      columnName: "region",
                      sidecarId: regionV2.id,
                      columnVersion: 2,
                      isRowFilter: true,
                      appliedAtCommit: 2,
                    },
                  ],
                },
                {
                  id: "cm-1",
                  datasetId: DATASET_1.id,
                  commitVersion: 1,
                  parentCommitVersion: 0,
                  action: "APPLY_CLEAN",
                  targetColumn: "region",
                  sidecarId: regionV1.id,
                  restoredFromCommit: null,
                  restoredFromColumnVersion: null,
                  summaryJson: "{}",
                  createdAt: "2026-02-01T01:00:00Z",
                  columns: [
                    {
                      columnName: "region",
                      sidecarId: regionV1.id,
                      columnVersion: 1,
                      isRowFilter: false,
                      appliedAtCommit: 1,
                    },
                  ],
                },
              ],
              sidecars: [regionV1, regionV2],
            },
          }),
        );
      }
      if (
        url.startsWith(`/api/v1/statistics/${DATASET_1.id}/columns/revenue`)
      ) {
        return Promise.resolve(
          jsonResponse({ success: true, status: 200, data: REVENUE_STATS }),
        );
      }
      if (url.startsWith(`/api/v1/statistics/${DATASET_1.id}/columns/region`)) {
        return Promise.resolve(
          jsonResponse({
            success: true,
            status: 200,
            data: {
              datasetId: DATASET_1.id,
              columnName: "region",
              arrowType: "Utf8",
              category: "string",
              totalCount: 1200,
              nullCount: 0,
              nullPercent: 0,
              distinctCount: 4,
              topValues: [{ value: "West", count: 500, percent: 41.7 }],
              numeric: null,
            },
          }),
        );
      }
      if (url.startsWith(`/api/v1/cleaning/${DATASET_1.id}/preview/region`)) {
        previewRequests.push(url);
        const isV1 = url.includes("version=1");
        return Promise.resolve(
          jsonResponse({
            success: true,
            status: 200,
            data: isV1 ? previewV1 : previewV2,
          }),
        );
      }
      if (url === "/api/v1/cleaning/restore-column" && method === "POST") {
        const parsed =
          typeof init?.body === "string"
            ? (JSON.parse(init.body) as unknown)
            : null;
        restoreColumnBodies.push(parsed);
        if (simulateConflict) {
          return Promise.resolve(
            jsonResponse(
              {
                success: false,
                status: 422,
                code: "UNPROCESSABLE_ENTITY",
                message:
                  "Cannot restore a row-filtering column independently while other cleaned columns depend on its row set. Use restore-commit to roll back the full dataset snapshot safely.",
              },
              422,
            ),
          );
        }
        return Promise.resolve(
          jsonResponse({
            success: true,
            status: 200,
            data: {
              restored: true,
              datasetId: DATASET_1.id,
              columnName: "region",
              targetColumnVersion: 1,
              commit: {
                id: "cm-3",
                datasetId: DATASET_1.id,
                commitVersion: 3,
                parentCommitVersion: 2,
                action: "RESTORE_COLUMN",
                targetColumn: "region",
                sidecarId: regionV1.id,
                restoredFromCommit: null,
                restoredFromColumnVersion: 1,
                summaryJson: "{}",
                createdAt: "2026-02-01T01:10:00Z",
                columns: [
                  {
                    columnName: "region",
                    sidecarId: regionV1.id,
                    columnVersion: 1,
                    isRowFilter: false,
                    appliedAtCommit: 1,
                  },
                ],
              },
            },
          }),
        );
      }
      return Promise.reject(new Error(`Unexpected request: ${method} ${url}`));
    });

    render(<StatisticsPage />);

    const schemaTable = await screen.findByRole("table", {
      name: /schema and column statistics table/i,
    });
    const regionRow = within(schemaTable).getByText("region").closest("tr");
    expect(regionRow).not.toBeNull();
    if (regionRow !== null) {
      await user.click(
        within(regionRow).getByRole("button", { name: /clean column/i }),
      );
    }

    const drawer = await screen.findByRole("dialog", {
      name: /clean column: region/i,
    });

    expect(
      within(drawer).getByText("Column Version History"),
    ).toBeInTheDocument();
    expect(within(drawer).getByText("Row filter")).toBeInTheDocument();
    expect(within(drawer).getByText("Active")).toBeInTheDocument();

    // Preview historical v1
    await user.click(
      within(drawer).getByRole("button", { name: /preview v1/i }),
    );
    expect(
      await within(drawer).findByText("Previewing v1"),
    ).toBeInTheDocument();
    expect(previewRequests.some((reqUrl) => reqUrl.includes("version=1"))).toBe(
      true,
    );

    // 422 row-filter conflict surfaces inside AlertBanner
    simulateConflict = true;
    await user.click(
      within(drawer).getByRole("button", { name: /restore v1/i }),
    );
    const conflictAlert = await within(drawer).findByRole("alert");
    expect(conflictAlert).toHaveTextContent(/use restore-commit/i);

    // Successful restore v1 invokes POST /api/v1/cleaning/restore-column
    simulateConflict = false;
    await user.click(
      within(drawer).getByRole("button", { name: /restore v1/i }),
    );
    await waitFor(() => {
      expect(restoreColumnBodies).toContainEqual({
        datasetId: DATASET_1.id,
        columnName: "region",
        targetColumnVersion: 1,
      });
    });
  });

  it("renders Dataset Commit Log and restores past commits and raw base (v0) via restore-commit", async () => {
    const user = userEvent.setup();
    const restoreCommitBodies: unknown[] = [];

    fetchMock.mockImplementation((input, init) => {
      const url = getRequestUrl(input);
      const method = (init?.method ?? "GET").toUpperCase();

      if (url === "/api/v1/data/datasets" && method === "GET") {
        return Promise.resolve(
          jsonResponse({
            success: true,
            status: 200,
            data: { datasets: [{ ...DATASET_1, headCommitVersion: 2 }] },
          }),
        );
      }
      if (url === `/api/v1/statistics/${DATASET_1.id}/profile`) {
        return Promise.resolve(
          jsonResponse({ success: true, status: 200, data: SAMPLE_PROFILE }),
        );
      }
      if (url === `/api/v1/statistics/${DATASET_1.id}/correlations`) {
        return Promise.resolve(
          jsonResponse({
            success: true,
            status: 200,
            data: SAMPLE_CORRELATIONS,
          }),
        );
      }
      if (url === `/api/v1/cleaning/${DATASET_1.id}/sidecars`) {
        return Promise.resolve(
          jsonResponse({ success: true, status: 200, data: { sidecars: [] } }),
        );
      }
      if (url === `/api/v1/cleaning/${DATASET_1.id}/history`) {
        return Promise.resolve(
          jsonResponse({
            success: true,
            status: 200,
            data: {
              datasetId: DATASET_1.id,
              headCommitVersion: 2,
              commits: [
                {
                  id: "cm-2",
                  datasetId: DATASET_1.id,
                  commitVersion: 2,
                  parentCommitVersion: 1,
                  action: "APPLY_CLEAN",
                  targetColumn: "revenue",
                  sidecarId: "sc-2",
                  restoredFromCommit: null,
                  restoredFromColumnVersion: null,
                  summaryJson: "{}",
                  createdAt: "2026-02-01T01:05:00Z",
                  columns: [
                    {
                      columnName: "region",
                      sidecarId: "sc-1",
                      columnVersion: 1,
                      isRowFilter: false,
                      appliedAtCommit: 1,
                    },
                    {
                      columnName: "revenue",
                      sidecarId: "sc-2",
                      columnVersion: 1,
                      isRowFilter: false,
                      appliedAtCommit: 2,
                    },
                  ],
                },
                {
                  id: "cm-1",
                  datasetId: DATASET_1.id,
                  commitVersion: 1,
                  parentCommitVersion: 0,
                  action: "APPLY_CLEAN",
                  targetColumn: "region",
                  sidecarId: "sc-1",
                  restoredFromCommit: null,
                  restoredFromColumnVersion: null,
                  summaryJson: "{}",
                  createdAt: "2026-02-01T01:00:00Z",
                  columns: [
                    {
                      columnName: "region",
                      sidecarId: "sc-1",
                      columnVersion: 1,
                      isRowFilter: false,
                      appliedAtCommit: 1,
                    },
                  ],
                },
              ],
              sidecars: [],
            },
          }),
        );
      }
      if (
        url.startsWith(`/api/v1/statistics/${DATASET_1.id}/columns/revenue`)
      ) {
        return Promise.resolve(
          jsonResponse({ success: true, status: 200, data: REVENUE_STATS }),
        );
      }
      if (url === "/api/v1/cleaning/restore-commit" && method === "POST") {
        const parsed =
          typeof init?.body === "string"
            ? (JSON.parse(init.body) as { targetCommitVersion: number })
            : { targetCommitVersion: 0 };
        restoreCommitBodies.push(parsed);
        return Promise.resolve(
          jsonResponse({
            success: true,
            status: 200,
            data: {
              restored: true,
              datasetId: DATASET_1.id,
              targetCommitVersion: parsed.targetCommitVersion,
              commit: {
                id: "cm-3",
                datasetId: DATASET_1.id,
                commitVersion: 3,
                parentCommitVersion: 2,
                action: "RESTORE_COMMIT",
                targetColumn: null,
                sidecarId: null,
                restoredFromCommit: parsed.targetCommitVersion,
                restoredFromColumnVersion: null,
                summaryJson: "{}",
                createdAt: "2026-02-01T01:10:00Z",
                columns: [],
              },
            },
          }),
        );
      }
      return Promise.reject(new Error(`Unexpected request: ${method} ${url}`));
    });

    render(<StatisticsPage />);

    const commitLogSection = await screen.findByRole("region", {
      name: /dataset commit log/i,
    });
    expect(within(commitLogSection).getByText("HEAD v2")).toBeInTheDocument();
    expect(
      within(commitLogSection).getByText("2 active columns"),
    ).toBeInTheDocument();
    expect(
      within(commitLogSection).getByText("1 active column"),
    ).toBeInTheDocument();

    await user.click(
      within(commitLogSection).getByRole("button", { name: /restore v1/i }),
    );
    await waitFor(() => {
      expect(restoreCommitBodies).toContainEqual({
        datasetId: DATASET_1.id,
        targetCommitVersion: 1,
      });
    });

    await user.click(
      within(commitLogSection).getByRole("button", {
        name: /restore raw \(v0\)/i,
      }),
    );
    await waitFor(() => {
      expect(restoreCommitBodies).toContainEqual({
        datasetId: DATASET_1.id,
        targetCommitVersion: 0,
      });
    });
  });

  it("resurrects a reverted column (v1 inactive, hasActiveCleaning false) via Preview v1 and Restore v1", async () => {
    const user = userEvent.setup();
    let resurrected = false;
    const previewUrls: string[] = [];
    const restorePayloads: unknown[] = [];

    const regionV1 = {
      id: "33333333-3333-4333-8333-333333333311",
      datasetId: DATASET_1.id,
      columnName: "region",
      transform: "trim_whitespace" as const,
      storageKey: "users/1/datasets/2/sidecars/region_v1.parquet",
      active: false,
      columnVersion: 1,
      parentColumnVersion: 0,
      paramsJson: "{}",
      isRowFilter: false,
      createdCommitVersion: 1,
      createdAt: "2026-02-01T01:00:00Z",
    };

    const previewV1 = {
      datasetId: DATASET_1.id,
      columnName: "region",
      sidecarId: regionV1.id,
      transform: "trim_whitespace" as const,
      changedRowCount: 1,
      totalRowsSampled: 1,
      rows: [
        { rowId: 1, rawValue: "  West ", cleanedValue: "West", changed: true },
      ],
    };

    fetchMock.mockImplementation((input, init) => {
      const url = getRequestUrl(input);
      const method = (init?.method ?? "GET").toUpperCase();

      if (url === "/api/v1/data/datasets" && method === "GET") {
        return Promise.resolve(
          jsonResponse({
            success: true,
            status: 200,
            data: { datasets: [DATASET_1] },
          }),
        );
      }
      if (url === `/api/v1/statistics/${DATASET_1.id}/profile`) {
        return Promise.resolve(
          jsonResponse({
            success: true,
            status: 200,
            data: {
              ...SAMPLE_PROFILE,
              schema: SAMPLE_PROFILE.schema.map((field) =>
                field.name === "region"
                  ? { ...field, hasActiveCleaning: resurrected }
                  : field,
              ),
            },
          }),
        );
      }
      if (url === `/api/v1/statistics/${DATASET_1.id}/correlations`) {
        return Promise.resolve(
          jsonResponse({
            success: true,
            status: 200,
            data: SAMPLE_CORRELATIONS,
          }),
        );
      }
      if (url === `/api/v1/cleaning/${DATASET_1.id}/sidecars`) {
        return Promise.resolve(
          jsonResponse({
            success: true,
            status: 200,
            data: { sidecars: [{ ...regionV1, active: resurrected }] },
          }),
        );
      }
      if (url === `/api/v1/cleaning/${DATASET_1.id}/history`) {
        return Promise.resolve(
          jsonResponse({
            success: true,
            status: 200,
            data: {
              datasetId: DATASET_1.id,
              headCommitVersion: resurrected ? 3 : 2,
              commits: [],
              sidecars: [{ ...regionV1, active: resurrected }],
            },
          }),
        );
      }
      if (
        url.startsWith(`/api/v1/statistics/${DATASET_1.id}/columns/revenue`)
      ) {
        return Promise.resolve(
          jsonResponse({ success: true, status: 200, data: REVENUE_STATS }),
        );
      }
      if (url.startsWith(`/api/v1/statistics/${DATASET_1.id}/columns/region`)) {
        return Promise.resolve(
          jsonResponse({
            success: true,
            status: 200,
            data: {
              datasetId: DATASET_1.id,
              columnName: "region",
              arrowType: "Utf8",
              category: "string",
              totalCount: 1200,
              nullCount: 0,
              nullPercent: 0,
              distinctCount: 4,
              topValues: [{ value: "West", count: 500, percent: 41.7 }],
              numeric: null,
            },
          }),
        );
      }
      if (url.startsWith(`/api/v1/cleaning/${DATASET_1.id}/preview/region`)) {
        previewUrls.push(url);
        return Promise.resolve(
          jsonResponse({ success: true, status: 200, data: previewV1 }),
        );
      }
      if (url === "/api/v1/cleaning/restore-column" && method === "POST") {
        const parsed =
          typeof init?.body === "string"
            ? (JSON.parse(init.body) as unknown)
            : null;
        restorePayloads.push(parsed);
        resurrected = true;
        return Promise.resolve(
          jsonResponse({
            success: true,
            status: 200,
            data: {
              restored: true,
              datasetId: DATASET_1.id,
              columnName: "region",
              targetColumnVersion: 1,
              commit: {
                id: "cm-3",
                datasetId: DATASET_1.id,
                commitVersion: 3,
                parentCommitVersion: 2,
                action: "RESTORE_COLUMN",
                targetColumn: "region",
                sidecarId: regionV1.id,
                restoredFromCommit: null,
                restoredFromColumnVersion: 1,
                summaryJson: "{}",
                createdAt: "2026-02-01T01:10:00Z",
                columns: [
                  {
                    columnName: "region",
                    sidecarId: regionV1.id,
                    columnVersion: 1,
                    isRowFilter: false,
                    appliedAtCommit: 1,
                  },
                ],
              },
            },
          }),
        );
      }
      return Promise.reject(new Error(`Unexpected request: ${method} ${url}`));
    });

    render(<StatisticsPage />);

    const schemaTable = await screen.findByRole("table", {
      name: /schema and column statistics table/i,
    });
    const regionRow = within(schemaTable).getByText("region").closest("tr");
    expect(regionRow).not.toBeNull();
    if (regionRow !== null) {
      await user.click(
        within(regionRow).getByRole("button", { name: /clean column/i }),
      );
    }

    const drawer = await screen.findByRole("dialog", {
      name: /clean column: region/i,
    });

    // Reverted column still lists v1 with Preview and Restore v1 buttons (no Active badge yet)
    expect(
      within(drawer).getByText("Column Version History"),
    ).toBeInTheDocument();
    expect(within(drawer).queryByText("Active")).not.toBeInTheDocument();

    // Preview v1 works even when activeSidecar == null
    await user.click(
      within(drawer).getByRole("button", { name: /preview v1/i }),
    );
    expect(
      await within(drawer).findByText("Previewing v1"),
    ).toBeInTheDocument();
    expect(previewUrls.some((u) => u.includes("version=1"))).toBe(true);

    // Restore v1 resurrects the reverted sidecar
    await user.click(
      within(drawer).getByRole("button", { name: /restore v1/i }),
    );
    await waitFor(() => {
      expect(restorePayloads).toContainEqual({
        datasetId: DATASET_1.id,
        columnName: "region",
        targetColumnVersion: 1,
      });
    });
    expect(await within(drawer).findByText("Active")).toBeInTheDocument();
  });

  it("surfaces restoreDatasetCommit 500 error and getDatasetHistory 500 error in AlertBanner without crashing", async () => {
    const user = userEvent.setup();

    // Part A: restoreDatasetCommit fails with 500 -> AlertBanner rendered inside commit log
    fetchMock.mockImplementation((input, init) => {
      const url = getRequestUrl(input);
      const method = (init?.method ?? "GET").toUpperCase();

      if (url === "/api/v1/data/datasets" && method === "GET") {
        return Promise.resolve(
          jsonResponse({
            success: true,
            status: 200,
            data: { datasets: [DATASET_1] },
          }),
        );
      }
      if (url === `/api/v1/statistics/${DATASET_1.id}/profile`) {
        return Promise.resolve(
          jsonResponse({ success: true, status: 200, data: SAMPLE_PROFILE }),
        );
      }
      if (url === `/api/v1/statistics/${DATASET_1.id}/correlations`) {
        return Promise.resolve(
          jsonResponse({
            success: true,
            status: 200,
            data: SAMPLE_CORRELATIONS,
          }),
        );
      }
      if (url === `/api/v1/cleaning/${DATASET_1.id}/sidecars`) {
        return Promise.resolve(
          jsonResponse({ success: true, status: 200, data: { sidecars: [] } }),
        );
      }
      if (url === `/api/v1/cleaning/${DATASET_1.id}/history`) {
        return Promise.resolve(
          jsonResponse({
            success: true,
            status: 200,
            data: {
              datasetId: DATASET_1.id,
              headCommitVersion: 1,
              commits: [
                {
                  id: "cm-1",
                  datasetId: DATASET_1.id,
                  commitVersion: 1,
                  parentCommitVersion: 0,
                  action: "APPLY_CLEAN",
                  targetColumn: "region",
                  sidecarId: "sc-1",
                  restoredFromCommit: null,
                  restoredFromColumnVersion: null,
                  summaryJson: "{}",
                  createdAt: "2026-02-01T01:00:00Z",
                  columns: [],
                },
              ],
              sidecars: [],
            },
          }),
        );
      }
      if (
        url.startsWith(`/api/v1/statistics/${DATASET_1.id}/columns/revenue`)
      ) {
        return Promise.resolve(
          jsonResponse({ success: true, status: 200, data: REVENUE_STATS }),
        );
      }
      if (url === "/api/v1/cleaning/restore-commit" && method === "POST") {
        return Promise.resolve(
          jsonResponse(
            {
              success: false,
              status: 500,
              code: "INTERNAL_ERROR",
              message: "Commit snapshot storage unavailable.",
            },
            500,
          ),
        );
      }
      return Promise.reject(new Error(`Unexpected request: ${method} ${url}`));
    });

    const firstRender = render(<StatisticsPage />);
    const commitLogSection = await screen.findByRole("region", {
      name: /dataset commit log/i,
    });
    await user.click(
      within(commitLogSection).getByRole("button", {
        name: /restore raw \(v0\)/i,
      }),
    );
    const restoreAlert = await within(commitLogSection).findByRole("alert");
    expect(restoreAlert).toHaveTextContent(
      /commit snapshot storage unavailable/i,
    );
    firstRender.unmount();

    // Part B: getDatasetHistory fails with 500 -> AlertBanner MUST surface error instead of silently vanishing!
    fetchMock.mockImplementation((input, init) => {
      const url = getRequestUrl(input);
      const method = (init?.method ?? "GET").toUpperCase();

      if (url === "/api/v1/data/datasets" && method === "GET") {
        return Promise.resolve(
          jsonResponse({
            success: true,
            status: 200,
            data: { datasets: [DATASET_1] },
          }),
        );
      }
      if (url === `/api/v1/statistics/${DATASET_1.id}/profile`) {
        return Promise.resolve(
          jsonResponse({ success: true, status: 200, data: SAMPLE_PROFILE }),
        );
      }
      if (url === `/api/v1/statistics/${DATASET_1.id}/correlations`) {
        return Promise.resolve(
          jsonResponse({
            success: true,
            status: 200,
            data: SAMPLE_CORRELATIONS,
          }),
        );
      }
      if (url === `/api/v1/cleaning/${DATASET_1.id}/sidecars`) {
        return Promise.resolve(
          jsonResponse({ success: true, status: 200, data: { sidecars: [] } }),
        );
      }
      if (url === `/api/v1/cleaning/${DATASET_1.id}/history`) {
        return Promise.resolve(
          jsonResponse(
            {
              success: false,
              status: 500,
              code: "INTERNAL_ERROR",
              message: "Commit log service unavailable.",
            },
            500,
          ),
        );
      }
      if (
        url.startsWith(`/api/v1/statistics/${DATASET_1.id}/columns/revenue`)
      ) {
        return Promise.resolve(
          jsonResponse({ success: true, status: 200, data: REVENUE_STATS }),
        );
      }
      return Promise.reject(new Error(`Unexpected request: ${method} ${url}`));
    });

    render(<StatisticsPage />);
    expect(await screen.findByText("1,200")).toBeInTheDocument();
    const historyAlert = await screen.findByRole("alert");
    expect(historyAlert).toHaveTextContent(/commit log service unavailable/i);
  });

  it("ignores stale in-flight historical preview response after switching columns in CleaningDrawer", async () => {
    const user = userEvent.setup();
    let resolveSlowRegionPreview: ((resp: Response) => void) | null = null;

    const regionV1 = {
      id: "33333333-3333-4333-8333-333333333321",
      datasetId: DATASET_1.id,
      columnName: "region",
      transform: "trim_whitespace" as const,
      storageKey: "users/1/datasets/2/sidecars/region_v1.parquet",
      active: false,
      columnVersion: 1,
      parentColumnVersion: 0,
      paramsJson: "{}",
      isRowFilter: false,
      createdCommitVersion: 1,
      createdAt: "2026-02-01T01:00:00Z",
    };

    fetchMock.mockImplementation((input, init) => {
      const url = getRequestUrl(input);
      const method = (init?.method ?? "GET").toUpperCase();

      if (url === "/api/v1/data/datasets" && method === "GET") {
        return Promise.resolve(
          jsonResponse({
            success: true,
            status: 200,
            data: { datasets: [DATASET_1] },
          }),
        );
      }
      if (url === `/api/v1/statistics/${DATASET_1.id}/profile`) {
        return Promise.resolve(
          jsonResponse({ success: true, status: 200, data: SAMPLE_PROFILE }),
        );
      }
      if (url === `/api/v1/statistics/${DATASET_1.id}/correlations`) {
        return Promise.resolve(
          jsonResponse({
            success: true,
            status: 200,
            data: SAMPLE_CORRELATIONS,
          }),
        );
      }
      if (url === `/api/v1/cleaning/${DATASET_1.id}/sidecars`) {
        return Promise.resolve(
          jsonResponse({
            success: true,
            status: 200,
            data: { sidecars: [regionV1] },
          }),
        );
      }
      if (url === `/api/v1/cleaning/${DATASET_1.id}/history`) {
        return Promise.resolve(
          jsonResponse({
            success: true,
            status: 200,
            data: {
              datasetId: DATASET_1.id,
              headCommitVersion: 1,
              commits: [],
              sidecars: [regionV1],
            },
          }),
        );
      }
      if (
        url.startsWith(`/api/v1/statistics/${DATASET_1.id}/columns/revenue`)
      ) {
        return Promise.resolve(
          jsonResponse({ success: true, status: 200, data: REVENUE_STATS }),
        );
      }
      if (url.startsWith(`/api/v1/statistics/${DATASET_1.id}/columns/region`)) {
        return Promise.resolve(
          jsonResponse({
            success: true,
            status: 200,
            data: {
              datasetId: DATASET_1.id,
              columnName: "region",
              arrowType: "Utf8",
              category: "string",
              totalCount: 1200,
              nullCount: 0,
              nullPercent: 0,
              distinctCount: 4,
              topValues: [{ value: "West", count: 500, percent: 41.7 }],
              numeric: null,
            },
          }),
        );
      }
      if (url.startsWith(`/api/v1/cleaning/${DATASET_1.id}/preview/region`)) {
        return new Promise<Response>((resolve) => {
          resolveSlowRegionPreview = resolve;
        });
      }
      return Promise.reject(new Error(`Unexpected request: ${method} ${url}`));
    });

    render(<StatisticsPage />);

    const schemaTable = await screen.findByRole("table", {
      name: /schema and column statistics table/i,
    });

    // Open drawer for `region` and kick off slow Preview v1
    const regionRow = within(schemaTable).getByText("region").closest("tr");
    expect(regionRow).not.toBeNull();
    if (regionRow !== null) {
      await user.click(
        within(regionRow).getByRole("button", { name: /clean column/i }),
      );
    }
    const regionDrawer = await screen.findByRole("dialog", {
      name: /clean column: region/i,
    });
    await user.click(
      within(regionDrawer).getByRole("button", { name: /preview v1/i }),
    );
    expect(resolveSlowRegionPreview).not.toBeNull();

    // Immediately close `region` drawer and open `revenue` drawer while `region` preview is still in-flight
    await user.click(
      within(regionDrawer).getByRole("button", { name: /^close$/i }),
    );
    const revenueRow = within(schemaTable).getByText("revenue").closest("tr");
    expect(revenueRow).not.toBeNull();
    if (revenueRow !== null) {
      await user.click(
        within(revenueRow).getByRole("button", { name: /clean column/i }),
      );
    }
    const revenueDrawer = await screen.findByRole("dialog", {
      name: /clean column: revenue/i,
    });

    // Now resolve the stale `region` v1 preview -> MUST NOT render `region`'s diff table inside `revenue` drawer!
    const triggerResolve = resolveSlowRegionPreview as
      ((resp: Response) => void) | null;
    triggerResolve?.(
      jsonResponse({
        success: true,
        status: 200,
        data: {
          datasetId: DATASET_1.id,
          columnName: "region",
          sidecarId: regionV1.id,
          transform: "trim_whitespace",
          changedRowCount: 1,
          totalRowsSampled: 1,
          rows: [
            {
              rowId: 1,
              rawValue: "  STALE_REGION ",
              cleanedValue: "STALE_REGION",
              changed: true,
            },
          ],
        },
      }),
    );

    await waitFor(() => {
      expect(
        within(revenueDrawer).queryByText("STALE_REGION"),
      ).not.toBeInTheDocument();
    });
    expect(
      within(revenueDrawer).queryByRole("table", {
        name: /raw vs cleaned diff preview for region/i,
      }),
    ).not.toBeInTheDocument();
  });
});
