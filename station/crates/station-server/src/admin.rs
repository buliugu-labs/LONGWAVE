//! 管理面（S2）：REST API + 内嵌 WebUI。
//!
//! 语义对齐 Kotlin 参照实现 `AdminRoutes.kt`（tag `kotlin-reference-s1`），并补上 D9 的
//! 终端 Bearer token 签发/吊销：
//!
//! ```text
//! GET    /admin/                              WebUI（公开静态页，数据都在 API 侧）
//! GET    /admin/api/status                    服务器状态 + 接入地址
//! GET    /admin/api/config                    可编辑设置（不含敏感引导字段）
//! PUT    /admin/api/config                    改设置；root 即时切换并搬迁数据
//! GET    /admin/api/users                     用户列表（含用量）
//! POST   /admin/api/users                     {name,password,admin} 建号/重置
//! PUT    /admin/api/users/{name}/password     改密
//! DELETE /admin/api/users/{name}              删号（保留数据目录）
//! GET    /admin/api/tokens                    终端 token 列表（含明文，供复制到终端）
//! POST   /admin/api/tokens                    {user,label} 签发并返回明文
//! DELETE /admin/api/tokens/{id}               吊销
//! GET    /admin/api/logs?limit=               最近写操作日志
//! GET    /admin/api/files?path=               当前账号命名空间文件树
//! GET    /admin/api/files/download?path=      下载文件
//! GET    /admin/api/browse?path=              服务器磁盘目录浏览（选保存路径）
//! ```
//!
//! 鉴权：Basic（账号带 admin 标记）或管理员账号签发的 Bearer token。
//! 失败时故意不发 `WWW-Authenticate`：WebUI 用自带登录表单，避免浏览器再弹原生认证框。

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::extract::State;
use axum::http::header::{
    AUTHORIZATION, CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_TYPE, LOCATION,
};
use axum::http::{Method, Request, Response, StatusCode, Uri};
use base64::Engine as _;
use percent_encoding::percent_decode_str;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::json;
use tokio_util::io::ReaderStream;

use crate::AppState;
use crate::access_log::{LogEntry, SyncAccessLog};
use crate::admin_ai::AiAdminService;
use crate::config::{StationConfig, normalize_mount};
use crate::storage::StorageRoot;
use crate::tokens::TokenStore;
use crate::users::{UserStore, atomic_write, now_ms, read_json_text, valid_username};

const INDEX_HTML: &str = include_str!("webui/index.html");
/// WebUI 静态资源随二进制分发（含字体与 logo），无需额外文件。
/// 拉丁字母/数字用 Geist Mono，中文用 HarmonyOS Sans SC；三档字重各自独立，
/// 避免浏览器对单一字面做合成加粗。
const LOGO_PNG: &[u8] = include_bytes!("webui/assets/logo.png");
const HARMONYOS_SANS_SC_REGULAR: &[u8] =
    include_bytes!("webui/assets/harmonyos-sans-sc-regular.woff2");
const HARMONYOS_SANS_SC_MEDIUM: &[u8] =
    include_bytes!("webui/assets/harmonyos-sans-sc-medium.woff2");
const HARMONYOS_SANS_SC_BOLD: &[u8] = include_bytes!("webui/assets/harmonyos-sans-sc-bold.woff2");
const GEIST_MONO_LATIN: &[u8] = include_bytes!("webui/assets/geist-mono-latin.woff2");
const GEIST_MONO_LATIN_EXT: &[u8] = include_bytes!("webui/assets/geist-mono-latin-ext.woff2");
const USAGE_TTL: Duration = Duration::from_secs(15);
const MAX_JSON_BODY: usize = 1024 * 1024;

type Req = Request<Body>;
type Resp = Response<Body>;

pub struct AdminService {
    mount: String,
    config_path: PathBuf,
    /// 启动时的快照：判断哪些改动需要重启才生效。
    startup: StationConfig,
    /// 已落盘的当前设置（root 以 storage 为准）。
    current: RwLock<StationConfig>,
    users: Arc<UserStore>,
    tokens: Arc<TokenStore>,
    log: Arc<SyncAccessLog>,
    storage: Arc<StorageRoot>,
    /// 管理端 AI 引擎面；`None` = 纯存储/代理形态（测试或未启用）。
    ai: Option<AiAdminService>,
    started_at: i64,
    usage: Arc<Mutex<HashMap<PathBuf, UsageHit>>>,
}

struct UsageHit {
    at: Instant,
    objects: u64,
    bytes: u64,
}

struct AdminPrincipal {
    name: String,
}

// ---------------------------------------------------------------------------
// DTO（camelCase 与 Kotlin 参照/WebUI 对齐）
// ---------------------------------------------------------------------------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct StatusDto {
    version: String,
    started_at: i64,
    uptime_seconds: i64,
    host: String,
    port: u16,
    mount: String,
    root: String,
    per_user_isolation: bool,
    open_access: bool,
    user_count: usize,
    token_count: usize,
    total_bytes: u64,
    total_objects: u64,
    log_file: String,
    lan_urls: Vec<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ConfigDto {
    host: String,
    port: u16,
    root: String,
    mount: String,
    admin_mount: String,
    users_file: String,
    tokens_file: String,
    providers_file: String,
    provider_secrets_file: String,
    engine_dir: String,
    log_file: String,
    tls_cert_file: String,
    tls_key_file: String,
    tls_port: u16,
}

