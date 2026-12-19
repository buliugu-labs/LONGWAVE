//! `ChatRequestFactory.kt` / `BackgroundRequests.kt` / `ConversationMetaGenerator.kt` /
//! `PlaceholderTransformer.kt` 的移植（M4 beta）。
//!
//! beta 差异（对照 RUST_MIGRATION_PLAN.md 的裁剪表）：
//! - memory / TemplateTransformer / OCR / document / PromptInjection / TimeReminder 不建模；
//! - ToolRegistry 不注册真实工具 → tools 恒空，工具 prompt 拼接与 builtInSearch 注入保留判定但恒不生效；
//! - placeholder 的 locale/timezone/system_version/device_info 是环境近似值
//!   （Kotlin 用 JVM Locale/TimeZone/os.name，Rust 用 chrono::Local + std::env::consts）。
//!
//! settings 是 raw JSON 树（与 web-ui 契约同构），这里的视图结构只取请求组装要用的字段。

use std::sync::OnceLock;

use anyhow::{anyhow, Result};
use chrono::Datelike;
use lw_ai::agent::retry::RetryPolicy;
use lw_ai::agent::{expand_notices, AiProvider};
use lw_ai::provider::types::{
    CustomBody, CustomHeader, GenerationParams, Modality, ModelAbility, ModelInfo, OpenAiConfig,
    ReasoningLevel,
};
use lw_ai::ui::part::UIMessagePart;
use lw_ai::ui::{limit_context, MessageRole, UIMessage};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::conversation::Conversation;

// ---------------------------------------------------------------------------
// settings Value 树的小工具
// ---------------------------------------------------------------------------

fn str_field<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key)?.as_str()
}

fn bool_field(v: &Value, key: &str, default: bool) -> bool {
    v.get(key).and_then(|x| x.as_bool()).unwrap_or(default)
}

fn parse_custom_headers(v: Option<&Value>) -> Vec<CustomHeader> {
    v.and_then(|x| x.as_array())
        .into_iter()
        .flatten()
        .filter_map(|h| {
            Some(CustomHeader {
                name: h.get("name")?.as_str()?.to_string(),
                value: h.get("value")?.as_str()?.to_string(),
            })
        })
        .collect()
}

fn parse_custom_bodies(v: Option<&Value>) -> Vec<CustomBody> {
    v.and_then(|x| x.as_array())
        .into_iter()
        .flatten()
        .filter_map(|b| {
            Some(CustomBody {
                key: b.get("key")?.as_str()?.to_string(),
                value: b.get("value")?.clone(),
            })
        })
        .collect()
}

// ---------------------------------------------------------------------------
// 模型/提供商解析（SettingsExt.kt 的 findModelById / findProvider 语义）
// ---------------------------------------------------------------------------

pub struct ResolvedModel<'a> {
    pub model: &'a Value,
    pub provider: &'a Value,
}

/// `List<ProviderSetting>.findModelById(uuid)`：全提供商的模型列表按 id 找，命中时连提供商一起返回
pub fn find_model<'a>(settings: &'a Value, id: Option<&str>) -> Option<ResolvedModel<'a>> {
    let id = id?;
    let providers = settings.get("providers")?.as_array()?;
    for provider in providers {
        for model in provider
            .get("models")
            .and_then(|m| m.as_array())
            .into_iter()
            .flatten()
        {
            if str_field(model, "id") == Some(id) {
                return Some(ResolvedModel { model, provider });
            }
        }
    }
    None
}

/// `Model.findProvider(providers, checkOverwrite = true)`：
/// 模型带 providerOverwrite 时用覆盖配置（不带模型列表）
pub fn effective_provider<'a>(model: &'a Value, provider: &'a Value) -> &'a Value {
    model
        .get("providerOverwrite")
        .filter(|v| !v.is_null())
        .unwrap_or(provider)
}

/// beta 只支持 OpenAI 兼容提供商；其它 type 返回 None 由调用方报错
pub fn openai_config(provider: &Value) -> Option<OpenAiConfig> {
    if str_field(provider, "type")? != "openai" {
        return None;
    }
    Some(OpenAiConfig {
        id: str_field(provider, "id").unwrap_or_default().to_string(),
        api_key: str_field(provider, "apiKey")
            .unwrap_or_default()
            .to_string(),
        base_url: str_field(provider, "baseUrl")
            .unwrap_or_default()
            .to_string(),
        chat_completions_path: str_field(provider, "chatCompletionsPath")
            .unwrap_or("/chat/completions")
            .to_string(),
        include_history_reasoning: bool_field(provider, "includeHistoryReasoning", true),
        custom_headers: parse_custom_headers(provider.get("customHeaders")),
    })
}

/// `Model` → lw-ai 请求层视图（defaults 与 Model.kt 一致）
pub fn model_info(model: &Value) -> ModelInfo {
    let modalities = |key: &str| -> Vec<Modality> {
        let names: Vec<&str> = match model.get(key).and_then(|x| x.as_array()) {
            Some(arr) => arr.iter().filter_map(|m| m.as_str()).collect(),
            None => vec!["TEXT"],
        };
        names
            .into_iter()
            .map(|m| {
                if m == "IMAGE" {
                    Modality::Image
                } else {
                    Modality::Text
                }
            })
            .collect()
    };
    let abilities = model
        .get("abilities")
        .and_then(|x| x.as_array())
        .into_iter()
        .flatten()
        .filter_map(|a| match a.as_str() {
            Some("TOOL") => Some(ModelAbility::Tool),
            Some("REASONING") => Some(ModelAbility::Reasoning),
            _ => None,
        })
        .collect();
    ModelInfo {
        id: str_field(model, "id").unwrap_or_default().to_string(),
        model_id: str_field(model, "modelId").unwrap_or_default().to_string(),
        display_name: str_field(model, "displayName")
            .unwrap_or_default()
            .to_string(),
        input_modalities: modalities("inputModalities"),
        output_modalities: modalities("outputModalities"),
        abilities,
    }
}

/// `BuiltInTools.Search in model.tools`（JSON 里是 ["search", ...]）
fn model_has_builtin_search(model: &Value) -> bool {
    model
        .get("tools")
        .and_then(|x| x.as_array())
        .into_iter()
        .flatten()
        .any(|t| t.as_str() == Some("search"))
}

// ---------------------------------------------------------------------------
// 助手视图（Assistant.kt 的请求相关字段）
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct AssistantView {
    pub id: String,
    pub name: String,
    pub system_prompt: String,
    pub chat_model_id: Option<String>,
    pub temperature: Option<f32>,
    pub top_p: Option<f32>,
    pub max_tokens: Option<i32>,
    pub context_message_limit: usize,
    pub stream_output: bool,
    pub reasoning_level: ReasoningLevel,
    pub custom_headers: Vec<CustomHeader>,
    pub custom_bodies: Vec<CustomBody>,
    pub allow_conversation_system_prompt: bool,
    // bindConfig 快照要带的字段
    pub enable_web_search: bool,
    pub mcp_servers: Vec<String>,
    pub workspace_id: Option<String>,
    pub enabled_skills: Vec<String>,
    pub mode_injection_ids: Vec<String>,
    pub lorebook_ids: Vec<String>,
    // 新会话预置消息 + 用户输入正则替换（ChatService 用）
    pub preset_messages: Vec<lw_ai::ui::UIMessage>,
    pub regexes: Vec<AssistantRegex>,
    /// 助手消息模板（TemplateTransformer 用；Assistant.kt 默认值 "{{ message }}" 恒等）
    pub message_template: String,
    // 记忆（M5-4）：Assistant.kt 默认都关
    pub enable_memory: bool,
    pub use_global_memory: bool,
}

