import {
  useId,
  useRef,
  type CSSProperties,
  type KeyboardEvent,
  type ReactNode,
} from "react";
import { DATABUDDY_TOKENS } from "../tokens/theme.js";
import { cx } from "./cx.js";

export interface TabItem {
  readonly id: string;
  readonly label: string;
  readonly content: ReactNode;
  readonly disabled?: boolean | undefined;
  readonly icon?: ReactNode | undefined;
}

export interface TabsProps {
  readonly items: readonly TabItem[];
  readonly value: string;
  readonly onChange: (nextValue: string) => void;
  readonly ariaLabel?: string | undefined;
  readonly className?: string | undefined;
  readonly style?: CSSProperties | undefined;
}

export function Tabs({
  items,
  value,
  onChange,
  ariaLabel,
  className,
  style,
}: TabsProps) {
  const baseId = useId();
  const tabButtonRefs = useRef<Map<string, HTMLButtonElement>>(new Map());
  const { semantic } = DATABUDDY_TOKENS.colors;

  const enabledItems = items.filter((item) => item.disabled !== true);
  const activeItem =
    items.find((item) => item.id === value) ?? enabledItems.at(0);

  function focusAndSelect(target: TabItem | undefined) {
    if (target === undefined) {
      return;
    }
    onChange(target.id);
    tabButtonRefs.current.get(target.id)?.focus();
  }

  function handleTabKeyDown(
    event: KeyboardEvent<HTMLButtonElement>,
    itemId: string,
  ) {
    if (enabledItems.length === 0) {
      return;
    }

    const currentIndex = enabledItems.findIndex((item) => item.id === itemId);
    if (currentIndex < 0) {
      return;
    }

    switch (event.key) {
      case "ArrowRight": {
        event.preventDefault();
        const nextIndex = (currentIndex + 1) % enabledItems.length;
        focusAndSelect(enabledItems.at(nextIndex));
        break;
      }
      case "ArrowLeft": {
        event.preventDefault();
        const prevIndex =
          (currentIndex - 1 + enabledItems.length) % enabledItems.length;
        focusAndSelect(enabledItems.at(prevIndex));
        break;
      }
      case "Home": {
        event.preventDefault();
        focusAndSelect(enabledItems.at(0));
        break;
      }
      case "End": {
        event.preventDefault();
        focusAndSelect(enabledItems.at(enabledItems.length - 1));
        break;
      }
      default:
        break;
    }
  }

  return (
    <div
      className={cx("db-tabs", className)}
      style={{
        display: "flex",
        flexDirection: "column",
        gap: `var(--space-4, ${DATABUDDY_TOKENS.spacing[4]})`,
        fontFamily: `var(--font-sans, ${DATABUDDY_TOKENS.typography.fontFamily.sans})`,
        ...style,
      }}
    >
      <div
        role="tablist"
        aria-label={ariaLabel}
        style={{
          display: "flex",
          alignItems: "center",
          gap: `var(--space-2, ${DATABUDDY_TOKENS.spacing[2]})`,
          borderBottomWidth: "1px",
          borderBottomStyle: "solid",
          borderBottomColor: `var(--color-border-default, ${semantic.borderDefault})`,
        }}
      >
        {items.map((item) => {
          const isSelected = activeItem?.id === item.id;
          const tabId = `${baseId}-tab-${item.id}`;
          const panelId = `${baseId}-panel-${item.id}`;

          return (
            <button
              key={item.id}
              ref={(node) => {
                if (node !== null) {
                  tabButtonRefs.current.set(item.id, node);
                } else {
                  tabButtonRefs.current.delete(item.id);
                }
              }}
              id={tabId}
              type="button"
              role="tab"
              aria-selected={isSelected}
              aria-controls={panelId}
              tabIndex={isSelected ? 0 : -1}
              disabled={item.disabled}
              onClick={() => {
                if (item.disabled !== true) {
                  onChange(item.id);
                }
              }}
              onKeyDown={(event) => {
                handleTabKeyDown(event, item.id);
              }}
              className="db-tab db-focus-ring"
              style={{
                display: "inline-flex",
                alignItems: "center",
                gap: "6px",
                padding: "8px 12px",
                marginBottom: "-1px",
                border: "none",
                borderBottomWidth: "2px",
                borderBottomStyle: "solid",
                borderBottomColor: isSelected
                  ? `var(--color-brand-primary, ${semantic.brandPrimary})`
                  : "transparent",
                backgroundColor: "transparent",
                color: isSelected
                  ? `var(--color-brand-primary, ${semantic.brandPrimary})`
                  : `var(--color-text-secondary, ${semantic.textSecondary})`,
                fontFamily: `var(--font-sans, ${DATABUDDY_TOKENS.typography.fontFamily.sans})`,
                fontSize: "14px",
                lineHeight: "20px",
                fontWeight: isSelected ? 600 : 500,
                cursor: item.disabled === true ? "not-allowed" : "pointer",
                opacity: item.disabled === true ? 0.5 : 1,
              }}
            >
              {item.icon != null && (
                <span aria-hidden="true" style={{ display: "inline-flex" }}>
                  {item.icon}
                </span>
              )}
              <span>{item.label}</span>
            </button>
          );
        })}
      </div>

      {activeItem !== undefined && (
        <div
          id={`${baseId}-panel-${activeItem.id}`}
          role="tabpanel"
          aria-labelledby={`${baseId}-tab-${activeItem.id}`}
          tabIndex={0}
          className="db-tabpanel db-focus-ring-teal"
          style={{
            color: `var(--color-text-primary, ${semantic.textPrimary})`,
          }}
        >
          {activeItem.content}
        </div>
      )}
    </div>
  );
}
