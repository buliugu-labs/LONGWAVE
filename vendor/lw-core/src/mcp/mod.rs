//! M5-5 MCP 运行时：Kotlin `core/.../data/ai/mcp` 包的 Rust 等价物。
//!
//! 对齐要点（规格 = McpConfig/McpSessionRegistry/McpManager/ChatToolFactory/McpToolSchema.kt）：
//! - 配置在 settings blob 顶层 `mcpServers`（`type: "sse"|"streamable_http"`，headers 是
//!   `[{first,second}]` 数组），CRUD 走 `/api/settings/patch`，本模块只消费；
//! - 连接键 = (transport, url, name, resolvedHeaders)，工具开关/Schema 变化不触发重连；
//! - tools/list 结果经 $ref 内联后 **持久化回 settings blob**（mergeTools：服务器定列表，
//!   同名工具保留用户的 enable/needsApproval）；
//! - 工具名 = `mcp__<serverName>__<toolName>`，serverName 必须 `[A-Za-z0-9]+`，
//!   违规抛 "Invalid MCP server name (only alphanumeric characters allowed): …"；
//! - tools/call 输出：text→Text、image→Image(data-URI)、其余→Text(JSON 原文)；
//!   会话不可用 → Text("Failed to execute MCP tool: …")，与 Kotlin 同文案。
//!
//! 与 Kotlin 的已知出入（文档化）：
//! - 交互式 OAuth 授权流（loopback 回调 + 系统浏览器 + DCR/CIMD）不建模；
//!   只实现 refreshToken 静默续期 + Authorization 头注入 + 401 探测置状态；
//! - 断线不自动重连（Kotlin 5 次指数退避）：下次调用或配置变更时惰性重建；
//! - McpStatus 不落任何 HTTP 端点（Kotlin 同样只在内存里，Android UI 消费）。

pub mod client;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use anyhow::{anyhow, Context as _, Result};
use async_trait::async_trait;
use chrono::Utc;
use serde_json::{json, Map, Value};

use crate::settings::SettingsStore;
use client::{McpClient, ServerTool, TransportKind};

const REFRESH_LEEWAY_MS: i64 = 60_000;

// ---------------------------------------------------------------------------
// 配置视图（settings blob → 类型化）
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct McpToolView {
    pub name: String,
    pub enable: bool,
    pub description: Option<String>,
    pub input_schema: Option<Value>,
    pub needs_approval: bool,
}

#[derive(Debug, Clone)]
pub struct McpServerView {
    pub id: String,
    pub transport: TransportKind,
    pub enable: bool,
    pub name: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub oauth: Option<Value>,
    pub tools: Vec<McpToolView>,
}