impl AssistantView {
    /// `Assistant.memoryId`：开全局记忆后所有助手共用一份
    pub fn memory_id(&self) -> String {
        if self.use_global_memory {
            crate::memory::GLOBAL_MEMORY_ID.to_string()
        } else {
            self.id.clone()
        }
    }
}

/// `AssistantRegex`（Assistant.kt:71）：作用于用户输入的那部分在 chat 阶段生效
#[derive(Debug, Clone)]
pub struct AssistantRegex {
    pub enabled: bool,
    pub find_regex: String,
    pub replace_string: String,
    pub affecting_scope: Vec<String>,
    pub visual_only: bool,
}

fn string_list(v: Option<&Value>) -> Vec<String> {
    v.and_then(|x| x.as_array())
        .into_iter()
        .flatten()
        .filter_map(|s| s.as_str().map(|s| s.to_string()))
        .collect()
}

fn parse_reasoning(v: Option<&Value>) -> ReasoningLevel {
    v.and_then(|x| serde_json::from_value::<ReasoningLevel>(x.clone()).ok())
        .unwrap_or_default()
}

/// raw assistant Value → 视图（defaults 与 Assistant.kt 一致）
pub fn assistant_view(raw: &Value) -> AssistantView {
    AssistantView {
        id: str_field(raw, "id").unwrap_or_default().to_string(),
        name: str_field(raw, "name").unwrap_or_default().to_string(),
        system_prompt: str_field(raw, "systemPrompt")
            .unwrap_or_default()
            .to_string(),
        chat_model_id: str_field(raw, "chatModelId").map(|s| s.to_string()),
        temperature: raw
            .get("temperature")
            .and_then(|x| x.as_f64())
            .map(|x| x as f32),
        top_p: raw.get("topP").and_then(|x| x.as_f64()).map(|x| x as f32),
        max_tokens: raw
            .get("maxTokens")
            .and_then(|x| x.as_i64())
            .map(|x| x as i32),
        context_message_limit: raw
            .get("contextMessageLimit")
            .and_then(|x| x.as_u64())
            .unwrap_or(0) as usize,
        stream_output: bool_field(raw, "streamOutput", true),
        reasoning_level: parse_reasoning(raw.get("reasoningLevel")),
        custom_headers: parse_custom_headers(raw.get("customHeaders")),
        custom_bodies: parse_custom_bodies(raw.get("customBodies")),
        allow_conversation_system_prompt: bool_field(raw, "allowConversationSystemPrompt", false),
        enable_web_search: bool_field(raw, "enableWebSearch", false),
        mcp_servers: string_list(raw.get("mcpServers")),
        workspace_id: str_field(raw, "workspaceId").map(|s| s.to_string()),
        enabled_skills: string_list(raw.get("enabledSkills")),
        mode_injection_ids: string_list(raw.get("modeInjectionIds")),
        lorebook_ids: string_list(raw.get("lorebookIds")),
        preset_messages: raw
            .get("presetMessages")
            .and_then(|x| serde_json::from_value::<Vec<lw_ai::ui::UIMessage>>(x.clone()).ok())
            .unwrap_or_default(),
        regexes: raw
            .get("regexes")
            .and_then(|x| x.as_array())
            .into_iter()
            .flatten()
            .map(|r| AssistantRegex {
                enabled: bool_field(r, "enabled", true),
                find_regex: str_field(r, "findRegex").unwrap_or_default().to_string(),
                replace_string: str_field(r, "replaceString")
                    .unwrap_or_default()
                    .to_string(),
                affecting_scope: string_list(r.get("affectingScope")),
                visual_only: bool_field(r, "visualOnly", false),
            })
            .collect(),
        message_template: str_field(raw, "messageTemplate")
            .unwrap_or(crate::template::DEFAULT_MESSAGE_TEMPLATE)
            .to_string(),
        enable_memory: bool_field(raw, "enableMemory", false),
        use_global_memory: bool_field(raw, "useGlobalMemory", false),
    }
}

/// `Settings.getStoredAssistantOf(conversation)`：助手被删后回退当前助手（settings.assistantId 优先，再退第一个）
pub fn stored_assistant_raw<'a>(settings: &'a Value, conversation: &Conversation) -> &'a Value {
    let assistants = settings.get("assistants").and_then(|a| a.as_array());
    let by_id = assistants
        .into_iter()
        .flatten()
        .find(|a| str_field(a, "id") == Some(conversation.assistant_id.as_str()));
    by_id
        .or_else(|| {
            let selected = str_field(settings, "assistantId");
            assistants
                .into_iter()
                .flatten()
                .find(|a| str_field(a, "id") == selected)
        })
        .or_else(|| assistants.into_iter().flatten().next())
        .unwrap_or(&Value::Null)
}

// ---------------------------------------------------------------------------
// 会话配置快照（ConversationConfig.kt）
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ConversationConfigView {
    pub chat_model_id: Option<String>,
    #[serde(default)]
    pub reasoning_level: ReasoningLevel,
    /// 会话级网页搜索开关。None = 会话没显式设置过，继承助手全局值
    /// （bind_config 快照不写这个字段，只在用户动过开关时由 config patch 写入）
    #[serde(default)]
    pub enable_web_search: Option<bool>,
    #[serde(default)]
    pub built_in_search: bool,
    #[serde(default)]
    pub mcp_servers: Vec<String>,
    pub workspace_id: Option<String>,
    #[serde(default)]
    pub enabled_skills: Vec<String>,
}

pub fn conversation_config(conversation: &Conversation) -> Option<ConversationConfigView> {
    conversation
        .config
        .as_ref()
        .and_then(|v| serde_json::from_value(v.clone()).ok())
}

/// `Assistant.withConversation(conversation)` 的请求相关部分：
/// chatModelId/reasoningLevel 被会话固定值覆盖，modeInjectionIds/lorebookIds 跟随会话
pub fn get_assistant_view(settings: &Value, conversation: &Conversation) -> AssistantView {
    let mut assistant = assistant_view(stored_assistant_raw(settings, conversation));
    if let Some(config) = conversation_config(conversation) {
        assistant.chat_model_id = config.chat_model_id;
        assistant.reasoning_level = config.reasoning_level;
        // 会话级开关显式设置过才覆盖助手全局值（修 #24/#15：此前漏合并，
        // 会话里开搜索开关写进 config 但 search_web 永远不注册）
        if let Some(v) = config.enable_web_search {
            assistant.enable_web_search = v;
        }
    }
    if !conversation.mode_injection_ids.is_empty() {
        assistant.mode_injection_ids = conversation.mode_injection_ids.clone();
    }
    if !conversation.lorebook_ids.is_empty() {
        assistant.lorebook_ids = conversation.lorebook_ids.clone();
    }
    assistant
}

