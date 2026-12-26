export const STARTER_AI_CREDITS = 100;
export const WEIGHTED_TOKENS_PER_CREDIT = 1000;
export const OUTPUT_TOKEN_WEIGHT = 3;

export function calculateCreditsUsed(
  inputTokens: number,
  outputTokens: number,
): number {
  const safeInput = Math.max(0, Math.floor(inputTokens));
  const safeOutput = Math.max(0, Math.floor(outputTokens));
  const weightedTokens = safeInput + safeOutput * OUTPUT_TOKEN_WEIGHT;
  return Math.max(1, Math.ceil(weightedTokens / WEIGHTED_TOKENS_PER_CREDIT));
}

export type CreditEntryType = "starter_grant" | "reserve" | "settle" | "refund";

export interface CreditBalance {
  readonly userId: string;
  readonly creditsBalance: number;
  readonly updatedAt: string;
}

export interface CreditLedgerEntry {
  readonly id: string;
  readonly userId: string;
  readonly reservationId: string | null;
  readonly entryType: CreditEntryType;
  readonly delta: number;
  readonly balanceAfter: number;
  readonly tokensIn: number | null;
  readonly tokensOut: number | null;
  readonly createdAt: string;
}

export interface CreditReserveRequest {
  readonly userId: string;
  readonly reservationId: string;
  readonly amount: number;
}

export interface CreditReserveResponse {
  readonly reservationId: string;
  readonly reservedAmount: number;
  readonly creditsBalance: number;
}

export interface CreditSettleRequest {
  readonly userId: string;
  readonly reservationId: string;
  readonly reservedAmount: number;
  readonly tokensIn: number;
  readonly tokensOut: number;
}

export interface CreditSettleResponse {
  readonly reservationId: string;
  readonly creditsUsed: number;
  readonly refundedAmount: number;
  readonly creditsBalance: number;
}

export interface CreditRefundRequest {
  readonly userId: string;
  readonly reservationId: string;
  readonly amount: number;
  readonly reason: string;
}

export interface CreditRefundResponse {
  readonly reservationId: string;
  readonly refundedAmount: number;
  readonly creditsBalance: number;
}
