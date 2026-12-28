import {
  ERROR_STATUS_MAP,
  REQUEST_ID_HEADER,
  type ApiEnvelope,
  type AppendChatMessageRequest,
  type AppendChatMessageResponse,
  type AuthSessionResponse,
  type ChatSessionDetail,
  type ChatSessionSummary,
  type CleanColumnRequest,
  type CleaningPreviewResponse,
  type CleaningSidecarSummary,
  type ColumnStatistics,
  type ConnectS3Request,
  type ConnectSqlRequest,
  type CorrelationMatrix,
  type CreateChatSessionRequest,
  type CreditBalance,
  type CreditLedgerEntry,
  type DataConnectionSummary,
  type DatasetCommitRecord,
  type DatasetHistoryResponse,
  type DatasetProfile,
  type DatasetSummary,
  type DeleteChatSessionResponse,
  type ErrorCode,
  type ExportDatasetResponse,
  type ListChatSessionsResponse,
  type LoginRequest,
  type OutlierSummary,
  type RestoreColumnRequest,
  type RestoreColumnResponse,
  type RestoreCommitRequest,
  type RestoreCommitResponse,
  type RevertCleaningRequest,
  type SignupRequest,
  type UpdateChatSessionRequest,
} from "@databuddy/contracts";

const API_V1_BASE = "/api/v1";

export interface LogoutResponse {
  readonly loggedOut: boolean;
}

export interface CreditLedgerResponse {
  readonly entries: readonly CreditLedgerEntry[];
}

export interface ListDatasetsResponse {
  readonly datasets: readonly DatasetSummary[];
}

export interface ConnectDataResponse {
  readonly connection: DataConnectionSummary;
  readonly dataset: DatasetSummary;
}

export interface ListConnectionsResponse {
  readonly connections: readonly DataConnectionSummary[];
}

export interface DeleteDatasetResponse {
  readonly deleted: boolean;
  readonly datasetId: string;
}

export interface DuplicateSummary {
  readonly datasetId: string;
  readonly columnName: string | null;
  readonly totalRows: number;
  readonly duplicateRowCount: number;
  readonly sampleRowIds: readonly number[];
}

export interface ApplyCleaningResponse {
  readonly sidecar: CleaningSidecarSummary;
  readonly preview: CleaningPreviewResponse;
  readonly commit?: DatasetCommitRecord;
}

export interface ListSidecarsResponse {
  readonly sidecars: readonly CleaningSidecarSummary[];
}

export interface RevertCleaningResponse {
  readonly reverted: boolean;
  readonly datasetId: string;
  readonly columnName: string;
  readonly commit?: DatasetCommitRecord;
}

export class ApiClientError extends Error {
  readonly status: number;
  readonly code: ErrorCode;
  readonly requestId: string | undefined;

  constructor(
    status: number,
    code: ErrorCode,
    message: string,
    requestId?: string,
  ) {
    super(message);
    this.name = "ApiClientError";
    this.status = status;
    this.code = code;
    this.requestId = requestId;
  }
}

export function isApiClientError(value: unknown): value is ApiClientError {
  return value instanceof ApiClientError;
}

function createRequestId(): string {
  if (
    typeof globalThis.crypto !== "undefined" &&
    typeof globalThis.crypto.randomUUID === "function"
  ) {
    return globalThis.crypto.randomUUID();
  }
  return `req-${Date.now().toString(36)}`;
}

function isKnownErrorCode(value: unknown): value is ErrorCode {
  return typeof value === "string" && Object.hasOwn(ERROR_STATUS_MAP, value);
}

function fallbackCodeForStatus(status: number): ErrorCode {
  switch (status) {
    case 400:
      return "BAD_REQUEST";
    case 401:
      return "UNAUTHORIZED";
    case 402:
      return "INSUFFICIENT_CREDITS";
    case 403:
      return "FORBIDDEN";
    case 404:
      return "NOT_FOUND";
    case 413:
      return "PAYLOAD_TOO_LARGE";
    case 422:
      return "UNPROCESSABLE_ENTITY";
    case 429:
      return "TOO_MANY_REQUESTS";
    default:
      return "INTERNAL_ERROR";
  }
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null;
}

function parseApiEnvelope<T>(payload: unknown): ApiEnvelope<T> | null {
  if (!isRecord(payload) || typeof payload["success"] !== "boolean") {
    return null;
  }

  const status = payload["status"];
  if (typeof status !== "number") {
    return null;
  }

  if (payload["success"]) {
    if (!Object.hasOwn(payload, "data")) {
      return null;
    }
    return {
      success: true,
      status,
      data: payload["data"] as T,
    };
  }

  const code = payload["code"];
  const message = payload["message"];
  if (!isKnownErrorCode(code) || typeof message !== "string") {
    return null;
  }

  return {
    success: false,
    status,
    code,
    message,
  };
}