/// `Settings.getChatModelOf(conversation)`：会话固定的模型被删后退回助手当前模型
pub fn get_chat_model<'a>(
    settings: &'a Value,
    conversation: &Conversation,
) -> Option<ResolvedModel<'a>> {
    let assistant_raw = stored_assistant_raw(settings, conversation);
    let assistant_chat_model =
        str_field(assistant_raw, "chatModelId").or_else(|| str_field(settings, "chatModelId"));
    let assistant_model = find_model(settings, assistant_chat_model);
    let Some(config) = conversation_config(conversation) else {
        return assistant_model;
    };
    find_model(settings, config.chat_model_id.as_deref()).or(assistant_model)
}

/// 原地替换 config blob 里的 chatModelId/builtInSearch（其余 key 不动）
fn with_config_chat_model(raw: &Value, model_id: &str, built_in_search: bool) -> Value {
    let mut config = raw.clone();
    if let Some(obj) = config.as_object_mut() {
        obj.insert("chatModelId".into(), json!(model_id));
        obj.insert("builtInSearch".into(), json!(built_in_search));
    }
    config
}

/// `Conversation.bindConfig(settings)`：落库前把模型固定到会话上；已固定的只在模型换掉/被删时改绑
pub fn bind_config(settings: &Value, conversation: &Conversation) -> Conversation {
    let resolved = get_chat_model(settings, conversation);
    let model_id = resolved
        .as_ref()
        .and_then(|r| str_field(r.model, "id"))
        .map(|s| s.to_string());
    let built_in_search = resolved
        .as_ref()
        .map(|r| model_has_builtin_search(r.model))
        .unwrap_or(false);
    let mut next = conversation.clone();

    if let Some(raw) = &conversation.config {
        match serde_json::from_value::<ConversationConfigView>(raw.clone()) {
            Ok(config) => {
                if let Some(id) = &model_id {
                    if config.chat_model_id.as_deref() != Some(id.as_str()) {
                        next.config = Some(with_config_chat_model(raw, id, built_in_search));
                    }
                }
            }
            // 解析不了的 blob（理论上不该发生）不动它
            Err(_) => {}
        }
        return next;
    }

    // 首次固定：从助手拍快照，chatModelId 用解析出的模型，内置搜索跟模型走
    let assistant = assistant_view(stored_assistant_raw(settings, conversation));
    next.config = Some(json!({
        "chatModelId": model_id,
        "reasoningLevel": assistant.reasoning_level,
        "enableWebSearch": assistant.enable_web_search,
        "builtInSearch": built_in_search,
        "mcpServers": assistant.mcp_servers,
        "workspaceId": assistant.workspace_id,
        "enabledSkills": assistant.enabled_skills,
    }));
    // 旧版本允许会话单独绑定注入，这类会话保留自己的绑定；没有才继承助手
    if next.mode_injection_ids.is_empty() {
        next.mode_injection_ids = assistant.mode_injection_ids.clone();
    }
    if next.lorebook_ids.is_empty() {
        next.lorebook_ids = assistant.lorebook_ids.clone();
    }
    next
}

// ---------------------------------------------------------------------------
// PlaceholderTransformer
// ---------------------------------------------------------------------------

/// 环境类占位值：进程内不变的部分算一次（对应 Kotlin 里 JVM 启动就定死的 os.name 等）
pub struct PlaceholderEnv {
    pub locale: String,
    pub timezone: String,
    pub system_version: String,
    pub device_info: String,
}

pub fn placeholder_env() -> &'static PlaceholderEnv {
    static ENV: OnceLock<PlaceholderEnv> = OnceLock::new();
    ENV.get_or_init(|| PlaceholderEnv {
        locale: std::env::var("LONGWAVE_LOCALE").unwrap_or_else(|_| "en-US".into()),
        timezone: chrono::Local::now().offset().to_string(),
        system_version: format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
        device_info: format!("{} ({})", std::env::consts::OS, std::env::consts::ARCH),
    })
}

/// MEDIUM 格式日期近似（Kotlin 用 JVM locale 相关格式，这里 zh/ja/ko 用短格式，其余英文长格式）
fn medium_date() -> String {
    let today = chrono::Local::now().date_naive();
    let locale = &placeholder_env().locale;
    let year = today.year();
    let month = today.month();
    let day = today.day();
    if locale.starts_with("zh") || locale.starts_with("ja") || locale.starts_with("ko") {
        format!("{year}年{month}月{day}日")
    } else {
        let month_name = match month {
            1 => "January",
            2 => "February",
            3 => "March",
            4 => "April",
            5 => "May",
            6 => "June",
            7 => "July",
            8 => "August",
            9 => "September",
            10 => "October",
            11 => "November",
            _ => "December",
        };
        format!("{month_name} {day}, {year}")
    }
}

/// 大小写不敏感的字符串替换（key 全是 ASCII，按字节比较即可；
/// ASCII needle 不可能匹配进 UTF-8 多字节序列中间，字节级扫描安全）
fn replace_ignore_case(haystack: &str, needle: &str, value: &str) -> String {
    let h = haystack.as_bytes();
    let n = needle.as_bytes();
    if n.is_empty() {
        return haystack.to_string();
    }
    let mut result: Vec<u8> = Vec::with_capacity(h.len());
    let mut i = 0;
    while i < h.len() {
        if i + n.len() <= h.len() && h[i..i + n.len()].eq_ignore_ascii_case(n) {
            result.extend_from_slice(value.as_bytes());
            i += n.len();
        } else {
            result.push(h[i]);
            i += 1;
        }
    }
    String::from_utf8(result).expect("valid UTF-8 rebuilt from valid parts")
}

/// `PlaceholderTransformer.replacePlaceholders`：按 Kotlin map 插入序，先 `{{key}}` 再 `{key}`，大小写不敏感
pub fn apply_placeholders(
    text: &str,
    model_id: &str,
    model_name: &str,
    nickname: &str,
    char_name: &str,
) -> String {
    let env = placeholder_env();
    let cur_date = medium_date();
    let pairs: [(&str, &str); 10] = [
        ("cur_date", cur_date.as_str()),
        ("model_id", model_id),
        ("model_name", model_name),
        ("locale", &env.locale),
        ("timezone", &env.timezone),
        ("system_version", &env.system_version),
        ("device_info", &env.device_info),
        ("nickname", nickname),
        ("char", char_name),
        ("user", nickname),
    ];
    let mut result = text.to_string();
    for (key, value) in pairs {
        result = replace_ignore_case(&result, &format!("{{{{{key}}}}}"), value);
        result = replace_ignore_case(&result, &format!("{{{key}}}"), value);
    }
    result
}

/// 输入占位符替换：只动 Text part（对齐 PlaceholderTransformer.transform）
fn transform_placeholders(
    messages: &[UIMessage],
    model_id: &str,
    model_name: &str,
    nickname: &str,
    char_name: &str,
) -> Vec<UIMessage> {
    messages
        .iter()
        .map(|m| {
            let parts = m
                .parts
                .iter()
                .map(|p| match p {
                    UIMessagePart::Text { text, metadata } => UIMessagePart::Text {
                        text: apply_placeholders(text, model_id, model_name, nickname, char_name),
                        metadata: metadata.clone(),
                    },
                    other => other.clone(),
                })
                .collect();
            UIMessage { parts, ..m.clone() }
        })
        .collect()
}

