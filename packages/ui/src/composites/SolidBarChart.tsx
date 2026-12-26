import type { CSSProperties } from "react";
import { Card } from "../primitives/Card.js";
import { cx } from "../primitives/cx.js";
import { DATABUDDY_TOKENS } from "../tokens/theme.js";

export type SolidBarTone = "teal" | "orange" | "gold";
export type SolidBarChartOrientation = "horizontal" | "vertical";

export interface SolidBarChartDatum {
  readonly label: string;
  readonly value: number;
  readonly highlight?: boolean | undefined;
  readonly tone?: SolidBarTone | undefined;
}

export interface SolidBarChartProps {
  readonly data: readonly SolidBarChartDatum[];
  readonly title: string;
  readonly valueFormatter?: ((value: number) => string) | undefined;
  readonly orientation?: SolidBarChartOrientation | undefined;
  readonly emptyMessage?: string | undefined;
  readonly className?: string | undefined;
  readonly style?: CSSProperties | undefined;
}

function getBarFill(datum: SolidBarChartDatum): string {
  const { semantic } = DATABUDDY_TOKENS.colors;
  if (datum.highlight === true || datum.tone === "orange") {
    return semantic.brandPrimary;
  }
  if (datum.tone === "gold") {
    return semantic.accentGold;
  }
  return semantic.borderDefault;
}

function truncateLabel(label: string, maxChars: number): string {
  if (label.length <= maxChars) {
    return label;
  }
  return `${label.slice(0, Math.max(1, maxChars - 1))}…`;
}

