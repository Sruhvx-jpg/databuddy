import "@testing-library/jest-dom/vitest";
import { render, screen, within } from "@testing-library/react";
import { userEvent } from "@testing-library/user-event";
import { Database, Plus, Search } from "lucide-react";
import { createRef, useState } from "react";
import { describe, expect, it, vi } from "vitest";
import {
  AlertBanner,
  Badge,
  Button,
  Card,
  CardContent,
  CardFooter,
  CardHeader,
  CardTitle,
  Drawer,
  EmptyState,
  FormField,
  Input,
  Modal,
  PasswordInput,
  Select,
  Skeleton,
  Tabs,
  Toast,
} from "../src/index.js";

function assertNoGradientInSubtree(root: HTMLElement) {
  const elements = [
    root,
    ...Array.from(root.querySelectorAll<HTMLElement>("*")),
  ];
  for (const element of elements) {
    const inlineStyle = element.getAttribute("style") ?? "";
    expect(inlineStyle).not.toMatch(/gradient/i);
  }
}

describe("@databuddy/ui primitives", () => {
  it("Button renders variants, sizes, icons, loading state, and forwards ref", async () => {
    const user = userEvent.setup();
    const onClick = vi.fn();
    const ref = createRef<HTMLButtonElement>();

    const { container, rerender } = render(
      <Button
        ref={ref}
        variant="primary"
        size="md"
        leftIcon={<Plus size={14} />}
        rightIcon={<Database size={14} />}
        onClick={onClick}
      >
        Upload dataset
      </Button>,
    );

    const button = screen.getByRole("button", { name: "Upload dataset" });
    expect(ref.current).toBe(button);
    expect(button).toHaveAttribute("data-variant", "primary");
    expect(button).toHaveAttribute("data-size", "md");
    await user.click(button);
    expect(onClick).toHaveBeenCalledTimes(1);

    rerender(
      <Button variant="danger" size="lg" loading onClick={onClick}>
        Deleting
      </Button>,
    );
    const loadingBtn = screen.getByRole("button", { name: "Deleting" });
    expect(loadingBtn).toBeDisabled();
    expect(loadingBtn).toHaveAttribute("aria-busy", "true");
    expect(screen.getByTestId("button-spinner")).toBeInTheDocument();
    assertNoGradientInSubtree(container);
  });

  it("Input supports invalid state, leftIcon, ref forwarding, and typing", async () => {
    const user = userEvent.setup();
    const ref = createRef<HTMLInputElement>();

    render(
      <Input
        ref={ref}
        aria-label="Search datasets"
        invalid
        leftIcon={<Search size={14} />}
        placeholder="Filter rows"
      />,
    );

    const input = screen.getByLabelText("Search datasets");
    expect(ref.current).toBe(input);
    expect(input).toHaveAttribute("aria-invalid", "true");
    await user.type(input, "revenue");
    expect(input).toHaveValue("revenue");
  });

  it("PasswordInput toggles visibility with accessible aria-label and aria-pressed", async () => {
    const user = userEvent.setup();

    render(
      <PasswordInput aria-label="Account password" defaultValue="secret" />,
    );

    const input = screen.getByLabelText("Account password");
    const toggle = screen.getByRole("button", { name: "Show password" });

    expect(input).toHaveAttribute("type", "password");
    expect(toggle).toHaveAttribute("aria-pressed", "false");

    await user.click(toggle);
    expect(input).toHaveAttribute("type", "text");
    expect(
      screen.getByRole("button", { name: "Hide password" }),
    ).toHaveAttribute("aria-pressed", "true");
  });

  it("Select renders options, handles selection, and marks invalid state", async () => {
    const user = userEvent.setup();
    const onChange = vi.fn();

    render(
      <Select
        aria-label="Imputation strategy"
        invalid
        defaultValue="mean"
        onChange={onChange}
        options={[
          { value: "mean", label: "Mean" },
          { value: "median", label: "Median" },
        ]}
      />,
    );

    const select = screen.getByLabelText("Imputation strategy");
    expect(select).toHaveAttribute("aria-invalid", "true");
    await user.selectOptions(select, "median");
    expect(select).toHaveValue("median");
    expect(onChange).toHaveBeenCalledTimes(1);
  });

  it("FormField associates label, required, hint, and error via aria-describedby and role=alert", () => {
    render(
      <FormField
        label="Email address"
        htmlFor="email-input"
        required
        hint="Use your workspace email."
        error="Invalid email format."
      >
        <Input id="email-input" />
      </FormField>,
    );

    const input = screen.getByLabelText(/Email address/);
    expect(input).toHaveAttribute(
      "aria-describedby",
      "email-input-hint email-input-error",
    );
    expect(input).toHaveAttribute("aria-invalid", "true");
    expect(input).toHaveAttribute("aria-required", "true");

    const alert = screen.getByRole("alert");
    expect(alert).toHaveTextContent("Invalid email format.");
    expect(alert).toHaveAttribute("id", "email-input-error");
  });

  it("Card renders Header, Title, Content, and Footer subcomponents", () => {
    const { container } = render(
      <Card>
        <CardHeader>
          <CardTitle as="h2">Dataset Profile</CardTitle>
        </CardHeader>
        <CardContent>12 columns analyzed</CardContent>
        <CardFooter>Updated now</CardFooter>
      </Card>,
    );

    expect(
      screen.getByRole("heading", { level: 2, name: "Dataset Profile" }),
    ).toBeInTheDocument();
    expect(screen.getByText("12 columns analyzed")).toBeInTheDocument();
    expect(screen.getByText("Updated now")).toBeInTheDocument();
    assertNoGradientInSubtree(container);
  });

  it("Badge renders teal, orange, and gold solid tones", () => {
    const { container } = render(
      <div>
        <Badge tone="teal">CSV</Badge>
        <Badge tone="orange">Modified</Badge>
        <Badge tone="gold">100 credits</Badge>
      </div>,
    );

    expect(screen.getByText("CSV")).toHaveAttribute("data-tone", "teal");
    expect(screen.getByText("Modified")).toHaveAttribute("data-tone", "orange");
    expect(screen.getByText("100 credits")).toHaveAttribute(
      "data-tone",
      "gold",
    );
    assertNoGradientInSubtree(container);
  });

  it("Modal enforces dialog ARIA and closes on Escape, backdrop click, and close button", async () => {
    const user = userEvent.setup();
    const onClose = vi.fn();

    const { rerender } = render(
      <Modal open={false} onClose={onClose} title="Confirm clean">
        Body
      </Modal>,
    );
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();

    rerender(
      <Modal
        open
        onClose={onClose}
        title="Confirm clean"
        description="Apply imputation to missing values."
      >
        <p>Preview rows</p>
      </Modal>,
    );

    const dialog = screen.getByRole("dialog", { name: "Confirm clean" });
    expect(dialog).toHaveAttribute("aria-modal", "true");

    await user.click(screen.getByText("Preview rows"));
    expect(onClose).not.toHaveBeenCalled();

    await user.click(screen.getByTestId("modal-backdrop"));
    expect(onClose).toHaveBeenCalledTimes(1);

    await user.keyboard("{Escape}");
    expect(onClose).toHaveBeenCalledTimes(2);

    await user.click(screen.getByRole("button", { name: "Close modal" }));
    expect(onClose).toHaveBeenCalledTimes(3);
  });

  it("Drawer renders side dialog with ARIA and closes on Escape and backdrop click", async () => {
    const user = userEvent.setup();
    const onClose = vi.fn();

    render(
      <Drawer open onClose={onClose} title="Column Inspector" side="left">
        <p>Histogram details</p>
      </Drawer>,
    );

    const dialog = screen.getByRole("dialog", { name: "Column Inspector" });
    expect(dialog).toHaveAttribute("aria-modal", "true");
    expect(dialog).toHaveAttribute("data-side", "left");

    await user.keyboard("{Escape}");
    expect(onClose).toHaveBeenCalledTimes(1);

    await user.click(screen.getByTestId("drawer-backdrop"));
    expect(onClose).toHaveBeenCalledTimes(2);
  });

  it("Tabs supports tablist ARIA and ArrowRight/ArrowLeft/Home/End keyboard navigation", async () => {
    const user = userEvent.setup();

    function ControlledTabs() {
      const [active, setActive] = useState("overview");
      return (
        <Tabs
          ariaLabel="Dataset sections"
          value={active}
          onChange={setActive}
          items={[
            {
              id: "overview",
              label: "Overview",
              content: <p>Overview panel</p>,
            },
            { id: "stats", label: "Statistics", content: <p>Stats panel</p> },
            {
              id: "locked",
              label: "Locked",
              content: <p>Locked panel</p>,
              disabled: true,
            },
            {
              id: "cleaning",
              label: "Cleaning",
              content: <p>Cleaning panel</p>,
            },
          ]}
        />
      );
    }

    render(<ControlledTabs />);

    const tablist = screen.getByRole("tablist", { name: "Dataset sections" });
    const overviewTab = within(tablist).getByRole("tab", { name: "Overview" });
    const statsTab = within(tablist).getByRole("tab", { name: "Statistics" });
    const cleaningTab = within(tablist).getByRole("tab", { name: "Cleaning" });

    expect(overviewTab).toHaveAttribute("aria-selected", "true");
    expect(screen.getByRole("tabpanel")).toHaveTextContent("Overview panel");

    overviewTab.focus();
    await user.keyboard("{ArrowRight}");
    expect(statsTab).toHaveAttribute("aria-selected", "true");
    expect(statsTab).toHaveFocus();
    expect(screen.getByRole("tabpanel")).toHaveTextContent("Stats panel");

    await user.keyboard("{ArrowRight}");
    expect(cleaningTab).toHaveAttribute("aria-selected", "true");
    expect(cleaningTab).toHaveFocus();

    await user.keyboard("{ArrowLeft}");
    expect(statsTab).toHaveAttribute("aria-selected", "true");

    await user.keyboard("{Home}");
    expect(overviewTab).toHaveAttribute("aria-selected", "true");

    await user.keyboard("{End}");
    expect(cleaningTab).toHaveAttribute("aria-selected", "true");
  });

  it("EmptyState renders icon, title, description, and action slot", () => {
    render(
      <EmptyState
        icon={<Database size={20} />}
        title="No datasets uploaded"
        description="Upload a CSV or Parquet file to begin profiling."
        action={<Button>Upload file</Button>}
      />,
    );

    expect(
      screen.getByRole("heading", { name: "No datasets uploaded" }),
    ).toBeInTheDocument();
    expect(
      screen.getByText("Upload a CSV or Parquet file to begin profiling."),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "Upload file" }),
    ).toBeInTheDocument();
  });

  it("Skeleton renders aria-busy loading state with solid color and zero gradients", () => {
    const { container } = render(
      <Skeleton
        width="240px"
        height="20px"
        rounded="lg"
        label="Loading table"
      />,
    );

    const status = screen.getByRole("status", { name: "Loading table" });
    expect(status).toHaveAttribute("aria-busy", "true");
    assertNoGradientInSubtree(container);
  });

  it("AlertBanner renders role=alert across info, warning, error, and credits tones", () => {
    const { container } = render(
      <div>
        <AlertBanner tone="info" title="Schema detected" message="10 columns" />
        <AlertBanner tone="warning" title="Missing values" />
        <AlertBanner tone="error" title="Upload rejected" />
        <AlertBanner
          tone="credits"
          title="Low AI credits"
          message="5 credits remaining"
          action={<Button size="sm">View usage</Button>}
        />
      </div>,
    );

    const alerts = screen.getAllByRole("alert");
    expect(alerts).toHaveLength(4);
    expect(alerts[3]).toHaveAttribute("data-tone", "credits");
    expect(
      screen.getByRole("button", { name: "View usage" }),
    ).toBeInTheDocument();
    assertNoGradientInSubtree(container);
  });

  it("Toast renders role=status and invokes onDismiss", async () => {
    const user = userEvent.setup();
    const onDismiss = vi.fn();

    render(
      <Toast
        tone="success"
        title="Cleaning applied"
        message="Filled 42 null values."
        onDismiss={onDismiss}
      />,
    );

    const status = screen.getByRole("status");
    expect(status).toHaveAttribute("data-tone", "success");
    expect(status).toHaveTextContent("Cleaning applied");

    await user.click(
      screen.getByRole("button", { name: "Dismiss notification" }),
    );
    expect(onDismiss).toHaveBeenCalledTimes(1);
  });
});
