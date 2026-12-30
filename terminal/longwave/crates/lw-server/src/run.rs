//! 服务器装配与生命周期。桌面 main 与安卓 JNI 壳（lw-android）共用：
//! 这里只负责组装 + 绑定 + spawn，`start` 立即返回（带实际端口与关停句柄），
//! 日志初始化、握手行输出、进程存活策略由调用方决定。

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Context;
use axum::http::{header, HeaderValue};
use axum::middleware::map_response;
use axum::response::Response;
use axum::Router;
use lw_core::{Db, SettingsStore};
use serde_json::json;
use tower_http::services::{ServeDir, ServeFile};

use crate::{api, AppState, ChatState, FilesState};

/// start() 的入参。settings/db/static_root 为必填（与桌面 CLI 的必填校验一致）；
/// files_dir 缺省 = <db 所在目录>/files（对齐 Kotlin AppPaths.filesDir）。
pub struct ServerConfig {
    pub static_root: PathBuf,
    pub settings: PathBuf,
    pub db: PathBuf,
    pub files_dir: Option<PathBuf>,
    /// 老 DataStore pb，仅当 settings.json 不存在时做一次 seed（幂等）
    pub import_pb: Option<PathBuf>,
    /// 老 sqlite，仅当新库为空时导入（幂等保护在 import_legacy_db 内部还有一层）
    pub import_legacy_db: Option<PathBuf>,
    /// 0 = 系统挑端口；实际端口从 start() 返回值取
    pub port: u16,
}

/// start() 的返回：实际端口 + 关停句柄。
/// 注意：句柄被 drop（且未显式 shutdown）时服务器会优雅关停——
/// 长驻壳（如 lw-android）应把句柄存进静态槽，只在显式 stop 时释放。
pub struct ServerHandle {
    port: u16,
    shutdown_tx: Option<tokio::sync::oneshot::Sender<()>>,
}

impl ServerHandle {
    pub fn port(&self) -> u16 {
        self.port
    }

    /// 触发优雅关停（幂等）。
    pub fn shutdown(&mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
    }
}

/// stationConfig 从「未配置/禁用」变成「已启用且地址+令牌齐全」时返回其指纹，
/// 供同步循环识别「刚登录电台账号」并立即跑一轮同步。
fn station_login_key(tree: &serde_json::Value) -> Option<(String, String)> {
    let st = tree.get("stationConfig")?;
    if !st.get("enabled")?.as_bool()? {
        return None;
    }
    let base = st
        .get("baseUrl")?
        .as_str()?
        .trim()
        .trim_end_matches('/')
        .to_string();
    let token = st.get("token")?.as_str()?.trim().to_string();
    if base.is_empty() || token.is_empty() {
        return None;
    }
    Some((base, token))
}

/// 老 DataStore pb → Longwave settings seed 树（字段名迁移表在 lw-core::import）
fn settings_seed_from_pb(pb_path: &Path) -> anyhow::Result<serde_json::Value> {
    let bytes = std::fs::read(pb_path)
        .with_context(|| format!("read legacy settings {}", pb_path.display()))?;
    lw_core::import::migrate_legacy_settings(&bytes)
}

/// 组装全部状态、绑定 127.0.0.1、spawn axum serve，立即返回。
/// 不在内部初始化 tracing subscriber / 不打印握手行（调用方职责）。
/// SPA 入口和前端路由回退都是 HTML：显式 no-cache，强制浏览器回源拿新的资源哈希。
/// 带哈希的 /assets/* 不动，仍按默认缓存规则走。
async fn html_no_cache(mut res: Response) -> Response {
    let is_html = res
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.starts_with("text/html"));
    if is_html {
        res.headers_mut()
            .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    }
    res
}

