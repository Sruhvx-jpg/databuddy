use actix_web::web;
use db_db::{AuditAction, CreditEntryType, CreditLedgerRecord, CreditRepository, DbError};
use db_res_err_msg::{ApiError, ApiResponse};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::middleware::{AuthUser, InternalServiceAuth};
use crate::state::AppState;

/// Weighted output token multiplier pinned by US-7.1 and `@databuddy/contracts`.
pub const OUTPUT_TOKEN_WEIGHT: i64 = 3;

/// Weighted tokens per single AI credit pinned by US-7.1 and `@databuddy/contracts`.
pub const WEIGHTED_TOKENS_PER_CREDIT: i64 = 1_000;

/// Computes credits consumed by an AI turn:
/// `creditsUsed = max(1, ceil((tokensIn + tokensOut * 3) / 1000))`.
#[must_use]
pub fn calculate_credits_used(tokens_in: i64, tokens_out: i64) -> i64 {
    let safe_in = tokens_in.max(0);
    let safe_out = tokens_out.max(0);
    let weighted = safe_in.saturating_add(safe_out.saturating_mul(OUTPUT_TOKEN_WEIGHT));
    if weighted == 0 {
        return 1;
    }
    let credits =
        weighted.saturating_add(WEIGHTED_TOKENS_PER_CREDIT - 1) / WEIGHTED_TOKENS_PER_CREDIT;
    credits.max(1)
}

/// User credit balance DTO aligned 1:1 with `@databuddy/contracts` `CreditBalance`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreditBalanceResponse {
    pub user_id: Uuid,
    pub credits_balance: i64,
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: OffsetDateTime,
}

/// Credit ledger row DTO aligned 1:1 with `@databuddy/contracts` `CreditLedgerEntry`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreditLedgerEntryDto {
    pub id: Uuid,
    pub user_id: Uuid,
    pub reservation_id: Option<Uuid>,
    pub entry_type: CreditEntryType,
    pub delta: i64,
    pub balance_after: i64,
    pub tokens_in: Option<i64>,
    pub tokens_out: Option<i64>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

impl From<CreditLedgerRecord> for CreditLedgerEntryDto {
    fn from(entry: CreditLedgerRecord) -> Self {
        Self {
            id: entry.id,
            user_id: entry.user_id,
            reservation_id: entry.reservation_id,
            entry_type: entry.entry_type,
            delta: entry.delta,
            balance_after: entry.balance_after,
            tokens_in: entry.tokens_in,
            tokens_out: entry.tokens_out,
            created_at: entry.created_at,
        }
    }
}

/// Ledger list response envelope.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreditLedgerResponse {
    pub entries: Vec<CreditLedgerEntryDto>,
}

/// Optional query parameters for `GET /api/v1/credits/ledger`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LedgerQuery {
    pub limit: Option<i64>,
}

/// Internal credit reserve request aligned 1:1 with `@databuddy/contracts` `CreditReserveRequest`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreditReserveRequest {
    pub user_id: Uuid,
    pub reservation_id: Uuid,
    pub amount: i64,
}

/// Internal credit reserve response aligned 1:1 with `@databuddy/contracts` `CreditReserveResponse`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreditReserveResponse {
    pub reservation_id: Uuid,
    pub reserved_amount: i64,
    pub credits_balance: i64,
}

/// Internal credit settle request aligned 1:1 with `@databuddy/contracts` `CreditSettleRequest`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreditSettleRequest {
    pub user_id: Uuid,
    pub reservation_id: Uuid,
    pub reserved_amount: i64,
    pub tokens_in: i64,
    pub tokens_out: i64,
}

/// Internal credit settle response aligned 1:1 with `@databuddy/contracts` `CreditSettleResponse`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreditSettleResponse {
    pub reservation_id: Uuid,
    pub credits_used: i64,
    pub refunded_amount: i64,
    pub credits_balance: i64,
}

/// Internal credit refund request aligned 1:1 with `@databuddy/contracts` `CreditRefundRequest`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreditRefundRequest {
    pub user_id: Uuid,
    pub reservation_id: Uuid,
    pub amount: i64,
    pub reason: String,
}

/// Internal credit refund response aligned 1:1 with `@databuddy/contracts` `CreditRefundResponse`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreditRefundResponse {
    pub reservation_id: Uuid,
    pub refunded_amount: i64,
    pub credits_balance: i64,
}

pub fn configure(cfg: &mut web::ServiceConfig) {
    cfg.service(
        web::scope("/credits")
            .route("/balance", web::get().to(get_balance))
            .route("/ledger", web::get().to(get_ledger))
            .route("/reserve", web::post().to(reserve))
            .route("/settle", web::post().to(settle))
            .route("/refund", web::post().to(refund)),
    );
}

