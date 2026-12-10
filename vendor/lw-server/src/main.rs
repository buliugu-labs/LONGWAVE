use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::Context;
use axum::Router;
use lw_core::{Db, SettingsStore};
use lw_server::{api, AppState, ChatState, FilesState};
use serde_json::json;
use tower_http::services::{ServeDir, ServeFile};

#[derive(Default)]
struct Args {
    static_root: Option<PathBuf>,
    settings: Option<PathBuf>,
    db: Option<PathBuf>,
    files_dir: Option<PathBuf>,
    import_pb: Option<PathBuf>,
    import_legacy_db: Option<PathBuf>,
    port: u16,
}

fn parse_args() -> anyhow::Result<Args> {
    // M1 先手写参数解析，等 Rust 后端定型再引入 clap
    let mut a = Args {
        port: 8080,
        ..Default::default()
    };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--static-root" => a.static_root = args.next().map(PathBuf::from),
            "--settings" => a.settings = args.next().map(PathBuf::from),
            "--db" => a.db = args.next().map(PathBuf::from),
            "--files-dir" => a.files_dir = args.next().map(PathBuf::from),
            "--import-legacy-settings" => a.import_pb = args.next().map(PathBuf::from),
            "--import-legacy-db" => a.import_legacy_db = args.next().map(PathBuf::from),
            s if s.starts_with("--port=") => {
                a.port = s["--port=".len()..].parse().context("bad --port")?
            }
            other => anyhow::bail!("unknown argument: {other}"),
        }
    }
    if a.static_root.is_none() {
        anyhow::bail!("--static-root is required")
    }
    if a.settings.is_none() {
        anyhow::bail!("--settings is required")
    }
    if a.db.is_none() {
        anyhow::bail!("--db is required")
    }
    Ok(a)
}

/// 老 DataStore pb → Longwave settings seed 树（字段名迁移表在 lw-core::import）
fn settings_seed_from_pb(pb_path: &Path) -> anyhow::Result<serde_json::Value> {
    let bytes = std::fs::read(pb_path)
        .with_context(|| format!("read legacy settings {}", pb_path.display()))?;
    lw_core::import::migrate_legacy_settings(&bytes)
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,lw_server=debug".into()),
        )
        .init();

    let args = parse_args()?;
    let port = args.port;
    let static_root = args.static_root.unwrap();
    let settings_path = args.settings.unwrap();
    let db_path = args.db.unwrap();
    // 托管文件根目录：默认 <db 所在目录>/files（对齐 Kotlin AppPaths.filesDir），可 --files-dir 覆盖
    let files_root = args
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
    let seed = match &args.import_pb {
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
    if let Some(legacy) = &args.import_legacy_db {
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
    let provider: Arc<dyn lw_ai::agent::AiProvider> =
        match lw_ai::provider::station::StationConfig::from_settings(&state.settings.snapshot()) {
            Some(cfg) => {
                tracing::info!("station mode: AI 流量代理到 {}", cfg.base_url);
                Arc::new(lw_ai::provider::station::StationProxyProvider::new(cfg))
            }
            None => Arc::new(lw_ai::provider::openai::OpenAiChatClient::new()),
        };
    let chat = lw_core::ChatService::new(Arc::new(db), store, provider);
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
        settings_path
            .parent()
            .unwrap_or(Path::new("."))
            .join("livesync"),
    ));
    sync_engine.clone().spawn_loop();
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
                .merge(
                    api::sync::sync_routes().with_state(Arc::new(api::sync::SyncState {
                        engine: Arc::clone(&sync_engine),
                    })),
                ),
        )
        .fallback_service(
            ServeDir::new(&static_root).fallback(ServeFile::new(static_root.join("index.html"))),
        );

    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await?;
    // port=0 = 系统挑端口，Tauri 壳用这个拿随机口；实际口从 bind 结果取
    let port = listener.local_addr()?.port();
    // 和 Kotlin sidecar 同款握手行，供未来 Tauri/系统壳解析
    println!("LONGWAVE_PORT={port}");
    tracing::info!("longwave-server on http://127.0.0.1:{port}");
    axum::serve(listener, app).await?;
    Ok(())
}
