import { Coins } from "lucide-react";
import type { CSSProperties, HTMLAttributes } from "react";
import { cx } from "../primitives/cx.js";
import { DATABUDDY_TOKENS } from "../tokens/theme.js";

export interface CreditBalancePillProps extends HTMLAttributes<HTMLDivElement> {
  readonly credits: number;
  readonly lowThreshold?: number | undefined;
  readonly label?: string | undefined;
}

export function CreditBalancePill({
  credits,
  lowThreshold = 5,
  label = "AI Credits",
  className,
  style,
  "aria-label": ariaLabel,
  ...rest
}: CreditBalancePillProps) {
  const { semantic } = DATABUDDY_TOKENS.colors;
  const isDepleted = credits <= 0;
  const isLow = credits <= lowThreshold;

  const computedAriaLabel =
    ariaLabel ??
    (isDepleted
      ? `${String(credits)} ${label} remaining (depleted)`
      : isLow
        ? `${String(credits)} ${label} remaining (low balance)`
        : `${String(credits)} ${label} remaining`);

  const pillStyle: CSSProperties = isDepleted
    ? {
        backgroundColor: `var(--color-bg-surface, ${semantic.bgSurface})`,
        borderColor: `var(--color-brand-primary, ${semantic.brandPrimary})`,
        borderWidth: "2px",
        color: `var(--color-brand-primary, ${semantic.brandPrimary})`,
      }
    : isLow
      ? {
          backgroundColor: `var(--color-accent-gold-trim, ${semantic.accentGoldTrim})`,
          borderColor: `var(--color-accent-gold, ${semantic.accentGold})`,
          borderWidth: "2px",
          color: `var(--color-text-primary, ${semantic.textPrimary})`,
        }
      : {
          backgroundColor: `var(--color-bg-canvas, ${semantic.bgCanvas})`,
          borderColor: `var(--color-accent-gold, ${semantic.accentGold})`,
          borderWidth: "1px",
          color: `var(--color-text-primary, ${semantic.textPrimary})`,
        };

  const iconColor = isDepleted
    ? `var(--color-brand-primary, ${semantic.brandPrimary})`
    : isLow
      ? `var(--color-text-primary, ${semantic.textPrimary})`
      : `var(--color-accent-gold, ${semantic.accentGold})`;

  return (
    <div
      role="status"
      aria-label={computedAriaLabel}
      data-low={isLow ? "true" : "false"}
      data-depleted={isDepleted ? "true" : "false"}
      className={cx("db-credit-balance-pill", className)}
      style={{
        display: "inline-flex",
        alignItems: "center",
        gap: `var(--space-2, ${DATABUDDY_TOKENS.spacing[2]})`,
        padding: "6px 12px",
        borderStyle: "solid",
        borderRadius: `var(--radius-md, ${DATABUDDY_TOKENS.radius.md})`,
        fontFamily: `var(--font-mono, ${DATABUDDY_TOKENS.typography.fontFamily.mono})`,
        fontSize: "12px",
        lineHeight: "16px",
        fontWeight: 600,
        whiteSpace: "nowrap",
        ...pillStyle,
        ...style,
      }}
      {...rest}
    >
      <Coins
        size={15}
        aria-hidden="true"
        style={{ color: iconColor, flexShrink: 0 }}
      />
      <span>
        {credits} {label}
      </span>
    </div>
  );
}
