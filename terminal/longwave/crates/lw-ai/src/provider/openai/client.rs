//! OpenAI Chat Completions 客户端：reqwest SSE → decoder → StreamChunk 流；
//! 以及非流式 generateText（`ChatCompletionsAPI.generateText` 移植）。
use async_trait::async_trait;
use futures_util::StreamExt;
use serde_json::Value;
use tokio::sync::mpsc;

use crate::agent::AiProvider;
use crate::provider::openai::decoder::{self, ChatCompletionsStreamDecoder};
use crate::provider::openai::error;
use crate::provider::openai::request::build_chat_completion_request;
use crate::provider::types::{
    GenerationParams, OpenAiConfig, ProviderError, TextGenerationResult, UIMessageParts,
};
use crate::ui::chunk::StreamChunk;
use crate::ui::part::{ReasoningType, UIMessagePart};
use crate::ui::time;
use crate::ui::{MessageRole, UIMessage};

/// apiKey 按 `[\s,]+` 拆分轮转（KeyRoulette.DefaultKeyRoulette 的随机形态；
/// LRU 持久化轮转对 API 契约不可见，M4 不做）
pub fn pick_api_key(api_key: &str) -> String {
    let keys: Vec<&str> = api_key
        .split_whitespace()
        .flat_map(|s| s.split(','))
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect();
    // 去重保序
    let mut seen = Vec::new();
    for k in keys {
        if !seen.contains(&k) {
            seen.push(k);
        }
    }
    if seen.is_empty() {
        return api_key.to_string();
    }
    seen[getrandom_index() % seen.len()].to_string()
}

fn getrandom_index() -> usize {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    (std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos())
    .hash(&mut hasher);
    std::thread::current().name().hash(&mut hasher);
    (hasher.finish() as usize) % 1_000_000
}

/// refer 头方言（configureReferHeaders）
fn apply_refer_headers(builder: reqwest::RequestBuilder, host: &str) -> reqwest::RequestBuilder {
    match host {
        "aihubmix.com" => builder.header("APP-Code", "DKHA9468"),
        "openrouter.ai" => builder
            .header("X-Title", "RikkaHub")
            .header("HTTP-Referer", "https://rikka-ai.com"),
        _ => builder,
    }
}

pub struct OpenAiChatClient {
    http: reqwest::Client,
}

impl Default for OpenAiChatClient {
    fn default() -> Self {
        Self::new()
    }
}

impl OpenAiChatClient {
    pub fn new() -> Self {
        Self {
            http: reqwest::Client::new(),
        }
    }

    /// 组装带全部 header 的 POST 请求（流式与非流式共用）
    fn post_json(
        &self,
        config: &OpenAiConfig,
        params: &GenerationParams,
        body: &Value,
    ) -> reqwest::RequestBuilder {
        let host = crate::provider::openai::request::host_of(&config.base_url);
        let url = config.chat_completions_url();

        // 请求级 header 覆盖 provider 级同名 header
        let mut headers: Vec<(String, String)> = Vec::new();
        for h in &config.custom_headers {
            if h.name.trim().is_empty() {
                continue;
            }
            if !params
                .custom_headers
                .iter()
                .any(|rh| rh.name.eq_ignore_ascii_case(&h.name))
            {
                headers.push((h.name.clone(), h.value.clone()));
            }
        }
        for h in &params.custom_headers {
            if h.name.trim().is_empty() {
                continue;
            }
            headers.push((h.name.clone(), h.value.clone()));
        }

        let mut request = self
            .http
            .post(&url)
            .header("Content-Type", "application/json")
            .header(
                "Authorization",
                format!("Bearer {}", pick_api_key(&config.api_key)),
            )
            .json(body);
        for (name, value) in headers {
            request = request.header(name, value);
        }
        request = apply_refer_headers(request, &host);
        if let Some(session_id) = &params.session_id {
            request = request.header("X-Session-ID", session_id.clone());
            if host == "opencode.ai" {
                request = request.header("x-opencode-session", session_id.clone());
            }
        }
        request
    }

    /// 建连后的 HTTP 错误统一转 ProviderError（与 stream_chat 一致）
    async fn check_response(
        response: reqwest::Response,
    ) -> Result<reqwest::Response, ProviderError> {
        let status = response.status();
        if !status.is_success() {
            let body = response.text().await.unwrap_or_default();
            return Err(if body.trim().is_empty() {
                ProviderError::RequestFailed {
                    status: status.as_u16(),
                    body,
                }
            } else {
                let mut err = error::parse_error_body(&body);
                if let ProviderError::Http { status: s, .. } = &mut err {
                    *s = Some(status.as_u16());
                }
                err
            });
        }
        Ok(response)
    }

