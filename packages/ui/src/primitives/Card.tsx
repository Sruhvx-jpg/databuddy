import { forwardRef, type CSSProperties, type HTMLAttributes } from "react";
import { DATABUDDY_TOKENS } from "../tokens/theme.js";
import { cx } from "./cx.js";

export type CardProps = HTMLAttributes<HTMLDivElement>;
export type CardHeaderProps = HTMLAttributes<HTMLDivElement>;
export type CardContentProps = HTMLAttributes<HTMLDivElement>;
export type CardFooterProps = HTMLAttributes<HTMLDivElement>;

export interface CardTitleProps extends HTMLAttributes<HTMLHeadingElement> {
  readonly as?: "h1" | "h2" | "h3" | "h4" | undefined;
}

export const Card = forwardRef<HTMLDivElement, CardProps>(function Card(
  { className, style, ...rest },
  ref,
) {
  const { semantic } = DATABUDDY_TOKENS.colors;
  const computedStyle: CSSProperties = {
    backgroundColor: `var(--color-bg-surface, ${semantic.bgSurface})`,
    borderWidth: "1px",
    borderStyle: "solid",
    borderColor: `var(--color-border-default, ${semantic.borderDefault})`,
    borderRadius: `var(--radius-lg, ${DATABUDDY_TOKENS.radius.lg})`,
    color: `var(--color-text-primary, ${semantic.textPrimary})`,
    fontFamily: `var(--font-sans, ${DATABUDDY_TOKENS.typography.fontFamily.sans})`,
    ...style,
  };

  return (
    <div
      ref={ref}
      className={cx("db-card", className)}
      style={computedStyle}
      {...rest}
    />
  );
});

export const CardHeader = forwardRef<HTMLDivElement, CardHeaderProps>(
  function CardHeader({ className, style, ...rest }, ref) {
    return (
      <div
        ref={ref}
        className={cx("db-card-header", className)}
        style={{
          padding: `var(--space-4, ${DATABUDDY_TOKENS.spacing[4]})`,
          borderBottomWidth: "1px",
          borderBottomStyle: "solid",
          borderBottomColor: `var(--color-border-default, ${DATABUDDY_TOKENS.colors.semantic.borderDefault})`,
          ...style,
        }}
        {...rest}
      />
    );
  },
);

export const CardTitle = forwardRef<HTMLHeadingElement, CardTitleProps>(
  function CardTitle({ as = "h3", className, style, ...rest }, ref) {
    const Heading = as;
    return (
      <Heading
        ref={ref}
        className={cx("db-card-title", className)}
        style={{
          margin: 0,
          fontSize: "16px",
          lineHeight: "24px",
          fontWeight: 600,
          color: `var(--color-text-primary, ${DATABUDDY_TOKENS.colors.semantic.textPrimary})`,
          ...style,
        }}
        {...rest}
      />
    );
  },
);

export const CardContent = forwardRef<HTMLDivElement, CardContentProps>(
  function CardContent({ className, style, ...rest }, ref) {
    return (
      <div
        ref={ref}
        className={cx("db-card-content", className)}
        style={{
          padding: `var(--space-4, ${DATABUDDY_TOKENS.spacing[4]})`,
          ...style,
        }}
        {...rest}
      />
    );
  },
);

export const CardFooter = forwardRef<HTMLDivElement, CardFooterProps>(
  function CardFooter({ className, style, ...rest }, ref) {
    return (
      <div
        ref={ref}
        className={cx("db-card-footer", className)}
        style={{
          padding: `var(--space-4, ${DATABUDDY_TOKENS.spacing[4]})`,
          borderTopWidth: "1px",
          borderTopStyle: "solid",
          borderTopColor: `var(--color-border-default, ${DATABUDDY_TOKENS.colors.semantic.borderDefault})`,
          display: "flex",
          alignItems: "center",
          justifyContent: "flex-end",
          gap: `var(--space-2, ${DATABUDDY_TOKENS.spacing[2]})`,
          ...style,
        }}
        {...rest}
      />
    );
  },
);
