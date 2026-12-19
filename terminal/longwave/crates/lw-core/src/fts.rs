//! `MessageFtsManager.kt`（core 版）移植：FTS5 trigram 全文检索。
//!
//! 语义逐条对齐 Kotlin 源（2026-12-03 核对）：
//! - `message_fts` 虚表 tokenize='trigram'，title/update_at 两列 UNINDEXED 且**恒不填**
//!   （Kotlin 只 INSERT 4 列，查询 JOIN conversation 拿标题/时间，保持一致别"顺手补全"）；
//! - `message_fts_rowid` 辅助表把 FTS rowid 与会话关联，增量索引靠它按会话扫描；
//! - 索引粒度 = (conversation_id, message_id)：nodeId 或 text 变了才重写，消失的删掉；
//! - text 为空白的不建索引（只记 stale 删除）；
//! - 检索：≥3 个 UTF-16 code unit 的片段走 MATCH（AND 连接），1-2 片段退化 LIKE，
//!   没有 MATCH 条件时 rank/snippet 不可用，改 substr(text,1,120) + 时间去序；
//! - LIMIT 50。
//!
//! 与 Kotlin 的唯一结构性差异：索引更新并进会话保存的同一事务（Kotlin 是 save 后
//! 独立 IMMEDIATE 事务），原子性更强，读写路径都走 Db 的全局锁，无并发差异。

use std::collections::HashMap;

use anyhow::Result;
use regex::Regex;
use rusqlite::{params, Connection, Transaction};

use crate::db::NodeRow;

/// DDL 追加段（v1 schema 之上；CREATE 均 IF NOT EXISTS，v1 库打开时自动补齐）
pub const FTS_DDL: &str = r#"
CREATE VIRTUAL TABLE IF NOT EXISTS message_fts USING fts5(
  text,
  node_id UNINDEXED,
  message_id UNINDEXED,
  conversation_id UNINDEXED,
  title UNINDEXED,
  update_at UNINDEXED,
  tokenize = 'trigram'
);
CREATE TABLE IF NOT EXISTS message_fts_rowid (
  fts_rowid INTEGER PRIMARY KEY,
  conversation_id TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS index_message_fts_rowid_conversation_id ON message_fts_rowid(conversation_id);
"#;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageSearchResult {
    pub node_id: String,
    pub message_id: String,
    pub conversation_id: String,
    pub title: String,
    /// epoch millis（DTO 层原样透传，不做 Instant 往返）
    pub update_at: i64,
    pub snippet: String,
}

