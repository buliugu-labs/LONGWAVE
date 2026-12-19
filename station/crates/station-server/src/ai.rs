//! AI 代理（S3）：`/v1` 协议面向终端，station 侧持有 provider/key 并转发归一化 chunk。
//!
//! ```text
//! POST   /v1/chat/stream           UIMessage[] → SSE（首帧 meta + ChunkEvent v1；#29 生成脱管落 job log）
//! GET    /v1/chat/resume?job_id=&from_seq=   #29 resume：重放 job log + 续流（SSE；format=json 调试快照）
//! POST   /v1/chat/jobs/{job_id}/cancel       #29 取消脱管生成（幂等，owner 校验）
//! GET    /v1/providers             账号内 provider 列表（不含 key）
//! GET    /v1/providers/{id}        单个 provider（终端编辑表单）
//! POST   /v1/providers             新增（key 只写独立 secrets 文件）
//! PUT    /v1/providers/{id}        修改（apiKey 缺省 = 保留；空串 = 清除）
//! DELETE /v1/providers/{id}        删除
//! POST   /v1/search                联网搜索代理（tavily/brave/serpapi）
//! ```
//!
//! 认证：`Authorization: Bearer lw_...`（与 `/dav` 同一 token，D9）。
//! 协议版本：请求可带 `X-LW-Protocol: 1`（缺省按 1）；响应恒带 `X-LW-Protocol: 1`。
//!
//! 隐私红线：请求消息/提示词只过内存、不落盘；日志只记 user/provider/model。
//! #29 起生成事件（模型输出 chunk）脱管落 `<data>/chat-jobs/<job_id>.jsonl`
//! 供断线 resume，TTL 24h（见 [`crate::jobs`]）。
//! 归一化在 station 发生（D7）：lw-ai 消费上游 SSE → `StreamChunk` → 本模块加 seq 转发。

use std::convert::Infallible;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use axum::body::Body;
use axum::extract::State;
use axum::http::header::{AUTHORIZATION, CACHE_CONTROL, CONTENT_TYPE, WWW_AUTHENTICATE};
use axum::http::{HeaderValue, Request, Response, StatusCode};
use axum::response::IntoResponse;
use axum::response::sse::{Event, KeepAlive, Sse};
use lw_ai::provider::openai::OpenAiChatClient;
use lw_ai::provider::types::{
    AiTool, CustomBody, CustomHeader, GenerationParams, Modality, ModelAbility, ModelInfo,
    OpenAiConfig, ReasoningLevel,
};
use lw_ai::ui::UIMessage;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::AppState;
use crate::jobs::{CancelResult, JobManager, JobMeta, JobTail, TailError};
use crate::providers::{
    HeaderSpec, MAX_HEADERS_PER_PROVIDER, ModelSpec, ProviderEntry, ProviderInput, ProviderStore,
    is_chat_kind, is_search_kind, validate_header,
};
use crate::tokens::TokenStore;
use crate::users::UserStore;

const PROTOCOL_VERSION: &str = "1";
const PROTOCOL_HEADER: &str = "x-lw-protocol";
const MAX_JSON_BODY: usize = 1024 * 1024;
const MAX_CHAT_BODY: usize = 32 * 1024 * 1024;
const MAX_SEARCH_RESULTS: u32 = 20;
const DEFAULT_SEARCH_RESULTS: u32 = 5;
const MAX_TOOLS: usize = 64;
const MAX_CUSTOM_BODIES: usize = 32;

type Req = Request<Body>;
type Resp = Response<Body>;

pub struct V1Service {
    providers: Arc<ProviderStore>,
    users: Arc<UserStore>,
    tokens: Arc<TokenStore>,
    chat: OpenAiChatClient,
    search_http: reqwest::Client,
    /// #29 脱管生成 job（chunk log + resume + cancel），目录 `<data>/chat-jobs`。
    jobs: Arc<JobManager>,
    /// LW 终端模式的账号引擎 Hub（`/api/**`）；`None` = 仅代理形态。
    engine: OnceLock<Arc<crate::engine::EngineHub>>,
}

