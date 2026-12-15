//! spawn_loop 定时轮行为：syncIntervalMinutes 真正生效 + 仅手动(0) 不自动跑。

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::Result;
use axum::body::Body;
use axum::extract::State;
use axum::http::{header, HeaderMap, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Router;
use lw_core::db::Db;
use lw_core::sync::SyncEngine;
use lw_core::SettingsStore;
use serde_json::{json, Value};

type Store = Arc<Mutex<HashMap<String, Vec<u8>>>>;

#[derive(Clone)]
struct DavState {
    store: Store,
    manifest_gets: Arc<AtomicUsize>,
}

async fn dav_handler(
    method: Method,
    uri: axum::http::Uri,
    State(st): State<DavState>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    let auth = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_string();
    if auth != "Bearer test-token" {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let body = axum::body::to_bytes(body, usize::MAX)
        .await
        .unwrap_or_default();
    let key = uri.path().trim_start_matches("/dav/").to_string();
    if method == Method::GET && key == "live/manifest.json" {
        st.manifest_gets.fetch_add(1, Ordering::SeqCst);
    }
    let mut s = st.store.lock().unwrap();
    match method.as_str() {
        "GET" | "HEAD" => match s.get(&key) {
            Some(b) => (StatusCode::OK, b.clone()).into_response(),
            None => StatusCode::NOT_FOUND.into_response(),
        },
        "PUT" => {
            s.insert(key, body.to_vec());
            StatusCode::CREATED.into_response()
        }
        "DELETE" => match s.remove(&key) {
            Some(_) => StatusCode::NO_CONTENT.into_response(),
            None => StatusCode::NOT_FOUND.into_response(),
        },
        "MKCOL" => StatusCode::CREATED.into_response(),
        "MOVE" => {
            let dest = headers
                .get("Destination")
                .and_then(|v| v.to_str().ok())
                .unwrap_or_default()
                .to_string();
            let dest_key = dest
                .split("/dav/")
                .nth(1)
                .unwrap_or_default()
                .trim_end_matches('?')
                .to_string();
            match s.remove(&key) {
                Some(b) => {
                    s.insert(dest_key, b);
                    StatusCode::CREATED.into_response()
                }
                None => StatusCode::NOT_FOUND.into_response(),
            }
        }
        _ => StatusCode::METHOD_NOT_ALLOWED.into_response(),
    }
}

async fn start_fake_dav() -> (String, Arc<AtomicUsize>) {
    let manifest_gets = Arc::new(AtomicUsize::new(0));
    let st = DavState {
        store: Arc::new(Mutex::new(HashMap::new())),
        manifest_gets: manifest_gets.clone(),
    };
    let app = Router::new().fallback(dav_handler).with_state(st);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (format!("http://{addr}"), manifest_gets)
}

fn settings_seed(base_url: &str, interval: Value) -> Value {
    json!({
        "stationConfig": { "enabled": true, "baseUrl": base_url, "token": "test-token" },
        "webDavConfig": {
            "enabled": true,
            "items": ["SETTINGS"],
            "syncIntervalMinutes": interval,
            "liveSyncEnabled": true
        },
        "desktopThemeMode": "SYSTEM",
        "chatModelId": "11111111-0000-4000-8000-000000000001",
        "fastModelId": "11111111-0000-4000-8000-000000000002",
        "imageGenerationModelId": "11111111-0000-4000-8000-000000000003",
        "translateModeId": "11111111-0000-4000-8000-000000000004",
        "ocrModelId": "11111111-0000-4000-8000-000000000005",
        "searchServices": [{ "type": "bing_local", "id": "11111111-0000-4000-8000-000000000006" }]
    })
}

async fn new_engine(base_url: &str, interval: Value, tag: &str) -> Result<Arc<SyncEngine>> {
    let dir = std::env::temp_dir().join(format!("lw-sync-interval-{tag}-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(dir.join("files")).unwrap();
    let settings =
        SettingsStore::open(&dir.join("settings.json"), settings_seed(base_url, interval)).await?;
    let db = Db::open(&dir.join("longwave.sqlite"))?;
    Ok(Arc::new(SyncEngine::new(
        db,
        settings,
        dir.join("files"),
        dir.join("livesync"),
    )))
}

/// 短间隔（0.017 分钟 ≈ 1.02 秒）：启动首拍立即 + 之后按间隔连续出轮。
/// 旧版固定 30 秒 ticker 在 2.5 秒内只会有 1 轮（首拍）。
#[tokio::test]
async fn spawn_loop_ticks_at_configured_interval() -> Result<()> {
    let (base_url, manifest_gets) = start_fake_dav().await;
    let engine = new_engine(&base_url, json!(0.017), "fast").await?;
    engine.spawn_loop();
    tokio::time::sleep(Duration::from_millis(2500)).await;
    let gets = manifest_gets.load(Ordering::SeqCst);
    assert!(
        gets >= 3,
        "expected >=3 manifest GETs at ~1s interval (immediate + 2 ticks), got {gets}"
    );
    Ok(())
}

/// syncIntervalMinutes=0（仅手动）：spawn_loop 不自动出轮（连启动首拍都不跑）。
#[tokio::test]
async fn spawn_loop_manual_never_ticks() -> Result<()> {
    let (base_url, manifest_gets) = start_fake_dav().await;
    let engine = new_engine(&base_url, json!(0), "manual").await?;
    engine.spawn_loop();
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let gets = manifest_gets.load(Ordering::SeqCst);
    assert_eq!(
        gets, 0,
        "manual-only mode must not auto-sync, got {gets} manifest GETs"
    );
    Ok(())
}
