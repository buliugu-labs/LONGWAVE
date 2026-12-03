//! `Conversation.kt` / `ConversationMessages.kt` / `ConversationFork.kt` 的移植。
//!
//! 域模型是会话在内存中的唯一权威（见 session.rs），落盘时折成 Db 的列 + config blob：
//! Room 把 chatSuggestions/customSystemPrompt/modeInjectionIds/lorebookIds/workspaceCwd
//! 放在独立列，我们（自立门户 schema）全塞进 config blob，形状见 [`ConversationExtra`]。

use lw_ai::ui::part::{ToolApprovalState, UIMessagePart};
use lw_ai::ui::{time, MessageRole, ModelSnapshot, UIMessage};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::db::{ConversationFull, NodeRow};

/// 与 Kotlin DefaultSettings.kt:10 一致
pub const DEFAULT_ASSISTANT_ID: &str = "0950e2dc-9bd5-4801-afa3-aa887aa36b4e";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageNode {
    pub id: String,
    pub messages: Vec<UIMessage>,
    pub select_index: usize,
}

impl MessageNode {
    pub fn of(message: UIMessage) -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            messages: vec![message],
            select_index: 0,
        }
    }

    /// `currentMessage`：selectIndex 越界是数据坏了，按首条兜底（Kotlin 会 throw，
    /// 我们不希望一条脏节点拖垮整个会话的读取）
    pub fn current_message(&self) -> &UIMessage {
        self.messages
            .get(self.select_index)
            .unwrap_or_else(|| self.messages.first().expect("empty node"))
    }

    /// `role`：messages.firstOrNull()?.role ?: USER
    pub fn role(&self) -> MessageRole {
        self.messages
            .first()
            .map(|m| m.role)
            .unwrap_or(MessageRole::User)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Conversation {
    pub id: String,
    pub assistant_id: String,
    pub title: String,
    pub message_nodes: Vec<MessageNode>,
    pub chat_suggestions: Vec<String>,
    pub is_pinned: bool,
    /// epoch millis（DB 即存毫秒；DTO 也是毫秒，不需要 Instant 形态）
    pub created_at: i64,
    pub updated_at: i64,
    pub custom_system_prompt: Option<String>,
    pub mode_injection_ids: Vec<String>,
    pub lorebook_ids: Vec<String>,
    /// ConversationConfig 的 kotlinx JSON 原样透传（M4 只读 chatModelId/reasoningLevel 等，
    /// 形状等规格定死再 typed 化）
    pub config: Option<Value>,
    pub workspace_cwd: Option<String>,
    pub folder_id: Option<String>,
}

/// config blob 的 Rust v1 形状：Conversation 非列字段的容器。
/// 老导入器的 blob（纯 ConversationConfig 或 "{}"）由 [`parse_config_blob`] 兜底识别。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ConversationExtra {
    pub chat_suggestions: Vec<String>,
    pub custom_system_prompt: Option<String>,
    pub mode_injection_ids: Vec<String>,
    pub lorebook_ids: Vec<String>,
    pub workspace_cwd: Option<String>,
    pub config: Option<Value>,
}

const EXTRA_KEYS: &[&str] = &[
    "chatSuggestions",
    "customSystemPrompt",
    "modeInjectionIds",
    "lorebookIds",
    "workspaceCwd",
    "config",
];

/// 解析 DB config 列：我们的形状 → 原样读；否则视为整包 ConversationConfig（导入器早期产物）。
pub fn parse_config_blob(raw: &str) -> ConversationExtra {
    if raw.trim().is_empty() || raw == "{}" {
        return ConversationExtra::default();
    }
    let Ok(value) = serde_json::from_str::<Value>(raw) else {
        return ConversationExtra::default();
    };
    let Some(obj) = value.as_object() else {
        return ConversationExtra::default();
    };
    if EXTRA_KEYS.iter().any(|k| obj.contains_key(*k)) {
        return serde_json::from_value::<ConversationExtra>(value).unwrap_or_default();
    }
    // 纯 ConversationConfig：含 chatModelId 之类 key 的老 blob
    ConversationExtra {
        config: Some(value),
        ..Default::default()
    }
}

