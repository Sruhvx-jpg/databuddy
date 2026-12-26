export type CleaningTransformKind =
  | "trim_whitespace"
  | "to_lowercase"
  | "to_uppercase"
  | "fill_null_constant"
  | "fill_null_mean"
  | "fill_null_median"
  | "drop_null_rows"
  | "cast_type"
  | "flag_duplicates"
  | "remove_duplicates";

export type CastTargetType = "int64" | "float64" | "utf8" | "boolean";

export interface CleanColumnRequest {
  readonly datasetId: string;
  readonly columnName: string;
  readonly transform: CleaningTransformKind;
  readonly fillValue?: string;
  readonly castTarget?: CastTargetType;
}

export interface CleaningSidecarSummary {
  readonly id: string;
  readonly datasetId: string;
  readonly columnName: string;
  readonly transform: CleaningTransformKind;
  readonly storageKey: string;
  readonly active: boolean;
  readonly createdAt: string;
}

export interface CleaningDiffRow {
  readonly rowId: number;
  readonly rawValue: string | null;
  readonly cleanedValue: string | null;
  readonly changed: boolean;
}

export interface CleaningPreviewResponse {
  readonly datasetId: string;
  readonly columnName: string;
  readonly sidecarId: string;
  readonly transform: CleaningTransformKind;
  readonly changedRowCount: number;
  readonly totalRowsSampled: number;
  readonly rows: readonly CleaningDiffRow[];
}

export interface RevertCleaningRequest {
  readonly datasetId: string;
  readonly columnName: string;
}
