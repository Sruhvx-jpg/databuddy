export type StarterPromptIcon =
  "profile" | "outliers" | "correlations" | "clean";

export interface StarterPrompt {
  readonly id: string;
  readonly title: string;
  readonly description: string;
  readonly prompt: string;
  readonly icon: StarterPromptIcon;
}

export const STARTER_PROMPTS: readonly StarterPrompt[] = [
  {
    id: "starter-profile",
    title: "Profile dataset quality",
    description:
      "Inspect row counts, schema types, and null ratios across columns.",
    prompt:
      "Profile dataset quality and highlight columns with missing values.",
    icon: "profile",
  },
  {
    id: "starter-outliers",
    title: "Find numeric outliers",
    description: "Detect z-score > 3 anomalies and isolate extreme values.",
    prompt:
      "Find numeric outliers exceeding z-score 3 and list the affected range.",
    icon: "outliers",
  },
  {
    id: "starter-correlations",
    title: "Check column correlations",
    description: "Measure pairwise Pearson r strength across numeric fields.",
    prompt: "Check column correlations and report the strongest numeric pairs.",
    icon: "correlations",
  },
  {
    id: "starter-clean",
    title: "Clean messy whitespace",
    description: "Preview non-destructive sidecar trim diffs before writing.",
    prompt:
      "Clean messy whitespace on text columns and show a raw vs cleaned diff.",
    icon: "clean",
  },
] as const;

export function formatMessageClock(isoTimestamp?: string): string {
  if (isoTimestamp === undefined || isoTimestamp.length === 0) {
    return "";
  }
  const date = new Date(isoTimestamp);
  if (Number.isNaN(date.getTime())) {
    return "";
  }
  const hours = String(date.getHours()).padStart(2, "0");
  const minutes = String(date.getMinutes()).padStart(2, "0");
  return `${hours}:${minutes}`;
}