/// `StringUtils.applyPlaceholders`：严格单花括号、大小写敏感的具名替换（标题/建议模板用）
fn apply_named_placeholders(text: &str, pairs: &[(&str, &str)]) -> String {
    let mut result = text.to_string();
    for (key, value) in pairs {
        result = result.replace(&format!("{{{key}}}"), value);
    }
    result
}

// ---------------------------------------------------------------------------
// 用户输入正则替换（Assistant.kt replaceUserRegexes / replaceRegexes）
// ---------------------------------------------------------------------------

/// 对用户输入的 Text part 应用助手作用于用户消息（非 visualOnly）的正则替换。
/// 编译失败跳过该条；替换字符串引用不存在的分组时保持原文（对齐 Kotlin 的 runCatching）。
/// 替换语法用 `$1`/`$0`，与 kotlinx Regex.replace 一致。
pub fn replace_user_regexes(
    parts: &[UIMessagePart],
    assistant: &AssistantView,
) -> Vec<UIMessagePart> {
    parts
        .iter()
        .map(|part| match part {
            UIMessagePart::Text { text, metadata } => {
                let replaced = apply_regexes(text, &assistant.regexes);
                UIMessagePart::Text {
                    text: replaced,
                    metadata: metadata.clone(),
                }
            }
            other => other.clone(),
        })
        .collect()
}

fn apply_regexes(text: &str, regexes: &[AssistantRegex]) -> String {
    let mut acc = text.to_string();
    for r in regexes {
        if !r.enabled || r.visual_only || !r.affecting_scope.iter().any(|s| s == "USER") {
            continue;
        }
        let Ok(re) = regex::Regex::new(&r.find_regex) else {
            tracing::warn!("invalid assistant findRegex: {:?}", r.find_regex);
            continue;
        };
        // replace_all 的替换串非法（未知分组）时返回 Err，保持原文
        acc = re.replace_all(&acc, r.replace_string.as_str()).into_owned();
    }
    acc
}

// ---------------------------------------------------------------------------
// ChatTurnContext / buildStep
// ---------------------------------------------------------------------------

/// 一轮对话的请求上下文（ChatTurnContext 的 beta 版：无 memories/workspace/tools）
#[derive(Debug, Clone)]
pub struct ChatTurn {
    pub assistant: AssistantView,
    pub model: ModelInfo,
    /// `Model.contextLength`：自动压缩阈值判断用（ModelInfo 是请求层视图，不带这个字段）
    pub context_length: i32,
    pub model_custom_headers: Vec<CustomHeader>,
    pub model_custom_bodies: Vec<CustomBody>,
    pub openai: OpenAiConfig,
    pub conversation_id: String,
    pub conversation_system_prompt: Option<String>,
    pub stream_output: bool,
    /// `shouldUseExternalWebSearch`（ChatToolFactory.kt:32）：注入 search_web 的判定。
    /// Kotlin = `assistant.enableWebSearch && !model.builtInTools.contains(Search)`。
    /// builtInSearch 是会话绑定时的快照值；未绑定会话跟当轮模型能力走。
    pub external_web_search: bool,
    /// `buildMemoryPrompt(turn.memories)` 的产物；None = 助手未开记忆
    pub memory_prompt: Option<String>,
    /// 各注册工具的 systemPrompt（Kotlin 逐个 appendLine+append；记忆工具恒为空串）
    pub tool_prompts: Vec<String>,
}

/// `ChatRequestFactory.createContext`
pub fn create_turn(settings: &Value, conversation: &Conversation) -> Result<ChatTurn> {
    let assistant = get_assistant_view(settings, conversation);
    let resolved =
        get_chat_model(settings, conversation).ok_or_else(|| anyhow!("No chat model selected"))?;
    let provider = effective_provider(resolved.model, resolved.provider);
    let openai = openai_config(provider).ok_or_else(|| {
        anyhow!(
            "Provider type not supported (OpenAI-compatible only): {}",
            str_field(provider, "type").unwrap_or("unknown")
        )
    })?;
    let stream_output = assistant.stream_output;
    // 模型有原生 search 工具时不注入外部 search_web（Kotlin shouldUseExternalWebSearch）
    let builtin_search = conversation_config(conversation)
        .map(|c| c.built_in_search)
        .unwrap_or_else(|| model_has_builtin_search(resolved.model));
    let external_web_search = assistant.enable_web_search && !builtin_search;
    Ok(ChatTurn {
        assistant,
        model: model_info(resolved.model),
        // Model.kt 默认 1_000_000：settings 里缺 contextLength 键时照默认走
        context_length: resolved
            .model
            .get("contextLength")
            .and_then(|v| v.as_i64())
            .unwrap_or(1_000_000)
            .try_into()
            .unwrap_or(i32::MAX),
        model_custom_headers: parse_custom_headers(resolved.model.get("customHeaders")),
        model_custom_bodies: parse_custom_bodies(resolved.model.get("customBodies")),
        openai,
        conversation_id: conversation.id.clone(),
        conversation_system_prompt: conversation.custom_system_prompt.clone(),
        stream_output,
        external_web_search,
        memory_prompt: None,
        tool_prompts: Vec::new(),
    })
}

/// `Settings.retryPolicy()`
pub fn retry_policy(settings: &Value) -> RetryPolicy {
    if bool_field(
        settings.get("networkSetting").unwrap_or(&Value::Null),
        "enableAutoRetry",
        true,
    ) {
        RetryPolicy::network()
    } else {
        RetryPolicy::NONE
    }
}

pub struct StepRequest {
    pub messages: Vec<UIMessage>,
    pub params: GenerationParams,
}

const CONTINUATION_HINT: &str = "The conversation history before this point was replaced by the summary above. \
    If a task was in progress, continue it from where it left off: do not reply to the summary itself, \
    and do not ask the user to repeat anything.";

/// `List<UIMessage>.withContinuationHint()`：检查点后面不是用户消息时补一句续写提示
fn with_continuation_hint(mut messages: Vec<UIMessage>) -> Vec<UIMessage> {
    let Some(index) = messages.iter().rposition(|m| m.is_context_checkpoint) else {
        return messages;
    };
    if messages
        .get(index + 1)
        .is_some_and(|m| m.role == MessageRole::User)
    {
        return messages;
    }
    messages[index]
        .parts
        .push(UIMessagePart::text(CONTINUATION_HINT));
    messages
}

