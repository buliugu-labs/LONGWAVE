//! S4：电台侧对话引擎。
//!
//! LW 终端模式（账号登录电台）下，会话树、agent loop、MCP 工具、记忆与附件
//! 全部在电台执行；LW only 模式仍用终端本地引擎，两套形态共用同一份 lw-core。
//!
//! 实现方式：每个账号一份 `lw_core::ChatService`（独立 SQLite / SettingsStore /
//! ChatService 内存 session），HTTP 面直接复用 `lw-server` 的 axum 端点层，
//! 由本模块做 Bearer 鉴权后按账号分发。因此终端在两种形态下看到的是同一套
//! `/api/*` 契约（`/api/conversations/*`、`/api/events`、`/api/settings/*`、
//! `/api/memory/*`、`/api/files/*`）。
//!
//! 安全边界：
//! - `/api/**` 与 `/v1` 共用可吊销 Bearer token（D9），Basic 不进入引擎面。
//! - 账号数据落 `<engineDir>/<user>/`：`conversations.db`、`settings.json`、
//!   `files/`；账号之间物理隔离。
//! - settings.json 里的 provider 是 `/v1/providers` 的只读投影，`apiKey` 恒为空；
//!   真正的 key 只经 `StationAiProvider` 在调用上游前从 `provider-secrets.json`
//!   注入，绝不落 settings / 不下发终端。
//! - provider/model 配置写端点（`/api/settings/provider*`、`/api/settings/model/*`）
//!   由电台接管，统一走 `/v1/providers`，避免两套真源分叉。

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use async_trait::async_trait;
use axum::Router;
use axum::body::Body;
use axum::extract::State;
use axum::http::{Request, StatusCode, header};
use axum::response::{IntoResponse, Response};
use lw_ai::agent::AiProvider;
use lw_ai::provider::openai::OpenAiChatClient;
use lw_ai::provider::types::{GenerationParams, OpenAiConfig, ProviderError, TextGenerationResult};
use lw_ai::ui::{StreamChunk, UIMessage};
use lw_core::{ChatService, ChatServiceRef, Db, SettingsStore};
use serde_json::{Value, json};
use tokio::sync::Mutex as AsyncMutex;
use tokio::sync::mpsc::UnboundedReceiver;
use tower::ServiceExt;

use crate::AppState;
use crate::providers::{ProviderEntry, ProviderStore, is_chat_kind};
use crate::tokens::TokenStore;
use crate::users::UserStore;

/// 账号引擎 Hub：按需创建并缓存 `UserEngine`。
pub struct EngineHub {
    root: PathBuf,
    providers: Arc<ProviderStore>,
    users: Arc<UserStore>,
    tokens: Arc<TokenStore>,
    engines: AsyncMutex<HashMap<String, Arc<UserEngine>>>,
    /// 每账号一把创建锁：首次建引擎时只串行化同一账号，不阻塞其他账号。
    create_locks: AsyncMutex<HashMap<String, Arc<AsyncMutex<()>>>>,
}

impl EngineHub {
    pub fn new(
        root: impl Into<PathBuf>,
        providers: Arc<ProviderStore>,
        users: Arc<UserStore>,
        tokens: Arc<TokenStore>,
    ) -> Self {
        Self {
            root: root.into(),
            providers,
            users,
            tokens,
            engines: AsyncMutex::new(HashMap::new()),
            create_locks: AsyncMutex::new(HashMap::new()),
        }
    }

    pub fn root(&self) -> &std::path::Path {
        &self.root
    }

