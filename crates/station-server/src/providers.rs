//! AI provider 存储（S3，D3/D5）：按账号隔离的 provider 元数据 + 独立 key 文件。
//!
//! 落盘布局（`station.json` 的 `providersFile` / `providerSecretsFile`）：
//!
//! ```json
//! // providers.json —— 可安全备份/审计，不含任何 key
//! { "version": 1, "providers": [
//!   { "id": "prov_0123456789abcdef", "user": "rikka", "name": "OpenAI",
//!     "kind": "openai", "baseUrl": "https://api.openai.com/v1",
//!     "chatCompletionsPath": "/chat/completions", "includeHistoryReasoning": true,
//!     "customHeaders": [], "models": [], "createdAt": 0, "updatedAt": 0 }
//! ] }
//!
//! // provider-secrets.json —— Unix 0600，只有 key
//! { "version": 1, "keys": { "prov_0123456789abcdef": "sk-..." } }
//! ```
//!
//! 决策：key 与元数据分文件，保证 `GET /v1/providers` 天然无 key、备份元数据不泄漏凭据。
//! `kind` 是 wire 方言：`openai` = chat；`tavily` / `brave` / `serpapi` = search。
//! `anthropic` / `google` 为后续 chat 方言保留，当前拒绝。

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::{Mutex, RwLock};

use serde::{Deserialize, Serialize};

use crate::users::{atomic_write, atomic_write_private, now_ms, read_json_text};

pub const MAX_PROVIDERS_PER_USER: usize = 64;
pub const MAX_MODELS_PER_PROVIDER: usize = 128;
pub const MAX_HEADERS_PER_PROVIDER: usize = 32;
const MAX_NAME_LEN: usize = 100;
const MAX_MODEL_ID_LEN: usize = 200;
const MAX_KEY_LEN: usize = 16 * 1024;

pub const CHAT_KIND: &str = "openai";

