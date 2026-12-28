import { spawn, type ChildProcess } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import {
  E2E_AGENT_PORT,
  E2E_AGENT_URL,
  E2E_API_PORT,
  E2E_API_URL,
  E2E_CREDIT_RESERVE_DEPOSIT,
  E2E_INTERNAL_SERVICE_SECRET,
  E2E_JWT_SECRET,
  E2E_MASTER_KEY_HEX,
  E2E_MINIO_CONFIG,
  E2E_S3_ACCESS_KEY_ID,
  E2E_S3_BUCKET,
  E2E_S3_ENDPOINT,
  E2E_S3_REGION,
  E2E_S3_SECRET_ACCESS_KEY,
  E2E_STARTER_AI_CREDITS,
  E2E_STORAGE_BACKEND,
  E2E_WEB_PORT,
  E2E_WEB_URL,
  REPO_ROOT,
} from "./env.js";
import { deleteMinioPrefix, ensureMinioBucket } from "./minio.js";

interface ManagedProcess {
  readonly name: string;
  readonly child: ChildProcess;
  readonly logs: string[];
  spawnError: Error | null;
}

const HEALTH_POLL_INTERVAL_MS = 250;
const HEALTH_TIMEOUT_MS = 45_000;
const SHUTDOWN_WAIT_MS = 5_000;
const MAX_LOG_LINES = 80;

function sanitizeBaseEnv(): NodeJS.ProcessEnv {
  const entries = Object.entries(process.env).filter(
    (entry): entry is [string, string] =>
      entry[0] !== "NODE_COMPILE_CACHE" && entry[1] !== undefined,
  );
  return Object.fromEntries(entries);
}

function appendLogs(logs: string[], chunk: Buffer | string): void {
  const lines = chunk
    .toString("utf8")
    .split(/\r?\n/)
    .filter((line) => line.length > 0);
  for (const line of lines) {
    logs.push(line);
    if (logs.length > MAX_LOG_LINES) {
      logs.shift();
    }
  }
}

function startProcess(
  name: string,
  command: string,
  args: readonly string[],
  cwd: string,
  env: NodeJS.ProcessEnv,
): ManagedProcess {
  const child = spawn(command, args, {
    cwd,
    env,
    detached: true,
    stdio: ["ignore", "pipe", "pipe"],
  });

  const managed: ManagedProcess = {
    name,
    child,
    logs: [],
    spawnError: null,
  };

  child.on("error", (error: Error) => {
    managed.spawnError = error;
    appendLogs(managed.logs, `spawn error: ${error.message}`);
  });
  child.stdout.on("data", (chunk: Buffer) => {
    appendLogs(managed.logs, chunk);
  });
  child.stderr.on("data", (chunk: Buffer) => {
    appendLogs(managed.logs, chunk);
  });

  return managed;
}

async function waitForEndpoint(
  managed: ManagedProcess,
  url: string,
  timeoutMs: number,
): Promise<void> {
  const deadline = Date.now() + timeoutMs;
  let lastError = "no response";

  while (Date.now() < deadline) {
    if (managed.spawnError !== null) {
      throw new Error(
        `Failed to launch ${managed.name}: ${managed.spawnError.message}`,
      );
    }
    if (managed.child.exitCode !== null) {
      throw new Error(
        `${managed.name} exited early with code ${String(managed.child.exitCode)}.\nLogs:\n${managed.logs.join("\n")}`,
      );
    }

    try {
      const response = await fetch(url, {
        redirect: "manual",
        signal: AbortSignal.timeout(2_000),
      });
      if (response.status >= 200 && response.status < 400) {
        return;
      }
      lastError = `HTTP ${String(response.status)}`;
    } catch (error: unknown) {
      lastError = error instanceof Error ? error.message : String(error);
    }

    await delay(HEALTH_POLL_INTERVAL_MS);
  }

  throw new Error(
    `Timed out waiting for ${managed.name} at ${url} (${lastError}).\nLogs:\n${managed.logs.join("\n")}`,
  );
}

async function stopProcess(managed: ManagedProcess): Promise<void> {
  const { child } = managed;
  if (child.exitCode !== null || child.pid === undefined) {
    return;
  }

  const exitPromise = new Promise<void>((resolve) => {
    child.once("exit", () => {
      resolve();
    });
  });

  try {
    process.kill(-child.pid, "SIGTERM");
  } catch {
    try {
      child.kill("SIGTERM");
    } catch {
      return;
    }
  }

  const timedOut = await Promise.race([
    exitPromise.then(() => false),
    delay(SHUTDOWN_WAIT_MS).then(() => true),
  ]);

  if (timedOut) {
    try {
      process.kill(-child.pid, "SIGKILL");
    } catch {
      try {
        child.kill("SIGKILL");
      } catch {
        // Process already exited.
      }
    }
    await Promise.race([exitPromise, delay(1_000)]);
  }
}

function resolveApiBinary(): string {
  const explicit = process.env["E2E_API_BIN"];
  if (explicit !== undefined && explicit.trim().length > 0) {
    return explicit.trim();
  }
  return path.join(REPO_ROOT, "target", "debug", "api");
}