interface RequestOptions {
  readonly method?: "GET" | "POST" | "PUT" | "PATCH" | "DELETE";
  readonly body?: BodyInit;
  readonly signal?: AbortSignal | undefined;
}

async function requestJson<T>(
  path: string,
  options: RequestOptions = {},
): Promise<T> {
  const requestId = createRequestId();
  const headers = new Headers();
  headers.set("Accept", "application/json");
  headers.set(REQUEST_ID_HEADER, requestId);

  if (typeof options.body === "string") {
    headers.set("Content-Type", "application/json");
  }

  const init: RequestInit = {
    method: options.method ?? "GET",
    credentials: "include",
    headers,
  };

  if (options.body !== undefined) {
    init.body = options.body;
  }
  if (options.signal !== undefined) {
    init.signal = options.signal;
  }

  let response: Response;
  try {
    response = await fetch(path, init);
  } catch {
    throw new ApiClientError(
      0,
      "INTERNAL_ERROR",
      "Unable to reach the server. Please check your connection and try again.",
      requestId,
    );
  }

  let rawBody: unknown;
  try {
    rawBody = await response.json();
  } catch {
    throw new ApiClientError(
      response.status || 500,
      fallbackCodeForStatus(response.status || 500),
      "Received an unexpected response from the server.",
      requestId,
    );
  }

  const envelope = parseApiEnvelope<T>(rawBody);
  if (envelope === null) {
    throw new ApiClientError(
      response.status || 500,
      fallbackCodeForStatus(response.status || 500),
      "Received a malformed API response.",
      requestId,
    );
  }

  if (!envelope.success) {
    throw new ApiClientError(
      envelope.status,
      envelope.code,
      envelope.message,
      requestId,
    );
  }

  if (!response.ok) {
    throw new ApiClientError(
      response.status,
      fallbackCodeForStatus(response.status),
      "Request failed.",
      requestId,
    );
  }

  return envelope.data;
}

function encodeSegment(value: string): string {
  return encodeURIComponent(value);
}

// --- Auth ---

export function signup(
  payload: SignupRequest,
  signal?: AbortSignal,
): Promise<AuthSessionResponse> {
  return requestJson<AuthSessionResponse>(`${API_V1_BASE}/auth/signup`, {
    method: "POST",
    body: JSON.stringify(payload),
    signal,
  });
}

export function login(
  payload: LoginRequest,
  signal?: AbortSignal,
): Promise<AuthSessionResponse> {
  return requestJson<AuthSessionResponse>(`${API_V1_BASE}/auth/login`, {
    method: "POST",
    body: JSON.stringify(payload),
    signal,
  });
}

export function getMe(signal?: AbortSignal): Promise<AuthSessionResponse> {
  return requestJson<AuthSessionResponse>(`${API_V1_BASE}/auth/me`, {
    method: "GET",
    signal,
  });
}

export function logout(signal?: AbortSignal): Promise<LogoutResponse> {
  return requestJson<LogoutResponse>(`${API_V1_BASE}/auth/logout`, {
    method: "POST",
    signal,
  });
}

// --- Credits ---

export function getCreditBalance(signal?: AbortSignal): Promise<CreditBalance> {
  return requestJson<CreditBalance>(`${API_V1_BASE}/credits/balance`, {
    method: "GET",
    signal,
  });
}

export function getCreditLedger(
  limit?: number,
  signal?: AbortSignal,
): Promise<CreditLedgerResponse> {
  const query =
    limit !== undefined ? `?limit=${encodeSegment(String(limit))}` : "";
  return requestJson<CreditLedgerResponse>(
    `${API_V1_BASE}/credits/ledger${query}`,
    {
      method: "GET",
      signal,
    },
  );
}

// --- Data ---

export function uploadDataset(
  file: File,
  name?: string,
  signal?: AbortSignal,
): Promise<DatasetSummary> {
  const formData = new FormData();
  formData.append("file", file);
  if (name !== undefined && name.trim().length > 0) {
    formData.append("name", name.trim());
  }

  return requestJson<DatasetSummary>(`${API_V1_BASE}/data/upload`, {
    method: "POST",
    body: formData,
    signal,
  });
}

export function connectS3(
  payload: ConnectS3Request,
  signal?: AbortSignal,
): Promise<ConnectDataResponse> {
  return requestJson<ConnectDataResponse>(`${API_V1_BASE}/data/connect/s3`, {
    method: "POST",
    body: JSON.stringify(payload),
    signal,
  });
}

export function connectSql(
  payload: ConnectSqlRequest,
  signal?: AbortSignal,
): Promise<ConnectDataResponse> {
  return requestJson<ConnectDataResponse>(`${API_V1_BASE}/data/connect/sql`, {
    method: "POST",
    body: JSON.stringify(payload),
    signal,
  });
}

