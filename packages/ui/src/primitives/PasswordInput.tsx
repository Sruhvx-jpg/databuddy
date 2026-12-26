import { Eye, EyeOff } from "lucide-react";
import {
  forwardRef,
  useState,
  type CSSProperties,
  type InputHTMLAttributes,
} from "react";
import { DATABUDDY_TOKENS } from "../tokens/theme.js";
import { cx } from "./cx.js";

export interface PasswordInputProps extends Omit<
  InputHTMLAttributes<HTMLInputElement>,
  "type"
> {
  readonly invalid?: boolean | undefined;
}

export const PasswordInput = forwardRef<HTMLInputElement, PasswordInputProps>(
  function PasswordInput(
    { invalid = false, className, style, disabled, ...rest },
    ref,
  ) {
    const [visible, setVisible] = useState(false);
    const { semantic } = DATABUDDY_TOKENS.colors;

    const inputStyle: CSSProperties = {
      width: "100%",
      height: "40px",
      paddingLeft: "12px",
      paddingRight: "40px",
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
      <div
        style={{
          position: "relative",
          display: "flex",
          alignItems: "center",
          width: "100%",
        }}
      >
        <input
          ref={ref}
          type={visible ? "text" : "password"}
          disabled={disabled}
          aria-invalid={invalid || undefined}
          data-invalid={invalid ? "true" : undefined}
          className={cx("db-password-input db-focus-ring", className)}
          style={inputStyle}
          {...rest}
        />
        <button
          type="button"
          disabled={disabled}
          aria-label={visible ? "Hide password" : "Show password"}
          aria-pressed={visible}
          onClick={() => {
            setVisible((prev) => !prev);
          }}
          className="db-focus-ring-teal"
          style={{
            position: "absolute",
            right: "6px",
            display: "inline-flex",
            alignItems: "center",
            justifyContent: "center",
            width: "28px",
            height: "28px",
            border: "none",
            borderRadius: `var(--radius-sm, ${DATABUDDY_TOKENS.radius.sm})`,
            backgroundColor: "transparent",
            color: `var(--color-icon-default, ${semantic.iconDefault})`,
            cursor: disabled === true ? "not-allowed" : "pointer",
          }}
        >
          {visible ? (
            <EyeOff size={16} aria-hidden="true" />
          ) : (
            <Eye size={16} aria-hidden="true" />
          )}
        </button>
      </div>
    );
  },
);