/// `/v1/providers` 与 `providers.json` 的 provider 字段。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ProviderEntry {
    pub id: String,
    pub user: String,
    pub name: String,
    pub kind: String,
    pub base_url: String,
    pub chat_completions_path: String,
    pub include_history_reasoning: bool,
    pub custom_headers: Vec<HeaderSpec>,
    pub models: Vec<ModelSpec>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct HeaderSpec {
    pub name: String,
    pub value: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ModelSpec {
    pub id: String,
    pub model_id: String,
    pub display_name: String,
    pub input_modalities: Vec<String>,
    pub output_modalities: Vec<String>,
    pub abilities: Vec<String>,
    #[serde(default)]
    pub tools: Vec<String>,
}

/// POST/PUT `/v1/providers` 的请求体。字段缺省语义见各字段注释。
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ProviderInput {
    /// POST 必填；PUT 缺省 = 保持原值
    pub name: Option<String>,
    /// POST 必填；PUT 缺省 = 保持原值
    pub kind: Option<String>,
    /// 缺省 = 按 kind 的内置默认值；空串 = 用默认值
    pub base_url: Option<String>,
    /// 缺省/null = 保持旧 key；空串 = 清除 key；非空 = 替换
    pub api_key: Option<String>,
    /// 仅 openai 有效；缺省 = `/chat/completions`
    pub chat_completions_path: Option<String>,
    /// 缺省 = true
    pub include_history_reasoning: Option<bool>,
    /// 缺省 = 保持旧值；`[]` = 清空
    pub custom_headers: Option<Vec<HeaderSpec>>,
    /// 缺省 = 保持旧值；`[]` = 清空
    pub models: Option<Vec<ModelInput>>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ModelInput {
    /// 缺省 = 服务端生成 `model_<hex>`
    pub id: Option<String>,
    /// 上游 model id（如 `gpt-4o`），必填
    pub model_id: String,
    /// 缺省 = modelId
    pub display_name: Option<String>,
    pub input_modalities: Option<Vec<String>>,
    pub output_modalities: Option<Vec<String>>,
    pub abilities: Option<Vec<String>>,
    pub tools: Option<Vec<String>>,
}

/// 输入校验错误；`code` 直接进 `/v1` 错误体。
#[derive(Debug, Clone)]
pub struct ProviderError {
    pub code: &'static str,
    pub message: String,
}

impl ProviderError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

#[derive(Debug)]
enum KeyAction {
    Keep,
    Set(String),
    Clear,
}

struct Normalized {
    name: String,
    kind: String,
    base_url: String,
    chat_completions_path: String,
    include_history_reasoning: bool,
    custom_headers: Vec<HeaderSpec>,
    models: Vec<ModelSpec>,
    key: KeyAction,
}

#[derive(Serialize, Deserialize)]
struct ProvidersFile {
    #[serde(default = "one")]
    version: u32,
    #[serde(default)]
    providers: Vec<ProviderEntry>,
}

#[derive(Serialize, Deserialize)]
struct SecretsFile {
    #[serde(default = "one")]
    version: u32,
    #[serde(default)]
    keys: BTreeMap<String, String>,
}

fn one() -> u32 {
    1
}

pub struct ProviderStore {
    providers_file: PathBuf,
    secrets_file: PathBuf,
    /// 串行化写操作（读-改-写整个 map），避免并发请求互相覆盖。
    write_lock: Mutex<()>,
    providers: RwLock<BTreeMap<String, ProviderEntry>>,
    secrets: RwLock<BTreeMap<String, String>>,
}

impl ProviderStore {
    pub fn load(
        providers_file: impl AsRef<Path>,
        secrets_file: impl AsRef<Path>,
    ) -> anyhow::Result<Self> {
        let providers_file = providers_file.as_ref().to_path_buf();
        let secrets_file = secrets_file.as_ref().to_path_buf();

        let mut providers = BTreeMap::new();
        if providers_file.is_file() {
            let text = read_json_text(&providers_file)?;
            if !text.trim().is_empty() {
                let data: ProvidersFile = serde_json::from_str(&text).map_err(|e| {
                    anyhow::anyhow!(
                        "providers.json at {} is corrupted: {e}",
                        providers_file.display()
                    )
                })?;
                for entry in data.providers {
                    providers.insert(entry.id.clone(), entry);
                }
            }
        }

        let mut secrets = BTreeMap::new();
        if secrets_file.is_file() {
            let text = read_json_text(&secrets_file)?;
            if !text.trim().is_empty() {
                let data: SecretsFile = serde_json::from_str(&text).map_err(|e| {
                    anyhow::anyhow!(
                        "provider-secrets.json at {} is corrupted: {e}",
                        secrets_file.display()
                    )
                })?;
                secrets = data.keys;
            }
        }

        Ok(Self {
            providers_file,
            secrets_file,
            write_lock: Mutex::new(()),
            providers: RwLock::new(providers),
            secrets: RwLock::new(secrets),
        })
    }

    pub fn providers_path(&self) -> &Path {
        &self.providers_file
    }

    pub fn secrets_path(&self) -> &Path {
        &self.secrets_file
    }

    pub fn list_for(&self, user: &str) -> Vec<ProviderEntry> {
        let mut out: Vec<_> = self
            .providers
            .read()
            .unwrap()
            .values()
            .filter(|p| p.user == user)
            .cloned()
            .collect();
        out.sort_by_key(|p| (p.created_at, p.id.clone()));
        out
    }

    pub fn get_for(&self, user: &str, id: &str) -> Option<ProviderEntry> {
        self.providers
            .read()
            .unwrap()
            .get(id)
            .filter(|p| p.user == user)
            .cloned()
    }

    pub fn secret(&self, id: &str) -> Option<String> {
        self.secrets.read().unwrap().get(id).cloned()
    }

    pub fn has_key(&self, id: &str) -> bool {
        self.secrets
            .read()
            .unwrap()
            .get(id)
            .is_some_and(|k| !k.is_empty())
    }

    pub fn count_for(&self, user: &str) -> usize {
        self.providers
            .read()
            .unwrap()
            .values()
            .filter(|p| p.user == user)
            .count()
    }

    pub fn create(
        &self,
        user: &str,
        input: &ProviderInput,
    ) -> Result<ProviderEntry, ProviderError> {
        let _guard = self.write_lock.lock().unwrap();
        let normalized = normalize(None, input)?;

        let mut providers = self.providers.read().unwrap().clone();
        let mut secrets = self.secrets.read().unwrap().clone();

        if providers.values().filter(|p| p.user == user).count() >= MAX_PROVIDERS_PER_USER {
            return Err(ProviderError::new(
                "provider_limit_reached",
                format!("at most {MAX_PROVIDERS_PER_USER} providers per account"),
            ));
        }

        let id = new_id("prov_", |candidate| providers.contains_key(candidate));
        let now = now_ms();
        let entry = ProviderEntry {
            id: id.clone(),
            user: user.to_string(),
            name: normalized.name,
            kind: normalized.kind,
            base_url: normalized.base_url,
            chat_completions_path: normalized.chat_completions_path,
            include_history_reasoning: normalized.include_history_reasoning,
            custom_headers: normalized.custom_headers,
            models: normalized.models,
            created_at: now,
            updated_at: now,
        };
        if let KeyAction::Set(key) = normalized.key {
            secrets.insert(id, key);
        }
        providers.insert(entry.id.clone(), entry.clone());

        self.persist(&providers, &secrets)
            .map_err(|e| ProviderError::new("internal", e.to_string()))?;
        *self.providers.write().unwrap() = providers;
        *self.secrets.write().unwrap() = secrets;
        Ok(entry)
    }

    pub fn update(
        &self,
        user: &str,
        id: &str,
        input: &ProviderInput,
    ) -> Result<ProviderEntry, ProviderError> {
        let _guard = self.write_lock.lock().unwrap();
        let existing = self
            .providers
            .read()
            .unwrap()
            .get(id)
            .filter(|p| p.user == user)
            .cloned()
            .ok_or_else(|| ProviderError::new("provider_not_found", "no such provider"))?;

        let normalized = normalize(Some(&existing), input)?;
        let mut providers = self.providers.read().unwrap().clone();
        let mut secrets = self.secrets.read().unwrap().clone();

        let entry = ProviderEntry {
            id: existing.id.clone(),
            user: existing.user.clone(),
            name: normalized.name,
            kind: normalized.kind,
            base_url: normalized.base_url,
            chat_completions_path: normalized.chat_completions_path,
            include_history_reasoning: normalized.include_history_reasoning,
            custom_headers: normalized.custom_headers,
            models: normalized.models,
            created_at: existing.created_at,
            updated_at: now_ms(),
        };
        match normalized.key {
            KeyAction::Keep => {}
            KeyAction::Set(key) => {
                secrets.insert(id.to_string(), key);
            }
            KeyAction::Clear => {
                secrets.remove(id);
            }
        }
        providers.insert(id.to_string(), entry.clone());

        self.persist(&providers, &secrets)
            .map_err(|e| ProviderError::new("internal", e.to_string()))?;
        *self.providers.write().unwrap() = providers;
        *self.secrets.write().unwrap() = secrets;
        Ok(entry)
    }

    pub fn delete(&self, user: &str, id: &str) -> Result<bool, ProviderError> {
        let _guard = self.write_lock.lock().unwrap();
        let mut providers = self.providers.read().unwrap().clone();
        let Some(existing) = providers.get(id) else {
            return Ok(false);
        };
        if existing.user != user {
            return Ok(false);
        }
        providers.remove(id);
        let mut secrets = self.secrets.read().unwrap().clone();
        secrets.remove(id);

        self.persist(&providers, &secrets)
            .map_err(|e| ProviderError::new("internal", e.to_string()))?;
        *self.providers.write().unwrap() = providers;
        *self.secrets.write().unwrap() = secrets;
        Ok(true)
    }

    fn persist(
        &self,
        providers: &BTreeMap<String, ProviderEntry>,
        secrets: &BTreeMap<String, String>,
    ) -> anyhow::Result<()> {
        let providers_json = serde_json::to_string_pretty(&ProvidersFile {
            version: 1,
            providers: providers.values().cloned().collect(),
        })?;
        let secrets_json = serde_json::to_string_pretty(&SecretsFile {
            version: 1,
            keys: secrets.clone(),
        })?;
        // 先写 key 文件：即使随后元数据写失败，最多留下一个孤儿 key，不会丢凭据。
        atomic_write_private(&self.secrets_file, secrets_json.as_bytes())?;
        atomic_write(&self.providers_file, providers_json.as_bytes())?;
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// 校验 / 归一化
// ---------------------------------------------------------------------------

pub fn is_chat_kind(kind: &str) -> bool {
    kind == CHAT_KIND
}

pub fn is_search_kind(kind: &str) -> bool {
    matches!(kind, "tavily" | "brave" | "serpapi")
}

pub fn capabilities(kind: &str) -> &'static [&'static str] {
    if is_chat_kind(kind) {
        &["chat"]
    } else if is_search_kind(kind) {
        &["search"]
    } else {
        &[]
    }
}

fn validate_kind(raw: &str) -> Result<String, ProviderError> {
    let kind = raw.trim().to_ascii_lowercase();
    if is_chat_kind(&kind) || is_search_kind(&kind) {
        return Ok(kind);
    }
    let message = if matches!(kind.as_str(), "anthropic" | "google") {
        format!(
            "provider kind '{kind}' is reserved but not implemented yet; supported: openai (chat), tavily/brave/serpapi (search)"
        )
    } else {
        format!(
            "unsupported provider kind '{kind}'; supported: openai (chat), tavily/brave/serpapi (search)"
        )
    };
    Err(ProviderError::new("unsupported_provider_kind", message))
}

fn default_base_url(kind: &str) -> Option<&'static str> {
    match kind {
        "openai" => Some("https://api.openai.com/v1"),
        "tavily" => Some("https://api.tavily.com"),
        "brave" => Some("https://api.search.brave.com"),
        "serpapi" => Some("https://serpapi.com"),
        _ => None,
    }
}

fn validate_base_url(kind: &str, raw: Option<String>) -> Result<String, ProviderError> {
    let raw = raw.unwrap_or_default();
    let trimmed = raw.trim().trim_end_matches('/');
    let url = if trimmed.is_empty() {
        default_base_url(kind)
            .ok_or_else(|| ProviderError::new("invalid_provider", "baseUrl is required"))?
            .to_string()
    } else {
        trimmed.to_string()
    };
    let parsed = reqwest::Url::parse(&url).map_err(|e| {
        ProviderError::new(
            "invalid_provider",
            format!("baseUrl is not a valid URL: {e}"),
        )
    })?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(ProviderError::new(
            "invalid_provider",
            "baseUrl must use http or https",
        ));
    }
    if parsed.host_str().is_none_or(str::is_empty) {
        return Err(ProviderError::new(
            "invalid_provider",
            "baseUrl must contain a host",
        ));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(ProviderError::new(
            "invalid_provider",
            "baseUrl must not contain credentials",
        ));
    }
    Ok(url)
}

fn validate_chat_path(kind: &str, raw: Option<String>) -> Result<String, ProviderError> {
    if !is_chat_kind(kind) {
        return Ok(String::new());
    }
    let path = raw.unwrap_or_default();
    let path = path.trim();
    let path = if path.is_empty() {
        "/chat/completions".to_string()
    } else {
        path.to_string()
    };
    if path.contains("..") || path.contains('\0') {
        return Err(ProviderError::new(
            "invalid_provider",
            "chatCompletionsPath must not contain '..'",
        ));
    }
    Ok(path)
}

fn validate_name(
    raw: Option<String>,
    existing: Option<&ProviderEntry>,
) -> Result<String, ProviderError> {
    let name = raw
        .or_else(|| existing.map(|e| e.name.clone()))
        .unwrap_or_default();
    let name = name.trim();
    if name.is_empty() {
        return Err(ProviderError::new("invalid_provider", "name is required"));
    }
    if name.chars().count() > MAX_NAME_LEN {
        return Err(ProviderError::new(
            "invalid_provider",
            format!("name must be at most {MAX_NAME_LEN} characters"),
        ));
    }
    Ok(name.to_string())
}

fn validate_key(raw: String) -> Result<String, ProviderError> {
    let key = raw.trim();
    if key.is_empty() {
        return Ok(String::new());
    }
    if key.len() > MAX_KEY_LEN {
        return Err(ProviderError::new("invalid_provider", "apiKey is too long"));
    }
    if key.contains('\0') {
        return Err(ProviderError::new(
            "invalid_provider",
            "apiKey must not contain NUL",
        ));
    }
    Ok(key.to_string())
}

fn normalize_headers(
    raw: Option<Vec<HeaderSpec>>,
    existing: Option<&ProviderEntry>,
) -> Result<Vec<HeaderSpec>, ProviderError> {
    let headers = match raw {
        Some(h) => h,
        None => existing
            .map(|e| e.custom_headers.clone())
            .unwrap_or_default(),
    };
    if headers.len() > MAX_HEADERS_PER_PROVIDER {
        return Err(ProviderError::new(
            "invalid_provider",
            format!("at most {MAX_HEADERS_PER_PROVIDER} custom headers"),
        ));
    }
    let mut out = Vec::with_capacity(headers.len());
    for header in headers {
        let name = header.name.trim();
        let value = header.value.trim();
        validate_header(name, value)?;
        out.push(HeaderSpec {
            name: name.to_string(),
            value: value.to_string(),
        });
    }
    Ok(out)
}

/// 校验请求/提供商自定义 header。lw-ai 直接把这些值交给 reqwest，
/// 非法 header 会 panic，必须在进 provider 前挡住。
pub fn validate_header(name: &str, value: &str) -> Result<(), ProviderError> {
    let name = name.trim();
    let value = value.trim();
    if name.is_empty() {
        return Err(ProviderError::new(
            "invalid_provider",
            "custom header name must not be blank",
        ));
    }
    let lower = name.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "host" | "content-length" | "transfer-encoding" | "connection"
    ) {
        return Err(ProviderError::new(
            "invalid_provider",
            format!("custom header '{name}' is not allowed"),
        ));
    }
    reqwest::header::HeaderName::from_str(name).map_err(|_| {
        ProviderError::new(
            "invalid_provider",
            format!("invalid custom header name '{name}'"),
        )
    })?;
    reqwest::header::HeaderValue::from_str(value).map_err(|_| {
        ProviderError::new(
            "invalid_provider",
            format!("invalid custom header value for '{name}'"),
        )
    })?;
    Ok(())
}

