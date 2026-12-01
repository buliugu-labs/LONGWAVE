//! lw-ai：AI 引擎（M4）。`me.rerere.ai` 的 Rust 移植——
//! UIMessage 数据模型、OpenAI 兼容流式解码、StreamChunkHandler、AgentLoop。
//!
//! 设计约束（见 RUST_MIGRATION_PLAN.md）：
//! - 本 crate 是纯库，不依赖 axum（SSE 广播由 lw-server 桥接）；
//! - UIMessage 序列化形状必须与 kotlinx 输出逐字段一致（web-ui 不改）；
//! - MCP 工具整块砍掉，内置工具只留 search/url_context/image_generation。

pub mod agent;
pub mod provider;
pub mod ui;
