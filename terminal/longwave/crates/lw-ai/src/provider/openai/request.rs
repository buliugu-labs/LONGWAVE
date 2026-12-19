//! `ChatCompletionsAPI.buildChatCompletionRequest` 移植：UIMessage 树 → OpenAI wire 请求体。
//!
//! 方言按 **host** 分发（reasoning 参数、replay 格式）；字段存在性与顺序对齐 Kotlin，
//! 但 key 顺序对 provider 语义无影响（serde_json Map 默认 BTreeMap 排序）。
use serde_json::{json, Map, Value};

use crate::provider::registry;
use crate::provider::types::{CustomBody, GenerationParams, OpenAiConfig};
use crate::provider::Modality;
use crate::provider::ModelAbility;
use crate::provider::ReasoningLevel;
use crate::ui::part::UIMessagePart;
use crate::ui::usage::TokenUsage;
use crate::ui::{MessageRole, UIMessage};

/// 历史 assistant 消息里的思考内容按什么格式回传
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReasoningReplayFormat {
    /// 通用 reasoning_content 字段
    ReasoningContent,
    /// OpenRouter 的 reasoning_details（没有时退回 reasoning_content）
    OpenrouterDetails,
    /// Mistral 的 content thinking 块
    MistralThinkingChunk,
}

pub fn replay_format_for_host(host: &str) -> ReasoningReplayFormat {
    match host {
        "openrouter.ai" => ReasoningReplayFormat::OpenrouterDetails,
        "api.mistral.ai" => ReasoningReplayFormat::MistralThinkingChunk,
        _ => ReasoningReplayFormat::ReasoningContent,
    }
}

/// 从 base_url 提取 host（去 scheme / port / path），对齐 okhttp toHttpUrl().host 的小写形态
pub fn host_of(base_url: &str) -> String {
    let rest = base_url
        .strip_prefix("https://")
        .or_else(|| base_url.strip_prefix("http://"))
        .unwrap_or(base_url);
    let host = rest.split('/').next().unwrap_or(rest);
    // 去端口
    let host = if let Some((h, p)) = host.rsplit_once(':') {
        if p.bytes().all(|b| b.is_ascii_digit()) && !p.is_empty() {
            h
        } else {
            host
        }
    } else {
        host
    };
    host.to_lowercase()
}

/// Kotlin Float 序列化为最短往返文本（0.7f → `0.7`）；
/// Rust Value::from(f32) 会经 f64 展宽成 0.699999…，故先走 Display 再解析
fn json_float(f: f32) -> Value {
    serde_json::from_str(&f.to_string()).unwrap_or_else(|_| Value::from(f as f64))
}

/// buildChatCompletionRequest 主体
pub fn build_chat_completion_request(
    config: &OpenAiConfig,
    params: &GenerationParams,
    messages: &[UIMessage],
    stream: bool,
) -> Value {
    let host = host_of(&config.base_url);
    let is_openrouter = host == "openrouter.ai";
    let mut body = Map::new();

    body.insert("model".into(), Value::String(params.model.model_id.clone()));
    body.insert(
        "messages".into(),
        Value::Array(build_messages(
            messages,
            config.include_history_reasoning,
            replay_format_for_host(&host),
            &params.model.input_modalities,
        )),
    );

    if registry::is_model_allow_temperature(&params.model.model_id) {
        if let Some(t) = params.temperature {
            body.insert("temperature".into(), json_float(t));
        }
        if let Some(p) = params.top_p {
            body.insert("top_p".into(), json_float(p));
        }
    }
    if let Some(mt) = params.max_tokens {
        body.insert("max_tokens".into(), Value::from(mt));
    }

    body.insert("stream".into(), Value::Bool(stream));
    if stream && host != "api.mistral.ai" {
        // mistral 不支持 stream_options
        body.insert("stream_options".into(), json!({"include_usage": true}));
    }

    // openrouter 适配
    if is_openrouter {
        if let Some(sid) = &params.session_id {
            body.insert("session_id".into(), Value::String(sid.clone()));
        }
        if params.model.supports_image_output() {
            body.insert("modalities".into(), json!(["image", "text"]));
        }
    }

    if params.model.has_ability(ModelAbility::Reasoning) {
        let level = params.reasoning_level;
        insert_reasoning_params(&host, level, &params.model.model_id, &mut body);
    }

    // #30 v2：abilities 空 = 未配置，不剥（照发由上游裁决）；仅显式配置（非空）
    // 且缺 Tool 才剥（#4 语义保留）。
    let tools_allowed =
        params.model.has_ability(ModelAbility::Tool) || params.model.abilities.is_empty();
    if tools_allowed && !params.tools.is_empty() {
        let tools: Vec<Value> = params
            .tools
            .iter()
            .map(|tool| {
                json!({
                    "type": "function",
                    "function": {
                        "name": tool.name,
                        "description": tool.description,
                        "parameters": tool.parameters.clone().unwrap_or_else(|| json!({"type": "object", "properties": {}})),
                    }
                })
            })
            .collect();
        body.insert("tools".into(), Value::Array(tools));
    } else if !params.tools.is_empty() {
        // #4 兜底日志：聊天层（lw-core chat.rs）已对注入工具+无 Tool 能力的组合
        // 前置报错；这里是直连调用方（generate_title / generate_suggestions 等）
        // 的最后一道闸，剥 tools 不再无声，留 warn 供排查。
        let names: Vec<&str> = params.tools.iter().map(|t| t.name.as_str()).collect();
        tracing::warn!(
            model = %params.model.model_id,
            tools = %names.join(","),
            "request: tools dropped — model lacks Tool ability"
        );
    }

    merge_custom_body(Value::Object(body), &params.custom_body)
}

