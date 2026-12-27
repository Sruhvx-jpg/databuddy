use actix_web::{HttpRequest, web};
use db_db::{ChatMessageRecord, ChatSessionRecord, DbError};
use db_res_err_msg::{ApiError, ApiResponse};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

use crate::middleware::{AuthUser, validate_mutating_origin};
use crate::state::AppState;

const DEFAULT_SESSION_TITLE: &str = "New Chat";
const MAX_TITLE_CHARS: usize = 120;
const MAX_AUTO_TITLE_CHARS: usize = 60;
const MAX_MESSAGE_CONTENT_BYTES: usize = 65_536;

/// Tool execution trace attached to an assistant chat message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatToolCallDto {
    pub tool_name: String,
    pub status: String,
    pub summary: Option<String>,
    pub output_json: Option<serde_json::Value>,
}

/// Summary DTO for a persistent chat session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatSessionSummaryDto {
    pub id: Uuid,
    pub user_id: Uuid,
    pub dataset_id: Option<Uuid>,
    pub dataset_name: Option<String>,
    pub title: String,
    pub message_count: i64,
    pub created_at: String,
    pub updated_at: String,
}

impl ChatSessionSummaryDto {
    fn from_record(record: ChatSessionRecord) -> Result<Self, ApiError> {
        Ok(Self {
            id: record.id,
            user_id: record.user_id,
            dataset_id: record.dataset_id,
            dataset_name: record.dataset_name,
            title: record.title,
            message_count: record.message_count,
            created_at: format_rfc3339(record.created_at)?,
            updated_at: format_rfc3339(record.updated_at)?,
        })
    }
}

/// Persistent chat message DTO.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatMessageDto {
    pub id: Uuid,
    pub session_id: Uuid,
    pub role: String,
    pub content: String,
    pub tool_calls: Vec<ChatToolCallDto>,
    pub credits_used: Option<i64>,
    pub created_at: String,
}

impl ChatMessageDto {
    fn from_record(record: ChatMessageRecord) -> Result<Self, ApiError> {
        let tool_calls: Vec<ChatToolCallDto> = serde_json::from_str(&record.tool_calls_json)
            .map_err(|err| {
                tracing::error!(
                    error = %err,
                    message_id = %record.id,
                    "failed to deserialize stored chat message tool_calls_json"
                );
                ApiError::internal()
            })?;

        Ok(Self {
            id: record.id,
            session_id: record.session_id,
            role: record.role,
            content: record.content,
            tool_calls,
            credits_used: record.credits_used,
            created_at: format_rfc3339(record.created_at)?,
        })
    }
}

/// Full chat session detail DTO containing session metadata and ordered messages.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatSessionDetailDto {
    pub session: ChatSessionSummaryDto,
    pub messages: Vec<ChatMessageDto>,
}

/// Response payload for `GET /api/v1/sessions`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListChatSessionsResponse {
    pub sessions: Vec<ChatSessionSummaryDto>,
}

/// Request payload for `POST /api/v1/sessions`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateChatSessionRequest {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub dataset_id: Option<Uuid>,
}

/// Request payload for `PATCH /api/v1/sessions/{id}`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateChatSessionRequest {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default, deserialize_with = "deserialize_optional_nullable_uuid")]
    pub dataset_id: Option<Option<Uuid>>,
}

/// Response payload for `DELETE /api/v1/sessions/{id}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeleteChatSessionResponse {
    pub deleted: bool,
    pub session_id: Uuid,
}

/// Request payload for `POST /api/v1/sessions/{id}/messages`.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppendChatMessageRequest {
    pub role: String,
    pub content: String,
    #[serde(default)]
    pub tool_calls: Option<Vec<ChatToolCallDto>>,
    #[serde(default)]
    pub credits_used: Option<i64>,
    #[serde(default)]
    pub auto_title: Option<bool>,
}

/// Response payload for `POST /api/v1/sessions/{id}/messages` (`201 Created`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppendChatMessageResponse {
    pub message: ChatMessageDto,
    pub session: ChatSessionSummaryDto,
}

/// Mounts all `/api/v1/sessions` routes (strictly authenticated and tenant-scoped).
pub fn configure(cfg: &mut web::ServiceConfig) {
    cfg.service(
        web::scope("/sessions")
            .route("", web::get().to(list_sessions))
            .route("", web::post().to(create_session))
            .route("/{id}", web::get().to(get_session))
            .route("/{id}", web::patch().to(update_session))
            .route("/{id}", web::delete().to(delete_session))
            .route("/{id}/messages", web::post().to(append_message)),
    );
}

async fn list_sessions(
    auth: AuthUser,
    state: web::Data<AppState>,
) -> Result<ApiResponse<ListChatSessionsResponse>, ApiError> {
    let records = state.db.list_chat_sessions(auth.id).await.map_err(|err| {
        tracing::error!(error = %err, user_id = %auth.id, "failed to list chat sessions");
        ApiError::internal()
    })?;

    let mut sessions = Vec::with_capacity(records.len());
    for record in records {
        sessions.push(ChatSessionSummaryDto::from_record(record)?);
    }

    Ok(ApiResponse::ok(ListChatSessionsResponse { sessions }))
}