    /// Bearer → 账号；与 `/v1` 使用同一 token 库，Basic 不进入引擎面。
    pub fn authenticate(&self, req: &Request<Body>) -> Result<String, Response> {
        let token = req
            .headers()
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| {
                let (scheme, token) = v.split_once(' ')?;
                scheme.eq_ignore_ascii_case("bearer").then_some(token)
            })
            .ok_or_else(|| {
                error_json(
                    StatusCode::UNAUTHORIZED,
                    "bearer token required (Authorization: Bearer lw_...)",
                )
            })?;
        let user = self
            .tokens
            .verify(token)
            .ok_or_else(|| error_json(StatusCode::UNAUTHORIZED, "invalid or revoked token"))?;
        if self.users.get(&user).is_none() {
            return Err(error_json(
                StatusCode::UNAUTHORIZED,
                "token owner no longer exists",
            ));
        }
        self.tokens.mark_used(token);
        Ok(user)
    }

    pub async fn engine_for(&self, user: &str) -> anyhow::Result<Arc<UserEngine>> {
        if let Some(engine) = self.engines.lock().await.get(user) {
            return Ok(engine.clone());
        }
        // 同一账号的并发首请求共用一个创建锁；不同账号互不阻塞。
        let create_lock = {
            let mut locks = self.create_locks.lock().await;
            locks
                .entry(user.to_string())
                .or_insert_with(|| Arc::new(AsyncMutex::new(())))
                .clone()
        };
        let _creating = create_lock.lock().await;
        if let Some(engine) = self.engines.lock().await.get(user) {
            return Ok(engine.clone());
        }
        let engine = Arc::new(self.create(user).await?);
        self.engines
            .lock()
            .await
            .insert(user.to_string(), engine.clone());
        Ok(engine)
    }

    /// provider CRUD 后刷新该账号的 settings 投影；账号引擎还没创建时无需动作
    /// （创建时会全量投影）。
    pub async fn sync_providers(&self, user: &str) -> anyhow::Result<()> {
        let engine = self.engines.lock().await.get(user).cloned();
        if let Some(engine) = engine {
            sync_settings(&engine.settings, self.providers.list_for(user)).await?;
        }
        Ok(())
    }

    async fn create(&self, user: &str) -> anyhow::Result<UserEngine> {
        // 账号在 UserStore 写入时已校验；这里再做一次，防止任何路径穿越进入引擎目录。
        if !crate::users::valid_username(user) {
            anyhow::bail!("invalid engine user name: {user:?}");
        }
        let dir = self.root.join(user);
        tokio::fs::create_dir_all(&dir).await?;
        let files_root = dir.join("files");
        tokio::fs::create_dir_all(&files_root).await?;

        let settings_path = dir.join("settings.json");
        let settings = SettingsStore::open(&settings_path, json!({})).await?;
        sync_settings(&settings, self.providers.list_for(user)).await?;

        let db_path = dir.join("conversations.db");
        let db = tokio::task::spawn_blocking(move || Db::open(&db_path)).await??;

        let provider = Arc::new(StationAiProvider {
            inner: OpenAiChatClient::new(),
            providers: self.providers.clone(),
            user: user.to_string(),
        });
        let chat = ChatService::new(Arc::new(db.clone()), settings.clone(), provider);

        // MCP 运行在电台：配置变更（/api/settings/patch → mcpServers）后 reconcile。
        let mcp = lw_core::mcp::McpManager::new(settings.clone());
        chat.attach_mcp(mcp.clone());
        let mut rx = settings.subscribe();
        let mcp_task = tokio::spawn(async move {
            mcp.reconcile().await;
            // Ok = 设置已变更；Lagged = 落后但值已变，照旧重连一次；Closed = 引擎释放。
            while let Ok(()) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) =
                rx.recv().await
            {
                mcp.reconcile().await;
            }
        });

        let app = Arc::new(lw_server::AppState {
            settings: settings.clone(),
            db: db.clone(),
        });
        let chat_state = Arc::new(lw_server::ChatState {
            app: app.clone(),
            chat: chat.clone(),
        });
        let files = lw_server::FilesState {
            db: db.clone(),
            files_root,
        };
        let memory = lw_server::api::memory_routes::MemoryState {
            db,
            settings: settings.clone(),
        };

        let api = Router::new()
            .route(
                "/settings",
                axum::routing::get({
                    let settings = settings.clone();
                    move || {
                        let settings = settings.clone();
                        async move { axum::Json(settings.snapshot()) }
                    }
                }),
            )
            .merge(lw_server::api::api_routes().with_state(app))
            .merge(lw_server::api::chat_api_routes().with_state(chat_state))
            .merge(lw_server::api::files::files_routes().with_state(files))
            .merge(lw_server::api::memory_routes::memory_routes().with_state(memory));
        let router = Router::new().nest("/api", api);

        Ok(UserEngine {
            user: user.to_string(),
            settings,
            chat,
            router,
            mcp_task,
        })
    }
}

pub struct UserEngine {
    pub user: String,
    pub settings: SettingsStore,
    pub chat: ChatServiceRef,
    pub router: Router,
    mcp_task: tokio::task::JoinHandle<()>,
}

impl Drop for UserEngine {
    fn drop(&mut self) {
        self.mcp_task.abort();
    }
}

