//! `me.rerere.ai.ui.UIMessage` 及消息层辅助函数。
//!
//! 落盘 JSON 字段序即此处声明序（fixture 329 条消息 round-trip 钉死）：
//! id, role, parts, annotations, createdAt, finishedAt, modelId, modelSnapshot,
//! usage, generationTimeMs, lastUsage, stepCount, translation, isContextCheckpoint。
//! `isSynthetic` 在 Kotlin 是 @Transient，不出现。
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::ui::annotation::UIMessageAnnotation;
use crate::ui::part::UIMessagePart;
use crate::ui::time;
use crate::ui::usage::TokenUsage;

/// `MessageRole`。落盘/请求体用 serde 的小写形态；
/// web DTO 层转 `role.name` 大写（WebDto.kt:393），那是 DTO 层的事。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MessageRole {
    System,
    User,
    Assistant,
    Tool,
}

impl MessageRole {
    /// `fromValueOrNull`：宽松匹配（大小写不敏感），匹配不到返回 None。
    pub fn from_value_or_null(value: Option<&str>) -> Option<Self> {
        let v = value?.to_ascii_lowercase();
        match v.as_str() {
            "system" => Some(Self::System),
            "user" => Some(Self::User),
            "assistant" => Some(Self::Assistant),
            "tool" => Some(Self::Tool),
            _ => None,
        }
    }

    pub fn name(&self) -> &'static str {
        match self {
            Self::System => "SYSTEM",
            Self::User => "USER",
            Self::Assistant => "ASSISTANT",
            Self::Tool => "TOOL",
        }
    }
}

/// 模型名称快照：modelId 指向的模型被删后靠它显示这条消息由谁生成。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelSnapshot {
    pub model_id: String,
    pub display_name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UIMessage {
    pub id: String,
    pub role: MessageRole,
    pub parts: Vec<UIMessagePart>,
    #[serde(default)]
    pub annotations: Vec<UIMessageAnnotation>,
    /// kotlinx LocalDateTime 字符串（无 Z），raw 透传
    pub created_at: String,
    pub finished_at: Option<String>,
    pub model_id: Option<String>,
    pub model_snapshot: Option<ModelSnapshot>,
    pub usage: Option<TokenUsage>,
    pub generation_time_ms: Option<i64>,
    pub last_usage: Option<TokenUsage>,
    pub step_count: Option<i32>,
    pub translation: Option<String>,
    #[serde(default)]
    pub is_context_checkpoint: bool,
    /// #29：电台脱管 job 元数据（仅 station 模式写入）：`{"jobId":"lwjob_…","partsFrom":N}`。
    /// None 不序列化（旧 fixture round-trip 逐字节不变）；resume 按 partsFrom 保留前序
    /// step parts、本 step 从 seq=1 全量重放折叠。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<Value>,
    /// Kotlin `isSynthetic`：@Transient，永不落盘/上线（serde skip）。
    /// 只在内存管线里标记"这条是请求装配阶段现造的"（如 build_step 的系统提示词），
    /// TemplateTransformer 等据此跳过。
    #[serde(skip)]
    pub is_synthetic: bool,
}

impl UIMessage {
    pub fn new_id() -> String {
        uuid::Uuid::new_v4().to_string()
    }

    pub fn system(prompt: impl Into<String>) -> Self {
        Self::builder(MessageRole::System)
            .part(UIMessagePart::text(prompt))
            .build()
    }

    pub fn user(prompt: impl Into<String>) -> Self {
        Self::builder(MessageRole::User)
            .part(UIMessagePart::text(prompt))
            .build()
    }

    pub fn assistant(prompt: impl Into<String>) -> Self {
        Self::builder(MessageRole::Assistant)
            .part(UIMessagePart::text(prompt))
            .build()
    }

