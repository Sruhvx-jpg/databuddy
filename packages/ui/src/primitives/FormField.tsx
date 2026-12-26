import {
  cloneElement,
  isValidElement,
  type CSSProperties,
  type ReactElement,
  type ReactNode,
} from "react";
import { DATABUDDY_TOKENS } from "../tokens/theme.js";
import { cx } from "./cx.js";

export interface FormFieldProps {
  readonly label: string;
  readonly htmlFor: string;
  readonly required?: boolean | undefined;
  readonly hint?: string | undefined;
  readonly error?: string | undefined;
  readonly className?: string | undefined;
  readonly style?: CSSProperties | undefined;
  readonly children: ReactNode;
}

interface DescribableControlProps {
  id?: string | undefined;
  "aria-describedby"?: string | undefined;
  "aria-invalid"?: boolean | undefined;
  "aria-required"?: boolean | undefined;
}

export function FormField({
  label,
  htmlFor,
  required = false,
  hint,
  error,
  className,
  style,
  children,
}: FormFieldProps) {
  const { semantic } = DATABUDDY_TOKENS.colors;
  const hintId = hint !== undefined ? `${htmlFor}-hint` : undefined;
  const errorId = error !== undefined ? `${htmlFor}-error` : undefined;

  const describedByIds = [hintId, errorId].filter(
    (value): value is string => value !== undefined,
  );

  let renderedControl: ReactNode = children;
  if (isValidElement<DescribableControlProps>(children)) {
    const childElement: ReactElement<DescribableControlProps> = children;
    const existingDescribedBy = childElement.props["aria-describedby"];
    const mergedDescribedBy = [existingDescribedBy, ...describedByIds]
      .filter((value): value is string => Boolean(value))
      .join(" ");

    const injectedProps: DescribableControlProps = {};
    if (childElement.props.id === undefined) {
      injectedProps.id = htmlFor;
    }
    if (mergedDescribedBy.length > 0) {
      injectedProps["aria-describedby"] = mergedDescribedBy;
    }
    if (error !== undefined) {
      injectedProps["aria-invalid"] = true;
    }
    if (required) {
      injectedProps["aria-required"] = true;
    }

    renderedControl = cloneElement(childElement, injectedProps);
  }

  return (
    <div
      className={cx("db-form-field", className)}
      style={{
        display: "flex",
        flexDirection: "column",
        gap: `var(--space-2, ${DATABUDDY_TOKENS.spacing[2]})`,
        width: "100%",
        ...style,
      }}
    >
      <label
        htmlFor={htmlFor}
        style={{
          fontFamily: `var(--font-sans, ${DATABUDDY_TOKENS.typography.fontFamily.sans})`,
          fontSize: "12px",
          lineHeight: "16px",
          fontWeight: 600,
          color: `var(--color-text-primary, ${semantic.textPrimary})`,
        }}
      >
        {label}
        {required && (
          <>
            <span
              aria-hidden="true"
              style={{
                marginLeft: "4px",
                color: `var(--color-brand-primary, ${semantic.brandPrimary})`,
              }}
            >
              *
            </span>
            <span className="db-sr-only"> (required)</span>
          </>
        )}
      </label>
      {renderedControl}
      {hint !== undefined && (
        <p
          id={hintId}
          style={{
            margin: 0,
            fontFamily: `var(--font-sans, ${DATABUDDY_TOKENS.typography.fontFamily.sans})`,
            fontSize: "12px",
            lineHeight: "16px",
            color: `var(--color-text-secondary, ${semantic.textSecondary})`,
          }}
        >
          {hint}
        </p>
      )}
      {error !== undefined && (
        <p
          id={errorId}
          role="alert"
          style={{
            margin: 0,
            fontFamily: `var(--font-sans, ${DATABUDDY_TOKENS.typography.fontFamily.sans})`,
            fontSize: "12px",
            lineHeight: "16px",
            fontWeight: 600,
            color: `var(--color-brand-primary, ${semantic.brandPrimary})`,
          }}
        >
          {error}
        </p>
      )}
    </div>
  );
}
