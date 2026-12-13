//! #8 复现测试：manifest 损坏 → 跨设备级联删除
//!
//! 事故链（全部由现有代码路径触发，无人工干预）：
//! 1. 设备 A 推 c1/c2 到电台，manifest 正常记录。
//! 2. 设备 B 加入，全量拉取，两端基线都有 c1/c2。
//! 3. 电台侧 manifest.json 损坏（截断写/半写——无 CAS 的并发写或存储事故都可能造成）。
//! 4. B 下一轮：serde 解析失败被静默当空 manifest（sync.rs unwrap_or_else → Manifest::empty）
//!    → c1/c2 变成「远端删除」（rm=None, lb=Some）→ B 删掉自己本地副本，
//!    且新 manifest 的 objects=converged 里没有 c1/c2 → **索引层抹掉全部会话**。
//! 5. A 下一轮：manifest 里没有 c1/c2 → 同样判定「远端删除」→ A 的本地副本也被删。
//!    级联完成：所有先前记录在每台设备上消失。
//! 6. 但原始字节 live/conversations/c*.json 仍躺在电台上（孤儿对象，可恢复）——
//!    证明这是索引事故而非数据事故。

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use anyhow::Result;
use axum::extract::State;
use axum::http::{header, HeaderMap, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Router;
use lw_core::db::{ConversationFull, ConversationRow, Db, NodeRow};
use lw_core::sync::SyncEngine;
use lw_core::SettingsStore;
use serde_json::{json, Value};

// ---------------------------------------------------------------------------
// 假 station /dav（与 livesync_round.rs 同款）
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
    let app = Router::new().fallback(dav_handler).with_state(store.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (format!("http://{addr}"), store)
}

// ---------------------------------------------------------------------------
// 设备脚手架（与 livesync_round.rs 同款）
// ---------------------------------------------------------------------------

fn device_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lw-cascade-{tag}-{}", uuid::Uuid::new_v4()));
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

fn get_obj(store: &Store, key: &str) -> Option<Vec<u8>> {
    store.lock().unwrap().get(key).cloned()
}

fn manifest_objects(store: &Store) -> Vec<String> {
    let bytes = get_obj(store, "live/manifest.json").expect("manifest exists");
    let m: Value = serde_json::from_slice(&bytes).expect("manifest parses");
    m["objects"]
        .as_object()
        .map(|o| o.keys().cloned().collect())
        .unwrap_or_default()
}

// ---------------------------------------------------------------------------
// 级联复现
// ---------------------------------------------------------------------------

/// #8 复现用例（修复前绿=复现成功）：修复落地后本用例转红是预期行为——
/// 断言的是旧 bug 行为（损坏 manifest 当空索引→级联删除）。留档取证，勿删。
/// 修复后的安全断言版见 sync_guards.rs（长期门禁）。
#[ignore = "#8 复现留档：修复后预期红（round 现在会中止而非级联删除），安全断言见 sync_guards.rs"]
#[tokio::test]
async fn corrupt_manifest_cascades_deletes_everywhere() -> Result<()> {
    let (base_url, store) = start_fake_dav().await;

    // ---- 1. A 推 c1/c2 ----
    let a = new_device(&base_url, "a").await?;
    let db_a = a.engine.db.clone();
    put_conv(&db_a, "c1", "C1", 100);
    put_conv(&db_a, "c2", "C2", 101);
    a.engine.sync_once(true).await?.unwrap();
    let objs = manifest_objects(&store);
    assert!(objs.contains(&"conversations/c1.json".to_string()));
    assert!(objs.contains(&"conversations/c2.json".to_string()));

    // ---- 2. B 加入，全量拉 ----
    let b = new_device(&base_url, "b").await?;
    let db_b = b.engine.db.clone();
    b.engine.sync_once(true).await?.unwrap();
    assert!(db_b.get_conversation("c1")?.is_some());
    assert!(db_b.get_conversation("c2")?.is_some());

    // ---- 3. 电台侧事故：manifest.json 损坏（截断写） ----
    store.lock().unwrap().insert(
        "live/manifest.json".to_string(),
        b"{\"revision\": 7, \"obj".to_vec(),
    );

    // ---- 4. B 下一轮：解析失败静默当空 → 自删 c1/c2 + 重写 manifest 抹掉会话索引 ----
    let (_p, _q, d_b) = b.engine.sync_once(true).await?.unwrap();
    assert!(d_b >= 2, "B 应把 c1/c2 当「远端删除」自删，deleted={d_b}");
    assert!(
        db_b.get_conversation("c1")?.is_none(),
        "B 本地 c1 被误删（#8 第一环）"
    );
    assert!(db_b.get_conversation("c2")?.is_none());
    let objs2 = manifest_objects(&store);
    assert!(
        !objs2.contains(&"conversations/c1.json".to_string()),
        "损坏后 B 重写的 manifest 抹掉了全部会话索引：{objs2:?}"
    );
    assert!(
        get_obj(&store, "live/conversations/c1.json").is_some(),
        "原始字节应仍在电台（孤儿对象，数据可恢复——证明是索引事故不是数据事故）"
    );

    // ---- 5. A 下一轮：manifest 没 c1/c2 → 「远端删除」→ A 本地也删 → 级联完成 ----
    let (_p2, _q2, d_a) = a.engine.sync_once(true).await?.unwrap();
    assert!(d_a >= 2, "A 应级联删除 c1/c2，deleted={d_a}");
    assert!(
        db_a.get_conversation("c1")?.is_none(),
        "#8 复现：A 的先前记录被跨设备级联删除"
    );
    assert!(db_a.get_conversation("c2")?.is_none());

    // ---- 6. 收尾：孤儿字节还在（恢复路径存在） ----
    assert!(get_obj(&store, "live/conversations/c1.json").is_some());
    assert!(get_obj(&store, "live/conversations/c2.json").is_some());

    let _ = std::fs::remove_dir_all(&a.dir);
    let _ = std::fs::remove_dir_all(&b.dir);
    Ok(())
}

/// #8 正主指纹复现（2026-12-13 Buliugu 实测数字：13P 弹窗「推送0接收0删除0」→
/// 15U 弹窗「推送0接收0删除21」）：
///
/// 1. A（15U 角色）推 c1..c3；B（13P 角色）先同步过一轮建立基线（会话尚不存在）。
/// 2. 电台侧会话**正文**丢失（命名空间漂移/存储事故——manifest 条目还在，字节 404）。
/// 3. B 下一轮：c1..c3 走「远端独有→拉」分支（lm=None, lb=None, rm=Some），
///    正文 404 → `if let Some(bytes)` 不兜底 → 不进 converged → **静默出索引**；
///    聚合对象 hash 未变 → 推送0/接收0/删除0 —— **损害完全隐形**（changed=true 仍重写 manifest）。
/// 4. A 下一轮：manifest 没 c1..c3 + 基线有 + 本地有 → 「远端删除」→ 删本地 ×3。
///
/// 与上一个测试（manifest 整体损坏）同根：converged-only 重写 + 删除无守卫；
/// 区别在触发器是「条目在正文 404」，即大肥鱼列的窟窿 (b)。
/// #8 复现用例（修复前绿=复现成功）：修复落地后本用例转红是预期行为——
/// 断言的是旧 bug 行为（404 正文条目被静默踢出 manifest）。留档取证，勿删。
/// 修复后的安全断言版见 sync_guards.rs（长期门禁）。
#[ignore = "#8 复现留档：修复后预期红（404 正文条目现在保留在索引中），安全断言见 sync_guards.rs"]
#[tokio::test]
async fn phantom_entries_silent_wipe() -> Result<()> {
    let (base_url, store) = start_fake_dav().await;

    // ---- 1. B 先同步（空电台）建立基线；A 后推 c1..c3 ----
    let b = new_device(&base_url, "ph-b").await?;
    b.engine.sync_once(true).await?.unwrap(); // B 推聚合对象，建基线

    let a = new_device(&base_url, "a").await?;
    let db_a = a.engine.db.clone();
    put_conv(&db_a, "c1", "C1", 100);
    put_conv(&db_a, "c2", "C2", 101);
    put_conv(&db_a, "c3", "C3", 102);
    a.engine.sync_once(true).await?.unwrap(); // A 推 3 条会话 + 聚合
    let objs = manifest_objects(&store);
    assert_eq!(
        objs.iter().filter(|k| k.starts_with("conversations/")).count(),
        3
    );

    // ---- 2. 正文丢失事故：manifest 条目保留，字节 404 ----
    for id in ["c1", "c2", "c3"] {
        store
            .lock()
            .unwrap()
            .remove(&format!("live/conversations/{id}.json"));
    }

    // ---- 3. B 的轮次：隐形损害 —— 0/0/0，但 manifest 已被重写、会话出索引 ----
    let (p_b, q_b, d_b) = b.engine.sync_once(true).await?.unwrap();
    assert_eq!(
        (p_b, q_b, d_b),
        (0, 0, 0),
        "#8 指纹：损害轮弹窗必须全是 0（实际 {p_b}/{q_b}/{d_b}）"
    );
    let objs2 = manifest_objects(&store);
    assert!(
        !objs2.iter().any(|k| k.starts_with("conversations/")),
        "404 正文的条目被静默踢出 manifest：{objs2:?}"
    );

    // ---- 4. A 的轮次：「远端删除」→ 本地硬删 ×3（= 15U 的「删除21」）----
    let (_p_a, _q_a, d_a) = a.engine.sync_once(true).await?.unwrap();
    assert_eq!(d_a, 3, "A 应把 c1..c3 当远端删除硬删本地");
    assert!(db_a.get_conversation("c1")?.is_none(), "#8 复现：A 的记录被删");
    assert!(db_a.get_conversation("c2")?.is_none());
    assert!(db_a.get_conversation("c3")?.is_none());

    let _ = std::fs::remove_dir_all(&a.dir);
    let _ = std::fs::remove_dir_all(&b.dir);
    Ok(())
}