/// reasoning 参数按 host 方言（对齐 ChatCompletionsAPI:282-427）
fn insert_reasoning_params(
    host: &str,
    level: ReasoningLevel,
    model_id: &str,
    body: &mut Map<String, Value>,
) {
    let effort = level.effort();
    match host {
        "openrouter.ai" => {
            let reasoning = match level {
                ReasoningLevel::Off => json!({"effort": "none"}),
                ReasoningLevel::Auto => json!({"enabled": true}),
                _ => json!({"effort": effort}),
            };
            body.insert("reasoning".into(), reasoning);
        }
        "dashscope.aliyuncs.com" => {
            if level != ReasoningLevel::Auto {
                body.insert("reasoning_effort".into(), Value::String(effort.into()));
            }
        }
        "ark.cn-beijing.volces.com"
        | "open.bigmodel.cn"
        | "api.moonshot.cn"
        | "api.deepseek.com"
        | "api.xiaomimimo.com"
        | "token-plan-cn.xiaomimimo.com" => {
            body.insert(
                "thinking".into(),
                json!({"type": if level.is_enabled() { "enabled" } else { "disabled" }}),
            );
            if host == "api.moonshot.cn" && level.is_enabled() && registry::is_kimi_k2_6(model_id) {
                // K2.6 的 thinking.keep 默认 null（忽略历史思考），开启思考时需显式保留（#1586）
                if let Some(Value::Object(t)) = body.get_mut("thinking") {
                    t.insert("keep".into(), Value::String("all".into()));
                }
            }
            if host == "api.deepseek.com" && level.is_enabled() && level != ReasoningLevel::Auto {
                let deepseek_effort = match level {
                    ReasoningLevel::Medium | ReasoningLevel::High => "high",
                    ReasoningLevel::Max => "max",
                    _ => effort,
                };
                body.insert(
                    "reasoning_effort".into(),
                    Value::String(deepseek_effort.into()),
                );
            }
        }
        "api.mistral.ai" => {
            // Mistral 不支持
        }
        "chat.intern-ai.org.cn" => {
            body.insert("thinking_mode".into(), Value::Bool(level.is_enabled()));
        }
        "api.siliconflow.cn" => {
            if SILICONFLOW_THINKING_MODELS.contains(&model_id) {
                body.insert("enable_thinking".into(), Value::Bool(level.is_enabled()));
            }
        }
        "aiping.cn" => {
            body.insert("enable_thinking".into(), Value::Bool(level.is_enabled()));
        }
        "integrate.api.nvidia.com" => {
            if model_id.to_lowercase().contains("deepseek-v4") {
                if level != ReasoningLevel::Auto {
                    let effort = match level {
                        ReasoningLevel::XHigh | ReasoningLevel::Max => "max",
                        ReasoningLevel::Off => "none",
                        _ => "high",
                    };
                    body.insert("reasoning_effort".into(), Value::String(effort.into()));
                }
            } else if level != ReasoningLevel::Auto {
                body.insert(
                    "reasoning_effort".into(),
                    Value::String(if effort == "none" {
                        "low".into()
                    } else {
                        effort.into()
                    }),
                );
            }
        }
        "opencode.ai" => {
            if level != ReasoningLevel::Auto {
                body.insert("reasoning_effort".into(), Value::String(effort.into()));
            }
        }
        _ => {
            if level != ReasoningLevel::Auto {
                body.insert("reasoning_effort".into(), Value::String(effort.into()));
            }
        }
    }
}