/// `ChatRequestFactory.buildStep`：系统提示词 → limitContext+hint → placeholders → template → expandNotices
/// 模板渲染失败（语法错误等）返回 Err，打断本轮生成（对齐 Kotlin Pebble 异常传播）
pub fn build_step(
    turn: &ChatTurn,
    settings: &Value,
    messages: &[UIMessage],
) -> anyhow::Result<StepRequest> {
    let assistant = &turn.assistant;

    // 系统提示词：会话自定义优先（需助手允许）；随后 Kotlin 是记忆片段、再逐个工具 prompt
    let effective = if assistant.allow_conversation_system_prompt
        && turn
            .conversation_system_prompt
            .as_ref()
            .is_some_and(|s| !s.trim().is_empty())
    {
        turn.conversation_system_prompt
            .as_deref()
            .unwrap_or_default()
    } else {
        &assistant.system_prompt
    };
    let mut request_messages: Vec<UIMessage> = Vec::new();
    // Kotlin buildString：base(isNotBlank 才 append) → 记忆 appendLine()+append() → 每个工具同样
    let mut system = String::new();
    if !effective.trim().is_empty() {
        system.push_str(effective);
    }
    if let Some(mem) = turn.memory_prompt.as_deref() {
        system.push('\n');
        system.push_str(mem);
    }
    for tp in &turn.tool_prompts {
        system.push('\n');
        system.push_str(tp);
    }
    if !system.trim().is_empty() {
        // Kotlin: UIMessage.system(...).copy(isSynthetic = true) → 模板等 transformer 跳过它
        let mut sys = UIMessage::system(system);
        sys.is_synthetic = true;
        request_messages.push(sys);
    }
    request_messages.extend(with_continuation_hint(limit_context(
        messages,
        assistant.context_message_limit,
    )));

    let nickname = settings
        .get("displaySetting")
        .and_then(|d| str_field(d, "userNickname"))
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("user");
    let char_name = if assistant.name.trim().is_empty() {
        "assistant"
    } else {
        &assistant.name
    };
    let mut request_messages = transform_placeholders(
        &request_messages,
        &turn.model.model_id,
        &turn.model.display_name,
        nickname,
        char_name,
    );
    // DocumentAsPromptTransformer：Kotlin 顺序 Placeholder → DocumentAsPrompt → OCR → Template
    crate::document::apply_document_as_prompt(&mut request_messages);
    // TemplateTransformer：Kotlin 顺序 Placeholder → … → Template → Workspace（未移植的跳过），
    // 即占位符展开之后、expandNotices 之前
    crate::template::apply_message_template(&assistant.message_template, &mut request_messages)?;
    request_messages = expand_notices(&request_messages);

    let mut custom_headers = assistant.custom_headers.clone();
    custom_headers.extend(turn.model_custom_headers.clone());
    let mut custom_body = assistant.custom_bodies.clone();
    custom_body.extend(turn.model_custom_bodies.clone());

    let params = GenerationParams {
        model: turn.model.clone(),
        temperature: assistant.temperature,
        top_p: assistant.top_p,
        max_tokens: assistant.max_tokens,
        tools: Vec::new(),
        reasoning_level: assistant.reasoning_level,
        custom_headers,
        custom_body,
        session_id: Some(turn.conversation_id.clone()),
        // #29：会话/消息 id 透传给电台脱管 job 头行（messageId 待 S2 chat.rs
        // 占位消息落库后接上，先 None）
        conversation_id: Some(turn.conversation_id.clone()),
        message_id: None,
    };
    Ok(StepRequest {
        messages: request_messages,
        params,
    })
}

// ---------------------------------------------------------------------------
// 标题 / 建议生成（ConversationMetaGenerator.kt）
// ---------------------------------------------------------------------------

pub const DEFAULT_TITLE_PROMPT: &str =
    "I will give you some dialogue content in the `<content>` block.\n\
You need to summarize the conversation between user and assistant into a short title.\n\
1. The title language should be consistent with the user's primary language\n\
2. Do not use punctuation or other special symbols\n\
3. Reply directly with the title\n\
4. Summarize using {locale} language\n\
5. The title should not exceed 10 characters\n\n\
<content>\n{content}\n</content>";

pub const DEFAULT_SUGGESTION_PROMPT: &str = "I will provide you with some chat content in the `<content>` block, including conversations between the User and the AI assistant.\n\
You need to act as the **User** to reply to the assistant, generating 3~5 appropriate and contextually relevant responses to help the assistant improve its answers.\n\n\
Rules:\n\
1. Reply directly with suggestions, do not add any formatting, and separate suggestions with newlines, no need to add markdown list formats.\n\
2. Use {locale} language.\n\
3. Ensure each suggestion is valid.\n\
4. Each suggestion should not exceed 10 characters.\n\
5. Imitate the user's previous conversational style.\n\
6. Act as a User, not an Assistant!\n\n\
<content>\n{content}\n</content>";

/// 后台请求（标题/建议）参数：只带模型自己的 headers/bodies
fn background_params(settings: &Value, model: &Value, session_id: &str) -> GenerationParams {
    GenerationParams {
        model: model_info(model),
        temperature: None,
        top_p: None,
        max_tokens: None,
        tools: Vec::new(),
        reasoning_level: settings
            .get("fastModelReasoningLevel")
            .and_then(|v| serde_json::from_value::<ReasoningLevel>(v.clone()).ok())
            .unwrap_or_default(),
        custom_headers: parse_custom_headers(model.get("customHeaders")),
        custom_body: parse_custom_bodies(model.get("customBodies")),
        session_id: Some(session_id.to_string()),
        // 后台标题/建议生成不带会话语义（#29 job 头行这两字段留空）
        conversation_id: None,
        message_id: None,
    }
}

fn meta_content(conversation: &Conversation, recent_messages: usize) -> String {
    let messages = conversation.current_messages();
    messages
        .iter()
        .rev()
        .take(recent_messages)
        .rev()
        .map(|m| m.summary_as_text(500))
        .collect::<Vec<_>>()
        .join("\n\n")
}

struct MetaModel<'a> {
    model: &'a Value,
    openai: OpenAiConfig,
}

fn resolve_meta_model<'a>(settings: &'a Value) -> Result<Option<MetaModel<'a>>> {
    let fast_id = str_field(settings, "fastModelId");
    let Some(found) = find_model(settings, fast_id) else {
        return Ok(None);
    };
    let provider = effective_provider(found.model, found.provider);
    let Some(openai) = openai_config(provider) else {
        return Err(anyhow!("Provider of the fast model not found"));
    };
    Ok(Some(MetaModel {
        model: found.model,
        openai,
    }))
}

/// 标题生成：快速模型未配置（fastModelId 为空或孤儿引用，如电台镜像刷新后失配）
/// → 返回 None，调用方静默跳过（对齐 `generate_suggestions` 的宽松语义）；
/// 仅 provider 配置真坏（模型在、provider 查无）才 Err。
/// 旧行为：None → Err("Fast model not found…") → 前端 toast 误报故障（2026-12-17）。
pub async fn generate_title(
    settings: &Value,
    provider: &dyn AiProvider,
    conversation: &Conversation,
) -> Result<Option<String>> {
    let Some(meta) = resolve_meta_model(settings)? else {
        return Ok(None);
    };
    let prompt = settings
        .get("titlePrompt")
        .and_then(|v| v.as_str())
        .unwrap_or(DEFAULT_TITLE_PROMPT);
    let content = meta_content(conversation, 4);
    let text = apply_named_placeholders(
        prompt,
        &[("locale", &placeholder_env().locale), ("content", &content)],
    );
    let params = background_params(settings, meta.model, &conversation.id);
    let result = provider
        .generate_text(&meta.openai, &[UIMessage::user(text)], &params)
        .await
        .map_err(|e| anyhow!(e))?;
    let text = result
        .message
        .parts
        .iter()
        .map(|p| match p {
            UIMessagePart::Text { text, .. } => text.as_str(),
            _ => "",
        })
        .collect::<Vec<_>>()
        .join("\n");
    Ok(Some(text.trim().to_string()))
}