impl Conversation {
    /// `Conversation.ofId`：新会话初值
    pub fn new(id: impl Into<String>, assistant_id: impl Into<String>) -> Self {
        let now = chrono::Utc::now().timestamp_millis();
        Self {
            id: id.into(),
            assistant_id: assistant_id.into(),
            title: String::new(),
            message_nodes: Vec::new(),
            chat_suggestions: Vec::new(),
            is_pinned: false,
            created_at: now,
            updated_at: now,
            custom_system_prompt: None,
            mode_injection_ids: Vec::new(),
            lorebook_ids: Vec::new(),
            config: None,
            workspace_cwd: None,
            folder_id: None,
        }
    }

    // ---- DB ↔ 域模型 ----

    pub fn from_db(full: ConversationFull, nodes: Vec<NodeRow>) -> anyhow::Result<Self> {
        let extra = parse_config_blob(&full.config);
        let mut message_nodes = Vec::with_capacity(nodes.len());
        for node in nodes {
            let messages = serde_json::from_str::<Vec<UIMessage>>(&node.messages)
                .map_err(|e| anyhow::anyhow!("node {} messages blob: {e}", node.id))?;
            // Kotlin: messageNodes.filter { it.messages.isNotEmpty() }（ConversationRepository.kt:296）
            if messages.is_empty() {
                continue;
            }
            message_nodes.push(MessageNode {
                id: node.id,
                messages,
                select_index: node.select_index.max(0) as usize,
            });
        }
        Ok(Self {
            id: full.base.id,
            assistant_id: full.base.assistant_id,
            title: full.base.title,
            message_nodes,
            chat_suggestions: extra.chat_suggestions,
            is_pinned: full.base.is_pinned,
            created_at: full.base.created_at,
            updated_at: full.base.updated_at,
            custom_system_prompt: extra.custom_system_prompt,
            mode_injection_ids: extra.mode_injection_ids,
            lorebook_ids: extra.lorebook_ids,
            config: extra.config,
            workspace_cwd: extra.workspace_cwd,
            folder_id: full.base.folder_id,
        })
    }

    /// 域模型 → DB 行（不含节点）；updated_at 透传内存值，列级更新不动它
    pub fn to_row(&self) -> ConversationFull {
        let extra = ConversationExtra {
            chat_suggestions: self.chat_suggestions.clone(),
            custom_system_prompt: self.custom_system_prompt.clone(),
            mode_injection_ids: self.mode_injection_ids.clone(),
            lorebook_ids: self.lorebook_ids.clone(),
            workspace_cwd: self.workspace_cwd.clone(),
            config: self.config.clone(),
        };
        ConversationFull {
            base: crate::db::ConversationRow {
                id: self.id.clone(),
                assistant_id: self.assistant_id.clone(),
                title: self.title.clone(),
                is_pinned: self.is_pinned,
                folder_id: self.folder_id.clone(),
                created_at: self.created_at,
                updated_at: self.updated_at,
            },
            config: serde_json::to_string(&extra).expect("extra serializes"),
        }
    }

    pub fn to_node_rows(&self) -> Vec<NodeRow> {
        self.message_nodes
            .iter()
            .enumerate()
            .map(|(index, node)| NodeRow {
                id: node.id.clone(),
                conversation_id: self.id.clone(),
                node_index: index as i32,
                select_index: node.select_index as i32,
                messages: serde_json::to_string(&node.messages).expect("messages serialize"),
            })
            .collect()
    }

    // ---- 域操作（逐条对齐 Conversation.kt）----

    /// `currentMessages`
    pub fn current_messages(&self) -> Vec<UIMessage> {
        self.message_nodes
            .iter()
            .map(|n| n.current_message().clone())
            .collect()
    }

    pub fn message_node_by_message_id(&self, message_id: &str) -> Option<&MessageNode> {
        self.message_nodes
            .iter()
            .find(|n| n.messages.iter().any(|m| m.id == message_id))
    }

    /// `updateCurrentMessages`：把第 i 条当前消息写进第 i 个节点（不足则新建）
    pub fn update_current_messages(&mut self, messages: &[UIMessage]) {
        for (index, message) in messages.iter().enumerate() {
            let mut node = self
                .message_nodes
                .get(index)
                .cloned()
                .unwrap_or_else(|| message_to_node(message));
            let mut new_messages = node.messages.clone();
            let mut new_index = node.select_index;
            if let Some(pos) = new_messages.iter().position(|m| m.id == message.id) {
                new_messages[pos] = message.clone();
            } else {
                new_messages.push(message.clone());
                new_index = new_messages.len() - 1;
            }
            node.messages = new_messages;
            node.select_index = new_index;
            if index >= self.message_nodes.len() {
                self.message_nodes.push(node);
            } else {
                self.message_nodes[index] = node;
            }
        }
    }

