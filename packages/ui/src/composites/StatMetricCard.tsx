import type { CSSProperties, HTMLAttributes, ReactNode } from "react";
import { Badge, type BadgeTone } from "../primitives/Badge.js";
import { Card } from "../primitives/Card.js";
import { cx } from "../primitives/cx.js";
import { DATABUDDY_TOKENS } from "../tokens/theme.js";

export interface StatMetricBadge {
  readonly label: string;
  readonly tone?: BadgeTone | undefined;
}

export interface StatMetricCardProps extends HTMLAttributes<HTMLDivElement> {
  readonly label: string;
  readonly value: string | number;
  readonly helperText?: string | undefined;
  readonly badge?: string | StatMetricBadge | undefined;
  readonly badgeTone?: BadgeTone | undefined;
  readonly icon?: ReactNode | undefined;
}

export function StatMetricCard({
  label,
  value,
  helperText,
  badge,
  badgeTone = "gold",
  icon,
  className,
  style,
  ...rest
}: StatMetricCardProps) {
  const { semantic } = DATABUDDY_TOKENS.colors;

  const resolvedBadge: StatMetricBadge | undefined =
    typeof badge === "string"
      ? { label: badge, tone: badgeTone }
      : badge !== undefined
        ? { label: badge.label, tone: badge.tone ?? badgeTone }
        : undefined;

  const cardStyle: CSSProperties = {
    padding: `var(--space-4, ${DATABUDDY_TOKENS.spacing[4]})`,
    display: "flex",
    flexDirection: "column",
    gap: `var(--space-2, ${DATABUDDY_TOKENS.spacing[2]})`,
    ...style,
  };

  return (
    <Card
      className={cx("db-stat-metric-card", className)}
      style={cardStyle}
      {...rest}
    >
      <div
        style={{
          display: "flex",
          alignItems: "center",
          justifyContent: "space-between",
          gap: `var(--space-2, ${DATABUDDY_TOKENS.spacing[2]})`,
        }}
      >
        <div
          style={{
            display: "inline-flex",
            alignItems: "center",
            gap: `var(--space-2, ${DATABUDDY_TOKENS.spacing[2]})`,
            minWidth: 0,
          }}
        >
          {icon != null && (
            <span
              aria-hidden="true"
              style={{
                display: "inline-flex",
                color: `var(--color-icon-default, ${semantic.iconDefault})`,
                flexShrink: 0,
              }}
            >
              {icon}
            </span>
          )}
          <span
            style={{
              fontSize: "12px",
              lineHeight: "16px",
              fontWeight: 600,
              color: `var(--color-text-secondary, ${semantic.textSecondary})`,
            }}
          >
            {label}
          </span>
        </div>

        {resolvedBadge !== undefined && (
          <Badge tone={resolvedBadge.tone ?? "gold"}>
            {resolvedBadge.label}
          </Badge>
        )}
      </div>

      <div
        style={{
          fontFamily: `var(--font-mono, ${DATABUDDY_TOKENS.typography.fontFamily.mono})`,
          fontSize: "24px",
          lineHeight: "30px",
          fontWeight: 700,
          color: `var(--color-text-primary, ${semantic.textPrimary})`,
          wordBreak: "break-word",
        }}
      >
        {value}
      </div>

      {helperText !== undefined && (
        <p
          style={{
            margin: 0,
            fontSize: "12px",
            lineHeight: "16px",
            color: `var(--color-text-secondary, ${semantic.textSecondary})`,
          }}
        >
          {helperText}
        </p>
      )}
    </Card>
  );
}