/// `ConversationMetaGenerator.generateSuggestions`：没配快模型/提供商时返回 None
pub async fn generate_suggestions(
    settings: &Value,
    provider: &dyn AiProvider,
    conversation: &Conversation,
) -> Result<Option<Vec<String>>> {
    let Ok(Some(meta)) = resolve_meta_model(settings) else {
        return Ok(None);
    };
    let prompt = settings
        .get("suggestionPrompt")
        .and_then(|v| v.as_str())
        .unwrap_or(DEFAULT_SUGGESTION_PROMPT);
    let content = meta_content(conversation, 8);
    let text = apply_named_placeholders(
        prompt,
        &[("locale", &placeholder_env().locale), ("content", &content)],
    );
    let params = background_params(settings, meta.model, &conversation.id);
    let result = provider
        .generate_text(&meta.openai, &[UIMessage::user(text)], &params)
        .await
        .map_err(|e| anyhow!(e))?;
    let text = result
        .message
        .parts
        .iter()
        .map(|p| match p {
            UIMessagePart::Text { text, .. } => text.as_str(),
            _ => "",
        })
        .collect::<Vec<_>>()
        .join("\n");
    Ok(Some(
        text.split('\n')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .take(10)
            .collect(),
    ))
}

// ---------------------------------------------------------------------------
// 上下文压缩（M5-3）：CompressPrompt.kt + ChatRequestFactory.generateCompressionSummary
// ---------------------------------------------------------------------------

/// `buildCompressPrompt`：作为一条 user 消息追加在压缩历史末尾，模型按固定结构总结上方历史
pub fn build_compress_prompt(additional_prompt: &str, locale: &str, mid_turn: bool) -> String {
    // 逐字对照 core/.../prompts/CompressPrompt.kt（{locale} 是 Kotlin 的 $locale 插值位）
    const MAIN: &str = r#"Stop the current task and write a structured summary of the conversation so far. The summary will replace the conversation history as the context for continuing it, so anything not in the summary will be lost.

Do not call any tools. Respond with the summary only, using exactly the following Markdown structure. Omit a section if there is nothing to put in it.

[Summary of previous conversation]

## User Goals
What the user wants to achieve, including how their requests evolved over the conversation.

## Key Context
Facts, background, constraints, and preferences the user stated or that were established, including any earlier summary at the start of the conversation.

## Decisions and Conclusions
Choices that were made, answers that were reached, and the reasons behind them.

## Tool Results and Artifacts
Important details from tool calls and their results that are needed to continue: file paths, commands, code, data, links, and search findings. Quote exact values instead of describing them.

## Errors and Resolutions
Problems that came up and how they were resolved, or that they remain unresolved.

## Open Items
Unfinished tasks, open questions, and anything the user is waiting for.

## Current State
What was being worked on right before this summary, and the next step if one is clear.

Requirements:
- Keep the section headings as given above, but write the content in the same language as the conversation; if unclear, use {locale}
- Be specific and concrete; prefer exact names and values over general descriptions
- Do not add any explanation or commentary outside the summary"#;
    const MID_TURN: &str = "This summary is being written in the middle of your work on the user's latest request, because the context is almost full. Right after it you will continue that work with only the summary as context, and the user will not see or answer anything in between. In \"Current State\", state exactly which steps are already done, which remain, and the very next action to take, so the work resumes without repeating finished steps.";

    // Kotlin: appendLine(block) → block + "\n"；各可选段前有一个空行；最后 trimEnd()
    let mut out = MAIN.replace("{locale}", locale);
    out.push('\n');
    if mid_turn {
        out.push('\n');
        out.push_str(MID_TURN);
        out.push('\n');
    }
    if !additional_prompt.trim().is_empty() {
        out.push('\n');
        out.push_str(&format!(
            "Additional instructions from user: {additional_prompt}"
        ));
        out.push('\n');
    }
    out.trim_end().to_string()
}

/// `reachesAutoCompressThreshold`：占用 ≥ contextLength × 阈值
pub fn reaches_auto_compress_threshold(
    settings: &Value,
    context_length: i32,
    context_tokens: Option<i32>,
) -> bool {
    if !bool_field(settings, "enableAutoCompress", true) {
        return false;
    }
    let Some(tokens) = context_tokens else {
        return false;
    };
    if context_length <= 0 {
        return false;
    }
    let threshold = settings
        .get("autoCompressThreshold")
        .and_then(Value::as_f64)
        .unwrap_or(0.8);
    (tokens as f64) >= context_length as f64 * threshold
}

/// `THINKING_REGEX`：`\A\s*<think>([\s\S]*?)(</think>|$)`
fn think_prefix() -> &'static regex::Regex {
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    RE.get_or_init(|| {
        // 两段拼接避免把闭合标签写成跨行字面量
        regex::Regex::new(concat!(r"(?s)\A\s*<think>(.*?)", r"(</think>|$)"))
            .expect("static think regex")
    })
}

/// `UIMessage.compressionSummaryOrNull`：剥掉正文开头的 `<think>` 后取文本；带工具 part 时为 None。
/// 压缩请求不经输出转换器，思考内容要在这里剥掉，否则会存进摘要。
fn compression_summary_or_null(message: &UIMessage) -> Option<String> {
    if !message.get_tools().is_empty() {
        return None;
    }
    let mut stripped = message.clone();
    if let Some(idx) = stripped
        .parts
        .iter()
        .position(|p| matches!(p, UIMessagePart::Text { text, .. } if !text.trim().is_empty()))
    {
        // 无闭合 </think> 时也剥：generationFinished=true 等价路径
        if let UIMessagePart::Text { text, metadata } = &stripped.parts[idx] {
            if let Some(m) = think_prefix().find(text) {
                let rest = text[m.end()..].to_string();
                stripped.parts[idx] = UIMessagePart::Text {
                    text: rest,
                    metadata: metadata.clone(),
                };
            }
        }
    }
    Some(stripped.to_text().trim().to_string())
}

/// `generateCompressionSummary` / `requestCompressionSummary`：
/// buildStep 组出与对话一致的前缀（命中提示词缓存），末尾追加压缩指令（不经过输入转换器），
/// max_tokens 放开，非流式；网络失败按 retryPolicy 重试；job 取消旗中断返回 "cancelled"。
pub async fn generate_compression_summary(
    turn: &ChatTurn,
    settings: &Value,
    provider: &dyn AiProvider,
    job: &crate::session::Job,
    messages: &[UIMessage],
    compress_prompt: &str,
) -> Result<String> {
    let StepRequest {
        messages: request_messages,
        mut params,
    } = build_step(turn, settings, messages)?;
    // 助手的输出上限是给聊天回复定的，结构化摘要写不完会被截断；max_tokens 不属于请求前缀
    params.max_tokens = None;
    let mut request_messages = request_messages;
    request_messages.push(UIMessage::user(compress_prompt));

    let policy = retry_policy(settings);
    let mut retries = 0usize;
    let result = loop {
        let call = provider.generate_text(&turn.openai, &request_messages, &params);
        let attempt = tokio::select! {
            r = call => r.map_err(|e| anyhow!(e)),
            _ = job.await_cancelled() => return Err(anyhow!("cancelled")),
        };
        match attempt {
            Ok(result) => break result,
            Err(e) => {
                if retries >= policy.max_retries {
                    return Err(e);
                }
                retries += 1;
                tracing::warn!("Compression request failed, retrying ({retries}): {e}");
                let backoff = policy.initial_delay * (1u32 << (retries - 1) as u32);
                tokio::select! {
                    _ = tokio::time::sleep(backoff) => {}
                    _ = job.await_cancelled() => return Err(anyhow!("cancelled")),
                }
            }
        }
    };
    let summary = compression_summary_or_null(
        &UIMessage::builder(MessageRole::Assistant)
            .parts(result.message.parts)
            .build(),
    )
    .ok_or_else(|| {
        anyhow!("The model tried to call a tool instead of writing the summary. Please try again.")
    })?;
    if summary.is_empty() {
        return Err(anyhow!("Failed to generate compressed summary"));
    }
    Ok(summary)
}