/// `/api/**` 入口：鉴权 → 取账号引擎 → 交给 lw-server 端点层。
pub async fn handle(State(state): State<AppState>, req: Request<Body>) -> Response {
    let Some(hub) = state.ai.as_ref().and_then(|ai| ai.engine()) else {
        return error_json(StatusCode::NOT_FOUND, "engine disabled");
    };
    let user = match hub.authenticate(&req) {
        Ok(user) => user,
        Err(resp) => return resp,
    };
    if let Some(resp) = settings_guard(&req) {
        return resp;
    }
    let engine = match hub.engine_for(&user).await {
        Ok(engine) => engine,
        Err(err) => {
            tracing::error!("create engine for '{user}' failed: {err:#}");
            return error_json(StatusCode::INTERNAL_SERVER_ERROR, "engine unavailable");
        }
    };
    // settings 补丁可能夹带 provider key：先清洗再落盘，避免任何路径写出明文 key。
    let (req, mutated_settings) = match sanitize_settings_patch(req).await {
        Ok(req) => req,
        Err(resp) => return resp,
    };
    // 外层 `/api/{*path}` 的通配符参数会留在 request extensions；内层路由再插入
    // `{id}` 后，`Path` 提取器会同时看到两个参数并报 500。进入引擎路由前清空，
    // 让 lw-server 的路径参数从干净状态开始。
    let (mut parts, body) = req.into_parts();
    parts.extensions.clear();
    let req = Request::from_parts(parts, body);
    let response = engine
        .router
        .clone()
        .oneshot(req)
        .await
        .unwrap_or_else(|never| match never {});
    // 终端可以整树 patch settings：写成功后重新投影电台 provider（并再次清空 key）。
    if mutated_settings {
        if let Err(err) = hub.sync_providers(&user).await {
            tracing::warn!("re-project providers for '{user}' failed: {err:#}");
        }
    }
    response
}

/// `POST /api/settings/patch` 的 providers[].apiKey 一律清空后再交给引擎落盘。
/// 返回 (请求, 是否 settings 写请求)。
async fn sanitize_settings_patch(req: Request<Body>) -> Result<(Request<Body>, bool), Response> {
    let rel = req
        .uri()
        .path()
        .strip_prefix("/api")
        .unwrap_or(req.uri().path())
        .to_string();
    let is_settings_write = req.method() != axum::http::Method::GET && rel.starts_with("/settings");
    if req.method() != axum::http::Method::POST || rel != "/settings/patch" {
        return Ok((req, is_settings_write));
    }
    let (mut parts, body) = req.into_parts();
    let bytes = match axum::body::to_bytes(body, 1024 * 1024).await {
        Ok(bytes) => bytes,
        Err(_) => {
            return Err(error_json(
                StatusCode::PAYLOAD_TOO_LARGE,
                "settings patch body too large",
            ));
        }
    };
    let mut value: Value = match serde_json::from_slice(&bytes) {
        Ok(value) => value,
        Err(err) => {
            return Err(error_json(
                StatusCode::BAD_REQUEST,
                &format!("invalid settings patch: {err}"),
            ));
        }
    };
    strip_provider_keys(&mut value);
    let body = Body::from(serde_json::to_vec(&value).unwrap_or_default());
    parts.headers.remove(header::CONTENT_LENGTH);
    let req = Request::from_parts(parts, body);
    Ok((req, true))
}

/// 递归清空 providers[].apiKey；settings 落盘永不包含明文 key。
fn strip_provider_keys(value: &mut Value) {
    match value {
        Value::Object(map) => {
            if let Some(Value::Array(list)) = map.get_mut("providers") {
                for provider in list.iter_mut() {
                    if let Some(obj) = provider.as_object_mut() {
                        if obj.contains_key("apiKey") {
                            obj.insert("apiKey".into(), json!(""));
                        }
                    }
                }
            }
            for child in map.values_mut() {
                strip_provider_keys(child);
            }
        }
        Value::Array(list) => {
            for child in list.iter_mut() {
                strip_provider_keys(child);
            }
        }
        _ => {}
    }
}

/// provider 写端点统一由 `/v1/providers` 接管，返回 403 防两套真源分叉。
/// 模型选择（`/settings/model/*`、`/settings/assistant/model`）放行：候选模型
/// 只来自电台投影，终端仍需能选助手默认模型。
fn settings_guard(req: &Request<Body>) -> Option<Response> {
    let rel = req
        .uri()
        .path()
        .strip_prefix("/api")
        .unwrap_or(req.uri().path());
    let blocked = matches!(
        rel,
        "/settings/provider" | "/settings/provider/toggle" | "/settings/provider/delete"
    );
    blocked.then(|| {
        error_json(
            StatusCode::FORBIDDEN,
            "providers are managed by /v1/providers",
        )
    })
}

fn error_json(status: StatusCode, message: &str) -> Response {
    let body = json!({ "error": message, "code": status.as_u16() }).to_string();
    (status, [(header::CONTENT_TYPE, "application/json")], body).into_response()
}

