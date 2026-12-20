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
use crate::ui::{MessageRole, TokenUsage, UIMessage, UIMessagePart};

/// #32/#21：本地 `file://` 图片发电台前必须编码成 `data:<mime>;base64`——电台 NAS
/// 对手机本地路径 `fs::read` 必失败 → content_blocks 静默替换空文本块（零提示），
/// 视觉模型亦不达。读失败 warn 保留原 url（电台侧旧行为，终端至少留日志）。
/// 镜像 openai/request.rs `encode_image_url`（彼供直连上游，此供电台路径）。
fn station_image_data_url(url: &str) -> Option<String> {
    let rest = url.strip_prefix("file://")?;
    // file:///D:/… → D:/…（Windows 盘符去前导斜杠）；file:///data/… 保留前导 /（Unix 绝对路径，
    // 不能像旧 encode_image_url 那样 trim——会把 /data/… 削成相对路径必读失败）
    let b = rest.as_bytes();
    let path = if b.first() == Some(&b'/')
        && b.get(1).is_some_and(|c| c.is_ascii_alphabetic())
        && b.get(2) == Some(&b':')
    {
        &rest[1..]
    } else {
        rest
    };
    let data = std::fs::read(path).ok()?;
    let mime = match path.rsplit('.').next().map(|e| e.to_lowercase()).as_deref() {
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("bmp") => "image/bmp",
        Some("svg") => "image/svg+xml",
        _ => "image/png",
    };
    use base64::Engine;
    Some(format!(
        "data:{mime};base64,{}",
        base64::engine::general_purpose::STANDARD.encode(data)
    ))
}

/// 消息内全部本地 `file://` 图片编码为 data URL；data:/http 原样透传，读失败 warn 保留原值。
fn encode_local_images(messages: &[UIMessage]) -> Vec<UIMessage> {
    messages
        .iter()
        .map(|m| {
            let mut m = m.clone();
            for part in &mut m.parts {
                if let UIMessagePart::Image { url, .. } = part {
                    if url.starts_with("file://") {
                        match station_image_data_url(url) {
                            Some(data) => *url = data,
                            None => tracing::warn!(
                                "#32/#21 本地图片不可达，保留原 url（电台侧将回退空块）: {url}"
                            ),
                        }
                    }
                }
            }
            m
        })
        .collect()
}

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
        // #32/#21：本地图片编码成 data URL 再进 body（电台 NAS 读不到手机本地路径）
        body.insert(
            "messages".into(),
            serde_json::to_value(&encode_local_images(messages))
                .unwrap_or_else(|_| Value::Array(Vec::new())),
        );
        if let Some(sid) = &params.session_id {
            body.insert("sessionId".into(), json!(sid));
        }
        // #29 合约（大肥鱼 17:34 冻结）：conversationId/messageId 可选、camelCase、
        // 空串视同省略（≤200 字符/无控制字符由电台侧校验，终端发 UUID 恒满足）
        if let Some(cid) = &params.conversation_id {
            if !cid.is_empty() {
                body.insert("conversationId".into(), json!(cid));
            }
        }
        if let Some(mid) = &params.message_id {
            if !mid.is_empty() {
                body.insert("messageId".into(), json!(mid));
            }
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
            return Err(stream_error(response).await);
        }
        Ok(response)
    }

    /// #29 S2：恢复脱管 job——`GET /v1/chat/resume?job_id=&from_seq=`（SSE replay+tail，
    /// 合约大肥鱼 12-19 17:34 冻结）：from_seq = 起始 seq（**含 N**、缺省 1；调用方传
    /// last_seq+1 即得后续）。首帧同 stream 也是 meta（jobId），随后重放 log 里
    /// seq>=from_seq 的 chunk，job 未完则续实时 tail 到结束。404 `job_not_found`
    /// （不区分过期/非本人/不存在，防探测）→ Err，调用方保持「已中断」终态。
    pub async fn resume_stream(
        &self,
        job_id: &str,
        from_seq: i64,
    ) -> Result<mpsc::UnboundedReceiver<Result<StreamChunk, ProviderError>>, ProviderError> {
        let url = format!("{}/v1/chat/resume", self.endpoint.base_url);
        let response = self
            .http
            .get(&url)
            .query(&[("job_id", job_id), ("from_seq", &from_seq.to_string())])
            .header("Authorization", format!("Bearer {}", self.endpoint.token))
            .header("X-LW-Protocol", "1")
            .send()
            .await
            .map_err(|e| ProviderError::Transport(e.to_string()))?;
        if !response.status().is_success() {
            return Err(stream_error(response).await);
        }
        if let Some(jid) = response
            .headers()
            .get("X-LW-Job-Id")
            .and_then(|v| v.to_str().ok())
        {
            tracing::debug!("station resume job id = {jid}");
        }
        Ok(spawn_sse_parse(response))
    }

    /// #29 S1：取消脱管 job——`POST /v1/chat/jobs/{job_id}/cancel`（幂等：已结束返回
    /// 现状不篡改；404 job_not_found = job 已不在（跑完/过期）同样视为成功——终端
    /// 目的是止烧 token，「已不在」即达成）。终端在停止生成/编辑重发/重新生成时调用，
    /// 防电台在断连后继续把上游跑完。
    pub async fn cancel_job(&self, job_id: &str) -> Result<(), ProviderError> {
        let url = format!("{}/v1/chat/jobs/{}/cancel", self.endpoint.base_url, job_id);
        let response = self
            .http
            .post(&url)
            .header("Authorization", format!("Bearer {}", self.endpoint.token))
            .header("X-LW-Protocol", "1")
            .send()
            .await
            .map_err(|e| ProviderError::Transport(e.to_string()))?;
        let status = response.status();
        if status.is_success() || status.as_u16() == 404 {
            return Ok(());
        }
        Err(stream_error(response).await)
    }
}

