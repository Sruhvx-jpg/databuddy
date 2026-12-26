export const ERROR_STATUS_MAP = {
  BAD_REQUEST: 400,
  UNAUTHORIZED: 401,
  INVALID_CREDENTIALS: 401,
  INVALID_TOKEN: 401,
  INSUFFICIENT_CREDITS: 402,
  FORBIDDEN: 403,
  NOT_FOUND: 404,
  EMAIL_CONFLICT: 409,
  USERNAME_CONFLICT: 409,
  PAYLOAD_TOO_LARGE: 413,
  UNPROCESSABLE_ENTITY: 422,
  TOO_MANY_REQUESTS: 429,
  INTERNAL_ERROR: 500,
} as const;

export type ErrorCode = keyof typeof ERROR_STATUS_MAP;

export interface ApiErrorEnvelope {
  readonly success: false;
  readonly status: number;
  readonly code: ErrorCode;
  readonly message: string;
}

export interface ApiSuccessEnvelope<T> {
  readonly success: true;
  readonly status: number;
  readonly data: T;
}

export type ApiEnvelope<T> = ApiSuccessEnvelope<T> | ApiErrorEnvelope;

export interface HealthStatus {
  readonly status: "ok";
  readonly service: string;
  readonly version: string;
}

export const REQUEST_ID_HEADER = "x-request-id";
export const INTERNAL_SERVICE_SECRET_HEADER = "x-internal-service-secret";