/// 把 `/v1/providers` 投影进 settings 树（无 key），并保证助手至少能用上一个电台模型。
async fn sync_settings(
    settings: &SettingsStore,
    providers: Vec<ProviderEntry>,
) -> anyhow::Result<()> {
    let station: Vec<ProviderEntry> = providers
        .into_iter()
        .filter(|p| is_chat_kind(&p.kind))
        .collect();
    let station_ids: HashSet<String> = station.iter().map(|p| p.id.clone()).collect();
    let station_model_ids: HashSet<String> = station
        .iter()
        .flat_map(|p| p.models.iter())
        .map(|m| m.id.clone())
        .collect();
    let first_model = station
        .iter()
        .flat_map(|p| p.models.iter())
        .map(|m| m.id.clone())
        .next();
    let projected: Vec<Value> = station.iter().map(provider_json).collect();

    settings
        .update(move |mut tree| {
            if !tree.get("providers").is_some_and(Value::is_array) {
                tree["providers"] = json!([]);
            }
            let list = tree["providers"].as_array_mut().expect("array ensured");
            // 删掉已不存在的电台投影；默认 provider（UUID）原样保留（无 key）。
            list.retain(|p| {
                let id = p.get("id").and_then(Value::as_str).unwrap_or_default();
                !id.starts_with("prov_") || station_ids.contains(id)
            });
            for provider in &projected {
                match list.iter().position(|p| p.get("id") == provider.get("id")) {
                    Some(index) => list[index] = provider.clone(),
                    None => list.push(provider.clone()),
                }
            }
            // 双保险：settings 落盘永不包含非空 key（正常路径根本走不到这里）。
            for provider in list.iter_mut() {
                if let Some(obj) = provider.as_object_mut() {
                    if obj
                        .get("apiKey")
                        .and_then(Value::as_str)
                        .is_some_and(|key| !key.is_empty())
                    {
                        obj.insert("apiKey".into(), json!(""));
                    }
                }
            }

            if let Some(first) = first_model {
                if let Some(assistants) = tree.get_mut("assistants").and_then(Value::as_array_mut) {
                    for assistant in assistants {
                        let current = assistant
                            .get("chatModelId")
                            .and_then(Value::as_str)
                            .unwrap_or_default();
                        if !station_model_ids.contains(current) {
                            assistant["chatModelId"] = json!(first);
                        }
                    }
                }
            }
            Ok(tree)
        })
        .await
        .map_err(|e| anyhow::anyhow!(e.message))
}

fn provider_json(provider: &ProviderEntry) -> Value {
    let models: Vec<Value> = provider
        .models
        .iter()
        .map(|m| {
            json!({
                "id": m.id,
                "modelId": m.model_id,
                "displayName": m.display_name,
                "type": "CHAT",
                "inputModalities": m.input_modalities,
                "outputModalities": m.output_modalities,
                "abilities": m.abilities,
                "tools": m.tools,
            })
        })
        .collect();
    let headers: Vec<Value> = provider
        .custom_headers
        .iter()
        .map(|h| json!({ "name": h.name, "value": h.value }))
        .collect();
    json!({
        "type": "openai",
        "id": provider.id,
        "enabled": true,
        "name": provider.name,
        "apiKey": "",
        "baseUrl": provider.base_url,
        "chatCompletionsPath": provider.chat_completions_path,
        "includeHistoryReasoning": provider.include_history_reasoning,
        "customHeaders": headers,
        "models": models,
    })
}

/// lw-ai provider 包装：settings 里只有元数据，调用前按 provider id 取 key 注入。
struct StationAiProvider {
    inner: OpenAiChatClient,
    providers: Arc<ProviderStore>,
    user: String,
}

impl StationAiProvider {
    fn with_key(&self, config: &OpenAiConfig) -> OpenAiConfig {
        let key = self
            .providers
            .get_for(&self.user, &config.id)
            .and_then(|entry| self.providers.secret(&entry.id))
            .unwrap_or_default();
        OpenAiConfig {
            api_key: key,
            ..config.clone()
        }
    }
}

#[async_trait]
impl AiProvider for StationAiProvider {
    async fn stream_text(
        &self,
        config: &OpenAiConfig,
        messages: &[UIMessage],
        params: &GenerationParams,
    ) -> Result<UnboundedReceiver<Result<StreamChunk, ProviderError>>, ProviderError> {
        let config = self.with_key(config);
        <OpenAiChatClient as AiProvider>::stream_text(&self.inner, &config, messages, params).await
    }

    async fn generate_text(
        &self,
        config: &OpenAiConfig,
        messages: &[UIMessage],
        params: &GenerationParams,
    ) -> Result<TextGenerationResult, ProviderError> {
        let config = self.with_key(config);
        <OpenAiChatClient as AiProvider>::generate_text(&self.inner, &config, messages, params)
            .await
    }
}
