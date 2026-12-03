//! 极简 MCP 客户端（手写 JSON-RPC）。
//!
//! Kotlin 侧用 io.modelcontextprotocol:kotlin-sdk 的 fork（完整 SDK 实现）；Rust 侧
//! rmcp 3.x 已不导出 classic HTTP+SSE 客户端，而本应用只用到协议的一小块：
//! `initialize` → `notifications/initialized` → `tools/list` → `tools/call`。
//! 于是两种 transport 全部手写：
//! - `streamable_http`（协议 2025-03-26）：单端点 POST，响应可以是 JSON 或 SSE 流，
//!   `Mcp-Session-Id` 响应头要带回后续请求；
//! - `sse`（协议 2024-11-05 经典 HTTP+SSE）：GET 流收 `endpoint` 事件拿到 POST 地址，
//!   请求 POST 出去（202 accepted），响应从 GET 流的 `message` 事件按 id 匹配回来。
//!
//! 超时对齐 Kotlin OkHttp/RequestOptions：connect 20s、tools/call 120s；其余 30s。
//! 与 Kotlin 的出入：不处理 ping/notifications/进度、elicitation、roots、resources；
//! 断线不自动重连（下次调用或配置变更时惰性重建连接）。

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use base64::Engine;
use futures_util::StreamExt;
use serde_json::{json, Map, Value};
use tokio::sync::{Mutex, Oneshot};
use tokio::task::JoinHandle;

pub const PROTOCOL_VERSION: &str = "2025-03-26";
pub const CLIENT_VERSION: &str = "1.0";
const CALL_TIMEOUT: Duration = Duration::from_secs(120);
const IO_TIMEOUT: Duration = Duration::from_secs(30);

/// tools/list 返回的一条工具定义（input_schema 保留服务器原始形态，
/// 由上层 mcp::to_persisted_schema 做 $ref 内联后落库）
#[derive(Debug, Clone)]
pub struct ServerTool {
    pub name: String,
    pub description: Option<String>,
    pub input_schema: Value,
}

pub fn http_client() -> reqwest::Client {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(20))
        // 不设置全局超时：SSE 长流要活 10 分钟（对齐 OkHttp readTimeout）
        .redirects(reqwest::RedirectPolicy::limited(10))
        .build()
        .expect("reqwest client")
}

// ---------------------------------------------------------------------------
// SSE 行解析（两种 transport 共用）
// ---------------------------------------------------------------------------

#[derive(Debug, Default)]
struct SseEvent {
    event: String,
    data: String,
}

/// 字节流 → SSE 事件流。按 `\n`/`\r`/`\r\n` 切行，空行分事件；
/// 只关心 event/data 字段（id/retry 忽略），data 多行用 \n 拼接。
async fn read_sse_event(resp: &mut reqwest::Response) -> Result<Option<SseEvent>> {
    let mut buf: Vec<u8> = Vec::new();
    let mut event = SseEvent::default();
    let mut data_parts: Vec<String> = Vec::new();
    let mut got_any = false;
    loop {
        // 找一行（含分隔符）
        let mut consumed_line = false;
        while let Some(pos) = buf.iter().position(|&b| b == b'\n' || b == b'\r') {
            let mut end = pos + 1;
            if buf[pos] == b'\r' && buf.get(pos + 1) == Some(&b'\n') {
                end += 1;
            }
            let line_bytes = buf.drain(..end).collect::<Vec<_>>();
            let line = String::from_utf8_lossy(&line_bytes);
            let line = line.trim_end_matches(['\n', '\r']);
            if line.is_empty() {
                if got_any {
                    event.data = data_parts.join("\n");
                    return Ok(Some(event));
                }
                continue;
            }
            got_any = true;
            if let Some(rest) = line.strip_prefix("event:") {
                event.event = rest.trim_start().to_string();
            } else if let Some(rest) = line.strip_prefix("data:") {
                data_parts.push(rest.strip_prefix(' ').unwrap_or(rest).to_string());
            }
            consumed_line = true;
        }
        let _ = consumed_line;
        match resp.body_mut() {
            Some(body) => match body.recv().await {
                Some(Ok(chunk)) => buf.extend_from_slice(&chunk),
                Some(Err(e)) => return Err(anyhow!(e).context("SSE stream read error")),
                None => {
                    // 流结束：不完整的半个事件按丢弃处理
                    if got_any {
                        event.data = data_parts.join("\n");
                        return Ok(Some(event));
                    }
                    return Ok(None);
                }
            },
            None => return Ok(None),
        }
    }
}