fn normalize_modalities(
    raw: Option<Vec<String>>,
    default: &[&str],
) -> Result<Vec<String>, ProviderError> {
    let values = raw.unwrap_or_else(|| default.iter().map(|s| s.to_string()).collect());
    let mut out = Vec::new();
    for value in values {
        let value = value.trim().to_ascii_uppercase();
        if value.is_empty() {
            continue;
        }
        if !matches!(value.as_str(), "TEXT" | "IMAGE") {
            return Err(ProviderError::new(
                "invalid_provider",
                format!("unsupported modality '{value}' (allowed: TEXT, IMAGE)"),
            ));
        }
        if !out.contains(&value) {
            out.push(value);
        }
    }
    if out.is_empty() {
        return Err(ProviderError::new(
            "invalid_provider",
            "modality list must not be empty",
        ));
    }
    Ok(out)
}

fn normalize_abilities(raw: Option<Vec<String>>) -> Result<Vec<String>, ProviderError> {
    let mut out = Vec::new();
    for value in raw.unwrap_or_default() {
        let value = value.trim().to_ascii_uppercase();
        if value.is_empty() {
            continue;
        }
        if !matches!(value.as_str(), "TOOL" | "REASONING") {
            return Err(ProviderError::new(
                "invalid_provider",
                format!("unsupported ability '{value}' (allowed: TOOL, REASONING)"),
            ));
        }
        if !out.contains(&value) {
            out.push(value);
        }
    }
    Ok(out)
}

