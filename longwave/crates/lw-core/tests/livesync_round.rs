//! LiveSync（Longwave Sync）引擎端到端测试（M6-b）：
//! 用内存假 /dav 服务器（GET/PUT/DELETE/MKCOL/MOVE + Bearer 校验）跑完整闭环：
//! 首推 → 新设备全量拉取 → 双端冲突 updatedAt LWW + conflicts/ 落袋 → 零变更周期不写 manifest。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use anyhow::Result;
use axum::extract::State;
use axum::http::{header, HeaderMap, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Router;
use lw_core::db::{ConversationFull, ConversationRow, Db, ManagedFileRow, NodeRow};
use lw_core::sync::SyncEngine;
use lw_core::SettingsStore;
use serde_json::{json, Value};

// ---------------------------------------------------------------------------
// 假 station /dav
// ---------------------------------------------------------------------------

type Store = Arc<Mutex<HashMap<String, Vec<u8>>>>;

async fn dav_handler(
    method: Method,
    uri: axum::http::Uri,
    State(store): State<Store>,
    headers: HeaderMap,
    body: axum::body::Body,
) -> Response {
    let auth = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_string();
    if auth != "Bearer test-token" {
        return (StatusCode::UNAUTHORIZED).into_response();
    }
    let body = axum::body::to_bytes(body, usize::MAX)
        .await
        .unwrap_or_default();
    // 对象键 = /dav/ 之后的部分（测试路径全 ASCII，不做 percent-decode）
    let key = uri.path().trim_start_matches("/dav/").to_string();
    let mut s = store.lock().unwrap();
    match method.as_str() {
        "GET" | "HEAD" => match s.get(&key) {
            Some(b) => {
                let b = b.clone();
                (StatusCode::OK, b).into_response()
            }
            None => (StatusCode::NOT_FOUND).into_response(),
        },
        "PUT" => {
            s.insert(key, body.to_vec());
            (StatusCode::CREATED).into_response()
        }
        "DELETE" => match s.remove(&key) {
            Some(_) => (StatusCode::NO_CONTENT).into_response(),
            None => (StatusCode::NOT_FOUND).into_response(),
        },
        "MKCOL" => (StatusCode::CREATED).into_response(),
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
                    (StatusCode::CREATED).into_response()
                }
                None => (StatusCode::NOT_FOUND).into_response(),
            }
        }
        _ => (StatusCode::METHOD_NOT_ALLOWED).into_response(),
    }
}

async fn start_fake_dav() -> (String, Store) {
    let store: Store = Arc::new(Mutex::new(HashMap::new()));
    // 只挂 fallback：任意方法任意路径都进 dav_handler（OriginalUri 拿全路径）
    let app = Router::new().fallback(dav_handler).with_state(store.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (format!("http://{addr}"), store)
}

// ---------------------------------------------------------------------------
// 设备脚手架
// ---------------------------------------------------------------------------

fn device_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lw-livesync-{tag}-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(dir.join("files")).unwrap();
    dir
}

fn settings_seed(base_url: &str) -> Value {
    json!({
        "stationConfig": { "enabled": true, "baseUrl": base_url, "token": "test-token" },
        "webDavConfig": {
            "enabled": true,
            "items": ["SETTINGS", "CONVERSATIONS", "FILES"],
            "syncIntervalMinutes": 5,
            "liveSyncEnabled": true
        },
        "desktopThemeMode": "SYSTEM",
        // normalize 会对缺失的 Uuid.random() 字段补随机值（Kotlin Settings 同款），
        // 双端 seed 必须自带等价字面值，否则"零变更轮"前提不成立
        "chatModelId": "11111111-0000-4000-8000-000000000001",
        "fastModelId": "11111111-0000-4000-8000-000000000002",
        "imageGenerationModelId": "11111111-0000-4000-8000-000000000003",
        "translateModeId": "11111111-0000-4000-8000-000000000004",
        "ocrModelId": "11111111-0000-4000-8000-000000000005",
        "searchServices": [{ "type": "bing_local", "id": "11111111-0000-4000-8000-000000000006" }]
    })
}

