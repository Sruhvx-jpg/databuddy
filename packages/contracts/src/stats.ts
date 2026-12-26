export type ColumnTypeCategory =
  | "numeric"
  | "string"
  | "boolean"
  | "temporal"
  | "other";

export interface SchemaField {
  readonly name: string;
  readonly arrowType: string;
  readonly category: ColumnTypeCategory;
  readonly nullable: boolean;
  readonly hasActiveCleaning: boolean;
}

export interface DatasetProfile {
  readonly datasetId: string;
  readonly rowCount: number;
  readonly columnCount: number;
  readonly duplicateRowCount: number;
  readonly overallMissingPercent: number;
  readonly schema: readonly SchemaField[];
}

export interface TopValueEntry {
  readonly value: string;
  readonly count: number;
  readonly percent: number;
}

export interface NumericColumnStats {
  readonly min: number | null;
  readonly max: number | null;
  readonly mean: number | null;
  readonly median: number | null;
  readonly stdDev: number | null;
  readonly p25: number | null;
  readonly p50: number | null;
  readonly p75: number | null;
  readonly outlierCount: number;
}

export interface ColumnStatistics {
  readonly datasetId: string;
  readonly columnName: string;
  readonly arrowType: string;
  readonly category: ColumnTypeCategory;
  readonly totalCount: number;
  readonly nullCount: number;
  readonly nullPercent: number;
  readonly distinctCount: number;
  readonly topValues: readonly TopValueEntry[];
  readonly numeric: NumericColumnStats | null;
}

export interface CorrelationPair {
  readonly columnA: string;
  readonly columnB: string;
  readonly pearsonR: number | null;
}

export interface CorrelationMatrix {
  readonly datasetId: string;
  readonly columns: readonly string[];
  readonly pairs: readonly CorrelationPair[];
}

export interface OutlierSummary {
  readonly datasetId: string;
  readonly columnName: string;
  readonly zScoreThreshold: number;
  readonly outlierCount: number;
  readonly sampleRowIds: readonly number[];
}
