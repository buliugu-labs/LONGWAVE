use std::path::PathBuf;

use anyhow::Context;
use axum::routing::get;
use axum::routing::post;
use axum::Router;
use lw_core::SettingsStore;
use serde_json::json;
use tower_http::services::{ServeDir, ServeFile};

mod api;
mod error;

pub use error::{ApiError, ApiResponse};

struct AppState {
    settings: SettingsStore,
}

fn parse_args() -> anyhow::Result<(PathBuf, PathBuf, u16)> {
    // M1 先手写参数解析，等 Rust 后端定型再引入 clap
    let mut static_root: Option<PathBuf> = None;
    let mut settings: Option<PathBuf> = None;
    let mut port: u16 = 8080;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--static-root" => static_root = args.next().map(PathBuf::from),
            "--settings" => settings = args.next().map(PathBuf::from),
            s if s.starts_with("--port=") => {
                port = s["--port=".len()..].parse().context("bad --port")?
            }
            other => anyhow::bail!("unknown argument: {other}"),
        }
    }
    let static_root = static_root.context("--static-root is required")?;
    let settings = settings.context("--settings is required")?;
    Ok((static_root, settings, port))
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env()
            .unwrap_or_else(|_| "info,lw_server=debug".into()))
        .init();

    let (static_root, settings_path, port) = parse_args()?;
    let store = SettingsStore::open(
        &settings_path,
        json!({
            "desktopCloseBehavior": "ASK",
            "desktopThemeMode": "SYSTEM",
        }),
    )
    .await
    .with_context(|| format!("open settings {}", settings_path.display()))?;

    let state = AppState { settings: store };
    let app = Router::new()
        .route("/api/settings/desktop-state", get(api::desktop_state))
        .route("/api/settings/patch", post(api::settings_patch))
        .route("/api/events", get(api::events_sse))
        .fallback_service(
            ServeDir::new(&static_root)
                .fallback(ServeFile::new(static_root.join("index.html"))),
        )
        .with_state(std::sync::Arc::new(state));

    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await?;
    // 和 Kotlin sidecar 同款握手行，供未来 Tauri/系统壳解析
    println!("LONGWAVE_PORT={port}");
    tracing::info!("longwave-server on http://127.0.0.1:{port}");
    axum::serve(listener, app).await?;
    Ok(())
}
