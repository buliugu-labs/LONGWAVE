//! OpenAI Chat Completions 流式客户端：reqwest SSE → decoder → StreamChunk 流。
use futures_util::StreamExt;
use tokio::sync::mpsc;

use crate::provider::openai::decoder::ChatCompletionsStreamDecoder;
use crate::provider::openai::error;
use crate::provider::openai::request::build_chat_completion_request;
use crate::provider::types::{GenerationParams, OpenAiConfig, ProviderError};
use crate::ui::chunk::StreamChunk;
use crate::ui::UIMessage;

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
    (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos()).hash(&mut hasher);
    std::thread::current().name().hash(&mut hasher);
    (hasher.finish() as usize) % 1_000_000
}

/// refer 头方言（configureReferHeaders）
fn apply_refer_headers(builder: reqwest::RequestBuilder, host: &str) -> reqwest::RequestBuilder {
    match host {
        "aihubmix.com" => builder.header("APP-Code", "DKHA9468"),
        "openrouter.ai" => builder.header("X-Title", "RikkaHub").header("HTTP-Referer", "https://rikka-ai.com"),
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
        Self { http: reqwest::Client::new() }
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
        let host = crate::provider::openai::request::host_of(&config.base_url);
        let url = config.chat_completions_url();

        // 请求级 header 覆盖 provider 级同名 header
        let mut headers: Vec<(String, String)> = Vec::new();
        for h in &config.custom_headers {
            if h.name.trim().is_empty() {
                continue;
            }
            if !params.custom_headers.iter().any(|rh| rh.name.eq_ignore_ascii_case(&h.name)) {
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
            .header("Authorization", format!("Bearer {}", pick_api_key(&config.api_key)))
            .json(&body);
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

        let response = request.send().await.map_err(|e| ProviderError::Transport(e.to_string()))?;
        let status = response.status();
        if !status.is_success() {
            let body = response.text().await.unwrap_or_default();
            return Err(if body.trim().is_empty() {
                ProviderError::RequestFailed { status: status.as_u16(), body }
            } else {
                let mut err = error::parse_error_body(&body);
                if let ProviderError::Http { status: s, .. } = &mut err {
                    *s = Some(status.as_u16());
                }
                err
            });
        }

        let (tx, rx) = mpsc::unbounded_channel();
        let mut stream = response.bytes_stream();
        tokio::spawn(async move {
            let mut decoder = ChatCompletionsStreamDecoder::new();
            let mut pending = String::new();
            let mut data_lines: Vec<String> = Vec::new();
            let mut completed = false;

            while let Some(chunk) = stream.next().await {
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