export function SolidBarChart({
  data,
  title,
  valueFormatter = (value) => String(value),
  orientation = "horizontal",
  emptyMessage = "No chart data available",
  className,
  style,
}: SolidBarChartProps) {
  const { semantic } = DATABUDDY_TOKENS.colors;
  const maxMagnitude = Math.max(
    ...data.map((datum) => Math.abs(datum.value)),
    1,
  );

  const horizontalWidth = 560;
  const rowHeight = 34;
  const horizontalPadTop = 12;
  const horizontalPadBottom = 12;
  const labelWidth = 132;
  const valueWidth = 76;
  const barAreaWidth = horizontalWidth - labelWidth - valueWidth - 24;
  const horizontalHeight =
    horizontalPadTop + horizontalPadBottom + data.length * rowHeight;

  const verticalWidth = Math.max(360, data.length * 72 + 48);
  const verticalHeight = 240;
  const verticalPadTop = 28;
  const verticalPadBottom = 42;
  const verticalPlotHeight =
    verticalHeight - verticalPadTop - verticalPadBottom;
  const verticalSlotWidth =
    data.length > 0 ? (verticalWidth - 48) / data.length : 72;
  const verticalBarWidth = Math.min(44, Math.max(18, verticalSlotWidth - 18));

  return (
    <Card
      className={cx("db-solid-bar-chart", className)}
      style={{
        padding: `var(--space-4, ${DATABUDDY_TOKENS.spacing[4]})`,
        display: "flex",
        flexDirection: "column",
        gap: `var(--space-3, ${DATABUDDY_TOKENS.spacing[3]})`,
        ...style,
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

      {data.length === 0 ? (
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
      ) : orientation === "horizontal" ? (
        <svg
          role="img"
          aria-label={title}
          data-orientation="horizontal"
          viewBox={`0 0 ${String(horizontalWidth)} ${String(horizontalHeight)}`}
          style={{
            width: "100%",
            height: "auto",
            display: "block",
            backgroundColor: `var(--color-bg-canvas, ${semantic.bgCanvas})`,
            borderRadius: `var(--radius-md, ${DATABUDDY_TOKENS.radius.md})`,
          }}
        >
          <title>{title}</title>
          <rect
            x={0}
            y={0}
            width={horizontalWidth}
            height={horizontalHeight}
            fill={semantic.bgCanvas}
            rx={8}
          />
          {data.map((datum, index) => {
            const y = horizontalPadTop + index * rowHeight;
            const barWidth = Math.max(
              2,
              (Math.abs(datum.value) / maxMagnitude) * barAreaWidth,
            );
            const barFill = getBarFill(datum);
            const formatted = valueFormatter(datum.value);

            return (
              <g key={`${datum.label}-${String(index)}`} data-testid="bar-item">
                <text
                  x={labelWidth - 10}
                  y={y + 18}
                  textAnchor="end"
                  fill={semantic.textPrimary}
                  fontSize={12}
                  fontWeight={datum.highlight === true ? 600 : 500}
                  fontFamily={DATABUDDY_TOKENS.typography.fontFamily.sans}
                >
                  {truncateLabel(datum.label, 18)}
                </text>
                <rect
                  x={labelWidth}
                  y={y + 5}
                  width={barAreaWidth}
                  height={20}
                  rx={4}
                  fill={semantic.bgSurface}
                  stroke={semantic.borderDefault}
                  strokeWidth={1}
                />
                <rect
                  x={labelWidth}
                  y={y + 5}
                  width={barWidth}
                  height={20}
                  rx={4}
                  fill={barFill}
                  data-highlight={datum.highlight === true ? "true" : "false"}
                />
                <text
                  x={labelWidth + barAreaWidth + 10}
                  y={y + 19}
                  textAnchor="start"
                  fill={semantic.textPrimary}
                  fontSize={12}
                  fontWeight={600}
                  fontFamily={DATABUDDY_TOKENS.typography.fontFamily.mono}
                >
                  {formatted}
                </text>
              </g>
            );
          })}
        </svg>
      ) : (
        <svg
          role="img"
          aria-label={title}
          data-orientation="vertical"
          viewBox={`0 0 ${String(verticalWidth)} ${String(verticalHeight)}`}
          style={{
            width: "100%",
            height: "auto",
            display: "block",
            backgroundColor: `var(--color-bg-canvas, ${semantic.bgCanvas})`,
            borderRadius: `var(--radius-md, ${DATABUDDY_TOKENS.radius.md})`,
          }}
        >
          <title>{title}</title>
          <rect
            x={0}
            y={0}
            width={verticalWidth}
            height={verticalHeight}
            fill={semantic.bgCanvas}
            rx={8}
          />
          <line
            x1={24}
            y1={verticalPadTop + verticalPlotHeight}
            x2={verticalWidth - 24}
            y2={verticalPadTop + verticalPlotHeight}
            stroke={semantic.borderDefault}
            strokeWidth={1}
          />
          {data.map((datum, index) => {
            const centerX =
              24 + index * verticalSlotWidth + verticalSlotWidth / 2;
            const barHeight = Math.max(
              2,
              (Math.abs(datum.value) / maxMagnitude) * verticalPlotHeight,
            );
            const barY = verticalPadTop + verticalPlotHeight - barHeight;
            const barFill = getBarFill(datum);
            const formatted = valueFormatter(datum.value);

            return (
              <g key={`${datum.label}-${String(index)}`} data-testid="bar-item">
                <text
                  x={centerX}
                  y={Math.max(16, barY - 6)}
                  textAnchor="middle"
                  fill={semantic.textPrimary}
                  fontSize={11}
                  fontWeight={600}
                  fontFamily={DATABUDDY_TOKENS.typography.fontFamily.mono}
                >
                  {formatted}
                </text>
                <rect
                  x={centerX - verticalBarWidth / 2}
                  y={barY}
                  width={verticalBarWidth}
                  height={barHeight}
                  rx={4}
                  fill={barFill}
                  data-highlight={datum.highlight === true ? "true" : "false"}
                />
                <text
                  x={centerX}
                  y={verticalPadTop + verticalPlotHeight + 20}
                  textAnchor="middle"
                  fill={semantic.textPrimary}
                  fontSize={11}
                  fontWeight={datum.highlight === true ? 600 : 500}
                  fontFamily={DATABUDDY_TOKENS.typography.fontFamily.sans}
                >
                  {truncateLabel(datum.label, 10)}
                </text>
              </g>
            );
          })}
        </svg>
      )}
    </Card>
  );
}
