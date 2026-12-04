//! ConversationRoutes.kt 全端点（除静态 /paged 老壳已迁至此，见 `paged`）。
//!
//! state 是 ChatState（AppState + ChatServiceRef）：会话状态权威在内存 session，
//! 这些端点全部经 lw-core ChatService，禁止裸操作 DB（电台化后的 API 面雏形）。

use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::header;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use bytes::Bytes;
use serde_json::{json, Value};
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;

use lw_core::ChatConfigChanges;

use crate::api::dto::*;
use crate::api::events::AbortOnDrop;
use crate::api::settings_tree::{dto, to_uuid};
use crate::error::{ApiError, ApiResponse};
use crate::ChatState;

/// Kotlin 各 DTO 的 FQN（receive 失败 500 包络里要写全类名，M3 探针钉死）
macro_rules! fqn {
    ($name:literal) => {
        concat!("me.rerere.rikkahub.web.dto.", $name)
    };
}

fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64
}

fn status_json(status: &str) -> (StatusCode, Json<Value>) {
    (StatusCode::OK, Json(json!({ "status": status })))
}

async fn require_conversation(state: &Arc<ChatState>, id: &str) -> Result<(), ApiError> {
    if !state
        .app
        .db
        .exists_conversation(id)
        .map_err(|e| ApiError::internal_error(e.to_string()))?
    {
        return Err(ApiError::not_found("Conversation not found"));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// GET /conversations 与 /paged /search
// ---------------------------------------------------------------------------

/// GET /api/conversations —— 当前助手的全部会话（Kotlin: getConversationsOfAssistant.first()）
pub async fn conversations_list(
    State(state): State<Arc<ChatState>>,
) -> ApiResponse<Json<Vec<ConversationListDto>>> {
    let assistant_id = state.app.assistant_id().await;
    let sort_by_create = state.app.sort_by_create_time().await;
    let generating: HashSet<String> = state.chat.generating_ids().into_iter().collect();
    let db = state.app.db.clone();
    let rows = tokio::task::spawn_blocking(move || {
        db.list_conversations(
            &lw_core::db::ListFilter::OfAssistant {
                assistant_id: &assistant_id,
            },
            sort_by_create,
            0,
            // Room 的无 limit 查询等价于大数上限；usize::MAX 会超 SQLite i64
            i64::MAX as usize,
        )
        .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| ApiError::internal_error(e.to_string()))?
    .map_err(ApiError::internal_error)?;
    Ok(Json(
        rows.into_iter()
            .map(|r| ConversationListDto {
                is_generating: generating.contains(&r.id),
                id: r.id,
                assistant_id: r.assistant_id,
                title: r.title,
                is_pinned: r.is_pinned,
                folder_id: r.folder_id,
                create_at: r.created_at,
                update_at: r.updated_at,
            })
            .collect(),
    ))
}

/// GET /api/conversations/paged?offset&limit&query&folderId（原 conversations.rs 迁入 + isGenerating）
pub async fn conversations_paged(
    State(state): State<Arc<ChatState>>,
    Query(params): Query<std::collections::HashMap<String, String>>,
) -> ApiResponse<Json<PagedResult>> {
    let offset = match params.get("offset") {
        Some(s) => s
            .parse::<i64>()
            .map_err(|_| ApiError::bad_request("offset must be >= 0"))?,
        None => 0,
    };
    let limit = match params.get("limit") {
        Some(s) => s
            .parse::<usize>()
            .map_err(|_| ApiError::bad_request("limit must be in 1..100"))?,
        None => 20,
    };
    if offset < 0 {
        return Err(ApiError::bad_request("offset must be >= 0"));
    }
    if !(1..=100).contains(&limit) {
        return Err(ApiError::bad_request("limit must be in 1..100"));
    }
    let query = params.get("query").map(|s| s.trim()).unwrap_or("");
    let folder_param: Option<&str> = params.get("folderId").map(|s| s.as_str());

    let assistant_id = state.app.assistant_id().await;
    let sort_by_create = state.app.sort_by_create_time().await;
    let db = state.app.db.clone();
    let filter_spec: (&str, String, String) = if !query.is_empty() {
        ("search", assistant_id.clone(), query.to_string())
    } else {
        match folder_param.map(str::trim) {
            None => ("assistant", assistant_id.clone(), String::new()),
            Some("") | Some("none") => ("unfiled", assistant_id.clone(), String::new()),
            Some(folder_id) => ("folder", String::new(), folder_id.to_string()),
        }
    };
    let rows = tokio::task::spawn_blocking(move || {
        let (kind, assistant, arg) = filter_spec;
        let filter = match kind {
            "search" => lw_core::db::ListFilter::SearchTitle {
                assistant_id: &assistant,
                keyword: &arg,
            },
            "unfiled" => lw_core::db::ListFilter::Unfiled {
                assistant_id: &assistant,
            },
            "folder" => lw_core::db::ListFilter::OfFolder { folder_id: &arg },
            _ => lw_core::db::ListFilter::OfAssistant {
                assistant_id: &assistant,
            },
        };
        db.list_conversations(&filter, sort_by_create, offset as usize, limit)
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| ApiError::internal_error(e.to_string()))?
    .map_err(ApiError::internal_error)?;

    let generating: HashSet<String> = state.chat.generating_ids().into_iter().collect();
    let items = rows
        .into_iter()
        .map(|r| ConversationListDto {
            is_generating: generating.contains(&r.id),
            id: r.id,
            assistant_id: r.assistant_id,
            title: r.title,
            is_pinned: r.is_pinned,
            folder_id: r.folder_id,
            create_at: r.created_at,
            update_at: r.updated_at,
        })
        .collect::<Vec<_>>();
    let next_offset = if items.len() < limit {
        None
    } else {
        Some(offset as usize + limit)
    };
    Ok(Json(PagedResult {
        items,
        has_more: next_offset.is_some(),
        next_offset,
    }))
}

/// GET /api/conversations/search?query= —— FTS5/LIKE 全文检索（MessageFtsManager 移植）
pub async fn conversations_search(
    State(state): State<Arc<ChatState>>,
    Query(params): Query<std::collections::HashMap<String, String>>,
) -> ApiResponse<Json<Vec<MessageSearchResultDto>>> {
    let query = params.get("query").map(|s| s.trim()).unwrap_or("");
    if query.is_empty() {
        return Ok(Json(Vec::new()));
    }
    let db = state.app.db.clone();
    let keyword = query.to_string();
    let hits = tokio::task::spawn_blocking(move || {
        db.search_messages(&keyword, None)
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| ApiError::internal_error(e.to_string()))?
    .map_err(ApiError::internal_error)?;
    Ok(Json(
        hits.into_iter()
            .map(|h| MessageSearchResultDto {
                node_id: h.node_id,
                message_id: h.message_id,
                conversation_id: h.conversation_id,
                title: h.title,
                update_at: h.update_at,
                snippet: h.snippet,
            })
            .collect(),
    ))
}

// ---------------------------------------------------------------------------
// GET / DELETE /{id}
// ---------------------------------------------------------------------------

pub async fn conversation_get(
    State(state): State<Arc<ChatState>>,
    Path(id): Path<String>,
) -> ApiResponse<Json<ConversationDto>> {
    let id = to_uuid(&id, "conversation id")?;
    let conversation = state
        .chat
        .get_conversation(&id)
        .await?
        .ok_or_else(|| ApiError::not_found("Conversation not found"))?;
    let is_generating = state.chat.is_generating(&id);
    Ok(Json(ConversationDto::from_domain(
        &conversation,
        is_generating,
    )))
}

pub async fn conversation_delete(
    State(state): State<Arc<ChatState>>,
    Path(id): Path<String>,
) -> ApiResponse<StatusCode> {
    let id = to_uuid(&id, "conversation id")?;
    require_conversation(&state, &id).await?;
    state.chat.delete_conversation(&id).await?;
    Ok(StatusCode::NO_CONTENT)
}

// ---------------------------------------------------------------------------
// 元数据端点：pin / title / regenerate-title / injections / config / move / folder
// ---------------------------------------------------------------------------

pub async fn conversation_pin(
    State(state): State<Arc<ChatState>>,
    Path(id): Path<String>,
) -> ApiResponse<(StatusCode, Json<Value>)> {
    let id = to_uuid(&id, "conversation id")?;
    state.chat.toggle_pinned(&id).await?;
    Ok(status_json("updated"))
}

pub async fn conversation_regenerate_title(
    State(state): State<Arc<ChatState>>,
    Path(id): Path<String>,
) -> ApiResponse<(StatusCode, Json<Value>)> {
    let id = to_uuid(&id, "conversation id")?;
    require_conversation(&state, &id).await?;
    // Kotlin route 里是 suspend 直调：响应等标题模型调用结束才回（Accepted 只是状态码语义）
    state.chat.generate_title(&id, true).await?;
    Ok((StatusCode::ACCEPTED, Json(json!({ "status": "accepted" }))))
}

pub async fn conversation_update_title(
    State(state): State<Arc<ChatState>>,
    Path(id): Path<String>,
    body: Bytes,
) -> ApiResponse<(StatusCode, Json<Value>)> {
    let id = to_uuid(&id, "conversation id")?;
    let request: UpdateConversationTitleRequest =
        dto(body, fqn!("UpdateConversationTitleRequest")).await?;
    let title = request.title.trim();
    if title.is_empty() {
        return Err(ApiError::bad_request("Title must not be blank"));
    }
    require_conversation(&state, &id).await?;
    state.chat.update_title(&id, title).await?;
    Ok(status_json("updated"))
}

/// uuid 集合语义：Kotlin toSet() 保序去重 + 小写规范化
fn dedupe_normalized(ids: &[String], name: &str) -> Result<Vec<String>, ApiError> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for raw in ids {
        let norm = to_uuid(raw, name)?;
        if seen.insert(norm.clone()) {
            out.push(norm);
        }
    }
    Ok(out)
}

pub async fn conversation_injections(
    State(state): State<Arc<ChatState>>,
    Path(id): Path<String>,
    body: Bytes,
) -> ApiResponse<(StatusCode, Json<ConversationDto>)> {
    let id = to_uuid(&id, "conversation id")?;
    let request: UpdateConversationInjectionsRequest =
        dto(body, fqn!("UpdateConversationInjectionsRequest")).await?;
    require_conversation(&state, &id).await?;

    let settings = state.app.settings.snapshot();
    let mode_ids = dedupe_normalized(&request.mode_injection_ids, "modeInjectionIds")?;
    let valid_modes: HashSet<String> = settings
        .get("modeInjections")
        .and_then(|v| v.as_array())
        .into_iter()
        .flatten()
        .filter_map(|m| {
            m.get("id")
                .and_then(|x| x.as_str())
                .map(|s| s.to_lowercase())
        })
        .collect();
    if !mode_ids.iter().all(|id| valid_modes.contains(id)) {
        return Err(ApiError::bad_request(
            "modeInjectionIds contains unknown injection id",
        ));
    }
    let lore_ids = dedupe_normalized(&request.lorebook_ids, "lorebookIds")?;
    let valid_lores: HashSet<String> = settings
        .get("lorebooks")
        .and_then(|v| v.as_array())
        .into_iter()
        .flatten()
        .filter_map(|m| {
            m.get("id")
                .and_then(|x| x.as_str())
                .map(|s| s.to_lowercase())
        })
        .collect();
    if !lore_ids.iter().all(|id| valid_lores.contains(id)) {
        return Err(ApiError::bad_request(
            "lorebookIds contains unknown lorebook id",
        ));
    }

    state
        .chat
        .update_chat_config(
            &id,
            ChatConfigChanges {
                mode_injection_ids: Some(mode_ids),
                lorebook_ids: Some(lore_ids),
                ..Default::default()
            },
        )
        .await?;

    let is_generating = state.chat.is_generating(&id);
    let conversation = state
        .chat
        .get_conversation(&id)
        .await?
        .ok_or_else(|| ApiError::not_found("Conversation not found"))?;
    Ok((
        StatusCode::OK,
        Json(ConversationDto::from_domain(&conversation, is_generating)),
    ))
}

pub async fn conversation_config(
    State(state): State<Arc<ChatState>>,
    Path(id): Path<String>,
    body: Bytes,
) -> ApiResponse<(StatusCode, Json<ConversationDto>)> {
    let id = to_uuid(&id, "conversation id")?;
    let request: UpdateConversationConfigRequest =
        dto(body, fqn!("UpdateConversationConfigRequest")).await?;
    require_conversation(&state, &id).await?;

    let settings = state.app.settings.snapshot();
    let chat_model_id = match &request.chat_model_id {
        Some(raw) => {
            let model_id = to_uuid(raw, "chatModelId")?;
            let model = find_model(&settings, &model_id)
                .ok_or_else(|| ApiError::not_found("Model not found"))?;
            if model.get("type").and_then(|v| v.as_str()) != Some("CHAT") {
                return Err(ApiError::bad_request("chatModelId must be a chat model"));
            }
            Some(Some(model_id))
        }
        None => None,
    };
    let mcp_server_ids = match &request.mcp_server_ids {
        Some(raws) => {
            let ids = dedupe_normalized(raws, "mcpServerIds")?;
            let valid: HashSet<String> = settings
                .get("mcpServers")
                .and_then(|v| v.as_array())
                .into_iter()
                .flatten()
                .filter_map(|m| {
                    m.get("id")
                        .and_then(|x| x.as_str())
                        .map(|s| s.to_lowercase())
                })
                .collect();
            if !ids.iter().all(|id| valid.contains(id)) {
                return Err(ApiError::bad_request(
                    "mcpServerIds contains unknown server id",
                ));
            }
            Some(ids)
        }
        None => None,
    };

    // Kotlin route 分两路 service 调用：assistant 三字段 vs 搜索两开关
    if chat_model_id.is_some() || request.reasoning_level.is_some() || mcp_server_ids.is_some() {
        state
            .chat
            .update_chat_config(
                &id,
                ChatConfigChanges {
                    chat_model_id: chat_model_id.clone(),
                    reasoning_level: request
                        .reasoning_level
                        .map(|level| serde_json::to_value(level).unwrap()),
                    mcp_servers: mcp_server_ids.clone(),
                    ..Default::default()
                },
            )
            .await?;
    }
    if request.enable_web_search.is_some() || request.built_in_search.is_some() {
        state
            .chat
            .update_chat_search(&id, request.enable_web_search, request.built_in_search)
            .await?;
    }

    let is_generating = state.chat.is_generating(&id);
    let conversation = state
        .chat
        .get_conversation(&id)
        .await?
        .ok_or_else(|| ApiError::not_found("Conversation not found"))?;
    Ok((
        StatusCode::OK,
        Json(ConversationDto::from_domain(&conversation, is_generating)),
    ))
}

fn find_model<'a>(tree: &'a Value, id_lower: &str) -> Option<&'a Value> {
    tree.get("providers")?.as_array()?.iter().find_map(|p| {
        p.get("models")?.as_array()?.iter().find(|m| {
            m.get("id")
                .and_then(|x| x.as_str())
                .is_some_and(|s| s.to_lowercase() == id_lower)
        })
    })
}

pub async fn conversation_move(
    State(state): State<Arc<ChatState>>,
    Path(id): Path<String>,
    body: Bytes,
) -> ApiResponse<(StatusCode, Json<Value>)> {
    let id = to_uuid(&id, "conversation id")?;
    let request: MoveConversationRequest = dto(body, fqn!("MoveConversationRequest")).await?;
    let target = to_uuid(&request.assistant_id, "assistant id")?;

    let settings = state.app.settings.snapshot();
    let exists = settings
        .get("assistants")
        .and_then(|v| v.as_array())
        .into_iter()
        .flatten()
        .any(|a| {
            a.get("id")
                .and_then(|x| x.as_str())
                .is_some_and(|s| s.to_lowercase() == target)
        });
    if !exists {
        return Err(ApiError::bad_request("Assistant not found"));
    }

    state.chat.move_to_assistant(&id, &target).await?;
    Ok(status_json("updated"))
}

pub async fn conversation_move_folder(
    State(state): State<Arc<ChatState>>,
    Path(id): Path<String>,
    body: Bytes,
) -> ApiResponse<(StatusCode, Json<Value>)> {
    let id = to_uuid(&id, "conversation id")?;
    let request: MoveConversationToFolderRequest =
        dto(body, fqn!("MoveConversationToFolderRequest")).await?;

    let conversation = state
        .chat
        .get_conversation(&id)
        .await?
        .ok_or_else(|| ApiError::not_found("Conversation not found"))?;

    let target_folder_id = request
        .folder_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| to_uuid(s, "folder id"))
        .transpose()?;
    if let Some(folder_id) = &target_folder_id {
        let folder = state
            .app
            .db
            .list_folders(&conversation.assistant_id)
            .map_err(|e| ApiError::internal_error(e.to_string()))?
            .into_iter()
            .find(|f| &f.id == folder_id);
        match folder {
            None => return Err(ApiError::not_found("Folder not found")),
            Some(f) if f.assistant_id != conversation.assistant_id => {
                // list_folders 已按助手过滤，理论上到不了这里；对齐 Kotlin 消息
                return Err(ApiError::bad_request("Folder belongs to another assistant"));
            }
            Some(_) => {}
        }
    }

    state
        .chat
        .move_to_folder(&id, target_folder_id.as_deref())
        .await?;
    Ok(status_json("updated"))
}

// ---------------------------------------------------------------------------
// 消息动作端点
// ---------------------------------------------------------------------------

pub async fn conversation_send_message(
    State(state): State<Arc<ChatState>>,
    Path(id): Path<String>,
    body: Bytes,
) -> ApiResponse<(StatusCode, Json<Value>)> {
    let id = to_uuid(&id, "conversation id")?;
    let request: SendMessageRequest = dto(body, fqn!("SendMessageRequest")).await?;
    let folder_id = request
        .folder_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| to_uuid(s, "folder id"))
        .transpose()?;

    state.chat.initialize_conversation(&id).await?;
    if let Some(folder) = &folder_id {
        state.chat.update_draft_folder(&id, Some(folder)).await?;
    }
    state.chat.send_message(&id, request.parts, true);
    Ok((StatusCode::ACCEPTED, Json(json!({ "status": "accepted" }))))
}

