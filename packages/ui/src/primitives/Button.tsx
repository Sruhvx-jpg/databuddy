import { LoaderCircle } from "lucide-react";
import {
  forwardRef,
  type ButtonHTMLAttributes,
  type CSSProperties,
  type ReactNode,
} from "react";
import { DATABUDDY_TOKENS } from "../tokens/theme.js";
import { cx } from "./cx.js";

export type ButtonVariant = "primary" | "secondary" | "ghost" | "danger";
export type ButtonSize = "sm" | "md" | "lg";

export interface ButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  readonly variant?: ButtonVariant | undefined;
  readonly size?: ButtonSize | undefined;
  readonly loading?: boolean | undefined;
  readonly leftIcon?: ReactNode | undefined;
  readonly rightIcon?: ReactNode | undefined;
}

function getVariantStyle(variant: ButtonVariant): CSSProperties {
  const { semantic } = DATABUDDY_TOKENS.colors;
  switch (variant) {
    case "primary":
      return {
        backgroundColor: `var(--color-brand-primary, ${semantic.brandPrimary})`,
        color: `var(--color-bg-canvas, ${semantic.bgCanvas})`,
        borderColor: `var(--color-brand-primary, ${semantic.brandPrimary})`,
      };
    case "secondary":
      return {
        backgroundColor: `var(--color-bg-surface, ${semantic.bgSurface})`,
        color: `var(--color-text-primary, ${semantic.textPrimary})`,
        borderColor: `var(--color-border-default, ${semantic.borderDefault})`,
      };
    case "ghost":
      return {
        backgroundColor: "transparent",
        color: `var(--color-text-primary, ${semantic.textPrimary})`,
        borderColor: "transparent",
      };
    case "danger":
      return {
        backgroundColor: `var(--color-bg-surface, ${semantic.bgSurface})`,
        color: `var(--color-brand-primary, ${semantic.brandPrimary})`,
        borderColor: `var(--color-brand-primary, ${semantic.brandPrimary})`,
      };
  }
}

function getSizeStyle(size: ButtonSize): CSSProperties {
  switch (size) {
    case "sm":
      return {
        height: "32px",
        padding: "0 12px",
        fontSize: "12px",
        lineHeight: "16px",
        gap: "6px",
      };
    case "md":
      return {
        height: "40px",
        padding: "0 16px",
        fontSize: "14px",
        lineHeight: "20px",
        gap: "8px",
      };
    case "lg":
      return {
        height: "48px",
        padding: "0 24px",
        fontSize: "16px",
        lineHeight: "24px",
        gap: "10px",
      };
  }
}

export const Button = forwardRef<HTMLButtonElement, ButtonProps>(
  function Button(
    {
      variant = "primary",
      size = "md",
      loading = false,
      leftIcon,
      rightIcon,
      disabled,
      type = "button",
      className,
      style,
      children,
      ...rest
    },
    ref,
  ) {
    const isDisabled = Boolean(disabled) || loading;
    const computedStyle: CSSProperties = {
      display: "inline-flex",
      alignItems: "center",
      justifyContent: "center",
      borderWidth: variant === "danger" ? "2px" : "1px",
      borderStyle: "solid",
      borderRadius: `var(--radius-md, ${DATABUDDY_TOKENS.radius.md})`,
      fontFamily: `var(--font-sans, ${DATABUDDY_TOKENS.typography.fontFamily.sans})`,
      fontWeight: 600,
      cursor: isDisabled ? "not-allowed" : "pointer",
      opacity: isDisabled ? 0.6 : 1,
      transition: "background-color 150ms ease, border-color 150ms ease",
      ...getVariantStyle(variant),
      ...getSizeStyle(size),
      ...style,
    };

    return (
      <button
        ref={ref}
        type={type}
        disabled={isDisabled}
        aria-busy={loading || undefined}
        data-variant={variant}
        data-size={size}
        className={cx("db-button db-focus-ring", className)}
        style={computedStyle}
        {...rest}
      >
        {loading ? (
          <LoaderCircle
            size={16}
            aria-hidden="true"
            className="db-spin"
            data-testid="button-spinner"
          />
        ) : (
          leftIcon != null && (
            <span aria-hidden="true" style={{ display: "inline-flex" }}>
              {leftIcon}
            </span>
          )
        )}
        <span>{children}</span>
        {!loading && rightIcon != null && (
          <span aria-hidden="true" style={{ display: "inline-flex" }}>
            {rightIcon}
          </span>
        )}
      </button>
    );
  },
);
