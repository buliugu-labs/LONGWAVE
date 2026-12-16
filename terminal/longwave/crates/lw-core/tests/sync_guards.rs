//! #8 修复回归测试（sync.rs 修复项 a/b/c/d/e/f/g 的安全断言版）
//!
//! 与 manifest_corruption_cascade.rs（复现用例）的关系：
//! 复现用例断言的是「旧行为会删库」，修复生效后它们会转红（已 #[ignore] 留档）；
//! 本文件断言「修复后不再发生删除事故」，是长期门禁。
//!
//! 场景覆盖：
//! 1. corrupt_manifest_aborts_round_and_saves_everyone —— (c) 解析失败中止本轮，级联在第一环断掉
//!    + (f) manifest writer = 持久化 device-id（OS 前缀，取证可用）
//! 2. body_404_keeps_manifest_entries —— (b) 条目在、正文 404 → 索引条目保留（#8 直接触发器）
//! 3. manifest_404_with_nonempty_baseline_refuses_merge —— (e) 404+非空基线拒绝破坏性合并；
//!    空基线 404 = 合法首连，照常放行
//! 4. bulk_remote_delete_quarantines_before_local_delete —— (d) 一轮远端删除 ≥ 阈值 →
//!    隔离区导出字节后再删；< 阈值直删（对照）
//! 5. items_shrink_does_not_propagate_deletes —— (g) 同步范围外的「本地缺失」≠ 删除意图，
//!    items 缩圈不得 DELETE 传播（#8 相关洞）
//! 6. legitimate_local_delete_still_propagates —— (a) 回归：范围内真实本地删除仍正常传播，
//!    守卫不误伤
//! 7. old_database_spec_expands_to_settings_and_conversations —— #22 回归：老 WebDAV 表单
//!    DATABASE 口径展开为 SETTINGS+CONVERSATIONS，老设备设置/对话不漏同步；
//!    老口径本就带 FILES，files.json + files/<rel> 一并断言（大肥鱼建议补全）

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use anyhow::Result;
use axum::extract::State;
use axum::http::{header, HeaderMap, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Router;
use lw_core::db::{ConversationFull, ConversationRow, Db, ManagedFileRow, NodeRow};
use lw_core::sync::{load_or_create_device_id, SyncEngine, REMOTE_DELETE_QUARANTINE_THRESHOLD};
use lw_core::SettingsStore;
use serde_json::{json, Value};

// -----------------------------------------------------
// 假 station /dav（与 manifest_corruption_cascade.rs 同款）
// -----------------------------------------------------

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

// -----------------------------------------------------
// 设备脚手架
// -----------------------------------------------------

fn device_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lw-guards-{tag}-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(dir.join("files")).unwrap();
    dir
}

