import type { CSSProperties } from "react";
import { Badge } from "../primitives/Badge.js";
import { Card } from "../primitives/Card.js";
import { cx } from "../primitives/cx.js";
import { DATABUDDY_TOKENS } from "../tokens/theme.js";

export interface DiffPreviewRow {
  readonly rowId: number;
  readonly rawValue: string | null;
  readonly cleanedValue: string | null;
  readonly changed: boolean;
}

export interface DiffPreviewTableProps {
  readonly columnName: string;
  readonly rows: readonly DiffPreviewRow[];
  readonly changedRowCount: number;
  readonly emptyMessage?: string | undefined;
  readonly className?: string | undefined;
  readonly style?: CSSProperties | undefined;
}

function renderCellValue(value: string | null) {
  const { semantic } = DATABUDDY_TOKENS.colors;
  if (value === null) {
    return (
      <span
        style={{
          fontStyle: "italic",
          color: `var(--color-text-secondary, ${semantic.textSecondary})`,
        }}
      >
        NULL
      </span>
    );
  }
  return value;
}

export function DiffPreviewTable({
  columnName,
  rows,
  changedRowCount,
  emptyMessage = "No diff preview rows available",
  className,
  style,
}: DiffPreviewTableProps) {
  const { semantic } = DATABUDDY_TOKENS.colors;

  return (
    <Card
      className={cx("db-diff-preview-table", className)}
      style={{
        overflow: "hidden",
        ...style,
      }}
    >
      <div
        style={{
          display: "flex",
          flexWrap: "wrap",
          alignItems: "center",
          justifyContent: "space-between",
          gap: `var(--space-2, ${DATABUDDY_TOKENS.spacing[2]})`,
          padding: `var(--space-3, ${DATABUDDY_TOKENS.spacing[3]}) var(--space-4, ${DATABUDDY_TOKENS.spacing[4]})`,
          backgroundColor: `var(--color-bg-canvas, ${semantic.bgCanvas})`,
          borderBottomWidth: "1px",
          borderBottomStyle: "solid",
          borderBottomColor: `var(--color-border-default, ${semantic.borderDefault})`,
        }}
      >
        <div
          style={{
            display: "inline-flex",
            alignItems: "center",
            gap: `var(--space-2, ${DATABUDDY_TOKENS.spacing[2]})`,
          }}
        >
          <span
            style={{
              fontSize: "14px",
              lineHeight: "20px",
              fontWeight: 600,
              color: `var(--color-text-primary, ${semantic.textPrimary})`,
            }}
          >
            Cleaning Preview
          </span>
          <span
            style={{
              fontFamily: `var(--font-mono, ${DATABUDDY_TOKENS.typography.fontFamily.mono})`,
              fontSize: "12px",
              lineHeight: "16px",
              padding: "2px 8px",
              borderRadius: `var(--radius-sm, ${DATABUDDY_TOKENS.radius.sm})`,
              borderWidth: "1px",
              borderStyle: "solid",
              borderColor: `var(--color-border-default, ${semantic.borderDefault})`,
              backgroundColor: `var(--color-bg-surface, ${semantic.bgSurface})`,
              color: `var(--color-text-primary, ${semantic.textPrimary})`,
            }}
          >
            {columnName}
          </span>
        </div>

        <Badge tone={changedRowCount > 0 ? "gold" : "teal"}>
          {changedRowCount} changed
        </Badge>
      </div>

      <div style={{ width: "100%", overflowX: "auto" }}>
        <table
          aria-label={`Raw vs cleaned diff preview for ${columnName}`}
          style={{
            width: "100%",
            borderCollapse: "collapse",
            textAlign: "left",
          }}
        >
          <thead>
            <tr
              style={{
                backgroundColor: `var(--color-table-header, ${semantic.tableHeader})`,
                color: `var(--color-bg-canvas, ${semantic.bgCanvas})`,
              }}
            >
              <th
                scope="col"
                style={{
                  padding: "10px 14px",
                  fontSize: "12px",
                  lineHeight: "16px",
                  fontWeight: 600,
                  width: "80px",
                }}
              >
                Row
              </th>
              <th
                scope="col"
                style={{
                  padding: "10px 14px",
                  fontSize: "12px",
                  lineHeight: "16px",
                  fontWeight: 600,
                }}
              >
                Raw ({columnName})
              </th>
              <th
                scope="col"
                style={{
                  padding: "10px 14px",
                  fontSize: "12px",
                  lineHeight: "16px",
                  fontWeight: 600,
                }}
              >
                Cleaned ({columnName})
              </th>
              <th
                scope="col"
                style={{
                  padding: "10px 14px",
                  fontSize: "12px",
                  lineHeight: "16px",
                  fontWeight: 600,
                  width: "120px",
                }}
              >
                Status
              </th>
            </tr>
          </thead>
          <tbody>
            {rows.length === 0 ? (
              <tr>
                <td
                  colSpan={4}
                  style={{
                    padding: `var(--space-6, ${DATABUDDY_TOKENS.spacing[6]})`,
                    textAlign: "center",
                    fontSize: "14px",
                    lineHeight: "20px",
                    color: `var(--color-text-secondary, ${semantic.textSecondary})`,
                  }}
                >
                  {emptyMessage}
                </td>
              </tr>
            ) : (
              rows.map((row) => (
                <tr
                  key={row.rowId}
                  data-changed={row.changed ? "true" : "false"}
                  style={{
                    backgroundColor: row.changed
                      ? `var(--color-bg-canvas, ${semantic.bgCanvas})`
                      : `var(--color-bg-surface, ${semantic.bgSurface})`,
                    color: `var(--color-text-primary, ${semantic.textPrimary})`,
                  }}
                >
                  <td
                    style={{
                      padding: "10px 14px",
                      fontFamily: `var(--font-mono, ${DATABUDDY_TOKENS.typography.fontFamily.mono})`,
                      fontSize: "13px",
                      lineHeight: "18px",
                      borderBottomWidth: "1px",
                      borderBottomStyle: "solid",
                      borderBottomColor: `var(--color-border-default, ${semantic.borderDefault})`,
                      borderLeftWidth: row.changed ? "4px" : "0px",
                      borderLeftStyle: "solid",
                      borderLeftColor: `var(--color-accent-gold, ${semantic.accentGold})`,
                    }}
                  >
                    #{row.rowId}
                  </td>
                  <td
                    style={{
                      padding: "10px 14px",
                      fontFamily: `var(--font-mono, ${DATABUDDY_TOKENS.typography.fontFamily.mono})`,
                      fontSize: "13px",
                      lineHeight: "18px",
                      borderBottomWidth: "1px",
                      borderBottomStyle: "solid",
                      borderBottomColor: `var(--color-border-default, ${semantic.borderDefault})`,
                    }}
                  >
                    {renderCellValue(row.rawValue)}
                  </td>
                  <td
                    data-changed-cell={row.changed ? "true" : "false"}
                    style={{
                      padding: "10px 14px",
                      fontFamily: `var(--font-mono, ${DATABUDDY_TOKENS.typography.fontFamily.mono})`,
                      fontSize: "13px",
                      lineHeight: "18px",
                      fontWeight: row.changed ? 600 : 400,
                      borderWidth: row.changed ? "2px" : "0px",
                      borderStyle: "solid",
                      borderColor: row.changed
                        ? `var(--color-accent-gold, ${semantic.accentGold})`
                        : "transparent",
                      borderBottomWidth: row.changed ? "2px" : "1px",
                      borderBottomColor: row.changed
                        ? `var(--color-accent-gold, ${semantic.accentGold})`
                        : `var(--color-border-default, ${semantic.borderDefault})`,
                    }}
                  >
                    {renderCellValue(row.cleanedValue)}
                  </td>
                  <td
                    style={{
                      padding: "10px 14px",
                      borderBottomWidth: "1px",
                      borderBottomStyle: "solid",
                      borderBottomColor: `var(--color-border-default, ${semantic.borderDefault})`,
                    }}
                  >
                    {row.changed ? (
                      <Badge tone="gold">Changed</Badge>
                    ) : (
                      <span
                        style={{
                          fontSize: "12px",
                          lineHeight: "16px",
                          color: `var(--color-text-secondary, ${semantic.textSecondary})`,
                        }}
                      >
                        Unchanged
                      </span>
                    )}
                  </td>
                </tr>
              ))
            )}
          </tbody>
        </table>
      </div>
    </Card>
  );
}