pub async fn conversation_edit_message(
    State(state): State<Arc<ChatState>>,
    Path((id, message_id)): Path<(String, String)>,
    body: Bytes,
) -> ApiResponse<(StatusCode, Json<Value>)> {
    let id = to_uuid(&id, "conversation id")?;
    let message_id = to_uuid(&message_id, "message id")?;
    let request: EditMessageRequest = dto(body, fqn!("EditMessageRequest")).await?;

    state.chat.initialize_conversation(&id).await?;
    state
        .chat
        .edit_message(&id, &message_id, request.parts)
        .await?;
    Ok((StatusCode::ACCEPTED, Json(json!({ "status": "accepted" }))))
}

pub async fn conversation_fork(
    State(state): State<Arc<ChatState>>,
    Path(id): Path<String>,
    body: Bytes,
) -> ApiResponse<(StatusCode, Json<ForkConversationResponse>)> {
    let id = to_uuid(&id, "conversation id")?;
    let request: ForkConversationRequest = dto(body, fqn!("ForkConversationRequest")).await?;
    let message_id = to_uuid(&request.message_id, "message id")?;

    state.chat.initialize_conversation(&id).await?;
    let fork = state
        .chat
        .fork_conversation_at_message(&id, &message_id)
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(ForkConversationResponse {
            conversation_id: fork.id,
        }),
    ))
}

