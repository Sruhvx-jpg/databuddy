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
  readonly columnVersion?: number;
  readonly parentColumnVersion?: number;
  readonly paramsJson?: string;
  readonly isRowFilter?: boolean;
  readonly createdCommitVersion?: number;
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

export type DatasetCommitAction =
  "APPLY_CLEAN" | "RESTORE_COLUMN" | "RESTORE_COMMIT" | "REVERT_COLUMN";

export interface DatasetCommitColumnEntry {
  readonly columnName: string;
  readonly sidecarId: string;
  readonly columnVersion: number;
  readonly isRowFilter: boolean;
  readonly appliedAtCommit: number;
}

export interface DatasetCommitRecord {
  readonly id: string;
  readonly datasetId: string;
  readonly commitVersion: number;
  readonly parentCommitVersion: number;
  readonly action: DatasetCommitAction;
  readonly targetColumn: string | null;
  readonly sidecarId: string | null;
  readonly restoredFromCommit: number | null;
  readonly restoredFromColumnVersion: number | null;
  readonly summaryJson: string;
  readonly createdAt: string;
  readonly columns: readonly DatasetCommitColumnEntry[];
}

export interface DatasetHistoryResponse {
  readonly datasetId: string;
  readonly headCommitVersion: number;
  readonly commits: readonly DatasetCommitRecord[];
  readonly sidecars: readonly CleaningSidecarSummary[];
}

export interface RestoreColumnRequest {
  readonly datasetId: string;
  readonly columnName: string;
  readonly targetColumnVersion: number;
}

export interface RestoreColumnResponse {
  readonly restored: boolean;
  readonly datasetId: string;
  readonly columnName: string;
  readonly targetColumnVersion: number;
  readonly commit: DatasetCommitRecord;
}

export interface RestoreCommitRequest {
  readonly datasetId: string;
  readonly targetCommitVersion: number;
}

export interface RestoreCommitResponse {
  readonly restored: boolean;
  readonly datasetId: string;
  readonly targetCommitVersion: number;
  readonly commit: DatasetCommitRecord;
}
