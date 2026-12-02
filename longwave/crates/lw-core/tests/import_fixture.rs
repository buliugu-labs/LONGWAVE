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
    assert_eq!(
        stats.folders, 0,
        "legacy 无文件夹（与 folders.json=[] 一致）"
    );

    // 幂等保护：再导一次必须跳过且不清库
    let again = import_legacy_db(&legacy, &target).unwrap();
    assert_eq!(again.conversations, 0);
    assert_eq!(target.conversation_count().unwrap(), 17);

    // --- 分页语义对拍 conversations_paged.json（OfAssistant, offset=0, limit=5）---
    let fixture: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(fx.join("conversations_paged.json")).unwrap(),
    )
    .unwrap();
    let rows = target
        .list_conversations(
            &ListFilter::OfAssistant {
                assistant_id: "0950e2dc-9bd5-4801-afa3-aa887aa36b4e",
            },
            false,
            0,
            5,
        )
        .unwrap();
    assert_eq!(rows.len(), 5);
    for (i, item) in fixture["items"].as_array().unwrap().iter().enumerate() {
        let r = &rows[i];
        assert_eq!(
            r.id,
            item["id"].as_str().unwrap(),
            "第 {i} 条 id（排序=update_at DESC）"
        );
        assert_eq!(r.title, item["title"].as_str().unwrap(), "第 {i} 条 title");
        assert_eq!(
            r.updated_at,
            item["updateAt"].as_i64().unwrap(),
            "第 {i} 条 updateAt"
        );
        assert_eq!(
            r.created_at,
            item["createAt"].as_i64().unwrap(),
            "第 {i} 条 createAt"
        );
        assert_eq!(
            r.is_pinned,
            item["isPinned"].as_bool().unwrap(),
            "第 {i} 条 isPinned"
        );
        assert_eq!(
            r.folder_id.as_deref().map(|s| s.to_string()),
            item["folderId"].as_str().map(|s| s.to_string()),
            "第 {i} 条 folderId（'' 归一化为 None）"
        );
    }
    // nextOffset/hasMore 公式复核：fixture 是 5/limit=5 → 还有更多
    assert_eq!(fixture["nextOffset"].as_i64(), Some(5));
    assert_eq!(fixture["hasMore"].as_bool(), Some(true));

    // --- JSON blob 透传对拍：extra 列全默认的行必须字节级一致，否则比对信封内容 ---
    let legacy_ro = Connection::open_with_flags(
        &legacy,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_URI,
    )
    .unwrap();
    let mut stmt = legacy_ro
        .prepare(
            "SELECT id, config, suggestions, custom_system_prompt, mode_injection_ids, lorebook_ids, workspace_cwd \
             FROM ConversationEntity",
        )
        .unwrap();
    let configs: Vec<(String, String, String, String, String, String, String)> = stmt
        .query_map([], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
            ))
        })
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    assert!(!configs.is_empty(), "fixture 库里应有会话");
    let array_default = |s: &str| {
        serde_json::from_str::<Vec<serde_json::Value>>(s)
            .unwrap_or_default()
            .is_empty()
    };
    for (id, legacy_cfg, suggestions, custom, mode_ids, lorebook_ids, workspace_cwd) in &configs {
        let new_cfg: String = target
            .with_conn(|c| {
                Ok(
                    c.query_row("SELECT config FROM conversation WHERE id = ?1", [id], |r| {
                        r.get::<_, String>(0)
                    })?,
                )
            })
            .unwrap();
        let has_extra = !array_default(suggestions)
            || !custom.is_empty()
            || !array_default(mode_ids)
            || !array_default(lorebook_ids)
            || !workspace_cwd.is_empty();
        if !has_extra {
            let expected = if legacy_cfg.trim().is_empty() {
                "{}"
            } else {
                legacy_cfg.as_str()
            };
            assert_eq!(new_cfg, expected, "config 透传必须字节级一致 ({id})");
        } else {
            // 独立列折进了 ConversationExtra 信封：内容逐 key 语义对拍
            let envelope: serde_json::Value = serde_json::from_str(&new_cfg)
                .unwrap_or_else(|e| panic!("({id}) 信封不是合法 JSON: {e}"));
            let want: serde_json::Value = serde_json::from_str(suggestions).unwrap();
            assert_eq!(
                envelope["chatSuggestions"], want,
                "({id}) chatSuggestions 丢了独立列数据"
            );
            if !custom.is_empty() {
                assert_eq!(
                    envelope["customSystemPrompt"],
                    serde_json::Value::String(custom.clone()),
                    "({id}) customSystemPrompt"
                );
            }
            if !workspace_cwd.is_empty() {
                assert_eq!(
                    envelope["workspaceCwd"],
                    serde_json::Value::String(workspace_cwd.clone()),
                    "({id}) workspaceCwd"
                );
            }
            if !legacy_cfg.trim().is_empty() {
                assert_eq!(
                    envelope["config"],
                    serde_json::from_str::<serde_json::Value>(legacy_cfg).unwrap(),
                    "({id}) 内层 ConversationConfig 内容变了"
                );
            }
        }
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
            .with_conn(|c| {
                Ok(c.query_row(
                    "SELECT messages FROM message_node WHERE id = ?1",
                    [id],
                    |r| r.get::<_, String>(0),
                )?)
            })
            .unwrap();
        assert_eq!(
            &new_msgs, legacy_msgs,
            "UIMessage 树透传必须字节级一致 ({id})"
        );
    }

    let _ = std::fs::remove_file(&target_path);
}