/// 流开始前非 SSE 错误：`{"error":{"code","message"}}` → ProviderError::Http
async fn stream_error(response: reqwest::Response) -> ProviderError {
    let status = response.status();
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
    ProviderError::Http {
        message,
        status: Some(status.as_u16()),
    }
}

/// SSE 信封解析循环：响应字节流 → mpsc 通道（stream 与 resume 共用）。
/// meta 帧原样透传（调用方提取 jobId）；Finish = 正常关流；error 帧 = Err 后关；
/// 流结束未见 Finish = Transport 错误（调用方据此触发 #29 resume——活流断线续传
/// 与中断恢复同一条路径）。
fn spawn_sse_parse(
    response: reqwest::Response,
) -> mpsc::UnboundedReceiver<Result<StreamChunk, ProviderError>> {
    let (tx, rx) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        let mut pending = String::new();
        let mut data_lines: Vec<String> = Vec::new();
        let mut seq: Option<i64> = None;
        let mut saw_finish = false;
        let mut stream = response.bytes_stream();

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
    rx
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
#[derive(Debug)]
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
        if let Some(job_id) = response
            .headers()
            .get("X-LW-Job-Id")
            .and_then(|v| v.to_str().ok())
        {
            // #29：脱管 job id（与 SSE 首帧 meta 同值；响应头供调试/curl）
            tracing::debug!("station chat job id = {job_id}");
        }
        Ok(spawn_sse_parse(response))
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::types::{ModelInfo, OpenAiConfig};

    fn provider() -> StationProxyProvider {
        StationProxyProvider::new(StationConfig {
            base_url: "http://127.0.0.1:19080".into(),
            token: "lw_test".into(),
        })
    }

    fn config() -> OpenAiConfig {
        OpenAiConfig {
            id: "prov-1".into(),
            ..Default::default()
        }
    }

    #[test]
    fn meta_chunk_serde_roundtrip() {
        // #29 合约：meta 帧 type=meta、jobId camelCase
        let chunk = StreamChunk::Meta {
            job_id: "lwjob_x".into(),
        };
        let value = serde_json::to_value(&chunk).unwrap();
        assert_eq!(value, json!({"type": "meta", "jobId": "lwjob_x"}));
        let back: StreamChunk = serde_json::from_value(value).unwrap();
        assert_eq!(back, chunk);
    }

    #[test]
    fn decode_envelope_meta_without_seq() {
        // meta 首帧不带 seq → 不推进水位（chunk seq 从 1 起与 log 对齐）
        let mut seq = Some(0);
        let env = decode_envelope(
            &mut seq,
            r#"{"v":1,"event":{"type":"meta","jobId":"lwjob_abc"}}"#,
        );
        match env {
            Envelope::Chunk(StreamChunk::Meta { job_id }) => assert_eq!(job_id, "lwjob_abc"),
            other => panic!("expected Meta chunk, got {other:?}"),
        }
        assert_eq!(seq, Some(0));
    }

    #[test]
    fn chat_body_carries_conversation_and_message_id() {
        let mut params = GenerationParams::new(ModelInfo {
            model_id: "m1".into(),
            ..Default::default()
        });
        params.conversation_id = Some("conv-1".into());
        params.message_id = Some("msg-1".into());
        let body = provider().chat_body(&config(), &params, &[]);
        assert_eq!(
            body.get("conversationId").and_then(Value::as_str),
            Some("conv-1")
        );
        assert_eq!(
            body.get("messageId").and_then(Value::as_str),
            Some("msg-1")
        );
    }

    #[test]
    fn chat_body_omits_empty_conversation_and_message_id() {
        // 合约：空串视同省略
        let mut params = GenerationParams::new(ModelInfo {
            model_id: "m1".into(),
            ..Default::default()
        });
        params.conversation_id = Some(String::new());
        params.message_id = Some(String::new());
        let body = provider().chat_body(&config(), &params, &[]);
        assert!(body.get("conversationId").is_none());
        assert!(body.get("messageId").is_none());
    }

    #[test]
    fn station_image_data_url_encodes_local_and_misses_none() {
        // #32/#21：本地 file:// 图片编码成 data URL；不可达返回 None（调用方 warn 保留原值）
        let path = std::env::temp_dir().join("lw32_station_img.png");
        std::fs::write(&path, b"\x89PNG\r\n\x1a\n fake").unwrap();
        let url = format!("file://{}", path.display());
        let got = super::station_image_data_url(&url).unwrap_or_default();
        assert!(got.starts_with("data:image/png;base64,"), "got: {got}");
        std::fs::remove_file(&path).ok();
        // Unix 绝对路径形态（前导 / 保留）不可达 → None
        assert!(super::station_image_data_url("file:///definitely/missing/lw32.png").is_none());
    }
}