async fn create_session(
    req: HttpRequest,
    auth: AuthUser,
    body: web::Json<CreateChatSessionRequest>,
    state: web::Data<AppState>,
) -> Result<ApiResponse<ChatSessionSummaryDto>, ApiError> {
    validate_mutating_origin(&req, &state.config)?;

    let payload = body.into_inner();
    let title = normalize_create_title(payload.title.as_deref())?;

    let record = state
        .db
        .create_chat_session(auth.id, payload.dataset_id, &title)
        .await
        .map_err(|err| match err {
            DbError::NotFound => ApiError::not_found("Requested dataset was not found."),
            other => {
                tracing::error!(error = %other, user_id = %auth.id, "failed to create chat session");
                ApiError::internal()
            }
        })?;

    Ok(ApiResponse::created(ChatSessionSummaryDto::from_record(
        record,
    )?))
}

async fn get_session(
    auth: AuthUser,
    path: web::Path<String>,
    state: web::Data<AppState>,
) -> Result<ApiResponse<ChatSessionDetailDto>, ApiError> {
    let session_id = parse_session_uuid(&path)?;

    let Some(session_record) = state
        .db
        .get_chat_session(auth.id, session_id)
        .await
        .map_err(|err| {
            tracing::error!(error = %err, user_id = %auth.id, session_id = %session_id, "failed to load chat session");
            ApiError::internal()
        })?
    else {
        return Err(ApiError::not_found("Requested chat session was not found."));
    };

    let message_records = state
        .db
        .list_chat_messages(auth.id, session_id)
        .await
        .map_err(|err| match err {
            DbError::NotFound => ApiError::not_found("Requested chat session was not found."),
            other => {
                tracing::error!(error = %other, user_id = %auth.id, session_id = %session_id, "failed to list chat messages");
                ApiError::internal()
            }
        })?;

    let session = ChatSessionSummaryDto::from_record(session_record)?;
    let mut messages = Vec::with_capacity(message_records.len());
    for record in message_records {
        messages.push(ChatMessageDto::from_record(record)?);
    }

    Ok(ApiResponse::ok(ChatSessionDetailDto { session, messages }))
}

async fn update_session(
    req: HttpRequest,
    auth: AuthUser,
    path: web::Path<String>,
    body: web::Json<UpdateChatSessionRequest>,
    state: web::Data<AppState>,
) -> Result<ApiResponse<ChatSessionSummaryDto>, ApiError> {
    validate_mutating_origin(&req, &state.config)?;

    let session_id = parse_session_uuid(&path)?;
    let payload = body.into_inner();
    let normalized_title = match payload.title.as_deref() {
        Some(raw) => Some(normalize_update_title(raw)?),
        None => None,
    };

    let updated = state
        .db
        .update_chat_session(
            auth.id,
            session_id,
            normalized_title.as_deref(),
            payload.dataset_id,
        )
        .await
        .map_err(|err| match err {
            DbError::NotFound => ApiError::not_found("Requested chat session or dataset was not found."),
            other => {
                tracing::error!(error = %other, user_id = %auth.id, session_id = %session_id, "failed to update chat session");
                ApiError::internal()
            }
        })?;

    Ok(ApiResponse::ok(ChatSessionSummaryDto::from_record(
        updated,
    )?))
}

async fn delete_session(
    req: HttpRequest,
    auth: AuthUser,
    path: web::Path<String>,
    state: web::Data<AppState>,
) -> Result<ApiResponse<DeleteChatSessionResponse>, ApiError> {
    validate_mutating_origin(&req, &state.config)?;

    let session_id = parse_session_uuid(&path)?;
    let deleted = state
        .db
        .delete_chat_session(auth.id, session_id)
        .await
        .map_err(|err| {
            tracing::error!(error = %err, user_id = %auth.id, session_id = %session_id, "failed to delete chat session");
            ApiError::internal()
        })?;

    if !deleted {
        return Err(ApiError::not_found("Requested chat session was not found."));
    }

    Ok(ApiResponse::ok(DeleteChatSessionResponse {
        deleted: true,
        session_id,
    }))
}

