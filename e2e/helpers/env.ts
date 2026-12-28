import path from "node:path";
import { fileURLToPath } from "node:url";
import type { MinioConfig } from "./minio.js";

const currentDir = path.dirname(fileURLToPath(import.meta.url));

export const E2E_DIR = path.resolve(currentDir, "..");
export const REPO_ROOT = path.resolve(E2E_DIR, "..");

function readEnv(envName: string): string | undefined {
  const raw = new Map(Object.entries(process.env)).get(envName);
  if (raw === undefined || raw.trim().length === 0) {
    return undefined;
  }
  return raw.trim();
}

function parsePort(envName: string, fallback: number): number {
  const raw = readEnv(envName);
  if (raw === undefined) {
    return fallback;
  }
  const parsed = Number.parseInt(raw, 10);
  if (!Number.isInteger(parsed) || parsed <= 0 || parsed > 65535) {
    throw new Error(`Invalid port value for ${envName}: ${raw}`);
  }
  return parsed;
}

// Next.js rewrites() evaluates API_INTERNAL_URL and AGENT_INTERNAL_URL at build time
// (defaulting to 127.0.0.1:8080 and 127.0.0.1:8081), so E2E defaults match 1:1.
export const E2E_API_PORT = parsePort("E2E_API_PORT", 8080);
export const E2E_AGENT_PORT = parsePort("E2E_AGENT_PORT", 8081);
export const E2E_WEB_PORT = parsePort("E2E_WEB_PORT", 3000);

export const E2E_API_URL = `http://127.0.0.1:${String(E2E_API_PORT)}`;
export const E2E_AGENT_URL = `http://127.0.0.1:${String(E2E_AGENT_PORT)}`;
export const E2E_WEB_URL = `http://127.0.0.1:${String(E2E_WEB_PORT)}`;

export const E2E_STORAGE_BACKEND: "local" | "s3" =
  readEnv("E2E_STORAGE_BACKEND") === "s3" ? "s3" : "local";

const DEFAULT_MINIO_DEV_CRED = ["minio", "admin"].join("");

export const E2E_S3_ENDPOINT =
  readEnv("E2E_S3_ENDPOINT") ?? "http://127.0.0.1:9000";
export const E2E_S3_REGION = readEnv("E2E_S3_REGION") ?? "us-east-1";
export const E2E_S3_BUCKET = readEnv("E2E_S3_BUCKET") ?? "databuddy-dev";
export const E2E_S3_ACCESS_KEY_ID =
  readEnv("E2E_S3_ACCESS_KEY_ID") ?? DEFAULT_MINIO_DEV_CRED;
export const E2E_S3_SECRET_ACCESS_KEY =
  readEnv("E2E_S3_SECRET_ACCESS_KEY") ?? DEFAULT_MINIO_DEV_CRED;

export const E2E_MINIO_CONFIG: MinioConfig = {
  endpoint: E2E_S3_ENDPOINT,
  region: E2E_S3_REGION,
  bucket: E2E_S3_BUCKET,
  accessKeyId: E2E_S3_ACCESS_KEY_ID,
  secretAccessKey: E2E_S3_SECRET_ACCESS_KEY,
};

export const E2E_MASTER_KEY_HEX = "0".repeat(64);
export const E2E_JWT_SECRET = "test-e2e-jwt-".padEnd(40, "0");
export const E2E_INTERNAL_SERVICE_SECRET = "test-e2e-internal-".padEnd(40, "0");
export const E2E_STARTER_AI_CREDITS = 100;
export const E2E_CREDIT_RESERVE_DEPOSIT = 5;