const SILICONFLOW_THINKING_MODELS: [&str; 25] = [
    "Pro/moonshotai/Kimi-K2.5",
    "Pro/zai-org/GLM-5",
    "Pro/zai-org/GLM-5.1",
    "Pro/zai-org/GLM-4.7",
    "deepseek-ai/DeepSeek-V3.2",
    "Pro/deepseek-ai/DeepSeek-V3.2",
    "Qwen/Qwen3.5-397B-A17B",
    "Qwen/Qwen3.5-122B-A10B",
    "Qwen/Qwen3.5-35B-A3B",
    "Qwen/Qwen3.5-27B",
    "Qwen/Qwen3.5-9B",
    "Qwen/Qwen3.5-4B",
    "zai-org/GLM-4.6",
    "Qwen/Qwen3-8B",
    "Qwen/Qwen3-14B",
    "Qwen/Qwen3-32B",
    "Qwen/Qwen3-30B-A3B",
    "tencent/Hunyuan-A13B-Instruct",
    "zai-org/GLM-4.5V",
    "deepseek-ai/DeepSeek-V3.1-Terminus",
    "Pro/deepseek-ai/DeepSeek-V3.1-Terminus",
    "deepseek-ai/DeepSeek-V4-Flash",
    "Pro/deepseek-ai/DeepSeek-V4-Flash",
    "deepseek-ai/DeepSeek-V4-Pro",
    "Pro/deepseek-ai/DeepSeek-V4-Pro",
];

/// `mergeCustomBody`：递归合并 JsonObject，其余整值替换
fn merge_custom_body(base: Value, bodies: &[CustomBody]) -> Value {
    if bodies.is_empty() {
        return base;
    }
    let Value::Object(mut content) = base else {
        return base;
    };
    for body in bodies {
        if body.key.trim().is_empty() {
            continue;
        }
        let existing = content.get(&body.key).cloned();
        content.insert(
            body.key.clone(),
            match (existing, &body.value) {
                (Some(Value::Object(b)), Value::Object(o)) => merge_json_objects(b, o),
                (_, v) => v.clone(),
            },
        );
    }
    Value::Object(content)
}

fn merge_json_objects(base: Map<String, Value>, overlay: &Map<String, Value>) -> Value {
    let mut result = base;
    for (key, value) in overlay {
        let merged = match (result.get(key), value) {
            (Some(Value::Object(b)), Value::Object(o)) => merge_json_objects(b.clone(), o),
            (_, v) => v.clone(),
        };
        result.insert(key.clone(), merged);
    }
    Value::Object(result)
}

// ---------------------------------------------------------------- messages

pub fn build_messages(
    messages: &[UIMessage],
    include_history_reasoning: bool,
    replay_format: ReasoningReplayFormat,
    input_modalities: &[Modality],
) -> Vec<Value> {
    let mut out = Vec::new();
    for message in messages.iter().filter(|m| m.is_valid_to_upload()) {
        if message.role == MessageRole::Assistant {
            add_assistant_messages(
                &mut out,
                message,
                include_history_reasoning,
                replay_format,
                input_modalities,
            );
        } else {
            out.push(build_non_assistant_message(message));
        }
    }
    out
}

/// parts 按工具边界分组（tool_use 后必须紧跟 tool result）
enum PartGroup<'a> {
    Content(Vec<&'a UIMessagePart>),
    Tools(Vec<&'a UIMessagePart>),
}

fn group_parts_by_tool_boundary(parts: &[UIMessagePart]) -> Vec<PartGroup<'_>> {
    fn flush_content<'a>(groups: &mut Vec<PartGroup<'a>>, current: &mut Vec<&'a UIMessagePart>) {
        if !current.is_empty() {
            groups.push(PartGroup::Content(std::mem::take(current)));
        }
    }
    fn flush_tools<'a>(groups: &mut Vec<PartGroup<'a>>, current: &mut Vec<&'a UIMessagePart>) {
        if !current.is_empty() {
            groups.push(PartGroup::Tools(std::mem::take(current)));
        }
    }

    let mut groups = Vec::new();
    let mut current_content: Vec<&UIMessagePart> = Vec::new();
    let mut current_tools: Vec<&UIMessagePart> = Vec::new();

    for part in parts {
        if matches!(part, UIMessagePart::Tool { output, .. } if !output.is_empty()) {
            flush_content(&mut groups, &mut current_content);
            current_tools.push(part);
        } else {
            flush_tools(&mut groups, &mut current_tools);
            current_content.push(part);
        }
    }
    flush_content(&mut groups, &mut current_content);
    flush_tools(&mut groups, &mut current_tools);
    groups
}

fn add_assistant_messages(
    out: &mut Vec<Value>,
    message: &UIMessage,
    include_reasoning: bool,
    replay_format: ReasoningReplayFormat,
    input_modalities: &[Modality],
) {
    let groups = group_parts_by_tool_boundary(&message.parts);
    let mut content_buffer: Vec<&UIMessagePart> = Vec::new();
    let mut reasoning_part: Option<&UIMessagePart> = None;

    for group in groups {
        match group {
            PartGroup::Content(parts) => {
                // 从当前 group 中提取 reasoning（保持顺序）
                if include_reasoning {
                    if let Some(r) = parts
                        .iter()
                        .find(|p| matches!(p, UIMessagePart::Reasoning { .. }))
                    {
                        reasoning_part = Some(r);
                    }
                }
                content_buffer.extend(parts.into_iter().filter(|p| {
                    matches!(p, UIMessagePart::Text { .. } | UIMessagePart::Image { .. })
                }));
            }
            PartGroup::Tools(tools) => {
                if let Some(assistant_message) = build_assistant_message_json(
                    &content_buffer,
                    &tools,
                    reasoning_part,
                    replay_format,
                ) {
                    out.push(assistant_message);
                }
                content_buffer.clear();
                reasoning_part = None;

                // 紧跟 tool 结果消息
                for tool in tools {
                    if let UIMessagePart::Tool {
                        tool_call_id,
                        output,
                        ..
                    } = tool
                    {
                        out.push(json!({
                            "role": "tool",
                            "tool_call_id": tool_call_id,
                            "content": tool_result_content(output, input_modalities.contains(&Modality::Image)),
                        }));
                    }
                }
            }
        }
    }

    // 输出剩余内容
    if !content_buffer.is_empty() || reasoning_part.is_some() {
        if let Some(assistant_message) =
            build_assistant_message_json(&content_buffer, &[], reasoning_part, replay_format)
        {
            out.push(assistant_message);
        }
    }
}