impl V1Service {
    /// `jobs_dir` = #29 chunk log 目录（`<data>/chat-jobs`；启动时扫描残留 log）。
    pub fn new(
        providers: Arc<ProviderStore>,
        users: Arc<UserStore>,
        tokens: Arc<TokenStore>,
        jobs_dir: impl Into<PathBuf>,
    ) -> Self {
        let search_http = reqwest::Client::builder()
            .timeout(Duration::from_secs(25))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            providers,
            users,
            tokens,
            chat: OpenAiChatClient::new(),
            search_http,
            jobs: Arc::new(JobManager::new(jobs_dir)),
            engine: OnceLock::new(),
        }
    }

    /// 启用账号引擎面（LW 终端模式）。数据落 `<root>/<username>/`。
    pub fn with_engine(self, root: impl Into<PathBuf>) -> Self {
        let hub = crate::engine::EngineHub::new(
            root,
            self.providers.clone(),
            self.users.clone(),
            self.tokens.clone(),
        );
        let _ = self.engine.set(Arc::new(hub));
        self
    }

    /// 已启用的账号引擎 Hub；未启用时为 `None`。
    pub fn engine(&self) -> Option<&Arc<crate::engine::EngineHub>> {
        self.engine.get()
    }

    /// provider 真源；管理端 AI 引擎页与 `/v1` 共用。
    pub fn providers(&self) -> &Arc<ProviderStore> {
        &self.providers
    }

    /// provider 元数据变更后刷新该账号 settings 投影（key 永不进入 settings）。
    async fn refresh_engine(&self, user: &str) {
        if let Some(hub) = self.engine.get() {
            if let Err(err) = hub.sync_providers(user).await {
                tracing::warn!("refresh engine settings for '{user}' failed: {err:#}");
            }
        }
    }

    pub async fn dispatch(&self, req: Req) -> Resp {
        if let Some(resp) = protocol_guard(&req) {
            return resp;
        }
        let user = match self.authenticate(&req) {
            Ok(user) => user,
            Err(resp) => return resp,
        };

        let method = req.method().clone();
        let rel = req
            .uri()
            .path()
            .strip_prefix("/v1")
            .unwrap_or("")
            .trim_matches('/')
            .to_string();

        match (method.as_str(), rel.as_str()) {
            ("POST", "chat/stream") => self.chat_stream(req, &user).await,
            ("GET", "chat/resume") => self.chat_resume(req, &user).await,
            ("POST", path)
                if path.starts_with("chat/jobs/")
                    && path.ends_with("/cancel")
                    && path.len() > "chat/jobs/".len() + "/cancel".len() =>
            {
                let job_id = &path["chat/jobs/".len()..path.len() - "/cancel".len()];
                if job_id.is_empty() || job_id.contains('/') {
                    return api_error(StatusCode::NOT_FOUND, "not_found", "not found");
                }
                self.chat_cancel(&user, job_id).await
            }
            ("GET", "providers") => self.list_providers(&user).await,
            ("POST", "providers") => self.create_provider(req, &user).await,
            ("POST", "search") => self.search(req, &user).await,
            ("GET" | "PUT" | "DELETE", id) if id.starts_with("providers/") => {
                let id = &id["providers/".len()..];
                if id.is_empty() || id.contains('/') {
                    return api_error(StatusCode::NOT_FOUND, "not_found", "not found");
                }
                match method.as_str() {
                    "GET" => self.get_provider(&user, id),
                    "PUT" => self.update_provider(req, &user, id).await,
                    _ => self.delete_provider(&user, id).await,
                }
            }
            _ => api_error(
                StatusCode::NOT_FOUND,
                "not_found",
                format!("unknown /v1 endpoint: {} {}", method, req.uri().path()),
            ),
        }
    }

    fn authenticate(&self, req: &Req) -> Result<String, Resp> {
        let token = bearer_token(req)
            .ok_or_else(|| unauthorized("bearer token required (Authorization: Bearer lw_...)"))?;
        let user = self
            .tokens
            .verify(token)
            .ok_or_else(|| unauthorized("invalid or revoked token"))?;
        if self.users.get(&user).is_none() {
            return Err(unauthorized("token owner no longer exists"));
        }
        self.tokens.mark_used(token);
        Ok(user)
    }

    // -----------------------------------------------------------------------
    // providers CRUD
    // -----------------------------------------------------------------------

    async fn list_providers(&self, user: &str) -> Resp {
        let providers: Vec<ProviderDto> = self
            .providers
            .list_for(user)
            .into_iter()
            .map(|entry| self.provider_dto(entry))
            .collect();
        // 快速模型下发（工单 #27）：把账号已选快速模型（电台 model id）随
        // /v1/providers 带出，终端据此映射自己的镜像模型 UUID。引擎未启用或
        // 读取失败 → 省略字段（终端保留本地值，绝不清空）。
        let fast_model_id = match self.engine.get() {
            Some(hub) => hub
                .engine_for(user)
                .await
                .ok()
                .and_then(|engine| {
                    engine
                        .settings
                        .snapshot()
                        .get("fastModelId")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                }),
            None => None,
        };
        json_response(StatusCode::OK, &ProvidersDto { providers, fast_model_id })
    }

    fn get_provider(&self, user: &str, id: &str) -> Resp {
        match self.providers.get_for(user, id) {
            Some(entry) => json_response(StatusCode::OK, &self.provider_dto(entry)),
            None => provider_not_found(),
        }
    }

    async fn create_provider(&self, req: Req, user: &str) -> Resp {
        let input: ProviderInput = match read_json(req, MAX_JSON_BODY).await {
            Ok(v) => v,
            Err(resp) => return resp,
        };
        match self.providers.create(user, &input) {
            Ok(entry) => {
                self.refresh_engine(user).await;
                json_response(StatusCode::CREATED, &self.provider_dto(entry))
            }
            Err(err) => provider_error(err),
        }
    }

    async fn update_provider(&self, req: Req, user: &str, id: &str) -> Resp {
        let input: ProviderInput = match read_json(req, MAX_JSON_BODY).await {
            Ok(v) => v,
            Err(resp) => return resp,
        };
        match self.providers.update(user, id, &input) {
            Ok(entry) => {
                self.refresh_engine(user).await;
                json_response(StatusCode::OK, &self.provider_dto(entry))
            }
            Err(err) => provider_error(err),
        }
    }

    async fn delete_provider(&self, user: &str, id: &str) -> Resp {
        match self.providers.delete(user, id) {
            Ok(true) => {
                self.refresh_engine(user).await;
                Response::builder()
                    .status(StatusCode::NO_CONTENT)
                    .body(Body::empty())
                    .expect("valid response")
            }
            Ok(false) => provider_not_found(),
            Err(err) => provider_error(err),
        }
    }

    fn provider_dto(&self, entry: ProviderEntry) -> ProviderDto {
        let has_key = self.providers.has_key(&entry.id);
        ProviderDto {
            id: entry.id,
            name: entry.name,
            kind: entry.kind.clone(),
            capabilities: crate::providers::capabilities(&entry.kind)
                .iter()
                .map(|s| s.to_string())
                .collect(),
            base_url: entry.base_url,
            chat_completions_path: entry.chat_completions_path,
            include_history_reasoning: entry.include_history_reasoning,
            custom_headers: entry.custom_headers,
            models: entry.models,
            has_key,
            created_at: entry.created_at,
            updated_at: entry.updated_at,
        }
    }

    // -----------------------------------------------------------------------
    // chat stream
    // -----------------------------------------------------------------------

    async fn chat_stream(&self, req: Req, user: &str) -> Resp {
        let body: ChatRequest = match read_json(req, MAX_CHAT_BODY).await {
            Ok(v) => v,
            Err(resp) => return resp,
        };
        if body.messages.is_empty() {
            return api_error(
                StatusCode::BAD_REQUEST,
                "invalid_request",
                "messages must not be empty",
            );
        }
        if let Err(message) = validate_options(&body.options) {
            return api_error(StatusCode::BAD_REQUEST, "invalid_request", message);
        }
        let conversation_id =
            match normalize_ref_field(body.conversation_id.as_deref(), "conversationId") {
                Ok(value) => value,
                Err(resp) => return resp,
            };
        let message_id = match normalize_ref_field(body.message_id.as_deref(), "messageId") {
            Ok(value) => value,
            Err(resp) => return resp,
        };

        let provider = match self.providers.get_for(user, body.provider_ref.trim()) {
            Some(p) => p,
            None => return provider_not_found(),
        };
        if !is_chat_kind(&provider.kind) {
            return api_error(
                StatusCode::BAD_REQUEST,
                "provider_kind_mismatch",
                format!(
                    "provider '{}' has kind '{}' and cannot be used for chat",
                    provider.id, provider.kind
                ),
            );
        }
        let model = match resolve_model(
            &provider,
            body.model.as_deref().or(body.options.model.as_deref()),
        ) {
            Ok(m) => m,
            Err(resp) => return resp,
        };

        let request_id = random_id("lwreq_");
        let session_id = body
            .session_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .unwrap_or_else(|| request_id.clone());
        if HeaderValue::from_bytes(session_id.as_bytes()).is_err() {
            return api_error(
                StatusCode::BAD_REQUEST,
                "invalid_request",
                "sessionId contains characters not allowed in an HTTP header",
            );
        }

        let config = OpenAiConfig {
            id: provider.id.clone(),
            api_key: self.providers.secret(&provider.id).unwrap_or_default(),
            base_url: provider.base_url.clone(),
            chat_completions_path: provider.chat_completions_path.clone(),
            include_history_reasoning: provider.include_history_reasoning,
            custom_headers: provider
                .custom_headers
                .iter()
                .map(|h| CustomHeader {
                    name: h.name.clone(),
                    value: h.value.clone(),
                })
                .collect(),
        };
        let params = build_params(&model, &body.options, session_id.clone());

        tracing::info!(
            user,
            provider = %provider.id,
            model = %model.model_id,
            messages = body.messages.len(),
            "v1 chat stream"
        );

        let rx = match self
            .chat
            .stream_chat(&config, &params, &body.messages)
            .await
        {
            Ok(rx) => rx,
            Err(err) => {
                // 不把上游错误体写进日志（可能回显用户输入）；错误摘要只回给客户端。
                tracing::warn!(user, provider = %provider.id, "v1 upstream failed");
                return api_error(
                    StatusCode::BAD_GATEWAY,
                    "upstream_error",
                    format!(
                        "upstream request failed: {}",
                        truncate(&err.to_string(), 2000)
                    ),
                );
            }
        };

        // #29：生成脱管——建连成功后交给后台 job 跑完并写 chunk log；
        // HTTP 响应只是 tail log 的一个读者，连接断开不影响生成。
        let job_id = random_id(crate::jobs::JOB_PREFIX);
        let meta = JobMeta {
            job_id: job_id.clone(),
            user: user.to_string(),
            provider_ref: provider.id.clone(),
            model: model.model_id.clone(),
            conversation_id,
            message_id,
            session_id,
            created_at: crate::users::now_ms(),
        };
        let tail = match self.jobs.start_job(meta, rx).await {
            Ok(tail) => tail,
            Err(err) => {
                tracing::warn!(user, provider = %provider.id, "failed to start chat job: {err}");
                return api_error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "internal",
                    "failed to start chat job",
                );
            }
        };

        let mut resp = sse_response(tail);
        let headers = resp.headers_mut();
        headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
        headers.insert("x-accel-buffering", HeaderValue::from_static("no"));
        headers.insert(
            "x-lw-request-id",
            HeaderValue::from_bytes(request_id.as_bytes())
                .unwrap_or_else(|_| HeaderValue::from_static("invalid")),
        );
        headers.insert(
            "x-lw-job-id",
            HeaderValue::from_bytes(job_id.as_bytes())
                .unwrap_or_else(|_| HeaderValue::from_static("invalid")),
        );
        resp
    }

    // -----------------------------------------------------------------------
    // #29 chat jobs：resume / cancel
    // -----------------------------------------------------------------------

    /// `GET /v1/chat/resume?job_id=<id>&from_seq=<N>[&format=json]`
    ///
    /// from_seq = 起始 seq（含 N，缺省 1）；SSE 首帧 meta，随后重放 log 里
    /// `seq >= from_seq` 的 chunk，job 未结束则续 tail 到终态（见 [`crate::jobs`]）。
    async fn chat_resume(&self, req: Req, user: &str) -> Resp {
        let query = req.uri().query().unwrap_or("");
        let job_id = query_param(query, "job_id")
            .or_else(|| query_param(query, "jobId"))
            .unwrap_or_default();
        if job_id.is_empty() {
            return api_error(
                StatusCode::BAD_REQUEST,
                "invalid_request",
                "job_id is required",
            );
        }
        let from_seq = match query_param(query, "from_seq").or_else(|| query_param(query, "fromSeq"))
        {
            None => 1,
            Some(raw) => match raw.trim().parse::<u64>() {
                Ok(value) => value.max(1),
                Err(_) => {
                    return api_error(
                        StatusCode::BAD_REQUEST,
                        "invalid_request",
                        "from_seq must be a non-negative integer",
                    );
                }
            },
        };
        let tail = match self.jobs.resume_tail(&job_id, user, from_seq).await {
            Ok(tail) => tail,
            Err(TailError::NotFound) => return job_not_found(),
        };
        if query_param(query, "format").as_deref() == Some("json") {
            let (frames, status) = tail.drain_persisted().await;
            let body = json!({ "jobId": job_id, "status": status, "frames": frames });
            let mut resp = json_response(StatusCode::OK, &body);
            insert_optional_header(resp.headers_mut(), "x-lw-job-id", &job_id);
            return resp;
        }
        let mut resp = sse_response(tail);
        let headers = resp.headers_mut();
        headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
        headers.insert("x-accel-buffering", HeaderValue::from_static("no"));
        insert_optional_header(headers, "x-lw-job-id", &job_id);
        resp
    }

    /// `POST /v1/chat/jobs/{job_id}/cancel`：幂等；owner 校验；已结束返回现状。
    async fn chat_cancel(&self, user: &str, job_id: &str) -> Resp {
        match self.jobs.cancel(job_id, user).await {
            CancelResult::NotFound => job_not_found(),
            CancelResult::Status(status) => {
                json_response(StatusCode::OK, &json!({ "jobId": job_id, "status": status }))
            }
        }
    }

    // -----------------------------------------------------------------------
    // search
    // -----------------------------------------------------------------------

    async fn search(&self, req: Req, user: &str) -> Resp {
        let body: SearchRequest = match read_json(req, MAX_JSON_BODY).await {
            Ok(v) => v,
            Err(resp) => return resp,
        };
        let query = body.query.trim();
        if query.is_empty() {
            return api_error(
                StatusCode::BAD_REQUEST,
                "invalid_request",
                "query must not be empty",
            );
        }
        if query.chars().count() > 4096 {
            return api_error(
                StatusCode::BAD_REQUEST,
                "invalid_request",
                "query is too long (max 4096 characters)",
            );
        }
        let max_results = body
            .max_results
            .unwrap_or(DEFAULT_SEARCH_RESULTS)
            .clamp(1, MAX_SEARCH_RESULTS);

        let provider = match self.providers.get_for(user, body.provider_ref.trim()) {
            Some(p) => p,
            None => return provider_not_found(),
        };
        if !is_search_kind(&provider.kind) {
            return api_error(
                StatusCode::BAD_REQUEST,
                "provider_kind_mismatch",
                format!(
                    "provider '{}' has kind '{}' and cannot be used for search",
                    provider.id, provider.kind
                ),
            );
        }
        let key = self.providers.secret(&provider.id).unwrap_or_default();
        if key.trim().is_empty() {
            return api_error(
                StatusCode::BAD_REQUEST,
                "provider_key_missing",
                "search provider has no API key",
            );
        }

        tracing::info!(user, provider = %provider.id, kind = %provider.kind, "v1 search");
        let result = match provider.kind.as_str() {
            "tavily" => {
                self.search_tavily(&provider, &key, query, max_results)
                    .await
            }
            "brave" => self.search_brave(&provider, &key, query, max_results).await,
            "serpapi" => {
                self.search_serpapi(&provider, &key, query, max_results)
                    .await
            }
            _ => unreachable!("provider kind validated by is_search_kind"),
        };
        match result {
            Ok((answer, results)) => json_response(
                StatusCode::OK,
                &SearchResponse {
                    provider: provider.id,
                    query: query.to_string(),
                    answer,
                    results,
                },
            ),
            Err(resp) => resp,
        }
    }

    async fn search_tavily(
        &self,
        provider: &ProviderEntry,
        key: &str,
        query: &str,
        max_results: u32,
    ) -> Result<(Option<String>, Vec<SearchResult>), Resp> {
        let url = join_url(&provider.base_url, "search");
        let response = self
            .search_http
            .post(&url)
            .json(&json!({
                "api_key": key,
                "query": query,
                "max_results": max_results,
                "include_answer": true,
            }))
            .send()
            .await
            .map_err(|e| upstream_transport(e, &provider.id))?;
        let value = read_upstream_json(response, &provider.id).await?;
        let mut results = Vec::new();
        if let Some(items) = value.get("results").and_then(Value::as_array) {
            for item in items.iter().take(max_results as usize) {
                results.push(SearchResult {
                    title: string_field(item, "title").unwrap_or_default(),
                    url: string_field(item, "url").unwrap_or_default(),
                    snippet: truncate(&string_field(item, "content").unwrap_or_default(), 2000),
                });
            }
        }
        let answer = string_field(&value, "answer").filter(|s| !s.trim().is_empty());
        Ok((answer, trim_results(results)))
    }

    async fn search_brave(
        &self,
        provider: &ProviderEntry,
        key: &str,
        query: &str,
        max_results: u32,
    ) -> Result<(Option<String>, Vec<SearchResult>), Resp> {
        let url = join_url(&provider.base_url, "res/v1/web/search");
        let response = self
            .search_http
            .get(&url)
            .query(&[("q", query.to_string()), ("count", max_results.to_string())])
            .header("X-Subscription-Token", key)
            .header("Accept", "application/json")
            .send()
            .await
            .map_err(|e| upstream_transport(e, &provider.id))?;
        let value = read_upstream_json(response, &provider.id).await?;
        let mut results = Vec::new();
        if let Some(items) = value
            .get("web")
            .and_then(|v| v.get("results"))
            .and_then(Value::as_array)
        {
            for item in items.iter().take(max_results as usize) {
                results.push(SearchResult {
                    title: string_field(item, "title").unwrap_or_default(),
                    url: string_field(item, "url").unwrap_or_default(),
                    snippet: truncate(&string_field(item, "description").unwrap_or_default(), 2000),
                });
            }
        }
        Ok((None, trim_results(results)))
    }

    async fn search_serpapi(
        &self,
        provider: &ProviderEntry,
        key: &str,
        query: &str,
        max_results: u32,
    ) -> Result<(Option<String>, Vec<SearchResult>), Resp> {
        let url = join_url(&provider.base_url, "search.json");
        let response = self
            .search_http
            .get(&url)
            .query(&[
                ("q", query.to_string()),
                ("num", max_results.to_string()),
                ("api_key", key.to_string()),
            ])
            .send()
            .await
            .map_err(|e| upstream_transport(e, &provider.id))?;
        let value = read_upstream_json(response, &provider.id).await?;
        let mut results = Vec::new();
        if let Some(items) = value.get("organic_results").and_then(Value::as_array) {
            for item in items.iter().take(max_results as usize) {
                results.push(SearchResult {
                    title: string_field(item, "title").unwrap_or_default(),
                    url: string_field(item, "link").unwrap_or_default(),
                    snippet: truncate(&string_field(item, "snippet").unwrap_or_default(), 2000),
                });
            }
        }
        Ok((None, trim_results(results)))
    }
}