    pub fn builder(role: MessageRole) -> UIMessageBuilder {
        UIMessageBuilder {
            id: Self::new_id(),
            role,
            parts: Vec::new(),
            annotations: Vec::new(),
            created_at: time::kotlinx_local_now(),
            finished_at: None,
            model_id: None,
            model_snapshot: None,
            usage: None,
            generation_time_ms: None,
            last_usage: None,
            step_count: None,
            translation: None,
            is_context_checkpoint: false,
            metadata: None,
            is_synthetic: false,
        }
    }

    /// `isNoticeOnly`
    pub fn is_notice_only(&self) -> bool {
        !self.parts.is_empty()
            && self
                .parts
                .iter()
                .all(|p| matches!(p, UIMessagePart::Notice { .. }))
    }

    pub fn get_tools(&self) -> Vec<&UIMessagePart> {
        self.parts.iter().filter(|p| p.is_tool()).collect()
    }

    pub fn has_base64_part(&self) -> bool {
        self.parts
            .iter()
            .any(|p| matches!(p, UIMessagePart::Image { url, .. } if url.starts_with("data:")))
    }

    /// `lastRequestUsage()`：旧消息退回累计 usage
    pub fn last_request_usage(&self) -> Option<&TokenUsage> {
        self.last_usage.as_ref().or(self.usage.as_ref())
    }

    /// 最后一次请求结束时的上下文占用
    pub fn context_tokens(&self) -> Option<i32> {
        self.last_request_usage()
            .map(|u| u.prompt_tokens + u.completion_tokens)
    }

    /// `isValidToUpload()`
    pub fn is_valid_to_upload(&self) -> bool {
        self.parts.iter().any(|part| match part {
            UIMessagePart::Text { text, .. } => !text.trim().is_empty(),
            UIMessagePart::Image { url, .. }
            | UIMessagePart::Video { url, .. }
            | UIMessagePart::Audio { url, .. }
            | UIMessagePart::Document { url, .. } => !url.trim().is_empty(),
            UIMessagePart::Reasoning { reasoning, .. } => !reasoning.trim().is_empty(),
            _ => true,
        })
    }

    /// `summaryAsText(maxLength)`：标题/建议这类后台请求拼对话摘要用
    pub fn summary_as_text(&self, max_length: usize) -> String {
        let text = format!("[{}]: ", self.role.name())
            + &self
                .parts
                .iter()
                .map(|p| match p {
                    UIMessagePart::Text { text, .. } => text.clone(),
                    _ => String::new(),
                })
                .collect::<Vec<_>>()
                .join("\n");
        if text.chars().count() > max_length {
            let truncated: String = text.chars().take(max_length).collect();
            truncated + "..."
        } else {
            text
        }
    }

