import type { CSSProperties } from "react";
import { DATABUDDY_TOKENS } from "../tokens/theme.js";
import { cx } from "./cx.js";

export type SkeletonRadius = "sm" | "md" | "lg" | "full";

export interface SkeletonProps {
  readonly width?: string | number | undefined;
  readonly height?: string | number | undefined;
  readonly rounded?: SkeletonRadius | undefined;
  readonly label?: string | undefined;
  readonly className?: string | undefined;
  readonly style?: CSSProperties | undefined;
}

function getBorderRadius(rounded: SkeletonRadius): string {
  switch (rounded) {
    case "sm":
      return `var(--radius-sm, ${DATABUDDY_TOKENS.radius.sm})`;
    case "md":
      return `var(--radius-md, ${DATABUDDY_TOKENS.radius.md})`;
    case "lg":
      return `var(--radius-lg, ${DATABUDDY_TOKENS.radius.lg})`;
    case "full":
      return "9999px";
  }
}

export function Skeleton({
  width = "100%",
  height = "16px",
  rounded = "md",
  label = "Loading",
  className,
  style,
}: SkeletonProps) {
  const { semantic } = DATABUDDY_TOKENS.colors;

  return (
    <div
      role="status"
      aria-busy="true"
      aria-live="polite"
      aria-label={label}
      className={cx("db-skeleton db-skeleton-pulse", className)}
      style={{
        display: "block",
        width,
        height,
        borderRadius: getBorderRadius(rounded),
        backgroundColor: `var(--color-border-default, ${semantic.borderDefault})`,
        opacity: 0.18,
        ...style,
      }}
    />
  );
}