    /// 发起流式对话；返回的事件流以 Finish chunk 或 Err 终止。
    /// HTTP 建连阶段的失败直接同步返回 Err。
    pub async fn stream_chat(
        &self,
        config: &OpenAiConfig,
        params: &GenerationParams,
        messages: &[UIMessage],
    ) -> Result<mpsc::UnboundedReceiver<Result<StreamChunk, ProviderError>>, ProviderError> {
        let body = build_chat_completion_request(config, params, messages, true);
        let request = self.post_json(config, params, &body);

        let response = request
            .send()
            .await
            .map_err(|e| ProviderError::Transport(e.to_string()))?;
        let response = Self::check_response(response).await?;

        let (tx, rx) = mpsc::unbounded_channel();
        let mut stream = response.bytes_stream();
        tokio::spawn(async move {
            let mut decoder = ChatCompletionsStreamDecoder::new();
            let mut pending = String::new();
            let mut data_lines: Vec<String> = Vec::new();
            let mut completed = false;

            loop {
                // #29：下游丢弃 rx（电台 cancel / 调用方不再消费）→ 立即中止上游连接，
                // 不等下一个 chunk 到达才发现 send 失败。
                let next = tokio::select! {
                    biased;
                    _ = tx.closed() => return,
                    next = stream.next() => next,
                };
                let Some(chunk) = next else {
                    break;
                };
                let Ok(bytes) = chunk else {
                    break;
                };
                pending.push_str(&String::from_utf8_lossy(&bytes));
                // 逐行消费（\r\n / \n / \r 都是行尾）
                while let Some(line) = take_line(&mut pending) {
                    if line.is_empty() {
                        // 事件边界：dispatch
                        if data_lines.is_empty() {
                            continue;
                        }
                        let data = data_lines.join("\n");
                        data_lines.clear();
                        match decoder.accept(&data) {
                            Ok(result) => {
                                for chunk in result.chunks {
                                    if tx.send(Ok(chunk)).is_err() {
                                        return;
                                    }
                                }
                                if result.completed {
                                    completed = true;
                                    break;
                                }
                            }
                            Err(e) => {
                                let _ = tx.send(Err(e));
                                return;
                            }
                        }
                    } else if let Some(rest) = line.strip_prefix("data:") {
                        data_lines.push(rest.strip_prefix(' ').unwrap_or(rest).to_string());
                    }
                    // 其余字段（id/event/retry/注释）对 OpenAI 协议无用，忽略
                }
                if completed {
                    return;
                }
            }
            // 流结束（EOF 无 [DONE]）：decoder 收尾发 Finish
            for chunk in decoder.on_closed() {
                let _ = tx.send(Ok(chunk));
            }
        });
        Ok(rx)
    }

    /// 非流式对话（`generateText`）：一次请求拿完整结果。
    pub async fn generate_text(
        &self,
        config: &OpenAiConfig,
        params: &GenerationParams,
        messages: &[UIMessage],
    ) -> Result<TextGenerationResult, ProviderError> {
        let body = build_chat_completion_request(config, params, messages, false);
        let request = self.post_json(config, params, &body);

        let response = request
            .send()
            .await
            .map_err(|e| ProviderError::Transport(e.to_string()))?;
        let response = Self::check_response(response).await?;
        let body_str = response
            .text()
            .await
            .map_err(|e| ProviderError::Transport(e.to_string()))?;

        let value: Value = serde_json::from_str(&body_str)
            .map_err(|e| ProviderError::InvalidResponse(format!("invalid json response: {e}")))?;
        let obj = value
            .as_object()
            .ok_or_else(|| ProviderError::InvalidResponse("choices is null".into()))?;

        let id = obj
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let model = obj
            .get("model")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let choice = obj
            .get("choices")
            .and_then(Value::as_array)
            .and_then(|a| a.first())
            .and_then(Value::as_object)
            .ok_or_else(|| ProviderError::InvalidResponse("choices is null".into()))?;
        let message = choice
            .get("message")
            .and_then(Value::as_object)
            .ok_or_else(|| ProviderError::InvalidResponse("message is null".into()))?;
        let finish_reason = choice
            .get("finish_reason")
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .to_string();
        let usage = obj
            .get("usage")
            .and_then(Value::as_object)
            .and_then(decoder::parse_usage);

        Ok(TextGenerationResult {
            id,
            model,
            message: parse_message(message)?,
            finish_reason,
            usage,
        })
    }
}

