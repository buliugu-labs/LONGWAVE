//! 一次性导入器 + v1 schema 的 golden fixture 对拍测试。
//! fixture 来自真机 Kotlin 后端（tests/fixtures/kotlin/），开发铁律：
//! 每个实现必须对拍，禁止「看着 Kotlin 写的」。

use std::path::PathBuf;

use lw_core::db::{Db, ListFilter};
use lw_core::import::{import_legacy_db, parse_legacy_settings};
use rusqlite::Connection;

fn fixtures_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/kotlin")
}

fn temp_db_path(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join("longwave-test");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("lw_{name}.sqlite"));
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_file(format!("{}-wal", path.display()));
    let _ = std::fs::remove_file(format!("{}-shm", path.display()));
    path
}

#[test]
fn import_legacy_db_roundtrip_and_paged_fixture() {
    let fx = fixtures_dir();
    let legacy = fx.join("legacy.db");
    let target_path = temp_db_path("import_roundtrip");
    let target = Db::open(&target_path).unwrap();

    let stats = import_legacy_db(&legacy, &target).unwrap();
    assert_eq!(stats.conversations, 17, "legacy ConversationEntity 行数");
    assert_eq!(stats.message_nodes, 312, "legacy message_node 行数");
    assert_eq!(stats.folders, 0, "legacy 无文件夹（与 folders.json=[] 一致）");

    // 幂等保护：再导一次必须跳过且不清库
    let again = import_legacy_db(&legacy, &target).unwrap();
    assert_eq!(again.conversations, 0);
    assert_eq!(target.conversation_count().unwrap(), 17);

    // --- 分页语义对拍 conversations_paged.json（OfAssistant, offset=0, limit=5）---
    let fixture: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(fx.join("conversations_paged.json")).unwrap())
            .unwrap();
    let rows = target
        .list_conversations(
            &ListFilter::OfAssistant { assistant_id: "0950e2dc-9bd5-4801-afa3-aa887aa36b4e" },
            false,
            0,
            5,
        )
        .unwrap();
    assert_eq!(rows.len(), 5);
    for (i, item) in fixture["items"].as_array().unwrap().iter().enumerate() {
        let r = &rows[i];
        assert_eq!(r.id, item["id"].as_str().unwrap(), "第 {i} 条 id（排序=update_at DESC）");
        assert_eq!(r.title, item["title"].as_str().unwrap(), "第 {i} 条 title");
        assert_eq!(r.updated_at, item["updateAt"].as_i64().unwrap(), "第 {i} 条 updateAt");
        assert_eq!(r.created_at, item["createAt"].as_i64().unwrap(), "第 {i} 条 createAt");
        assert_eq!(r.is_pinned, item["isPinned"].as_bool().unwrap(), "第 {i} 条 isPinned");
        assert_eq!(
            r.folder_id.as_deref().map(|s| s.to_string()),
            item["folderId"].as_str().map(|s| s.to_string()),
            "第 {i} 条 folderId（'' 归一化为 None）"
        );
    }
    // nextOffset/hasMore 公式复核：fixture 是 5/limit=5 → 还有更多
    assert_eq!(fixture["nextOffset"].as_i64(), Some(5));
    assert_eq!(fixture["hasMore"].as_bool(), Some(true));

    // --- JSON blob 透传字节级对拍：直接从旧库逐行读，与新库比对 ---
    let legacy_ro = Connection::open_with_flags(
        &legacy,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_URI,
    )
    .unwrap();
    let mut stmt = legacy_ro
        .prepare("SELECT id, config FROM ConversationEntity WHERE config <> ''")
        .unwrap();
    let configs: Vec<(String, String)> = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    assert!(!configs.is_empty(), "fixture 库里应有非空 config");
    for (id, legacy_cfg) in &configs {
        let new_cfg: String = target
            .with_conn(|c| Ok(c.query_row("SELECT config FROM conversation WHERE id = ?1", [id], |r| r.get::<_, String>(0))?))
            .unwrap();
        assert_eq!(&new_cfg, legacy_cfg, "config 透传必须字节级一致 ({id})");
    }
    let mut stmt = legacy_ro
        .prepare("SELECT id, messages FROM message_node ORDER BY length(messages) DESC LIMIT 20")
        .unwrap();
    let nodes: Vec<(String, String)> = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    for (id, legacy_msgs) in &nodes {
        let new_msgs: String = target
            .with_conn(|c| Ok(c.query_row("SELECT messages FROM message_node WHERE id = ?1", [id], |r| r.get::<_, String>(0))?))
            .unwrap();
        assert_eq!(&new_msgs, legacy_msgs, "UIMessage 树透传必须字节级一致 ({id})");
    }

    let _ = std::fs::remove_file(&target_path);
}

#[test]
fn migrated_settings_tree_equals_kotlin_snapshot_fixture() {
    // 终极对拍：legacy pb 迁移结果 == 现网 Kotlin SSE settings 快照（语义等值）
    // 这是 web-ui 契约的核心保证：SSE settings 事件从 Rust 推出去必须和 Kotlin 一字不差地"语义相同"
    let fx = fixtures_dir();
    let pb = std::fs::read(fx.join("legacy_settings.pb")).unwrap();
    let migrated = lw_core::import::migrate_legacy_settings(&pb).unwrap();
    let snapshot: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(fx.join("settings_snapshot.json")).unwrap())
            .unwrap();
    assert_eq!(migrated, snapshot, "迁移树与现网快照存在差异，先跑 settings_diff 看差距");
}

#[test]
fn parse_legacy_settings_pb_shape() {
    let pb = std::fs::read(fixtures_dir().join("legacy_settings.pb")).unwrap();
    let tree = parse_legacy_settings(&pb).unwrap();
    let obj = tree.as_object().expect("root must be object");
    // 真机用户数据：theme_id=sakura、桌面关窗行为字段（snake→camel）
    assert_eq!(obj.get("themeId").and_then(|v| v.as_str()), Some("sakura"), "theme_id → themeId");
    assert!(obj.get("desktopCloseBehavior").is_some(), "desktop_close_behavior → desktopCloseBehavior");
    assert_eq!(obj.get("selectAssistant").and_then(|v| v.as_str()), Some("0950e2dc-9bd5-4801-afa3-aa887aa36b4e"),
        "select_assistant → selectAssistant（迁移时映射为 assistantId）");
    // providers 是 str 里塞 JSON 的 key，应被还原为数组
    assert!(obj.get("providers").map(|v| v.is_array()).unwrap_or(false), "providers 应还原为数组");
    assert!(obj.get("assistants").map(|v| v.is_array()).unwrap_or(false), "assistants 应还原为数组");
    // 总量级：Settings 树 ~百字段级，不该解析失败丢到只剩几个 key
    assert!(obj.len() > 40, "解析出的顶层 key 数量异常: {}", obj.len());
}