pub async fn handle(State(state): State<AppState>, req: Req) -> Resp {
    let Some(ai) = state.ai.as_ref() else {
        return api_error(StatusCode::NOT_FOUND, "not_found", "AI proxy is disabled");
    };
    let mut resp = ai.dispatch(req).await;
    resp.headers_mut()
        .insert("x-lw-protocol", HeaderValue::from_static(PROTOCOL_VERSION));
    resp
}

// ---------------------------------------------------------------------------
// 请求/响应 DTO
// ---------------------------------------------------------------------------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ProvidersDto {
    providers: Vec<ProviderDto>,
    /// 账号已选快速模型（电台 model id），供终端镜像映射；未配置时省略
    #[serde(skip_serializing_if = "Option::is_none")]
    fast_model_id: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ProviderDto {
    id: String,
    name: String,
    kind: String,
    capabilities: Vec<String>,
    base_url: String,
    chat_completions_path: String,
    include_history_reasoning: bool,
    custom_headers: Vec<HeaderSpec>,
    models: Vec<ModelSpec>,
    has_key: bool,
    created_at: i64,
    updated_at: i64,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChatRequest {
    provider_ref: String,
    #[serde(default)]
    model: Option<String>,
    messages: Vec<UIMessage>,
    #[serde(default)]
    options: ChatOptions,
    #[serde(default)]
    session_id: Option<String>,
    /// #29 可选归属（旧终端不传 = null；随 job log 头行记录，不落请求消息正文）
    #[serde(default)]
    conversation_id: Option<String>,
    /// #29 可选归属（同 conversationId）
    #[serde(default)]
    message_id: Option<String>,
}

#[derive(serde::Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct ChatOptions {
    /// v0 草案把 model 放在 options 里；v1 规范放顶层，这里保留兼容。
    model: Option<String>,
    temperature: Option<f32>,
    top_p: Option<f32>,
    max_tokens: Option<i32>,
    reasoning_level: Option<ReasoningLevel>,
    custom_headers: Vec<HeaderSpec>,
    custom_body: Vec<BodySpec>,
    tools: Vec<ToolSpec>,
}

