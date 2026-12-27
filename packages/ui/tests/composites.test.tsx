import "@testing-library/jest-dom/vitest";
import { fireEvent, render, screen, within } from "@testing-library/react";
import { userEvent } from "@testing-library/user-event";
import { Database } from "lucide-react";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it, vi } from "vitest";
import {
  AgentMessageBubble,
  CorrelationMatrix,
  CreditBalancePill,
  DataTable,
  DiffPreviewTable,
  FileDropzone,
  SIDEBAR_NAV_ITEMS,
  SidebarNav,
  SolidBarChart,
  StatMetricCard,
  ToolCallChip,
  type DataTableColumn,
  type SidebarChatSession,
} from "../src/index.js";

const EMOJI_PATTERN = /\p{Extended_Pictographic}/u;
const GRADIENT_PATTERN =
  /(linear-gradient|radial-gradient|conic-gradient|bg-gradient-|linearGradient|radialGradient)/i;
const DARK_MODE_PATTERN =
  /(\.dark\b|bg-black|bg-neutral-950|color-scheme:\s*dark)/i;

const COMPOSITE_SOURCE_PATHS = [
  "../src/composites/CreditBalancePill.tsx",
  "../src/composites/SidebarNav.tsx",
  "../src/composites/DataTable.tsx",
  "../src/composites/StatMetricCard.tsx",
  "../src/composites/FileDropzone.tsx",
  "../src/composites/SolidBarChart.tsx",
  "../src/composites/CorrelationMatrix.tsx",
  "../src/composites/DiffPreviewTable.tsx",
  "../src/composites/AgentMessageBubble.tsx",
  "../src/composites/ToolCallChip.tsx",
] as const;

function assertNoGradientInSubtree(root: HTMLElement) {
  expect(root.querySelector("linearGradient")).toBeNull();
  expect(root.querySelector("radialGradient")).toBeNull();
  const elements = [
    root,
    ...Array.from(root.querySelectorAll<HTMLElement>("*")),
  ];
  for (const element of elements) {
    const inlineStyle = element.getAttribute("style") ?? "";
    expect(inlineStyle).not.toMatch(/gradient/i);
  }
}