async fn get_balance(
    user: AuthUser,
    state: web::Data<AppState>,
) -> Result<ApiResponse<CreditBalanceResponse>, ApiError> {
    let credits_balance = state.db.get_balance(user.id).await.map_err(|err| match err {
        DbError::NotFound => ApiError::not_found("User account not found."),
        other => {
            tracing::error!(error = %other, user_id = %user.id, "failed to load credit balance");
            ApiError::internal()
        }
    })?;

    let latest_entries = state.db.list_credit_ledger(user.id, 1).await.map_err(|err| {
        tracing::error!(error = %err, user_id = %user.id, "failed to load latest ledger timestamp");
        ApiError::internal()
    })?;
    let updated_at = latest_entries
        .first()
        .map_or(user.created_at, |entry| entry.created_at);

    Ok(ApiResponse::ok(CreditBalanceResponse {
        user_id: user.id,
        credits_balance,
        updated_at,
    }))
}

async fn get_ledger(
    user: AuthUser,
    query: web::Query<LedgerQuery>,
    state: web::Data<AppState>,
) -> Result<ApiResponse<CreditLedgerResponse>, ApiError> {
    let limit = query.limit.unwrap_or(50);
    let records = state
        .db
        .list_credit_ledger(user.id, limit)
        .await
        .map_err(|err| {
            tracing::error!(error = %err, user_id = %user.id, "failed to list credit ledger");
            ApiError::internal()
        })?;

    let entries = records
        .into_iter()
        .map(CreditLedgerEntryDto::from)
        .collect();
    Ok(ApiResponse::ok(CreditLedgerResponse { entries }))
}

async fn reserve(
    _service: InternalServiceAuth,
    state: web::Data<AppState>,
    body: web::Json<CreditReserveRequest>,
) -> Result<ApiResponse<CreditReserveResponse>, ApiError> {
    if body.amount <= 0 {
        return Err(ApiError::bad_request(
            "Reserve amount must be greater than zero.",
        ));
    }

    let credits_balance = state
        .db
        .reserve(body.user_id, body.reservation_id, body.amount)
        .await
        .map_err(|err| match err {
            DbError::InsufficientCredits => {
                ApiError::insufficient_credits("Insufficient AI credits remaining.")
            }
            DbError::NotFound => ApiError::not_found("User account not found."),
            other => {
                tracing::error!(error = %other, user_id = %body.user_id, "failed to reserve credits");
                ApiError::internal()
            }
        })?;

    Ok(ApiResponse::ok(CreditReserveResponse {
        reservation_id: body.reservation_id,
        reserved_amount: body.amount,
        credits_balance,
    }))
}

async fn settle(
    _service: InternalServiceAuth,
    state: web::Data<AppState>,
    body: web::Json<CreditSettleRequest>,
) -> Result<ApiResponse<CreditSettleResponse>, ApiError> {
    if body.reserved_amount < 0 || body.tokens_in < 0 || body.tokens_out < 0 {
        return Err(ApiError::bad_request(
            "Reserved amount and token counts must be non-negative.",
        ));
    }

    let credits_used = calculate_credits_used(body.tokens_in, body.tokens_out);
    let refunded_amount = (body.reserved_amount - credits_used).max(0);

    let credits_balance = state
        .db
        .settle(
            body.user_id,
            body.reservation_id,
            body.reserved_amount,
            credits_used,
            body.tokens_in,
            body.tokens_out,
        )
        .await
        .map_err(|err| match err {
            DbError::NotFound => ApiError::not_found("Credit reservation not found."),
            other => {
                tracing::error!(
                    error = %other,
                    user_id = %body.user_id,
                    reservation_id = %body.reservation_id,
                    "failed to settle credits"
                );
                ApiError::internal()
            }
        })?;

    let metadata = serde_json::json!({
        "creditsUsed": credits_used,
        "refundedAmount": refunded_amount,
        "tokensIn": body.tokens_in,
        "tokensOut": body.tokens_out,
    })
    .to_string();

    if let Err(err) = state
        .db
        .append_audit_log(
            Some(body.user_id),
            AuditAction::CreditSettle,
            Some(&body.reservation_id.to_string()),
            &metadata,
        )
        .await
    {
        tracing::error!(
            error = %err,
            user_id = %body.user_id,
            reservation_id = %body.reservation_id,
            "failed to append CREDIT_SETTLE audit log"
        );
        return Err(ApiError::internal());
    }

    Ok(ApiResponse::ok(CreditSettleResponse {
        reservation_id: body.reservation_id,
        credits_used,
        refunded_amount,
        credits_balance,
    }))
}

async fn refund(
    _service: InternalServiceAuth,
    state: web::Data<AppState>,
    body: web::Json<CreditRefundRequest>,
) -> Result<ApiResponse<CreditRefundResponse>, ApiError> {
    if body.amount < 0 {
        return Err(ApiError::bad_request("Refund amount must be non-negative."));
    }
    if body.reason.trim().is_empty() {
        return Err(ApiError::bad_request("Refund reason is required."));
    }

    let credits_balance = state
        .db
        .refund(body.user_id, body.reservation_id, body.amount)
        .await
        .map_err(|err| match err {
            DbError::NotFound => ApiError::not_found("Credit reservation not found."),
            other => {
                tracing::error!(
                    error = %other,
                    user_id = %body.user_id,
                    reservation_id = %body.reservation_id,
                    "failed to refund credits"
                );
                ApiError::internal()
            }
        })?;

    Ok(ApiResponse::ok(CreditRefundResponse {
        reservation_id: body.reservation_id,
        refunded_amount: body.amount,
        credits_balance,
    }))
}