fn normalize_models(
    kind: &str,
    raw: Option<Vec<ModelInput>>,
    existing: Option<&ProviderEntry>,
) -> Result<Vec<ModelSpec>, ProviderError> {
    // 搜索 provider 不使用模型列表。
    if !is_chat_kind(kind) {
        return Ok(Vec::new());
    }
    let inputs = match raw {
        Some(m) => m,
        None => {
            return Ok(existing.map(|e| e.models.clone()).unwrap_or_default());
        }
    };
    if inputs.len() > MAX_MODELS_PER_PROVIDER {
        return Err(ProviderError::new(
            "invalid_provider",
            format!("at most {MAX_MODELS_PER_PROVIDER} models per provider"),
        ));
    }
    let mut out = Vec::with_capacity(inputs.len());
    let mut ids = BTreeSet::new();
    for input in inputs {
        let model_id = input.model_id.trim();
        if model_id.is_empty() {
            return Err(ProviderError::new(
                "invalid_provider",
                "modelId is required for every model",
            ));
        }
        if model_id.chars().count() > MAX_MODEL_ID_LEN {
            return Err(ProviderError::new(
                "invalid_provider",
                format!("modelId must be at most {MAX_MODEL_ID_LEN} characters"),
            ));
        }
        let id = match input.id {
            Some(id) => {
                let id = id.trim().to_string();
                if id.is_empty() {
                    new_id("model_", |candidate| ids.contains(candidate))
                } else {
                    id
                }
            }
            None => new_id("model_", |candidate| ids.contains(candidate)),
        };
        if !ids.insert(id.clone()) {
            return Err(ProviderError::new(
                "invalid_provider",
                format!("duplicate model id '{id}'"),
            ));
        }
        let display_name = input
            .display_name
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| model_id.to_string());
        out.push(ModelSpec {
            id,
            model_id: model_id.to_string(),
            display_name,
            input_modalities: normalize_modalities(input.input_modalities, &["TEXT"])?,
            output_modalities: normalize_modalities(input.output_modalities, &["TEXT"])?,
            abilities: normalize_abilities(input.abilities)?,
            tools: input
                .tools
                .unwrap_or_default()
                .into_iter()
                .map(|t| t.trim().to_string())
                .filter(|t| !t.is_empty())
                .take(32)
                .collect(),
        });
    }
    Ok(out)
}

