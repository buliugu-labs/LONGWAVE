//! `me.rerere.ai.ui.UIMessagePart` 的 Rust 对应。
//!
//! serde 形态逐字节对齐 kotlinx 落盘格式（fixture 探针钉死）：
//! - sealed class → internally tagged enum（tag = `"type"`，tag 在前、字段按声明序）；
//! - sealed `data object` → unit variant，kotlinx 输出 `{"type":"auto"}`，serde 一致；
//! - `metadata: JsonObject?` 恒输出（explicitNulls），None → `null`，不能用 skip。
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::ui::time;

/// `ToolApprovalState`：sealed，Auto/Pending/Approved 为 object，Denied/Answered 带载荷。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ToolApprovalState {
    Auto,
    Pending,
    Approved,
    Denied {
        #[serde(default)]
        reason: String,
    },
    Answered {
        answer: String,
    },
}

impl ToolApprovalState {
    /// `canResumeToolExecution()`
    pub fn can_resume_tool_execution(&self) -> bool {
        matches!(
            self,
            Self::Approved | Self::Denied { .. } | Self::Answered { .. }
        )
    }
}

/// `ServerToolStatus`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServerToolStatus {
    InProgress,
    Completed,
    Failed,
}

/// `ReasoningType`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ReasoningType {
    #[default]
    ReasoningText,
    SummaryText,
}

/// `UIMessagePart`：消息内容块。JSON tag 用 `@SerialName` 的 snake_case 形态；
/// 字段用 variant 级 rename_all 转回 kotlinx 的 camelCase（枚举级 rename_all 会误染字段）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum UIMessagePart {
    #[serde(rename_all = "camelCase")]
    Text {
        text: String,
        #[serde(default)]
        metadata: Option<Value>,
    },
    #[serde(rename_all = "camelCase")]
    Image {
        url: String,
        #[serde(default)]
        metadata: Option<Value>,
    },
    #[serde(rename_all = "camelCase")]
    Video {
        url: String,
        #[serde(default)]
        metadata: Option<Value>,
    },
    #[serde(rename_all = "camelCase")]
    Audio {
        url: String,
        #[serde(default)]
        metadata: Option<Value>,
    },
    #[serde(rename_all = "camelCase")]
    Document {
        url: String,
        file_name: String,
        #[serde(default = "default_mime")]
        mime: String,
        #[serde(default)]
        metadata: Option<Value>,
    },
    #[serde(rename_all = "camelCase")]
    Reasoning {
        reasoning: String,
        /// kotlinx Instant 字符串（带 Z），raw 透传
        created_at: String,
        /// 默认 Clock.now()；被中断的流为 null（本 fixture 实测 reasoning 恒非空）
        finished_at: Option<String>,
        #[serde(default)]
        metadata: Option<Value>,
        #[serde(default)]
        reasoning_type: ReasoningType,
    },
    /// 已废弃的旧 part，仅保证旧库可读
    #[deprecated(note = "legacy")]
    Search {
        #[serde(default)]
        metadata: Option<Value>,
    },
    /// 已废弃的旧 part，仅保证旧库可读
    #[deprecated(note = "legacy")]
    #[serde(rename_all = "camelCase")]
    ToolCall {
        tool_call_id: String,
        tool_name: String,
        arguments: String,
        #[serde(default)]
        approval_state: ToolApprovalState,
        #[serde(default)]
        metadata: Option<Value>,
    },
    /// 已废弃的旧 part，仅保证旧库可读
    #[deprecated(note = "legacy")]
    #[serde(rename_all = "camelCase")]
    ToolResult {
        tool_call_id: String,
        tool_name: String,
        content: Value,
        arguments: Value,
        #[serde(default)]
        metadata: Option<Value>,
    },
    #[serde(rename_all = "camelCase")]
    ServerTool {
        tool_call_id: String,
        tool_name: String,
        #[serde(default)]
        input: Option<Value>,
        #[serde(default)]
        output: Option<Value>,
        status: ServerToolStatus,
        #[serde(default)]
        metadata: Option<Value>,
    },
    #[serde(rename_all = "camelCase")]
    Tool {
        tool_call_id: String,
        tool_name: String,
        input: String,
        #[serde(default)]
        output: Vec<UIMessagePart>,
        #[serde(default)]
        approval_state: ToolApprovalState,
        #[serde(default)]
        metadata: Option<Value>,
        /// 本地执行起止（kotlinx Instant，带 Z）
        started_at: Option<String>,
        finished_at: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    Notice {
        title: String,
        text: String,
        #[serde(default)]
        metadata: Option<Value>,
    },
}