pub async fn start(cfg: ServerConfig) -> anyhow::Result<ServerHandle> {
    let settings_path = cfg.settings;
    let db_path = cfg.db;
    let static_root = cfg.static_root;
    let files_root = cfg
        .files_dir
        .clone()
        .unwrap_or_else(|| db_path.parent().unwrap_or(Path::new(".")).join("files"));
    // M6 本地备份：暂存恢复必须在打开 SettingsStore/Db 之前安装（对齐安卓 applyPendingRestore）
    let backup_paths = Arc::new(lw_core::backup::BackupPaths {
        settings: settings_path.clone(),
        db: db_path.clone(),
        files_root: files_root.clone(),
    });
    if lw_core::backup::apply_pending_restore(&backup_paths)? {
        tracing::info!("applied pending backup restore before startup");
    }
    // settings.json 不存在时才从老 DataStore 做一次 seed（幂等，不覆盖已有配置）
    let seed = match &cfg.import_pb {
        Some(pb) if !settings_path.exists() => settings_seed_from_pb(pb)?,
        Some(pb) => {
            tracing::info!(
                "settings exists, skip --import-legacy-settings {}",
                pb.display()
            );
            json!({ "desktopCloseBehavior": "ASK", "desktopThemeMode": "SYSTEM" })
        }
        None => json!({ "desktopCloseBehavior": "ASK", "desktopThemeMode": "SYSTEM" }),
    };
    let store = SettingsStore::open(&settings_path, seed)
        .await
        .with_context(|| format!("open settings {}", settings_path.display()))?;
    let db = Db::open(&db_path).with_context(|| format!("open db {}", db_path.display()))?;
    // 空库才导入老 sqlite（幂等保护在 import_legacy_db 内部还有一层）
    if let Some(legacy) = &cfg.import_legacy_db {
        if db.conversation_count()? == 0 {
            let stats = lw_core::import::import_legacy_db(legacy, &db)
                .with_context(|| format!("import legacy db {}", legacy.display()))?;
            tracing::info!(
                "imported legacy db: {} conversations, {} nodes, {} folders, {} managed files",
                stats.conversations,
                stats.message_nodes,
                stats.folders,
                stats.managed_files
            );
        } else {
            tracing::info!("db not empty, skip --import-legacy-db");
        }
    }

    let state = Arc::new(AppState {
        settings: store.clone(),
        db: db.clone(),
    });
    let files_state = FilesState {
        db: db.clone(),
        files_root: files_root.clone(),
    };
    // provider 无状态（OpenAiConfig 每次调用从 settings 树传），全局一个就够。
    // M5-6：settings 顶层 stationConfig.enabled → 切电台代理形态（重启生效；
    // 登录即热切是 M6 同步体系的事）。providerRef = 本地树 provider.id（S4 同步镜像）
    let station_cfg =
        lw_ai::provider::station::StationConfig::from_settings(&state.settings.snapshot());
    // S4：电台模式同时起 provider 镜像同步（拉电台 /v1/providers 进本地模型树）
    if let Some(cfg) = &station_cfg {
        crate::station_sync::StationSync::new(state.settings.clone(), cfg).spawn_detached();
    }
    // #29 S2：具体实例留一份给 resume（AiProvider 对象只有 stream_text/
    // generate_text；resume/cancel 是 StationProxyProvider 的具体方法）
    let station_provider: Option<Arc<lw_ai::provider::station::StationProxyProvider>> =
        station_cfg.as_ref().map(|cfg| {
            tracing::info!("station mode: AI 流量代理到 {}", cfg.base_url);
            Arc::new(lw_ai::provider::station::StationProxyProvider::new(cfg.clone()))
        });
    let provider: Arc<dyn lw_ai::agent::AiProvider> = match &station_provider {
        Some(p) => p.clone(),
        None => Arc::new(lw_ai::provider::openai::OpenAiChatClient::new()),
    };
    let chat = lw_core::ChatService::new(Arc::new(db), store, provider);
    // #29 S2：cancel 接线——attach 电台实例（cancel 是 StationProxyProvider
    // 具体方法，AiProvider trait 对象表达不了）
    if let Some(sp) = &station_provider {
        chat.attach_station(sp.clone());
    }
    // #29 S2：启动扫描——补全中断回复（detached 不阻塞启动；仅电台模式有
    // resume 端点。S3② session-aware 回写：会话开着走 session 串行化，
    // 见 lw_core::resume 模块文档）
    if let Some(sp) = station_provider {
        let chat2 = chat.clone();
        tokio::spawn(async move {
            let n = lw_core::resume::resume_interrupted(chat2, sp).await;
            if n > 0 {
                tracing::info!("#29 resume: 补全 {n} 条中断回复");
            }
        });
    }
    // MCP（M5-5）：连接池随 settings 变更对齐；配置驱动，启动先 reconcile 一次
    let mcp = lw_core::mcp::McpManager::new(state.settings.clone());
    chat.attach_mcp(Arc::clone(&mcp));
    {
        let mut rx = state.settings.subscribe();
        tokio::spawn(async move {
            mcp.reconcile().await;
            while let Ok(()) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) =
                rx.recv().await
            {
                mcp.reconcile().await;
            }
        });
    }
    let chat_state = Arc::new(ChatState {
        app: Arc::clone(&state),
        chat,
    });
    // M6-b：Longwave Sync（LiveSync 客户端）。常驻循环自己按 settings 里的
    // stationConfig + webDavConfig.liveSyncEnabled 决定跑不跑，配置不齐就纯空转。
    let sync_engine = Arc::new(lw_core::sync::SyncEngine::new(
        state.db.clone(),
        state.settings.clone(),
        files_root.clone(),
        settings_path.parent().unwrap_or(Path::new(".")).join("livesync"),
    ));
    sync_engine.clone().spawn_loop();
    // #29 对策（Buliugu 2026-12-30）：打开软件自动同步一次。自动档常驻循环首拍虽
    // 立即跑，但仅手动档（syncIntervalMinutes<=0）首拍不跑轮、且首拍可能被启动期
    // 设置事件挤掉——这里补一发一次性任务兜底：busy 锁保证同刻只有一轮真跑
    // （auto 档下多半被循环首拍占锁而跳过，零成本）；liveSyncEnabled=false 时
    // sync_once(false) 内部跳过，不违背用户的同步开关。
    {
        let engine = Arc::clone(&sync_engine);
        tokio::spawn(async move {
            if let Err(e) = engine.sync_once(false).await {
                tracing::warn!("startup sync failed: {e:#}");
            }
        });
    }
    // 登录电台账号后立即启动同步：stationConfig 变为可用（或换号/换地址）时不等
    // 定时轮/5 秒 debounce，直接强制跑一轮（liveSyncEnabled 关闭时也同步这一次，
    // 对应「刚登录就该把数据对齐」；后续自动同步仍由 liveSyncEnabled 控制）。
    {
        let engine = Arc::clone(&sync_engine);
        let settings = state.settings.clone();
        let mut last = station_login_key(&settings.snapshot());
        let mut rx = state.settings.subscribe();
        tokio::spawn(async move {
            loop {
                match rx.recv().await {
                    Ok(()) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                        let next = station_login_key(&settings.snapshot());
                        if next.is_some() && next != last {
                            let engine = Arc::clone(&engine);
                            tokio::spawn(async move {
                                if let Err(e) = engine.sync_once(true).await {
                                    tracing::warn!("login-triggered sync failed: {e:#}");
                                }
                            });
                        }
                        last = next;
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                }
            }
        });
    }
    // /api 命名空间独立子 trie（未匹配 → 404 壳）；其余路径静态文件 → index.html（SPA）。
    // /api/* 绝不落进 SPA 壳，对齐 Kotlin StatusPages。
    let app = Router::new()
        .nest(
            "/api",
            api::api_routes()
                .with_state(Arc::clone(&state))
                .merge(api::chat_api_routes().with_state(Arc::clone(&chat_state)))
                .merge(api::files::files_routes().with_state(files_state))
                .merge(api::memory_routes::memory_routes().with_state(
                    api::memory_routes::MemoryState {
                        db: state.db.clone(),
                        settings: state.settings.clone(),
                    },
                ))
                .merge(api::backup::backup_routes().with_state(Arc::new(
                    api::backup::BackupState {
                        app: Arc::clone(&state),
                        paths: Arc::clone(&backup_paths),
                        busy: Arc::new(tokio::sync::Mutex::new(())),
                    },
                )))
                .merge(api::sync::sync_routes().with_state(Arc::new(
                    api::sync::SyncState {
                        engine: Arc::clone(&sync_engine),
                    },
                ))),
        )
        .fallback_service(
            ServeDir::new(&static_root).fallback(ServeFile::new(static_root.join("index.html"))),
        )
        // index.html 必须每次回源：它引用带内容哈希的 /assets/*，APK/安装包升级后
        // 静态目录已换新，但 WebView/WebView2 的启发式缓存仍可能拿旧 HTML 和旧
        // 哈希资源，导致前端修复要等缓存过期才生效（实测重装后仍跑旧字号）。
        .layer(map_response(html_no_cache));

    let listener = tokio::net::TcpListener::bind(("127.0.0.1", cfg.port)).await?;
    // port=0 = 系统挑端口，系统壳用这个拿随机口；实际口从 bind 结果取
    let port = listener.local_addr()?.port();
    let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel::<()>();
    tokio::spawn(async move {
        if let Err(e) = axum::serve(listener, app)
            .with_graceful_shutdown(async move {
                let _ = shutdown_rx.await;
            })
            .await
        {
            tracing::error!("server error: {e}");
        }
    });
    tracing::info!("longwave-server on http://127.0.0.1:{port}");
    Ok(ServerHandle {
        port,
        shutdown_tx: Some(shutdown_tx),
    })
}