#[cfg(test)]
mod compression_tests {
    use super::*;

    fn settings() -> Value {
        json!({
            "assistantId": "a1", "chatModelId": "m1", "fastModelId": "m1",
            "providers": [{
                "type": "openai", "id": "p1", "apiKey": "sk",
                "baseUrl": "https://api.example.com/v1",
                "chatCompletionsPath": "/chat/completions", "customHeaders": [],
                "models": [{ "id": "m1", "modelId": "gpt-4o", "displayName": "GPT-4o" }]
            }],
            "assistants": [{
                "id": "a1", "name": "A", "systemPrompt": "You are helpful.",
                "chatModelId": "m1", "contextMessageLimit": 32, "streamOutput": true
            }]
        })
    }

    #[test]
    fn memory_prompt_and_tool_prompts_join_system() {
        let settings = settings();
        let conv = Conversation::new("c1", "a1");
        let mut turn = create_turn(&settings, &conv).unwrap();
        // Kotlin buildString：base → appendLine()+记忆 → 每工具 appendLine()+append("")
        turn.memory_prompt = Some("MEM\n".to_string());
        turn.tool_prompts = vec![String::new(); 2];
        let step = build_step(&turn, &settings, &[UIMessage::user("hi")]).unwrap();
        let system = &step.messages[0];
        assert!(system.is_synthetic);
        assert_eq!(
            system.to_text(),
            "You are helpful.\nMEM\n\n\n",
            "{:?}",
            system.to_text()
        );

        // 空 base + 记忆：整段 system 仍会出现，且开头是记忆块的换行
        let settings2 = json!({
            "assistantId": "a1", "chatModelId": "m1", "fastModelId": "m1",
            "providers": settings.get("providers").cloned().unwrap(),
            "assistants": [{ "id": "a1", "name": "A", "systemPrompt": "" }]
        });
        let conv2 = Conversation::new("c2", "a1");
        let mut turn2 = create_turn(&settings2, &conv2).unwrap();
        turn2.memory_prompt = Some("MEM".to_string());
        let step2 = build_step(&turn2, &settings2, &[UIMessage::user("hi")]).unwrap();
        assert_eq!(step2.messages[0].to_text(), "\nMEM");

        // 没开记忆（None + 空 tools）：与 beta 行为一致，不多出换行
        let step3 = build_step(
            &create_turn(&settings, &conv).unwrap(),
            &settings,
            &[UIMessage::user("hi")],
        )
        .unwrap();
        assert_eq!(step3.messages[0].to_text(), "You are helpful.");
    }
    use lw_ai::ui::MessageRole;