describe("@databuddy/ui domain composites", () => {
  it("CreditBalancePill displays normal, low, and depleted states with accessible labels", () => {
    const { container, rerender } = render(<CreditBalancePill credits={25} />);
    const normal = screen.getByRole("status", {
      name: "25 AI Credits remaining",
    });
    expect(normal).toHaveTextContent("25 AI Credits");
    expect(normal).toHaveAttribute("data-low", "false");
    expect(normal).toHaveAttribute("data-depleted", "false");

    rerender(<CreditBalancePill credits={4} />);
    const low = screen.getByRole("status", {
      name: "4 AI Credits remaining (low balance)",
    });
    expect(low).toHaveTextContent("4 AI Credits");
    expect(low).toHaveAttribute("data-low", "true");
    expect(low).toHaveAttribute("data-depleted", "false");

    rerender(<CreditBalancePill credits={0} />);
    const depleted = screen.getByRole("status", {
      name: "0 AI Credits remaining (depleted)",
    });
    expect(depleted).toHaveTextContent("0 AI Credits");
    expect(depleted).toHaveAttribute("data-low", "true");
    expect(depleted).toHaveAttribute("data-depleted", "true");

    assertNoGradientInSubtree(container);
  });

  it("SidebarNav renders strictly 3 tabs in Upload / Connect -> Statistics -> Agent order, custom renderLink, and minimal footer", async () => {
    const user = userEvent.setup();
    const onNavigate = vi.fn();
    const onLogout = vi.fn();

    expect(SIDEBAR_NAV_ITEMS.map((item) => item.label)).toEqual([
      "Upload / Connect",
      "Statistics",
      "Agent",
    ]);

    const { container, rerender } = render(
      <SidebarNav
        activeTab="data"
        credits={18}
        username="dron"
        onNavigate={onNavigate}
        onLogout={onLogout}
      />,
    );

    expect(screen.getByText("Databuddy")).toBeInTheDocument();
    expect(screen.queryByText(/v\d+\.\d+/i)).not.toBeInTheDocument();
    expect(
      screen.queryByRole("list", { name: "Agent chat sessions" }),
    ).not.toBeInTheDocument();

    const nav = screen.getByRole("navigation", {
      name: "Workspace navigation",
    });
    const links = within(nav).getAllByRole("link");
    expect(links).toHaveLength(3);
    expect(links[0]).toHaveTextContent("Upload / Connect");
    expect(links[0]).toHaveAttribute("href", "/data");
    expect(links[0]).toHaveAttribute("aria-current", "page");
    expect(links[0]).toHaveAttribute("data-active", "true");
    expect(links[1]).toHaveTextContent("Statistics");
    expect(links[1]).toHaveAttribute("href", "/statistics");
    expect(links[2]).toHaveTextContent("Agent");
    expect(links[2]).toHaveAttribute("href", "/agent");

    const statsLink = links[1];
    expect(statsLink).toBeDefined();
    if (statsLink !== undefined) {
      await user.click(statsLink);
    }
    expect(onNavigate).toHaveBeenCalledWith("statistics");

    expect(screen.getByText("18 AI Credits")).toBeInTheDocument();
    expect(screen.getByText("dron")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Logout" }));
    expect(onLogout).toHaveBeenCalledTimes(1);

    rerender(
      <SidebarNav
        activeTab="agent"
        credits={3}
        username="dron"
        onNavigate={onNavigate}
        onLogout={onLogout}
        renderLink={({ item, active, className, style, onClick, children }) => (
          <a
            href={item.href}
            data-custom-link={item.id}
            aria-current={active ? "page" : undefined}
            className={className}
            style={style}
            onClick={(event) => {
              event.preventDefault();
              onClick(event);
            }}
          >
            {children}
          </a>
        )}
      />,
    );

    const customAgentLink = container.querySelector(
      '[data-custom-link="agent"]',
    );
    expect(customAgentLink).not.toBeNull();
    expect(customAgentLink).toHaveAttribute("aria-current", "page");
    assertNoGradientInSubtree(container);
  });

  it("SidebarNav renders nested chats under Agent, filters chats, and fires select/create/delete callbacks", async () => {
    const user = userEvent.setup();
    const onLogout = vi.fn();
    const onSelectSession = vi.fn();
    const onCreateSession = vi.fn();
    const onDeleteSession = vi.fn();
    const onSessionFilterChange = vi.fn();

    const sessions: readonly SidebarChatSession[] = [
      {
        id: "sess-1",
        title: "Revenue outlier check",
        subtitle: "orders.csv · 2m ago",
      },
      {
        id: "sess-2",
        title: "Customer churn cohorts",
        subtitle: "customers.parquet · 1h ago",
      },
    ];

    const { container } = render(
      <SidebarNav
        activeTab="agent"
        credits={42}
        username="dron"
        onLogout={onLogout}
        sessions={sessions}
        activeSessionId="sess-1"
        onSelectSession={onSelectSession}
        onCreateSession={onCreateSession}
        onDeleteSession={onDeleteSession}
        onSessionFilterChange={onSessionFilterChange}
      />,
    );

    const createButton = screen.getByRole("button", {
      name: "New chat session",
    });
    await user.click(createButton);
    expect(onCreateSession).toHaveBeenCalledTimes(1);

    expect(screen.getByText("Chats")).toBeInTheDocument();
    expect(screen.getByText("2")).toBeInTheDocument();

    const sessionList = screen.getByRole("list", {
      name: "Agent chat sessions",
    });
    const items = within(sessionList).getAllByRole("listitem");
    expect(items).toHaveLength(2);
    expect(items[0]).toHaveAttribute("data-active", "true");
    expect(
      items[0]?.querySelector('[data-active-indicator="true"]'),
    ).not.toBeNull();

    await user.click(
      screen.getByRole("button", { name: /^Customer churn cohorts/i }),
    );
    expect(onSelectSession).toHaveBeenCalledWith("sess-2");

    await user.click(
      screen.getByRole("button", {
        name: "Delete session Revenue outlier check",
      }),
    );
    expect(onDeleteSession).toHaveBeenCalledWith("sess-1");
    expect(onSelectSession).toHaveBeenCalledTimes(1);

    const filterInput = screen.getByLabelText("Filter chat sessions");
    await user.type(filterInput, "churn");
    expect(onSessionFilterChange).toHaveBeenLastCalledWith("churn");
    expect(within(sessionList).getAllByRole("listitem")).toHaveLength(1);
    expect(screen.getByText("Customer churn cohorts")).toBeInTheDocument();
    expect(screen.queryByText("Revenue outlier check")).not.toBeInTheDocument();

    await user.clear(filterInput);
    await user.type(filterInput, "nonexistent");
    expect(screen.getByText("No matching chats")).toBeInTheDocument();
    assertNoGradientInSubtree(container);
  });

  it("DataTable renders typed rows, handles selection and keyboard navigation, and shows empty state", async () => {
    interface DatasetRow {
      readonly id: string;
      readonly name: string;
      readonly rows: number;
    }

    const columns: readonly DataTableColumn<DatasetRow>[] = [
      { key: "name", header: "Dataset", render: (row) => row.name },
      {
        key: "rows",
        header: "Row Count",
        align: "right",
        mono: true,
        render: (row) => row.rows.toLocaleString("en-US"),
      },
    ];

    const rows: readonly DatasetRow[] = [
      { id: "ds-1", name: "orders.csv", rows: 1200 },
      { id: "ds-2", name: "events.parquet", rows: 54000 },
    ];

    const user = userEvent.setup();
    const onRowClick = vi.fn();

    const { container, rerender } = render(
      <DataTable
        caption="Datasets"
        columns={columns}
        rows={rows}
        getRowKey={(row) => row.id}
        selectedKey="ds-2"
        onRowClick={onRowClick}
      />,
    );

    expect(screen.getByText("Datasets")).toBeInTheDocument();
    expect(
      screen.getByRole("columnheader", { name: "Dataset" }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("columnheader", { name: "Row Count" }),
    ).toBeInTheDocument();

    const tableRows = screen.getAllByRole("row");
    expect(tableRows).toHaveLength(3);
    expect(tableRows[2]).toHaveAttribute("data-selected", "true");
    expect(tableRows[2]).toHaveAttribute("aria-selected", "true");

    const firstDataRow = tableRows[1];
    expect(firstDataRow).toBeDefined();
    if (firstDataRow !== undefined) {
      await user.click(firstDataRow);
      firstDataRow.focus();
      await user.keyboard("{Enter}");
    }
    expect(onRowClick).toHaveBeenCalledTimes(2);
    expect(onRowClick).toHaveBeenCalledWith(rows[0]);

    rerender(
      <DataTable
        columns={columns}
        rows={[]}
        getRowKey={(row) => row.id}
        emptyMessage="No datasets uploaded yet"
      />,
    );
    expect(screen.getByText("No datasets uploaded yet")).toBeInTheDocument();
    assertNoGradientInSubtree(container);
  });

  it("StatMetricCard renders label, monospace value, helper text, icon, and badge", () => {
    const { container } = render(
      <StatMetricCard
        label="Missing Values"
        value="4.2%"
        helperText="Across 12 numeric columns"
        badge={{ label: "Needs review", tone: "gold" }}
        icon={<Database size={16} />}
      />,
    );

    expect(screen.getByText("Missing Values")).toBeInTheDocument();
    expect(screen.getByText("4.2%")).toBeInTheDocument();
    expect(screen.getByText("Across 12 numeric columns")).toBeInTheDocument();
    const badge = screen.getByText("Needs review");
    expect(badge).toHaveAttribute("data-tone", "gold");
    assertNoGradientInSubtree(container);
  });

  it("FileDropzone accepts valid CSV/Parquet files and rejects invalid type, empty, or oversized files", () => {
    const onFileSelect = vi.fn();
    const onValidationError = vi.fn();

    const { container, rerender } = render(
      <FileDropzone
        maxBytes={1024}
        onFileSelect={onFileSelect}
        onValidationError={onValidationError}
      />,
    );

    const input = screen.getByLabelText("Drop a CSV or Parquet file here");

    const badTypeFile = new File(["{}"], "payload.json", {
      type: "application/json",
    });
    fireEvent.change(input, { target: { files: [badTypeFile] } });
    expect(onFileSelect).not.toHaveBeenCalled();
    expect(screen.getByRole("alert")).toHaveTextContent(
      /Unsupported file type/i,
    );

    const emptyFile = new File([], "empty.csv", { type: "text/csv" });
    fireEvent.change(input, { target: { files: [emptyFile] } });
    expect(screen.getByRole("alert")).toHaveTextContent(/is empty/i);

    const largeFile = new File(["x".repeat(2048)], "huge.parquet", {
      type: "application/octet-stream",
    });
    fireEvent.change(input, { target: { files: [largeFile] } });
    expect(screen.getByRole("alert")).toHaveTextContent(/size limit/i);

    const validFile = new File(["id,value\n1,42\n"], "sales.csv", {
      type: "text/csv",
    });
    const dropTarget = screen.getByRole("button", {
      name: /Drop a CSV or Parquet file here/i,
    });
    fireEvent.dragEnter(dropTarget);
    expect(dropTarget).toHaveAttribute("data-dragging", "true");
    fireEvent.drop(dropTarget, {
      dataTransfer: {
        files: [validFile],
      },
    });
    expect(onFileSelect).toHaveBeenCalledWith(validFile);
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();

    rerender(
      <FileDropzone
        onFileSelect={onFileSelect}
        selectedFileName="sales.csv"
        loading
      />,
    );
    expect(screen.getByText("sales.csv")).toBeInTheDocument();
    expect(screen.getByText("Uploading file...")).toBeInTheDocument();
    assertNoGradientInSubtree(container);
  });

  it("SolidBarChart renders accessible horizontal and vertical solid SVG bars without gradients", () => {
    const data = [
      { label: "North", value: 120, highlight: true },
      { label: "South", value: 80, tone: "teal" as const },
      { label: "West", value: 45, tone: "gold" as const },
    ];

    const { container, rerender } = render(
      <SolidBarChart
        title="Revenue by Region"
        data={data}
        valueFormatter={(v) => `$${String(v)}k`}
      />,
    );

    const svg = screen.getByRole("img", { name: "Revenue by Region" });
    expect(svg).toHaveAttribute("data-orientation", "horizontal");
    expect(screen.getAllByTestId("bar-item")).toHaveLength(3);
    expect(screen.getByText("$120k")).toBeInTheDocument();
    assertNoGradientInSubtree(container);

    rerender(
      <SolidBarChart
        title="Revenue by Region"
        data={data}
        orientation="vertical"
      />,
    );
    expect(
      screen.getByRole("img", { name: "Revenue by Region" }),
    ).toHaveAttribute("data-orientation", "vertical");
    assertNoGradientInSubtree(container);

    rerender(
      <SolidBarChart
        title="Empty Chart"
        data={[]}
        emptyMessage="No numeric values"
      />,
    );
    expect(screen.getByText("No numeric values")).toBeInTheDocument();
  });

  it("CorrelationMatrix renders discrete solid cells, formats r values, and supports selection", async () => {
    const user = userEvent.setup();
    const onCellSelect = vi.fn();

    const { container } = render(
      <CorrelationMatrix
        columns={["price", "qty", "discount"]}
        pairs={[
          { columnA: "price", columnB: "qty", pearsonR: -0.82 },
          { columnA: "price", columnB: "discount", pearsonR: 0.45 },
          { columnA: "qty", columnB: "discount", pearsonR: null },
        ]}
        onCellSelect={onCellSelect}
      />,
    );

    const table = screen.getByRole("table", { name: "Correlation Matrix" });
    expect(table).toBeInTheDocument();
    expect(screen.getAllByText("1.00")).toHaveLength(3);
    expect(screen.getAllByText("-0.82")).toHaveLength(2);
    expect(screen.getAllByText("0.45")).toHaveLength(2);
    expect(screen.getAllByText("N/A")).toHaveLength(2);

    const strongNegButton = screen.getByRole("button", {
      name: "Correlation between price and qty: -0.82",
    });
    expect(strongNegButton.closest("td")).toHaveAttribute(
      "data-band",
      "strong-negative",
    );
    await user.click(strongNegButton);
    expect(onCellSelect).toHaveBeenCalledWith({
      columnA: "price",
      columnB: "qty",
      pearsonR: -0.82,
    });
    assertNoGradientInSubtree(container);
  });

  it("DiffPreviewTable highlights changed cells with gold badge and preserves raw values including NULL", () => {
    const { container } = render(
      <DiffPreviewTable
        columnName="revenue"
        changedRowCount={1}
        rows={[
          {
            rowId: 1,
            rawValue: null,
            cleanedValue: "145.50",
            changed: true,
          },
          {
            rowId: 2,
            rawValue: "200.00",
            cleanedValue: "200.00",
            changed: false,
          },
        ]}
      />,
    );

    expect(screen.getByText("1 changed")).toBeInTheDocument();
    expect(screen.getByText("NULL")).toBeInTheDocument();
    expect(screen.getByText("145.50")).toBeInTheDocument();
    expect(screen.getByText("Changed")).toHaveAttribute("data-tone", "gold");
    expect(screen.getByText("Unchanged")).toBeInTheDocument();

    const changedRow = container.querySelector('tr[data-changed="true"]');
    expect(changedRow).not.toBeNull();
    assertNoGradientInSubtree(container);
  });

  it("AgentMessageBubble and ToolCallChip render user/assistant roles and MCP tool statuses", () => {
    const { container } = render(
      <div>
        <AgentMessageBubble
          role="user"
          content="Profile the revenue column"
          timestamp="10:14 AM"
        />
        <AgentMessageBubble
          role="assistant"
          content="Completed profiling on revenue."
          timestamp="10:14 AM"
        >
          <ToolCallChip
            toolName="profile_dataset"
            status="running"
            summary="Scanning 12,000 rows"
          />
          <ToolCallChip
            toolName="compute_correlation"
            status="completed"
            summary="3 pairs computed"
          />
          <ToolCallChip
            toolName="clean_column"
            status="error"
            summary="Column is read-only"
          />
        </AgentMessageBubble>
      </div>,
    );

    const userBubble = screen.getByRole("article", { name: "You message" });
    expect(userBubble).toHaveAttribute("data-role", "user");
    expect(userBubble).toHaveTextContent("Profile the revenue column");

    const assistantBubble = screen.getByRole("article", {
      name: "Databuddy message",
    });
    expect(assistantBubble).toHaveAttribute("data-role", "assistant");

    expect(
      screen.getByRole("status", {
        name: "Tool profile_dataset: running - Scanning 12,000 rows",
      }),
    ).toHaveAttribute("data-status", "running");
    expect(
      screen.getByRole("status", {
        name: "Tool compute_correlation: completed - 3 pairs computed",
      }),
    ).toHaveAttribute("data-status", "completed");
    expect(
      screen.getByRole("status", {
        name: "Tool clean_column: error - Column is read-only",
      }),
    ).toHaveAttribute("data-status", "error");

    assertNoGradientInSubtree(container);
  });

  it("enforces zero gradients (CSS & SVG), zero dark mode, and zero emojis across all composite sources", () => {
    for (const relativePath of COMPOSITE_SOURCE_PATHS) {
      const absolutePath = resolve(import.meta.dirname, relativePath);
      // eslint-disable-next-line security/detect-non-literal-fs-filename -- static allowlist of composite source files
      const source = readFileSync(absolutePath, "utf8");
      expect(source).not.toMatch(GRADIENT_PATTERN);
      expect(source).not.toMatch(DARK_MODE_PATTERN);
      expect(source).not.toMatch(EMOJI_PATTERN);
    }
  });
});
