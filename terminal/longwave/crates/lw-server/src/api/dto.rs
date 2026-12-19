//! Conversation 端点的请求/响应 DTO。
//!
//! 形状对齐 WebDto.kt（声明序 = kotlinx 输出序；JsonInstant encodeDefaults+explicitNulls
//! 恒输出 null，serde 默认行为一致，任何字段都不能 skip）。
//! `MessageDto.role` 是 `role.name` **大写**（WebDto.kt:393），落盘小写形态只属于 blob。

use serde::{Deserialize, Serialize};
use serde_json::Value;

use lw_ai::provider::ReasoningLevel;
use lw_ai::ui::{UIMessageAnnotation, UIMessagePart};

use lw_core::conversation::{Conversation, MessageNode};

// ---------------------------------------------------------------------------
// Request DTOs
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SendMessageRequest {
    pub parts: Vec<UIMessagePart>,
    pub folder_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditMessageRequest {
    pub parts: Vec<UIMessagePart>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegenerateRequest {
    pub message_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ForkConversationRequest {
    pub message_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SelectMessageNodeRequest {
    pub select_index: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolApprovalRequest {
    pub tool_call_id: String,
    pub approved: bool,
    #[serde(default)]
    pub reason: String,
    pub answer: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MoveConversationRequest {
    pub assistant_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MoveConversationToFolderRequest {
    pub folder_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateConversationTitleRequest {
    pub title: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateConversationInjectionsRequest {
    pub mode_injection_ids: Vec<String>,
    pub lorebook_ids: Vec<String>,
}

/// 只认这五个可覆盖字段；injections 走独立端点（UpdateConversationInjectionsRequest）
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateConversationConfigRequest {
    pub chat_model_id: Option<String>,
    pub reasoning_level: Option<ReasoningLevel>,
    pub mcp_server_ids: Option<Vec<String>>,
    pub enable_web_search: Option<bool>,
    pub built_in_search: Option<bool>,
}

// ---------------------------------------------------------------------------
// Response DTOs
// ---------------------------------------------------------------------------

/// 列表形态（GET /conversations 与 /paged 共用，WebDto.kt:177）
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationListDto {
    pub id: String,
    pub assistant_id: String,
    pub title: String,
    pub is_pinned: bool,
    pub folder_id: Option<String>,
    pub create_at: i64,
    pub update_at: i64,
    pub is_generating: bool,
}

/// kotlinx encodeDefaults → nextOffset/hasMore 恒输出，不能 skip（M2 fixture 钉死）
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PagedResult {
    pub items: Vec<ConversationListDto>,
    pub next_offset: Option<usize>,
    pub has_more: bool,
}

#[derive(Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MessageDto {
    pub id: String,
    /// `role.name`：大写 SYSTEM/USER/ASSISTANT/TOOL
    pub role: String,
    pub parts: Vec<UIMessagePart>,
    pub annotations: Vec<UIMessageAnnotation>,
    pub created_at: String,
    pub finished_at: Option<String>,
    pub model_id: Option<String>,
    pub model_snapshot: Option<Value>,
    pub usage: Option<Value>,
    pub generation_time_ms: Option<i64>,
    pub last_usage: Option<Value>,
    pub step_count: Option<i32>,
    pub translation: Option<String>,
    pub is_context_checkpoint: bool,
    /// #29：脱管 job 元数据（jobId/partsFrom/resumeFailed）——web-ui「已中断+原因」标用。
    /// skip：None 不序列化——旧消息 wire 字节不变（conversation_wire_contract 钉死），
    /// 新字段只随 job 消息附加（additive，旧客户端忽略未知字段）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<Value>,
}

#[derive(Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MessageNodeDto {
    pub id: String,
    pub messages: Vec<MessageDto>,
    pub select_index: usize,
}

#[derive(Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ConversationDto {
    pub id: String,
    pub assistant_id: String,
    pub title: String,
    pub messages: Vec<MessageNodeDto>,
    pub chat_suggestions: Vec<String>,
    pub is_pinned: bool,
    pub custom_system_prompt: Option<String>,
    pub mode_injection_ids: Vec<String>,
    pub lorebook_ids: Vec<String>,
    /// ConversationConfig blob 原样透传
    pub config: Option<Value>,
    pub workspace_cwd: Option<String>,
    pub folder_id: Option<String>,
    pub create_at: i64,
    pub update_at: i64,
    pub is_generating: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ForkConversationResponse {
    pub conversation_id: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageSearchResultDto {
    pub node_id: String,
    pub message_id: String,
    pub conversation_id: String,
    pub title: String,
    pub update_at: i64,
    pub snippet: String,
}

// ---------------------------------------------------------------------------
// SSE 事件（/conversations/{id}/stream 的 data JSON）
// ---------------------------------------------------------------------------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationSnapshotEvent {
    #[serde(rename = "type")]
    pub event_type: &'static str, // "snapshot"
    pub seq: i64,
    pub conversation: ConversationDto,
    pub server_time: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationNodeUpdateEvent {
    #[serde(rename = "type")]
    pub event_type: &'static str, // "node_update"
    pub seq: i64,
    pub conversation_id: String,
    pub node_id: String,
    pub node_index: usize,
    pub node: MessageNodeDto,
    pub update_at: i64,
    pub is_generating: bool,
    pub server_time: i64,
}

#[derive(Serialize)]
pub struct ErrorEvent {
    #[serde(rename = "type")]
    pub event_type: &'static str, // "error"
    pub message: String,
}

// ---------------------------------------------------------------------------
// 域模型 → DTO
// ---------------------------------------------------------------------------

impl MessageNodeDto {
    pub fn from_domain(node: &MessageNode) -> Self {
        MessageNodeDto {
            id: node.id.clone(),
            messages: node.messages.iter().map(MessageDto::from_domain).collect(),
            select_index: node.select_index,
        }
    }
}

impl MessageDto {
    fn from_domain(msg: &lw_ai::ui::UIMessage) -> Self {
        MessageDto {
            id: msg.id.clone(),
            role: msg.role.name().to_string(),
            parts: msg.parts.clone(),
            annotations: msg.annotations.clone(),
            created_at: msg.created_at.clone(),
            finished_at: msg.finished_at.clone(),
            model_id: msg.model_id.clone(),
            model_snapshot: to_value(&msg.model_snapshot),
            usage: to_value(&msg.usage),
            generation_time_ms: msg.generation_time_ms,
            last_usage: to_value(&msg.last_usage),
            step_count: msg.step_count,
            translation: msg.translation.clone(),
            is_context_checkpoint: msg.is_context_checkpoint,
            metadata: msg.metadata.clone(),
        }
    }
}

fn to_value<T: Serialize>(v: &Option<T>) -> Option<Value> {
    v.as_ref()
        .map(|x| serde_json::to_value(x).unwrap_or(Value::Null))
}

impl ConversationDto {
    pub fn from_domain(c: &Conversation, is_generating: bool) -> Self {
        ConversationDto {
            id: c.id.clone(),
            assistant_id: c.assistant_id.clone(),
            title: c.title.clone(),
            messages: c
                .message_nodes
                .iter()
                .map(MessageNodeDto::from_domain)
                .collect(),
            chat_suggestions: c.chat_suggestions.clone(),
            is_pinned: c.is_pinned,
            custom_system_prompt: c.custom_system_prompt.clone(),
            mode_injection_ids: c.mode_injection_ids.clone(),
            lorebook_ids: c.lorebook_ids.clone(),
            config: c.config.clone(),
            workspace_cwd: c.workspace_cwd.clone(),
            folder_id: c.folder_id.clone(),
            create_at: c.created_at,
            update_at: c.updated_at,
            is_generating,
        }
    }
}
