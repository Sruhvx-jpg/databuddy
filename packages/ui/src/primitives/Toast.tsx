import { CircleAlert, CircleCheck, Info, TriangleAlert, X } from "lucide-react";
import type { CSSProperties, ReactNode } from "react";
import { DATABUDDY_TOKENS } from "../tokens/theme.js";
import { cx } from "./cx.js";

export type ToastTone = "info" | "success" | "warning" | "error";

export interface ToastProps {
  readonly tone: ToastTone;
  readonly title: string;
  readonly message?: string | undefined;
  readonly onDismiss?: (() => void) | undefined;
  readonly className?: string | undefined;
  readonly style?: CSSProperties | undefined;
}

function getToneAccentColor(tone: ToastTone): string {
  const { semantic } = DATABUDDY_TOKENS.colors;
  switch (tone) {
    case "info":
      return `var(--color-border-default, ${semantic.borderDefault})`;
    case "success":
      return `var(--color-text-primary, ${semantic.textPrimary})`;
    case "warning":
      return `var(--color-accent-gold, ${semantic.accentGold})`;
    case "error":
      return `var(--color-brand-primary, ${semantic.brandPrimary})`;
  }
}

function renderToastIcon(tone: ToastTone): ReactNode {
  switch (tone) {
    case "info":
      return <Info size={18} aria-hidden="true" />;
    case "success":
      return <CircleCheck size={18} aria-hidden="true" />;
    case "warning":
      return <TriangleAlert size={18} aria-hidden="true" />;
    case "error":
      return <CircleAlert size={18} aria-hidden="true" />;
  }
}

export function Toast({
  tone,
  title,
  message,
  onDismiss,
  className,
  style,
}: ToastProps) {
  const { semantic } = DATABUDDY_TOKENS.colors;
  const accentColor = getToneAccentColor(tone);

  return (
    <div
      role="status"
      aria-live="polite"
      data-tone={tone}
      className={cx("db-toast", className)}
      style={{
        display: "flex",
        alignItems: "flex-start",
        justifyContent: "space-between",
        gap: `var(--space-3, ${DATABUDDY_TOKENS.spacing[3]})`,
        padding: `var(--space-3, ${DATABUDDY_TOKENS.spacing[3]}) var(--space-4, ${DATABUDDY_TOKENS.spacing[4]})`,
        backgroundColor: `var(--color-bg-surface, ${semantic.bgSurface})`,
        borderWidth: "1px",
        borderStyle: "solid",
        borderColor: accentColor,
        borderLeftWidth: "4px",
        borderRadius: `var(--radius-md, ${DATABUDDY_TOKENS.radius.md})`,
        color: `var(--color-text-primary, ${semantic.textPrimary})`,
        fontFamily: `var(--font-sans, ${DATABUDDY_TOKENS.typography.fontFamily.sans})`,
        ...style,
      }}
    >
      <div
        style={{
          display: "flex",
          alignItems: "flex-start",
          gap: `var(--space-2, ${DATABUDDY_TOKENS.spacing[2]})`,
        }}
      >
        <span
          style={{
            display: "inline-flex",
            marginTop: "2px",
            color: accentColor,
            flexShrink: 0,
          }}
        >
          {renderToastIcon(tone)}
        </span>
        <div>
          <p
            style={{
              margin: 0,
              fontSize: "14px",
              lineHeight: "20px",
              fontWeight: 600,
              color: `var(--color-text-primary, ${semantic.textPrimary})`,
            }}
          >
            {title}
          </p>
          {message !== undefined && (
            <p
              style={{
                margin: "2px 0 0",
                fontSize: "13px",
                lineHeight: "18px",
                color: `var(--color-text-secondary, ${semantic.textSecondary})`,
              }}
            >
              {message}
            </p>
          )}
        </div>
      </div>
      {onDismiss !== undefined && (
        <button
          type="button"
          aria-label="Dismiss notification"
          onClick={onDismiss}
          className="db-focus-ring"
          style={{
            display: "inline-flex",
            alignItems: "center",
            justifyContent: "center",
            width: "24px",
            height: "24px",
            border: "none",
            borderRadius: `var(--radius-sm, ${DATABUDDY_TOKENS.radius.sm})`,
            backgroundColor: "transparent",
            color: `var(--color-icon-default, ${semantic.iconDefault})`,
            cursor: "pointer",
            flexShrink: 0,
          }}
        >
          <X size={16} aria-hidden="true" />
        </button>
      )}
    </div>
  );
}
