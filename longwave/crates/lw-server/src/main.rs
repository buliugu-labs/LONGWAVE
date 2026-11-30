use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Context;
use axum::routing::get;
use axum::routing::post;
use axum::Router;
use lw_core::{Db, SettingsStore};
use serde_json::json;
use tower_http::services::{ServeDir, ServeFile};

mod api;
mod error;

pub use error::{ApiError, ApiResponse};

pub struct AppState {
    pub settings: SettingsStore,
    pub db: Db,
}

impl AppState {
    /// 当前助手 id：Kotlin 侧是 Settings.assistantId，透传树上取，缺省用默认助手
    pub async fn assistant_id(&self) -> String {
        self.settings
            .snapshot()
            .await
            .get("assistantId")
            .and_then(|v| v.as_str())
            .unwrap_or("0950e2dc-9bd5-4801-afa3-aa887aa36b4e")
            .to_string()
    }

    pub async fn sort_by_create_time(&self) -> bool {
        self.settings
            .snapshot()
            .await
            .get("conversation")
            .and_then(|c| c.get("sortByCreateTime"))
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
    }
}

#[derive(Default)]
struct Args {
    static_root: Option<PathBuf>,
    settings: Option<PathBuf>,
    db: Option<PathBuf>,
    import_pb: Option<PathBuf>,
    import_legacy_db: Option<PathBuf>,
    port: u16,
}

fn parse_args() -> anyhow::Result<Args> {
    // M1 先手写参数解析，等 Rust 后端定型再引入 clap
    let mut a = Args { port: 8080, ..Default::default() };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--static-root" => a.static_root = args.next().map(PathBuf::from),
            "--settings" => a.settings = args.next().map(PathBuf::from),
            "--db" => a.db = args.next().map(PathBuf::from),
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

/// 老 DataStore pb → Longwave settings seed 树。
/// 只改名不改内容：selectAssistant 即 Kotlin Settings.assistantId 的磁盘 key。
fn settings_seed_from_pb(pb_path: &Path) -> anyhow::Result<serde_json::Value> {
    let bytes = std::fs::read(pb_path)
        .with_context(|| format!("read legacy settings {}", pb_path.display()))?;
    let mut tree = lw_core::import::parse_legacy_settings(&bytes)?;
    if let Some(obj) = tree.as_object_mut() {
        if let Some(v) = obj.remove("selectAssistant") {
            obj.insert("assistantId".into(), v);
        }
        // 桌面壳默认值（老数据没有这两个 key 时补）
        obj.entry("desktopCloseBehavior")
            .or_insert_with(|| json!("ASK"));
        obj.entry("desktopThemeMode")
            .or_insert_with(|| json!("SYSTEM"));
    }
    Ok(tree)
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env()
            .unwrap_or_else(|_| "info,lw_server=debug".into()))
        .init();

    let args = parse_args()?;
    let port = args.port;
    let static_root = args.static_root.unwrap();
    let settings_path = args.settings.unwrap();
    let db_path = args.db.unwrap();
    // settings.json 不存在时才从老 DataStore 做一次 seed（幂等，不覆盖已有配置）
    let seed = match &args.import_pb {
        Some(pb) if !settings_path.exists() => settings_seed_from_pb(pb)?,
        Some(pb) => {
            tracing::info!("settings exists, skip --import-legacy-settings {}", pb.display());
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
                "imported legacy db: {} conversations, {} nodes, {} folders",
                stats.conversations, stats.message_nodes, stats.folders
            );
        } else {
            tracing::info!("db not empty, skip --import-legacy-db");
        }
    }

    let state = Arc::new(AppState { settings: store, db });
    let app = Router::new()
        .route("/api/settings/desktop-state", get(api::desktop_state))
        .route("/api/settings/patch", post(api::settings_patch))
        .route("/api/events", get(api::events_sse))
        .route("/api/folders", get(api::folders_list))
        .route("/api/conversations/paged", get(api::conversations_paged))
        .fallback_service(
            ServeDir::new(&static_root)
                .fallback(ServeFile::new(static_root.join("index.html"))),
        )
        .with_state(state);

    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await?;
    // 和 Kotlin sidecar 同款握手行，供未来 Tauri/系统壳解析
    println!("LONGWAVE_PORT={port}");
    tracing::info!("longwave-server on http://127.0.0.1:{port}");
    axum::serve(listener, app).await?;
    Ok(())
}