export function listDatasets(
  signal?: AbortSignal,
): Promise<ListDatasetsResponse> {
  return requestJson<ListDatasetsResponse>(`${API_V1_BASE}/data/datasets`, {
    method: "GET",
    signal,
  });
}

export function getDataset(
  datasetId: string,
  signal?: AbortSignal,
): Promise<DatasetSummary> {
  return requestJson<DatasetSummary>(
    `${API_V1_BASE}/data/datasets/${encodeSegment(datasetId)}`,
    {
      method: "GET",
      signal,
    },
  );
}

export function listConnections(
  signal?: AbortSignal,
): Promise<ListConnectionsResponse> {
  return requestJson<ListConnectionsResponse>(
    `${API_V1_BASE}/data/connections`,
    {
      method: "GET",
      signal,
    },
  );
}

export function deleteDataset(
  datasetId: string,
  signal?: AbortSignal,
): Promise<DeleteDatasetResponse> {
  return requestJson<DeleteDatasetResponse>(
    `${API_V1_BASE}/data/datasets/${encodeSegment(datasetId)}`,
    {
      method: "DELETE",
      signal,
    },
  );
}

export function exportDataset(
  datasetId: string,
  signal?: AbortSignal,
): Promise<ExportDatasetResponse> {
  return requestJson<ExportDatasetResponse>(
    `${API_V1_BASE}/data/${encodeSegment(datasetId)}/export`,
    {
      method: "POST",
      signal,
    },
  );
}

export function getExportDownloadUrl(
  datasetId: string,
  exportId: string,
): string {
  return `${API_V1_BASE}/data/${encodeSegment(datasetId)}/export/${encodeSegment(exportId)}`;
}

// --- Statistics ---

export function getDatasetProfile(
  datasetId: string,
  signal?: AbortSignal,
): Promise<DatasetProfile> {
  return requestJson<DatasetProfile>(
    `${API_V1_BASE}/statistics/${encodeSegment(datasetId)}/profile`,
    {
      method: "GET",
      signal,
    },
  );
}

export function getColumnStatistics(
  datasetId: string,
  columnName: string,
  topN?: number,
  signal?: AbortSignal,
): Promise<ColumnStatistics> {
  const query =
    topN !== undefined ? `?topN=${encodeSegment(String(topN))}` : "";
  return requestJson<ColumnStatistics>(
    `${API_V1_BASE}/statistics/${encodeSegment(datasetId)}/columns/${encodeSegment(columnName)}${query}`,
    {
      method: "GET",
      signal,
    },
  );
}

export function getCorrelationMatrix(
  datasetId: string,
  signal?: AbortSignal,
): Promise<CorrelationMatrix> {
  return requestJson<CorrelationMatrix>(
    `${API_V1_BASE}/statistics/${encodeSegment(datasetId)}/correlations`,
    {
      method: "GET",
      signal,
    },
  );
}

export function getOutliers(
  datasetId: string,
  columnName: string,
  zThreshold?: number,
  signal?: AbortSignal,
): Promise<OutlierSummary> {
  const query =
    zThreshold !== undefined
      ? `?zThreshold=${encodeSegment(String(zThreshold))}`
      : "";
  return requestJson<OutlierSummary>(
    `${API_V1_BASE}/statistics/${encodeSegment(datasetId)}/outliers/${encodeSegment(columnName)}${query}`,
    {
      method: "GET",
      signal,
    },
  );
}

export function getDuplicates(
  datasetId: string,
  column?: string,
  signal?: AbortSignal,
): Promise<DuplicateSummary> {
  const trimmed = column?.trim();
  const query =
    trimmed !== undefined && trimmed.length > 0
      ? `?column=${encodeSegment(trimmed)}`
      : "";
  return requestJson<DuplicateSummary>(
    `${API_V1_BASE}/statistics/${encodeSegment(datasetId)}/duplicates${query}`,
    {
      method: "GET",
      signal,
    },
  );
}

// --- Cleaning ---

export function applyCleaning(
  payload: CleanColumnRequest,
  signal?: AbortSignal,
): Promise<ApplyCleaningResponse> {
  return requestJson<ApplyCleaningResponse>(`${API_V1_BASE}/cleaning/apply`, {
    method: "POST",
    body: JSON.stringify(payload),
    signal,
  });
}

export function listSidecars(
  datasetId: string,
  signal?: AbortSignal,
): Promise<ListSidecarsResponse> {
  return requestJson<ListSidecarsResponse>(
    `${API_V1_BASE}/cleaning/${encodeSegment(datasetId)}/sidecars`,
    {
      method: "GET",
      signal,
    },
  );
}

