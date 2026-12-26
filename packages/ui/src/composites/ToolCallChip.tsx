import { AlertCircle, CheckCircle2, Wrench } from "lucide-react";
import type { CSSProperties, HTMLAttributes, ReactNode } from "react";
import { cx } from "../primitives/cx.js";
import { DATABUDDY_TOKENS } from "../tokens/theme.js";

export type ToolCallStatus = "running" | "completed" | "error";

export interface ToolCallChipProps extends HTMLAttributes<HTMLDivElement> {
  readonly toolName: string;
  readonly status: ToolCallStatus;
  readonly summary?: string | undefined;
}

function getStatusStyles(status: ToolCallStatus): {
  readonly borderColor: string;
  readonly borderWidth: string;
  readonly backgroundColor: string;
  readonly iconColor: string;
  readonly label: string;
} {
  const { semantic } = DATABUDDY_TOKENS.colors;
  switch (status) {
    case "running":
      return {
        borderColor: `var(--color-accent-gold, ${semantic.accentGold})`,
        borderWidth: "1px",
        backgroundColor: `var(--color-bg-canvas, ${semantic.bgCanvas})`,
        iconColor: `var(--color-accent-gold, ${semantic.accentGold})`,
        label: "running",
      };
    case "completed":
      return {
        borderColor: `var(--color-border-default, ${semantic.borderDefault})`,
        borderWidth: "1px",
        backgroundColor: `var(--color-bg-surface, ${semantic.bgSurface})`,
        iconColor: `var(--color-border-default, ${semantic.borderDefault})`,
        label: "completed",
      };
    case "error":
      return {
        borderColor: `var(--color-brand-primary, ${semantic.brandPrimary})`,
        borderWidth: "2px",
        backgroundColor: `var(--color-bg-surface, ${semantic.bgSurface})`,
        iconColor: `var(--color-brand-primary, ${semantic.brandPrimary})`,
        label: "error",
      };
  }
}

function renderStatusIcon(status: ToolCallStatus): ReactNode {
  switch (status) {
    case "running":
      return <Wrench size={14} aria-hidden="true" />;
    case "completed":
      return <CheckCircle2 size={14} aria-hidden="true" />;
    case "error":
      return <AlertCircle size={14} aria-hidden="true" />;
  }
}

export function ToolCallChip({
  toolName,
  status,
  summary,
  className,
  style,
  "aria-label": ariaLabel,
  ...rest
}: ToolCallChipProps) {
  const { semantic } = DATABUDDY_TOKENS.colors;
  const statusStyles = getStatusStyles(status);
  const computedAriaLabel =
    ariaLabel ??
    (summary !== undefined
      ? `Tool ${toolName}: ${statusStyles.label} - ${summary}`
      : `Tool ${toolName}: ${statusStyles.label}`);

  const chipStyle: CSSProperties = {
    display: "inline-flex",
    alignItems: "center",
    gap: `var(--space-2, ${DATABUDDY_TOKENS.spacing[2]})`,
    padding: "4px 10px",
    borderStyle: "solid",
    borderWidth: statusStyles.borderWidth,
    borderColor: statusStyles.borderColor,
    borderRadius: `var(--radius-sm, ${DATABUDDY_TOKENS.radius.sm})`,
    backgroundColor: statusStyles.backgroundColor,
    color: `var(--color-text-primary, ${semantic.textPrimary})`,
    fontFamily: `var(--font-sans, ${DATABUDDY_TOKENS.typography.fontFamily.sans})`,
    fontSize: "12px",
    lineHeight: "16px",
    maxWidth: "100%",
    ...style,
  };

  return (
    <div
      role="status"
      aria-label={computedAriaLabel}
      data-status={status}
      className={cx("db-tool-call-chip", className)}
      style={chipStyle}
      {...rest}
    >
      <span
        aria-hidden="true"
        style={{
          display: "inline-flex",
          color: statusStyles.iconColor,
          flexShrink: 0,
        }}
      >
        {renderStatusIcon(status)}
      </span>
      <code
        style={{
          fontFamily: `var(--font-mono, ${DATABUDDY_TOKENS.typography.fontFamily.mono})`,
          fontSize: "12px",
          lineHeight: "16px",
          fontWeight: 600,
          color: `var(--color-text-primary, ${semantic.textPrimary})`,
        }}
      >
        {toolName}
      </code>
      {summary !== undefined && (
        <span
          style={{
            color: `var(--color-text-secondary, ${semantic.textSecondary})`,
            fontWeight: 400,
            overflow: "hidden",
            textOverflow: "ellipsis",
            whiteSpace: "nowrap",
          }}
        >
          {summary}
        </span>
      )}
    </div>
  );
}
