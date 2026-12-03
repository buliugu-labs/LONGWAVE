//! UIMessage 数据模型 —— `me.rerere.ai.ui` 的移植。

pub mod annotation;
pub mod chunk;
pub mod handler;
pub mod message;
pub mod part;
pub mod time;
pub mod usage;

pub use annotation::UIMessageAnnotation;
pub use chunk::StreamChunk;
pub use handler::StreamChunkHandler;
pub use message::{
    finish_pending_tools, finish_reasoning, is_empty_input_message, limit_context, MessageRole,
    ModelSnapshot, UIMessage, UIMessageBuilder,
};
pub use part::{ReasoningType, ServerToolStatus, ToolApprovalState, UIMessagePart};
pub use usage::TokenUsage;
