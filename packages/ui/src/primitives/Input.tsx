import {
  forwardRef,
  type CSSProperties,
  type InputHTMLAttributes,
  type ReactNode,
} from "react";
import { DATABUDDY_TOKENS } from "../tokens/theme.js";
import { cx } from "./cx.js";

export interface InputProps extends InputHTMLAttributes<HTMLInputElement> {
  readonly invalid?: boolean | undefined;
  readonly leftIcon?: ReactNode | undefined;
}

export const Input = forwardRef<HTMLInputElement, InputProps>(function Input(
  { invalid = false, leftIcon, className, style, disabled, ...rest },
  ref,
) {
  const { semantic } = DATABUDDY_TOKENS.colors;

  const wrapperStyle: CSSProperties = {
    position: "relative",
    display: "flex",
    alignItems: "center",
    width: "100%",
  };

  const inputStyle: CSSProperties = {
    width: "100%",
    height: "40px",
    paddingLeft: leftIcon != null ? "36px" : "12px",
    paddingRight: "12px",
    borderRadius: `var(--radius-md, ${DATABUDDY_TOKENS.radius.md})`,
    borderWidth: "1px",
    borderStyle: "solid",
    borderColor: invalid
      ? `var(--color-brand-primary, ${semantic.brandPrimary})`
      : `var(--color-border-default, ${semantic.borderDefault})`,
    backgroundColor: `var(--color-bg-surface, ${semantic.bgSurface})`,
    color: `var(--color-text-primary, ${semantic.textPrimary})`,
    fontFamily: `var(--font-sans, ${DATABUDDY_TOKENS.typography.fontFamily.sans})`,
    fontSize: "14px",
    lineHeight: "20px",
    opacity: disabled === true ? 0.6 : 1,
    boxSizing: "border-box",
    ...style,
  };

  return (
    <div style={wrapperStyle}>
      {leftIcon != null && (
        <span
          aria-hidden="true"
          style={{
            position: "absolute",
            left: "12px",
            display: "inline-flex",
            alignItems: "center",
            color: `var(--color-icon-default, ${semantic.iconDefault})`,
            pointerEvents: "none",
          }}
        >
          {leftIcon}
        </span>
      )}
      <input
        ref={ref}
        disabled={disabled}
        aria-invalid={invalid || undefined}
        data-invalid={invalid ? "true" : undefined}
        className={cx("db-input db-focus-ring", className)}
        style={inputStyle}
        {...rest}
      />
    </div>
  );
});