/// 把一条完整 HTTP 响应体当 SSE 流读，收集直到拿到带指定 id 的 JSON-RPC 响应
async fn sse_until_response(
    resp: &mut reqwest::Response,
    want_id: i64,
) -> Result<Value> {
    while let Some(ev) = read_sse_event(resp).await? {
        let Ok(msg) = serde_json::from_str::<Value>(&ev.data) else {
            continue;
        };
        if msg.get("id").and_then(Value::as_i64) != Some(want_id) {
            continue;
        }
        if msg.get("result").is_some() || msg.get("error").is_some() {
            return Ok(msg);
        }
    }
    bail!("SSE stream ended without response to request {want_id}")
}

fn jsonrpc_error_text(msg: &Value) -> String {
    let e = &msg["error"];
    let code = e["code"].as_i64().unwrap_or(0);
    let message = e["message"].as_str().unwrap_or("unknown error");
    format!("MCP server error {code}: {message}")
}

fn unwrap_result(msg: Value) -> Result<Value> {
    if let Some(err) = msg.get("error") {
        let code = err["code"].as_i64().unwrap_or(0);
        let message = err["message"].as_str().unwrap_or("unknown error");
        bail!("MCP server error {code}: {message}");
    }
    Ok(msg.get("result").cloned().unwrap_or(Value::Null))
}

// ---------------------------------------------------------------------------
// Streamable HTTP（2025-03-26）
// ---------------------------------------------------------------------------

struct StreamableConn {
    http: reqwest::Client,
    url: String,
    headers: Vec<(String, String)>,
    session_id: Mutex<Option<String>>,
    next_id: AtomicI64,
}

impl StreamableConn {
    fn post(
        &self,
        body: &Value,
        want_id: Option<i64>,
        timeout: Duration,
    ) -> BoxFuture<'static, Result<Option<Value>>> {
        let http = self.http.clone();
        let url = self.url.clone();
        let headers: Vec<(String, String)> = self.headers.clone();
        let session = self.session_id.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let id = want_id.unwrap_or(-1);
        Box::pin(async move {
            let mut req = http
                .post(&url)
                .timeout(timeout)
                .header("accept", "application/json, text/event-stream")
                .json(body);
            for (k, v) in headers {
                req = req.header(k.as_str(), v.as_str());
            }
            if let Some(sid) = session {
                req = req.header("mcp-session-id", sid);
            }
            let resp = req.send().await.context("MCP POST failed")?;
            // 记下会话 id（initialize 响应头里来）
            if let Some(sid) = resp.headers().get("mcp-session-id").and_then(|v| v.to_str().ok()) {
                *self.session_id.lock().unwrap_or_else(|e| e.into_inner()) = Some(sid.to_string());
            }
            let status = resp.status();
            let ctype = resp
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .unwrap_or_default()
                .to_lowercase();
            if want_id.is_none() {
                // 通知：202/200/204 都算送达，其余报错
                if status.is_success() {
                    return Ok(None);
                }
                bail!("MCP notification rejected: HTTP {status}");
            }
            let id = id;
            if status.is_client_error() || status.is_server_error() {
                let text = resp.text().await.unwrap_or_default();
                bail!("MCP HTTP {status}: {text}");
            }
            if ctype.contains("text/event-stream") {
                let mut resp = resp;
                let msg = sse_until_response(&mut resp, id).await?;
                Ok(Some(msg))
            } else {
                let msg: Value = resp.json().await.context("MCP JSON response parse")?;
                Ok(Some(msg))
            }
        })
    }
}

type BoxFuture<'a, T> = std::pin::Pin<Box<dyn std::future::Future<Output = T> + Send + 'a>>;

// ---------------------------------------------------------------------------
// 经典 HTTP+SSE（2024-11-05）
// ---------------------------------------------------------------------------

