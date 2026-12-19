//! `me.rerere.ai.ui.StreamChunk`：Provider 无关的流事件。
//! Provider 负责把各家 wire protocol 翻译成这些事件，StreamChunkHandler 负责合并。
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::ui::annotation::UIMessageAnnotation;
use crate::ui::part::{ReasoningType, ServerToolStatus};
use crate::ui::usage::TokenUsage;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum StreamChunk {
    /// 电台脱管流首帧回带 chat job id（#29 契约：不带 seq，chunk seq 从 1 起与 log 对齐）。
    /// 终端捕获后落消息 metadata，供后续 resume / cancel。旧终端 decode_envelope
    /// 对未知 type 按契约 Skip，向前兼容。
    #[serde(rename_all = "camelCase")]
    Meta {
        job_id: String,
    },
    #[serde(rename_all = "camelCase")]
    TextStart {
        id: String,
        metadata: Option<Value>,
    },
    #[serde(rename_all = "camelCase")]
    TextDelta {
        id: String,
        text: String,
        metadata: Option<Value>,
    },
    TextEnd {
        id: String,
    },

    #[serde(rename_all = "camelCase")]
    ReasoningStart {
        id: String,
        metadata: Option<Value>,
        #[serde(default)]
        reasoning_type: ReasoningType,
    },
    #[serde(rename_all = "camelCase")]
    ReasoningDelta {
        id: String,
        text: String,
        metadata: Option<Value>,
        #[serde(default)]
        reasoning_type: ReasoningType,
    },
    #[serde(rename_all = "camelCase")]
    ReasoningEnd {
        id: String,
        metadata: Option<Value>,
    },

    #[serde(rename_all = "camelCase")]
    ToolCallStart {
        id: String,
        #[serde(default)]
        tool_name: String,
        metadata: Option<Value>,
    },
    #[serde(rename_all = "camelCase")]
    ToolCallDelta {
        id: String,
        #[serde(default)]
        tool_name_delta: String,
        #[serde(default)]
        input_delta: String,
        metadata: Option<Value>,
    },
    ToolCallEnd {
        id: String,
    },
    /// Provider 已在服务端执行完毕的工具结果，客户端不得再执行
    #[serde(rename_all = "camelCase")]
    ToolCallOutput {
        id: String,
        output: String,
    },

    #[serde(rename_all = "camelCase")]
    ServerToolStart {
        id: String,
        tool_name: String,
        #[serde(default)]
        input: Option<Value>,
        metadata: Option<Value>,
    },
    #[serde(rename_all = "camelCase")]
    ServerToolInputDelta {
        id: String,
        input_delta: String,
        metadata: Option<Value>,
    },
    ServerToolInputEnd {
        id: String,
    },
    #[serde(rename_all = "camelCase")]
    ServerToolEnd {
        id: String,
        #[serde(default)]
        input: Option<Value>,
        #[serde(default)]
        output: Option<Value>,
        status: ServerToolStatus,
        metadata: Option<Value>,
    },

    #[serde(rename_all = "camelCase")]
    ImageStart {
        id: String,
        #[serde(default = "default_image_mime")]
        mime_type: String,
        metadata: Option<Value>,
    },
    #[serde(rename_all = "camelCase")]
    ImageDelta {
        id: String,
        data: String,
        metadata: Option<Value>,
    },
    /// 同一 id 的完整可渲染图片快照，替换此前收到的增量数据
    #[serde(rename_all = "camelCase")]
    ImageSnapshot {
        id: String,
        data: String,
        metadata: Option<Value>,
    },
    ImageEnd {
        id: String,
    },

    Annotations {
        annotations: Vec<UIMessageAnnotation>,
    },
    Usage {
        usage: TokenUsage,
    },
    #[serde(rename_all = "camelCase")]
    Finish {
        finish_reason: Option<String>,
        response_id: Option<String>,
        model: Option<String>,
    },
}

fn default_image_mime() -> String {
    "image/png".to_string()
}