pub async fn conversation_delete_message(
    State(state): State<Arc<ChatState>>,
    Path((id, message_id)): Path<(String, String)>,
) -> ApiResponse<(StatusCode, Json<Value>)> {
    let id = to_uuid(&id, "conversation id")?;
    let message_id = to_uuid(&message_id, "message id")?;

    state.chat.initialize_conversation(&id).await?;
    state.chat.delete_message(&id, &message_id, true).await?;
    Ok(status_json("deleted"))
}

pub async fn conversation_select_node(
    State(state): State<Arc<ChatState>>,
    Path((id, node_id)): Path<(String, String)>,
    body: Bytes,
) -> ApiResponse<(StatusCode, Json<Value>)> {
    let id = to_uuid(&id, "conversation id")?;
    let node_id = to_uuid(&node_id, "node id")?;
    let request: SelectMessageNodeRequest = dto(body, fqn!("SelectMessageNodeRequest")).await?;

    state.chat.initialize_conversation(&id).await?;
    state
        .chat
        .select_message_node(&id, &node_id, request.select_index)
        .await?;
    Ok((StatusCode::ACCEPTED, Json(json!({ "status": "accepted" }))))
}

pub async fn conversation_regenerate(
    State(state): State<Arc<ChatState>>,
    Path(id): Path<String>,
    body: Bytes,
) -> ApiResponse<(StatusCode, Json<Value>)> {
    let id = to_uuid(&id, "conversation id")?;
    let request: RegenerateRequest = dto(body, fqn!("RegenerateRequest")).await?;
    let message_id = to_uuid(&request.message_id, "message id")?;

    let conversation = state
        .chat
        .get_conversation(&id)
        .await?
        .ok_or_else(|| ApiError::not_found("Conversation not found"))?;
    if conversation
        .message_node_by_message_id(&message_id)
        .is_none()
    {
        return Err(ApiError::not_found("Message not found"));
    }

    state.chat.regenerate_at_message(&id, &message_id);
    Ok((StatusCode::ACCEPTED, Json(json!({ "status": "accepted" }))))
}

