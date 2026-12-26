import type { CSSProperties, KeyboardEvent, ReactNode } from "react";
import { cx } from "../primitives/cx.js";
import { DATABUDDY_TOKENS } from "../tokens/theme.js";

export type DataTableAlign = "left" | "center" | "right";

export interface DataTableColumn<T> {
  readonly key: string;
  readonly header: string;
  readonly align?: DataTableAlign | undefined;
  readonly mono?: boolean | undefined;
  readonly width?: string | undefined;
  readonly render: (row: T) => ReactNode;
}

export interface DataTableProps<T> {
  readonly columns: readonly DataTableColumn<T>[];
  readonly rows: readonly T[];
  readonly getRowKey: (row: T) => string;
  readonly emptyMessage?: string | undefined;
  readonly onRowClick?: ((row: T) => void) | undefined;
  readonly selectedKey?: string | undefined;
  readonly caption?: string | undefined;
  readonly ariaLabel?: string | undefined;
  readonly className?: string | undefined;
  readonly style?: CSSProperties | undefined;
}

export function DataTable<T>({
  columns,
  rows,
  getRowKey,
  emptyMessage = "No rows available",
  onRowClick,
  selectedKey,
  caption,
  ariaLabel,
  className,
  style,
}: DataTableProps<T>) {
  const { semantic } = DATABUDDY_TOKENS.colors;

  function handleRowKeyDown(event: KeyboardEvent<HTMLTableRowElement>, row: T) {
    if (onRowClick === undefined) {
      return;
    }
    if (event.key === "Enter" || event.key === " ") {
      event.preventDefault();
      onRowClick(row);
    }
  }

  return (
    <div
      className={cx("db-data-table-wrapper", className)}
      style={{
        width: "100%",
        overflowX: "auto",
        backgroundColor: `var(--color-bg-surface, ${semantic.bgSurface})`,
        borderWidth: "1px",
        borderStyle: "solid",
        borderColor: `var(--color-border-default, ${semantic.borderDefault})`,
        borderRadius: `var(--radius-lg, ${DATABUDDY_TOKENS.radius.lg})`,
        fontFamily: `var(--font-sans, ${DATABUDDY_TOKENS.typography.fontFamily.sans})`,
        ...style,
      }}
    >
      <table
        aria-label={ariaLabel}
        style={{
          width: "100%",
          borderCollapse: "collapse",
          textAlign: "left",
        }}
      >
        {caption !== undefined && (
          <caption
            style={{
              captionSide: "top",
              textAlign: "left",
              padding: "12px 16px",
              fontSize: "14px",
              lineHeight: "20px",
              fontWeight: 600,
              color: `var(--color-text-primary, ${semantic.textPrimary})`,
              backgroundColor: `var(--color-bg-surface, ${semantic.bgSurface})`,
              borderBottomWidth: "1px",
              borderBottomStyle: "solid",
              borderBottomColor: `var(--color-border-default, ${semantic.borderDefault})`,
            }}
          >
            {caption}
          </caption>
        )}
        <thead>
          <tr
            style={{
              backgroundColor: `var(--color-table-header, ${semantic.tableHeader})`,
              color: `var(--color-bg-canvas, ${semantic.bgCanvas})`,
            }}
          >
            {columns.map((column) => (
              <th
                key={column.key}
                scope="col"
                style={{
                  padding: "10px 14px",
                  fontSize: "12px",
                  lineHeight: "16px",
                  fontWeight: 600,
                  textAlign: column.align ?? "left",
                  width: column.width,
                  whiteSpace: "nowrap",
                  borderBottomWidth: "1px",
                  borderBottomStyle: "solid",
                  borderBottomColor: `var(--color-text-primary, ${semantic.textPrimary})`,
                }}
              >
                {column.header}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {rows.length === 0 ? (
            <tr>
              <td
                colSpan={Math.max(columns.length, 1)}
                style={{
                  padding: `var(--space-6, ${DATABUDDY_TOKENS.spacing[6]})`,
                  textAlign: "center",
                  fontSize: "14px",
                  lineHeight: "20px",
                  color: `var(--color-text-secondary, ${semantic.textSecondary})`,
                  backgroundColor: `var(--color-bg-surface, ${semantic.bgSurface})`,
                }}
              >
                {emptyMessage}
              </td>
            </tr>
          ) : (
            rows.map((row, rowIndex) => {
              const rowKey = getRowKey(row);
              const isSelected =
                selectedKey !== undefined && selectedKey === rowKey;
              const isClickable = onRowClick !== undefined;
              const baseBg =
                rowIndex % 2 === 1
                  ? `var(--color-bg-canvas, ${semantic.bgCanvas})`
                  : `var(--color-bg-surface, ${semantic.bgSurface})`;

              return (
                <tr
                  key={rowKey}
                  data-selected={isSelected ? "true" : "false"}
                  aria-selected={
                    isClickable || selectedKey !== undefined
                      ? isSelected
                      : undefined
                  }
                  tabIndex={isClickable ? 0 : undefined}
                  className={isClickable ? "db-focus-ring" : undefined}
                  onClick={
                    isClickable
                      ? () => {
                          onRowClick(row);
                        }
                      : undefined
                  }
                  onKeyDown={
                    isClickable
                      ? (event) => {
                          handleRowKeyDown(event, row);
                        }
                      : undefined
                  }
                  style={{
                    backgroundColor: isSelected
                      ? `var(--color-bg-canvas, ${semantic.bgCanvas})`
                      : baseBg,
                    color: `var(--color-text-primary, ${semantic.textPrimary})`,
                    cursor: isClickable ? "pointer" : "default",
                    boxShadow: isSelected
                      ? `inset 4px 0 0 0 var(--color-brand-primary, ${semantic.brandPrimary})`
                      : undefined,
                  }}
                >
                  {columns.map((column) => (
                    <td
                      key={column.key}
                      style={{
                        padding: "10px 14px",
                        fontSize: column.mono ? "13px" : "14px",
                        lineHeight: column.mono ? "18px" : "20px",
                        fontFamily: column.mono
                          ? `var(--font-mono, ${DATABUDDY_TOKENS.typography.fontFamily.mono})`
                          : `var(--font-sans, ${DATABUDDY_TOKENS.typography.fontFamily.sans})`,
                        textAlign: column.align ?? "left",
                        borderBottomWidth: "1px",
                        borderBottomStyle: "solid",
                        borderBottomColor: `var(--color-border-default, ${semantic.borderDefault})`,
                      }}
                    >
                      {column.render(row)}
                    </td>
                  ))}
                </tr>
              );
            })
          )}
        </tbody>
      </table>
    </div>
  );
}