fn normalize(
    existing: Option<&ProviderEntry>,
    input: &ProviderInput,
) -> Result<Normalized, ProviderError> {
    let name = validate_name(input.name.clone(), existing)?;
    let kind = match input.kind.clone() {
        Some(k) => validate_kind(&k)?,
        None => existing
            .map(|e| e.kind.clone())
            .ok_or_else(|| ProviderError::new("invalid_provider", "kind is required"))?,
    };
    let base_url = validate_base_url(&kind, input.base_url.clone())?;
    let chat_completions_path = validate_chat_path(&kind, input.chat_completions_path.clone())?;
    let include_history_reasoning = input
        .include_history_reasoning
        .or_else(|| existing.map(|e| e.include_history_reasoning))
        .unwrap_or(true);
    let custom_headers = normalize_headers(input.custom_headers.clone(), existing)?;
    let models = normalize_models(&kind, input.models.clone(), existing)?;
    let key = match input.api_key.clone() {
        Some(raw) => {
            let key = validate_key(raw)?;
            if key.is_empty() {
                KeyAction::Clear
            } else {
                KeyAction::Set(key)
            }
        }
        None => KeyAction::Keep,
    };
    Ok(Normalized {
        name,
        kind,
        base_url,
        chat_completions_path,
        include_history_reasoning,
        custom_headers,
        models,
        key,
    })
}

