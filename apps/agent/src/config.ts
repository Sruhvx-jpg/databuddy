import { z } from "zod";

export type AgentMode = "live" | "mock";
export type LlmProvider = "ollama" | "openai-compatible" | "google";

export interface AgentConfig {
  readonly agentHost: string;
  readonly agentPort: number;
  readonly apiInternalUrl: string;
  readonly internalServiceSecret: string;
  readonly agentMode: AgentMode;
  readonly llmProvider: LlmProvider;
  readonly llmBaseUrl: string;
  readonly llmModel: string;
  readonly llmApiKey: string | undefined;
  readonly maxSteps: number;
  readonly maxOutputTokens: number;
  readonly creditTurnReserveDeposit: number;
  readonly corsAllowedOrigins: readonly string[];
  readonly logLevel: string;
}

export interface SafeAgentConfigSummary {
  readonly agentHost: string;
  readonly agentPort: number;
  readonly apiInternalUrl: string;
  readonly agentMode: AgentMode;
  readonly llmProvider: LlmProvider;
  readonly llmBaseUrl: string;
  readonly llmModel: string;
  readonly maxSteps: number;
  readonly maxOutputTokens: number;
  readonly creditTurnReserveDeposit: number;
  readonly corsAllowedOrigins: readonly string[];
  readonly logLevel: string;
}

const DEFAULT_CORS_ORIGINS = [
  "http://localhost:3000",
  "http://127.0.0.1:3000",
] as const;

const envSchema = z.object({
  AGENT_HOST: z.string().trim().min(1).default("127.0.0.1"),
  AGENT_PORT: z.coerce.number().int().min(0).max(65535).default(8081),
  API_INTERNAL_URL: z
    .url()
    .default("http://127.0.0.1:8080")
    .transform((url) => url.replace(/\/+$/, "")),
  INTERNAL_SERVICE_SECRET: z
    .string()
    .trim()
    .min(1, "INTERNAL_SERVICE_SECRET must be set"),
  AGENT_MODE: z.enum(["live", "mock"]).default("live"),
  LLM_PROVIDER: z
    .enum(["ollama", "openai-compatible", "google"])
    .default("ollama"),
  LLM_BASE_URL: z
    .url()
    .default("http://127.0.0.1:11434/v1")
    .transform((url) => url.replace(/\/+$/, "")),
  LLM_MODEL: z.string().trim().min(1).default("qwen2.5:7b"),
  LLM_API_KEY: z
    .string()
    .optional()
    .transform((val) => {
      const trimmed = val?.trim();
      return trimmed !== undefined && trimmed.length > 0 ? trimmed : undefined;
    }),
  AGENT_MAX_STEPS: z.coerce.number().int().min(1).max(12).default(4),
  AGENT_MAX_OUTPUT_TOKENS: z.coerce
    .number()
    .int()
    .min(64)
    .max(8192)
    .default(1500),
  CREDIT_TURN_RESERVE_DEPOSIT: z.coerce
    .number()
    .int()
    .min(1)
    .max(100)
    .default(5),
  CORS_ALLOWED_ORIGINS: z.string().optional(),
  LOG_LEVEL: z.string().trim().min(1).default("info"),
});

function parseCorsOrigins(raw: string | undefined): readonly string[] {
  if (raw === undefined || raw.trim().length === 0) {
    return DEFAULT_CORS_ORIGINS;
  }

  const parsed = raw
    .split(",")
    .map((origin) => origin.trim())
    .filter((origin) => origin.length > 0);

  return parsed.length > 0 ? parsed : DEFAULT_CORS_ORIGINS;
}

export function loadConfig(
  env: Readonly<Record<string, string | undefined>> = process.env,
): AgentConfig {
  const parsed = envSchema.parse(env);

  if (
    parsed.AGENT_MODE === "live" &&
    parsed.LLM_PROVIDER === "google" &&
    parsed.LLM_API_KEY === undefined
  ) {
    throw new Error(
      "LLM_API_KEY is required when AGENT_MODE=live and LLM_PROVIDER=google.",
    );
  }

  return {
    agentHost: parsed.AGENT_HOST,
    agentPort: parsed.AGENT_PORT,
    apiInternalUrl: parsed.API_INTERNAL_URL,
    internalServiceSecret: parsed.INTERNAL_SERVICE_SECRET,
    agentMode: parsed.AGENT_MODE,
    llmProvider: parsed.LLM_PROVIDER,
    llmBaseUrl: parsed.LLM_BASE_URL,
    llmModel: parsed.LLM_MODEL,
    llmApiKey: parsed.LLM_API_KEY,
    maxSteps: parsed.AGENT_MAX_STEPS,
    maxOutputTokens: parsed.AGENT_MAX_OUTPUT_TOKENS,
    creditTurnReserveDeposit: parsed.CREDIT_TURN_RESERVE_DEPOSIT,
    corsAllowedOrigins: parseCorsOrigins(parsed.CORS_ALLOWED_ORIGINS),
    logLevel: parsed.LOG_LEVEL,
  };
}

export function safeConfigSummary(config: AgentConfig): SafeAgentConfigSummary {
  return {
    agentHost: config.agentHost,
    agentPort: config.agentPort,
    apiInternalUrl: config.apiInternalUrl,
    agentMode: config.agentMode,
    llmProvider: config.llmProvider,
    llmBaseUrl: config.llmBaseUrl,
    llmModel: config.llmModel,
    maxSteps: config.maxSteps,
    maxOutputTokens: config.maxOutputTokens,
    creditTurnReserveDeposit: config.creditTurnReserveDeposit,
    corsAllowedOrigins: config.corsAllowedOrigins,
    logLevel: config.logLevel,
  };
}