fn default_mime() -> String {
    "text/*".to_string()
}

impl Default for ToolApprovalState {
    fn default() -> Self {
        Self::Auto
    }
}

impl UIMessagePart {
    pub fn metadata(&self) -> Option<&Value> {
        match self {
            Self::Text { metadata, .. }
            | Self::Image { metadata, .. }
            | Self::Video { metadata, .. }
            | Self::Audio { metadata, .. }
            | Self::Document { metadata, .. }
            | Self::Reasoning { metadata, .. }
            | Self::ServerTool { metadata, .. }
            | Self::Tool { metadata, .. }
            | Self::Notice { metadata, .. } => metadata.as_ref(),
            #[allow(deprecated)]
            Self::Search { .. } => None,
            #[allow(deprecated)]
            Self::ToolCall { metadata, .. } | Self::ToolResult { metadata, .. } => {
                metadata.as_ref()
            }
        }
    }

    pub fn text(text: impl Into<String>) -> Self {
        Self::Text {
            text: text.into(),
            metadata: None,
        }
    }

    /// `Notice` part
    pub fn notice(title: impl Into<String>, text: impl Into<String>) -> Self {
        Self::Notice {
            title: title.into(),
            text: text.into(),
            metadata: None,
        }
    }

    /// `Tool.inputAsJson()`：input 空白按 `{}`；解析失败回 `{}`
    pub fn input_as_json(&self) -> Value {
        match self {
            Self::Tool { input, .. } => {
                let src = if input.trim().is_empty() {
                    "{}"
                } else {
                    input.as_str()
                };
                serde_json::from_str(src).unwrap_or_else(|_| Value::Object(Default::default()))
            }
            _ => Value::Object(Default::default()),
        }
    }

    pub fn tool_name(&self) -> Option<&str> {
        match self {
            Self::Tool { tool_name, .. } => Some(tool_name),
            _ => None,
        }
    }

    pub fn tool_call_id(&self) -> Option<&str> {
        match self {
            Self::Tool { tool_call_id, .. } => Some(tool_call_id),
            _ => None,
        }
    }

    pub fn approval_state(&self) -> Option<&ToolApprovalState> {
        match self {
            Self::Tool { approval_state, .. } => Some(approval_state),
            _ => None,
        }
    }

    /// `(Tool && isExecuted) || Notice` —— AgentLoop isModelsTurn
    pub fn is_models_turn(&self) -> bool {
        matches!(self, Self::Tool { output, .. } if !output.is_empty())
            || matches!(self, Self::Notice { .. })
    }

    /// `Tool.isExecuted`：有输出即视为已执行
    pub fn is_executed(&self) -> bool {
        matches!(self, Self::Tool { output, .. } if !output.is_empty())
    }

    pub fn is_tool(&self) -> bool {
        matches!(self, Self::Tool { .. })
    }

    /// `Tool.isPending`
    pub fn is_pending(&self) -> bool {
        matches!(self, Self::Tool { output, approval_state, .. } if output.is_empty() && *approval_state == ToolApprovalState::Pending)
    }

    /// `Tool.canResumeExecution`
    pub fn can_resume_execution(&self) -> bool {
        matches!(self, Self::Tool { output, approval_state, .. } if output.is_empty() && approval_state.can_resume_tool_execution())
    }

