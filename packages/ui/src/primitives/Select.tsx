import { ChevronDown } from "lucide-react";
import {
  forwardRef,
  type CSSProperties,
  type SelectHTMLAttributes,
} from "react";
import { DATABUDDY_TOKENS } from "../tokens/theme.js";
import { cx } from "./cx.js";

export interface SelectOption {
  readonly value: string;
  readonly label: string;
  readonly disabled?: boolean | undefined;
}

export interface SelectProps extends SelectHTMLAttributes<HTMLSelectElement> {
  readonly invalid?: boolean | undefined;
  readonly options?: readonly SelectOption[] | undefined;
  readonly placeholder?: string | undefined;
}

export const Select = forwardRef<HTMLSelectElement, SelectProps>(
  function Select(
    {
      invalid = false,
      options,
      placeholder,
      children,
      className,
      style,
      disabled,
      ...rest
    },
    ref,
  ) {
    const { semantic } = DATABUDDY_TOKENS.colors;

    const selectStyle: CSSProperties = {
      width: "100%",
      height: "40px",
      paddingLeft: "12px",
      paddingRight: "36px",
      appearance: "none",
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
      cursor: disabled === true ? "not-allowed" : "pointer",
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
        <select
          ref={ref}
          disabled={disabled}
          aria-invalid={invalid || undefined}
          data-invalid={invalid ? "true" : undefined}
          className={cx("db-select db-focus-ring", className)}
          style={selectStyle}
          {...rest}
        >
          {placeholder !== undefined && (
            <option value="" disabled>
              {placeholder}
            </option>
          )}
          {options !== undefined
            ? options.map((option) => (
                <option
                  key={option.value}
                  value={option.value}
                  disabled={option.disabled}
                >
                  {option.label}
                </option>
              ))
            : children}
        </select>
        <ChevronDown
          size={16}
          aria-hidden="true"
          style={{
            position: "absolute",
            right: "12px",
            pointerEvents: "none",
            color: `var(--color-icon-default, ${semantic.iconDefault})`,
          }}
        />
      </div>
    );
  },
);
