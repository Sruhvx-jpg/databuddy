import { randomUUID } from "node:crypto";
import {
  INTERNAL_SERVICE_SECRET_HEADER,
  REQUEST_ID_HEADER,
} from "@databuddy/contracts";
import pino, {
  type DestinationStream,
  type Logger,
  type LoggerOptions,
} from "pino";

export type { DestinationStream, Logger };

export const REDACT_CENSOR = "[REDACTED]" as const;

export const REDACT_PATHS: readonly string[] = [
  "authorization",
  "cookie",
  `["${INTERNAL_SERVICE_SECRET_HEADER}"]`,
  "password",
  "secret",
  "secretAccessKey",
  "accessKeyId",
  "apiKey",
  "token",
  "uri",
  "req.headers.authorization",
  "req.headers.cookie",
  `req.headers["${INTERNAL_SERVICE_SECRET_HEADER}"]`,
  "*.authorization",
  "*.cookie",
  `*["${INTERNAL_SERVICE_SECRET_HEADER}"]`,
  "*.password",
  "*.secret",
  "*.secretAccessKey",
  "*.accessKeyId",
  "*.apiKey",
  "*.token",
  "*.uri",
];

export interface CreateLoggerOptions {
  readonly service: string;
  readonly level?: string | undefined;
  readonly pretty?: boolean | undefined;
  readonly destination?: DestinationStream | undefined;
}

export type IncomingHeaders =
  | Headers
  | Readonly<Record<string, string | readonly string[] | undefined>>;

const VALID_REQUEST_ID_PATTERN = /^[A-Za-z0-9._-]{1,128}$/;

export function createLogger(options: CreateLoggerOptions): Logger {
  const pinoOptions: LoggerOptions = {
    level: options.level ?? "info",
    base: {
      service: options.service,
    },
    redact: {
      paths: [...REDACT_PATHS],
      censor: REDACT_CENSOR,
    },
  };

  if (options.destination !== undefined) {
    return pino(pinoOptions, options.destination);
  }

  if (options.pretty === true) {
    return pino({
      ...pinoOptions,
      transport: {
        target: "pino-pretty",
        options: {
          colorize: true,
        },
      },
    });
  }

  return pino(pinoOptions);
}

export function withRequestId(logger: Logger, requestId: string): Logger {
  return logger.child({ requestId });
}

function readHeaderCaseInsensitive(
  headers: IncomingHeaders | null | undefined,
  headerName: string,
): string | undefined {
  if (headers == null) {
    return undefined;
  }

  if (headers instanceof Headers) {
    const value = headers.get(headerName);
    return value ?? undefined;
  }

  const target = headerName.toLowerCase();
  for (const [key, rawValue] of Object.entries(headers)) {
    if (key.toLowerCase() !== target) {
      continue;
    }
    if (typeof rawValue === "string") {
      return rawValue;
    }
    if (Array.isArray(rawValue)) {
      const first: unknown = rawValue[0];
      return typeof first === "string" ? first : undefined;
    }
  }

  return undefined;
}

export function extractOrCreateRequestId(
  headers?: IncomingHeaders | null,
): string {
  const candidate = readHeaderCaseInsensitive(
    headers,
    REQUEST_ID_HEADER,
  )?.trim();

  if (candidate !== undefined && VALID_REQUEST_ID_PATTERN.test(candidate)) {
    return candidate;
  }

  return randomUUID();
}