#[test]
fn imported_rows_load_as_typed_domain_model() {
    use lw_core::conversation::Conversation;

    let fx = fixtures_dir();
    let target_path = temp_db_path("import_domain");
    let target = Db::open(&target_path).unwrap();
    import_legacy_db(&fx.join("legacy.db"), &target).unwrap();

    // 全库 312 节点必须能被 lw-ai 的 UIMessage 类型化反序列化（金样 blob ↔ Rust 结构）
    let ids: Vec<String> = target
        .with_conn(|c| {
            let mut stmt = c.prepare("SELECT id FROM conversation")?;
            let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        })
        .unwrap();
    let mut total_messages = 0usize;
    for id in &ids {
        let full = target.get_conversation(id).unwrap().expect("row exists");
        let conversation = Conversation::from_db(full, target.load_nodes(id).unwrap())
            .unwrap_or_else(|e| panic!("会话 {id} 域模型加载失败: {e}"));
        total_messages += conversation
            .message_nodes
            .iter()
            .map(|n| n.messages.len())
            .sum::<usize>();
        // 节点 messages 非空 + 当前消息可选（域模型自洽性）
        for node in &conversation.message_nodes {
            assert!(!node.messages.is_empty());
            let _ = node.current_message();
        }
    }
    assert!(
        total_messages >= 329,
        "金样库应有 ≥329 条消息，实得 {total_messages}"
    );

    // 独立列不再丢：探针库里带 suggestions 的会话（dbprobe 2026-11-30 实测）
    let full = target
        .get_conversation("833fd143-189f-472d-ba19-a74db99622cf")
        .unwrap()
        .unwrap();
    let conversation = Conversation::from_db(full, vec![]).unwrap();
    assert_eq!(
        conversation.chat_suggestions,
        vec![
            "别在这儿感慨了",
            "以后怎么跟你交流",
            "确实挺讽刺的",
            "就是这种荒诞感"
        ]
    );
    // config 内层 ConversationConfig 也读得到
    assert_eq!(
        conversation
            .config
            .as_ref()
            .and_then(|v| v["chatModelId"].as_str()),
        Some("3da3c6b9-5f51-49e5-8cf0-8d7c73756aef")
    );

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
    assert_eq!(
        migrated, snapshot,
        "迁移树与现网快照存在差异，先跑 settings_diff 看差距"
    );
}

#[test]
fn parse_legacy_settings_pb_shape() {
    let pb = std::fs::read(fixtures_dir().join("legacy_settings.pb")).unwrap();
    let tree = parse_legacy_settings(&pb).unwrap();
    let obj = tree.as_object().expect("root must be object");
    // 真机用户数据：theme_id=sakura、桌面关窗行为字段（snake→camel）
    assert_eq!(
        obj.get("themeId").and_then(|v| v.as_str()),
        Some("sakura"),
        "theme_id → themeId"
    );
    assert!(
        obj.get("desktopCloseBehavior").is_some(),
        "desktop_close_behavior → desktopCloseBehavior"
    );
    assert_eq!(
        obj.get("selectAssistant").and_then(|v| v.as_str()),
        Some("0950e2dc-9bd5-4801-afa3-aa887aa36b4e"),
        "select_assistant → selectAssistant（迁移时映射为 assistantId）"
    );
    // providers 是 str 里塞 JSON 的 key，应被还原为数组
    assert!(
        obj.get("providers").map(|v| v.is_array()).unwrap_or(false),
        "providers 应还原为数组"
    );
    assert!(
        obj.get("assistants").map(|v| v.is_array()).unwrap_or(false),
        "assistants 应还原为数组"
    );
    // 总量级：Settings 树 ~百字段级，不该解析失败丢到只剩几个 key
    assert!(obj.len() > 40, "解析出的顶层 key 数量异常: {}", obj.len());
}