export default async function globalSetup(): Promise<() => Promise<void>> {
  const tempRoot = fs.mkdtempSync(path.join(os.tmpdir(), "databuddy-e2e-"));
  const storageDir = path.join(tempRoot, "storage");
  const dbFilePath = path.join(tempRoot, "e2e.db");
  const databaseUrl = `sqlite://${dbFilePath}?mode=rwc`;
  const corsOrigins = `${E2E_WEB_URL},http://localhost:${String(E2E_WEB_PORT)}`;

  const baseEnv = sanitizeBaseEnv();
  const managedProcesses: ManagedProcess[] = [];

  const cleanup = async (): Promise<void> => {
    for (const proc of [...managedProcesses].reverse()) {
      await stopProcess(proc);
    }
    if (E2E_STORAGE_BACKEND === "s3") {
      try {
        await deleteMinioPrefix(E2E_MINIO_CONFIG, "users/");
      } catch {
        // Best-effort MinIO cleanup during teardown so prior errors are never masked.
      }
    }
    fs.rmSync(tempRoot, { recursive: true, force: true });
  };

  try {
    if (E2E_STORAGE_BACKEND === "s3") {
      await ensureMinioBucket(E2E_MINIO_CONFIG);
      await deleteMinioPrefix(E2E_MINIO_CONFIG, "users/");
    }

    const storageEnv: NodeJS.ProcessEnv =
      E2E_STORAGE_BACKEND === "s3"
        ? {
            STORAGE_BACKEND: "s3",
            S3_ENDPOINT: E2E_S3_ENDPOINT,
            S3_REGION: E2E_S3_REGION,
            S3_BUCKET: E2E_S3_BUCKET,
            S3_ACCESS_KEY_ID: E2E_S3_ACCESS_KEY_ID,
            S3_SECRET_ACCESS_KEY: E2E_S3_SECRET_ACCESS_KEY,
          }
        : {
            STORAGE_BACKEND: "local",
            STORAGE_LOCAL_DIR: storageDir,
          };

    const apiBin = resolveApiBinary();
    const apiProc = startProcess("databuddy-api", apiBin, [], REPO_ROOT, {
      ...baseEnv,
      APP_ENV: "test",
      API_HOST: "127.0.0.1",
      API_PORT: String(E2E_API_PORT),
      DATABASE_URL: databaseUrl,
      ...storageEnv,
      COOKIE_SECURE: "false",
      ALLOW_PRIVATE_ENDPOINTS: "true",
      MASTER_ENCRYPTION_KEY_HEX: E2E_MASTER_KEY_HEX,
      JWT_SECRET: E2E_JWT_SECRET,
      INTERNAL_SERVICE_SECRET: E2E_INTERNAL_SERVICE_SECRET,
      CORS_ALLOWED_ORIGINS: corsOrigins,
      STARTER_AI_CREDITS: String(E2E_STARTER_AI_CREDITS),
      CREDIT_TURN_RESERVE_DEPOSIT: String(E2E_CREDIT_RESERVE_DEPOSIT),
      RUST_LOG: "info,databuddy=info",
    });
    managedProcesses.push(apiProc);
    await waitForEndpoint(
      apiProc,
      `${E2E_API_URL}/api/v1/health`,
      HEALTH_TIMEOUT_MS,
    );

    const agentEntry = path.join(
      REPO_ROOT,
      "apps",
      "agent",
      "dist",
      "index.js",
    );
    const agentProc = startProcess(
      "databuddy-agent",
      process.execPath,
      [agentEntry],
      REPO_ROOT,
      {
        ...baseEnv,
        AGENT_HOST: "127.0.0.1",
        AGENT_PORT: String(E2E_AGENT_PORT),
        API_INTERNAL_URL: E2E_API_URL,
        INTERNAL_SERVICE_SECRET: E2E_INTERNAL_SERVICE_SECRET,
        AGENT_MODE: "mock",
        CREDIT_TURN_RESERVE_DEPOSIT: String(E2E_CREDIT_RESERVE_DEPOSIT),
        CORS_ALLOWED_ORIGINS: corsOrigins,
        LOG_LEVEL: "info",
      },
    );
    managedProcesses.push(agentProc);
    await waitForEndpoint(
      agentProc,
      `${E2E_AGENT_URL}/api/agent/health`,
      HEALTH_TIMEOUT_MS,
    );

    const webDir = path.join(REPO_ROOT, "apps", "web");
    const nextBin = path.join(
      webDir,
      "node_modules",
      "next",
      "dist",
      "bin",
      "next",
    );
    const webProc = startProcess(
      "databuddy-web",
      process.execPath,
      [nextBin, "start", "-H", "127.0.0.1", "-p", String(E2E_WEB_PORT)],
      webDir,
      {
        ...baseEnv,
        NODE_ENV: "production",
        PORT: String(E2E_WEB_PORT),
        API_INTERNAL_URL: E2E_API_URL,
        AGENT_INTERNAL_URL: E2E_AGENT_URL,
      },
    );
    managedProcesses.push(webProc);
    await waitForEndpoint(webProc, `${E2E_WEB_URL}/login`, HEALTH_TIMEOUT_MS);

    return cleanup;
  } catch (error: unknown) {
    await cleanup();
    throw error;
  }
}