impl McpServerView {
    pub fn transport_str(&self) -> &'static str {
        match self.transport {
            TransportKind::Sse => "sse",
            TransportKind::StreamableHttp => "streamable_http",
        }
    }

    /// `resolvedHeaders`：丢弃空名 header；oauth 开着且有 accessToken 且没有手动
    /// Authorization（大小写不敏感）时注入 `Authorization: Bearer <token>`
    pub fn resolved_headers(&self) -> Vec<(String, String)> {
        let mut base: Vec<(String, String)> = self
            .headers
            .iter()
            .filter(|(k, _)| !k.trim().is_empty())
            .cloned()
            .collect();
        let token = self
            .oauth
            .as_ref()
            .filter(|o| o.get("enabled").and_then(Value::as_bool).unwrap_or(false))
            .and_then(|o| o.get("accessToken"))
            .and_then(Value::as_str)
            .filter(|t| !t.trim().is_empty())
            .map(str::to_string);
        let has_auth = base
            .iter()
            .any(|(k, _)| k.eq_ignore_ascii_case("Authorization"));
        match (token, has_auth) {
            (Some(t), false) => {
                base.push(("Authorization".into(), format!("Bearer {t}")));
                base
            }
            _ => base,
        }
    }

    pub fn conn_key(&self) -> McpConnectionKey {
        McpConnectionKey {
            transport: self.transport_str().to_string(),
            server_url: self.url.clone(),
            client_name: self.name.clone(),
            headers: self.resolved_headers(),
        }
    }

    /// reconcile 的活跃判据：enable && name.isNotBlank()
    pub fn active(&self) -> bool {
        self.enable && !self.name.trim().is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpConnectionKey {
    pub transport: String,
    pub server_url: String,
    pub client_name: String,
    pub headers: Vec<(String, String)>,
}

fn str_field(o: &Value, key: &str, default: &str) -> String {
    o.get(key)
        .and_then(Value::as_str)
        .unwrap_or(default)
        .to_string()
}

/// 解析一个 server 对象；未知 transport 返回 None（Kotlin 反序列化会整棵树报错，
/// Rust 侧宽容跳过，等用户改配置）
fn parse_server(raw: &Value) -> Option<McpServerView> {
    let transport = match raw.get("type").and_then(Value::as_str) {
        Some("sse") => TransportKind::Sse,
        Some("streamable_http") => TransportKind::StreamableHttp,
        _ => return None,
    };
    let common = raw.get("commonOptions")?;
    let headers = common
        .get("headers")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .map(|h| {
                    (
                        h.get("first")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string(),
                        h.get("second")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    let tools = common
        .get("tools")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|t| {
                    let name = t.get("name")?.as_str()?.to_string();
                    Some(McpToolView {
                        enable: t.get("enable").and_then(Value::as_bool).unwrap_or(true),
                        description: t
                            .get("description")
                            .and_then(Value::as_str)
                            .map(str::to_string),
                        input_schema: t.get("inputSchema").cloned().filter(|v| !v.is_null()),
                        needs_approval: t
                            .get("needsApproval")
                            .and_then(Value::as_bool)
                            .unwrap_or(false),
                        name,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Some(McpServerView {
        id: str_field(raw, "id", ""),
        transport,
        enable: common
            .get("enable")
            .and_then(Value::as_bool)
            .unwrap_or(true),
        name: str_field(common, "name", ""),
        url: str_field(raw, "url", ""),
        headers,
        oauth: common
            .get("oauth")
            .cloned()
            .filter(|v| v.is_object() || v.is_null())
            .filter(|v| !v.is_null()),
        tools,
    })
}

/// settings 快照 → server 视图列表
pub fn parse_servers(settings: &Value) -> Vec<McpServerView> {
    settings
        .get("mcpServers")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(parse_server).collect())
        .unwrap_or_default()
}

// ---------------------------------------------------------------------------
// $ref 内联（McpToolSchema.kt 逐语义移植）
// ---------------------------------------------------------------------------

const SCHEMA_KEYWORDS: &[&str] = &[
    "items",
    "prefixItems",
    "additionalItems",
    "unevaluatedItems",
    "contains",
    "additionalProperties",
    "unevaluatedProperties",
    "propertyNames",
    "allOf",
    "anyOf",
    "oneOf",
    "not",
    "if",
    "then",
    "else",
    "contentSchema",
];

const SCHEMA_MAP_KEYWORDS: &[&str] = &[
    "properties",
    "patternProperties",
    "dependentSchemas",
    "$defs",
    "definitions",
];

/// MCP inputSchema → 持久化形态 `{"type":"object","properties":{…},"required":[…]}`
/// （$ref 全部内联；required 为空时省略——与 lw-ai wire 层同一取舍）
pub fn inline_tool_schema(raw: &Value) -> Value {
    let properties = raw.get("properties").cloned().unwrap_or_else(|| json!({}));
    let mut root = Map::new();
    root.insert(
        "type".into(),
        raw.get("type").cloned().unwrap_or_else(|| json!("object")),
    );
    root.insert("properties".into(), properties.clone());
    if let Some(defs) = raw.get("$defs") {
        root.insert("$defs".into(), defs.clone());
    }
    let root = Value::Object(root);
    let props = inline_schema_map(&properties, &root, &mut HashSet::new());
    let mut out = Map::new();
    out.insert("type".into(), json!("object"));
    out.insert("properties".into(), props);
    if let Some(req) = raw
        .get("required")
        .filter(|v| !v.is_null() && !(v.is_array() && v.as_array().unwrap().is_empty()))
    {
        out.insert("required".into(), req.clone());
    }
    Value::Object(out)
}

fn inline_schema_map(schemas: &Value, root: &Value, resolving: &mut HashSet<String>) -> Value {
    match schemas.as_object() {
        Some(map) => {
            let mut out = Map::with_capacity(map.len());
            for (k, v) in map {
                out.insert(k.clone(), inline_schema(v, root, resolving));
            }
            Value::Object(out)
        }
        None => schemas.clone(),
    }
}

fn inline_schema(schema: &Value, root: &Value, resolving: &mut HashSet<String>) -> Value {
    let Some(obj) = schema.as_object() else {
        return schema.clone();
    };
    let ref_str = obj.get("$ref").and_then(Value::as_str).map(str::to_string);

    // 去掉 $ref 本身后逐关键字递归；字面量数据（enum/const/default/…）原样保留
    let mut inlined = Map::new();
    for (key, value) in obj {
        if key == "$ref" {
            continue;
        }
        let v = if SCHEMA_KEYWORDS.contains(&key.as_str()) {
            match value {
                Value::Array(items) => Value::Array(
                    items
                        .iter()
                        .map(|i| inline_schema(i, root, resolving))
                        .collect(),
                ),
                _ => inline_schema(value, root, resolving),
            }
        } else if SCHEMA_MAP_KEYWORDS.contains(&key.as_str()) && value.is_object() {
            inline_schema_map(value, root, resolving)
        } else {
            value.clone()
        };
        inlined.insert(key.clone(), v);
    }
    let Some(reference) = ref_str else {
        return Value::Object(inlined);
    };

    let target = resolve_pointer(root, &reference);
    let expanded: Map<String, Value> = match target {
        // 无法解析的引用（外部 URL、指针不存在）→ 不限制类型
        None => Map::new(),
        // 循环引用在回到自身处只保留 type
        Some(t) if resolving.contains(&reference) => t
            .as_object()
            .map(|o| {
                o.iter()
                    .filter(|(k, _)| k.as_str() == "type")
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect()
            })
            .unwrap_or_default(),
        Some(t) => {
            resolving.insert(reference.clone());
            let r = inline_schema(&t, root, resolving);
            resolving.remove(&reference);
            match r {
                Value::Object(o) => o,
                _ => Map::new(),
            }
        }
    };
    // 与 $ref 同级的关键字（description、default 等）覆盖被引用的定义
    let mut merged = expanded;
    for (k, v) in inlined {
        merged.insert(k, v);
    }
    Value::Object(merged)
}

/// 文档内 JSON Pointer（`#/$defs/Foo`）；非 `#` 开头或不存在 → None。
/// 转义顺序照抄 Kotlin：先 `~1→/` 再 `~0→~`
fn resolve_pointer(root: &Value, reference: &str) -> Option<Value> {
    let rest = reference.strip_prefix('#')?;
    let tokens: Vec<String> = rest
        .split('/')
        .skip(1)
        .map(|t| t.replace("~1", "/").replace("~0", "~"))
        .collect();
    let mut current = root.clone();
    for token in tokens {
        match &current {
            Value::Object(o) => current = o.get(&token)?.clone(),
            Value::Array(a) => current = a.get(token.parse::<usize>().ok()?)?.clone(),
            _ => return None,
        }
    }
    Some(current)
}

// ---------------------------------------------------------------------------
// mergeTools（服务器定列表，同名保留用户开关）
// ---------------------------------------------------------------------------

fn persisted_tool_entry(stored: Option<&Value>, st: &ServerTool) -> Value {
    let mut m = Map::new();
    m.insert(
        "enable".into(),
        stored
            .and_then(|s| s.get("enable"))
            .cloned()
            .unwrap_or(json!(true)),
    );
    m.insert("name".into(), json!(st.name));
    m.insert(
        "description".into(),
        st.description
            .clone()
            .map(Value::String)
            .unwrap_or(Value::Null),
    );
    m.insert("inputSchema".into(), inline_tool_schema(&st.input_schema));
    m.insert(
        "needsApproval".into(),
        stored
            .and_then(|s| s.get("needsApproval"))
            .cloned()
            .unwrap_or(json!(false)),
    );
    Value::Object(m)
}

fn merge_tools(stored: &[Value], server_tools: &[ServerTool]) -> Vec<Value> {
    let by_name: HashMap<&str, &Value> = stored
        .iter()
        .filter_map(|t| t.get("name").and_then(Value::as_str).map(|n| (n, t)))
        .collect();
    server_tools
        .iter()
        .map(|st| persisted_tool_entry(by_name.get(st.name.as_str()).copied(), st))
        .collect()
}

// ---------------------------------------------------------------------------
// McpManager
// ---------------------------------------------------------------------------

struct LiveConn {
    key: McpConnectionKey,
    client: McpClient,
}

pub struct McpManager {
    settings: SettingsStore,
    conns: tokio::sync::Mutex<HashMap<String, Arc<LiveConn>>>,
}

impl McpManager {
    pub fn new(settings: SettingsStore) -> Arc<Self> {
        Arc::new(Self {
            settings,
            conns: tokio::sync::Mutex::new(HashMap::new()),
        })
    }

    /// 配置变更后对齐连接池：删除失活/消失的 server，新键值重建连接并同步工具。
    /// 失败只记日志（状态不对外暴露），下次配置变更或工具调用会重试。
    pub async fn reconcile(&self) {
        let snapshot = self.settings.snapshot();
        let views = parse_servers(&snapshot);
        let mut conns = self.conns.lock().await;
        conns.retain(|id, _| views.iter().any(|v| &v.id == id && v.active()));
        for view in views {
            if !view.active() {
                continue;
            }
            if conns
                .get(&view.id)
                .is_some_and(|c| c.key == view.conn_key())
            {
                continue;
            }
            match self.ensure_connected(&mut conns, &view).await {
                Ok(_) => tracing::info!("MCP server {} ({}) connected", view.name, view.id),
                Err(e) => tracing::warn!(
                    "MCP server {} ({}) connect failed: {e:#}",
                    view.name,
                    view.id
                ),
            }
        }
    }

    /// 取活连接；键值不符或缺失则重建（含 oauth 静默续期与 tools/list 持久化）
    async fn ensure_connected(
        &self,
        conns: &mut HashMap<String, Arc<LiveConn>>,
        view: &McpServerView,
    ) -> Result<Arc<LiveConn>> {
        if let Some(c) = conns.get(&view.id) {
            if c.key == view.conn_key() {
                return Ok(c.clone());
            }
        }
        // 续期会重写 oauth → header 变 → 键变，这里在连接前做
        self.maybe_refresh_token(view).await;
        // 续期后的最新配置为准
        let fresh = parse_servers(&self.settings.snapshot())
            .into_iter()
            .find(|v| v.id == view.id);
        let view = fresh.as_ref().unwrap_or(view);

        conns.remove(&view.id);
        let client = McpClient::connect(
            view.transport,
            &view.url,
            view.resolved_headers(),
            &view.name,
        )
        .await
        .map_err(|e| anyhow!("connect {}: {e:#}", view.name))?;
        let tools = client.list_tools().await.context("tools/list")?;
        self.persist_tools(&view.id, &tools).await?;
        let conn = Arc::new(LiveConn {
            key: view.conn_key(),
            client,
        });
        conns.insert(view.id.clone(), conn.clone());
        Ok(conn)
    }

    /// tools/list → mergeTools → 写回 settings blob（对应 Kotlin update{} 合并）
    async fn persist_tools(&self, server_id: &str, server_tools: &[ServerTool]) -> Result<()> {
        let id = server_id.to_string();
        let tools: Vec<Value> = {
            let snap = self.settings.snapshot();
            let stored = snap
                .get("mcpServers")
                .and_then(Value::as_array)
                .and_then(|a| {
                    a.iter().find_map(|s| {
                        (s.get("id").and_then(Value::as_str) == Some(id.as_str()))
                            .then(|| s.get("commonOptions")?.get("tools")?.as_array().cloned())
                    })
                })
                .flatten()
                .unwrap_or_default();
            merge_tools(&stored, server_tools)
        };
        self.settings
            .update(move |mut tree| {
                let servers = tree
                    .get_mut("mcpServers")
                    .and_then(Value::as_array_mut)
                    .ok_or_else(|| crate::settings::UpdateError::internal_error("no mcpServers"))?;
                let Some(server) = servers
                    .iter_mut()
                    .find(|s| s.get("id").and_then(Value::as_str) == Some(id.as_str()))
                else {
                    // server 已被删除：静默跳过（Kotlin 旧任务晚到同样以 settings 为准）
                    return Ok(tree);
                };
                server["commonOptions"]["tools"] = Value::Array(tools.clone());
                Ok(tree)
            })
            .await
            .map_err(|e| anyhow!("persist tools: {}", e.message))?;
        Ok(())
    }

    /// OAuth 静默续期（对齐 ensureFreshToken 的触发条件；交互式授权不建模）
    async fn maybe_refresh_token(&self, view: &McpServerView) {
        let Some(oauth) = view.oauth.as_ref().filter(|o| {
            o.get("enabled").and_then(Value::as_bool).unwrap_or(false)
                && !o
                    .get("refreshToken")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .is_empty()
        }) else {
            return;
        };
        let access = oauth
            .get("accessToken")
            .and_then(Value::as_str)
            .unwrap_or("");
        let expires_at = oauth.get("expiresAt").and_then(Value::as_i64).unwrap_or(0);
        let now_ms = Utc::now().timestamp_millis();
        let need = access.trim().is_empty()
            || (expires_at > 0 && now_ms >= expires_at - REFRESH_LEEWAY_MS);
        if !need {
            return;
        }
        let Some(token_endpoint) = oauth.get("tokenEndpoint").and_then(Value::as_str) else {
            tracing::warn!("MCP {} oauth 缺 tokenEndpoint，跳过续期", view.name);
            return;
        };
        let mut form: Vec<(&str, String)> = vec![
            ("grant_type", "refresh_token".into()),
            (
                "refresh_token",
                oauth
                    .get("refreshToken")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .into(),
            ),
        ];
        if let Some(resource) = canonical_resource(&view.url) {
            form.push(("resource", resource));
        }
        for key in ["clientId", "clientSecret"] {
            if let Some(v) = oauth
                .get(key)
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
            {
                form.push((key, v.to_string()));
            }
        }
        let body: Vec<(&str, &str)> = form.iter().map(|(k, v)| (*k, v.as_str())).collect();
        let resp = match client::http_client()
            .post(token_endpoint)
            .form(&body)
            .timeout(std::time::Duration::from_secs(30))
            .send()
            .await
        {
            Ok(r) => r,
            Err(e) => {
                tracing::warn!("MCP {} oauth refresh 请求失败: {e}", view.name);
                return;
            }
        };
        if !resp.status().is_success() {
            tracing::warn!("MCP {} oauth refresh: HTTP {}", view.name, resp.status());
            return;
        }
        let Ok(json) = resp.json::<Value>().await else {
            tracing::warn!("MCP {} oauth refresh: 响应不是 JSON", view.name);
            return;
        };
        let Some(new_access) = json.get("access_token").and_then(Value::as_str) else {
            tracing::warn!("MCP {} oauth refresh: 无 access_token", view.name);
            return;
        };
        let expires_in_ms = json
            .get("expires_in")
            .and_then(Value::as_i64)
            .map(|s| s * 1000)
            .unwrap_or(0);
        let id = view.id.clone();
        let access = new_access.to_string();
        let refresh = json
            .get("refresh_token")
            .and_then(Value::as_str)
            .map(str::to_string);
        let expires_at = if expires_in_ms > 0 {
            now_ms + expires_in_ms
        } else {
            0
        };
        let _ = self
            .settings
            .update(move |mut tree| {
                let servers = tree
                    .get_mut("mcpServers")
                    .and_then(Value::as_array_mut)
                    .ok_or_else(|| crate::settings::UpdateError::internal_error("no mcpServers"))?;
                let Some(server) = servers
                    .iter_mut()
                    .find(|s| s.get("id").and_then(Value::as_str) == Some(id.as_str()))
                else {
                    return Ok(tree);
                };
                let oauth = &mut server["commonOptions"]["oauth"];
                if !oauth.is_object() {
                    *oauth = json!({});
                }
                oauth["accessToken"] = json!(access);
                if let Some(r) = refresh {
                    oauth["refreshToken"] = json!(r);
                }
                oauth["expiresAt"] = json!(expires_at);
                Ok(tree)
            })
            .await;
    }

    /// 会话侧入口：注册到 agent 循环的 MCP 工具集（不过滤连接状态，
    /// 与 Kotlin getAllAvailableTools 一致——工具定义来自 blob，调用时才碰连接）
    pub fn available_tools(&self, assistant_ids: &[String]) -> Vec<ResolvedMcpTool> {
        available_tools(&self.settings.snapshot(), assistant_ids)
    }

    /// tools/call → UIMessagePart 列表；任何连接层面的失败都按 Kotlin 的
    /// McpClientUnavailable 路径转成单个 Text（不让模型轮整体失败）
    pub async fn call_tool_parts(
        self: &Arc<Self>,
        server_id: &str,
        tool_name: &str,
        args: &Value,
    ) -> Vec<lw_ai::ui::UIMessagePart> {
        use lw_ai::ui::UIMessagePart;
        let fail = |e: String| {
            vec![UIMessagePart::Text {
                text: format!("Failed to execute MCP tool: {e}"),
                metadata: None,
            }]
        };
        let view = match parse_servers(&self.settings.snapshot())
            .into_iter()
            .find(|v| v.id == server_id)
        {
            Some(v) => v,
            None => return fail(format!("No MCP session for server {server_id}")),
        };
        let conn = {
            let mut conns = self.conns.lock().await;
            match self.ensure_connected(&mut conns, &view).await {
                Ok(c) => c,
                Err(e) => return fail(e.to_string()),
            }
        };
        match conn.client.call_tool(tool_name, args).await {
            Ok(result) => content_to_parts(&result),
            Err(e) => {
                if is_authorization_error(&e) {
                    tracing::warn!(
                        "MCP server {} ({}) 返回 401 类错误，需要重新授权",
                        view.name,
                        view.id
                    );
                }
                fail(e.to_string())
            }
        }
    }
}

/// `needsAuthorization` 的字符串探测子集（不跑 RFC 9728 发现）
fn is_authorization_error(e: &anyhow::Error) -> bool {
    let chain = e
        .chain()
        .map(|c| c.to_string())
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    [
        "401",
        "unauthorized",
        "invalid_token",
        "invalid access token",
        "missing or invalid",
    ]
    .iter()
    .any(|needle| chain.contains(needle))
}

/// CallToolResult.content → parts。`isError` 不检查（对齐 Kotlin：协议级工具错误
/// 以 content 形式回给模型）。image 用 data-URI（Kotlin 存 FilesManager 再给 file://，
/// Rust web-ui 直接渲染 data: 即可）
fn content_to_parts(result: &Value) -> Vec<lw_ai::ui::UIMessagePart> {
    use lw_ai::ui::UIMessagePart;
    let content = result
        .get("content")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    content
        .iter()
        .map(|item| match item.get("type").and_then(Value::as_str) {
            Some("text") => UIMessagePart::Text {
                text: item
                    .get("text")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                metadata: None,
            },
            Some("image") => {
                let mime = item
                    .get("mimeType")
                    .and_then(Value::as_str)
                    .unwrap_or("image/png");
                let data = item.get("data").and_then(Value::as_str).unwrap_or("");
                UIMessagePart::Image {
                    url: format!("data:{mime};base64,{data}"),
                    metadata: None,
                }
            }
            _ => UIMessagePart::Text {
                text: serde_json::to_string(item).unwrap_or_default(),
                metadata: None,
            },
        })
        .collect()
}

/// `canonicalResource`：去 fragment；path 为 "/" 且无 query 时只留 origin（不带尾斜杠）
pub fn canonical_resource(url_str: &str) -> Option<String> {
    let mut u = url::Url::parse(url_str).ok()?;
    u.set_fragment(None);
    if u.path() == "/" && u.query().is_none() {
        return Some(u.origin().ascii_serialization());
    }
    Some(u.to_string())
}

// ---------------------------------------------------------------------------
// 注册进 agent 循环
// ---------------------------------------------------------------------------

pub struct ResolvedMcpTool {
    pub server_id: String,
    pub server_name: String,
    pub tool: McpToolView,
}

/// `ChatToolFactory` 的 MCP 段过滤：server enable && 助手绑定了该 id && 工具 enable
pub fn available_tools(settings: &Value, assistant_ids: &[String]) -> Vec<ResolvedMcpTool> {
    parse_servers(settings)
        .into_iter()
        .filter(|v| v.enable && assistant_ids.iter().any(|a| a == &v.id))
        .flat_map(|v| {
            v.tools
                .into_iter()
                .filter(|t| t.enable)
                .map(move |t| ResolvedMcpTool {
                    server_id: v.id.clone(),
                    server_name: v.name.clone(),
                    tool: t,
                })
        })
        .collect()
}

/// 合法 serverName：非空且全 ASCII 字母数字
pub fn is_valid_server_name(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric())
}

/// 非法 serverName 列表：先 distinct 再过滤（Kotlin `map{name}.distinct().filter{invalid}`）
pub fn invalid_server_names(tools: &[ResolvedMcpTool]) -> Vec<String> {
    let mut seen = HashSet::new();
    tools
        .iter()
        .filter(|t| seen.insert(t.server_name.clone()))
        .map(|t| t.server_name.clone())
        .filter(|name| !is_valid_server_name(name))
        .collect()
}

pub fn mcp_tool_name(server_name: &str, tool_name: &str) -> String {
    format!("mcp__{server_name}__{tool_name}")
}

/// 一条 MCP 工具 → lw-ai AgentTool。发给服务器的是原始 tool name，
/// 前缀只存在于 UI/模型侧
pub struct McpAgentTool {
    manager: Arc<McpManager>,
    server_id: String,
    name: String,
    description: String,
    input_schema: Option<Value>,
    needs_approval: bool,
    original_tool_name: String,
}

impl McpAgentTool {
    pub fn new(manager: Arc<McpManager>, resolved: &ResolvedMcpTool) -> Arc<Self> {
        Arc::new(Self {
            name: mcp_tool_name(&resolved.server_name, &resolved.tool.name),
            description: resolved.tool.description.clone().unwrap_or_default(),
            input_schema: resolved.tool.input_schema.clone(),
            needs_approval: resolved.tool.needs_approval,
            original_tool_name: resolved.tool.name.clone(),
            server_id: resolved.server_id.clone(),
            manager,
        })
    }
}

#[async_trait]
impl lw_ai::agent::tool::AgentTool for McpAgentTool {
    fn name(&self) -> &str {
        &self.name
    }

    fn description(&self) -> &str {
        &self.description
    }

    fn parameters(&self) -> Option<Value> {
        self.input_schema.clone()
    }

    fn needs_approval(&self, _args: &Value) -> bool {
        self.needs_approval
    }

    async fn execute(&self, args: Value) -> Result<Vec<lw_ai::ui::UIMessagePart>> {
        // call_tool_parts 已把连接失败转成 Text；这里永远 Ok
        Ok(self
            .manager
            .call_tool_parts(&self.server_id, &self.original_tool_name, &args)
            .await)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lw_ai::ui::UIMessagePart;

    fn settings_tree(servers: Value) -> Value {
        json!({ "mcpServers": servers, "assistants": [], "providers": [] })
    }

    #[test]
    fn parse_server_defaults_and_unknown_transport() {
        let tree = settings_tree(json!([
            {
                "id": "s1",
                "type": "streamable_http",
                "url": "https://x/mcp",
                "commonOptions": { "name": "Alpha" }
            },
            {
                "id": "s2",
                "type": "stdio",
                "url": "",
                "commonOptions": { "name": "Beta" }
            },
            {
                "id": "s3",
                "type": "sse",
                "url": "https://y/sse",
                "commonOptions": {
                    "enable": false,
                    "name": " Gamma ",
                    "headers": [{ "first": "", "second": "skip" }, { "first": "X-Key", "second": "v" }],
                    "tools": [{ "name": "t1" }, { "name": "t2", "enable": false }],
                    "oauth": null
                }
            }
        ]));
        let servers = parse_servers(&tree);
        assert_eq!(servers.len(), 2, "未知 transport 跳过");
        let s1 = &servers[0];
        assert!(s1.enable, "enable 缺省 true");
        assert_eq!(s1.resolved_headers(), Vec::<(String, String)>::new());
        assert!(s1.active());
        let s3 = &servers[1];
        assert!(!s3.enable);
        assert!(!s3.active());
        assert_eq!(s3.headers.len(), 2);
        assert_eq!(s3.tools.len(), 2);
        assert!(s3.tools[0].enable && !s3.tools[1].needs_approval);
        assert!(s3.oauth.is_none(), "oauth:null 视同 None");
    }

    #[test]
    fn oauth_token_header_injection_rules() {
        let base = |headers: Vec<(String, String)>, oauth: Value| McpServerView {
            id: "s".into(),
            transport: TransportKind::StreamableHttp,
            enable: true,
            name: "Srv".into(),
            url: "https://h/mcp".into(),
            headers,
            oauth: Some(oauth),
            tools: vec![],
        };
        // 开 oauth + 有 token + 无手动 Authorization → 注入
        let v = base(
            vec![("X".into(), "1".into())],
            json!({"enabled": true, "accessToken": "tok"}),
        );
        assert_eq!(
            v.resolved_headers(),
            vec![
                ("X".into(), "1".into()),
                ("Authorization".into(), "Bearer tok".into())
            ]
        );
        // 手动 Authorization（大小写不敏感）→ 不注入
        let v = base(
            vec![("authorization".into(), "Basic z".into())],
            json!({"enabled": true, "accessToken": "tok"}),
        );
        assert_eq!(v.resolved_headers().len(), 1);
        // oauth 关闭或 token 空白 → 不注入
        let v = base(vec![], json!({"enabled": false, "accessToken": "tok"}));
        assert!(v.resolved_headers().is_empty());
        let v = base(vec![], json!({"enabled": true, "accessToken": "  "}));
        assert!(v.resolved_headers().is_empty());
        // 空名 header 丢弃；token 变化反映进连接键
        let v = base(
            vec![("".into(), "x".into())],
            json!({"enabled": true, "accessToken": "a"}),
        );
        assert_eq!(
            v.conn_key().headers,
            vec![("Authorization".into(), "Bearer a".into())]
        );
        let mut w = v.clone();
        w.oauth = Some(json!({"enabled": true, "accessToken": "b"}));
        assert_ne!(v.conn_key(), w.conn_key());
    }

    #[test]
    fn inline_tool_schema_refs() {
        let raw = json!({
            "type": "object",
            "properties": {
                "foo": { "$ref": "#/$defs/Foo", "description": "kept over target" },
                "items2": { "type": "array", "items": { "$ref": "#/$defs/Foo" } },
                "literal": { "enum": [{ "$ref": "not-a-schema" }] },
                "cycle": { "$ref": "#/$defs/Node" },
                "gone": { "$ref": "#/$defs/Missing" },
                "plain": { "type": "string" }
            },
            "required": ["foo"],
            "$defs": {
                "Foo": { "type": "object", "properties": { "a": { "type": "integer" } } },
                "Node": { "type": "object", "properties": { "self": { "$ref": "#/$defs/Node" } } }
            }
        });
        let out = inline_tool_schema(&raw);
        assert_eq!(out["type"], json!("object"));
        // 同级 $ref 兄弟键覆盖被引定义
        assert_eq!(
            out["properties"]["foo"]["description"],
            json!("kept over target")
        );
        assert_eq!(out["properties"]["foo"]["type"], json!("object"));
        assert_eq!(
            out["properties"]["foo"]["properties"]["a"]["type"],
            json!("integer")
        );
        assert_eq!(
            out["properties"]["items2"]["items"]["properties"]["a"]["type"],
            json!("integer")
        );
        // 字面量数据里的 "$ref" 形状原样保留
        assert_eq!(
            out["properties"]["literal"]["enum"][0]["$ref"],
            json!("not-a-schema")
        );
        // 循环：回到自身处只剩 type
        assert_eq!(
            out["properties"]["cycle"]["properties"]["self"]["type"],
            json!("object")
        );
        assert!(out["properties"]["cycle"]["properties"]["self"]
            .get("properties")
            .is_none());
        // 解析失败 → 空对象（不限制类型）
        assert_eq!(out["properties"]["gone"], json!({}));
        assert_eq!(out["required"], json!(["foo"]));
        // $defs 不作为顶层 properties 输出
        assert_eq!(
            out["properties"]
                .as_object()
                .unwrap()
                .keys()
                .cloned()
                .collect::<Vec<_>>(),
            vec!["foo", "items2", "literal", "cycle", "gone", "plain"]
        );
    }

    #[test]
    fn merge_tools_keeps_user_flags() {
        let stored = vec![
            json!({"enable": false, "name": "keep", "description": "old", "inputSchema": {"type":"object","properties":{}}, "needsApproval": true}),
            json!({"enable": true, "name": "vanishes", "description": null, "inputSchema": null, "needsApproval": false}),
        ];
        let server = vec![
            ServerTool {
                name: "keep".into(),
                description: Some("new".into()),
                input_schema: json!({"type":"object","properties":{"x":{"type":"string"}},"required":["x"]}),
            },
            ServerTool {
                name: "fresh".into(),
                description: None,
                input_schema: json!({}),
            },
        ];
        let merged = merge_tools(&stored, &server);
        assert_eq!(merged.len(), 2, "服务器定列表：vanishes 出局，fresh 加入");
        let keep = &merged[0];
        assert_eq!(keep["enable"], json!(false));
        assert_eq!(keep["needsApproval"], json!(true));
        assert_eq!(keep["description"], json!("new"));
        assert_eq!(
            keep["inputSchema"]["properties"]["x"]["type"],
            json!("string")
        );
        assert_eq!(keep["inputSchema"]["required"], json!(["x"]));
        // 关键序：type → properties → required
        assert_eq!(
            keep["inputSchema"]
                .as_object()
                .unwrap()
                .keys()
                .collect::<Vec<_>>(),
            vec!["type", "properties", "required"]
        );
        assert_eq!(merged[1]["enable"], json!(true));
        assert_eq!(merged[1]["description"], json!(null));
    }

    #[test]
    fn available_tools_and_name_rules() {
        let tree = settings_tree(json!([
            { "id": "s1", "type": "sse", "url": "u", "commonOptions": { "name": "Alpha", "tools": [
                { "name": "t1" }, { "name": "t2", "enable": false }
            ] } },
            { "id": "s2", "type": "streamable_http", "url": "u", "commonOptions": { "enable": false, "name": "Beta", "tools": [{ "name": "t3" }] } },
            { "id": "s3", "type": "sse", "url": "u", "commonOptions": { "name": "bad-name", "tools": [{ "name": "t4" }] } }
        ]));
        let tools = available_tools(
            &tree,
            &["s1".into(), "s2".into(), "s3".into(), "nope".into()],
        );
        let names: Vec<String> = tools
            .iter()
            .map(|t| mcp_tool_name(&t.server_name, &t.tool.name))
            .collect();
        assert_eq!(names, vec!["mcp__Alpha__t1", "mcp__bad-name__t4"]);
        let invalid = invalid_server_names(&tools);
        assert_eq!(invalid, vec!["bad-name"]);
        assert!(invalid_server_names(&available_tools(&tree, &["s1".into()])).is_empty());
        assert!(!is_valid_server_name(""));
        assert!(is_valid_server_name("Az9"));
    }

    #[test]
    fn canonical_resource_trim() {
        assert_eq!(
            canonical_resource("https://api.x.com/mcp?x=1#frag"),
            Some("https://api.x.com/mcp?x=1".into())
        );
        assert_eq!(
            canonical_resource("https://api.x.com/#f"),
            Some("https://api.x.com".into())
        );
        assert_eq!(
            canonical_resource("https://api.x.com/v1/"),
            Some("https://api.x.com/v1/".into())
        );
        assert_eq!(
            canonical_resource("https://api.x.com/?q=1"),
            Some("https://api.x.com/?q=1".into())
        );
    }

    #[test]
    fn content_to_parts_shapes() {
        let result = json!({
            "content": [
                { "type": "text", "text": "hi" },
                { "type": "image", "mimeType": "image/jpeg", "data": "ABCD" },
                { "type": "audio", "mimeType": "audio/mp3", "data": "x" }
            ],
            "isError": true
        });
        let parts = content_to_parts(&result);
        assert_eq!(parts.len(), 3, "isError 不参与转换");
        assert_eq!(
            parts[0],
            UIMessagePart::Text {
                text: "hi".into(),
                metadata: None
            }
        );
        assert_eq!(
            parts[1],
            UIMessagePart::Image {
                url: "data:image/jpeg;base64,ABCD".into(),
                metadata: None
            }
        );
        assert!(matches!(
            &parts[2],
            UIMessagePart::Text { text, .. } if text.contains("audio/mp3")
        ));
    }
}
