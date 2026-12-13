//! `StationProxyProvider`：Longwave Station（用户自建电台）AI 代理客户端。
//!
//! 契约 = `D:\LONGWAVE_archive\docs\LONGWAVE_STATION_API.md` v0.3 §1（S3 冻结）：
//! - `POST {base}/v1/chat/stream`，`Authorization: Bearer <token>` + `X-LW-Protocol: 1`；
//! - 响应 = SSE，帧内单个 `data:` JSON 信封 `{"v":1,"seq":n,"event":<StreamChunk>}`，
//!   中途错误 `{"v":1,"seq":n,"error":{code,message}}`（发完即关流）；
//! - 建连失败（流未开始）= 非 SSE 的 `{"error":{code,message}}` → 直接 Err 返回；
//! - 未知 `event.type` 必须忽略（向前兼容，随 station 升级）。
//!
//! 参数通道复用 `AiProvider` 的 `OpenAiConfig` 签名（trait 不动）：
//! - `config.id` → `providerRef`（电台内 provider id；S4 provider 同步后本地树镜像同名 id）；
//! - `params.model.model_id` → `model`（电台接受 model.id 或 modelId，取后者恒稳）；
//! - `config.base_url` / `config.api_key` **不用**：电台地址与 token 在构造期注入
//!   （来自 settings 顶层 `stationConfig`，lw-server 装配）。
//!
//! 无流式端点 ⇒ `generate_text` = 拉流后用 `StreamChunkHandler` 折叠成完整消息。

use async_trait::async_trait;
use futures_util::StreamExt;
use serde_json::{json, Value};
use tokio::sync::mpsc;

use crate::agent::AiProvider;
use crate::provider::types::{
    GenerationParams, OpenAiConfig, ProviderError, TextGenerationResult, UIMessageParts,
};
use crate::ui::chunk::StreamChunk;
use crate::ui::handler::StreamChunkHandler;
use crate::ui::{MessageRole, TokenUsage, UIMessage};

/// 电台连接参数（settings `stationConfig` 的解析结果）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StationConfig {
    /// 例 `http://192.168.1.5:19080`（无尾部斜杠）
    pub base_url: String,
    /// Bearer token（`lw_` + 32 hex，管理台签发）
    pub token: String,
}

impl StationConfig {
    /// settings 树顶层 `stationConfig` → Some；缺省/未启用 → None
    pub fn from_settings(tree: &Value) -> Option<Self> {
        let raw = tree.get("stationConfig")?.as_object()?;
        if !raw.get("enabled").and_then(Value::as_bool).unwrap_or(false) {
            return None;
        }
        let base_url = normalize_station_base_url(
            raw.get("baseUrl").and_then(Value::as_str).unwrap_or_default(),
        );
        if base_url.is_empty() {
            return None;
        }
        let token = raw
            .get("token")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        Some(Self { base_url, token })
    }

    /// 连接阶段超时：`https://` 打到明文端口时 TLS 握手会一直等，快速失败给出
    /// 明确错误（否则界面要挂满 60s 才报超时）。
    pub const CONNECT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(8);
}

/// 规范化用户填的电台地址：
/// - 去空白、尾斜杠；
/// - 去掉误粘的 `/dav`（同步页展示的是 WebDAV 地址，用户常整段复制）；
/// - 缺 scheme 时按明文 `http://` 补齐（自建电台默认明文；HTTPS 反代则保留 https）。
pub fn normalize_station_base_url(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches('/');
    let lower = trimmed.to_ascii_lowercase();
    let base = if lower.ends_with("/dav") {
        &trimmed[..trimmed.len() - 4]
    } else {
        trimmed
    };
    let base = base.trim_end_matches('/');
    if base.is_empty() {
        return String::new();
    }
    if base.contains("://") {
        base.to_string()
    } else {
        format!("http://{base}")
    }
}

pub struct StationProxyProvider {
    http: reqwest::Client,
    endpoint: StationConfig,
}

impl StationProxyProvider {
    pub fn new(endpoint: StationConfig) -> Self {
        let http = reqwest::Client::builder()
            .connect_timeout(StationConfig::CONNECT_TIMEOUT)
            .build()
            .expect("build station http client");
        Self { http, endpoint }
    }

