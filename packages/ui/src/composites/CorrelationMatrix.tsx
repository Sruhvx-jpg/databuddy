import type { CSSProperties } from "react";
import { Card } from "../primitives/Card.js";
import { cx } from "../primitives/cx.js";
import { DATABUDDY_TOKENS } from "../tokens/theme.js";

export interface CorrelationPair {
  readonly columnA: string;
  readonly columnB: string;
  readonly pearsonR: number | null;
}

export interface CorrelationMatrixProps {
  readonly columns: readonly string[];
  readonly pairs: readonly CorrelationPair[];
  readonly title?: string | undefined;
  readonly emptyMessage?: string | undefined;
  readonly onCellSelect?: ((pair: CorrelationPair) => void) | undefined;
  readonly className?: string | undefined;
  readonly style?: CSSProperties | undefined;
}

interface CellPalette {
  readonly backgroundColor: string;
  readonly color: string;
  readonly band:
    | "strong-positive"
    | "moderate-positive"
    | "neutral"
    | "moderate-negative"
    | "strong-negative"
    | "missing";
}

function getCorrelationCellPalette(pearsonR: number | null): CellPalette {
  const { semantic } = DATABUDDY_TOKENS.colors;

  if (pearsonR === null || Number.isNaN(pearsonR)) {
    return {
      backgroundColor: `var(--color-bg-canvas, ${semantic.bgCanvas})`,
      color: `var(--color-text-secondary, ${semantic.textSecondary})`,
      band: "missing",
    };
  }
  if (pearsonR >= 0.7) {
    return {
      backgroundColor: `var(--color-text-primary, ${semantic.textPrimary})`,
      color: `var(--color-bg-canvas, ${semantic.bgCanvas})`,
      band: "strong-positive",
    };
  }
  if (pearsonR >= 0.3) {
    return {
      backgroundColor: `var(--color-border-default, ${semantic.borderDefault})`,
      color: `var(--color-bg-canvas, ${semantic.bgCanvas})`,
      band: "moderate-positive",
    };
  }
  if (pearsonR > -0.3) {
    return {
      backgroundColor: `var(--color-bg-surface, ${semantic.bgSurface})`,
      color: `var(--color-text-primary, ${semantic.textPrimary})`,
      band: "neutral",
    };
  }
  if (pearsonR > -0.7) {
    return {
      backgroundColor: `var(--color-accent-gold-trim, ${semantic.accentGoldTrim})`,
      color: `var(--color-text-primary, ${semantic.textPrimary})`,
      band: "moderate-negative",
    };
  }
  return {
    backgroundColor: `var(--color-brand-primary, ${semantic.brandPrimary})`,
    color: `var(--color-bg-canvas, ${semantic.bgCanvas})`,
    band: "strong-negative",
  };
}

function buildPairLookup(
  pairs: readonly CorrelationPair[],
): Map<string, number | null> {
  const lookup = new Map<string, number | null>();
  for (const pair of pairs) {
    lookup.set(`${pair.columnA}\0${pair.columnB}`, pair.pearsonR);
    lookup.set(`${pair.columnB}\0${pair.columnA}`, pair.pearsonR);
  }
  return lookup;
}

const LEGEND_ITEMS: readonly {
  readonly label: string;
  readonly sampleR: number;
}[] = [
  { label: "r >= 0.70", sampleR: 0.9 },
  { label: "0.30 to 0.69", sampleR: 0.5 },
  { label: "-0.29 to 0.29", sampleR: 0 },
  { label: "-0.69 to -0.30", sampleR: -0.5 },
  { label: "r <= -0.70", sampleR: -0.9 },
];

