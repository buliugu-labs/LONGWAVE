//! M5-5 端到端：McpManager 对打两个本地假 MCP 服务器
//! （streamable_http：initialize 走 SSE 响应 + session 头回传；经典 sse：endpoint/message 事件）。
//! 覆盖：reconcile → tools/list → mergeTools 落 blob（含 $ref 内联、enable 保留）→ tools/call
//! content 转换 → 无会话错误文案。

use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::extract::{Json, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::Router;
use bytes::Bytes;
use serde_json::{json, Value};
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;

use lw_core::mcp::McpManager;
use lw_core::SettingsStore;

#[derive(Default)]
struct ServerState {
    /// streamable_http 的 POST 是否带回了 initialize 时发的 mcp-session-id
    session_seen: AtomicBool,
    /// 经典 sse：GET 流推响应用的 channel（懒建）
    sse_tx: Mutex<Option<mpsc::Sender<Result<Bytes, std::io::Error>>>>,
}

/// tools/list 的返回值：一个带 $ref 的工具
fn tool_defs() -> Value {
    json!([
        {
            "name": "t_echo",
            "description": "Echo a message",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "msg": { "$ref": "#/$defs/Text" },
                    "count": { "type": "integer" }
                },
                "required": ["msg"],
                "$defs": { "Text": { "type": "string" } }
            }
        },
        { "name": "t_plain", "inputSchema": { "type": "object", "properties": {} } }
    ])
}

fn call_result(name: &str, args: &Value) -> Value {
    if name == "t_echo" {
        json!({
            "content": [
                { "type": "text", "text": format!("echo: {}", args["msg"].as_str().unwrap_or("?")) },
                { "type": "image", "mimeType": "image/png", "data": "AAA=" }
            ],
            "isError": false
        })
    } else {
        json!({ "content": [{ "type": "text", "text": "plain" }], "isError": false })
    }
}

fn rpc_result(id: i64, result: Value) -> Bytes {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
        .to_string()
        .into()
}

// ---------------------------------------------------------------------------
// streamable_http：单端点 /mcp
// ---------------------------------------------------------------------------

async fn streamable_post(
    State(st): State<Arc<ServerState>>,
    headers: HeaderMap,
    body: Json<Value>,
) -> Response {
    let body = body.0;
    let id = body["id"].as_i64();
    match body["method"].as_str().unwrap_or_default() {
        "initialize" => {
            assert_eq!(
                body["params"]["clientInfo"]["name"].as_str(),
                Some("Alpha"),
                "clientInfo.name 应等于 commonOptions.name"
            );
            // 故意用 SSE 响应形态，覆盖流式解析路径
            let resp = json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "protocolVersion": "2025-03-26",
                    "capabilities": { "tools": {} },
                    "serverInfo": { "name": "fake", "version": "0" }
                }
            })
            .to_string();
            (
                [
                    ("content-type", "text/event-stream"),
                    ("mcp-session-id", "sess-42"),
                ],
                format!("event: message\ndata: {resp}\n\n"),
            )
                .into_response()
        }
        "notifications/initialized" => {
            assert!(id.is_none(), "通知不该带 id");
            (axum::http::StatusCode::ACCEPTED, "").into_response()
        }
        "tools/list" => {
            if headers.get("mcp-session-id").and_then(|v| v.to_str().ok()) == Some("sess-42") {
                st.session_seen.store(true, Ordering::SeqCst);
            }
            (
                [("mcp-session-id", "sess-42")],
                rpc_result(id.unwrap_or(-1), json!({ "tools": tool_defs() })),
            )
                .into_response()
        }
        "tools/call" => {
            let name = body["params"]["name"].as_str().unwrap_or_default();
            let args = body["params"]["arguments"].clone();
            (
                [("mcp-session-id", "sess-42")],
                rpc_result(id.unwrap_or(-1), call_result(name, &args)),
            )
                .into_response()
        }
        other => (
            axum::http::StatusCode::BAD_REQUEST,
            format!("unexpected {other}"),
        )
            .into_response(),
    }
}

// ---------------------------------------------------------------------------
// 经典 sse：GET /sse + POST /msg
// ---------------------------------------------------------------------------

async fn sse_get(State(st): State<Arc<ServerState>>) -> Response {
    let (tx, rx) = mpsc::channel::<Result<Bytes, std::io::Error>>(16);
    // 先回 endpoint 事件
    tx.send(Ok("event: endpoint\ndata: /msg\n\n".into()))
        .await
        .unwrap();
    *st.sse_tx.lock().unwrap() = Some(tx);
    (
        [("content-type", "text/event-stream")],
        Body::from_stream(ReceiverStream::new(rx)),
    )
        .into_response()
}

async fn sse_post(State(st): State<Arc<ServerState>>, body: Json<Value>) -> Response {
    let body = body.0;
    let id = body["id"].as_i64();
    let result = match body["method"].as_str().unwrap_or_default() {
        "initialize" => Some(json!({
            "protocolVersion": "2024-11-05",
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "legacy", "version": "0" }
        })),
        "tools/list" => Some(json!({ "tools": tool_defs() })),
        "tools/call" => {
            let name = body["params"]["name"].as_str().unwrap_or_default();
            let args = body["params"]["arguments"].clone();
            Some(call_result(name, &args))
        }
        "notifications/initialized" => None,
        other => panic!("unexpected {other}"),
    };
    if let Some(result) = result {
        let tx = st.sse_tx.lock().unwrap().clone().expect("GET stream open");
        // SSE 帧必须有终止空行，裸 data 行不会被解析成事件
        let msg = json!({ "jsonrpc": "2.0", "id": id, "result": result });
        let frame = format!("event: message\ndata: {msg}\n\n");
        tx.send(Ok(frame.into())).await.unwrap();
    }
    (axum::http::StatusCode::ACCEPTED, "").into_response()
}