/// `ftsTextOf`：只取 text parts 用 \n 拼接，截 10000 个 UTF-16 code unit（对齐 Kotlin take）
pub fn fts_text_of(message: &lw_ai::ui::UIMessage) -> String {
    let joined = message
        .parts
        .iter()
        .filter_map(|p| match p {
            lw_ai::ui::UIMessagePart::Text { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n");
    String::from_utf16_lossy(&joined.encode_utf16().take(10_000).collect::<Vec<u16>>())
}

/// `ftsMessagesOf`：全节点全分支（不只是 selectIndex 选中的那份）
pub(crate) fn fts_messages_of_nodes(nodes: &[NodeRow]) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    for node in nodes {
        let Ok(messages) = serde_json::from_str::<Vec<lw_ai::ui::UIMessage>>(&node.messages) else {
            // 我们自己的写入路径恒合法；解析不动的行不索引
            continue;
        };
        for message in messages {
            out.push((node.id.clone(), message.id.clone(), fts_text_of(&message)));
        }
    }
    out
}

/// `MessageFtsManager.indexMessages`：按 (message_id → rowid, node_id, text) 做增量 diff
pub(crate) fn index_messages_tx(
    tx: &Transaction<'_>,
    conversation_id: &str,
    messages: &[(String, String, String)],
) -> Result<()> {
    let mut indexed: HashMap<String, (i64, String, String)> = HashMap::new();
    let mut stale: Vec<i64> = Vec::new();
    {
        let mut stmt = tx.prepare(
            "SELECT f.rowid, f.node_id, f.message_id, f.text \
             FROM message_fts_rowid AS r JOIN message_fts AS f ON f.rowid = r.fts_rowid \
             WHERE r.conversation_id = ?1",
        )?;
        let mut rows = stmt.query([conversation_id])?;
        while let Some(row) = rows.next()? {
            let rowid: i64 = row.get(0)?;
            let entry = (rowid, row.get::<_, String>(1)?, row.get::<_, String>(3)?);
            let message_id: String = row.get(2)?;
            // 同 messageId 多行是脏索引：保留先到的，后来的直接进删除名单
            if indexed.insert(message_id, entry).is_some() {
                stale.push(rowid);
            }
        }
    }
    for (node_id, message_id, text) in messages {
        let existing = indexed.remove(message_id);
        if let Some((_, enode, etext)) = &existing {
            if enode == node_id && etext == text {
                continue; // 完全没变，保住旧索引
            }
        }
        if let Some((rowid, _, _)) = existing {
            stale.push(rowid); // 内容变了：旧行删掉重建
        }
        if !text.trim().is_empty() {
            tx.execute(
                "INSERT INTO message_fts(text, node_id, message_id, conversation_id) VALUES (?1, ?2, ?3, ?4)",
                params![text, node_id, message_id, conversation_id],
            )?;
            let new_rowid = tx.last_insert_rowid();
            tx.execute(
                "INSERT OR REPLACE INTO message_fts_rowid(fts_rowid, conversation_id) VALUES (?1, ?2)",
                params![new_rowid, conversation_id],
            )?;
        }
    }
    // 库里剩下没被本次消息集命中的 = 已删除的消息
    for entry in indexed.values() {
        stale.push(entry.0);
    }
    for rowid in &stale {
        tx.execute("DELETE FROM message_fts WHERE rowid = ?1", [rowid])?;
        tx.execute(
            "DELETE FROM message_fts_rowid WHERE fts_rowid = ?1",
            [rowid],
        )?;
    }
    Ok(())
}

/// `MessageFtsManager.deleteConversation`
pub(crate) fn delete_conversation_fts_tx(
    tx: &Transaction<'_>,
    conversation_id: &str,
) -> Result<()> {
    tx.execute(
        "DELETE FROM message_fts WHERE rowid IN (SELECT fts_rowid FROM message_fts_rowid WHERE conversation_id = ?1)",
        [conversation_id],
    )?;
    tx.execute(
        "DELETE FROM message_fts_rowid WHERE conversation_id = ?1",
        [conversation_id],
    )?;
    Ok(())
}

/// `buildFtsQuery`：Java \s 是 ASCII 空白集（[ \t\n\x0B\f\r]），Rust regex 的 \s 是 Unicode
/// 语义，为对齐这里显式列出 ASCII 集；片段长度按 UTF-16 code unit 数（Kotlin codePointCount）
struct FtsQuery {
    match_expr: Option<String>,
    like_terms: Vec<String>,
}

pub(crate) fn build_fts_query(keyword: &str) -> Option<FtsQuery> {
    let re = Regex::new(r"[A-Za-z0-9]+|[^ \t\n\r\x0B\x0CA-Za-z0-9]+").ok()?;
    let mut match_parts = Vec::new();
    let mut like_terms = Vec::new();
    for m in re.find_iter(keyword) {
        let text = m.as_str();
        if text.encode_utf16().count() >= 3 {
            match_parts.push(format!("\"{}\"", text.replace('"', "\"\"")));
        } else {
            like_terms.push(text.to_string());
        }
    }
    if match_parts.is_empty() && like_terms.is_empty() {
        return None;
    }
    Some(FtsQuery {
        match_expr: if match_parts.is_empty() {
            None
        } else {
            Some(match_parts.join(" AND "))
        },
        like_terms,
    })
}

/// `MessageFtsManager.search`（RELEVANCE 排序）：`assistant_ids = None` 不限助手，
/// Some(空) 直接返回空。调用方（Db::search_messages）持连接锁。
pub(crate) fn search_messages_conn(
    conn: &Connection,
    keyword: &str,
    assistant_ids: Option<&[String]>,
) -> Result<Vec<MessageSearchResult>> {
    if assistant_ids.is_some_and(|ids| ids.is_empty()) {
        return Ok(Vec::new());
    }
    let Some(query) = build_fts_query(keyword) else {
        return Ok(Vec::new());
    };

    let mut where_ = Vec::new();
    let mut args: Vec<String> = Vec::new();
    let mut ph = 0usize;
    if let Some(match_expr) = &query.match_expr {
        ph += 1;
        where_.push(format!("message_fts.text MATCH ?{ph}"));
        args.push(match_expr.clone());
    }
    for term in &query.like_terms {
        ph += 1;
        where_.push(format!("message_fts.text LIKE ?{ph} ESCAPE '\\'"));
        args.push(format!(
            "%{}%",
            term.replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_")
        ));
    }
    let assistant_filter = match assistant_ids {
        None => String::new(),
        Some(ids) => {
            let marks = ids
                .iter()
                .enumerate()
                .map(|(i, _)| format!("?{}", ph + i + 1))
                .collect::<Vec<_>>()
                .join(", ");
            args.extend(ids.iter().cloned());
            format!("AND conversation.assistant_id IN ({marks})")
        }
    };

    // 没有 MATCH 条件时 rank()/snippet() 不可用：改 substr 截断 + 时间去序
    let (snippet_expr, order_expr) = if query.match_expr.is_some() {
        (
            "snippet(message_fts, 0, '[', ']', '...', 30)".to_string(),
            "message_fts.rank, conversation.updated_at DESC".to_string(),
        )
    } else {
        (
            "substr(message_fts.text, 1, 120)".to_string(),
            "conversation.updated_at DESC".to_string(),
        )
    };

    let sql = format!(
        "SELECT message_fts.node_id, message_fts.message_id, message_fts.conversation_id, \
         conversation.title, conversation.updated_at, \
         {snippet_expr} AS snippet \
         FROM message_fts \
         JOIN conversation ON conversation.id = message_fts.conversation_id \
         WHERE {} {assistant_filter} \
         ORDER BY {order_expr} LIMIT 50",
        where_.join(" AND ")
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(rusqlite::params_from_iter(args.iter()), |r| {
        Ok(MessageSearchResult {
            node_id: r.get(0)?,
            message_id: r.get(1)?,
            conversation_id: r.get(2)?,
            title: r.get(3)?,
            update_at: r.get(4)?,
            snippet: r.get(5)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// `rebuildAllIndexes` 的"补齐"形态：扫全库节点重建索引。
/// 仅用于 v1→v2 迁移（那时库里已有数据但没有 message_fts），日常保存走增量路径。
pub(crate) fn rebuild_fts(conn: &mut Connection) -> Result<()> {
    let ids: Vec<String> = {
        let mut stmt = conn.prepare("SELECT id FROM conversation")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
    };
    for id in ids {
        let nodes = {
            let mut stmt = conn.prepare(
                "SELECT id, conversation_id, node_index, select_index, messages \
                 FROM message_node WHERE conversation_id = ?1 ORDER BY node_index ASC",
            )?;
            let rows = stmt.query_map([&id], |r| {
                Ok(NodeRow {
                    id: r.get(0)?,
                    conversation_id: r.get(1)?,
                    node_index: r.get(2)?,
                    select_index: r.get(3)?,
                    messages: r.get(4)?,
                })
            })?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        let tx = conn.transaction()?;
        index_messages_tx(&tx, &id, &fts_messages_of_nodes(&nodes))?;
        tx.commit()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{ConversationFull, ConversationRow, Db};
    use lw_ai::ui::{MessageRole, UIMessage, UIMessagePart};

    fn node(conversation_id: &str, node_id: &str, message_id: &str, text: &str) -> NodeRow {
        let msg = UIMessage {
            id: message_id.into(),
            role: MessageRole::Assistant,
            parts: vec![UIMessagePart::text(text)],
            annotations: vec![],
            created_at: "2026-01-01T00:00:00".into(),
            finished_at: None,
            model_id: None,
            model_snapshot: None,
            usage: None,
            generation_time_ms: None,
            last_usage: None,
            step_count: None,
            translation: None,
            is_context_checkpoint: false,
            metadata: None,
            is_synthetic: false,
        };
        NodeRow {
            id: node_id.into(),
            conversation_id: conversation_id.into(),
            node_index: 0,
            select_index: 0,
            messages: serde_json::to_string(&vec![msg]).unwrap(),
        }
    }

    fn search(db: &Db, keyword: &str, assistants: Option<&[String]>) -> Vec<MessageSearchResult> {
        db.with_conn(|c| search_messages_conn(c, keyword, assistants))
            .unwrap()
    }

    #[test]
    fn build_fts_query_splits_runs() {
        let q = build_fts_query("hello 世界").unwrap();
        // "hello"(5) 走 MATCH；空白不产生片段（Kotlin [^\s...] 同样跳过）；"世界"(2 code unit) 退化 LIKE
        assert_eq!(q.match_expr.as_deref(), Some("\"hello\""));
        assert_eq!(q.like_terms, vec!["世界".to_string()]);
        // 3+ code unit 的 CJK 片段走 MATCH
        let q = build_fts_query("机器学习").unwrap();
        assert_eq!(q.match_expr.as_deref(), Some("\"机器学习\""));
        // 引号转义/切片：[A-Za-z0-9]+ 与 非空白非alnum 连串各成片段，
        // a"b"cd → ["a"] ["] ["b"] ["] ["cd"]，全是短片段 → 无 MATCH，走 AND-LIKE
        let q = build_fts_query("a\"b\"cd").unwrap();
        assert_eq!(q.match_expr.as_deref(), None);
        assert_eq!(
            q.like_terms,
            vec![
                "a".to_string(),
                "\"".into(),
                "b".into(),
                "\"".into(),
                "cd".into()
            ]
        );
        // 3 连引号才是 MATCH 片段（转义成 ""）
        let q = build_fts_query("a\"\"\"b").unwrap();
        assert_eq!(q.match_expr.as_deref(), Some("\"\"\"\"\"\"\"\""));
        // 全空白
        assert!(build_fts_query("   ").is_none());
    }

    #[test]
    fn index_search_delete_roundtrip() {
        let db = Db::in_memory().unwrap();
        db.save_conversation(
            &conv_row_full("c1"),
            &[node("c1", "n1", "m1", "量子计算 quantum computing")],
        )
        .unwrap();

        let hits = search(&db, "quantum", None);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].node_id, "n1");
        assert_eq!(hits[0].message_id, "m1");
        assert_eq!(hits[0].conversation_id, "c1");
        // snippet 高亮：匹配段被 [] 包住
        assert!(
            hits[0].snippet.contains("[quantum]"),
            "snippet: {}",
            hits[0].snippet
        );

        // 中文子串（≥3 code unit）走 MATCH
        db.save_conversation(
            &conv_row_full("c2"),
            &[
                node("c2", "n2", "m2", "机器学习很有用"),
                node("c2", "n3", "m3", "无关内容"),
            ],
        )
        .unwrap();
        let hits = search(&db, "机器人", None); // 不存在的词
        assert!(hits.is_empty());

        // 助手过滤：限定别的助手查不到
        let hits = search(&db, "量子", Some(&["a2".to_string()]));
        assert!(hits.is_empty());

        // 增量索引：内容没变再保存，命中不翻倍
        db.save_conversation(
            &conv_row_full("c1"),
            &[node("c1", "n1", "m1", "量子计算 quantum computing")],
        )
        .unwrap();
        assert_eq!(search(&db, "quantum", None).len(), 1);

        // 改内容：旧行清掉
        db.save_conversation(
            &conv_row_full("c1"),
            &[node("c1", "n1", "m1", "改过 biônica")],
        )
        .unwrap();
        assert!(search(&db, "quantum", None).is_empty());
        assert_eq!(search(&db, "biônica", None).len(), 1);

        // 删消息：索引跟删
        db.save_conversation(&conv_row_full("c1"), &[]).unwrap();
        assert!(search(&db, "biônica", None).is_empty());

        // 空白 text 不建索引
        db.save_conversation(&conv_row_full("c3"), &[node("c3", "n4", "m4", "   ")])
            .unwrap();
        let n: i64 = db
            .with_conn(|c| Ok(c.query_row("SELECT COUNT(*) FROM message_fts", [], |r| r.get(0))?))
            .unwrap();
        assert_eq!(n, 2, "只剩 c2 的两条非空白消息");

        // 删会话：FTS 一并清
        db.delete_conversation("c2").unwrap();
        assert!(search(&db, "机器学习", None).is_empty());
    }

    #[test]
    fn short_term_falls_back_to_like() {
        let db = Db::in_memory().unwrap();
        db.save_conversation(&conv_row_full("c1"), &[node("c1", "n1", "m1", "abc 12")])
            .unwrap();
        // "12" 只有 2 个 code unit → LIKE 路径（snippet 用 substr 截断）
        let hits = search(&db, "12", None);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].snippet, "abc 12");
        // LIKE 通配符注入被转义："a%" 不会匹配全部
        db.save_conversation(&conv_row_full("c2"), &[node("c2", "n2", "m2", "xyz")])
            .unwrap();
        assert!(search(&db, "a%", None).is_empty());
    }

    #[test]
    fn fts_text_of_joins_and_truncates() {
        let mut msg = UIMessage::user("one");
        msg.parts.push(UIMessagePart::text("two"));
        assert_eq!(fts_text_of(&msg), "one\ntwo");
        // 非 text part 不进索引
        msg.parts.push(UIMessagePart::notice("t", "n"));
        assert_eq!(fts_text_of(&msg), "one\ntwo");
        // 截断按 UTF-16 code unit：一个代理对算 2
        let big = "😀".repeat(5001); // 10002 code units
        assert_eq!(
            fts_text_of(&UIMessage::user(big))
                .chars()
                .map(|c| c.len_utf16())
                .sum::<usize>(),
            10_000
        );
    }

    fn conv_row_full(id: &str) -> ConversationFull {
        ConversationFull {
            base: ConversationRow {
                id: id.into(),
                assistant_id: "a1".into(),
                title: "t".into(),
                is_pinned: false,
                folder_id: None,
                created_at: 1,
                updated_at: 1,
            },
            config: "{}".into(),
        }
    }
}