#[derive(serde::Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct BodySpec {
    key: String,
    value: Value,
}

#[derive(serde::Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct ToolSpec {
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    parameters: Option<Value>,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct SearchRequest {
    provider_ref: String,
    query: String,
    #[serde(default)]
    max_results: Option<u32>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SearchResponse {
    provider: String,
    query: String,
    answer: Option<String>,
    results: Vec<SearchResult>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SearchResult {
    title: String,
    url: String,
    snippet: String,
}

#[derive(Serialize)]
struct ErrorEnvelope {
    error: ErrorBody,
}

#[derive(Serialize)]
struct ErrorBody {
    code: &'static str,
    message: String,
}

// ---------------------------------------------------------------------------
// 校验 / 构造
// ---------------------------------------------------------------------------

fn validate_options(options: &ChatOptions) -> Result<(), String> {
    if let Some(t) = options.temperature {
        if !t.is_finite() || !(0.0..=2.0).contains(&t) {
            return Err("temperature must be a finite number in [0, 2]".into());
        }
    }
    if let Some(p) = options.top_p {
        if !p.is_finite() || !(0.0..=1.0).contains(&p) {
            return Err("topP must be a finite number in [0, 1]".into());
        }
    }
    if let Some(t) = options.max_tokens {
        if !(1..=1_000_000).contains(&t) {
            return Err("maxTokens must be in [1, 1000000]".into());
        }
    }
    if options.custom_headers.len() > MAX_HEADERS_PER_PROVIDER {
        return Err(format!("at most {MAX_HEADERS_PER_PROVIDER} custom headers"));
    }
    for header in &options.custom_headers {
        validate_header(&header.name, &header.value).map_err(|e| e.message)?;
    }
    if options.custom_body.len() > MAX_CUSTOM_BODIES {
        return Err(format!("at most {MAX_CUSTOM_BODIES} custom body fields"));
    }
    for body in &options.custom_body {
        if body.key.trim().is_empty() {
            return Err("custom body key must not be blank".into());
        }
        if body.key.len() > 200 {
            return Err("custom body key is too long".into());
        }
        let key = body.key.trim().to_ascii_lowercase();
        if matches!(key.as_str(), "stream" | "messages" | "model") {
            return Err(format!(
                "custom body key '{}' is reserved by the station",
                body.key.trim()
            ));
        }
    }
    if options.tools.len() > MAX_TOOLS {
        return Err(format!("at most {MAX_TOOLS} tools"));
    }
    for tool in &options.tools {
        if tool.name.trim().is_empty() {
            return Err("tool name must not be blank".into());
        }
        if tool.name.len() > 200 {
            return Err("tool name is too long".into());
        }
    }
    Ok(())
}

fn resolve_model(provider: &ProviderEntry, requested: Option<&str>) -> Result<ModelSpec, Resp> {
    if provider.models.is_empty() {
        return Err(api_error(
            StatusCode::BAD_REQUEST,
            "model_not_found",
            format!("provider '{}' has no models configured", provider.id),
        ));
    }
    match requested.map(str::trim).filter(|s| !s.is_empty()) {
        Some(want) => provider
            .models
            .iter()
            .find(|m| m.id == want || m.model_id == want)
            .cloned()
            .ok_or_else(|| {
                api_error(
                    StatusCode::NOT_FOUND,
                    "model_not_found",
                    format!("no model '{want}' in provider '{}'", provider.id),
                )
            }),
        None => Ok(provider.models[0].clone()),
    }
}

fn build_params(spec: &ModelSpec, options: &ChatOptions, session_id: String) -> GenerationParams {
    let model = ModelInfo {
        id: spec.id.clone(),
        model_id: spec.model_id.clone(),
        display_name: spec.display_name.clone(),
        input_modalities: spec.input_modalities.iter().map(|m| modality(m)).collect(),
        output_modalities: spec.output_modalities.iter().map(|m| modality(m)).collect(),
        abilities: spec
            .abilities
            .iter()
            .filter_map(|a| match a.as_str() {
                "TOOL" => Some(ModelAbility::Tool),
                "REASONING" => Some(ModelAbility::Reasoning),
                _ => None,
            })
            .collect(),
    };
    let mut params = GenerationParams::new(model);
    params.temperature = options.temperature;
    params.top_p = options.top_p;
    params.max_tokens = options.max_tokens;
    params.reasoning_level = options.reasoning_level.unwrap_or_default();
    params.tools = options
        .tools
        .iter()
        .filter(|t| !t.name.trim().is_empty())
        .map(|t| AiTool {
            name: t.name.trim().to_string(),
            description: t.description.clone(),
            parameters: t.parameters.clone(),
        })
        .collect();
    params.custom_headers = options
        .custom_headers
        .iter()
        .map(|h| CustomHeader {
            name: h.name.trim().to_string(),
            value: h.value.clone(),
        })
        .collect();
    params.custom_body = options
        .custom_body
        .iter()
        .map(|b| CustomBody {
            key: b.key.trim().to_string(),
            value: b.value.clone(),
        })
        .collect();
    params.session_id = Some(session_id);
    params
}

fn modality(value: &str) -> Modality {
    if value.eq_ignore_ascii_case("IMAGE") {
        Modality::Image
    } else {
        Modality::Text
    }
}

// ---------------------------------------------------------------------------
// 搜索辅助
// ---------------------------------------------------------------------------

fn join_url(base: &str, path: &str) -> String {
    format!(
        "{}/{}",
        base.trim_end_matches('/'),
        path.trim_start_matches('/')
    )
}

async fn read_upstream_json(response: reqwest::Response, provider_id: &str) -> Result<Value, Resp> {
    let status = response.status();
    if !status.is_success() {
        tracing::warn!(
            provider = provider_id,
            status = status.as_u16(),
            "search upstream error"
        );
        let message = match status.as_u16() {
            401 | 403 => format!(
                "search provider rejected the API key (HTTP {})",
                status.as_u16()
            ),
            _ => format!("search provider returned HTTP {}", status.as_u16()),
        };
        return Err(api_error(
            StatusCode::BAD_GATEWAY,
            "upstream_error",
            message,
        ));
    }
    let body = response
        .text()
        .await
        .map_err(|e| upstream_transport(e, provider_id))?;
    serde_json::from_str(&body).map_err(|e| {
        api_error(
            StatusCode::BAD_GATEWAY,
            "upstream_error",
            format!("search provider returned invalid JSON: {e}"),
        )
    })
}

fn upstream_transport(err: reqwest::Error, provider_id: &str) -> Resp {
    tracing::warn!(provider = provider_id, error = %err, "search transport error");
    api_error(
        StatusCode::BAD_GATEWAY,
        "upstream_error",
        format!(
            "search request failed: {}",
            truncate(&err.to_string(), 1000)
        ),
    )
}

fn string_field(value: &Value, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn trim_results(results: Vec<SearchResult>) -> Vec<SearchResult> {
    results
        .into_iter()
        .filter(|r| !r.url.is_empty())
        .map(|mut r| {
            if r.title.is_empty() {
                r.title = r.url.clone();
            }
            r
        })
        .collect()
}

// ---------------------------------------------------------------------------
// HTTP 辅助
// ---------------------------------------------------------------------------

/// 把 [`JobTail`] 包成 SSE 响应（live 与 resume 共用）。
fn sse_response(tail: JobTail) -> Resp {
    let stream = futures_util::stream::unfold(tail, |mut tail| async move {
        let frame = tail.next_frame().await?;
        Some((Ok::<_, Infallible>(Event::default().data(frame)), tail))
    });
    Sse::new(stream)
        .keep_alive(
            KeepAlive::new()
                .interval(Duration::from_secs(15))
                .text("keep-alive"),
        )
        .into_response()
}

fn insert_optional_header(headers: &mut axum::http::HeaderMap, name: &'static str, value: &str) {
    if let Ok(value) = HeaderValue::from_bytes(value.as_bytes()) {
        headers.insert(name, value);
    }
}

fn job_not_found() -> Resp {
    api_error(StatusCode::NOT_FOUND, "job_not_found", "no such job")
}

/// #29 可选归属字段（conversationId/messageId）：trim 后空 = None；≤200 字符、无控制字符。
fn normalize_ref_field(value: Option<&str>, name: &str) -> Result<Option<String>, Resp> {
    let Some(text) = value.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    if text.chars().count() > 200 {
        return Err(api_error(
            StatusCode::BAD_REQUEST,
            "invalid_request",
            format!("{name} is too long (max 200 characters)"),
        ));
    }
    if text.chars().any(char::is_control) {
        return Err(api_error(
            StatusCode::BAD_REQUEST,
            "invalid_request",
            format!("{name} contains control characters"),
        ));
    }
    Ok(Some(text.to_string()))
}

/// 解析 query 参数（percent-decode；`+` 按空格）。
fn query_param(query: &str, key: &str) -> Option<String> {
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (raw_key, raw_value) = pair.split_once('=').unwrap_or((pair, ""));
        let normalized_key = raw_key.replace('+', " ");
        let decoded_key = percent_encoding::percent_decode_str(&normalized_key).decode_utf8_lossy();
        if decoded_key == key {
            let normalized_value = raw_value.replace('+', " ");
            let decoded_value =
                percent_encoding::percent_decode_str(&normalized_value).decode_utf8_lossy();
            return Some(decoded_value.into_owned());
        }
    }
    None
}

fn protocol_guard(req: &Req) -> Option<Resp> {
    let value = req.headers().get(PROTOCOL_HEADER)?;
    if value.to_str().ok().map(str::trim) == Some(PROTOCOL_VERSION) {
        return None;
    }
    Some(api_error(
        StatusCode::BAD_REQUEST,
        "unsupported_protocol",
        format!("unsupported X-LW-Protocol; this station speaks version {PROTOCOL_VERSION}"),
    ))
}

fn bearer_token(req: &Req) -> Option<&str> {
    let header = req
        .headers()
        .get(AUTHORIZATION)
        .and_then(|v| v.to_str().ok())?;
    header
        .get(..7)
        .filter(|p| p.eq_ignore_ascii_case("Bearer "))
        .map(|_| header[7..].trim())
        .filter(|t| !t.is_empty())
}

fn unauthorized(message: impl Into<String>) -> Resp {
    let mut resp = api_error(StatusCode::UNAUTHORIZED, "unauthorized", message);
    resp.headers_mut().insert(
        WWW_AUTHENTICATE,
        HeaderValue::from_static("Bearer realm=\"Longwave Station\""),
    );
    resp
}

fn provider_not_found() -> Resp {
    api_error(
        StatusCode::NOT_FOUND,
        "provider_not_found",
        "no such provider",
    )
}

fn provider_error(err: crate::providers::ProviderError) -> Resp {
    let status = match err.code {
        "provider_not_found" => StatusCode::NOT_FOUND,
        "internal" => StatusCode::INTERNAL_SERVER_ERROR,
        _ => StatusCode::BAD_REQUEST,
    };
    api_error(status, err.code, err.message)
}

fn api_error(status: StatusCode, code: &'static str, message: impl Into<String>) -> Resp {
    json_response(
        status,
        &ErrorEnvelope {
            error: ErrorBody {
                code,
                message: message.into(),
            },
        },
    )
}

fn json_response<T: Serialize>(status: StatusCode, value: &T) -> Resp {
    let body = serde_json::to_vec(value).unwrap_or_else(|_| {
        br#"{"error":{"code":"internal","message":"serialize error"}}"#.to_vec()
    });
    Response::builder()
        .status(status)
        .header(CONTENT_TYPE, "application/json; charset=utf-8")
        .header(CACHE_CONTROL, "no-store")
        .body(Body::from(body))
        .expect("valid response")
}

async fn read_json<T: DeserializeOwned>(req: Req, limit: usize) -> Result<T, Resp> {
    let bytes = axum::body::to_bytes(req.into_body(), limit)
        .await
        .map_err(|_| {
            api_error(
                StatusCode::PAYLOAD_TOO_LARGE,
                "body_too_large",
                format!("request body exceeds {limit} bytes"),
            )
        })?;
    serde_json::from_slice(&bytes).map_err(|e| {
        api_error(
            StatusCode::BAD_REQUEST,
            "invalid_json",
            format!("invalid JSON body: {e}"),
        )
    })
}

fn random_id(prefix: &str) -> String {
    let mut raw = [0u8; 8];
    if getrandom::fill(&mut raw).is_err() {
        return format!("{prefix}{:016x}", crate::users::now_ms() as u64);
    }
    format!("{prefix}{}", hex::encode(raw))
}

fn truncate(text: &str, max_chars: usize) -> String {
    let mut out: String = text.chars().take(max_chars).collect();
    if text.chars().count() > max_chars {
        out.push('…');
    }
    out
}