struct Device {
    engine: Arc<SyncEngine>,
    dir: PathBuf,
}

async fn new_device(base_url: &str, tag: &str) -> Result<Device> {
    let dir = device_dir(tag);
    let settings = SettingsStore::open(&dir.join("settings.json"), settings_seed(base_url)).await?;
    let db = Db::open(&dir.join("longwave.sqlite"))?;
    let engine = Arc::new(SyncEngine::new(
        db,
        settings,
        dir.join("files"),
        dir.join("livesync"),
    ));
    Ok(Device { engine, dir })
}

fn put_conv(db: &Db, id: &str, title: &str, updated_at: i64) {
    let full = ConversationFull {
        base: ConversationRow {
            id: id.into(),
            assistant_id: "a1".into(),
            title: title.into(),
            is_pinned: false,
            folder_id: None,
            created_at: 1,
            updated_at,
        },
        config: "{}".into(),
    };
    let nodes = vec![NodeRow {
        id: format!("{id}-n1"),
        conversation_id: id.into(),
        node_index: 0,
        select_index: 0,
        messages: r#"[{"id":"m1","role":"user","content":[{"type":"text","text":"hi"}]}]"#.into(),
    }];
    db.save_conversation(&full, &nodes).unwrap();
}

fn store_keys(store: &Store, prefix: &str) -> Vec<String> {
    let mut ks: Vec<String> = store
        .lock()
        .unwrap()
        .keys()
        .filter(|k| k.starts_with(prefix))
        .cloned()
        .collect();
    ks.sort();
    ks
}

fn get_obj(store: &Store, key: &str) -> Option<Vec<u8>> {
    store.lock().unwrap().get(key).cloned()
}

// ---------------------------------------------------------------------------
// 主闭环
// ---------------------------------------------------------------------------