/// `prefix` + 16 hex；碰撞时重试（实际不会发生）。
fn new_id(prefix: &str, taken: impl Fn(&str) -> bool) -> String {
    for _ in 0..8 {
        let mut raw = [0u8; 8];
        if getrandom::fill(&mut raw).is_err() {
            break;
        }
        let id = format!("{prefix}{}", hex::encode(raw));
        if !taken(&id) {
            return id;
        }
    }
    // 极端情况下用时间戳兜底，保证不 panic。
    format!("{prefix}{:016x}", now_ms() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> (tempfile::TempDir, ProviderStore) {
        let dir = tempfile::tempdir().unwrap();
        let store = ProviderStore::load(
            dir.path().join("providers.json"),
            dir.path().join("provider-secrets.json"),
        )
        .unwrap();
        (dir, store)
    }

    fn input(name: &str, key: &str) -> ProviderInput {
        ProviderInput {
            name: Some(name.into()),
            kind: Some("openai".into()),
            base_url: Some("https://api.example.com/v1".into()),
            api_key: Some(key.into()),
            models: Some(vec![ModelInput {
                model_id: "gpt-4o".into(),
                display_name: Some("GPT-4o".into()),
                abilities: Some(vec!["tool".into(), "reasoning".into()]),
                ..Default::default()
            }]),
            ..Default::default()
        }
    }

    #[test]
    fn create_update_delete_roundtrip() {
        let (_dir, s) = store();
        let p = s.create("alice", &input("OpenAI", "sk-a")).unwrap();
        assert!(p.id.starts_with("prov_"));
        assert_eq!(p.kind, "openai");
        assert_eq!(p.models[0].display_name, "GPT-4o");
        assert_eq!(p.models[0].abilities, vec!["TOOL", "REASONING"]);
        assert_eq!(s.secret(&p.id).as_deref(), Some("sk-a"));
        assert!(s.has_key(&p.id));

        // 只改名字：key 保留，models 保留
        let updated = s
            .update(
                "alice",
                &p.id,
                &ProviderInput {
                    name: Some("Renamed".into()),
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(updated.name, "Renamed");
        assert_eq!(s.secret(&p.id).as_deref(), Some("sk-a"));
        assert_eq!(updated.models.len(), 1);

        assert!(s.delete("alice", &p.id).unwrap());
        assert!(s.get_for("alice", &p.id).is_none());
        assert!(s.secret(&p.id).is_none());
    }

    #[test]
    fn per_user_isolation() {
        let (_dir, s) = store();
        let p = s.create("alice", &input("A", "sk-a")).unwrap();
        assert!(s.get_for("bob", &p.id).is_none());
        assert!(!s.delete("bob", &p.id).unwrap());
        assert_eq!(s.list_for("bob").len(), 0);
        // 不同账号可以有同名 provider
        let b = s.create("bob", &input("A", "sk-b")).unwrap();
        assert_ne!(p.id, b.id);
        assert_eq!(s.count_for("alice"), 1);
        assert_eq!(s.count_for("bob"), 1);
    }

    #[test]
    fn key_is_not_in_metadata_file() {
        let (dir, s) = store();
        s.create("alice", &input("A", "sk-super-secret")).unwrap();
        let meta = std::fs::read_to_string(dir.path().join("providers.json")).unwrap();
        assert!(!meta.contains("sk-super-secret"));
        let secrets = std::fs::read_to_string(dir.path().join("provider-secrets.json")).unwrap();
        assert!(secrets.contains("sk-super-secret"));
    }

    #[test]
    fn empty_key_clears_and_absent_key_keeps() {
        let (_dir, s) = store();
        let p = s.create("alice", &input("A", "sk-a")).unwrap();
        s.update(
            "alice",
            &p.id,
            &ProviderInput {
                api_key: None,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(s.secret(&p.id).as_deref(), Some("sk-a"));
        s.update(
            "alice",
            &p.id,
            &ProviderInput {
                api_key: Some(String::new()),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(s.secret(&p.id).is_none());
    }

    #[test]
    fn validation_rejects_bad_kind_url_and_duplicates() {
        let (_dir, s) = store();
        let mut bad_kind = input("A", "k");
        bad_kind.kind = Some("anthropic".into());
        assert_eq!(
            s.create("alice", &bad_kind).unwrap_err().code,
            "unsupported_provider_kind"
        );

        let mut bad_url = input("A", "k");
        bad_url.base_url = Some("ftp://example.com".into());
        assert_eq!(
            s.create("alice", &bad_url).unwrap_err().code,
            "invalid_provider"
        );

        let mut dup = input("A", "k");
        dup.models = Some(vec![
            ModelInput {
                id: Some("m1".into()),
                model_id: "a".into(),
                ..Default::default()
            },
            ModelInput {
                id: Some("m1".into()),
                model_id: "b".into(),
                ..Default::default()
            },
        ]);
        assert_eq!(
            s.create("alice", &dup).unwrap_err().code,
            "invalid_provider"
        );
    }

    #[test]
    fn reload_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let meta = dir.path().join("providers.json");
        let secrets = dir.path().join("provider-secrets.json");
        let s = ProviderStore::load(&meta, &secrets).unwrap();
        let p = s.create("alice", &input("A", "sk-a")).unwrap();

        let reloaded = ProviderStore::load(&meta, &secrets).unwrap();
        assert_eq!(reloaded.list_for("alice").len(), 1);
        assert_eq!(reloaded.secret(&p.id).as_deref(), Some("sk-a"));
    }

    #[cfg(unix)]
    #[test]
    fn secrets_file_is_0600() {
        use std::os::unix::fs::PermissionsExt as _;
        let (dir, s) = store();
        s.create("alice", &input("A", "sk-a")).unwrap();
        let mode = std::fs::metadata(dir.path().join("provider-secrets.json"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
    }

    #[test]
    fn corrupt_file_is_not_silently_cleared() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("providers.json");
        std::fs::write(&path, "{ not json").unwrap();
        assert!(ProviderStore::load(&path, dir.path().join("s.json")).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{ not json");
    }

    #[test]
    fn utf8_bom_is_tolerated() {
        let dir = tempfile::tempdir().unwrap();
        let meta = dir.path().join("providers.json");
        let secrets = dir.path().join("provider-secrets.json");
        std::fs::write(&meta, "\u{feff}{\"version\":1,\"providers\":[]}").unwrap();
        std::fs::write(&secrets, "\u{feff}{\"version\":1,\"keys\":{}}").unwrap();
        let store = ProviderStore::load(&meta, &secrets).unwrap();
        assert_eq!(store.list_for("alice").len(), 0);
    }
}