pub async fn conversation_stop(
    State(state): State<Arc<ChatState>>,
    Path(id): Path<String>,
) -> ApiResponse<(StatusCode, Json<Value>)> {
    let id = to_uuid(&id, "conversation id")?;
    state.chat.stop_generation(&id).await?;
    Ok(status_json("stopped"))
}

pub async fn conversation_tool_approval(
    State(state): State<Arc<ChatState>>,
    Path(id): Path<String>,
    body: Bytes,
) -> ApiResponse<(StatusCode, Json<Value>)> {
    let id = to_uuid(&id, "conversation id")?;
    let request: ToolApprovalRequest = dto(body, fqn!("ToolApprovalRequest")).await?;
    state.chat.handle_tool_approval(
        &id,
        &request.tool_call_id,
        request.approved,
        request.reason,
        request.answer,
    );
    Ok((StatusCode::ACCEPTED, Json(json!({ "status": "accepted" }))))
}

// ---------------------------------------------------------------------------
// SSE /{id}/stream
// ---------------------------------------------------------------------------

/// ConversationDiff.kt:11 逐字移植：恰好一个节点不同 → node_update，否则 snapshot
fn single_node_diff<'a>(
    previous: &'a ConversationDto,
    current: &'a ConversationDto,
) -> Option<(usize, &'a MessageNodeDto)> {
    if previous.id != current.id
        || previous.assistant_id != current.assistant_id
        || previous.create_at != current.create_at
    {
        return None;
    }
    if previous.title != current.title
        || previous.chat_suggestions != current.chat_suggestions
        || previous.is_pinned != current.is_pinned
        || previous.custom_system_prompt != current.custom_system_prompt
        || previous.mode_injection_ids != current.mode_injection_ids
        || previous.lorebook_ids != current.lorebook_ids
        || previous.config != current.config
        || previous.workspace_cwd != current.workspace_cwd
        || previous.folder_id != current.folder_id
    {
        return None;
    }
    if previous.messages.len() > current.messages.len() {
        return None;
    }
    let mut changed_index = -1i64;
    let max_size = previous.messages.len().max(current.messages.len());
    for index in 0..max_size {
        let a = previous.messages.get(index);
        let b = current.messages.get(index);
        if a == b {
            continue;
        }
        if changed_index != -1 {
            return None;
        }
        changed_index = index as i64;
    }
    if changed_index == -1 {
        return None;
    }
    Some((
        changed_index as usize,
        &current.messages[changed_index as usize],
    ))
}

