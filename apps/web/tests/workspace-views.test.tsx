import "@testing-library/jest-dom/vitest";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { createUIMessageStream, createUIMessageStreamResponse } from "ai";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import AgentPage from "@/app/(workspace)/agent/page";
import DataPage from "@/app/(workspace)/data/page";
import StatisticsPage from "@/app/(workspace)/statistics/page";
import { WorkspaceProvider } from "@/features/workspace/WorkspaceProvider";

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

  it("renders empty state CTA 'Add / Connect Data' and navigates to /data on click", async () => {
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

    const ctaButton = await screen.findByRole("button", {
      name: /add \/ connect data/i,
    });
    expect(ctaButton).toBeInTheDocument();

    await user.click(ctaButton);
    expect(mockPush).toHaveBeenCalledWith("/data");
  });

  it("streams assistant response with ToolCallChip and refreshes credits on completion", async () => {
    const user = userEvent.setup();
    let balanceReads = 0;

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
      return Promise.reject(new Error(`Unexpected URL: ${url}`));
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
    expect(screen.getByText("get_dataset_profile")).toBeInTheDocument();

    await waitFor(() => {
      expect(balanceReads).toBeGreaterThanOrEqual(2);
    });
  });

  it("renders credits AlertBanner and disables Send on 402 INSUFFICIENT_CREDITS", async () => {
    const user = userEvent.setup();
    let balance = 10;

    fetchMock.mockImplementation((input) => {
      const url = getRequestUrl(input);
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
      return Promise.reject(new Error(`Unexpected URL: ${url}`));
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
});