    /// `upsertMessage`：按节点 id（从后往前找）定位；同 id 消息原地替换，否则新分支并选中
    pub fn upsert_message(&mut self, node_id: &str, message: UIMessage) {
        let index = self.message_nodes.iter().rposition(|n| n.id == node_id);
        let Some(index) = index else {
            self.message_nodes.push(MessageNode {
                id: node_id.to_string(),
                messages: vec![message],
                select_index: 0,
            });
            return;
        };
        let node = self.message_nodes[index].clone();
        let updated = match node.messages.iter().position(|m| m.id == message.id) {
            None => MessageNode {
                messages: node
                    .messages
                    .iter()
                    .cloned()
                    .chain(std::iter::once(message))
                    .collect(),
                select_index: node.messages.len(),
                ..node
            },
            Some(pos) => {
                let mut messages = node.messages.clone();
                messages[pos] = message;
                MessageNode { messages, ..node }
            }
        };
        self.message_nodes[index] = updated;
    }

    /// `selectBranch`：调用方负责校验
    pub fn select_branch(&mut self, node_id: &str, select_index: usize) {
        for node in &mut self.message_nodes {
            if node.id == node_id {
                node.select_index = select_index;
            }
        }
    }

    /// `deleteMessage`：节点空了整个删掉，否则收拢选中下标；消息不存在返回 false
    pub fn delete_message(&mut self, message_id: &str) -> bool {
        let Some(target) = self
            .message_nodes
            .iter()
            .position(|n| n.messages.iter().any(|m| m.id == message_id))
        else {
            return false;
        };
        let mut result: Vec<MessageNode> = Vec::with_capacity(self.message_nodes.len());
        for (index, node) in self.message_nodes.drain(..).enumerate() {
            if index != target {
                result.push(node);
                continue;
            }
            let next_messages: Vec<UIMessage> = node
                .messages
                .into_iter()
                .filter(|m| m.id != message_id)
                .collect();
            if next_messages.is_empty() {
                continue;
            }
            let select = node.select_index.min(next_messages.len() - 1);
            result.push(MessageNode {
                messages: next_messages,
                select_index: select,
                ..node
            });
        }
        self.message_nodes = result;
        true
    }

    /// `editMessage`：普通消息作为原节点新分支；检查点原地改写
    pub fn edit_message(&mut self, message_id: &str, parts: Vec<UIMessagePart>) {
        let Some(node) = self.message_node_by_message_id(message_id).cloned() else {
            return;
        };
        let original = node
            .messages
            .iter()
            .find(|m| m.id == message_id)
            .expect("node contains message")
            .clone();
        let edited = if original.is_context_checkpoint {
            UIMessage { parts, ..original }
        } else {
            UIMessage::builder(node.role())
                .parts(parts)
                .model_id_opt(original.model_id.clone())
                .model_snapshot(original.model_snapshot.clone())
                .build()
        };
        self.upsert_message(&node.id, edited);
    }

    /// `withToolApproval`：当前分支没有这个待审批调用时返回 false（忽略过期审批）
    pub fn with_tool_approval(
        &mut self,
        tool_call_id: &str,
        approval_state: ToolApprovalState,
    ) -> bool {
        let has_pending = self.current_messages().iter().any(|message| {
            message
                .get_tools()
                .into_iter()
                .any(|t| t.tool_call_id() == Some(tool_call_id) && t.is_pending())
        });
        if !has_pending {
            return false;
        }
        for node in &mut self.message_nodes {
            for message in &mut node.messages {
                for part in &mut message.parts {
                    if let UIMessagePart::Tool {
                        tool_call_id: id,
                        approval_state: slot,
                        ..
                    } = part
                    {
                        if id == tool_call_id {
                            *slot = approval_state.clone();
                        }
                    }
                }
            }
        }
        true
    }

    /// `cancelInterruptedTools`：停止生成时给最后一条消息里未执行的工具补取消结果
    pub fn cancel_interrupted_tools(&mut self) -> bool {
        let Some(last_node) = self.message_nodes.last().cloned() else {
            return false;
        };
        let updated =
            lw_ai::ui::finish_pending_tools(last_node.current_message(), &cancel_tool_by_user);
        if updated == *last_node.current_message() {
            return false;
        }
        self.upsert_message(&last_node.id, updated);
        true
    }