fn sse_response(body: Body) -> Response {
    (
        [(header::CONTENT_TYPE, "text/event-stream; charset=utf-8")],
        body,
    )
        .into_response()
}

/// GET /api/conversations/{id}/stream —— 对齐 ConversationRoutes.kt:382-465：
/// 坏 uuid → 200 空流；refcount 包裹；seq 从 1；首帧恒 snapshot；
/// snapshot/node_update 由状态流驱动（单节点 diff 走 node_update），error 不占 seq；
/// 心跳 1s 注释行；无 done、无 id 行。
pub async fn conversation_stream(
    State(state): State<Arc<ChatState>>,
    Path(id): Path<String>,
) -> Response {
    // 宽容解析（36/32 hex 均可），失败 → 200 空流，不 initialize
    let Ok(id) = to_uuid(&id, "conversation id") else {
        return sse_response(Body::empty());
    };

    let (tx, out) = mpsc::channel::<Result<Bytes, std::io::Error>>(64);
    let chat = state.chat.clone();
    let pump = tokio::spawn(async move {
        // Ktor try/finally：连接全程持有引用，断开才放
        chat.add_conversation_reference(&id);
        if let Err(e) = stream_pump(&chat, &id, &tx).await {
            tracing::debug!("conversation stream {id} ended: {e}");
        }
        chat.remove_conversation_reference(&id);
    });

    sse_response(Body::from_stream(AbortOnDrop {
        pump: Some(pump),
        inner: ReceiverStream::new(out),
    }))
}