struct SseConn {
    http: reqwest::Client,
    headers: Vec<(String, String)>,
    endpoint: String,
    pending: Arc<Mutex<HashMap<i64, OneshotSender<Value>>>>,
    alive: Arc<AtomicBool>,
    _reader: JoinHandle<()>,
    next_id: AtomicI64,
}

type OneshotSender<Value> = tokio::sync::oneshot::Sender<Value>;

impl SseConn {
    async fn open(
        http: reqwest::Client,
        url: &str,
        headers: Vec<(String, String)>,
    ) -> Result<Self> {
        let pending: Arc<Mutex<HashMap<i64, OneshotSender<Value>>>> = Arc::new(Mutex::new(
            HashMap::new(),
        ));
        // GET 流
        let mut req = http
            .get(url)
            .header("accept", "text/event-stream")
            .connect_timeout(Duration::from_secs(20));
        for (k, v) in &headers {
            req = req.header(k.as_str(), v.as_str());
        }
        let mut resp = req.send().await.context("MCP SSE GET failed")?;
        if !resp.status().is_success() {
            bail!("MCP SSE GET: HTTP {}", resp.status());
        }
        // 首个事件必须是 endpoint
        let mut endpoint = None;
        while endpoint.is_none() {
            let Some(ev) = read_sse_event(&mut resp).await? else {
                bail!("MCP SSE stream closed before endpoint event");
            };
            if ev.event == "endpoint" || (ev.event.is_empty() && ev.data.contains("message")) {
                endpoint = Some(
                    url::Url::parse(url)
                        .context("server url must be absolute")?
                        .join(ev.data.trim())
                        .map(|u| u.to_string())
                        .unwrap_or_else(|_| ev.data.trim().to_string()),
                );
            }
        }
        let endpoint = endpoint.unwrap();

        // 后台读流泵：message 事件按 id 投给 pending 表
        let reader_pending = pending.clone();
        let alive = Arc::new(AtomicBool::new(true));
        let reader_alive = alive.clone();
        let reader = tokio::spawn(async move {
            let mut resp = resp;
            while let Ok(Some(ev)) = read_sse_event(&mut resp).await {
                let Ok(msg) = serde_json::from_str::<Value>(&ev.data) else {
                    continue;
                };
                if let Some(id) = msg.get("id").and_then(Value::as_i64) {
                    if msg.get("result").is_some() || msg.get("error").is_some() {
                        if let Some(tx) = reader_pending.lock().await.remove(&id) {
                            let _ = tx.send(msg);
                        }
                    }
                }
            }
            // 流断了：把所有等待者按错误叫醒
            reader_alive.store(false, Ordering::SeqCst);
            if let Ok(mut map) = reader_pending.try_lock() {
                for (_, tx) in map.drain() {
                    let _ = tx.send(json!({"error": {"code": -1, "message": "SSE stream closed"}}));
                }
            }
        });

        Ok(Self {
            http,
            headers,
            endpoint,
            pending,
            alive,
            _reader: reader,
            next_id: AtomicI64::new(1),
        })
    }

    async fn request(&self, body: &Value, want_id: Option<i64>, timeout: Duration) -> Result<Option<Value>> {
        if !self.alive.load(Ordering::SeqCst) {
            bail!("MCP SSE stream closed");
        }
        if want_id.is_none() {
            // 通知：POST 即可（202 accepted）
            let mut req = self.http.post(&self.endpoint).timeout(timeout).json(body);
            for (k, v) in &self.headers {
                req = req.header(k.as_str(), v.as_str());
            }
            let resp = req.send().await.context("MCP SSE POST (notify) failed")?;
            if !resp.status().is_success() {
                bail!("MCP notification rejected: HTTP {}", resp.status());
            }
            return Ok(None);
        }
        let id = want_id.unwrap();
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.pending.lock().await.insert(id, tx);
        let mut req = self.http.post(&self.endpoint).timeout(timeout).json(body);
        for (k, v) in &self.headers {
            req = req.header(k.as_str(), v.as_str());
        }
        let resp = req.send().await.context("MCP SSE POST failed")?;
        if !resp.status().is_success() {
            self.pending.lock().await.remove(&id);
            bail!("MCP request rejected: HTTP {}", resp.status());
        }
        let msg = tokio::time::timeout(timeout, rx)
            .await
            .map_err(|_| anyhow!("MCP request {id} timed out"))?
            .map_err(|_| anyhow!("MCP SSE stream closed"))?;
        Ok(Some(msg))
    }
}

