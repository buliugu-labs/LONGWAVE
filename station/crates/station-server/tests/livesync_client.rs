//! M6-b 集成测试：用**真实** LiveSync 客户端引擎（`lw_core::sync::SyncEngine`）
//! 跑真实 station（`/dav` 走 TCP + Bearer），验证数据面闭环：
//!
//! 首推 → 新设备全量拉取 → 冲突 updatedAt LWW + conflicts/ 落袋 →
//! 零变更周期不写 manifest → 删除传播 → manifest 原子写（tmp + MOVE）无残留。
//!
//! 与 lw-core 自带 `tests/livesync_round.rs` 的区别：那边是内存假 DAV；
//! 这里打的是 station 自己的 axum 路由 / 磁盘布局 / 鉴权，专门防「协议对拍绿、
//! 真服务端却接不上」的回归。

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Result;
use lw_core::SettingsStore;
use lw_core::db::{ConversationFull, ConversationRow, Db, ManagedFileRow, NodeRow};
use lw_core::sync::SyncEngine;
use serde_json::{Value, json};
use station_server::AppState;
use station_server::access_log::SyncAccessLog;
use station_server::dav::DavService;
use station_server::storage::StorageRoot;
use station_server::tokens::TokenStore;
use station_server::users::UserStore;
use tempfile::TempDir;

const USER: &str = "dev";
const TOKEN: &str = "lw_livesync_test_token";

struct Station {
    base_url: String,
    data_root: PathBuf,
    _dir: TempDir,
}

impl Station {
    /// 起一个真实 HTTP 服务；返回 `{baseUrl}`（客户端会自己拼 `/dav`）。
    async fn start() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let data_root = dir.path().join("data");
        std::fs::create_dir_all(&data_root).unwrap();

        let users = Arc::new(UserStore::load(dir.path().join("users.json")).unwrap());
        users.upsert(USER, "secret123", false).unwrap();
        let tokens = Arc::new(TokenStore::load(dir.path().join("tokens.json")).unwrap());
        tokens.add(USER, TOKEN, "livesync-test").unwrap();

        let dav = Arc::new(DavService::new(
            "/dav",
            users,
            tokens,
            Arc::new(SyncAccessLog::new("")),
            Arc::new(StorageRoot::new(&data_root)),
        ));
        let router = station_server::app(AppState {
            dav,
            admin: None,
            ai: None,
        });

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = axum::serve(listener, router).await;
        });

        Self {
            base_url: format!("http://{addr}"),
            data_root,
            _dir: dir,
        }
    }

    fn live_dir(&self) -> PathBuf {
        self.data_root.join(USER).join("live")
    }
}

struct Device {
    engine: Arc<SyncEngine>,
    _dir: TempDir,
}

impl Device {
    async fn new(base_url: &str) -> Result<Self> {
        let dir = tempfile::tempdir()?;
        std::fs::create_dir_all(dir.path().join("files"))?;
        let seed = json!({
            "stationConfig": {
                "enabled": true,
                "baseUrl": base_url,
                "token": TOKEN
            },
            "webDavConfig": {
                "enabled": true,
                "items": ["SETTINGS", "CONVERSATIONS", "FILES"],
                "syncIntervalMinutes": 5,
                "liveSyncEnabled": true
            },
            "desktopThemeMode": "SYSTEM",
            // 两端种子等价，只有业务对象参与同步
            "testDevice": "shared"
        });
        let settings = SettingsStore::open(&dir.path().join("settings.json"), seed).await?;
        let db = Db::open(&dir.path().join("longwave.sqlite"))?;
        let engine = Arc::new(SyncEngine::new(
            db,
            settings,
            dir.path().join("files"),
            dir.path().join("livesync"),
        ));
        Ok(Self { engine, _dir: dir })
    }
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

fn read(path: &Path) -> Option<Vec<u8>> {
    std::fs::read(path).ok()
}

/// 递归确认 live/ 下没有 PUT 临时文件残留（manifest 原子写必须收尾干净）。
fn assert_no_tmp_leftovers(live: &Path) {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, out);
            } else if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                if name.contains(".syncsrv-tmp") || name.contains(".tmp-") {
                    out.push(path);
                }
            }
        }
    }
    let mut leftovers = Vec::new();
    walk(live, &mut leftovers);
    assert!(
        leftovers.is_empty(),
        "temporary files left behind: {leftovers:?}"
    );
}