    /// `withoutUnresumableToolCalls`：去掉未执行且不可恢复执行的工具所在当前分支消息
    pub fn without_unresumable_tool_calls(&mut self, until_node: usize) {
        let mut nodes: Vec<MessageNode> = Vec::with_capacity(self.message_nodes.len());
        for (index, node) in self.message_nodes.iter().cloned().enumerate() {
            if index >= until_node {
                nodes.push(node);
                continue;
            }
            let unexecuted: Vec<&UIMessagePart> = node
                .current_message()
                .get_tools()
                .into_iter()
                .filter(|t| !t.is_executed())
                .collect();
            if unexecuted.is_empty() || unexecuted.iter().any(|t| t.can_resume_execution()) {
                nodes.push(node);
                continue;
            }
            let current_id = node.current_message().id.clone();
            let messages: Vec<UIMessage> = node
                .messages
                .into_iter()
                .filter(|m| m.id != current_id)
                .collect();
            if messages.is_empty() {
                continue;
            }
            let select = node.select_index.saturating_sub(1).min(messages.len() - 1);
            nodes.push(MessageNode {
                messages,
                select_index: select,
                ..node
            });
        }
        self.message_nodes = nodes;
    }

    /// `isAwaitingToolApproval`
    pub fn is_awaiting_tool_approval(&self) -> bool {
        self.current_messages()
            .iter()
            .any(|message| message.get_tools().into_iter().any(|t| t.is_pending()))
    }

    /// `lastContextTokens`
    pub fn last_context_tokens(&self) -> Option<i32> {
        let messages = self.current_messages();
        let message = messages
            .iter()
            .rev()
            .find(|m| m.role == MessageRole::Assistant)?;
        // 压缩检查点在最后一条助手消息之后：上下文已被重写，token 数作废
        if let Some(cp) = messages.iter().rev().find(|m| m.is_context_checkpoint) {
            if cp.created_at > message.created_at {
                return None;
            }
        }
        message.context_tokens()
    }

    /// `insertContextCheckpoint`：在 after_node_id 节点之后插入压缩检查点；节点已不存在时返回 None
    pub fn insert_context_checkpoint(
        &self,
        after_node_id: &str,
        summary: String,
    ) -> Option<Conversation> {
        let index = self
            .message_nodes
            .iter()
            .position(|n| n.id == after_node_id)?;
        let mut checkpoint = UIMessage::user(summary);
        checkpoint.is_context_checkpoint = true;
        let mut next = self.clone();
        next.message_nodes
            .insert(index + 1, MessageNode::of(checkpoint));
        Some(next)
    }
}

/// `cancelToolByUser`
fn cancel_tool_by_user(part: &UIMessagePart) -> UIMessagePart {
    if let UIMessagePart::Tool {
        output: _,
        finished_at: _,
        started_at,
        ..
    } = part
    {
        let mut t = part.clone();
        if let UIMessagePart::Tool {
            output: slot,
            finished_at: fs,
            ..
        } = &mut t
        {
            *slot = vec![UIMessagePart::text(
                r#"{"status":"cancelled","error":"Generation cancelled by user before tool execution completed."}"#,
            )];
            *fs = fs
                .clone()
                .or_else(|| started_at.as_ref().map(|_| time::kotlinx_instant_now()));
        }
        return t;
    }
    part.clone()
}

// ---------------------------------------------------------------------------
// Fork（ConversationFork.kt）
// ---------------------------------------------------------------------------