// ---------------------------------------------------------------------------
// 统一门面
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransportKind {
    Sse,
    StreamableHttp,
}

enum Inner {
    Streamable(StreamableConn),
    Sse(SseConn),
}

/// 一条活的 MCP 连接。Drop 时经典 SSE 的读流任务随 channel 关闭自然退出。
pub struct McpClient {
    kind: TransportKind,
    inner: Inner,
}

impl McpClient {
    pub async fn connect(
        kind: TransportKind,
        url: &str,
        headers: Vec<(String, String)>,
        client_name: &str,
    ) -> Result<Self> {
        let http = http_client();
        let inner = match kind {
            TransportKind::StreamableHttp => Inner::Streamable(StreamableConn {
                http: http.clone(),
                url: url.to_string(),
                headers,
                session_id: Mutex::new(None),
                next_id: AtomicI64::new(1),
            }),
            TransportKind::Sse => {
                Inner::Sse(SseConn::open(http, url, headers).await?)
            }
        };
        let this = Self { kind, inner };

        // initialize
        let init = json!({
            "jsonrpc": "2.0",
            "id": this.next_id(),
            "method": "initialize",
            "params": {
                "protocolVersion": PROTOCOL_VERSION,
                "capabilities": {},
                "clientInfo": { "name": client_name, "version": CLIENT_VERSION }
            }
        });
        let resp = this.send(init, IO_TIMEOUT).await?.unwrap_or(json!({}));
        unwrap_result(resp)?;
        // notifications/initialized
        this.send_notification(json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized"
        }))
        .await?;
        Ok(this)
    }

    fn next_id(&self) -> i64 {
        match &self.inner {
            Inner::Streamable(c) => c.next_id.fetch_add(1, Ordering::SeqCst),
            Inner::Sse(c) => c.next_id.fetch_add(1, Ordering::SeqCst),
        }
    }

    async fn send(&self, msg: Value, timeout: Duration) -> Result<Option<Value>> {
        let id = msg.get("id").and_then(Value::as_i64);
        match &self.inner {
            Inner::Streamable(c) => c.post(&msg, id, timeout).await,
            Inner::Sse(c) => c.request(&msg, id, timeout).await,
        }
    }

    async fn send_notification(&self, msg: Value) -> Result<()> {
        match &self.inner {
            Inner::Streamable(c) => c.post(&msg, None, IO_TIMEOUT).await.map(|_| ()),
            Inner::Sse(c) => c.request(&msg, None, IO_TIMEOUT).await.map(|_| ()),
        }
    }

    pub async fn list_tools(&self) -> Result<Vec<ServerTool>> {
        let req = json!({
            "jsonrpc": "2.0",
            "id": self.next_id(),
            "method": "tools/list",
            "params": {}
        });
        let msg = self.send(req, IO_TIMEOUT).await?.ok_or_else(|| anyhow!("no response"))?;
        let result = unwrap_result(msg)?;
        let tools = result
            .get("tools")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        Ok(tools
            .iter()
            .filter_map(|t| {
                let name = t.get("name")?.as_str()?.to_string();
                let description = t.get("description").and_then(Value::as_str).map(str::to_string);
                let input_schema = t.get("inputSchema").cloned().unwrap_or_else(|| json!({}));
                Some(ServerTool {
                    name,
                    description,
                    input_schema,
                })
            })
            .collect())
    }

    /// tools/call。返回 `result` 原文（content 数组 + isError 等），上层按
    /// Kotlin 规则只取 content；协议错误以 Err 冒泡。
    pub async fn call_tool(&self, name: &str, args: &Value) -> Result<Value> {
        let req = json!({
            "jsonrpc": "2.0",
            "id": self.next_id(),
            "method": "tools/call",
            "params": { "name": name, "arguments": args }
        });
        let msg = self.send(req, CALL_TIMEOUT).await?.ok_or_else(|| anyhow!("no response"))?;
        unwrap_result(msg)
    }
}