async fn stream_pump(
    chat: &lw_core::ChatServiceRef,
    id: &str,
    tx: &mpsc::Sender<Result<Bytes, std::io::Error>>,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    chat.initialize_conversation(id)
        .await
        .map_err(|e| e.message)?;
    let mut state_rx = chat
        .subscribe_state(id)
        .ok_or_else(|| "session vanished before subscribe")?;
    let mut gen_rx = chat
        .subscribe_generating(id)
        .ok_or_else(|| "session vanished before subscribe")?;
    let mut err_rx = chat.subscribe_errors();

    // 连接时 seed 已有错误：只推之后新增的（Kotlin knownErrorIds）
    let mut known_errors: HashSet<String> = err_rx
        .borrow_and_update()
        .iter()
        .map(|e| e.id.clone())
        .collect();

    let mut seq: i64 = 0;
    let mut previous: Option<ConversationDto> = None;

    // ktor ticker 首拍在 t=0：连接即发一帧心跳注释，再进 snapshot 流程
    // （Ktor/3.6.1 实录 stream_head.bin 与 events_raw.sse 字节级证实此顺序）
    if tx
        .send(Ok(Bytes::from_static(b": heartbeat\r\n\r\n")))
        .await
        .is_err()
    {
        return Ok(());
    }
    let mut heartbeat = tokio::time::interval(Duration::from_secs(1));
    heartbeat.reset(); // 消费 interval 的即时首拍（t=0 心跳已手工发过）

    // 首帧恒 snapshot（seq=1）
    if !emit_frame(&state_rx, &gen_rx, &mut previous, &mut seq, tx).await {
        return Ok(());
    }

    loop {
        tokio::select! {
            changed = state_rx.changed() => {
                if changed.is_err() { break; }
                // watch 允许跳帧：直接取最新
                if !emit_frame(&state_rx, &gen_rx, &mut previous, &mut seq, tx).await { break; }
            }
            changed = gen_rx.changed() => {
                if changed.is_err() { break; }
                if !emit_frame(&state_rx, &gen_rx, &mut previous, &mut seq, tx).await { break; }
            }
            changed = err_rx.changed() => {
                if changed.is_err() { break; }
                // 只推本会话新增错误；一条错误一帧
                let errors = err_rx.borrow_and_update().clone();
                let mut failed = false;
                for err in errors.iter() {
                    if err.conversation_id.as_deref() != Some(id) {
                        continue;
                    }
                    if !known_errors.insert(err.id.clone()) {
                        continue;
                    }
                    let message = if err.message.trim().is_empty() {
                        err.title.clone().unwrap_or_else(|| "Unknown error".into())
                    } else {
                        err.message.clone()
                    };
                    let event = ErrorEvent { event_type: "error", message };
                    let frame = format!(
                        "event: error\r\ndata: {}\r\n\r\n",
                        serde_json::to_string(&event).unwrap()
                    );
                    if tx.send(Ok(Bytes::from(frame))).await.is_err() {
                        failed = true;
                    }
                }
                if failed { break; }
            }
            _ = heartbeat.tick() => {
                if tx.send(Ok(Bytes::from_static(b": heartbeat\r\n\r\n"))).await.is_err() {
                    break;
                }
            }
        }
    }
    Ok(())
}