/// `ChatCompletionsAPI.parseMessage`：响应里的 message 对象 → parts+annotations
fn parse_message(obj: &serde_json::Map<String, Value>) -> Result<UIMessageParts, ProviderError> {
    let role = MessageRole::from_value_or_null(obj.get("role").and_then(Value::as_str))
        .unwrap_or(MessageRole::Assistant);

    let (content, content_reasoning) = decoder::parse_chat_completions_content(obj.get("content"));
    let reasoning = obj
        .get("reasoning_content")
        .and_then(Value::as_str)
        .or_else(|| obj.get("reasoning").and_then(Value::as_str))
        .or(content_reasoning.as_deref());
    let reasoning_metadata = obj
        .get("reasoning_details")
        .and_then(Value::as_array)
        .map(|details| serde_json::json!({ "openrouter_reasoning_details": details.clone() }));

    let mut parts: Vec<UIMessagePart> = Vec::new();
    let has_reasoning = reasoning.is_some_and(|s| !s.is_empty());
    if has_reasoning || reasoning_metadata.is_some() {
        parts.push(UIMessagePart::Reasoning {
            reasoning: reasoning.unwrap_or_default().to_string(),
            created_at: time::kotlinx_instant_now(),
            finished_at: None,
            metadata: reasoning_metadata,
            reasoning_type: ReasoningType::default(),
        });
    }
    if let Some(tool_calls) = obj.get("tool_calls").and_then(Value::as_array) {
        for tool_call in tool_calls {
            let call = tool_call.as_object().cloned().unwrap_or_default();
            let type_ = call.get("type").and_then(Value::as_str);
            if let Some(t) = type_.filter(|t| !t.is_empty()) {
                if t != "function" {
                    return Err(ProviderError::InvalidResponse(format!(
                        "tool call type not supported: {t}"
                    )));
                }
            }
            let function = call.get("function").and_then(Value::as_object);
            parts.push(UIMessagePart::Tool {
                tool_call_id: call
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                tool_name: function
                    .and_then(|f| f.get("name"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                input: function
                    .and_then(|f| f.get("arguments"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                output: Vec::new(),
                approval_state: Default::default(),
                metadata: None,
                started_at: None,
                finished_at: None,
            });
        }
    }
    if !content.is_empty() {
        parts.push(UIMessagePart::Text {
            text: content,
            metadata: None,
        });
    }
    if let Some(images) = obj.get("images").and_then(Value::as_array) {
        for image in images {
            let Some(image_obj) = image.as_object() else {
                continue;
            };
            if image_obj.get("type").and_then(Value::as_str) != Some("image_url") {
                continue;
            }
            let Some(url) = image_obj
                .get("image_url")
                .and_then(Value::as_object)
                .and_then(|i| i.get("url"))
                .and_then(Value::as_str)
            else {
                continue;
            };
            if !url.starts_with("data:image") {
                return Err(ProviderError::InvalidResponse(
                    "Only data uri is supported".into(),
                ));
            }
            // 非流式保留完整 data URL（与流式剥前缀不同，对齐 Kotlin）
            parts.push(UIMessagePart::Image {
                url: url.to_string(),
                metadata: None,
            });
        }
    }

    let annotations_obj = obj.get("annotations").and_then(Value::as_array);
    let annotations = match annotations_obj {
        Some(arr) => {
            let refs: Vec<&Value> = arr.iter().collect();
            decoder::parse_annotations(&refs)?
        }
        None => Vec::new(),
    };

    Ok(UIMessageParts {
        role,
        parts,
        annotations,
    })
}

/// 从缓冲取出一行（消费行尾符）。None = 还没有完整行。
fn take_line(buf: &mut String) -> Option<String> {
    let bytes = buf.as_bytes();
    for (i, &b) in bytes.iter().enumerate() {
        if b == b'\n' || b == b'\r' {
            let line = buf[..i].to_string();
            let mut consume = i + 1;
            // \r\n 一对行尾
            if b == b'\r' && bytes.get(i + 1) == Some(&b'\n') {
                consume += 1;
            }
            buf.drain(..consume);
            return Some(line);
        }
    }
    None
}

/// AgentLoop 用的 provider 接线：参数顺序按 AiProvider trait 适配
#[async_trait]
impl AiProvider for OpenAiChatClient {
    async fn stream_text(
        &self,
        config: &OpenAiConfig,
        messages: &[UIMessage],
        params: &GenerationParams,
    ) -> Result<mpsc::UnboundedReceiver<Result<StreamChunk, ProviderError>>, ProviderError> {
        self.stream_chat(config, params, messages).await
    }

    async fn generate_text(
        &self,
        config: &OpenAiConfig,
        messages: &[UIMessage],
        params: &GenerationParams,
    ) -> Result<TextGenerationResult, ProviderError> {
        self.generate_text(config, params, messages).await
    }
}