/// assistant wire 消息；无可用内容/思考/工具时返回 None（跳过该条）
fn build_assistant_message_json(
    content_parts: &[&UIMessagePart],
    tools: &[&UIMessagePart],
    reasoning_part: Option<&UIMessagePart>,
    replay_format: ReasoningReplayFormat,
) -> Option<Value> {
    let has_usable_content = content_parts.iter().any(|part| match part {
        UIMessagePart::Text { text, .. } => !text.trim().is_empty(),
        UIMessagePart::Image { url, .. } => !url.trim().is_empty(),
        _ => false,
    });
    // OpenRouter：优先回传 reasoning_details 原始数组
    let reasoning_details = match replay_format {
        ReasoningReplayFormat::OpenrouterDetails => reasoning_part.and_then(|p| match p {
            UIMessagePart::Reasoning {
                metadata: Some(Value::Object(m)),
                ..
            } => m.get("openrouter_reasoning_details").cloned(),
            _ => None,
        }),
        _ => None,
    };
    let reasoning_text = reasoning_part.and_then(|p| match p {
        UIMessagePart::Reasoning { reasoning, .. } => Some(reasoning.as_str()),
        _ => None,
    });
    let has_reasoning = !reasoning_text.unwrap_or("").is_empty()
        || reasoning_details
            .as_ref()
            .map(|v| v.as_array().is_some_and(|a| !a.is_empty()))
            .unwrap_or(false);
    if !has_usable_content && !has_reasoning && tools.is_empty() {
        return None;
    }

    let mut obj = Map::new();
    obj.insert("role".into(), Value::String("assistant".into()));

    // Mistral 不接受 reasoning_content，思考内容要作为 content 里的 thinking 块回传
    let mistral_thinking =
        if has_reasoning && replay_format == ReasoningReplayFormat::MistralThinkingChunk {
            Some(reasoning_text.unwrap_or("").to_string())
        } else {
            None
        };

    if has_reasoning && mistral_thinking.is_none() {
        match reasoning_details {
            Some(details) if !details.as_array().map(|a| a.is_empty()).unwrap_or(true) => {
                obj.insert("reasoning_details".into(), details);
            }
            _ => {
                obj.insert(
                    "reasoning_content".into(),
                    Value::String(reasoning_text.unwrap_or("").to_string()),
                );
            }
        }
    }

    if mistral_thinking.is_none() && content_parts.is_empty() {
        obj.insert("content".into(), Value::String(String::new()));
    } else if mistral_thinking.is_none() && content_parts.len() == 1 {
        match content_parts[0] {
            UIMessagePart::Text { text, .. } => {
                obj.insert("content".into(), Value::String(text.clone()))
            }
            _ => obj.insert("content".into(), content_blocks(content_parts, None)),
        };
    } else {
        obj.insert(
            "content".into(),
            content_blocks(content_parts, mistral_thinking.as_deref()),
        );
    }

    if !tools.is_empty() {
        let tool_calls: Vec<Value> = tools
            .iter()
            .map(|part| {
                let UIMessagePart::Tool {
                    tool_call_id,
                    tool_name,
                    input,
                    ..
                } = part
                else {
                    unreachable!()
                };
                json!({
                    "id": tool_call_id,
                    "type": "function",
                    "function": {
                        "name": tool_name,
                        // inputAsJson() 归一化，避免流式中断导致的残缺 JSON 被发送
                        "arguments": input_as_json_string(input),
                    }
                })
            })
            .collect();
        obj.insert("tool_calls".into(), Value::Array(tool_calls));
    }

    Some(Value::Object(obj))
}

fn content_blocks(content_parts: &[&UIMessagePart], mistral_thinking: Option<&str>) -> Value {
    let mut blocks: Vec<Value> = Vec::new();
    if let Some(thinking) = mistral_thinking {
        blocks.push(json!({
            "type": "thinking",
            "thinking": [{"type": "text", "text": thinking}]
        }));
    }
    for part in content_parts {
        match part {
            UIMessagePart::Text { text, .. } => blocks.push(json!({"type": "text", "text": text})),
            UIMessagePart::Image { url, .. } => match encode_image_url(url) {
                Some(encoded) => {
                    blocks.push(json!({"type": "image_url", "image_url": {"url": encoded}}))
                }
                None => blocks.push(json!({"type": "text", "text": ""})),
            },
            _ => {}
        }
    }
    Value::Array(blocks)
}