fn settings_seed(base_url: &str, items: &[&str]) -> Value {
    json!({
        "stationConfig": { "enabled": true, "baseUrl": base_url, "token": "test-token" },
        "webDavConfig": {
            "enabled": true,
            "items": items,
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
    new_device_items(base_url, tag, &["SETTINGS", "CONVERSATIONS", "FILES"]).await
}

async fn new_device_items(base_url: &str, tag: &str, items: &[&str]) -> Result<Device> {
    let dir = device_dir(tag);
    let settings =
        SettingsStore::open(&dir.join("settings.json"), settings_seed(base_url, items)).await?;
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

fn manifest_value(store: &Store) -> Value {
    let bytes = get_obj(store, "live/manifest.json").expect("manifest exists");
    serde_json::from_slice(&bytes).expect("manifest parses")
}

fn manifest_objects(store: &Store) -> Vec<String> {
    let m = manifest_value(store);
    m["objects"]
        .as_object()
        .map(|o| o.keys().cloned().collect())
        .unwrap_or_default()
}

fn walk_files(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(rd) = std::fs::read_dir(root) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                out.extend(walk_files(&p));
            } else {
                out.push(p);
            }
        }
    }
    out
}

fn cleanup(devices: Vec<&Device>) {
    for d in devices {
        let _ = std::fs::remove_dir_all(&d.dir);
    }
}

// -----------------------------------------------------
// 1. (c)+(f)：manifest 损坏 → 中止本轮，级联断掉；writer 可取证
// -----------------------------------------------------

#[tokio::test]
async fn corrupt_manifest_aborts_round_and_saves_everyone() -> Result<()> {
    let (base_url, store) = start_fake_dav().await;

    // A 推 c1/c2，B 全量拉——两端都有记录
    let a = new_device(&base_url, "cg-a").await?;
    let db_a = a.engine.db.clone();
    put_conv(&db_a, "c1", "C1", 100);
    put_conv(&db_a, "c2", "C2", 101);
    a.engine.sync_once(true).await?.unwrap();

    // (f) manifest writer = 持久化 device-id（OS 前缀，跨进程稳定，取证可用）
    let writer = manifest_value(&store)["writer"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert_eq!(
        writer,
        load_or_create_device_id(&a.dir.join("livesync")),
        "manifest writer 必须等于本设备持久化 device-id"
    );
    assert!(
        writer.starts_with(&format!("{}-", std::env::consts::OS)),
        "device_id 前缀应为 OS 名（旧版硬编码 win-），实际: {writer}"
    );

    let b = new_device(&base_url, "cg-b").await?;
    let db_b = b.engine.db.clone();
    b.engine.sync_once(true).await?.unwrap();
    assert!(db_b.get_conversation("c1")?.is_some());
    assert!(db_b.get_conversation("c2")?.is_some());

    // 事故：电台侧 manifest 损坏（截断写）
    let corrupt = b"{\"revision\": 7, \"obj".to_vec();
    store
        .lock()
        .unwrap()
        .insert("live/manifest.json".to_string(), corrupt.clone());

    // B 的轮次：必须报错中止——不再静默当空 manifest
    let r_b = b.engine.sync_once(true).await;
    assert!(
        r_b.is_err(),
        "manifest 解析失败必须中止本轮（#8 根因 c），实际结果: {r_b:?}"
    );
    assert!(
        db_b.get_conversation("c1")?.is_some(),
        "B 本地记录不得被误删"
    );
    assert!(db_b.get_conversation("c2")?.is_some());
    assert_eq!(
        get_obj(&store, "live/manifest.json").unwrap(),
        corrupt,
        "损坏的 manifest 不得被覆盖（覆盖=毁掉取证现场）"
    );
    let st = b.engine.status_snapshot();
    assert_eq!(st.phase, "error");
    assert!(
        st.last_error.as_deref().unwrap_or("").contains("manifest"),
        "错误必须浮出状态面: {:?}",
        st.last_error
    );

    // A 的轮次：同样中止——级联在第一环断掉，两端记录俱在
    let r_a = a.engine.sync_once(true).await;
    assert!(r_a.is_err());
    assert!(
        db_a.get_conversation("c1")?.is_some(),
        "#8 级联不得完成（修复后损坏 manifest 根本走不到删除分支）"
    );
    assert!(db_a.get_conversation("c2")?.is_some());

    cleanup(vec![&a, &b]);
    Ok(())
}

// -----------------------------------------------------
// 2. (b)：条目在、正文 404（命名空间漂移）→ 索引条目保留
// -----------------------------------------------------

#[tokio::test]
async fn body_404_keeps_manifest_entries() -> Result<()> {
    let (base_url, store) = start_fake_dav().await;

    // B 先同步建立基线；A 推 c1..c3
    let b = new_device(&base_url, "c404-b").await?;
    b.engine.sync_once(true).await?.unwrap();
    let a = new_device(&base_url, "c404-a").await?;
    let db_a = a.engine.db.clone();
    put_conv(&db_a, "c1", "C1", 100);
    put_conv(&db_a, "c2", "C2", 101);
    put_conv(&db_a, "c3", "C3", 102);
    a.engine.sync_once(true).await?.unwrap();
    assert_eq!(
        manifest_objects(&store)
            .iter()
            .filter(|k| k.starts_with("conversations/"))
            .count(),
        3
    );

    // 命名空间漂移事故：manifest 条目保留，正文字节 404
    for id in ["c1", "c2", "c3"] {
        store
            .lock()
            .unwrap()
            .remove(&format!("live/conversations/{id}.json"));
    }

    // B 的轮次：弹窗指纹仍是 0/0/0（损害隐形），但索引一条都不能少
    let (p, q, d) = b.engine.sync_once(true).await?.unwrap();
    assert_eq!(
        (p, q, d),
        (0, 0, 0),
        "#8 指纹：损害轮计数器应仍是 0/0/0（实际 {p}/{q}/{d}）"
    );
    let objs = manifest_objects(&store);
    for id in ["c1", "c2", "c3"] {
        assert!(
            objs.contains(&format!("conversations/{id}.json")),
            "404 正文的条目必须保留在索引（修复 b）: {objs:?}"
        );
    }

    // A 的轮次：记录依然完好——#8 直接触发器被堵死
    a.engine.sync_once(true).await?.unwrap();
    assert!(db_a.get_conversation("c1")?.is_some());
    assert!(db_a.get_conversation("c2")?.is_some());
    assert!(db_a.get_conversation("c3")?.is_some());

    cleanup(vec![&a, &b]);
    Ok(())
}

// -----------------------------------------------------
// 3. (e)：manifest 404 + 基线非空 → 拒绝破坏性合并；空基线 404 = 合法首连
// -----------------------------------------------------

#[tokio::test]
async fn manifest_404_with_nonempty_baseline_refuses_merge() -> Result<()> {
    let (base_url, store) = start_fake_dav().await;

    // B 首连（空电台）：manifest 404 + 空基线 = 合法，推聚合对象建基线
    let b = new_device(&base_url, "c404e-b").await?;
    b.engine.sync_once(true).await?.unwrap();
    assert!(get_obj(&store, "live/manifest.json").is_some());

    // 事故：manifest 没了（存储目录被切换/被清），本地基线非空
    store.lock().unwrap().remove("live/manifest.json");
    let r = b.engine.sync_once(true).await;
    assert!(
        r.is_err(),
        "manifest 404 + 非空基线必须拒绝破坏性合并（修复 e）"
    );
    // 本地基线未被污染
    let bl: Value = serde_json::from_slice(&std::fs::read(b.dir.join("livesync/baseline.json"))?)?;
    assert!(
        !bl["objects"]
            .as_object()
            .map(|o| o.is_empty())
            .unwrap_or(true),
        "基线不得被清空"
    );
    // 电台侧：拒绝合并就不许写任何东西
    assert!(
        get_obj(&store, "live/manifest.json").is_none(),
        "拒绝合并的轮次不得写电台"
    );

    // 对照：全新设备（空基线）遇到 404 = 首连，照常放行
    let c = new_device(&base_url, "c404e-c").await?;
    let rc = c
        .engine
        .sync_once(true)
        .await
        .expect("空基线 + 404 = 首连，必须正常");
    assert!(rc.is_some());
    assert!(get_obj(&store, "live/manifest.json").is_some());

    cleanup(vec![&b, &c]);
    Ok(())
}

// -----------------------------------------------------
// 4. (d)：一轮「远端删除」≥ 阈值 → 隔离区导出后再删；< 阈值直删
// -----------------------------------------------------

#[tokio::test]
async fn bulk_remote_delete_quarantines_before_local_delete() -> Result<()> {
    let (base_url, store) = start_fake_dav().await;

    // A 推 6 条会话；B 全量拉（本地 + 基线都有）
    let a = new_device(&base_url, "cq-a").await?;
    let db_a = a.engine.db.clone();
    for i in 0..6 {
        put_conv(&db_a, &format!("c{i}"), &format!("C{i}"), 100 + i);
    }
    a.engine.sync_once(true).await?.unwrap();
    let b = new_device(&base_url, "cq-b").await?;
    let db_b = b.engine.db.clone();
    b.engine.sync_once(true).await?.unwrap();
    for i in 0..6 {
        assert!(db_b.get_conversation(&format!("c{i}"))?.is_some());
    }

    // 事故变体：manifest 变成「合法但空」（可解析）——(c) 拦不住这种，(d) 兜底
    let empty = json!({ "version": 1, "revision": 99, "updatedAt": 1, "writer": "x", "objects": {} });
    store
        .lock()
        .unwrap()
        .insert("live/manifest.json".to_string(), serde_json::to_vec(&empty).unwrap());

    let (_p, _q, d) = b.engine.sync_once(true).await?.unwrap();
    assert_eq!(
        d as usize,
        REMOTE_DELETE_QUARANTINE_THRESHOLD + 1,
        "6 条 ≥ 阈值，应全部按远端删除计"
    );
    for i in 0..6 {
        assert!(db_b
            .get_conversation(&format!("c{i}"))?
            .is_none());
    }
    // 隔离区：6 份完整 JSON，字节可恢复
    let qroot = b.dir.join("livesync/quarantine/deleted-remote");
    let files = walk_files(&qroot);
    assert_eq!(files.len(), 6, "隔离区应有 6 份字节: {files:?}");
    for f in &files {
        let v: Value = serde_json::from_slice(&std::fs::read(f)?)?;
        let title = v["conversation"]["title"].as_str().unwrap_or_default();
        assert!(
            title.starts_with('C'),
            "隔离区字节应含完整会话（标题可読）: {title}"
        );
        assert!(v["nodes"].as_array().map(|a| !a.is_empty()).unwrap_or(false));
    }
    // A 还没同步，记录完好
    assert!(db_a.get_conversation("c0")?.is_some());
    cleanup(vec![&a, &b]);

    // 阈值以下对照：3 条直删，不进隔离区
    let (base2, store2) = start_fake_dav().await;
    let a2 = new_device(&base2, "cq-a2").await?;
    let db_a2 = a2.engine.db.clone();
    for i in 0..3 {
        put_conv(&db_a2, &format!("d{i}"), &format!("D{i}"), 200 + i);
    }
    a2.engine.sync_once(true).await?.unwrap();
    let b2 = new_device(&base2, "cq-b2").await?;
    let db_b2 = b2.engine.db.clone();
    b2.engine.sync_once(true).await?.unwrap();
    let empty2 = json!({ "version": 1, "revision": 99, "updatedAt": 1, "writer": "x", "objects": {} });
    store2
        .lock()
        .unwrap()
        .insert("live/manifest.json".to_string(), serde_json::to_vec(&empty2).unwrap());
    let (_p2, _q2, d2) = b2.engine.sync_once(true).await?.unwrap();
    assert_eq!(d2, 3);
    assert!(db_b2.get_conversation("d0")?.is_none());
    let q2 = b2.dir.join("livesync/quarantine/deleted-remote");
    assert!(
        walk_files(&q2).is_empty(),
        "< 阈值应直删本地，不进隔离区"
    );
    cleanup(vec![&a2, &b2]);
    Ok(())
}

// -----------------------------------------------------
// 5. (g)：items 缩圈不得把范围外对象 DELETE 传播出电台
// -----------------------------------------------------

#[tokio::test]
async fn items_shrink_does_not_propagate_deletes() -> Result<()> {
    let (base_url, store) = start_fake_dav().await;

    // A（全范围）推 c1/c2
    let a = new_device(&base_url, "cs-a").await?;
    let db_a = a.engine.db.clone();
    put_conv(&db_a, "c1", "C1", 100);
    put_conv(&db_a, "c2", "C2", 101);
    a.engine.sync_once(true).await?.unwrap();

    // B：范围只勾 SETTINGS+FILES（13P 的实际配置），且 B 库里恰好有 c1
    let b = new_device_items(&base_url, "cs-b", &["SETTINGS", "FILES"]).await?;
    let db_b = b.engine.db.clone();
    put_conv(&db_b, "c1", "C1-B", 50);
    // 第一轮：c1/c2 走「远端独有→拉」（既有行为，apply 侧无 items 守卫）
    b.engine.sync_once(true).await?.unwrap();
    // 第二轮：会话在 B 范围外 → lm=None、lb=Some——
    // 无守卫时会判「本地删除」→ DELETE 把 c1/c2/folders.json 传播出电台（#8 相关洞）
    let (_p, _q, d) = b.engine.sync_once(true).await?.unwrap();
    assert_eq!(d, 0, "范围外缺失不得当作本地删除");
    assert!(
        get_obj(&store, "live/conversations/c1.json").is_some(),
        "items 缩圈不得 DELETE 电台会话（修复 g）"
    );
    assert!(get_obj(&store, "live/conversations/c2.json").is_some());
    let objs = manifest_objects(&store);
    assert!(
        objs.contains(&"conversations/c1.json".to_string()),
        "索引不得被缩圈设备抹掉: {objs:?}"
    );
    assert!(objs.contains(&"conversations/c2.json".to_string()));
    assert!(db_a.get_conversation("c1")?.is_some(), "A 的记录不受影响");

    cleanup(vec![&a, &b]);
    Ok(())
}

// -----------------------------------------------------
// 6. (a) 回归：范围内真实本地删除仍正常传播（守卫不误伤）
// -----------------------------------------------------

#[tokio::test]
async fn legitimate_local_delete_still_propagates() -> Result<()> {
    let (base_url, store) = start_fake_dav().await;

    let a = new_device(&base_url, "cl-a").await?;
    let db_a = a.engine.db.clone();
    put_conv(&db_a, "c1", "C1", 100);
    a.engine.sync_once(true).await?.unwrap();
    let b = new_device(&base_url, "cl-b").await?;
    let db_b = b.engine.db.clone();
    b.engine.sync_once(true).await?.unwrap();
    assert!(db_b.get_conversation("c1")?.is_some());

    // B 用户真删 c1（范围内本地删除）→ 必须正常传播
    db_b.delete_conversation("c1")?;
    let (_p, _q, d) = b.engine.sync_once(true).await?.unwrap();
    assert_eq!(d, 1, "范围内真实本地删除应 DELETE 电台对象");
    assert!(
        get_obj(&store, "live/conversations/c1.json").is_none(),
        "电台正文应被删除"
    );
    let objs = manifest_objects(&store);
    assert!(
        !objs.contains(&"conversations/c1.json".to_string()),
        "显式删除必须出索引（修复 a 的 explicit_deleted 路径）"
    );

    // A 下一轮：单条远端删除（< 阈值）→ 直删本地，合法传播不被守卫拦
    let (_pa, _qa, da) = a.engine.sync_once(true).await?.unwrap();
    assert_eq!(da, 1);
    assert!(
        db_a.get_conversation("c1")?.is_none(),
        "合法删除仍应跨设备传播"
    );

    cleanup(vec![&a, &b]);
    Ok(())
}

// -----------------------------------------------------
// 7. #22 回归：老 WebDAV 表单 DATABASE 口径 → 展开为 SETTINGS+CONVERSATIONS
//    （老设备 settings 里 items 仍是 ["DATABASE","FILES"]，设置/对话不得漏同步）
// -----------------------------------------------------

#[tokio::test]
async fn old_database_spec_expands_to_settings_and_conversations() -> Result<()> {
    let (base_url, store) = start_fake_dav().await;

    // 老设备形态：items 还是老口径 DATABASE + FILES
    // （default_settings.json 种子已改新口径，本测试守的是存量老配置的映射）
    let dev = new_device_items(&base_url, "cs-db-spec", &["DATABASE", "FILES"]).await?;
    let db = dev.engine.db.clone();
    put_conv(&db, "c-old", "老设备会话", 100);
    // FILES 断言的素材：managed_files 一行（files.json 来源）+ 磁盘真字节（files/<rel> 来源）
    db.upsert_managed_file(&ManagedFileRow {
        id: 1,
        folder: "upload".into(),
        relative_path: "upload/hi.txt".into(),
        display_name: "hi.txt".into(),
        mime_type: "text/plain".into(),
        size_bytes: 2,
        created_at: 1,
        updated_at: 2,
    })
    .unwrap();
    std::fs::create_dir_all(dev.dir.join("files").join("upload")).unwrap();
    std::fs::write(dev.dir.join("files").join("upload").join("hi.txt"), b"hi").unwrap();
    dev.engine.sync_once(true).await?.unwrap();

    let objs = manifest_objects(&store);
    assert!(
        objs.contains(&"settings.json".to_string()),
        "DATABASE 口径必须展开出 SETTINGS（设置进同步范围）: {objs:?}"
    );
    assert!(
        objs.iter().any(|k| k.starts_with("conversations/")),
        "DATABASE 口径必须展开出 CONVERSATIONS（会话进同步范围）: {objs:?}"
    );
    assert!(
        get_obj(&store, "live/settings.json").is_some(),
        "settings.json 正文必须上电台"
    );
    assert!(
        get_obj(&store, "live/conversations/c-old.json").is_some(),
        "会话正文必须上电台"
    );
    // FILES 原样透传：老口径带 FILES，files.json 与 files/<rel> 都不得丢
    assert!(
        objs.contains(&"files.json".to_string()),
        "FILES 口径必须同步附件元数据 files.json: {objs:?}"
    );
    assert!(
        objs.contains(&"files/upload/hi.txt".to_string()),
        "FILES 口径必须同步附件字节 files/<rel>: {objs:?}"
    );
    assert!(
        get_obj(&store, "live/files.json").is_some(),
        "files.json 正文必须上电台"
    );
    assert_eq!(
        get_obj(&store, "live/files/upload/hi.txt").as_deref(),
        Some(&b"hi"[..]),
        "附件字节必须原样上电台"
    );

    cleanup(vec![&dev]);
    Ok(())
}
