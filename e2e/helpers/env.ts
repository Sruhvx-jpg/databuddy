import path from "node:path";
import { fileURLToPath } from "node:url";

const currentDir = path.dirname(fileURLToPath(import.meta.url));

export const E2E_DIR = path.resolve(currentDir, "..");
export const REPO_ROOT = path.resolve(E2E_DIR, "..");

function parsePort(envName: string, fallback: number): number {
  const raw = new Map(Object.entries(process.env)).get(envName);
  if (raw === undefined || raw.trim().length === 0) {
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

export const E2E_MASTER_KEY_HEX =
  "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
export const E2E_JWT_SECRET = "e2e-jwt-secret-key-with-at-least-32-characters";
export const E2E_INTERNAL_SERVICE_SECRET =
  "e2e-internal-service-secret-at-least-32-chars";
export const E2E_STARTER_AI_CREDITS = 100;
export const E2E_CREDIT_RESERVE_DEPOSIT = 5;
