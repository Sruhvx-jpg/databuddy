import { CircleAlert, Coins, Info, TriangleAlert } from "lucide-react";
import type { CSSProperties, ReactNode } from "react";
import { DATABUDDY_TOKENS } from "../tokens/theme.js";
import { cx } from "./cx.js";

export type AlertBannerTone = "info" | "warning" | "error" | "credits";

export interface AlertBannerProps {
  readonly tone: AlertBannerTone;
  readonly title: string;
  readonly message?: string | undefined;
  readonly action?: ReactNode | undefined;
  readonly className?: string | undefined;
  readonly style?: CSSProperties | undefined;
}

function getToneAccentColor(tone: AlertBannerTone): string {
  const { semantic } = DATABUDDY_TOKENS.colors;
  switch (tone) {
    case "info":
      return `var(--color-border-default, ${semantic.borderDefault})`;
    case "warning":
      return `var(--color-accent-gold-trim, ${semantic.accentGoldTrim})`;
    case "error":
      return `var(--color-brand-primary, ${semantic.brandPrimary})`;
    case "credits":
      return `var(--color-accent-gold, ${semantic.accentGold})`;
  }
}

function renderToneIcon(tone: AlertBannerTone): ReactNode {
  switch (tone) {
    case "info":
      return <Info size={18} aria-hidden="true" />;
    case "warning":
      return <TriangleAlert size={18} aria-hidden="true" />;
    case "error":
      return <CircleAlert size={18} aria-hidden="true" />;
    case "credits":
      return <Coins size={18} aria-hidden="true" />;
  }
}

export function AlertBanner({
  tone,
  title,
  message,
  action,
  className,
  style,
}: AlertBannerProps) {
  const { semantic } = DATABUDDY_TOKENS.colors;
  const accentColor = getToneAccentColor(tone);

  return (
    <div
      role="alert"
      data-tone={tone}
      className={cx("db-alert-banner", className)}
      style={{
        display: "flex",
        alignItems: "flex-start",
        justifyContent: "space-between",
        gap: `var(--space-3, ${DATABUDDY_TOKENS.spacing[3]})`,
        padding: `var(--space-4, ${DATABUDDY_TOKENS.spacing[4]})`,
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
          gap: `var(--space-3, ${DATABUDDY_TOKENS.spacing[3]})`,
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
          {renderToneIcon(tone)}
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
                margin: "4px 0 0",
                fontSize: "14px",
                lineHeight: "20px",
                color: `var(--color-text-secondary, ${semantic.textSecondary})`,
              }}
            >
              {message}
            </p>
          )}
        </div>
      </div>
      {action != null && <div style={{ flexShrink: 0 }}>{action}</div>}
    </div>
  );
}
