import type { CSSProperties, HTMLAttributes } from "react";
import { DATABUDDY_TOKENS } from "../tokens/theme.js";
import { cx } from "./cx.js";

export type BadgeTone = "teal" | "orange" | "gold";

export interface BadgeProps extends HTMLAttributes<HTMLSpanElement> {
  readonly tone?: BadgeTone | undefined;
}

function getToneStyle(tone: BadgeTone): CSSProperties {
  const { semantic } = DATABUDDY_TOKENS.colors;
  switch (tone) {
    case "teal":
      return {
        backgroundColor: `var(--color-border-default, ${semantic.borderDefault})`,
        color: `var(--color-bg-canvas, ${semantic.bgCanvas})`,
        borderColor: `var(--color-text-primary, ${semantic.textPrimary})`,
      };
    case "orange":
      return {
        backgroundColor: `var(--color-brand-primary, ${semantic.brandPrimary})`,
        color: `var(--color-bg-canvas, ${semantic.bgCanvas})`,
        borderColor: `var(--color-brand-primary, ${semantic.brandPrimary})`,
      };
    case "gold":
      return {
        backgroundColor: `var(--color-accent-gold-trim, ${semantic.accentGoldTrim})`,
        color: `var(--color-text-primary, ${semantic.textPrimary})`,
        borderColor: `var(--color-accent-gold, ${semantic.accentGold})`,
      };
  }
}

export function Badge({
  tone = "teal",
  className,
  style,
  children,
  ...rest
}: BadgeProps) {
  return (
    <span
      data-tone={tone}
      className={cx("db-badge", className)}
      style={{
        display: "inline-flex",
        alignItems: "center",
        padding: "2px 8px",
        borderWidth: "1px",
        borderStyle: "solid",
        borderRadius: `var(--radius-sm, ${DATABUDDY_TOKENS.radius.sm})`,
        fontFamily: `var(--font-mono, ${DATABUDDY_TOKENS.typography.fontFamily.mono})`,
        fontSize: "12px",
        lineHeight: "16px",
        fontWeight: 500,
        ...getToneStyle(tone),
        ...style,
      }}
      {...rest}
    >
      {children}
    </span>
  );
}