export function getDatasetHistory(
  datasetId: string,
  signal?: AbortSignal,
): Promise<DatasetHistoryResponse> {
  return requestJson<DatasetHistoryResponse>(
    `${API_V1_BASE}/cleaning/${encodeSegment(datasetId)}/history`,
    {
      method: "GET",
      signal,
    },
  );
}

export function getCleaningPreview(
  datasetId: string,
  columnName: string,
  limit = 50,
  signal?: AbortSignal,
  version?: number,
): Promise<CleaningPreviewResponse> {
  const params = new URLSearchParams();
  params.set("limit", String(limit));
  if (version !== undefined) {
    params.set("version", String(version));
  }
  const query = `?${params.toString()}`;
  return requestJson<CleaningPreviewResponse>(
    `${API_V1_BASE}/cleaning/${encodeSegment(datasetId)}/preview/${encodeSegment(columnName)}${query}`,
    {
      method: "GET",
      signal,
    },
  );
}

export function revertCleaning(
  payload: RevertCleaningRequest,
  signal?: AbortSignal,
): Promise<RevertCleaningResponse> {
  return requestJson<RevertCleaningResponse>(`${API_V1_BASE}/cleaning/revert`, {
    method: "POST",
    body: JSON.stringify(payload),
    signal,
  });
}

export function restoreColumnVersion(
  payload: RestoreColumnRequest,
  signal?: AbortSignal,
): Promise<RestoreColumnResponse> {
  return requestJson<RestoreColumnResponse>(
    `${API_V1_BASE}/cleaning/restore-column`,
    {
      method: "POST",
      body: JSON.stringify(payload),
      signal,
    },
  );
}

export function restoreDatasetCommit(
  payload: RestoreCommitRequest,
  signal?: AbortSignal,
): Promise<RestoreCommitResponse> {
  return requestJson<RestoreCommitResponse>(
    `${API_V1_BASE}/cleaning/restore-commit`,
    {
      method: "POST",
      body: JSON.stringify(payload),
      signal,
    },
  );
}

// --- Chat Sessions ---

export async function listSessions(
  signal?: AbortSignal,
): Promise<readonly ChatSessionSummary[]> {
  const response = await requestJson<ListChatSessionsResponse>(
    `${API_V1_BASE}/sessions`,
    {
      method: "GET",
      signal,
    },
  );
  return response.sessions;
}

export function createSession(
  input: CreateChatSessionRequest = {},
  signal?: AbortSignal,
): Promise<ChatSessionSummary> {
  return requestJson<ChatSessionSummary>(`${API_V1_BASE}/sessions`, {
    method: "POST",
    body: JSON.stringify(input),
    signal,
  });
}

export function getSession(
  sessionId: string,
  signal?: AbortSignal,
): Promise<ChatSessionDetail> {
  return requestJson<ChatSessionDetail>(
    `${API_V1_BASE}/sessions/${encodeSegment(sessionId)}`,
    {
      method: "GET",
      signal,
    },
  );
}

export function updateSession(
  sessionId: string,
  input: UpdateChatSessionRequest,
  signal?: AbortSignal,
): Promise<ChatSessionSummary> {
  return requestJson<ChatSessionSummary>(
    `${API_V1_BASE}/sessions/${encodeSegment(sessionId)}`,
    {
      method: "PATCH",
      body: JSON.stringify(input),
      signal,
    },
  );
}

export function deleteSession(
  sessionId: string,
  signal?: AbortSignal,
): Promise<DeleteChatSessionResponse> {
  return requestJson<DeleteChatSessionResponse>(
    `${API_V1_BASE}/sessions/${encodeSegment(sessionId)}`,
    {
      method: "DELETE",
      signal,
    },
  );
}

export function appendSessionMessage(
  sessionId: string,
  input: AppendChatMessageRequest,
  signal?: AbortSignal,
): Promise<AppendChatMessageResponse> {
  return requestJson<AppendChatMessageResponse>(
    `${API_V1_BASE}/sessions/${encodeSegment(sessionId)}/messages`,
    {
      method: "POST",
      body: JSON.stringify(input),
      signal,
    },
  );
}

export const apiClient = {
  signup,
  login,
  getMe,
  logout,
  getCreditBalance,
  getCreditLedger,
  uploadDataset,
  connectS3,
  connectSql,
  listDatasets,
  getDataset,
  listConnections,
  deleteDataset,
  exportDataset,
  getExportDownloadUrl,
  getDatasetProfile,
  getColumnStatistics,
  getCorrelationMatrix,
  getOutliers,
  getDuplicates,
  applyCleaning,
  listSidecars,
  getDatasetHistory,
  getCleaningPreview,
  revertCleaning,
  restoreColumnVersion,
  restoreDatasetCommit,
  listSessions,
  createSession,
  getSession,
  updateSession,
  deleteSession,
  appendSessionMessage,
} as const;
