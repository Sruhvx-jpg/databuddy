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

export interface ModalProps {
  readonly open: boolean;
  readonly onClose: () => void;
  readonly title: string;
  readonly description?: string | undefined;
  readonly children: ReactNode;
  readonly footer?: ReactNode | undefined;
  readonly className?: string | undefined;
  readonly style?: CSSProperties | undefined;
}

export function Modal({
  open,
  onClose,
  title,
  description,
  children,
  footer,
  className,
  style,
}: ModalProps) {
  const titleId = useId();
  const descriptionId = useId();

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

  return (
    <div
      data-testid="modal-backdrop"
      onClick={handleBackdropClick}
      style={{
        position: "fixed",
        inset: 0,
        zIndex: 50,
        display: "flex",
        alignItems: "center",
        justifyContent: "center",
        padding: `var(--space-4, ${DATABUDDY_TOKENS.spacing[4]})`,
        backgroundColor: "rgba(19, 78, 74, 0.35)",
      }}
    >
      <div
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        aria-describedby={description !== undefined ? descriptionId : undefined}
        className={cx("db-modal", className)}
        style={{
          width: "100%",
          maxWidth: "520px",
          backgroundColor: `var(--color-bg-surface, ${semantic.bgSurface})`,
          borderWidth: "1px",
          borderStyle: "solid",
          borderColor: `var(--color-border-default, ${semantic.borderDefault})`,
          borderRadius: `var(--radius-lg, ${DATABUDDY_TOKENS.radius.lg})`,
          color: `var(--color-text-primary, ${semantic.textPrimary})`,
          fontFamily: `var(--font-sans, ${DATABUDDY_TOKENS.typography.fontFamily.sans})`,
          ...style,
        }}
      >
        <div
          style={{
            display: "flex",
            alignItems: "flex-start",
            justifyContent: "space-between",
            gap: `var(--space-3, ${DATABUDDY_TOKENS.spacing[3]})`,
            padding: `var(--space-4, ${DATABUDDY_TOKENS.spacing[4]})`,
            borderBottomWidth: "1px",
            borderBottomStyle: "solid",
            borderBottomColor: `var(--color-border-default, ${semantic.borderDefault})`,
          }}
        >
          <div>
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
            {description !== undefined && (
              <p
                id={descriptionId}
                style={{
                  margin: "4px 0 0",
                  fontSize: "14px",
                  lineHeight: "20px",
                  color: `var(--color-text-secondary, ${semantic.textSecondary})`,
                }}
              >
                {description}
              </p>
            )}
          </div>
          <button
            type="button"
            aria-label="Close modal"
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
