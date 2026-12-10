//! 管理端 AI 引擎面（`/admin/api/ai/**`）。
//!
//! 终端里的「模型与服务」在电台管理端复刻为「AI 引擎」页：按账号管理
//! provider（元数据 + 独立 key 文件）、模型列表、默认模型与提示词。语音服务
//! 不在范围内。
//!
//! ```text
//! GET    /admin/api/ai/providers?user=              账号内 provider 列表（不含 key）
//! POST   /admin/api/ai/providers?user=              新增 provider
//! PUT    /admin/api/ai/providers/{id}?user=         修改 provider
//! DELETE /admin/api/ai/providers/{id}?user=         删除 provider
//! POST   /admin/api/ai/providers/{id}/fetch-models  拉取上游 /models（不落盘）
//! GET    /admin/api/ai/settings?user=               默认模型 / 提示词投影
//! PUT    /admin/api/ai/settings?user=               白名单字段 patch
//! ```
//!
//! 鉴权由 `AdminService` 完成（Basic 管理员或管理员签发的 Bearer token）；
//! 本模块只信任已经通过管理员校验的请求。provider 仍以 `/v1/providers` 为
//! 唯一真源，这里直接复用 `ProviderStore`，变更后刷新账号引擎投影。

use std::collections::BTreeSet;
use std::sync::Arc;

use axum::body::Body;
use axum::http::header::CONTENT_TYPE;
use axum::http::{Request, Response, StatusCode};
use percent_encoding::percent_decode_str;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};

use crate::engine::EngineHub;
use crate::providers::{
    HeaderSpec, ModelSpec, ProviderEntry, ProviderError, ProviderInput, ProviderStore, capabilities,
};
use crate::users::{UserStore, valid_username};

const MAX_JSON_BODY: usize = 1024 * 1024;
const MAX_FETCHED_MODELS: usize = 500;
const MODEL_FETCH_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(25);

type Req = Request<Body>;
type Resp = Response<Body>;

/// 管理端 AI 引擎服务。`engine` 为 `None` 时只读/写 provider 元数据，
/// settings 端点返回 503（测试或纯代理形态）。
pub struct AiAdminService {
    providers: Arc<ProviderStore>,
    users: Arc<UserStore>,
    engine: Option<Arc<EngineHub>>,
    http: reqwest::Client,
}