    /// `toText()`
    pub fn to_text(&self) -> String {
        self.parts
            .iter()
            .map(|p| match p {
                UIMessagePart::Text { text, .. } => text.as_str(),
                _ => "",
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}

pub struct UIMessageBuilder {
    id: String,
    role: MessageRole,
    parts: Vec<UIMessagePart>,
    annotations: Vec<UIMessageAnnotation>,
    created_at: String,
    finished_at: Option<String>,
    model_id: Option<String>,
    model_snapshot: Option<ModelSnapshot>,
    usage: Option<TokenUsage>,
    generation_time_ms: Option<i64>,
    last_usage: Option<TokenUsage>,
    step_count: Option<i32>,
    translation: Option<String>,
    is_context_checkpoint: bool,
    metadata: Option<Value>,
    is_synthetic: bool,
}

impl UIMessageBuilder {
    pub fn id(mut self, id: impl Into<String>) -> Self {
        self.id = id.into();
        self
    }
    pub fn part(mut self, part: UIMessagePart) -> Self {
        self.parts.push(part);
        self
    }
    pub fn parts(mut self, parts: Vec<UIMessagePart>) -> Self {
        self.parts = parts;
        self
    }
    pub fn annotations(mut self, annotations: Vec<UIMessageAnnotation>) -> Self {
        self.annotations = annotations;
        self
    }
    pub fn created_at(mut self, v: impl Into<String>) -> Self {
        self.created_at = v.into();
        self
    }
    pub fn finished_at(mut self, v: Option<String>) -> Self {
        self.finished_at = v;
        self
    }
    pub fn model(mut self, model_id: impl Into<String>, snapshot: ModelSnapshot) -> Self {
        self.model_id = Some(model_id.into());
        self.model_snapshot = Some(snapshot);
        self
    }
    pub fn model_id_opt(mut self, v: Option<String>) -> Self {
        self.model_id = v;
        self
    }
    pub fn model_snapshot(mut self, v: Option<ModelSnapshot>) -> Self {
        self.model_snapshot = v;
        self
    }
    pub fn usage(mut self, usage: TokenUsage) -> Self {
        self.usage = Some(usage);
        self
    }
    pub fn last_usage(mut self, usage: TokenUsage) -> Self {
        self.last_usage = Some(usage);
        self
    }
    pub fn generation_time_ms(mut self, v: i64) -> Self {
        self.generation_time_ms = Some(v);
        self
    }
    pub fn step_count(mut self, v: i32) -> Self {
        self.step_count = Some(v);
        self
    }
    /// #29：脱管 job 元数据（station 模式；None 不序列化）
    pub fn metadata(mut self, v: Option<Value>) -> Self {
        self.metadata = v;
        self
    }
    pub fn is_context_checkpoint(mut self, v: bool) -> Self {
        self.is_context_checkpoint = v;
        self
    }
    /// 内存标记（不落盘）：请求装配阶段现造的消息，transformer 据此跳过
    pub fn synthetic(mut self, v: bool) -> Self {
        self.is_synthetic = v;
        self
    }
    pub fn build(self) -> UIMessage {
        UIMessage {
            id: self.id,
            role: self.role,
            parts: self.parts,
            annotations: self.annotations,
            created_at: self.created_at,
            finished_at: self.finished_at,
            model_id: self.model_id,
            model_snapshot: self.model_snapshot,
            usage: self.usage,
            generation_time_ms: self.generation_time_ms,
            last_usage: self.last_usage,
            step_count: self.step_count,
            translation: self.translation,
            is_context_checkpoint: self.is_context_checkpoint,
            metadata: self.metadata,
            is_synthetic: self.is_synthetic,
        }
    }
}

/// `isEmptyInputMessage()`：是否有用户可输入内容
pub fn is_empty_input_message(parts: &[UIMessagePart]) -> bool {
    if parts.is_empty() {
        return true;
    }
    parts.iter().all(|part| match part {
        UIMessagePart::Text { text, .. } => text.trim().is_empty(),
        UIMessagePart::Image { url, .. }
        | UIMessagePart::Document { url, .. }
        | UIMessagePart::Video { url, .. }
        | UIMessagePart::Audio { url, .. } => url.trim().is_empty(),
        _ => true,
    })
}

/// `isEmptyUIMessage()`：UI 上是否显示任何内容
pub fn is_empty_ui_message(parts: &[UIMessagePart]) -> bool {
    if parts.is_empty() {
        return true;
    }
    parts.iter().all(|part| match part {
        UIMessagePart::Text { text, .. } => text.trim().is_empty(),
        UIMessagePart::Reasoning { reasoning, .. } => reasoning.trim().is_empty(),
        UIMessagePart::Image { url, .. }
        | UIMessagePart::Document { url, .. }
        | UIMessagePart::Video { url, .. }
        | UIMessagePart::Audio { url, .. } => url.trim().is_empty(),
        UIMessagePart::Tool { .. }
        | UIMessagePart::ServerTool { .. }
        | UIMessagePart::Notice { .. } => false,
        // legacy parts → Kotlin else -> true
        _ => true,
    })
}

/// `finishReasoning()`：把未关闭的 reasoning part 盖上 finishedAt=now
pub fn finish_reasoning(msg: &UIMessage) -> UIMessage {
    let mut msg = msg.clone();
    let now = time::kotlinx_instant_now();
    for part in msg.parts.iter_mut() {
        if let UIMessagePart::Reasoning { finished_at, .. } = part {
            if finished_at.is_none() {
                *finished_at = Some(now.clone());
            }
        }
    }
    msg
}

/// `finishPendingTools(transform)`：关闭未执行工具并收整消息。
/// 没有任何 pending tool 时原样返回（Kotlin `if (updatedParts == parts) return this`）。
pub fn finish_pending_tools(
    msg: &UIMessage,
    transform: impl Fn(&UIMessagePart) -> UIMessagePart,
) -> UIMessage {
    let had_pending = msg.parts.iter().any(|p| p.is_tool() && !p.is_executed());
    if !had_pending {
        return msg.clone();
    }
    let parts = msg
        .parts
        .iter()
        .map(|p| {
            if p.is_tool() && !p.is_executed() {
                transform(p)
            } else {
                p.clone()
            }
        })
        .collect();
    let mut updated = msg.clone();
    updated.parts = parts;
    updated.finished_at = Some(time::kotlinx_local_now());
    finish_reasoning(&updated)
}

/// `limitContext(limit)`：先取最后一个压缩检查点之后的消息，再按滞回策略裁剪。
pub fn limit_context(messages: &[UIMessage], limit: usize) -> Vec<UIMessage> {
    let checkpoint_index = messages.iter().rposition(|m| m.is_context_checkpoint);
    match checkpoint_index {
        None => limit_message_count(messages, limit),
        Some(idx) => {
            let mut out = vec![messages[idx].clone()];
            out.extend(limit_message_count(&messages[idx + 1..], limit));
            out
        }
    }
}

/// 滞回（阶梯式）裁剪：保留条数始终落在 [limit*0.5, limit) 区间，
/// 让请求前缀保持稳定以命中提示词缓存。
fn limit_message_count(messages: &[UIMessage], limit: usize) -> Vec<UIMessage> {
    if limit == 0 || messages.len() <= limit {
        return messages.to_vec();
    }
    // Kotlin: target = round(limit * 0.5f).coerceIn(1, limit)
    let target = (limit as f32 * 0.5).round().max(1.0) as usize;
    let stride = (limit - target).max(1);
    let raw_start = (((messages.len() - limit) / stride + 1) * stride).min(messages.len() - 1);
    let start = align_context_start(messages, raw_start);
    messages[start..].to_vec()
}

/// 把截断起点回退到安全边界：不拆散 tool call 与其结果。只会向前调整。
fn align_context_start(messages: &[UIMessage], start_index: usize) -> usize {
    let mut adjusted = start_index;
    let mut needs_adjustment = true;
    let mut visited: Vec<usize> = Vec::new();

    while needs_adjustment && adjusted > 0 {
        needs_adjustment = false;
        if visited.contains(&adjusted) {
            break;
        }
        visited.push(adjusted);

        let current = &messages[adjusted];
        let tools = current.get_tools();
        let any_executed = tools.iter().any(|p| p.is_executed());
        let any_unexecuted = tools.iter().any(|p| !p.is_executed());

        if any_executed {
            for i in (0..adjusted).rev() {
                if messages[i].get_tools().iter().any(|p| !p.is_executed()) {
                    adjusted = i;
                    needs_adjustment = true;
                    break;
                }
            }
        }

        // Kotlin 语义：第二个 if 独立判断，循环范围用已更新后的 adjusted
        if any_unexecuted {
            for i in (0..adjusted).rev() {
                if messages[i].role == MessageRole::User {
                    adjusted = i;
                    needs_adjustment = true;
                    break;
                }
            }
        }
    }
    adjusted
}
