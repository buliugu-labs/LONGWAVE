//! OpenAI Chat Completions 兼容 provider —— `ChatCompletionsAPI.kt` 的移植。
pub mod client;
pub mod decoder;
pub mod error;
pub mod request;

pub use client::OpenAiChatClient;