    /// 组 `POST /v1/chat/stream` 请求体（STATION_API §1.4）
    fn chat_body(
        &self,
        config: &OpenAiConfig,
        params: &GenerationParams,
        messages: &[UIMessage],
    ) -> Value {
        let mut options = serde_json::Map::new();
        if let Some(t) = params.temperature {
            options.insert("temperature".into(), json!(t));
        }
        if let Some(p) = params.top_p {
            options.insert("topP".into(), json!(p));
        }
        if let Some(m) = params.max_tokens {
            options.insert("maxTokens".into(), json!(m));
        }
        if params.reasoning_level != crate::provider::types::ReasoningLevel::Auto {
            options.insert(
                "reasoningLevel".into(),
                json!(reasoning_str(params.reasoning_level)),
            );
        }
        if !params.custom_headers.is_empty() {
            options.insert(
                "customHeaders".into(),
                Value::Array(
                    params
                        .custom_headers
                        .iter()
                        .map(|h| json!({ "name": h.name, "value": h.value }))
                        .collect(),
                ),
            );
        }
        if !params.custom_body.is_empty() {
            options.insert(
                "customBody".into(),
                Value::Array(
                    params
                        .custom_body
                        .iter()
                        .map(|b| json!({ "key": b.key, "value": b.value }))
                        .collect(),
                ),
            );
        }
        if !params.tools.is_empty() {
            options.insert(
                "tools".into(),
                Value::Array(
                    params
                        .tools
                        .iter()
                        .map(|t| {
                            json!({
                                "name": t.name,
                                "description": t.description,
                                "parameters": t.parameters.clone()
                                    .unwrap_or_else(|| json!({ "type": "object", "properties": {} })),
                            })
                        })
                        .collect(),
                ),
            );
        }

        let mut body = serde_json::Map::new();
        body.insert("providerRef".into(), json!(config.id));
        if !params.model.model_id.is_empty() {
            body.insert("model".into(), json!(params.model.model_id));
        }
        body.insert(
            "messages".into(),
            serde_json::to_value(messages).unwrap_or_else(|_| Value::Array(Vec::new())),
        );
        if let Some(sid) = &params.session_id {
            body.insert("sessionId".into(), json!(sid));
        }
        if !options.is_empty() {
            body.insert("options".into(), Value::Object(options));
        }
        Value::Object(body)
    }

    async fn open_stream(
        &self,
        config: &OpenAiConfig,
        params: &GenerationParams,
        messages: &[UIMessage],
    ) -> Result<reqwest::Response, ProviderError> {
        let url = format!("{}/v1/chat/stream", self.endpoint.base_url);
        let body = self.chat_body(config, params, messages);
        let mut request = self
            .http
            .post(&url)
            .header("Content-Type", "application/json")
            .header("Authorization", format!("Bearer {}", self.endpoint.token))
            .header("X-LW-Protocol", "1")
            .json(&body);
        if let Some(sid) = &params.session_id {
            request = request.header("X-Session-ID", sid.clone());
        }
        let response = request
            .send()
            .await
            .map_err(|e| ProviderError::Transport(e.to_string()))?;
        let status = response.status();
        if !status.is_success() {
            // 流开始前：非 SSE 的 {"error":{"code","message"}}
            let text = response.text().await.unwrap_or_default();
            let message = serde_json::from_str::<Value>(&text)
                .ok()
                .and_then(|v| {
                    let e = v.get("error")?;
                    let code = e.get("code").and_then(Value::as_str)?;
                    let msg = e.get("message").and_then(Value::as_str).unwrap_or("");
                    Some(format!("{code}: {msg}"))
                })
                .unwrap_or_else(|| format!("HTTP {status}: {}", text.trim()));
            return Err(ProviderError::Http {
                message,
                status: Some(status.as_u16()),
            });
        }
        Ok(response)
    }
}

fn reasoning_str(level: crate::provider::types::ReasoningLevel) -> &'static str {
    use crate::provider::types::ReasoningLevel::*;
    match level {
        Off => "off",
        Auto => "auto",
        Low => "low",
        Medium => "medium",
        High => "high",
        XHigh => "xhigh",
        Max => "max",
    }
}

/// 按 \r\n / \n / \r 取一行（与 openai/client.rs 同款）
fn take_line(buf: &mut String) -> Option<String> {
    let bytes = buf.as_bytes();
    let pos = bytes.iter().position(|&b| b == b'\n' || b == b'\r')?;
    let mut end = pos + 1;
    if bytes[pos] == b'\r' && bytes.get(pos + 1) == Some(&b'\n') {
        end += 1;
    }
    Some(
        buf.drain(..end)
            .as_str()
            .trim_end_matches(['\r', '\n'])
            .to_string(),
    )
}

/// 解析一帧信封 JSON。返回 None = 未知/畸形事件按契约跳过（调用方不中断流）
fn decode_envelope(seq: &mut Option<i64>, payload: &str) -> Envelope {
    let Ok(msg) = serde_json::from_str::<Value>(payload) else {
        return Envelope::Skip;
    };
    if let Some(got) = msg.get("seq").and_then(Value::as_i64) {
        if let Some(last) = seq {
            if got <= *last {
                tracing::warn!(
                    "station stream: seq 回退 {got} <= {last}（忽略单调性，按事件处理）"
                );
            }
        }
        *seq = Some(got);
    }
    if let Some(err) = msg.get("error") {
        let code = err.get("code").and_then(Value::as_str).unwrap_or("error");
        let message = err.get("message").and_then(Value::as_str).unwrap_or("");
        return Envelope::Error(format!("{code}: {message}"));
    }
    let Some(event) = msg.get("event") else {
        return Envelope::Skip;
    };
    match serde_json::from_value::<StreamChunk>(event.clone()) {
        Ok(chunk) => Envelope::Chunk(chunk),
        // 未知 type 向前兼容跳过；已知 type 但字段畸形同样跳过并留痕
        Err(e) => {
            tracing::debug!("station stream: 跳过无法解析的事件: {e}");
            Envelope::Skip
        }
    }
}

