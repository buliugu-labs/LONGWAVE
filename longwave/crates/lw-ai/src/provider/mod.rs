//! Provider 适配层 —— `me.rerere.ai.provider` 的移植。
pub mod openai;
pub mod registry;
pub mod station;
pub mod types;

pub use types::{
    AiTool, CustomBody, CustomHeader, GenerationParams, Modality, ModelAbility, ModelInfo,
    OpenAiConfig, ProviderError, ReasoningLevel, TextGenerationResult, UIMessageParts,
};