async fn append_message(
    req: HttpRequest,
    auth: AuthUser,
    path: web::Path<String>,
    body: web::Json<AppendChatMessageRequest>,
    state: web::Data<AppState>,
) -> Result<ApiResponse<AppendChatMessageResponse>, ApiError> {
    validate_mutating_origin(&req, &state.config)?;

    let session_id = parse_session_uuid(&path)?;
    let payload = body.into_inner();

    let role = payload.role.trim();
    if role != "user" && role != "assistant" {
        return Err(ApiError::bad_request(
            "Message role must be either `user` or `assistant`.",
        ));
    }

    if payload.content.trim().is_empty() {
        return Err(ApiError::bad_request("Message content must not be empty."));
    }
    if payload.content.len() > MAX_MESSAGE_CONTENT_BYTES {
        return Err(ApiError::payload_too_large(
            "Message content exceeds the 64 KiB limit.",
        ));
    }

    if let Some(credits) = payload.credits_used
        && credits < 0
    {
        return Err(ApiError::bad_request(
            "Message creditsUsed must be non-negative.",
        ));
    }

    let Some(existing_session) = state
        .db
        .get_chat_session(auth.id, session_id)
        .await
        .map_err(|err| {
            tracing::error!(error = %err, user_id = %auth.id, session_id = %session_id, "failed to verify chat session ownership");
            ApiError::internal()
        })?
    else {
        return Err(ApiError::not_found("Requested chat session was not found."));
    };

    let tool_calls = payload.tool_calls.unwrap_or_default();
    let tool_calls_json = serde_json::to_string(&tool_calls).map_err(|err| {
        tracing::error!(error = %err, "failed to serialize chat message tool calls");
        ApiError::internal()
    })?;

    let saved_message = state
        .db
        .append_chat_message(
            auth.id,
            session_id,
            role,
            &payload.content,
            &tool_calls_json,
            payload.credits_used,
        )
        .await
        .map_err(|err| match err {
            DbError::NotFound => ApiError::not_found("Requested chat session was not found."),
            other => {
                tracing::error!(error = %other, user_id = %auth.id, session_id = %session_id, "failed to append chat message");
                ApiError::internal()
            }
        })?;

    let updated_session = if payload.auto_title == Some(true)
        && role == "user"
        && existing_session.title == DEFAULT_SESSION_TITLE
    {
        let candidate_title = derive_auto_title(&payload.content);
        if candidate_title.is_empty() {
            reload_owned_session(&state, auth.id, session_id).await?
        } else {
            state
                .db
                .update_chat_session(auth.id, session_id, Some(&candidate_title), None)
                .await
                .map_err(|err| match err {
                    DbError::NotFound => {
                        ApiError::not_found("Requested chat session was not found.")
                    }
                    other => {
                        tracing::error!(error = %other, user_id = %auth.id, session_id = %session_id, "failed to auto-title chat session");
                        ApiError::internal()
                    }
                })?
        }
    } else {
        reload_owned_session(&state, auth.id, session_id).await?
    };

    Ok(ApiResponse::created(AppendChatMessageResponse {
        message: ChatMessageDto::from_record(saved_message)?,
        session: ChatSessionSummaryDto::from_record(updated_session)?,
    }))
}

async fn reload_owned_session(
    state: &AppState,
    user_id: Uuid,
    session_id: Uuid,
) -> Result<ChatSessionRecord, ApiError> {
    state
        .db
        .get_chat_session(user_id, session_id)
        .await
        .map_err(|err| {
            tracing::error!(error = %err, user_id = %user_id, session_id = %session_id, "failed to reload chat session");
            ApiError::internal()
        })?
        .ok_or_else(|| ApiError::not_found("Requested chat session was not found."))
}

fn parse_session_uuid(raw: &str) -> Result<Uuid, ApiError> {
    Uuid::parse_str(raw.trim()).map_err(|_| ApiError::bad_request("Invalid chat session ID."))
}

fn normalize_create_title(raw: Option<&str>) -> Result<String, ApiError> {
    let Some(trimmed) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(DEFAULT_SESSION_TITLE.to_owned());
    };
    if trimmed.chars().count() > MAX_TITLE_CHARS {
        return Err(ApiError::bad_request(format!(
            "Session title must be at most {MAX_TITLE_CHARS} characters."
        )));
    }
    Ok(trimmed.to_owned())
}

fn normalize_update_title(raw: &str) -> Result<String, ApiError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(ApiError::bad_request("Session title must not be empty."));
    }
    if trimmed.chars().count() > MAX_TITLE_CHARS {
        return Err(ApiError::bad_request(format!(
            "Session title must be at most {MAX_TITLE_CHARS} characters."
        )));
    }
    Ok(trimmed.to_owned())
}

fn derive_auto_title(content: &str) -> String {
    let collapsed = content.split_whitespace().collect::<Vec<_>>().join(" ");
    collapsed
        .chars()
        .take(MAX_AUTO_TITLE_CHARS)
        .collect::<String>()
        .trim_end()
        .to_owned()
}

fn format_rfc3339(ts: OffsetDateTime) -> Result<String, ApiError> {
    ts.format(&Rfc3339).map_err(|err| {
        tracing::error!(error = %err, "failed to format RFC3339 timestamp");
        ApiError::internal()
    })
}

fn deserialize_optional_nullable_uuid<'de, D>(
    deserializer: D,
) -> Result<Option<Option<Uuid>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Option::<Uuid>::deserialize(deserializer).map(Some)
}