#[derive(serde::Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct ConfigPut {
    host: Option<String>,
    port: Option<u32>,
    root: Option<String>,
    mount: Option<String>,
    admin_mount: Option<String>,
    users_file: Option<String>,
    tokens_file: Option<String>,
    providers_file: Option<String>,
    provider_secrets_file: Option<String>,
    engine_dir: Option<String>,
    log_file: Option<String>,
    tls_cert_file: Option<String>,
    tls_key_file: Option<String>,
    tls_port: Option<u32>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ConfigResultDto {
    config: ConfigDto,
    config_path: String,
    restart_required: bool,
    root_changed: bool,
    old_root: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct UserDto {
    name: String,
    admin: bool,
    created_at: i64,
    objects: u64,
    bytes: u64,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct UserUpsert {
    name: String,
    password: String,
    #[serde(default)]
    admin: bool,
}

/// 首次启动注册：只接受用户名与密码，创建的管理员标记固定为 true。
#[derive(serde::Deserialize)]
struct SetupRequest {
    name: String,
    password: String,
}

#[derive(serde::Deserialize)]
struct PasswordRequest {
    password: String,
}

#[derive(Serialize)]
struct MessageDto {
    message: String,
}

#[derive(Serialize)]
struct LogsDto {
    entries: Vec<LogEntry>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FilesBrowseDto {
    path: String,
    parent: Option<String>,
    entries: Vec<FileEntryDto>,
    truncated: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FileEntryDto {
    name: String,
    path: String,
    dir: bool,
    size: u64,
    mtime: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DirBrowseDto {
    path: Option<String>,
    parent: Option<String>,
    entries: Vec<DirEntryDto>,
    truncated: bool,
}

#[derive(Serialize)]
struct DirEntryDto {
    name: String,
    path: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct TokenDto {
    id: String,
    user: String,
    label: String,
    /// 明文 token；旧版 hash-only 记录为空串。
    token: String,
    created_at: i64,
    last_used_at: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct TokenIssuedDto {
    id: String,
    user: String,
    label: String,
    created_at: i64,
    /// 明文 token；与 GET /tokens 返回的字段一致，便于终端账号页复制。
    token: String,
}

#[derive(serde::Deserialize)]
struct TokenIssue {
    user: String,
    #[serde(default)]
    label: String,
}

// ---------------------------------------------------------------------------
// 构造 / 路由入口
// ---------------------------------------------------------------------------

impl AdminService {
    pub fn new(
        config_path: impl Into<PathBuf>,
        cfg: &StationConfig,
        users: Arc<UserStore>,
        tokens: Arc<TokenStore>,
        log: Arc<SyncAccessLog>,
        storage: Arc<StorageRoot>,
    ) -> Self {
        let mut cfg = cfg.clone();
        cfg.mount = normalize_mount(&cfg.mount);
        cfg.admin_mount = normalize_mount(&cfg.admin_mount);
        Self {
            mount: cfg.admin_mount.clone(),
            config_path: config_path.into(),
            startup: cfg.clone(),
            current: RwLock::new(cfg),
            users,
            tokens,
            log,
            storage,
            ai: None,
            started_at: now_ms(),
            usage: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// 挂上管理端 AI 引擎面（provider 管理 / 默认模型 / 提示词）。
    pub fn with_ai(mut self, ai: Arc<crate::ai::V1Service>) -> Self {
        self.ai = Some(AiAdminService::new(
            ai.providers().clone(),
            self.users.clone(),
            ai.engine().cloned(),
        ));
        self
    }

    pub fn mount(&self) -> &str {
        &self.mount
    }

    /// `/admin` → `/admin/`（WebUI 的相对路径以挂载点为准）。
    pub async fn redirect(State(state): State<AppState>) -> Resp {
        let mount = state
            .admin
            .as_ref()
            .map(|a| a.mount.clone())
            .unwrap_or_else(|| "/admin".into());
        Response::builder()
            .status(StatusCode::FOUND)
            .header(LOCATION, format!("{mount}/"))
            .body(Body::empty())
            .expect("valid response")
    }

    pub async fn dispatch(&self, req: Req) -> Resp {
        let method = req.method().clone();
        let Some(rel) = self.relative_path(req.uri().path()) else {
            return message(StatusCode::FORBIDDEN, "path escapes admin mount");
        };

        if method == Method::GET && rel.is_empty() {
            return index_html();
        }
        // 品牌资源不需要鉴权：登录页也要显示 logo，字体在登录成功前就会被加载。
        if method == Method::GET {
            match rel.as_str() {
                "assets/logo.png" => return asset("image/png", LOGO_PNG),
                "assets/harmonyos-sans-sc-regular.woff2" => {
                    return asset("font/woff2", HARMONYOS_SANS_SC_REGULAR);
                }
                "assets/harmonyos-sans-sc-medium.woff2" => {
                    return asset("font/woff2", HARMONYOS_SANS_SC_MEDIUM);
                }
                "assets/harmonyos-sans-sc-bold.woff2" => {
                    return asset("font/woff2", HARMONYOS_SANS_SC_BOLD);
                }
                "assets/geist-mono-latin.woff2" => return asset("font/woff2", GEIST_MONO_LATIN),
                "assets/geist-mono-latin-ext.woff2" => {
                    return asset("font/woff2", GEIST_MONO_LATIN_EXT);
                }
                _ => {}
            }
        }
        if !rel.starts_with("api/") {
            return message(StatusCode::NOT_FOUND, "not found");
        }

        // 首次启动注册：仅在还没有任何用户时可用；成功创建第一个管理员后永久关闭。
        // 放在 require_admin 之前，便于并发初始化时明确返回 409（而不是 401）。
        if method == Method::POST && rel == "api/setup" {
            let body: SetupRequest = match read_json(req).await {
                Ok(v) => v,
                Err(resp) => return resp,
            };
            return self.setup(body);
        }

        let caller = match self.require_admin(&req) {
            Ok(c) => c,
            Err(resp) => return resp,
        };

        if let Some(rel) = rel.strip_prefix("api/ai/") {
            let Some(ai) = self.ai.as_ref() else {
                return message(StatusCode::NOT_FOUND, "AI engine is disabled");
            };
            return ai.dispatch(req, rel).await;
        }

        if method == Method::GET {
            match rel.as_str() {
                "api/status" => return self.status().await,
                "api/config" => return self.get_config(),
                "api/users" => return self.list_users().await,
                "api/tokens" => return self.list_tokens(),
                "api/logs" => return self.logs(&req),
                "api/files" => return self.list_files(&req, &caller),
                "api/files/download" => return self.download(&req, &caller),
                "api/browse" => return self.browse(&req),
                _ => {}
            }
        } else if method == Method::POST {
            match rel.as_str() {
                "api/users" => {
                    let body: UserUpsert = match read_json(req).await {
                        Ok(v) => v,
                        Err(resp) => return resp,
                    };
                    return self.create_user(body);
                }
                "api/tokens" => {
                    let body: TokenIssue = match read_json(req).await {
                        Ok(v) => v,
                        Err(resp) => return resp,
                    };
                    return self.issue_token(body);
                }
                _ => {}
            }
        } else if method == Method::PUT {
            if rel == "api/config" {
                let body: ConfigPut = match read_json(req).await {
                    Ok(v) => v,
                    Err(resp) => return resp,
                };
                return self.put_config(body).await;
            }
            if let Some(name) = rel
                .strip_prefix("api/users/")
                .and_then(|rest| rest.strip_suffix("/password"))
                .filter(|name| !name.is_empty() && !name.contains('/'))
            {
                let body: PasswordRequest = match read_json(req).await {
                    Ok(v) => v,
                    Err(resp) => return resp,
                };
                return self.change_password(name, body);
            }
        } else if method == Method::DELETE {
            if let Some(name) = rel
                .strip_prefix("api/users/")
                .filter(|name| !name.is_empty() && !name.contains('/'))
            {
                return self.delete_user(name, &caller);
            }
            if let Some(id) = rel
                .strip_prefix("api/tokens/")
                .filter(|id| !id.is_empty() && !id.contains('/'))
            {
                return self.revoke_token(id);
            }
        }

        let mut resp = message(StatusCode::NOT_FOUND, "not found");
        resp.headers_mut()
            .insert("allow", "GET, POST, PUT, DELETE".parse().unwrap());
        resp
    }

    fn relative_path(&self, raw_path: &str) -> Option<String> {
        let decoded = percent_decode_str(raw_path).decode_utf8_lossy();
        let path = decoded.as_ref();
        let tail = if self.mount.is_empty() {
            path
        } else if path == self.mount {
            ""
        } else {
            path.strip_prefix(&self.mount)?.strip_prefix('/')?
        };

        let mut segments = Vec::new();
        for seg in tail.split('/') {
            if seg.is_empty() {
                continue;
            }
            if seg == ".." || seg.contains('\\') || seg.contains(':') || seg.contains('\0') {
                return None;
            }
            segments.push(seg);
        }
        Some(segments.join("/"))
    }

    fn require_admin(&self, req: &Req) -> Result<AdminPrincipal, Resp> {
        // 开放模式（没有任何用户）= 本机调试，管理端直接放行（与数据面语义一致）
        if self.users.is_empty() {
            return Ok(AdminPrincipal {
                name: "open".into(),
            });
        }

        if let Some((user, pass)) = basic_credential(req) {
            if let Some(entry) = self.users.verify(&user, &pass) {
                if entry.admin {
                    return Ok(AdminPrincipal { name: entry.name });
                }
            }
        }

        if let Some(token) = bearer_token(req) {
            if let Some(user) = self.tokens.verify(token) {
                if let Some(entry) = self.users.get(&user) {
                    if entry.admin {
                        self.tokens.mark_used(token);
                        return Ok(AdminPrincipal { name: entry.name });
                    }
                }
            }
        }

        Err(message(
            StatusCode::UNAUTHORIZED,
            "admin credentials required",
        ))
    }
}

pub async fn handle(State(state): State<AppState>, req: Req) -> Resp {
    match state.admin.as_ref() {
        Some(admin) => admin.dispatch(req).await,
        None => message(StatusCode::NOT_FOUND, "admin interface disabled"),
    }
}

fn basic_credential(req: &Req) -> Option<(String, String)> {
    let header = req
        .headers()
        .get(AUTHORIZATION)
        .and_then(|v| v.to_str().ok())?;
    if !header
        .get(..6)
        .is_some_and(|p| p.eq_ignore_ascii_case("Basic "))
    {
        return None;
    }
    let decoded = base64::engine::general_purpose::STANDARD
        .decode(header[6..].trim().as_bytes())
        .ok()?;
    let text = String::from_utf8_lossy(&decoded).into_owned();
    let (user, pass) = text.split_once(':').unwrap_or((&text, ""));
    Some((user.to_string(), pass.to_string()))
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
}

// ---------------------------------------------------------------------------
// 状态 / 配置
// ---------------------------------------------------------------------------

impl AdminService {
    async fn status(&self) -> Resp {
        let cfg = self.current.read().unwrap().clone();
        let root = self.storage.current();
        let (total_objects, total_bytes) = self.usage_of(root.clone()).await;
        let user_count = self.users.list().len();
        let dto = StatusDto {
            version: crate::VERSION.to_string(),
            started_at: self.started_at,
            uptime_seconds: ((now_ms() - self.started_at) / 1000).max(0),
            host: cfg.host.clone(),
            port: cfg.port,
            mount: cfg.mount.clone(),
            root: root.display().to_string(),
            per_user_isolation: user_count > 0,
            open_access: user_count == 0,
            user_count,
            token_count: self.tokens.list().len(),
            total_bytes,
            total_objects,
            log_file: cfg.log_file.clone(),
            lan_urls: lan_urls(&cfg.host, cfg.port, &cfg.mount),
        };
        json(StatusCode::OK, &dto)
    }

    fn config_dto(&self) -> ConfigDto {
        let cfg = self.current.read().unwrap().clone();
        ConfigDto {
            host: cfg.host,
            port: cfg.port,
            root: self.storage.current().display().to_string(),
            mount: cfg.mount,
            admin_mount: cfg.admin_mount,
            users_file: cfg.users_file,
            tokens_file: cfg.tokens_file,
            providers_file: cfg.providers_file,
            provider_secrets_file: cfg.provider_secrets_file,
            engine_dir: cfg.engine_dir,
            log_file: cfg.log_file,
            tls_cert_file: cfg.tls_cert_file,
            tls_key_file: cfg.tls_key_file,
            tls_port: cfg.tls_port,
        }
    }

    fn get_config(&self) -> Resp {
        json(StatusCode::OK, &self.config_dto())
    }

    async fn put_config(&self, body: ConfigPut) -> Resp {
        let old_root = self.storage.current();
        let mut next = self.current.read().unwrap().clone();

        if let Some(v) = body.host {
            let v = v.trim();
            if v.is_empty() {
                return message(StatusCode::BAD_REQUEST, "host must not be blank");
            }
            next.host = v.to_string();
        }
        if let Some(port) = body.port {
            if port == 0 || port > 65535 {
                return message(StatusCode::BAD_REQUEST, "port out of range (1-65535)");
            }
            next.port = port as u16;
        }
        if let Some(v) = body.mount {
            let m = normalize_mount(&v);
            if m.is_empty() {
                return message(
                    StatusCode::BAD_REQUEST,
                    "mount must be non-empty (e.g. /dav)",
                );
            }
            next.mount = m;
        }
        if let Some(v) = body.admin_mount {
            let m = normalize_mount(&v);
            if m.is_empty() {
                return message(
                    StatusCode::BAD_REQUEST,
                    "adminMount must be non-empty (e.g. /admin)",
                );
            }
            next.admin_mount = m;
        }
        if next.mount == next.admin_mount {
            return message(StatusCode::BAD_REQUEST, "adminMount must differ from mount");
        }
        if let Some(v) = body.users_file {
            let v = v.trim();
            if v.is_empty() {
                return message(StatusCode::BAD_REQUEST, "usersFile must not be blank");
            }
            next.users_file = v.to_string();
        }
        if let Some(v) = body.tokens_file {
            let v = v.trim();
            if v.is_empty() {
                return message(StatusCode::BAD_REQUEST, "tokensFile must not be blank");
            }
            next.tokens_file = v.to_string();
        }
        if let Some(v) = body.providers_file {
            let v = v.trim();
            if v.is_empty() {
                return message(StatusCode::BAD_REQUEST, "providersFile must not be blank");
            }
            next.providers_file = v.to_string();
        }
        if let Some(v) = body.provider_secrets_file {
            let v = v.trim();
            if v.is_empty() {
                return message(
                    StatusCode::BAD_REQUEST,
                    "providerSecretsFile must not be blank",
                );
            }
            next.provider_secrets_file = v.to_string();
        }
        if let Some(v) = body.engine_dir {
            let v = v.trim();
            if v.is_empty() {
                return message(StatusCode::BAD_REQUEST, "engineDir must not be blank");
            }
            if crate::config::paths_overlap(&next.root, v) {
                return message(
                    StatusCode::BAD_REQUEST,
                    "engineDir and root must not overlap",
                );
            }
            next.engine_dir = v.to_string();
        }
        if let Some(v) = body.log_file {
            // 显式空串 = 关闭 JSONL 落盘（只保留内存环形缓冲）
            next.log_file = v.trim().to_string();
        }
        if let Some(v) = body.tls_cert_file {
            next.tls_cert_file = v.trim().to_string();
        }
        if let Some(v) = body.tls_key_file {
            next.tls_key_file = v.trim().to_string();
        }
        if let Some(port) = body.tls_port {
            if port > 65535 {
                return message(StatusCode::BAD_REQUEST, "tlsPort out of range (0-65535)");
            }
            next.tls_port = port as u16;
        }
        if let Err(reason) = next.validate_tls() {
            return message(StatusCode::BAD_REQUEST, reason);
        }

        if let Some(target) = body.root {
            let target = target.trim();
            if target.is_empty() {
                return message(StatusCode::BAD_REQUEST, "root must not be blank");
            }
            if crate::config::paths_overlap(target, &next.engine_dir) {
                return message(
                    StatusCode::BAD_REQUEST,
                    "engineDir and root must not overlap",
                );
            }
            let storage = self.storage.clone();
            let target = target.to_string();
            match tokio::task::spawn_blocking(move || storage.switch_to(&target)).await {
                Ok(Ok(())) => {}
                Ok(Err(reason)) => {
                    return message(
                        StatusCode::BAD_REQUEST,
                        format!("cannot switch root: {reason}"),
                    );
                }
                Err(e) => {
                    return message(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        format!("root switch failed: {e}"),
                    );
                }
            }
        }

        let new_root = self.storage.current();
        next.root = new_root.display().to_string();
        let root_changed = new_root != old_root;

        let config_path = self.config_path.clone();
        let to_write = next.clone();
        match tokio::task::spawn_blocking(move || write_config(&config_path, &to_write)).await {
            Ok(Ok(())) => {}
            Ok(Err(e)) => {
                return message(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!("failed to write {}: {e}", self.config_path.display()),
                );
            }
            Err(e) => {
                return message(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!("config write failed: {e}"),
                );
            }
        }

        let restart_required = config_differs(&self.startup, &next);
        *self.current.write().unwrap() = next;

        let dto = ConfigResultDto {
            config: self.config_dto(),
            config_path: self.config_path.display().to_string(),
            restart_required,
            root_changed,
            old_root: root_changed.then(|| old_root.display().to_string()),
        };
        json(StatusCode::OK, &dto)
    }
}

fn config_differs(a: &StationConfig, b: &StationConfig) -> bool {
    a.host != b.host
        || a.port != b.port
        || a.mount != b.mount
        || a.admin_mount != b.admin_mount
        || a.users_file != b.users_file
        || a.tokens_file != b.tokens_file
        || a.providers_file != b.providers_file
        || a.provider_secrets_file != b.provider_secrets_file
        || a.engine_dir != b.engine_dir
        || a.log_file != b.log_file
}

/// 合并写回配置文件：保留 `users` / `adminUser` 等本 API 不展示的字段。
fn write_config(path: &Path, cfg: &StationConfig) -> anyhow::Result<()> {
    let mut map = if path.is_file() {
        match serde_json::from_str::<serde_json::Value>(&read_json_text(path)?) {
            Ok(serde_json::Value::Object(map)) => map,
            _ => serde_json::Map::new(),
        }
    } else {
        serde_json::Map::new()
    };
    map.insert("host".into(), json!(cfg.host));
    map.insert("port".into(), json!(cfg.port));
    map.insert("root".into(), json!(cfg.root));
    map.insert("mount".into(), json!(cfg.mount));
    map.insert("adminMount".into(), json!(cfg.admin_mount));
    map.insert("usersFile".into(), json!(cfg.users_file));
    map.insert("tokensFile".into(), json!(cfg.tokens_file));
    map.insert("providersFile".into(), json!(cfg.providers_file));
    map.insert(
        "providerSecretsFile".into(),
        json!(cfg.provider_secrets_file),
    );
    map.insert("engineDir".into(), json!(cfg.engine_dir));
    map.insert("logFile".into(), json!(cfg.log_file));
    let text = serde_json::to_string_pretty(&serde_json::Value::Object(map))?;
    atomic_write(path, text.as_bytes())
}

// ---------------------------------------------------------------------------
// 用户 / token
// ---------------------------------------------------------------------------

impl AdminService {
    async fn list_users(&self) -> Resp {
        let root = self.storage.current();
        let mut out = Vec::new();
        for entry in self.users.list() {
            let (objects, bytes) = self.usage_of(root.join(&entry.name)).await;
            out.push(UserDto {
                name: entry.name,
                admin: entry.admin,
                created_at: entry.created_at,
                objects,
                bytes,
            });
        }
        json(StatusCode::OK, &out)
    }

    fn create_user(&self, body: UserUpsert) -> Resp {
        if body.password.len() < 6 {
            return message(StatusCode::BAD_REQUEST, "password too short (>=6)");
        }
        let entry = match self.users.upsert(&body.name, &body.password, body.admin) {
            Ok(entry) => entry,
            Err(e) => return message(StatusCode::BAD_REQUEST, e.to_string()),
        };
        self.invalidate_usage(&entry.name);
        json(
            StatusCode::CREATED,
            &UserDto {
                name: entry.name,
                admin: entry.admin,
                created_at: entry.created_at,
                objects: 0,
                bytes: 0,
            },
        )
    }

    /// 创建第一个管理员。用户表非空时返回 409；检查与写入在 UserStore 的写锁内完成。
    fn setup(&self, body: SetupRequest) -> Resp {
        let name = body.name.trim();
        if body.password.len() < 6 {
            return message(StatusCode::BAD_REQUEST, "password too short (>=6)");
        }
        if !valid_username(name) {
            return message(
                StatusCode::BAD_REQUEST,
                "invalid username (allowed: [A-Za-z0-9_-]{2,64})",
            );
        }
        match self.users.create_first_admin(name, &body.password) {
            Ok(Some(entry)) => {
                tracing::info!("first admin '{}' registered via setup", entry.name);
                self.invalidate_usage(&entry.name);
                json(
                    StatusCode::CREATED,
                    &UserDto {
                        name: entry.name,
                        admin: entry.admin,
                        created_at: entry.created_at,
                        objects: 0,
                        bytes: 0,
                    },
                )
            }
            Ok(None) => message(StatusCode::CONFLICT, "station already initialized"),
            Err(e) => message(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
        }
    }

    fn change_password(&self, name: &str, body: PasswordRequest) -> Resp {
        if body.password.len() < 6 {
            return message(StatusCode::BAD_REQUEST, "password too short (>=6)");
        }
        let Some(existing) = self.users.get(name) else {
            return message(StatusCode::NOT_FOUND, "no such user");
        };
        if let Err(e) = self.users.upsert(name, &body.password, existing.admin) {
            return message(StatusCode::BAD_REQUEST, e.to_string());
        }
        message(StatusCode::OK, "password updated")
    }

    fn delete_user(&self, name: &str, caller: &AdminPrincipal) -> Resp {
        if name == caller.name {
            return message(StatusCode::BAD_REQUEST, "cannot delete yourself");
        }
        match self.users.remove(name) {
            Ok(true) => {
                // 该用户名下的终端 token 一并吊销（用户已不存在，留着只是垃圾）
                for token in self.tokens.list() {
                    if token.user == name {
                        let _ = self.tokens.remove(&token.id);
                    }
                }
                self.invalidate_usage(name);
                message(StatusCode::OK, "user removed (data directory kept)")
            }
            Ok(false) => message(StatusCode::NOT_FOUND, "no such user"),
            Err(e) => message(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
        }
    }

    fn list_tokens(&self) -> Resp {
        let out: Vec<TokenDto> = self
            .tokens
            .list()
            .into_iter()
            .map(|t| TokenDto {
                id: t.id,
                user: t.user,
                label: t.label,
                token: t.plaintext,
                created_at: t.created_at,
                last_used_at: t.last_used_at,
            })
            .collect();
        json(StatusCode::OK, &out)
    }

    fn issue_token(&self, body: TokenIssue) -> Resp {
        let user = body.user.trim();
        if user.is_empty() {
            return message(StatusCode::BAD_REQUEST, "user must not be blank");
        }
        if self.users.get(user).is_none() {
            return message(StatusCode::BAD_REQUEST, "no such user");
        }
        let mut raw = [0u8; 16];
        if getrandom::fill(&mut raw).is_err() {
            return message(
                StatusCode::INTERNAL_SERVER_ERROR,
                "failed to generate token",
            );
        }
        let token = format!("lw_{}", hex::encode(raw));
        let label = if body.label.trim().is_empty() {
            "terminal".to_string()
        } else {
            body.label.trim().to_string()
        };
        match self.tokens.add(user, &token, &label) {
            Ok(entry) => json(
                StatusCode::CREATED,
                &TokenIssuedDto {
                    id: entry.id,
                    user: entry.user,
                    label: entry.label,
                    created_at: entry.created_at,
                    token,
                },
            ),
            Err(e) => message(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
        }
    }

    fn revoke_token(&self, id: &str) -> Resp {
        match self.tokens.remove(id) {
            Ok(true) => message(StatusCode::OK, "token revoked"),
            Ok(false) => message(StatusCode::NOT_FOUND, "no such token"),
            Err(e) => message(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
        }
    }
}

// ---------------------------------------------------------------------------
// 日志 / 文件 / 磁盘浏览
// ---------------------------------------------------------------------------

impl AdminService {
    fn logs(&self, req: &Req) -> Resp {
        let limit = query_param(req.uri(), "limit")
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(100);
        json(
            StatusCode::OK,
            &LogsDto {
                entries: self.log.recent(limit),
            },
        )
    }

    fn namespace_base(&self, caller: &AdminPrincipal) -> PathBuf {
        if self.users.is_empty() {
            self.storage.current()
        } else {
            self.storage.current().join(&caller.name)
        }
    }

    fn list_files(&self, req: &Req, caller: &AdminPrincipal) -> Resp {
        let base = self.namespace_base(caller);
        let rel = query_param(req.uri(), "path").unwrap_or_default();
        let rel = rel.trim_matches('/').to_string();
        // 新账号还没同步过任何文件：命名空间根不存在时直接给空列表。
        // （safe_under 需要 base 可 canonicalize，缺失目录会先被判成越界。）
        if rel.is_empty() && !base.exists() {
            return json(
                StatusCode::OK,
                &FilesBrowseDto {
                    path: String::new(),
                    parent: None,
                    entries: Vec::new(),
                    truncated: false,
                },
            );
        }
        let Some(dir) = safe_under(&base, &rel) else {
            return message(StatusCode::FORBIDDEN, "path escapes namespace");
        };
        if !dir.exists() {
            return message(StatusCode::NOT_FOUND, "no such directory");
        }
        if !dir.is_dir() {
            return message(StatusCode::BAD_REQUEST, "not a directory");
        }

        let mut entries: Vec<_> = match std::fs::read_dir(&dir) {
            Ok(rd) => rd.filter_map(Result::ok).collect(),
            Err(e) => return message(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
        };
        entries.sort_by(|a, b| {
            let ad = a.file_type().map(|t| t.is_dir()).unwrap_or(false);
            let bd = b.file_type().map(|t| t.is_dir()).unwrap_or(false);
            bd.cmp(&ad).then_with(|| {
                a.file_name()
                    .to_string_lossy()
                    .to_lowercase()
                    .cmp(&b.file_name().to_string_lossy().to_lowercase())
            })
        });

        let truncated = entries.len() > 1000;
        let page: Vec<FileEntryDto> = entries
            .into_iter()
            .take(1000)
            .map(|entry| {
                let name = entry.file_name().to_string_lossy().into_owned();
                let meta = entry.metadata().ok();
                let is_dir = meta.as_ref().map(|m| m.is_dir()).unwrap_or(false);
                let path = if rel.is_empty() {
                    name.clone()
                } else {
                    format!("{rel}/{name}")
                };
                FileEntryDto {
                    name,
                    path,
                    dir: is_dir,
                    size: if is_dir {
                        0
                    } else {
                        meta.as_ref().map(|m| m.len()).unwrap_or(0)
                    },
                    mtime: meta
                        .as_ref()
                        .and_then(|m| m.modified().ok())
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .map_or(0, |d| d.as_millis() as i64),
                }
            })
            .collect();

        let parent = rel.rsplit_once('/').map(|(p, _)| p.to_string());
        json(
            StatusCode::OK,
            &FilesBrowseDto {
                path: rel,
                parent,
                entries: page,
                truncated,
            },
        )
    }

    fn download(&self, req: &Req, caller: &AdminPrincipal) -> Resp {
        let base = self.namespace_base(caller);
        let rel = query_param(req.uri(), "path").unwrap_or_default();
        let Some(file) = safe_under(&base, rel.trim_matches('/')) else {
            return message(StatusCode::FORBIDDEN, "path escapes namespace");
        };
        if !file.is_file() {
            return message(StatusCode::NOT_FOUND, "not a file");
        }
        let meta = match std::fs::metadata(&file) {
            Ok(m) => m,
            Err(e) => return message(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
        };
        let name = file
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "download".into());
        let name = sanitize_filename(&name);
        let stream = match std::fs::File::open(&file) {
            Ok(f) => ReaderStream::new(tokio::fs::File::from_std(f)),
            Err(e) => return message(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
        };
        Response::builder()
            .status(StatusCode::OK)
            .header(CONTENT_TYPE, "application/octet-stream")
            .header(CONTENT_LENGTH, meta.len().to_string())
            .header(
                CONTENT_DISPOSITION,
                format!("attachment; filename=\"{name}\""),
            )
            .body(Body::from_stream(stream))
            .expect("valid response")
    }

    fn browse(&self, req: &Req) -> Resp {
        let Some(q) = query_param(req.uri(), "path").filter(|p| !p.trim().is_empty()) else {
            let entries = disk_roots()
                .into_iter()
                .map(|(name, path)| DirEntryDto { name, path })
                .collect();
            return json(
                StatusCode::OK,
                &DirBrowseDto {
                    path: None,
                    parent: None,
                    entries,
                    truncated: false,
                },
            );
        };

        let dir = match Path::new(&q).canonicalize() {
            Ok(p) if p.is_dir() => p,
            _ => return message(StatusCode::NOT_FOUND, "directory not found"),
        };
        let mut kids: Vec<_> = match std::fs::read_dir(&dir) {
            Ok(rd) => rd
                .filter_map(Result::ok)
                .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
                .collect(),
            Err(e) => return message(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
        };
        kids.sort_by_key(|e| e.file_name().to_string_lossy().to_lowercase());
        let truncated = kids.len() > 300;
        let entries = kids
            .into_iter()
            .take(300)
            .map(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                let path = e.path().display().to_string();
                DirEntryDto { name, path }
            })
            .collect();
        json(
            StatusCode::OK,
            &DirBrowseDto {
                path: Some(dir.display().to_string()),
                parent: dir.parent().map(|p| p.display().to_string()),
                entries,
                truncated,
            },
        )
    }
}

// ---------------------------------------------------------------------------
// 用量缓存 / 路径 / 工具
// ---------------------------------------------------------------------------

impl AdminService {
    async fn usage_of(&self, dir: PathBuf) -> (u64, u64) {
        let cache = self.usage.clone();
        tokio::task::spawn_blocking(move || usage_cached(&cache, &dir))
            .await
            .unwrap_or((0, 0))
    }

    fn invalidate_usage(&self, name: &str) {
        self.usage
            .lock()
            .unwrap()
            .remove(&self.storage.current().join(name));
    }
}

fn usage_cached(cache: &Mutex<HashMap<PathBuf, UsageHit>>, dir: &Path) -> (u64, u64) {
    if let Some(hit) = cache.lock().unwrap().get(dir) {
        if hit.at.elapsed() < USAGE_TTL {
            return (hit.objects, hit.bytes);
        }
    }
    let (objects, bytes) = walk_usage(dir);
    cache.lock().unwrap().insert(
        dir.to_path_buf(),
        UsageHit {
            at: Instant::now(),
            objects,
            bytes,
        },
    );
    (objects, bytes)
}

fn walk_usage(dir: &Path) -> (u64, u64) {
    let mut objects = 0u64;
    let mut bytes = 0u64;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(path) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&path) else {
            continue;
        };
        for entry in rd.filter_map(Result::ok) {
            let Ok(ft) = entry.file_type() else { continue };
            if ft.is_symlink() {
                continue;
            }
            if ft.is_dir() {
                stack.push(entry.path());
            } else if ft.is_file() {
                objects += 1;
                bytes += entry.metadata().map(|m| m.len()).unwrap_or(0);
            }
        }
    }
    (objects, bytes)
}

/// `rel` 解析到 `base` 命名空间内；越界（`..`、绝对路径、符号链接逃逸）返回 None。
fn safe_under(base: &Path, rel: &str) -> Option<PathBuf> {
    let root = base.canonicalize().ok()?;
    let mut cur = root.clone();
    for seg in rel.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." || seg.contains('\\') || seg.contains(':') || seg.contains('\0') {
            return None;
        }
        cur.push(seg);
    }

    // 存在的路径 canonicalize 校验；不存在的深层路径取最近存在的祖先校验
    let mut ancestor = cur.as_path();
    while !ancestor.exists() {
        ancestor = ancestor.parent()?;
    }
    let ancestor = ancestor.canonicalize().ok()?;
    if ancestor == root || ancestor.starts_with(&root) {
        Some(cur)
    } else {
        None
    }
}

fn sanitize_filename(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.trim_matches('_').is_empty() {
        "download".into()
    } else {
        cleaned
    }
}

fn query_param(uri: &Uri, key: &str) -> Option<String> {
    let query = uri.query()?;
    for pair in query.split('&') {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        let k = percent_decode_str(k).decode_utf8_lossy().replace('+', " ");
        if k == key {
            return Some(percent_decode_str(v).decode_utf8_lossy().replace('+', " "));
        }
    }
    None
}

async fn read_json<T: DeserializeOwned>(req: Req) -> Result<T, Resp> {
    let bytes = axum::body::to_bytes(req.into_body(), MAX_JSON_BODY)
        .await
        .map_err(|_| message(StatusCode::BAD_REQUEST, "body too large"))?;
    serde_json::from_slice(&bytes)
        .map_err(|_| message(StatusCode::BAD_REQUEST, "invalid json body"))
}

fn json<T: Serialize>(status: StatusCode, value: &T) -> Resp {
    let body =
        serde_json::to_vec(value).unwrap_or_else(|_| br#"{"message":"serialize error"}"#.to_vec());
    Response::builder()
        .status(status)
        .header(CONTENT_TYPE, "application/json; charset=utf-8")
        .header(CACHE_CONTROL, "no-store")
        .body(Body::from(body))
        .expect("valid response")
}

fn message(status: StatusCode, text: impl Into<String>) -> Resp {
    json(
        status,
        &MessageDto {
            message: text.into(),
        },
    )
}

fn index_html() -> Resp {
    Response::builder()
        .status(StatusCode::OK)
        .header(CONTENT_TYPE, "text/html; charset=utf-8")
        .header(CACHE_CONTROL, "no-store")
        .body(Body::from(INDEX_HTML))
        .expect("valid response")
}

fn asset(content_type: &'static str, bytes: &'static [u8]) -> Resp {
    Response::builder()
        .status(StatusCode::OK)
        .header(CONTENT_TYPE, content_type)
        // 资源随二进制固定，可长期缓存；升级后 URL 不变但内容已换，浏览器会重新校验。
        .header(CACHE_CONTROL, "public, max-age=86400")
        .body(Body::from(bytes))
        .expect("valid response")
}

#[cfg(windows)]
fn disk_roots() -> Vec<(String, String)> {
    (b'A'..=b'Z')
        .filter_map(|c| {
            let path = format!("{}:\\", c as char);
            Path::new(&path).is_dir().then(|| (path.clone(), path))
        })
        .collect()
}

#[cfg(not(windows))]
fn disk_roots() -> Vec<(String, String)> {
    vec![("/".to_string(), "/".to_string())]
}

/// 终端实际可连的 WebDAV 地址（绑通配地址时枚举网卡；跳过回环/链路本地）。
pub fn lan_urls(host: &str, port: u16, mount: &str) -> Vec<String> {
    let mut ips: Vec<IpAddr> = Vec::new();

    if host == "::" || host == "0.0.0.0" || host.trim().is_empty() {
        if let Ok(addrs) = if_addrs::get_if_addrs() {
            for iface in addrs {
                let ip = iface.ip();
                if ip.is_loopback() || ip.is_unspecified() {
                    continue;
                }
                match ip {
                    IpAddr::V4(v4) => {
                        // 169.254.0.0/16 链路本地
                        if v4.octets()[0] == 169 && v4.octets()[1] == 254 {
                            continue;
                        }
                    }
                    IpAddr::V6(v6) => {
                        // fe80::/10 链路本地（需要 zone id，客户端填了也连不上）
                        if (v6.segments()[0] & 0xffc0) == 0xfe80 {
                            continue;
                        }
                    }
                }
                if !ips.contains(&ip) {
                    ips.push(ip);
                }
            }
        }
        if ips.is_empty() {
            ips.push(IpAddr::V4(Ipv4Addr::LOCALHOST));
        }
    } else if let Ok(ip) = host.parse::<IpAddr>() {
        ips.push(ip);
    } else {
        // 域名/主机名：原样拼
        return vec![format!("http://{host}:{port}{mount}")];
    }

    ips.into_iter()
        .map(|ip| match ip {
            IpAddr::V4(v4) => format!("http://{v4}:{port}{mount}"),
            IpAddr::V6(v6) => format!("http://[{v6}]:{port}{mount}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lan_urls_single_addresses() {
        assert_eq!(
            lan_urls("fd00::1", 19099, "/webdav"),
            vec!["http://[fd00::1]:19099/webdav"]
        );
        assert_eq!(
            lan_urls("10.0.0.5", 80, "/dav"),
            vec!["http://10.0.0.5:80/dav"]
        );
        assert_eq!(
            lan_urls("station.example.com", 19080, "/dav"),
            vec!["http://station.example.com:19080/dav"]
        );
    }

    #[test]
    fn lan_urls_dual_stack_is_usable() {
        let urls = lan_urls("::", 19099, "/dav");
        assert!(!urls.is_empty());
        for url in &urls {
            assert!(url.starts_with("http://"), "{url}");
            assert!(url.ends_with(":19099/dav"), "{url}");
            assert!(!url.contains("[fe80"), "{url}");
        }
        for url in urls.iter().filter(|u| u.contains('[')) {
            let inner = &url["http://[".len()..url.find("]:19099").unwrap()];
            assert!(inner.parse::<std::net::Ipv6Addr>().is_ok(), "{url}");
        }
    }

    #[test]
    fn safe_under_blocks_traversal() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().join("base");
        std::fs::create_dir_all(base.join("a")).unwrap();
        std::fs::write(base.join("a/x.txt"), "x").unwrap();
        std::fs::create_dir_all(dir.path().join("outside")).unwrap();

        assert!(safe_under(&base, "a/x.txt").is_some());
        assert!(safe_under(&base, "../outside").is_none());
        assert!(safe_under(&base, "a/../../outside").is_none());
        assert!(safe_under(&base, "..\\outside").is_none());
        assert!(safe_under(&base, "C:/Windows").is_none());
    }

    #[test]
    fn query_param_decodes() {
        let uri: Uri = "/admin/api/files?path=a%2Fb%20c&x=1".parse().unwrap();
        assert_eq!(query_param(&uri, "path").as_deref(), Some("a/b c"));
        assert_eq!(query_param(&uri, "x").as_deref(), Some("1"));
        assert!(query_param(&uri, "missing").is_none());
    }
}