/// 任一状态源变化时的合流发送器（对应 Kotlin combine + distinctUntilChanged 语义）：
/// DTO 与上一帧全等则跳过；单节点差异走 node_update，其余 snapshot；均占 seq。
async fn emit_frame(
    state_rx: &tokio::sync::watch::Receiver<Arc<lw_core::Conversation>>,
    gen_rx: &tokio::sync::watch::Receiver<bool>,
    previous: &mut Option<ConversationDto>,
    seq: &mut i64,
    tx: &mpsc::Sender<Result<Bytes, std::io::Error>>,
) -> bool {
    let conversation = state_rx.borrow().clone();
    let is_generating = *gen_rx.borrow();
    let dto = ConversationDto::from_domain(&conversation, is_generating);
    if previous.as_ref() == Some(&dto) {
        // StateFlow 合流去重：值全等不发帧（也不占 seq）
        return true;
    }
    *seq += 1;
    let frame = match previous.as_ref().and_then(|p| single_node_diff(p, &dto)) {
        Some((node_index, node)) => {
            let event = ConversationNodeUpdateEvent {
                event_type: "node_update",
                seq: *seq,
                conversation_id: dto.id.clone(),
                node_id: node.id.clone(),
                node_index,
                node: node.clone(),
                update_at: dto.update_at,
                is_generating: dto.is_generating,
                server_time: now_millis(),
            };
            format!(
                "event: node_update\r\ndata: {}\r\n\r\n",
                serde_json::to_string(&event).unwrap()
            )
        }
        None => {
            let event = ConversationSnapshotEvent {
                event_type: "snapshot",
                seq: *seq,
                conversation: dto.clone(),
                server_time: now_millis(),
            };
            format!(
                "event: snapshot\r\ndata: {}\r\n\r\n",
                serde_json::to_string(&event).unwrap()
            )
        }
    };
    *previous = Some(dto);
    tx.send(Ok(Bytes::from(frame))).await.is_ok()
}