export function CorrelationMatrix({
  columns,
  pairs,
  title = "Correlation Matrix",
  emptyMessage = "At least two numeric columns are required to compute correlations.",
  onCellSelect,
  className,
  style,
}: CorrelationMatrixProps) {
  const { semantic } = DATABUDDY_TOKENS.colors;
  const pairLookup = buildPairLookup(pairs);

  return (
    <Card
      className={cx("db-correlation-matrix", className)}
      style={{
        padding: `var(--space-4, ${DATABUDDY_TOKENS.spacing[4]})`,
        display: "flex",
        flexDirection: "column",
        gap: `var(--space-3, ${DATABUDDY_TOKENS.spacing[3]})`,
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
        }}
      >
        <h3
          style={{
            margin: 0,
            fontSize: "16px",
            lineHeight: "24px",
            fontWeight: 600,
            color: `var(--color-text-primary, ${semantic.textPrimary})`,
          }}
        >
          {title}
        </h3>

        <div
          aria-label="Correlation color scale"
          style={{
            display: "flex",
            flexWrap: "wrap",
            alignItems: "center",
            gap: `var(--space-2, ${DATABUDDY_TOKENS.spacing[2]})`,
          }}
        >
          {LEGEND_ITEMS.map((item) => {
            const swatch = getCorrelationCellPalette(item.sampleR);
            return (
              <span
                key={item.label}
                style={{
                  display: "inline-flex",
                  alignItems: "center",
                  gap: "6px",
                  fontSize: "11px",
                  lineHeight: "16px",
                  fontFamily: `var(--font-mono, ${DATABUDDY_TOKENS.typography.fontFamily.mono})`,
                  color: `var(--color-text-secondary, ${semantic.textSecondary})`,
                }}
              >
                <span
                  aria-hidden="true"
                  style={{
                    width: "12px",
                    height: "12px",
                    borderRadius: "3px",
                    borderWidth: "1px",
                    borderStyle: "solid",
                    borderColor: `var(--color-border-default, ${semantic.borderDefault})`,
                    backgroundColor: swatch.backgroundColor,
                    display: "inline-block",
                  }}
                />
                <span>{item.label}</span>
              </span>
            );
          })}
        </div>
      </div>

      {columns.length === 0 ? (
        <p
          style={{
            margin: 0,
            padding: `var(--space-4, ${DATABUDDY_TOKENS.spacing[4]})`,
            textAlign: "center",
            fontSize: "14px",
            lineHeight: "20px",
            color: `var(--color-text-secondary, ${semantic.textSecondary})`,
            backgroundColor: `var(--color-bg-canvas, ${semantic.bgCanvas})`,
            borderRadius: `var(--radius-md, ${DATABUDDY_TOKENS.radius.md})`,
          }}
        >
          {emptyMessage}
        </p>
      ) : (
        <div style={{ width: "100%", overflowX: "auto" }}>
          <table
            aria-label={title}
            style={{
              width: "100%",
              borderCollapse: "collapse",
              tableLayout: "fixed",
            }}
          >
            <thead>
              <tr>
                <th
                  scope="col"
                  style={{
                    padding: "8px 10px",
                    textAlign: "left",
                    fontSize: "12px",
                    lineHeight: "16px",
                    fontWeight: 600,
                    backgroundColor: `var(--color-table-header, ${semantic.tableHeader})`,
                    color: `var(--color-bg-canvas, ${semantic.bgCanvas})`,
                    borderWidth: "1px",
                    borderStyle: "solid",
                    borderColor: `var(--color-border-default, ${semantic.borderDefault})`,
                  }}
                >
                  Column
                </th>
                {columns.map((column) => (
                  <th
                    key={column}
                    scope="col"
                    style={{
                      padding: "8px 10px",
                      textAlign: "center",
                      fontSize: "12px",
                      lineHeight: "16px",
                      fontWeight: 600,
                      fontFamily: `var(--font-mono, ${DATABUDDY_TOKENS.typography.fontFamily.mono})`,
                      backgroundColor: `var(--color-table-header, ${semantic.tableHeader})`,
                      color: `var(--color-bg-canvas, ${semantic.bgCanvas})`,
                      borderWidth: "1px",
                      borderStyle: "solid",
                      borderColor: `var(--color-border-default, ${semantic.borderDefault})`,
                      overflow: "hidden",
                      textOverflow: "ellipsis",
                      whiteSpace: "nowrap",
                    }}
                  >
                    {column}
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {columns.map((rowColumn) => (
                <tr key={rowColumn}>
                  <th
                    scope="row"
                    style={{
                      padding: "8px 10px",
                      textAlign: "left",
                      fontSize: "12px",
                      lineHeight: "16px",
                      fontWeight: 600,
                      fontFamily: `var(--font-mono, ${DATABUDDY_TOKENS.typography.fontFamily.mono})`,
                      backgroundColor: `var(--color-bg-canvas, ${semantic.bgCanvas})`,
                      color: `var(--color-text-primary, ${semantic.textPrimary})`,
                      borderWidth: "1px",
                      borderStyle: "solid",
                      borderColor: `var(--color-border-default, ${semantic.borderDefault})`,
                      overflow: "hidden",
                      textOverflow: "ellipsis",
                      whiteSpace: "nowrap",
                    }}
                  >
                    {rowColumn}
                  </th>
                  {columns.map((colColumn) => {
                    const lookupKey = `${rowColumn}\0${colColumn}`;
                    const value = pairLookup.has(lookupKey)
                      ? (pairLookup.get(lookupKey) ?? null)
                      : rowColumn === colColumn
                        ? 1
                        : null;
                    const palette = getCorrelationCellPalette(value);
                    const formattedValue =
                      value === null ? "N/A" : value.toFixed(2);
                    const isClickable = onCellSelect !== undefined;

                    return (
                      <td
                        key={`${rowColumn}-${colColumn}`}
                        data-band={palette.band}
                        style={{
                          padding: 0,
                          textAlign: "center",
                          backgroundColor: palette.backgroundColor,
                          color: palette.color,
                          borderWidth: "1px",
                          borderStyle: "solid",
                          borderColor: `var(--color-border-default, ${semantic.borderDefault})`,
                        }}
                      >
                        {isClickable ? (
                          <button
                            type="button"
                            className="db-focus-ring"
                            aria-label={`Correlation between ${rowColumn} and ${colColumn}: ${formattedValue}`}
                            onClick={() => {
                              onCellSelect({
                                columnA: rowColumn,
                                columnB: colColumn,
                                pearsonR: value,
                              });
                            }}
                            style={{
                              width: "100%",
                              padding: "10px 8px",
                              border: "none",
                              backgroundColor: "transparent",
                              color: "inherit",
                              fontFamily: `var(--font-mono, ${DATABUDDY_TOKENS.typography.fontFamily.mono})`,
                              fontSize: "13px",
                              lineHeight: "18px",
                              fontWeight: 600,
                              cursor: "pointer",
                            }}
                          >
                            {formattedValue}
                          </button>
                        ) : (
                          <span
                            style={{
                              display: "block",
                              padding: "10px 8px",
                              fontFamily: `var(--font-mono, ${DATABUDDY_TOKENS.typography.fontFamily.mono})`,
                              fontSize: "13px",
                              lineHeight: "18px",
                              fontWeight: 600,
                            }}
                          >
                            {formattedValue}
                          </span>
                        )}
                      </td>
                    );
                  })}
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </Card>
  );
}