#[tokio::test]
async fn real_livesync_client_round_trips_against_station() -> Result<()> {
    let station = Station::start().await;
    let live = station.live_dir();

    // ---- 设备 A：首推（会话 + 附件 + settings/folders/files 整包对象）----
    let a = Device::new(&station.base_url).await?;
    let db_a = a.engine.db.clone();
    put_conv(&db_a, "c1", "A 的世界", 100);
    std::fs::create_dir_all(a._dir.path().join("files/upload"))?;
    std::fs::write(a._dir.path().join("files/upload/f.bin"), b"binary-content")?;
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

    let (pushed, pulled, deleted) = a.engine.sync_once(true).await?.unwrap();
    assert!(pushed >= 4, "pushed={pushed}");
    assert_eq!((pulled, deleted), (0, 0));

    // 服务端磁盘布局：per-user 隔离 + LiveSync v1 对象
    assert!(live.join("manifest.json").is_file());
    assert!(live.join("settings.json").is_file());
    assert!(live.join("conversations/c1.json").is_file());
    assert!(live.join("files.json").is_file());
    assert!(live.join("files/upload/f.bin").is_file());
    assert_no_tmp_leftovers(&live);

    // 凭据面绝不进同步对象
    let remote_settings: Value =
        serde_json::from_slice(&read(&live.join("settings.json")).unwrap())?;
    assert!(
        remote_settings.get("stationConfig").is_none(),
        "stationConfig 泄漏进 live/settings.json"
    );

    // ---- 设备 B：全量拉取 ----
    let b = Device::new(&station.base_url).await?;
    let (p2, q2, d2) = b.engine.sync_once(true).await?.unwrap();
    assert_eq!((p2, d2), (0, 0));
    assert!(q2 >= 3, "pulled={q2}");
    let conv = b.engine.db.get_conversation("c1")?.unwrap();
    assert_eq!(conv.base.title, "A 的世界");
    assert_eq!(b.engine.db.load_nodes("c1")?.len(), 1);
    assert_eq!(
        std::fs::read(b._dir.path().join("files/upload/f.bin"))?,
        b"binary-content"
    );
    assert!(
        b.engine
            .db
            .get_managed_file_by_path("upload/f.bin")?
            .is_some()
    );
    // B 的本地 stationConfig（token）必须还在
    assert_eq!(
        b.engine.settings.snapshot()["stationConfig"]["token"],
        json!(TOKEN)
    );

    // ---- 冲突：A=200 先推，B=300 后推 → B 赢，输家副本进 conflicts/ ----
    put_conv(&db_a, "c1", "A2", 200);
    a.engine.sync_once(true).await?;

    let db_b = b.engine.db.clone();
    put_conv(&db_b, "c1", "B2", 300);
    let (p3, q3, _) = b.engine.sync_once(true).await?.unwrap();
    assert!(p3 >= 1, "B 应把赢家推上去");
    assert_eq!(q3, 0);

    let conflicts_dir = live.join("conflicts/conversations");
    let conflict_name = std::fs::read_dir(&conflicts_dir)?
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .find(|n| n.starts_with("c1.json@"))
        .expect("输家副本应进 conflicts/");
    let victim: Value = serde_json::from_slice(&read(&conflicts_dir.join(conflict_name)).unwrap())?;
    assert_eq!(victim["conversation"]["title"], json!("A2"));

    // A 下一轮发现远端变了 → 拉回 B2
    a.engine.sync_once(true).await?;
    let full = db_a.get_conversation("c1")?.unwrap();
    assert_eq!(full.base.title, "B2");
    assert_eq!(full.base.updated_at, 300);
    assert_no_tmp_leftovers(&live);

    // ---- 零变更周期：不推不拉，manifest 字节不动 ----
    let manifest_before = read(&live.join("manifest.json")).unwrap();
    let (p4, q4, d4) = a.engine.sync_once(true).await?.unwrap();
    assert_eq!((p4, q4, d4), (0, 0, 0));
    let manifest_after = read(&live.join("manifest.json")).unwrap();
    assert_eq!(manifest_before, manifest_after, "零变更周期绝不写 manifest");

    // ---- 删除传播 ----
    a.engine.db.delete_conversation("c1")?;
    a.engine.sync_once(true).await?;
    b.engine.sync_once(true).await?;
    assert!(b.engine.db.get_conversation("c1")?.is_none());
    assert!(!live.join("conversations/c1.json").exists());

    Ok(())
}

#[tokio::test]
async fn bad_bearer_is_rejected_before_touching_storage() -> Result<()> {
    let station = Station::start().await;
    // 客户端 token 写错 → 同步失败，且服务端不落任何对象
    let dir = tempfile::tempdir()?;
    let seed = json!({
        "stationConfig": { "enabled": true, "baseUrl": station.base_url, "token": "wrong" },
        "webDavConfig": { "liveSyncEnabled": true, "items": ["SETTINGS"] }
    });
    let settings = SettingsStore::open(&dir.path().join("settings.json"), seed).await?;
    let db = Db::open(&dir.path().join("longwave.sqlite"))?;
    let engine = SyncEngine::new(
        db,
        settings,
        dir.path().join("files"),
        dir.path().join("livesync"),
    );
    assert!(engine.sync_once(true).await.is_err());
    assert!(!station.live_dir().join("settings.json").exists());
    Ok(())
}