#[tokio::test]
async fn full_round_push_pull_conflict_zero_change() -> Result<()> {
    let (base_url, store) = start_fake_dav().await;
    let a = new_device(&base_url, "a").await?;
    let db_a = a.engine.db.clone();
    put_conv(&db_a, "c1", "A 的世界", 100);
    // 附件：元数据 + 原始字节
    std::fs::create_dir_all(a.dir.join("files/upload")).unwrap();
    std::fs::write(a.dir.join("files/upload/f.bin"), b"binary-content").unwrap();
    db_a.insert_managed_file(&ManagedFileRow {
        id: 0,
        folder: "upload".into(),
        relative_path: "upload/f.bin".into(),
        display_name: "f.bin".into(),
        mime_type: "application/octet-stream".into(),
        size_bytes: 14,
        created_at: 1,
        updated_at: 100,
    })?;

    // ---- 首轮：A 全量推 ----
    let (pushed, pulled, deleted) = a.engine.sync_once(true).await?.unwrap();
    assert!(pulled == 0 && deleted == 0 && pushed >= 4, "pushed={pushed}");
    let keys = store_keys(&store, "live/");
    assert!(keys.contains(&"live/manifest.json".to_string()));
    assert!(keys.contains(&"live/settings.json".to_string()));
    assert!(keys.contains(&"live/conversations/c1.json".to_string()));
    assert!(keys.contains(&"live/files.json".to_string()));
    assert!(keys.contains(&"live/files/upload/f.bin".to_string()));

    // settings 对象里绝不能有凭据面
    let remote_settings: Value =
        serde_json::from_slice(&get_obj(&store, "live/settings.json").unwrap())?;
    assert!(remote_settings.get("stationConfig").is_none());
    assert_eq!(remote_settings["desktopThemeMode"], json!("SYSTEM"));

    // ---- 新设备 B：全量拉 ----
    let b = new_device(&base_url, "b").await?;
    let (p2, q2, _d2) = b.engine.sync_once(true).await?.unwrap();
    assert_eq!(p2, 0);
    // settings 双端种子等价（去 stationConfig 后 hash 相同）不算变更；folders 空表同理。
    // 实际应拉：会话对象 + files.json + 附件字节
    assert!(q2 >= 3, "pulled={q2}");
    assert!(b.engine.db.get_conversation("c1")?.is_some());
    assert_eq!(b.engine.db.load_nodes("c1")?.len(), 1);
    assert_eq!(
        std::fs::read(b.dir.join("files/upload/f.bin"))?,
        b"binary-content"
    );
    assert!(b.engine.db.get_managed_file_by_path("upload/f.bin")?.is_some());
    // 凭据面：B 拉了远端 settings 后 stationConfig 必须还在
    let snap = b.engine.settings.snapshot();
    assert_eq!(snap["stationConfig"]["token"], json!("test-token"));

    // ---- 冲突：A=200 先推，B=300 后推 → B 赢，A 拉回并把输家塞 conflicts/ ----
    put_conv(&db_a, "c1", "A2", 200);
    a.engine.sync_once(true).await?; // A2 上去了
    let db_b = b.engine.db.clone();
    put_conv(&db_b, "c1", "B2", 300);
    let (p3, q3, _) = b.engine.sync_once(true).await?.unwrap();
    assert!(p3 >= 1, "B 应把赢家推上去");
    assert_eq!(q3, 0);
    let conflicts = store_keys(&store, "live/conflicts/conversations/c1.json@");
    assert!(!conflicts.is_empty(), "输家副本应进 conflicts/");
    let victim: Value = serde_json::from_slice(&get_obj(&store, &conflicts[0]).unwrap())?;
    assert_eq!(victim["conversation"]["title"], json!("A2"));

    // A 下一轮发现远端变了 → 拉回 B2
    a.engine.sync_once(true).await?;
    let full = db_a.get_conversation("c1")?.unwrap();
    assert_eq!(full.base.title, "B2");
    assert_eq!(full.base.updated_at, 300);

    // ---- 零变更周期：不推不拉、manifest 字节不动 ----
    let manifest_before = get_obj(&store, "live/manifest.json").unwrap();
    let (p4, q4, d4) = a.engine.sync_once(true).await?.unwrap();
    assert_eq!((p4, q4, d4), (0, 0, 0));
    let manifest_after = get_obj(&store, "live/manifest.json").unwrap();
    assert_eq!(manifest_before, manifest_after, "零变更周期绝不写 manifest");

    // 收尾：删会话 → 另一设备感知删除
    a.engine.db.delete_conversation("c1")?;
    a.engine.sync_once(true).await?;
    b.engine.sync_once(true).await?;
    assert!(b.engine.db.get_conversation("c1")?.is_none());

    // 清盘（临时目录不跨重启）
    let _ = std::fs::remove_dir_all(Path::new(&a.dir));
    let _ = std::fs::remove_dir_all(Path::new(&b.dir));
    Ok(())
}

#[tokio::test]
async fn auth_failure_surfaces_in_status() -> Result<()> {
    let (base_url, _store) = start_fake_dav().await;
    let dir = device_dir("auth");
    let seed = json!({
        "stationConfig": { "enabled": true, "baseUrl": base_url, "token": "wrong-token" },
        "webDavConfig": { "liveSyncEnabled": true, "items": ["SETTINGS"] }
    });
    let settings = SettingsStore::open(&dir.join("settings.json"), seed).await?;
    let db = Db::open(&dir.join("longwave.sqlite"))?;
    let engine = Arc::new(SyncEngine::new(db, settings, dir.join("files"), dir.join("livesync")));
    let r = engine.sync_once(true).await;
    assert!(r.is_err());
    let st = engine.status_snapshot();
    assert_eq!(st.phase, "error");
    assert!(st.last_error.as_deref().unwrap().contains("auth"));
    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}