    /// `Tool.merge(other)`：流式增量拼接。id 以 self 为准，name/input/output 拼接，
    /// metadata other 覆盖，approvalState 保留 self，started/finishedAt 保留 self。
    #[allow(deprecated)]
    pub fn merge_tool(&self, other: &UIMessagePart) -> Option<UIMessagePart> {
        match (self, other) {
            (
                Self::Tool {
                    tool_call_id,
                    tool_name,
                    input,
                    output,
                    approval_state,
                    metadata,
                    started_at,
                    finished_at,
                },
                Self::Tool {
                    tool_name: on,
                    input: oi,
                    output: oo,
                    metadata: om,
                    ..
                },
            ) => Some(Self::Tool {
                tool_call_id: tool_call_id.clone(),
                tool_name: format!("{tool_name}{on}"),
                input: format!("{input}{oi}"),
                output: {
                    let mut v = output.clone();
                    v.extend(oo.iter().cloned());
                    v
                },
                approval_state: approval_state.clone(),
                metadata: om.clone().or_else(|| metadata.clone()),
                started_at: started_at.clone(),
                finished_at: finished_at.clone(),
            }),
            (
                Self::ToolCall {
                    tool_call_id,
                    tool_name,
                    arguments,
                    approval_state,
                    metadata,
                },
                Self::ToolCall {
                    tool_name: on,
                    arguments: oa,
                    metadata: om,
                    ..
                },
            ) => Some(Self::ToolCall {
                tool_call_id: tool_call_id.clone(),
                tool_name: format!("{tool_name}{on}"),
                arguments: format!("{arguments}{oa}"),
                approval_state: approval_state.clone(),
                metadata: om.clone().or_else(|| metadata.clone()),
            }),
            _ => None,
        }
    }

    /// 生成中的 reasoning 起点（createdAt=now, finishedAt=null）
    pub fn open_reasoning(reasoning: impl Into<String>) -> Self {
        Self::Reasoning {
            reasoning: reasoning.into(),
            created_at: time::kotlinx_instant_now(),
            finished_at: None,
            metadata: None,
            reasoning_type: ReasoningType::ReasoningText,
        }
    }

    pub fn empty_metadata() -> Option<Value> {
        Some(Value::Object(Map::new()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_approval_auto_shape() {
        // fixture 实测：{"type":"auto"}
        let v = serde_json::to_string(&ToolApprovalState::Auto).unwrap();
        assert_eq!(v, r#"{"type":"auto"}"#);
        let v = serde_json::to_string(&ToolApprovalState::Denied {
            reason: "no".into(),
        })
        .unwrap();
        assert_eq!(v, r#"{"type":"denied","reason":"no"}"#);
        let d: ToolApprovalState = serde_json::from_str(r#"{"type":"auto"}"#).unwrap();
        assert_eq!(d, ToolApprovalState::Auto);
    }

    #[test]
    fn text_part_shape() {
        // fixture 实测：{"type":"text","text":"test","metadata":null}
        let p = UIMessagePart::Text {
            text: "test".into(),
            metadata: None,
        };
        assert_eq!(
            serde_json::to_string(&p).unwrap(),
            r#"{"type":"text","text":"test","metadata":null}"#
        );
    }

    #[test]
    fn reasoning_part_field_order() {
        // fixture 实测声明序：reasoning,createdAt,finishedAt,metadata,reasoningType
        let p = UIMessagePart::Reasoning {
            reasoning: "r".into(),
            created_at: "2026-11-18T12:03:49.017509Z".into(),
            finished_at: Some("2026-11-18T12:03:50.967549Z".into()),
            metadata: None,
            reasoning_type: ReasoningType::ReasoningText,
        };
        assert_eq!(
            serde_json::to_string(&p).unwrap(),
            r#"{"type":"reasoning","reasoning":"r","createdAt":"2026-11-18T12:03:49.017509Z","finishedAt":"2026-11-18T12:03:50.967549Z","metadata":null,"reasoningType":"reasoning_text"}"#
        );
    }

    #[test]
    fn tool_part_field_order() {
        // fixture 实测声明序：toolCallId,toolName,input,output,approvalState,metadata,startedAt,finishedAt
        let p = UIMessagePart::Tool {
            tool_call_id: "abc".into(),
            tool_name: "search_web".into(),
            input: "{}".into(),
            output: vec![],
            approval_state: ToolApprovalState::Auto,
            metadata: None,
            started_at: Some("2026-11-18T12:32:21.910772Z".into()),
            finished_at: None,
        };
        assert_eq!(
            serde_json::to_string(&p).unwrap(),
            r#"{"type":"tool","toolCallId":"abc","toolName":"search_web","input":"{}","output":[],"approvalState":{"type":"auto"},"metadata":null,"startedAt":"2026-11-18T12:32:21.910772Z","finishedAt":null}"#
        );
    }
}