// ---------------------------------------------------------------------------
// e2e
// ---------------------------------------------------------------------------

async fn spawn_fake_server() -> (SocketAddr, Arc<ServerState>) {
    let st = Arc::new(ServerState::default());
    let app = Router::new()
        .route("/mcp", post(streamable_post))
        .route("/sse", get(sse_get))
        .route("/msg", post(sse_post))
        .with_state(st.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (addr, st)
}

#[tokio::test]
async fn mcp_manager_against_fake_servers() {
    let (addr, st) = spawn_fake_server().await;
    let base = format!("http://{addr}");

    let dir = std::env::temp_dir().join(format!("lw-mcp-e2e-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let seed = json!({
        "assistantId": "a1",
        "chatModelId": "m1",
        "providers": [],
        "assistants": [{ "id": "a1", "name": "A", "systemPrompt": "", "mcpServers": ["s1", "s2", "gone"] }],
        "mcpServers": [
            {
                "id": "s1",
                "type": "streamable_http",
                "url": format!("{base}/mcp"),
                "commonOptions": {
                    "enable": true,
                    "name": "Alpha",
                    "headers": [{ "first": "X-Test", "second": "1" }],
                    "tools": [
                        { "enable": false, "name": "t_echo", "description": "old", "inputSchema": null, "needsApproval": true },
                        { "enable": true, "name": "zombie", "description": null, "inputSchema": null, "needsApproval": false }
                    ],
                    "oauth": null
                }
            },
            {
                "id": "s2",
                "type": "sse",
                "url": format!("{base}/sse"),
                "commonOptions": { "name": "Legacy", "headers": [], "tools": [], "oauth": null }
            },
            {
                "id": "s0",
                "type": "streamable_http",
                "url": format!("{base}/mcp"),
                "commonOptions": { "name": "  ", "headers": [], "tools": [] }
            }
        ]
    });
    let store = SettingsStore::open(&dir.join("settings.json"), seed)
        .await
        .unwrap();
    let mgr = McpManager::new(store.clone());

    // reconcile：s1/s2 连接 + 工具同步落库；s0（名字空白）不动
    mgr.reconcile().await;
    assert!(
        st.session_seen.load(Ordering::SeqCst),
        "tools/list 应带回 initialize 时的 mcp-session-id"
    );
    let snap = store.snapshot();
    let s1 = snap["mcpServers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == json!("s1"))
        .unwrap();
    let tools = s1["commonOptions"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 2, "服务器定列表：zombie 出局");
    assert_eq!(tools[0]["name"], json!("t_echo"));
    assert_eq!(tools[0]["enable"], json!(false), "用户开关保留");
    assert_eq!(tools[0]["needsApproval"], json!(true), "审批开关保留");
    assert_eq!(
        tools[0]["description"],
        json!("Echo a message"),
        "描述以服务器为准"
    );
    assert_eq!(
        tools[0]["inputSchema"]["properties"]["msg"]["type"],
        json!("string"),
        "$ref 已内联"
    );
    assert_eq!(tools[1]["name"], json!("t_plain"));
    assert_eq!(tools[1]["enable"], json!(true), "新工具默认 enable");
    let s2 = snap["mcpServers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == json!("s2"))
        .unwrap();
    assert_eq!(
        s2["commonOptions"]["tools"].as_array().unwrap().len(),
        2,
        "经典 sse 同款同步"
    );

    // 会话侧视图：s0（名字空白）不参与、gone 无定义 → 只有 s1/s2 的启用工具
    let assistant_ids = snap["assistants"][0]["mcpServers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect::<Vec<_>>();
    let resolved = mgr.available_tools(&assistant_ids);
    let names: Vec<String> = resolved
        .iter()
        .map(|t| lw_core::mcp::mcp_tool_name(&t.server_name, &t.tool.name))
        .collect();
    assert_eq!(
        names,
        vec![
            "mcp__Alpha__t_plain",
            "mcp__Legacy__t_echo",
            "mcp__Legacy__t_plain"
        ],
        "s1 的 t_echo 用户关掉了；blob 内顺序 = servers 数组序"
    );

    // tools/call：text + image data-URI
    let parts = mgr
        .call_tool_parts("s1", "t_echo", &json!({ "msg": "ping" }))
        .await;
    use lw_ai::ui::UIMessagePart;
    assert_eq!(parts.len(), 2);
    assert!(matches!(&parts[0], UIMessagePart::Text { text, .. } if text == "echo: ping"));
    assert!(
        matches!(&parts[1], UIMessagePart::Image { url, .. } if url == "data:image/png;base64,AAA=")
    );

    // 经典 sse 也能调用
    let parts = mgr.call_tool_parts("s2", "t_plain", &json!({})).await;
    assert!(matches!(&parts[0], UIMessagePart::Text { text, .. } if text == "plain"));

    // 无定义 server → Kotlin 同款文案
    let parts = mgr.call_tool_parts("gone", "x", &json!({})).await;
    assert!(
        matches!(&parts[0], UIMessagePart::Text { text, .. } if text == "Failed to execute MCP tool: No MCP session for server gone")
    );

    let _ = std::fs::remove_dir_all(&dir);
}