/// `forkConversationTitle`：源标题带 (N) 后缀时从 N+1 顺延找第一个不冲突的
pub fn fork_conversation_title(source_title: &str, existing_titles: &[String]) -> String {
    // 等价于 Kotlin Regex("""\((\d+)\)$""").find：末尾 "(数字)"，取最后一段
    let mut suffix: Option<(i64, usize)> = None; // (序号, 匹配起点 char 数)
    if let Some(inner) = source_title.strip_suffix(')') {
        let chars: Vec<char> = inner.chars().collect();
        let mut end = chars.len();
        while end > 0 && chars[end - 1].is_ascii_digit() {
            end -= 1;
        }
        if end > 0 && end < chars.len() && chars[end - 1] == '(' {
            let digits: String = chars[end..].iter().collect();
            if let Ok(number) = digits.parse::<i64>() {
                suffix = Some((number, end - 1));
            }
        }
    }
    let (base_title, start) = match suffix {
        Some((number, cut)) => {
            let base: String = source_title.chars().take(cut).collect();
            (base, number + 1)
        }
        None => (source_title.to_string(), 1),
    };
    let mut index = start;
    loop {
        let candidate = format!("{base_title}({index})");
        if !existing_titles.iter().any(|t| t == &candidate) {
            return candidate;
        }
        index += 1;
    }
}

impl Conversation {
    /// `fork`：复制开头到 messageId 所在节点（含），节点换 id；消息不存在返回 None
    pub fn fork(&self, message_id: &str, existing_titles: &[String]) -> Option<Conversation> {
        let node_index = self
            .message_nodes
            .iter()
            .position(|n| n.messages.iter().any(|m| m.id == message_id))?;
        Some(Conversation {
            id: uuid::Uuid::new_v4().to_string(),
            assistant_id: self.assistant_id.clone(),
            title: fork_conversation_title(&self.title, existing_titles),
            message_nodes: self
                .message_nodes
                .iter()
                .take(node_index + 1)
                .map(|n| MessageNode {
                    id: uuid::Uuid::new_v4().to_string(),
                    ..n.clone()
                })
                .collect(),
            chat_suggestions: Vec::new(),
            is_pinned: false,
            created_at: chrono::Utc::now().timestamp_millis(),
            updated_at: chrono::Utc::now().timestamp_millis(),
            custom_system_prompt: self.custom_system_prompt.clone(),
            mode_injection_ids: self.mode_injection_ids.clone(),
            lorebook_ids: self.lorebook_ids.clone(),
            config: self.config.clone(),
            workspace_cwd: self.workspace_cwd.clone(),
            folder_id: self.folder_id.clone(),
        })
    }
}

// ---------------------------------------------------------------------------
// 辅助
// ---------------------------------------------------------------------------

/// 消息独立成节点（updateCurrentMessages 兜底新建时用）
fn message_to_node(message: &UIMessage) -> MessageNode {
    MessageNode {
        id: uuid::Uuid::new_v4().to_string(),
        messages: vec![message.clone()],
        select_index: 0,
    }
}