fn build_non_assistant_message(message: &UIMessage) -> Value {
    let role = match message.role {
        MessageRole::System => "system",
        MessageRole::User => "user",
        MessageRole::Assistant => "assistant",
        MessageRole::Tool => "tool",
    };
    // isOnlyTextPart：可发送部分（text+image）恰好为一条纯文本时，content 用字符串形态
    let sendable = message
        .parts
        .iter()
        .filter(|p| matches!(p, UIMessagePart::Text { .. } | UIMessagePart::Image { .. }))
        .count();
    let texts = message
        .parts
        .iter()
        .filter(|p| matches!(p, UIMessagePart::Text { .. }))
        .count();
    if sendable == 1 && texts == 1 {
        let text = message.parts.iter().find_map(|p| match p {
            UIMessagePart::Text { text, .. } => Some(text.clone()),
            _ => None,
        });
        return json!({"role": role, "content": text});
    }
    let content = content_blocks(
        &message
            .parts
            .iter()
            .filter(|p| matches!(p, UIMessagePart::Text { .. } | UIMessagePart::Image { .. }))
            .collect::<Vec<_>>(),
        None,
    );
    json!({"role": role, "content": content})
}

/// `toToolResultContent`：无图片（或模型不支持图片输入）时拼成字符串，否则多模态数组
fn tool_result_content(output: &[UIMessagePart], supports_image_input: bool) -> Value {
    let has_image_to_send = output
        .iter()
        .any(|p| matches!(p, UIMessagePart::Image { .. }) && supports_image_input);
    if !has_image_to_send {
        let joined = output
            .iter()
            .filter_map(|part| match part {
                UIMessagePart::Text { text, .. } => Some(text.clone()),
                UIMessagePart::Image { .. } => Some(
                    "[Image output omitted: current model does not support image input]".into(),
                ),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n");
        return Value::String(joined);
    }
    let mut blocks = Vec::new();
    for part in output {
        match part {
            UIMessagePart::Text { text, .. } => {
                if !text.trim().is_empty() {
                    blocks.push(json!({"type": "text", "text": text}));
                }
            }
            UIMessagePart::Image { url, .. } => match encode_image_url(url) {
                Some(encoded) => {
                    blocks.push(json!({"type": "image_url", "image_url": {"url": encoded}}))
                }
                None => blocks.push(
                    json!({"type": "text", "text": "Error: Failed to encode image to base64"}),
                ),
            },
            _ => {}
        }
    }
    Value::Array(blocks)
}

/// `Tool.inputAsJson().toString()`：空白按 `{}`；解析失败回 `{}`
fn input_as_json_string(input: &str) -> String {
    if input.trim().is_empty() {
        return "{}".to_string();
    }
    match serde_json::from_str::<Value>(input) {
        Ok(v) => v.to_string(),
        Err(_) => "{}".to_string(),
    }
}

/// `Image.encodeBase64()`：data:/http 原样透传；file:// 读文件编码（M4 不做压缩，M5 补 EXIF/压缩管线）
fn encode_image_url(url: &str) -> Option<String> {
    if url.starts_with("data:") || url.starts_with("http") {
        return Some(url.to_string());
    }
    if let Some(path) = url.strip_prefix("file://") {
        let path = path.trim_start_matches('/');
        let data = std::fs::read(path).ok()?;
        let mime = guess_image_mime(path);
        Some(format!("data:{mime};base64,{}", base64_encode(&data)))
    } else {
        None
    }
}

fn guess_image_mime(path: &str) -> &'static str {
    match path.rsplit('.').next().map(|e| e.to_lowercase()).as_deref() {
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("bmp") => "image/bmp",
        Some("svg") => "image/svg+xml",
        _ => "image/png",
    }
}

fn base64_encode(data: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(data)
}

/// usage 累计（供 agent 循环用；Kotlin usage.sum()）
pub fn sum_usage(a: Option<&TokenUsage>, b: Option<&TokenUsage>) -> Option<TokenUsage> {
    match (a, b) {
        (None, x) | (x, None) => x.copied(),
        (Some(a), Some(b)) => Some(a.add(b)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::{AiTool, ModelAbility, ModelInfo};
    use crate::ui::part::ReasoningType;
    use serde_json::json;

    fn config(base_url: &str) -> OpenAiConfig {
        OpenAiConfig {
            id: "p1".into(),
            api_key: "sk-test".into(),
            base_url: base_url.into(),
            chat_completions_path: "/chat/completions".into(),
            include_history_reasoning: true,
            custom_headers: Vec::new(),
        }
    }

    fn params(model_id: &str, level: ReasoningLevel) -> GenerationParams {
        let mut p = GenerationParams::new(ModelInfo {
            model_id: model_id.into(),
            abilities: vec![ModelAbility::Reasoning, ModelAbility::Tool],
            ..Default::default()
        });
        p.reasoning_level = level;
        p.temperature = Some(0.7);
        p.max_tokens = Some(1024);
        p
    }

    fn body(base_url: &str, model_id: &str, level: ReasoningLevel) -> Value {
        build_chat_completion_request(&config(base_url), &params(model_id, level), &[], true)
    }

    #[test]
    fn tools_passthrough_when_abilities_unset() {
        // #30 v2：abilities 空 = 未配置，工具照发（上游裁决）
        let mut p = GenerationParams::new(ModelInfo {
            model_id: "m1".into(),
            abilities: vec![],
            ..Default::default()
        });
        p.tools = vec![AiTool {
            name: "search_web".into(),
            description: "d".into(),
            parameters: None,
        }];
        let body = build_chat_completion_request(&config("https://a.b/v1"), &p, &[], true);
        assert!(body.get("tools").is_some());
    }

    #[test]
    fn tools_dropped_when_explicitly_no_tool() {
        // 显式配置（abilities 非空）且缺 Tool → 剥（#4 语义保留）
        let mut p = GenerationParams::new(ModelInfo {
            model_id: "m1".into(),
            abilities: vec![ModelAbility::Reasoning],
            ..Default::default()
        });
        p.tools = vec![AiTool {
            name: "search_web".into(),
            description: "d".into(),
            parameters: None,
        }];
        let body = build_chat_completion_request(&config("https://a.b/v1"), &p, &[], true);
        assert!(body.get("tools").is_none());
    }

    #[test]
    fn host_of_rules() {
        assert_eq!(host_of("https://api.openai.com/v1"), "api.openai.com");
        assert_eq!(host_of("https://openrouter.ai/api/v1"), "openrouter.ai");
        assert_eq!(host_of("http://localhost:8080/x"), "localhost");
        assert_eq!(host_of("api.deepseek.com"), "api.deepseek.com");
        assert_eq!(host_of("https://API.Moonshot.CN"), "api.moonshot.cn");
    }

    #[test]
    fn url_join() {
        assert_eq!(
            config("https://a.b/v1").chat_completions_url(),
            "https://a.b/v1/chat/completions"
        );
        assert_eq!(
            config("https://a.b/v1/").chat_completions_url(),
            "https://a.b/v1/chat/completions"
        );
        assert_eq!(
            config("https://a.b").chat_completions_url(),
            "https://a.b/chat/completions"
        );
    }

    #[test]
    fn temperature_masked_for_restricted_models() {
        let b = body("https://api.openai.com/v1", "gpt-5", ReasoningLevel::Auto);
        assert!(b.get("temperature").is_none());
        assert!(b.get("top_p").is_none());
        let b = body("https://api.openai.com/v1", "o3-mini", ReasoningLevel::Auto);
        assert!(b.get("temperature").is_none());
        let b = body(
            "https://api.deepseek.com/v1",
            "deepseek-chat",
            ReasoningLevel::Auto,
        );
        assert_eq!(b["temperature"], json!(0.7));
    }

    #[test]
    fn stream_options_mistral_exception() {
        let b = body("https://api.openai.com/v1", "gpt-4o", ReasoningLevel::Auto);
        assert_eq!(b["stream_options"], json!({"include_usage": true}));
        let b = body(
            "https://api.mistral.ai/v1",
            "mistral-large",
            ReasoningLevel::Auto,
        );
        assert!(b.get("stream_options").is_none());
    }

    #[test]
    fn reasoning_dialects() {
        // openrouter
        let b = body(
            "https://openrouter.ai/api/v1",
            "deepseek-r1",
            ReasoningLevel::Low,
        );
        assert_eq!(b["reasoning"], json!({"effort": "low"}));
        let b = body(
            "https://openrouter.ai/api/v1",
            "deepseek-r1",
            ReasoningLevel::Off,
        );
        assert_eq!(b["reasoning"], json!({"effort": "none"}));
        let b = body(
            "https://openrouter.ai/api/v1",
            "deepseek-r1",
            ReasoningLevel::Auto,
        );
        assert_eq!(b["reasoning"], json!({"enabled": true}));
        // deepseek：thinking + reasoning_effort（medium→high）
        let b = body(
            "https://api.deepseek.com/v1",
            "deepseek-reasoner",
            ReasoningLevel::Medium,
        );
        assert_eq!(b["thinking"], json!({"type": "enabled"}));
        assert_eq!(b["reasoning_effort"], json!("high"));
        let b = body(
            "https://api.deepseek.com/v1",
            "deepseek-reasoner",
            ReasoningLevel::Auto,
        );
        assert_eq!(b["thinking"], json!({"type": "enabled"}));
        assert!(b.get("reasoning_effort").is_none());
        // moonshot K2.6 keep:all
        let b = body(
            "https://api.moonshot.cn/v1",
            "moonshotai/kimi-k2.6",
            ReasoningLevel::High,
        );
        assert_eq!(b["thinking"], json!({"type": "enabled", "keep": "all"}));
        // K2.5 不带 keep
        let b = body(
            "https://api.moonshot.cn/v1",
            "kimi-k2.5",
            ReasoningLevel::High,
        );
        assert_eq!(b["thinking"], json!({"type": "enabled"}));
        // siliconflow 白名单模型 → enable_thinking
        let b = body(
            "https://api.siliconflow.cn/v1",
            "Qwen/Qwen3-32B",
            ReasoningLevel::High,
        );
        assert_eq!(b["enable_thinking"], json!(true));
        assert!(b.get("reasoning_effort").is_none());
        // 默认方言
        let b = body(
            "https://api.together.xyz/v1",
            "some-model",
            ReasoningLevel::High,
        );
        assert_eq!(b["reasoning_effort"], json!("high"));
        // mistral 不支持
        let b = body(
            "https://api.mistral.ai/v1",
            "mistral-large",
            ReasoningLevel::High,
        );
        assert!(
            b.get("reasoning").is_none()
                && b.get("reasoning_effort").is_none()
                && b.get("thinking").is_none()
        );
    }

    #[test]
    fn tools_only_when_model_has_tool_ability() {
        let mut p = params("gpt-4o", ReasoningLevel::Off);
        p.model.abilities = vec![ModelAbility::Tool];
        p.tools = vec![AiTool {
            name: "get_weather".into(),
            description: "d".into(),
            parameters: None,
        }];
        let b = build_chat_completion_request(&config("https://api.openai.com/v1"), &p, &[], true);
        assert_eq!(b["tools"][0]["function"]["name"], json!("get_weather"));
        assert_eq!(
            b["tools"][0]["function"]["parameters"],
            json!({"type": "object", "properties": {}})
        );
        // 显式配置（非空）且缺 Tool → 不发 tools（#4 语义保留）
        p.model.abilities = vec![ModelAbility::Reasoning];
        let b = build_chat_completion_request(&config("https://api.openai.com/v1"), &p, &[], true);
        assert!(b.get("tools").is_none());
        // #30 v2：空 abilities = 未配置 → 照发（上游裁决；
        // 详见 tools_passthrough_when_abilities_unset）
        p.model.abilities = Vec::new();
        let b = build_chat_completion_request(&config("https://api.openai.com/v1"), &p, &[], true);
        assert!(b.get("tools").is_some());
    }

    fn text(s: &str) -> UIMessagePart {
        UIMessagePart::text(s)
    }

    fn reasoning(s: &str) -> UIMessagePart {
        UIMessagePart::Reasoning {
            reasoning: s.into(),
            created_at: "2025-01-01T00:00:00Z".into(),
            finished_at: None,
            metadata: None,
            reasoning_type: ReasoningType::ReasoningText,
        }
    }

    fn tool(id: &str, name: &str, input: &str, output: Vec<UIMessagePart>) -> UIMessagePart {
        UIMessagePart::Tool {
            tool_call_id: id.into(),
            tool_name: name.into(),
            input: input.into(),
            output,
            approval_state: Default::default(),
            metadata: None,
            started_at: None,
            finished_at: None,
        }
    }

    #[test]
    fn simple_messages() {
        let messages = vec![UIMessage::system("sys"), UIMessage::user("hello")];
        let out = build_messages(
            &messages,
            true,
            ReasoningReplayFormat::ReasoningContent,
            &[Modality::Text],
        );
        assert_eq!(out[0], json!({"role": "system", "content": "sys"}));
        assert_eq!(out[1], json!({"role": "user", "content": "hello"}));
    }

    #[test]
    fn user_with_image_uses_blocks() {
        let mut m = UIMessage::builder(MessageRole::User);
        m = m.part(text("see this")).part(UIMessagePart::Image {
            url: "data:image/png;base64,AAA".into(),
            metadata: None,
        });
        let out = build_messages(
            &[m.build()],
            true,
            ReasoningReplayFormat::ReasoningContent,
            &[Modality::Text],
        );
        assert_eq!(
            out[0]["content"],
            json!([
                {"type": "text", "text": "see this"},
                {"type": "image_url", "image_url": {"url": "data:image/png;base64,AAA"}}
            ])
        );
    }

    #[test]
    fn assistant_replay_reasoning_and_tools() {
        let mut m = UIMessage::builder(MessageRole::Assistant);
        m = m
            .part(reasoning("deep thought"))
            .part(text("let me check"))
            .part(tool(
                "c1",
                "get_weather",
                "{\"city\":\"BJ\"}",
                vec![text("sunny")],
            ))
            .part(text("done"));
        let out = build_messages(
            &[m.build()],
            true,
            ReasoningReplayFormat::ReasoningContent,
            &[Modality::Text],
        );
        // 首 group content → 与 tool_calls 合成一条 assistant；紧跟 tool result；再尾 content
        assert_eq!(out.len(), 3);
        assert_eq!(
            out[0],
            json!({"role": "assistant", "reasoning_content": "deep thought", "content": "let me check", "tool_calls": [{
                "id": "c1", "type": "function",
                "function": {"name": "get_weather", "arguments": "{\"city\":\"BJ\"}"}
            }]})
        );
        assert_eq!(
            out[1],
            json!({"role": "tool", "tool_call_id": "c1", "content": "sunny"})
        );
        assert_eq!(out[2], json!({"role": "assistant", "content": "done"}));
    }

    #[test]
    fn history_reasoning_disabled() {
        let mut m = UIMessage::builder(MessageRole::Assistant);
        m = m.part(reasoning("hidden")).part(text("answer"));
        let out = build_messages(
            &[m.build()],
            false,
            ReasoningReplayFormat::ReasoningContent,
            &[Modality::Text],
        );
        assert_eq!(out[0], json!({"role": "assistant", "content": "answer"}));
        assert!(out[0].get("reasoning_content").is_none());
    }

    #[test]
    fn mistral_thinking_replay() {
        let mut m = UIMessage::builder(MessageRole::Assistant);
        m = m.part(reasoning("think")).part(text("answer"));
        let out = build_messages(
            &[m.build()],
            true,
            ReasoningReplayFormat::MistralThinkingChunk,
            &[Modality::Text],
        );
        assert_eq!(
            out[0]["content"],
            json!([
                {"type": "thinking", "thinking": [{"type": "text", "text": "think"}]},
                {"type": "text", "text": "answer"}
            ])
        );
        assert!(out[0].get("reasoning_content").is_none());
    }

    #[test]
    fn openrouter_reasoning_details_replay() {
        let mut m = UIMessage::builder(MessageRole::Assistant);
        m = m
            .part(UIMessagePart::Reasoning {
                reasoning: "r".into(),
                created_at: "2025-01-01T00:00:00Z".into(),
                finished_at: None,
                metadata: Some(json!({"openrouter_reasoning_details": [{"type": "reasoning.text", "text": "r"}]})),
                reasoning_type: ReasoningType::ReasoningText,
            })
            .part(text("answer"));
        let out = build_messages(
            &[m.build()],
            true,
            ReasoningReplayFormat::OpenrouterDetails,
            &[Modality::Text],
        );
        assert_eq!(
            out[0]["reasoning_details"],
            json!([{"type": "reasoning.text", "text": "r"}])
        );
        assert!(out[0].get("reasoning_content").is_none());
    }

    #[test]
    fn broken_tool_input_normalized() {
        let mut m = UIMessage::builder(MessageRole::Assistant);
        m = m.part(tool("c1", "f", "{\"city\":", vec![text("ok")]));
        let out = build_messages(
            &[m.build()],
            true,
            ReasoningReplayFormat::ReasoningContent,
            &[Modality::Text],
        );
        assert_eq!(
            out[0]["tool_calls"][0]["function"]["arguments"],
            json!("{}")
        );
    }

    #[test]
    fn tool_result_with_image_when_unsupported() {
        let mut m = UIMessage::builder(MessageRole::Assistant);
        m = m.part(tool(
            "c1",
            "f",
            "{}",
            vec![
                text("a"),
                UIMessagePart::Image {
                    url: "data:image/png;base64,B".into(),
                    metadata: None,
                },
            ],
        ));
        let msg = m.build();
        // 模型不支持图片输入 → 字符串形态，图片降级为占位文本
        let out = build_messages(
            std::slice::from_ref(&msg),
            true,
            ReasoningReplayFormat::ReasoningContent,
            &[Modality::Text],
        );
        assert_eq!(
            out[1]["content"],
            json!("a\n[Image output omitted: current model does not support image input]")
        );
        // 支持图片输入 → 多模态数组
        let out = build_messages(
            std::slice::from_ref(&msg),
            true,
            ReasoningReplayFormat::ReasoningContent,
            &[Modality::Text, Modality::Image],
        );
        assert_eq!(out[1]["content"][0], json!({"type": "text", "text": "a"}));
        assert_eq!(out[1]["content"][1]["type"], json!("image_url"));
    }

    #[test]
    fn custom_body_merge() {
        let mut p = params("gpt-4o", ReasoningLevel::Off);
        p.custom_body = vec![
            CustomBody {
                key: "thinking".into(),
                value: json!({"budget": 100}),
            },
            CustomBody {
                key: "thinking".into(),
                value: json!({"type": "enabled"}),
            },
            CustomBody {
                key: "flag".into(),
                value: json!(true),
            },
        ];
        let b = build_chat_completion_request(&config("https://api.openai.com/v1"), &p, &[], true);
        assert_eq!(b["thinking"], json!({"budget": 100, "type": "enabled"}));
        assert_eq!(b["flag"], json!(true));
    }
}