// ---------------------------------------------------------------------------
// 路由表（api/mod.rs 挂到 ChatState 子 trie）
// ---------------------------------------------------------------------------

pub fn conversation_routes() -> axum::Router<Arc<ChatState>> {
    use axum::routing::{delete, get, post};
    axum::Router::new()
        .route("/conversations", get(conversations_list))
        .route("/conversations/paged", get(conversations_paged))
        .route("/conversations/search", get(conversations_search))
        .route(
            "/conversations/{id}",
            get(conversation_get).delete(conversation_delete),
        )
        .route("/conversations/{id}/pin", post(conversation_pin))
        .route(
            "/conversations/{id}/regenerate-title",
            post(conversation_regenerate_title),
        )
        .route("/conversations/{id}/title", post(conversation_update_title))
        .route(
            "/conversations/{id}/injections",
            post(conversation_injections),
        )
        .route("/conversations/{id}/config", post(conversation_config))
        .route("/conversations/{id}/move", post(conversation_move))
        .route("/conversations/{id}/folder", post(conversation_move_folder))
        .route(
            "/conversations/{id}/messages",
            post(conversation_send_message),
        )
        .route(
            "/conversations/{id}/messages/{messageId}/edit",
            post(conversation_edit_message),
        )
        .route("/conversations/{id}/fork", post(conversation_fork))
        .route(
            "/conversations/{id}/messages/{messageId}",
            delete(conversation_delete_message),
        )
        .route(
            "/conversations/{id}/nodes/{nodeId}/select",
            post(conversation_select_node),
        )
        .route(
            "/conversations/{id}/regenerate",
            post(conversation_regenerate),
        )
        .route("/conversations/{id}/stop", post(conversation_stop))
        .route(
            "/conversations/{id}/tool-approval",
            post(conversation_tool_approval),
        )
        .route("/conversations/{id}/stream", get(conversation_stream))
}
