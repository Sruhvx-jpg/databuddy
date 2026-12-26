import { randomUUID } from "node:crypto";
import {
  INTERNAL_SERVICE_SECRET_HEADER,
  REQUEST_ID_HEADER,
  type AuthUser,
  type CreditRefundRequest,
  type CreditRefundResponse,
  type CreditReserveRequest,
  type CreditReserveResponse,
  type CreditSettleRequest,
  type CreditSettleResponse,
} from "@databuddy/contracts";
import type { Logger } from "@databuddy/logger";
import { z } from "zod";

export class AgentAuthError extends Error {
  readonly status = 401 as const;
  readonly code = "UNAUTHORIZED" as const;

  constructor(message = "Authentication required.") {
    super(message);
    this.name = "AgentAuthError";
  }
}

export class InsufficientCreditsError extends Error {
  readonly status = 402 as const;
  readonly code = "INSUFFICIENT_CREDITS" as const;

  constructor(message = "Insufficient AI credits to complete this request.") {
    super(message);
    this.name = "InsufficientCreditsError";
  }
}

export class CreditMeterError extends Error {
  readonly status: number;

  constructor(message: string, status = 502) {
    super(message);
    this.name = "CreditMeterError";
    this.status = status;
  }
}

const authMeEnvelopeSchema = z.object({
  success: z.literal(true),
  status: z.number(),
  data: z.object({
    user: z.object({
      id: z.string().min(1),
      email: z.string(),
      username: z.string(),
      creditsBalance: z.number().int(),
      createdAt: z.string(),
    }),
  }),
});

const reserveEnvelopeSchema = z.object({
  success: z.literal(true),
  status: z.number(),
  data: z.object({
    reservationId: z.string().min(1),
    reservedAmount: z.number().int(),
    creditsBalance: z.number().int(),
  }),
});

const settleEnvelopeSchema = z.object({
  success: z.literal(true),
  status: z.number(),
  data: z.object({
    reservationId: z.string().min(1),
    creditsUsed: z.number().int(),
    refundedAmount: z.number().int(),
    creditsBalance: z.number().int(),
  }),
});

const refundEnvelopeSchema = z.object({
  success: z.literal(true),
  status: z.number(),
  data: z.object({
    reservationId: z.string().min(1),
    refundedAmount: z.number().int(),
    creditsBalance: z.number().int(),
  }),
});

export interface VerifySessionParams {
  readonly cookie?: string | undefined;
  readonly authorization?: string | undefined;
  readonly requestId: string;
}

export interface ReserveTurnParams {
  readonly userId: string;
  readonly amount: number;
  readonly requestId: string;
  readonly reservationId?: string | undefined;
}

export interface SettleTurnParams {
  readonly userId: string;
  readonly reservationId: string;
  readonly reservedAmount: number;
  readonly tokensIn: number;
  readonly tokensOut: number;
  readonly requestId: string;
}

export interface RefundTurnParams {
  readonly userId: string;
  readonly reservationId: string;
  readonly amount: number;
  readonly reason: string;
  readonly requestId: string;
}

export interface CreditMeterClient {
  verifySession(params: VerifySessionParams): Promise<AuthUser>;
  reserveTurn(params: ReserveTurnParams): Promise<CreditReserveResponse>;
  settleTurn(params: SettleTurnParams): Promise<CreditSettleResponse>;
  refundTurn(params: RefundTurnParams): Promise<CreditRefundResponse>;
}

export interface CreateCreditMeterClientOptions {
  readonly apiInternalUrl: string;
  readonly internalServiceSecret: string;
  readonly logger: Logger;
  readonly fetchFn?: typeof fetch | undefined;
}