    #[test]
    fn think_prefix_stripped_from_summary() {
        // 正文开头的 <think>…</think> 剥掉（压缩请求不经过输出转换器）
        let m = UIMessage::builder(MessageRole::Assistant)
            .part(UIMessagePart::text(
                "  <think>plan\nsteps</think>final summary",
            ))
            .build();
        assert_eq!(compression_summary_or_null(&m).unwrap(), "final summary");
        // 无 <think> 前缀 → 原样 trim
        let plain = UIMessage::builder(MessageRole::Assistant)
            .part(UIMessagePart::text(" plain text "))
            .build();
        assert_eq!(compression_summary_or_null(&plain).unwrap(), "plain text");
        // 未闭合标签也整段剥（generationFinished=true 语义）→ 空摘要
        let unclosed = UIMessage::builder(MessageRole::Assistant)
            .part(UIMessagePart::text("<think>oops"))
            .build();
        assert_eq!(compression_summary_or_null(&unclosed).unwrap(), "");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lw_ai::ui::MessageRole;

    fn settings_with_model() -> Value {
        json!({
            "assistantId": "a1",
            "chatModelId": "m1",
            "fastModelId": "m1",
            "networkSetting": { "enableAutoRetry": true },
            "displaySetting": { "userNickname": "小明" },
            "providers": [{
                "type": "openai",
                "id": "p1",
                "apiKey": "sk-test",
                "baseUrl": "https://api.example.com/v1",
                "chatCompletionsPath": "/chat/completions",
                "customHeaders": [],
                "models": [{
                    "id": "m1", "modelId": "gpt-4o", "displayName": "GPT-4o",
                    "customHeaders": [{ "name": "x-model", "value": "1" }],
                    "customBodies": [],
                    "abilities": ["TOOL"]
                }]
            }],
            "assistants": [{
                "id": "a1", "name": "小助手", "systemPrompt": "You are helpful.",
                "chatModelId": null, "temperature": 0.7, "topP": null, "maxTokens": null,
                "contextMessageLimit": 32, "streamOutput": true, "reasoningLevel": "auto",
                "customHeaders": [], "customBodies": [],
                "allowConversationSystemPrompt": false,
                "enableWebSearch": false, "mcpServers": [], "workspaceId": null,
                "enabledSkills": [], "modeInjectionIds": [], "lorebookIds": []
            }]
        })
    }

    fn user_msg(text: &str) -> UIMessage {
        UIMessage::builder(MessageRole::User)
            .part(UIMessagePart::text(text))
            .build()
    }

    #[test]
    fn find_and_resolve_model() {
        let settings = settings_with_model();
        let conv = Conversation::new("c1", "a1");
        let resolved = get_chat_model(&settings, &conv).unwrap();
        assert_eq!(str_field(resolved.model, "modelId"), Some("gpt-4o"));
        let openai = openai_config(effective_provider(resolved.model, resolved.provider)).unwrap();
        assert_eq!(openai.base_url, "https://api.example.com/v1");
        assert_eq!(openai.api_key, "sk-test");
        // 悬空 chatModelId 退回助手/全局模型
        let mut conv2 = Conversation::new("c2", "a1");
        conv2.config = Some(json!({ "chatModelId": "dangling" }));
        assert_eq!(
            str_field(get_chat_model(&settings, &conv2).unwrap().model, "id"),
            Some("m1")
        );
    }

    #[test]
    fn bind_config_snapshots_then_rebinds_on_model_change() {
        let settings = settings_with_model();
        let mut conv = Conversation::new("c1", "a1");
        let bound = bind_config(&settings, &conv);
        let config = bound.config.clone().unwrap();
        assert_eq!(config["chatModelId"].as_str(), Some("m1"));
        assert_eq!(config["reasoningLevel"].as_str(), Some("auto"));
        assert_eq!(config["builtInSearch"].as_bool(), Some(false));

        // 已固定 + 模型没变 → 原样
        let again = bind_config(&settings, &bound);
        assert_eq!(again.config, bound.config);

        // 固定的模型被删（悬空引用）→ getChatModelOf 退回助手模型，bindConfig 改绑回去
        let mut dangling = bound.clone();
        dangling.config = Some(json!({ "chatModelId": "gone" }));
        let rebound = bind_config(&settings, &dangling).config.unwrap();
        assert_eq!(rebound["chatModelId"].as_str(), Some("m1"));
        assert_eq!(rebound["builtInSearch"].as_bool(), Some(false));

        // 助手全局模型换了才改绑：造第二个模型
        let mut settings2 = settings.clone();
        settings2["providers"][0]["models"]
            .as_array_mut()
            .unwrap()
            .push(json!({ "id": "m2", "modelId": "qwen-max", "displayName": "Qwen" }));
        settings2["chatModelId"] = json!("m2");
        conv.config = None;
        let rebound = bind_config(&settings2, &conv);
        assert_eq!(rebound.config.unwrap()["chatModelId"].as_str(), Some("m2"));
    }

    // M6-c 注入判定（shouldUseExternalWebSearch 等价）
    #[test]
    fn external_web_search_flag() {
        // 关搜索 → 不注入
        let settings = settings_with_model();
        let conv = Conversation::new("c1", "a1");
        assert!(!create_turn(&settings, &conv).unwrap().external_web_search);

        // 开搜索 + 模型无原生 search → 注入
        let mut s2 = settings_with_model();
        s2["assistants"][0]["enableWebSearch"] = json!(true);
        assert!(create_turn(&s2, &conv).unwrap().external_web_search);

        // 开搜索 + 模型原生 tools:["search"] → 不注入
        let mut s3 = s2.clone();
        s3["providers"][0]["models"][0]["tools"] = json!(["search"]);
        assert!(!create_turn(&s3, &conv).unwrap().external_web_search);

        // 会话已绑定 builtInSearch=true（绑定时的快照）→ 即便当前模型没标 search 也不注入
        let mut conv_bound = Conversation::new("c2", "a1");
        conv_bound.config = Some(json!({ "chatModelId": "m1", "builtInSearch": true }));
        assert!(!create_turn(&s2, &conv_bound).unwrap().external_web_search);
        // 绑定快照 false + 当前模型也没标 → 注入
        conv_bound.config = Some(json!({ "chatModelId": "m1", "builtInSearch": false }));
        assert!(create_turn(&s2, &conv_bound).unwrap().external_web_search);
    }

    // #24/#15 fix: conversation-level enableWebSearch overrides assistant global when set
    #[test]
    fn conversation_enable_web_search_overrides_assistant() {
        let settings = settings_with_model(); // assistant global enableWebSearch=false

        // Conversation explicitly on -> register search_web (previously unmerged, never registered)
        let mut conv_on = Conversation::new("c1", "a1");
        conv_on.config = Some(json!({ "chatModelId": "m1", "enableWebSearch": true }));
        assert!(create_turn(&settings, &conv_on).unwrap().external_web_search);

        // Conversation explicitly off -> no registration even with assistant global on
        let mut s2 = settings.clone();
        s2["assistants"][0]["enableWebSearch"] = json!(true);
        let mut conv_off = Conversation::new("c2", "a1");
        conv_off.config = Some(json!({ "chatModelId": "m1", "enableWebSearch": false }));
        assert!(!create_turn(&s2, &conv_off).unwrap().external_web_search);

        // Conversation never set (bind_config snapshot lacks the field) -> inherit assistant
        let mut conv_none = Conversation::new("c3", "a1");
        conv_none.config = Some(json!({ "chatModelId": "m1", "builtInSearch": false }));
        assert!(create_turn(&s2, &conv_none).unwrap().external_web_search);
    }

    #[test]
    fn placeholders_case_insensitive_double_then_single() {
        let out = apply_placeholders(
            "Hi {{NICKNAME}}, meet {model_name} at {{Cur_Date}}",
            "gpt",
            "GPT",
            "小明",
            "小助手",
        );
        assert!(out.starts_with("Hi 小明"), "{out}");
        assert!(out.contains("meet GPT"), "{out}");
        // {{key}} 必须整体替换，不能出现 {值} 嵌套残留
        assert!(!out.contains('{'), "{out}");
    }

    #[test]
    fn build_step_system_prompt_and_params() {
        let settings = settings_with_model();
        let conv = Conversation::new("c1", "a1");
        let turn = create_turn(&settings, &conv).unwrap();
        let step = build_step(&turn, &settings, &[user_msg("hello {{nickname}}")]).unwrap();
        assert_eq!(step.messages.len(), 2);
        assert_eq!(step.messages[0].role, MessageRole::System);
        assert_eq!(step.messages[0].to_text(), "You are helpful.");
        assert_eq!(step.messages[1].to_text(), "hello 小明");
        assert_eq!(step.params.session_id.as_deref(), Some("c1"));
        assert_eq!(step.params.temperature, Some(0.7));
        // model + assistant headers 合并，顺序 assistant 在前
        assert_eq!(step.params.custom_headers.len(), 1);
        assert_eq!(step.params.custom_headers[0].name, "x-model");
        // 会话自定义系统提示词要助手允许
        let mut conv2 = Conversation::new("c2", "a1");
        conv2.custom_system_prompt = Some("conv prompt".into());
        let turn2 = create_turn(&settings, &conv2).unwrap();
        let step2 = build_step(&turn2, &settings, &[user_msg("hi")]).unwrap();
        assert_eq!(step2.messages[0].to_text(), "You are helpful.");
        let mut settings3 = settings_with_model();
        settings3["assistants"][0]["allowConversationSystemPrompt"] = json!(true);
        let turn3 = create_turn(&settings3, &conv2).unwrap();
        let step3 = build_step(&turn3, &settings3, &[user_msg("hi")]).unwrap();
        assert_eq!(step3.messages[0].to_text(), "conv prompt");
    }

    #[test]
    fn continuation_hint_only_when_not_followed_by_user() {
        let mut checkpoint = user_msg("summary");
        checkpoint.is_context_checkpoint = true;
        let out = with_continuation_hint(vec![checkpoint.clone(), user_msg("next")]);
        assert_eq!(out[0].parts.len(), 1);
        let out = with_continuation_hint(vec![checkpoint]);
        assert_eq!(out[0].parts.len(), 2);
    }

    #[test]
    fn retry_policy_from_network_setting() {
        let settings = settings_with_model();
        assert_eq!(retry_policy(&settings).max_retries, 3);
        let mut off = settings.clone();
        off["networkSetting"]["enableAutoRetry"] = json!(false);
        assert_eq!(retry_policy(&off).max_retries, 0);
    }

    #[test]
    fn assistant_view_prefers_missing_then_first() {
        let mut settings = settings_with_model();
        settings["assistantId"] = json!("deleted");
        let conv = Conversation::new("c1", "deleted");
        // 会话助手没了 → assistantId 也没了 → 退第一个助手
        assert_eq!(get_assistant_view(&settings, &conv).id, "a1");
        settings["assistants"] = json!([]);
        assert_eq!(get_assistant_view(&settings, &conv).system_prompt, "");
    }
}
