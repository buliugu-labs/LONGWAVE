//! Provider 抽象层的数据类型（`me.rerere.ai.provider` 的 M4 子集）。
//!
//! lw-ai 不依赖 lw-core：settings 树里的 provider/model 由 lw-core 读出后
//! 组装成这些类型再交过来。
use std::sync::OnceLock;

use serde::Serialize;
use serde_json::Value;

use crate::ui::annotation::UIMessageAnnotation;
use crate::ui::part::UIMessagePart;

#[derive(Debug, thiserror::Error)]
pub enum ProviderError {
    /// Kotlin HttpException：上游返回体里解析出的错误详情
    #[error("{message}")]
    Http {
        message: String,
        status: Option<u16>,
    },
    #[error("HTTP {status}: {body}")]
    RequestFailed { status: u16, body: String },
    #[error("transport error: {0}")]
    Transport(String),
    #[error("invalid response: {0}")]
    InvalidResponse(String),
}

impl ProviderError {
    pub fn http(message: impl Into<String>) -> Self {
        Self::Http {
            message: message.into(),
            status: None,
        }
    }
}

/// `ReasoningLevel`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReasoningLevel {
    Off,
    #[default]
    Auto,
    Low,
    Medium,
    High,
    #[serde(rename = "xhigh")]
    XHigh,
    Max,
}

use serde::Deserialize;

impl ReasoningLevel {
    pub fn budget_tokens(&self) -> i32 {
        match self {
            Self::Off => 0,
            Self::Auto => -1,
            Self::Low => 1_000,
            Self::Medium => 2_000,
            Self::High => 8_000,
            Self::XHigh => 16_000,
            Self::Max => 32_000,
        }
    }

    pub fn effort(&self) -> &'static str {
        match self {
            Self::Off => "none",
            Self::Auto => "auto",
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::XHigh => "xhigh",
            Self::Max => "max",
        }
    }

    pub fn is_enabled(&self) -> bool {
        *self != Self::Off
    }

    /// `fromBudgetTokens`：按预算就近归档
    pub fn from_budget_tokens(budget: Option<i32>) -> Self {
        let target = budget.unwrap_or(Self::Auto.budget_tokens());
        [
            Self::Off,
            Self::Auto,
            Self::Low,
            Self::Medium,
            Self::High,
            Self::XHigh,
            Self::Max,
        ]
        .into_iter()
        .min_by_key(|l| (l.budget_tokens() - target).abs())
        .unwrap_or(Self::Auto)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Modality {
    Text,
    Image,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelAbility {
    Tool,
    Reasoning,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomHeader {
    pub name: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CustomBody {
    pub key: String,
    pub value: Value,
}

/// `Model` 的 M4 最小集（发请求只用到这些）
#[derive(Debug, Clone)]
pub struct ModelInfo {
    pub id: String,
    pub model_id: String,
    pub display_name: String,
    pub input_modalities: Vec<Modality>,
    pub output_modalities: Vec<Modality>,
    pub abilities: Vec<ModelAbility>,
}

impl Default for ModelInfo {
    fn default() -> Self {
        Self {
            id: String::new(),
            model_id: String::new(),
            display_name: String::new(),
            input_modalities: vec![Modality::Text],
            output_modalities: vec![Modality::Text],
            abilities: Vec::new(),
        }
    }
}

impl ModelInfo {
    pub fn has_ability(&self, a: ModelAbility) -> bool {
        self.abilities.contains(&a)
    }

    pub fn supports_image_input(&self) -> bool {
        self.input_modalities.contains(&Modality::Image)
    }

    pub fn supports_image_output(&self) -> bool {
        self.output_modalities.contains(&Modality::Image)
    }
}

/// `Tool`：暴露给模型的工具（M4 不注册任何真实实现，只保留请求结构）
#[derive(Debug, Clone)]
pub struct AiTool {
    pub name: String,
    pub description: String,
    /// JSON Schema；None → {"type":"object","properties":{}}
    pub parameters: Option<Value>,
}

/// `ProviderSetting.OpenAI` 的只读视图
#[derive(Debug, Clone)]
pub struct OpenAiConfig {
    pub id: String,
    pub api_key: String,
    pub base_url: String,
    pub chat_completions_path: String,
    pub include_history_reasoning: bool,
    pub custom_headers: Vec<CustomHeader>,
}

impl Default for OpenAiConfig {
    fn default() -> Self {
        Self {
            id: String::new(),
            api_key: String::new(),
            base_url: String::new(),
            chat_completions_path: "/chat/completions".into(),
            include_history_reasoning: true,
            custom_headers: Vec::new(),
        }
    }
}

impl OpenAiConfig {
    pub fn chat_completions_url(&self) -> String {
        let path = self.chat_completions_path.trim_start();
        if path.is_empty() {
            return self.base_url.clone();
        }
        let base = self.base_url.trim_end_matches('/');
        if path.starts_with('/') {
            format!("{base}{path}")
        } else {
            format!("{base}/{path}")
        }
    }
}

/// `TextGenerationParams` 的 M4 最小集
#[derive(Debug, Clone)]
pub struct GenerationParams {
    pub model: ModelInfo,
    pub temperature: Option<f32>,
    pub top_p: Option<f32>,
    pub max_tokens: Option<i32>,
    pub tools: Vec<AiTool>,
    pub reasoning_level: ReasoningLevel,
    pub custom_headers: Vec<CustomHeader>,
    pub custom_body: Vec<CustomBody>,
    pub session_id: Option<String>,
    /// #29：消息所属会话 id（station ChatRequest 可选字段，脱管 job 头行落库用；
    /// 非电台 provider 忽略）
    pub conversation_id: Option<String>,
    /// #29：助手消息 id 占位（同上，终端先落库占位消息再发送时带上）
    pub message_id: Option<String>,
}

impl GenerationParams {
    pub fn new(model: ModelInfo) -> Self {
        static SID: OnceLock<std::sync::Mutex<u32>> = OnceLock::new();
        let _ = SID.get_or_init(|| std::sync::Mutex::new(0));
        Self {
            model,
            temperature: None,
            top_p: None,
            max_tokens: None,
            tools: Vec::new(),
            reasoning_level: ReasoningLevel::Auto,
            custom_headers: Vec::new(),
            custom_body: Vec::new(),
            session_id: Some(uuid::Uuid::new_v4().to_string()),
            conversation_id: None,
            message_id: None,
        }
    }
}

/// 非流式结果（`TextGenerationResult`）
#[derive(Debug, Clone)]
pub struct TextGenerationResult {
    pub id: String,
    pub model: String,
    pub message: UIMessageParts,
    pub finish_reason: String,
    pub usage: Option<crate::ui::TokenUsage>,
}

/// 非流式消息只取 parts+annotations（id/时间戳在调用方落位）
#[derive(Debug, Clone)]
pub struct UIMessageParts {
    pub role: crate::ui::MessageRole,
    pub parts: Vec<UIMessagePart>,
    pub annotations: Vec<UIMessageAnnotation>,
}
