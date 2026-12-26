import type { CSSProperties, ReactNode } from "react";
import { DATABUDDY_TOKENS } from "../tokens/theme.js";
import { cx } from "./cx.js";

export interface EmptyStateProps {
  readonly icon?: ReactNode | undefined;
  readonly title: string;
  readonly description?: string | undefined;
  readonly action?: ReactNode | undefined;
  readonly className?: string | undefined;
  readonly style?: CSSProperties | undefined;
}

export function EmptyState({
  icon,
  title,
  description,
  action,
  className,
  style,
}: EmptyStateProps) {
  const { semantic } = DATABUDDY_TOKENS.colors;

  return (
    <section
      className={cx("db-empty-state", className)}
      style={{
        display: "flex",
        flexDirection: "column",
        alignItems: "center",
        justifyContent: "center",
        textAlign: "center",
        gap: `var(--space-3, ${DATABUDDY_TOKENS.spacing[3]})`,
        padding: `var(--space-8, ${DATABUDDY_TOKENS.spacing[8]})`,
        backgroundColor: `var(--color-bg-surface, ${semantic.bgSurface})`,
        borderWidth: "1px",
        borderStyle: "dashed",
        borderColor: `var(--color-border-default, ${semantic.borderDefault})`,
        borderRadius: `var(--radius-lg, ${DATABUDDY_TOKENS.radius.lg})`,
        fontFamily: `var(--font-sans, ${DATABUDDY_TOKENS.typography.fontFamily.sans})`,
        ...style,
      }}
    >
      {icon != null && (
        <div
          aria-hidden="true"
          style={{
            display: "inline-flex",
            alignItems: "center",
            justifyContent: "center",
            width: "48px",
            height: "48px",
            borderRadius: `var(--radius-md, ${DATABUDDY_TOKENS.radius.md})`,
            backgroundColor: `var(--color-bg-canvas, ${semantic.bgCanvas})`,
            borderWidth: "1px",
            borderStyle: "solid",
            borderColor: `var(--color-border-default, ${semantic.borderDefault})`,
            color: `var(--color-icon-default, ${semantic.iconDefault})`,
          }}
        >
          {icon}
        </div>
      )}
      <h3
        style={{
          margin: 0,
          fontSize: "16px",
          lineHeight: "24px",
          fontWeight: 600,
          color: `var(--color-text-primary, ${semantic.textPrimary})`,
        }}
      >
        {title}
      </h3>
      {description !== undefined && (
        <p
          style={{
            margin: 0,
            maxWidth: "420px",
            fontSize: "14px",
            lineHeight: "20px",
            color: `var(--color-text-secondary, ${semantic.textSecondary})`,
          }}
        >
          {description}
        </p>
      )}
      {action != null && <div style={{ marginTop: "4px" }}>{action}</div>}
    </section>
  );
}
