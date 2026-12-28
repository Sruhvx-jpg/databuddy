export type DatasetSourceType =
  "upload_csv" | "upload_parquet" | "external_s3" | "external_sql";

export type ConnectionKind = "s3" | "postgres" | "mysql" | "sqlite";

export interface DatasetSummary {
  readonly id: string;
  readonly userId: string;
  readonly name: string;
  readonly sourceType: DatasetSourceType;
  readonly storageKey: string;
  readonly sha256Checksum: string;
  readonly sizeBytes: number;
  readonly hasRowId: boolean;
  readonly headCommitVersion?: number;
  readonly activeSidecarCount: number;
  readonly createdAt: string;
}

export interface ConnectS3Request {
  readonly name: string;
  readonly endpoint: string;
  readonly bucket: string;
  readonly region: string;
  readonly accessKeyId: string;
  readonly secretAccessKey: string;
  readonly objectKey: string;
}

export interface ConnectSqlRequest {
  readonly name: string;
  readonly kind: Exclude<ConnectionKind, "s3">;
  readonly uri: string;
  readonly tableName: string;
}

export interface DataConnectionSummary {
  readonly id: string;
  readonly userId: string;
  readonly name: string;
  readonly kind: ConnectionKind;
  readonly createdAt: string;
}

export interface ExportDatasetResponse {
  readonly datasetId: string;
  readonly exportKey: string;
  readonly sizeBytes: number;
  readonly sha256Checksum: string;
  readonly createdAt: string;
}