export function createCreditMeterClient(
  options: CreateCreditMeterClientOptions,
): CreditMeterClient {
  const baseUrl = options.apiInternalUrl.replace(/\/+$/, "");
  const fetchImpl = options.fetchFn ?? globalThis.fetch;

  return {
    async verifySession(params: VerifySessionParams): Promise<AuthUser> {
      const headers: Record<string, string> = {
        accept: "application/json",
        [REQUEST_ID_HEADER]: params.requestId,
      };

      const authHeader =
        params.authorization !== undefined &&
        params.authorization.trim().length > 0
          ? params.authorization
          : undefined;
      const cookieHeader =
        params.cookie !== undefined && params.cookie.trim().length > 0
          ? params.cookie
          : undefined;

      if (authHeader === undefined && cookieHeader === undefined) {
        throw new AgentAuthError("Authentication required.");
      }

      if (authHeader !== undefined) {
        headers["authorization"] = authHeader;
      }
      if (cookieHeader !== undefined) {
        headers["cookie"] = cookieHeader;
      }

      let response: Response;
      try {
        response = await fetchImpl(`${baseUrl}/api/v1/auth/me`, {
          method: "GET",
          headers,
        });
      } catch (error) {
        options.logger.error(
          { err: error, requestId: params.requestId },
          "Failed to contact API for session verification",
        );
        throw new CreditMeterError("Upstream authentication service error.");
      }

      if (response.status === 401 || response.status === 403) {
        throw new AgentAuthError("Invalid or expired session.");
      }

      if (!response.ok) {
        throw new CreditMeterError(
          `Unexpected auth verification status: ${String(response.status)}`,
          502,
        );
      }

      const rawJson: unknown = await response.json();
      const parsed = authMeEnvelopeSchema.safeParse(rawJson);
      if (!parsed.success) {
        throw new CreditMeterError("Invalid auth verification payload.", 502);
      }

      return parsed.data.data.user;
    },

    async reserveTurn(
      params: ReserveTurnParams,
    ): Promise<CreditReserveResponse> {
      const reservationId = params.reservationId ?? randomUUID();
      const payload: CreditReserveRequest = {
        userId: params.userId,
        reservationId,
        amount: params.amount,
      };

      let response: Response;
      try {
        response = await fetchImpl(`${baseUrl}/api/v1/credits/reserve`, {
          method: "POST",
          headers: {
            "content-type": "application/json",
            accept: "application/json",
            [INTERNAL_SERVICE_SECRET_HEADER]: options.internalServiceSecret,
            [REQUEST_ID_HEADER]: params.requestId,
          },
          body: JSON.stringify(payload),
        });
      } catch (error) {
        options.logger.error(
          {
            err: error,
            requestId: params.requestId,
            reservationId,
          },
          "Failed to contact API for credit reservation",
        );
        throw new CreditMeterError("Failed to reserve AI credits.", 502);
      }

      if (response.status === 402) {
        throw new InsufficientCreditsError(
          "Insufficient AI credits to complete this request.",
        );
      }

      if (!response.ok) {
        throw new CreditMeterError(
          `Credit reservation failed with status ${String(response.status)}`,
          502,
        );
      }

      const rawJson: unknown = await response.json();
      const parsed = reserveEnvelopeSchema.safeParse(rawJson);
      if (!parsed.success) {
        throw new CreditMeterError("Invalid credit reservation payload.", 502);
      }

      return parsed.data.data;
    },

    async settleTurn(params: SettleTurnParams): Promise<CreditSettleResponse> {
      const payload: CreditSettleRequest = {
        userId: params.userId,
        reservationId: params.reservationId,
        reservedAmount: params.reservedAmount,
        tokensIn: Math.max(0, Math.floor(params.tokensIn)),
        tokensOut: Math.max(0, Math.floor(params.tokensOut)),
      };

      const response = await fetchImpl(`${baseUrl}/api/v1/credits/settle`, {
        method: "POST",
        headers: {
          "content-type": "application/json",
          accept: "application/json",
          [INTERNAL_SERVICE_SECRET_HEADER]: options.internalServiceSecret,
          [REQUEST_ID_HEADER]: params.requestId,
        },
        body: JSON.stringify(payload),
      });

      if (!response.ok) {
        throw new CreditMeterError(
          `Credit settlement failed with status ${String(response.status)}`,
          502,
        );
      }

      const rawJson: unknown = await response.json();
      const parsed = settleEnvelopeSchema.safeParse(rawJson);
      if (!parsed.success) {
        throw new CreditMeterError("Invalid credit settlement payload.", 502);
      }

      return parsed.data.data;
    },

    async refundTurn(params: RefundTurnParams): Promise<CreditRefundResponse> {
      const payload: CreditRefundRequest = {
        userId: params.userId,
        reservationId: params.reservationId,
        amount: params.amount,
        reason: params.reason.trim().length > 0 ? params.reason : "agent_error",
      };

      const response = await fetchImpl(`${baseUrl}/api/v1/credits/refund`, {
        method: "POST",
        headers: {
          "content-type": "application/json",
          accept: "application/json",
          [INTERNAL_SERVICE_SECRET_HEADER]: options.internalServiceSecret,
          [REQUEST_ID_HEADER]: params.requestId,
        },
        body: JSON.stringify(payload),
      });

      if (!response.ok) {
        throw new CreditMeterError(
          `Credit refund failed with status ${String(response.status)}`,
          502,
        );
      }

      const rawJson: unknown = await response.json();
      const parsed = refundEnvelopeSchema.safeParse(rawJson);
      if (!parsed.success) {
        throw new CreditMeterError("Invalid credit refund payload.", 502);
      }

      return parsed.data.data;
    },
  };
}