#[allow(clippy::large_enum_variant)]
enum Envelope {
    Chunk(StreamChunk),
    Error(String),
    Skip,
}

#[async_trait]
impl AiProvider for StationProxyProvider {
    async fn stream_text(
        &self,
        config: &OpenAiConfig,
        messages: &[UIMessage],
        params: &GenerationParams,
    ) -> Result<mpsc::UnboundedReceiver<Result<StreamChunk, ProviderError>>, ProviderError> {
        let response = self.open_stream(config, params, messages).await?;
        if let Some(request_id) = response
            .headers()
            .get("X-LW-Request-Id")
            .and_then(|v| v.to_str().ok())
        {
            tracing::debug!("station chat request id = {request_id}");
        }

        let (tx, rx) = mpsc::unbounded_channel();
        let mut stream = response.bytes_stream();
        tokio::spawn(async move {
            let mut pending = String::new();
            let mut data_lines: Vec<String> = Vec::new();
            let mut seq: Option<i64> = None;
            let mut saw_finish = false;

            while let Some(chunk) = stream.next().await {
                let Ok(bytes) = chunk else {
                    break;
                };
                pending.push_str(&String::from_utf8_lossy(&bytes));
                while let Some(line) = take_line(&mut pending) {
                    if line.is_empty() {
                        if data_lines.is_empty() {
                            continue;
                        }
                        let data = data_lines.join("\n");
                        data_lines.clear();
                        match decode_envelope(&mut seq, &data) {
                            Envelope::Chunk(chunk) => {
                                let last = matches!(chunk, StreamChunk::Finish { .. });
                                if tx.send(Ok(chunk)).is_err() {
                                    return;
                                }
                                if last {
                                    saw_finish = true;
                                    break;
                                }
                            }
                            Envelope::Error(message) => {
                                let _ = tx.send(Err(ProviderError::http(message)));
                                return;
                            }
                            Envelope::Skip => {}
                        }
                    } else if let Some(rest) = line.strip_prefix("data:") {
                        data_lines.push(rest.strip_prefix(' ').unwrap_or(rest).to_string());
                    }
                    // `: keep-alive` 注释与其余字段忽略
                }
                if saw_finish {
                    return;
                }
            }
            if !saw_finish {
                let _ = tx.send(Err(ProviderError::Transport(
                    "station stream closed before finish".into(),
                )));
            }
        });
        Ok(rx)
    }

    /// 电台无流式端点：拉流后用 StreamChunkHandler 折叠成完整消息
    async fn generate_text(
        &self,
        config: &OpenAiConfig,
        messages: &[UIMessage],
        params: &GenerationParams,
    ) -> Result<TextGenerationResult, ProviderError> {
        let mut rx = self.stream_text(config, messages, params).await?;
        let mut handler = StreamChunkHandler::new(Some(params.model.model_id.clone()));
        let mut folded: Vec<UIMessage> = Vec::new();
        let mut usage: Option<TokenUsage> = None;
        let mut finish: Option<(String, String, String)> = None;

        while let Some(item) = rx.recv().await {
            let chunk = match item {
                Ok(c) => c,
                Err(e) => return Err(e),
            };
            match &chunk {
                StreamChunk::Usage { usage: u } => usage = Some(*u),
                StreamChunk::Finish {
                    finish_reason,
                    response_id,
                    model,
                } => {
                    finish = Some((
                        finish_reason.clone().unwrap_or_else(|| "stop".into()),
                        response_id.clone().unwrap_or_default(),
                        model.clone().unwrap_or(params.model.model_id.clone()),
                    ));
                }
                _ => {}
            }
            if folded.is_empty() {
                folded.push(
                    UIMessage::builder(MessageRole::Assistant)
                        .model_id_opt(Some(params.model.model_id.clone()))
                        .build(),
                );
            }
            handler.handle(&mut folded, chunk);
        }

        let message = folded
            .pop()
            .unwrap_or_else(|| UIMessage::builder(MessageRole::Assistant).build());
        let (finish_reason, id, model) =
            finish.unwrap_or(("stop".into(), String::new(), params.model.model_id.clone()));
        Ok(TextGenerationResult {
            id,
            model,
            message: UIMessageParts {
                role: message.role,
                parts: message.parts,
                annotations: message.annotations,
            },
            finish_reason,
            usage,
        })
    }
}
