import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";
import { DATABUDDY_TOKENS } from "../src/index.js";

const EMOJI_PATTERN = /\p{Extended_Pictographic}/u;
const GRADIENT_PATTERN =
  /(linear-gradient|radial-gradient|conic-gradient|bg-gradient-)/i;
const DARK_MODE_PATTERN =
  /(\.dark\b|bg-black|bg-neutral-950|color-scheme:\s*dark)/i;

const UI_SOURCE_PATHS = [
  "../src/index.ts",
  "../src/tokens/theme.ts",
  "../src/tokens/tokens.css",
  "../src/primitives/cx.ts",
  "../src/primitives/Button.tsx",
  "../src/primitives/Input.tsx",
  "../src/primitives/PasswordInput.tsx",
  "../src/primitives/Select.tsx",
  "../src/primitives/FormField.tsx",
  "../src/primitives/Card.tsx",
  "../src/primitives/Badge.tsx",
  "../src/primitives/Modal.tsx",
  "../src/primitives/Drawer.tsx",
  "../src/primitives/Tabs.tsx",
  "../src/primitives/EmptyState.tsx",
  "../src/primitives/Skeleton.tsx",
  "../src/primitives/AlertBanner.tsx",
  "../src/primitives/Toast.tsx",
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

describe("@databuddy/ui design tokens and visual guardrails", () => {
  it("matches frozen Figma 4-color solid palette and scale tokens 1:1", () => {
    expect(DATABUDDY_TOKENS.colors.semantic).toEqual({
      bgCanvas: "#fbf7ee",
      bgSurface: "#fcf9f2",
      textPrimary: "#134e4a",
      textSecondary: "#115e59",
      borderDefault: "#0f766e",
      iconDefault: "#0f766e",
      tableHeader: "#0f766e",
      brandPrimary: "#ea580c",
      brandHover: "#f97316",
      accentGold: "#d97706",
      accentGoldTrim: "#f59e0b",
    });

    expect(DATABUDDY_TOKENS.spacing).toEqual({
      1: "4px",
      2: "8px",
      3: "12px",
      4: "16px",
      6: "24px",
      8: "32px",
    });

    expect(DATABUDDY_TOKENS.radius).toEqual({
      sm: "6px",
      md: "8px",
      lg: "12px",
    });
  });

  it("defines Light Mode custom properties and focus rings in tokens.css", () => {
    const cssPath = resolve(import.meta.dirname, "../src/tokens/tokens.css");
    const css = readFileSync(cssPath, "utf8");

    expect(css).toContain("color-scheme: light;");
    expect(css).toContain("--color-bg-canvas: #fbf7ee;");
    expect(css).toContain("--color-bg-surface: #fcf9f2;");
    expect(css).toContain("--color-text-primary: #134e4a;");
    expect(css).toContain("--color-text-secondary: #115e59;");
    expect(css).toContain("--color-border-default: #0f766e;");
    expect(css).toContain("--color-brand-primary: #ea580c;");
    expect(css).toContain("--color-brand-hover: #f97316;");
    expect(css).toContain("--color-accent-gold: #d97706;");
    expect(css).toContain("--color-accent-gold-trim: #f59e0b;");
    expect(css).toContain(".db-focus-ring:focus-visible");
    expect(css).toContain(".db-focus-ring-teal:focus-visible");
  });

  it("enforces zero gradients, zero dark mode rules, and zero emojis across all UI sources", () => {
    for (const relativePath of UI_SOURCE_PATHS) {
      const absolutePath = resolve(import.meta.dirname, relativePath);
      // eslint-disable-next-line security/detect-non-literal-fs-filename -- static allowlist of package source paths
      const source = readFileSync(absolutePath, "utf8");
      expect(source).not.toMatch(GRADIENT_PATTERN);
      expect(source).not.toMatch(DARK_MODE_PATTERN);
      expect(source).not.toMatch(EMOJI_PATTERN);
    }
  });
});