#[cfg(test)]
mod tests {
    use super::{html_no_cache, station_login_key};
    use axum::response::Response;
    use serde_json::json;

    #[test]
    fn station_login_key_requires_enabled_base_and_token() {
        assert_eq!(station_login_key(&json!({})), None);
        // 未启用电台模式：不触发
        assert_eq!(
            station_login_key(&json!({
                "stationConfig": { "enabled": false, "baseUrl": "http://x", "token": "t" }
            })),
            None
        );
        // 地址或令牌为空/空白：不触发
        assert_eq!(
            station_login_key(&json!({
                "stationConfig": { "enabled": true, "baseUrl": "", "token": "t" }
            })),
            None
        );
        assert_eq!(
            station_login_key(&json!({
                "stationConfig": { "enabled": true, "baseUrl": "http://x", "token": "   " }
            })),
            None
        );
        // 指纹 = (去尾斜杠的地址, 去空白令牌)；换号/换地址会得到不同的 key
        assert_eq!(
            station_login_key(&json!({
                "stationConfig": {
                    "enabled": true,
                    "baseUrl": " http://x:19080/// ",
                    "token": " lw_1 "
                }
            })),
            Some(("http://x:19080".to_string(), "lw_1".to_string()))
        );
    }

    #[tokio::test]
    async fn html_no_cache_only_touches_html() {
        use axum::body::Body;
        use axum::http::{header, StatusCode};

        let html = Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "text/html")
            .body(Body::empty())
            .unwrap();
        let html = html_no_cache(html).await;
        assert_eq!(html.headers()[header::CACHE_CONTROL], "no-cache");

        let css = Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "text/css")
            .body(Body::empty())
            .unwrap();
        let css = html_no_cache(css).await;
        assert!(css.headers().get(header::CACHE_CONTROL).is_none());
    }
}