impl AiAdminService {
    pub fn new(
        providers: Arc<ProviderStore>,
        users: Arc<UserStore>,
        engine: Option<Arc<EngineHub>>,
    ) -> Self {
        let http = reqwest::Client::builder()
            .timeout(MODEL_FETCH_TIMEOUT)
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            providers,
            users,
            engine,
            http,
        }
    }

    pub async fn dispatch(&self, req: Req, rel: &str) -> Resp {
        let method = req.method().clone();
        match (method.as_str(), rel) {
            ("GET", "providers") => self.list_providers(req),
            ("POST", "providers") => self.create_provider(req).await,
            ("GET", "settings") => self.get_settings(req).await,
            ("PUT", "settings") => self.put_settings(req).await,
            _ => {
                if let Some(id) = rel
                    .strip_prefix("providers/")
                    .and_then(|rest| rest.strip_suffix("/fetch-models"))
                    .filter(|id| !id.is_empty() && !id.contains('/'))
                {
                    if method == axum::http::Method::POST {
                        return self.fetch_models(req, id).await;
                    }
                }
                if let Some(id) = rel
                    .strip_prefix("providers/")
                    .filter(|id| !id.is_empty() && !id.contains('/'))
                {
                    match method.as_str() {
                        "PUT" => return self.update_provider(req, id).await,
                        "DELETE" => return self.delete_provider(req, id).await,
                        _ => {}
                    }
                }
                message(
                    StatusCode::NOT_FOUND,
                    format!("unknown AI endpoint: {} {rel}", method),
                )
            }
        }
    }

    // -----------------------------------------------------------------------
    // providers
    // -----------------------------------------------------------------------

    fn list_providers(&self, req: Req) -> Resp {
        let user = match self.user_param(&req) {
            Ok(user) => user,
            Err(resp) => return resp,
        };
        let providers: Vec<ProviderView> = self
            .providers
            .list_for(&user)
            .into_iter()
            .map(|entry| self.view(entry))
            .collect();
        json(StatusCode::OK, &ProvidersDto { providers })
    }

    async fn create_provider(&self, req: Req) -> Resp {
        let user = match self.user_param(&req) {
            Ok(user) => user,
            Err(resp) => return resp,
        };
        let input: ProviderInput = match read_json(req).await {
            Ok(v) => v,
            Err(resp) => return resp,
        };
        match self.providers.create(&user, &input) {
            Ok(entry) => {
                self.sync_engine(&user).await;
                json(StatusCode::CREATED, &self.view(entry))
            }
            Err(err) => provider_error(err),
        }
    }

    async fn update_provider(&self, req: Req, id: &str) -> Resp {
        let user = match self.user_param(&req) {
            Ok(user) => user,
            Err(resp) => return resp,
        };
        let input: ProviderInput = match read_json(req).await {
            Ok(v) => v,
            Err(resp) => return resp,
        };
        match self.providers.update(&user, id, &input) {
            Ok(entry) => {
                self.sync_engine(&user).await;
                json(StatusCode::OK, &self.view(entry))
            }
            Err(err) => provider_error(err),
        }
    }

    async fn delete_provider(&self, req: Req, id: &str) -> Resp {
        let user = match self.user_param(&req) {
            Ok(user) => user,
            Err(resp) => return resp,
        };
        match self.providers.delete(&user, id) {
            Ok(true) => {
                self.sync_engine(&user).await;
                json(StatusCode::OK, &json!({ "ok": true }))
            }
            Ok(false) => message(StatusCode::NOT_FOUND, "no such provider"),
            Err(err) => provider_error(err),
        }
    }

    /// 拉取上游 `/models`（OpenAI 兼容）。只返回候选，由 UI 合并后随 provider
    /// 一起保存，避免管理端与 `/v1` 出现两份真源。
    async fn fetch_models(&self, req: Req, id: &str) -> Resp {
        let user = match self.user_param(&req) {
            Ok(user) => user,
            Err(resp) => return resp,
        };
        let Some(provider) = self.providers.get_for(&user, id) else {
            return message(StatusCode::NOT_FOUND, "no such provider");
        };
        let url = format!("{}/models", provider.base_url.trim_end_matches('/'));
        let key = self.providers.secret(&provider.id).unwrap_or_default();

        let mut request = self.http.get(&url);
        if !key.is_empty() {
            request = request.bearer_auth(&key);
        }
        for header in &provider.custom_headers {
            request = request.header(&header.name, &header.value);
        }

        let response = match request.send().await {
            Ok(response) => response,
            Err(err) => {
                return message(
                    StatusCode::BAD_GATEWAY,
                    format!("request to {url} failed: {err}"),
                );
            }
        };
        let status = response.status();
        let text = response.text().await.unwrap_or_default();
        if !status.is_success() {
            return message(
                StatusCode::BAD_GATEWAY,
                format!(
                    "upstream /models returned HTTP {}: {}",
                    status.as_u16(),
                    truncate(&text, 400)
                ),
            );
        }
        let value: Value = match serde_json::from_str(&text) {
            Ok(value) => value,
            Err(err) => {
                return message(
                    StatusCode::BAD_GATEWAY,
                    format!(
                        "upstream /models returned invalid JSON: {err}: {}",
                        truncate(&text, 200)
                    ),
                );
            }
        };

        let mut seen = BTreeSet::new();
        let mut models = Vec::new();
        let entries = value
            .get("data")
            .and_then(Value::as_array)
            .or_else(|| value.as_array());
        if let Some(entries) = entries {
            for entry in entries {
                let model_id = entry
                    .get("id")
                    .and_then(Value::as_str)
                    .or_else(|| entry.as_str())
                    .map(str::trim)
                    .filter(|id| !id.is_empty());
                let Some(model_id) = model_id else { continue };
                if !seen.insert(model_id.to_string()) {
                    continue;
                }
                models.push(ModelCandidate {
                    model_id: model_id.to_string(),
                    display_name: model_id.to_string(),
                });
                if models.len() >= MAX_FETCHED_MODELS {
                    break;
                }
            }
        }
        json(StatusCode::OK, &json!({ "models": models }))
    }

    // -----------------------------------------------------------------------
    // settings
    // -----------------------------------------------------------------------

    async fn get_settings(&self, req: Req) -> Resp {
        let user = match self.user_param(&req) {
            Ok(user) => user,
            Err(resp) => return resp,
        };
        self.settings_response(&user).await
    }

    async fn settings_response(&self, user: &str) -> Resp {
        let engine = match self.engine_for(user).await {
            Ok(engine) => engine,
            Err(resp) => return resp,
        };
        let snapshot = engine.settings.snapshot();
        let mut out = Map::new();
        for key in SETTINGS_KEYS {
            if let Some(value) = snapshot.get(*key) {
                out.insert((*key).to_string(), value.clone());
            }
        }
        json(StatusCode::OK, &Value::Object(out))
    }

    async fn put_settings(&self, req: Req) -> Resp {
        let user = match self.user_param(&req) {
            Ok(user) => user,
            Err(resp) => return resp,
        };
        let engine = match self.engine_for(&user).await {
            Ok(engine) => engine,
            Err(resp) => return resp,
        };
        let body: Map<String, Value> = match read_json(req).await {
            Ok(v) => v,
            Err(resp) => return resp,
        };
        let mut patch = Map::new();
        for (key, value) in body {
            if !SETTINGS_KEYS.contains(&key.as_str()) {
                return message(
                    StatusCode::BAD_REQUEST,
                    format!("setting '{key}' is not editable from the station"),
                );
            }
            if let Err(err) = validate_setting(&key, &value) {
                return message(StatusCode::BAD_REQUEST, err);
            }
            patch.insert(key, value);
        }
        if patch.is_empty() {
            return message(StatusCode::BAD_REQUEST, "empty settings patch");
        }
        if let Err(err) = engine.settings.patch(patch).await {
            let status = StatusCode::from_u16(err.status).unwrap_or(StatusCode::BAD_REQUEST);
            return message(status, err.message);
        }
        self.settings_response(&user).await
    }

    // -----------------------------------------------------------------------
    // helpers
    // -----------------------------------------------------------------------

    fn user_param(&self, req: &Req) -> Result<String, Resp> {
        let user = query_param(req.uri().query().unwrap_or(""), "user")
            .filter(|user| !user.trim().is_empty())
            .ok_or_else(|| message(StatusCode::BAD_REQUEST, "missing 'user' query parameter"))?;
        if !valid_username(&user) || self.users.get(&user).is_none() {
            return Err(message(StatusCode::NOT_FOUND, "no such user"));
        }
        Ok(user)
    }

    async fn engine_for(&self, user: &str) -> Result<Arc<crate::engine::UserEngine>, Resp> {
        let Some(hub) = self.engine.as_ref() else {
            return Err(message(
                StatusCode::SERVICE_UNAVAILABLE,
                "AI engine is disabled on this station",
            ));
        };
        hub.engine_for(user).await.map_err(|err| {
            tracing::error!("create engine for '{user}' failed: {err:#}");
            message(StatusCode::INTERNAL_SERVER_ERROR, "engine unavailable")
        })
    }

    async fn sync_engine(&self, user: &str) {
        if let Some(hub) = self.engine.as_ref() {
            if let Err(err) = hub.sync_providers(user).await {
                tracing::warn!("re-project providers for '{user}' failed: {err:#}");
            }
        }
    }

    fn view(&self, entry: ProviderEntry) -> ProviderView {
        let has_key = self.providers.has_key(&entry.id);
        ProviderView {
            id: entry.id,
            name: entry.name,
            kind: entry.kind.clone(),
            capabilities: capabilities(&entry.kind)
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
}

/// 管理端可编辑的 settings 白名单。providers / assistants 不在其中：
/// provider 真源是 `providers.json`，助手结构由终端维护。
const SETTINGS_KEYS: &[&str] = &[
    "chatModelId",
    "fastModelId",
    "memoryModelId",
    "imageGenerationModelId",
    "translateModeId",
    "ocrModelId",
    "fastModelReasoningLevel",
    "memoryModelReasoningLevel",
    "translateThinkingBudget",
    "enableAutoTitle",
    "enableSuggestion",
    "titlePrompt",
    "suggestionPrompt",
];

const REASONING_LEVELS: &[&str] = &["auto", "off", "low", "medium", "high", "xhigh", "max"];
const MAX_PROMPT_LEN: usize = 64 * 1024;

fn validate_setting(key: &str, value: &Value) -> Result<(), String> {
    match key {
        "chatModelId"
        | "fastModelId"
        | "memoryModelId"
        | "imageGenerationModelId"
        | "translateModeId"
        | "ocrModelId" => {
            if !value.is_null() && !value.is_string() {
                return Err(format!("{key} must be a string or null"));
            }
        }
        "fastModelReasoningLevel" | "memoryModelReasoningLevel" => {
            let Some(level) = value.as_str() else {
                return Err(format!("{key} must be a string"));
            };
            if !REASONING_LEVELS.contains(&level) {
                return Err(format!(
                    "{key} must be one of: {}",
                    REASONING_LEVELS.join(", ")
                ));
            }
        }
        "translateThinkingBudget" => {
            let Some(budget) = value.as_i64() else {
                return Err("translateThinkingBudget must be an integer".into());
            };
            if !(-1..=1_000_000).contains(&budget) {
                return Err("translateThinkingBudget must be in [-1, 1000000]".into());
            }
        }
        "enableAutoTitle" | "enableSuggestion" => {
            if !value.is_boolean() {
                return Err(format!("{key} must be a boolean"));
            }
        }
        "titlePrompt" | "suggestionPrompt" => {
            let Some(text) = value.as_str() else {
                return Err(format!("{key} must be a string"));
            };
            if text.len() > MAX_PROMPT_LEN {
                return Err(format!("{key} is too long (max {MAX_PROMPT_LEN} bytes)"));
            }
        }
        _ => return Err(format!("setting '{key}' is not editable")),
    }
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ProvidersDto {
    providers: Vec<ProviderView>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ProviderView {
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

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ModelCandidate {
    model_id: String,
    display_name: String,
}

fn provider_error(err: ProviderError) -> Resp {
    let status = match err.code {
        "provider_not_found" => StatusCode::NOT_FOUND,
        "internal" => StatusCode::INTERNAL_SERVER_ERROR,
        _ => StatusCode::BAD_REQUEST,
    };
    message(status, err.message)
}

fn query_param(query: &str, key: &str) -> Option<String> {
    query.split('&').find_map(|pair| {
        let (name, value) = pair.split_once('=')?;
        if name != key {
            return None;
        }
        let value = value.replace('+', " ");
        Some(percent_decode_str(&value).decode_utf8_lossy().into_owned())
    })
}

fn truncate(text: &str, max_chars: usize) -> String {
    let mut out: String = text.chars().take(max_chars).collect();
    if text.chars().count() > max_chars {
        out.push('…');
    }
    out
}

fn json<T: Serialize>(status: StatusCode, value: &T) -> Resp {
    let body =
        serde_json::to_vec(value).unwrap_or_else(|_| br#"{"message":"serialize error"}"#.to_vec());
    Response::builder()
        .status(status)
        .header(CONTENT_TYPE, "application/json; charset=utf-8")
        .header("cache-control", "no-store")
        .body(Body::from(body))
        .expect("valid response")
}

fn message(status: StatusCode, text: impl Into<String>) -> Resp {
    json(status, &json!({ "message": text.into() }))
}

async fn read_json<T: DeserializeOwned>(req: Req) -> Result<T, Resp> {
    let bytes = axum::body::to_bytes(req.into_body(), MAX_JSON_BODY)
        .await
        .map_err(|_| {
            message(
                StatusCode::PAYLOAD_TOO_LARGE,
                format!("request body exceeds {MAX_JSON_BODY} bytes"),
            )
        })?;
    serde_json::from_slice(&bytes)
        .map_err(|err| message(StatusCode::BAD_REQUEST, format!("invalid JSON body: {err}")))
}
