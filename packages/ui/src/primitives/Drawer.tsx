import { X } from "lucide-react";
import {
  useEffect,
  useId,
  type CSSProperties,
  type MouseEvent,
  type ReactNode,
} from "react";
import { DATABUDDY_TOKENS } from "../tokens/theme.js";
import { cx } from "./cx.js";

export type DrawerSide = "left" | "right";

export interface DrawerProps {
  readonly open: boolean;
  readonly onClose: () => void;
  readonly title: string;
  readonly side?: DrawerSide | undefined;
  readonly children: ReactNode;
  readonly footer?: ReactNode | undefined;
  readonly className?: string | undefined;
  readonly style?: CSSProperties | undefined;
}

export function Drawer({
  open,
  onClose,
  title,
  side = "right",
  children,
  footer,
  className,
  style,
}: DrawerProps) {
  const titleId = useId();

  useEffect(() => {
    if (!open) {
      return;
    }

    function handleKeyDown(event: KeyboardEvent) {
      if (event.key === "Escape") {
        onClose();
      }
    }

    document.addEventListener("keydown", handleKeyDown);
    return () => {
      document.removeEventListener("keydown", handleKeyDown);
    };
  }, [open, onClose]);

  if (!open) {
    return null;
  }

  const { semantic } = DATABUDDY_TOKENS.colors;

  function handleBackdropClick(event: MouseEvent<HTMLDivElement>) {
    if (event.target === event.currentTarget) {
      onClose();
    }
  }

  const borderStyle: CSSProperties =
    side === "right"
      ? {
          borderLeftWidth: "1px",
          borderLeftStyle: "solid",
          borderLeftColor: `var(--color-border-default, ${semantic.borderDefault})`,
        }
      : {
          borderRightWidth: "1px",
          borderRightStyle: "solid",
          borderRightColor: `var(--color-border-default, ${semantic.borderDefault})`,
        };

  return (
    <div
      data-testid="drawer-backdrop"
      onClick={handleBackdropClick}
      style={{
        position: "fixed",
        inset: 0,
        zIndex: 50,
        display: "flex",
        justifyContent: side === "right" ? "flex-end" : "flex-start",
        backgroundColor: "rgba(19, 78, 74, 0.35)",
      }}
    >
      <div
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        data-side={side}
        className={cx("db-drawer", className)}
        style={{
          display: "flex",
          flexDirection: "column",
          width: "100%",
          maxWidth: "420px",
          height: "100%",
          backgroundColor: `var(--color-bg-surface, ${semantic.bgSurface})`,
          color: `var(--color-text-primary, ${semantic.textPrimary})`,
          fontFamily: `var(--font-sans, ${DATABUDDY_TOKENS.typography.fontFamily.sans})`,
          ...borderStyle,
          ...style,
        }}
      >
        <div
          style={{
            display: "flex",
            alignItems: "center",
            justifyContent: "space-between",
            padding: `var(--space-4, ${DATABUDDY_TOKENS.spacing[4]})`,
            borderBottomWidth: "1px",
            borderBottomStyle: "solid",
            borderBottomColor: `var(--color-border-default, ${semantic.borderDefault})`,
          }}
        >
          <h2
            id={titleId}
            style={{
              margin: 0,
              fontSize: "20px",
              lineHeight: "28px",
              fontWeight: 600,
              color: `var(--color-text-primary, ${semantic.textPrimary})`,
            }}
          >
            {title}
          </h2>
          <button
            type="button"
            aria-label="Close drawer"
            onClick={onClose}
            className="db-focus-ring"
            style={{
              display: "inline-flex",
              alignItems: "center",
              justifyContent: "center",
              width: "32px",
              height: "32px",
              borderRadius: `var(--radius-sm, ${DATABUDDY_TOKENS.radius.sm})`,
              border: "none",
              backgroundColor: "transparent",
              color: `var(--color-icon-default, ${semantic.iconDefault})`,
              cursor: "pointer",
            }}
          >
            <X size={18} aria-hidden="true" />
          </button>
        </div>
        <div
          style={{
            flex: 1,
            overflowY: "auto",
            padding: `var(--space-4, ${DATABUDDY_TOKENS.spacing[4]})`,
          }}
        >
          {children}
        </div>
        {footer != null && (
          <div
            style={{
              display: "flex",
              alignItems: "center",
              justifyContent: "flex-end",
              gap: `var(--space-2, ${DATABUDDY_TOKENS.spacing[2]})`,
              padding: `var(--space-4, ${DATABUDDY_TOKENS.spacing[4]})`,
              borderTopWidth: "1px",
              borderTopStyle: "solid",
              borderTopColor: `var(--color-border-default, ${semantic.borderDefault})`,
            }}
          >
            {footer}
          </div>
        )}
      </div>
    </div>
  );
}