/// 补模型快照（`fillModelSnapshots`）：models = settings 全部模型按 model 内 id 索引
pub fn fill_model_snapshots(
    conversation: &Conversation,
    models: &std::collections::HashMap<String, ModelSnapshot>,
) -> Conversation {
    let mut changed = false;
    let nodes = conversation
        .message_nodes
        .iter()
        .map(|node| {
            let messages = node
                .messages
                .iter()
                .map(|m| {
                    if m.model_snapshot.is_some() {
                        return m.clone();
                    }
                    if let (Some(id), Some(snapshot)) = (
                        m.model_id.as_deref(),
                        m.model_id.as_deref().and_then(|id| models.get(id)),
                    ) {
                        changed = true;
                        return UIMessage {
                            model_snapshot: Some(snapshot.clone()),
                            model_id: Some(id.to_string()),
                            ..m.clone()
                        };
                    }
                    m.clone()
                })
                .collect::<Vec<_>>();
            MessageNode {
                messages,
                ..node.clone()
            }
        })
        .collect();
    Conversation {
        message_nodes: nodes,
        ..conversation.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lw_ai::ui::part::UIMessagePart;

    fn text_msg(role: MessageRole, text: &str) -> UIMessage {
        UIMessage::builder(role)
            .part(UIMessagePart::text(text))
            .build()
    }

    #[test]
    fn upsert_new_branch_and_replace() {
        let mut c = Conversation::new("c1", DEFAULT_ASSISTANT_ID);
        let node_id = "n1".to_string();
        let first = text_msg(MessageRole::User, "hi");
        c.upsert_message(&node_id, first.clone());
        assert_eq!(c.message_nodes.len(), 1);
        // 同节点不同消息 → 新分支并选中
        let second = text_msg(MessageRole::Assistant, "a1");
        c.upsert_message(&node_id, second.clone());
        assert_eq!(c.message_nodes[0].messages.len(), 2);
        assert_eq!(c.message_nodes[0].select_index, 1);
        // 原地替换不改选中
        c.upsert_message(
            &node_id,
            UIMessage {
                parts: vec![UIMessagePart::text("a2")],
                ..second.clone()
            },
        );
        assert_eq!(c.message_nodes[0].select_index, 1);
        assert_eq!(c.current_messages()[0].to_text(), "a2");
        // 首条消息不受影响
        assert_eq!(c.message_nodes[0].messages[0].to_text(), "hi");
    }

    #[test]
    fn delete_message_collapse() {
        let mut c = Conversation::new("c1", DEFAULT_ASSISTANT_ID);
        let user = text_msg(MessageRole::User, "hi");
        let user_id = user.id.clone();
        c.upsert_message("n1", user);
        c.upsert_message("n2", text_msg(MessageRole::Assistant, "yo"));
        assert!(c.delete_message(&user_id));
        // 节点里没别的分支 → 整个节点删掉，后面的节点前移
        assert_eq!(c.message_nodes.len(), 1);
        assert_eq!(c.message_nodes[0].role(), MessageRole::Assistant);
        assert!(!c.delete_message("missing"));
    }

    #[test]
    fn delete_message_keeps_other_branch() {
        let mut c = Conversation::new("c1", DEFAULT_ASSISTANT_ID);
        let a1 = text_msg(MessageRole::Assistant, "a1");
        let a2 = text_msg(MessageRole::Assistant, "a2");
        let (id1, id2) = (a1.id.clone(), a2.id.clone());
        c.upsert_message("n1", a1);
        c.upsert_message("n1", a2);
        c.select_branch("n1", 0);
        // 删除选中的 a1：留下 a2，选中收拢到合法下标
        assert!(c.delete_message(&id1));
        assert_eq!(c.message_nodes[0].messages.len(), 1);
        assert_eq!(c.message_nodes[0].messages[0].id, id2);
        assert_eq!(c.message_nodes[0].select_index, 0);
    }

    #[test]
    fn edit_message_new_branch_keeps_model() {
        let mut c = Conversation::new("c1", DEFAULT_ASSISTANT_ID);
        let original = UIMessage::builder(MessageRole::Assistant)
            .part(UIMessagePart::text("answer"))
            .model_id_opt(Some("model-1".into()))
            .build();
        let id = original.id.clone();
        c.upsert_message("n1", original);
        c.edit_message(&id, vec![UIMessagePart::text("edited")]);
        let node = &c.message_nodes[0];
        assert_eq!(node.messages.len(), 2);
        assert_eq!(node.select_index, 1);
        assert_eq!(node.messages[1].model_id.as_deref(), Some("model-1"));
        assert_eq!(node.messages[1].id != id, true);
    }

    #[test]
    fn tool_approval_requires_pending_on_current() {
        let mut c = Conversation::new("c1", DEFAULT_ASSISTANT_ID);
        let mut tool = UIMessagePart::Tool {
            tool_call_id: "t1".into(),
            tool_name: "f".into(),
            input: "{}".into(),
            output: vec![],
            approval_state: ToolApprovalState::Pending,
            metadata: None,
            started_at: None,
            finished_at: None,
        };
        c.upsert_message(
            "n1",
            UIMessage::builder(MessageRole::Assistant)
                .part(tool.clone())
                .build(),
        );
        assert!(c.is_awaiting_tool_approval());
        assert!(c.with_tool_approval(
            "t1",
            ToolApprovalState::Denied {
                reason: "no".into()
            }
        ));
        assert!(!c.is_awaiting_tool_approval());
        // 再点一次：已经没有 Pending → false
        assert!(!c.with_tool_approval("t1", ToolApprovalState::Approved));
        // Denied 的工具执行出取消结果之外还有 denied 输出，这里验证 cancel 兜底
        if let UIMessagePart::Tool { approval_state, .. } = &mut tool {
            *approval_state = ToolApprovalState::Pending;
        }
        c.upsert_message(
            "n1",
            UIMessage {
                parts: vec![tool],
                ..c.current_messages()[0].clone()
            },
        );
        assert!(c.cancel_interrupted_tools());
        let messages = c.current_messages();
        let tools = messages[0].get_tools();
        assert_eq!(tools.len(), 1);
        let UIMessagePart::Tool { output, .. } = tools[0] else {
            panic!("expected tool")
        };
        assert!(matches!(output[0], UIMessagePart::Text { .. }));
    }

    #[test]
    fn without_unresumable_drops_message_with_auto_pending_tool() {
        // Auto 且没执行过又没审批的调用：canResumeExecution=false（无工具定义场景），当前分支消息要被去掉
        let mut c = Conversation::new("c1", DEFAULT_ASSISTANT_ID);
        c.upsert_message("n1", text_msg(MessageRole::User, "hi"));
        let tool = UIMessagePart::Tool {
            tool_call_id: "t1".into(),
            tool_name: "f".into(),
            input: "{}".into(),
            output: vec![],
            approval_state: ToolApprovalState::Pending,
            metadata: None,
            started_at: None,
            finished_at: None,
        };
        c.upsert_message(
            "n2",
            UIMessage::builder(MessageRole::Assistant)
                .part(tool)
                .build(),
        );
        c.without_unresumable_tool_calls(2);
        // Pending 不在可恢复集合里 → n2 的当前消息被删；n2 没有其他消息 → 节点删掉
        assert_eq!(c.message_nodes.len(), 1);
    }

    #[test]
    fn fork_title_sequence() {
        assert_eq!(fork_conversation_title("hello", &[]), "hello(1)");
        assert_eq!(
            fork_conversation_title("hello", &["hello(1)".into()]),
            "hello(2)"
        );
        // 源标题带 (N) 后缀 → 递增而不是叠加
        assert_eq!(fork_conversation_title("hello(1)", &[]), "hello(2)");
        assert_eq!(
            fork_conversation_title("你好(3)", &["你好(4)".into()]),
            "你好(5)"
        );
    }

    #[test]
    fn fork_copies_upto_node_with_new_ids() {
        let mut c = Conversation::new("c1", DEFAULT_ASSISTANT_ID);
        let user = text_msg(MessageRole::User, "hi");
        let uid = user.id.clone();
        c.upsert_message("n1", user);
        c.upsert_message("n2", text_msg(MessageRole::Assistant, "yo"));
        let fork = c.fork(&uid, &[]).unwrap();
        assert_ne!(fork.id, c.id);
        assert_eq!(fork.message_nodes.len(), 1);
        assert_ne!(fork.message_nodes[0].id, "n1");
        assert_eq!(fork.title, "(1)");
        assert!(c.fork("missing", &[]).is_none());
    }

    #[test]
    fn config_blob_roundtrip_and_legacy_shape() {
        let mut c = Conversation::new("c1", DEFAULT_ASSISTANT_ID);
        c.chat_suggestions = vec!["a".into(), "b".into()];
        c.custom_system_prompt = Some("sys".into());
        c.mode_injection_ids = vec!["m1".into()];
        c.lorebook_ids = vec!["l1".into()];
        c.workspace_cwd = Some("/tmp".into());
        c.config = Some(serde_json::json!({"chatModelId": "x", "reasoningLevel": "auto"}));
        let row = c.to_row();
        let back = Conversation::from_db(row, vec![]).unwrap();
        assert_eq!(back.chat_suggestions, c.chat_suggestions);
        assert_eq!(back.custom_system_prompt.as_deref(), Some("sys"));
        assert_eq!(back.config, c.config);

        // 老形状：整包就是 ConversationConfig
        let legacy = parse_config_blob(
            r#"{"chatModelId":"m","reasoningLevel":"off","enableWebSearch":false,"builtInSearch":false,"mcpServers":[],"workspaceId":null,"enabledSkills":[]}"#,
        );
        assert_eq!(legacy.mode_injection_ids, Vec::<String>::new());
        assert!(legacy.config.is_some());
        // 空串/{} 都安全
        assert_eq!(parse_config_blob(""), ConversationExtra::default());
        assert_eq!(parse_config_blob("{}"), ConversationExtra::default());
    }

    #[test]
    fn update_current_messages_appends_preset() {
        let mut c = Conversation::new("c1", DEFAULT_ASSISTANT_ID);
        let presets = vec![
            text_msg(MessageRole::User, "p1"),
            text_msg(MessageRole::Assistant, "p2"),
        ];
        c.update_current_messages(&presets);
        assert_eq!(c.current_messages().len(), 2);
        assert_eq!(c.current_messages()[1].to_text(), "p2");
        assert_eq!(c.message_nodes[0].select_index, 0);
    }
}
