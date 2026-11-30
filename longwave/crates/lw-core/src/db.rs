//! Longwave v1 SQLite schema 与查询层（自立门户版，不兼容 Room/Android）。
//!
//! 设计要点：
//! - 列名 snake_case，DTO 层 serde 转 camelCase 对齐 web-ui 契约；
//! - `message_node.messages` 暂存 JSON 透传（UIMessage 类型化在 M4 做，导入器原样搬运）；
//! - `folder_id` 用 NULL 表示未归档（旧库用 ''，导入器负责归一化）；
//! - 连接 Arc<Mutex> + 上层 spawn_blocking，beta 阶段不搞连接池。

use std::path::Path;
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result};
use rusqlite::Connection;

/// schema 版本，写入 PRAGMA user_version
pub const SCHEMA_VERSION: i32 = 1;

const DDL: &str = r#"
CREATE TABLE IF NOT EXISTS conversation (
  id           TEXT PRIMARY KEY,
  assistant_id TEXT NOT NULL,
  title        TEXT NOT NULL DEFAULT '',
  is_pinned    INTEGER NOT NULL DEFAULT 0,
  folder_id    TEXT NULL,
  created_at   INTEGER NOT NULL,
  updated_at   INTEGER NOT NULL,
  config       TEXT NOT NULL DEFAULT '{}'
);
CREATE TABLE IF NOT EXISTS message_node (
  id              TEXT PRIMARY KEY,
  conversation_id TEXT NOT NULL REFERENCES conversation(id) ON DELETE CASCADE,
  node_index      INTEGER NOT NULL,
  select_index    INTEGER NOT NULL DEFAULT 0,
  messages        TEXT NOT NULL DEFAULT '[]'
);
CREATE TABLE IF NOT EXISTS folder (
  id           TEXT PRIMARY KEY,
  assistant_id TEXT NOT NULL,
  name         TEXT NOT NULL,
  sort_index   INTEGER NOT NULL DEFAULT 0,
  created_at   INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_conversation_assistant_sort ON conversation(assistant_id, is_pinned DESC, updated_at DESC);
CREATE INDEX IF NOT EXISTS idx_conversation_folder         ON conversation(folder_id);
CREATE INDEX IF NOT EXISTS idx_node_conversation           ON message_node(conversation_id, node_index);
CREATE INDEX IF NOT EXISTS idx_folder_assistant            ON folder(assistant_id, sort_index);
"#;

#[derive(Clone)]
pub struct Db {
    conn: Arc<Mutex<Connection>>,
}

/// `/conversations/paged` 的过滤形态，语义逐分支对齐 ConversationDAO.kt:25-52
pub enum ListFilter<'a> {
    /// query 非空：当前助手内标题 LIKE（忽略 folder 过滤）
    SearchTitle { assistant_id: &'a str, keyword: &'a str },
    /// 无 folderId：当前助手全部
    OfAssistant { assistant_id: &'a str },
    /// folderId = "none"/""：当前助手未归档
    Unfiled { assistant_id: &'a str },
    /// folderId = <uuid>：指定文件夹（不要求同助手，对齐 Kotlin）
    OfFolder { folder_id: &'a str },
}

#[derive(Debug, Clone)]
pub struct ConversationRow {
    pub id: String,
    pub assistant_id: String,
    pub title: String,
    pub is_pinned: bool,
    pub folder_id: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone)]
pub struct FolderRow {
    pub id: String,
    pub assistant_id: String,
    pub name: String,
    pub sort_index: i32,
    pub created_at: i64,
}

impl Db {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).ok();
        }
        let conn = Connection::open(path).with_context(|| format!("open {}", path.display()))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        let version: i32 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        if version > SCHEMA_VERSION {
            anyhow::bail!("db schema version {version} > binary version {SCHEMA_VERSION}");
        }
        if version < SCHEMA_VERSION {
            // M2 只有 v1；v2+ 在这里排迁移
            conn.execute_batch(DDL)?;
            conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        }
        Ok(Self { conn: Arc::new(Mutex::new(conn)) })
    }

    pub fn conversation_count(&self) -> Result<i64> {
        let conn = self.conn.lock().unwrap();
        let n: i64 = conn.query_row("SELECT COUNT(*) FROM conversation", [], |r| r.get(0))?;
        Ok(n)
    }

    /// 在单事务内执行一组写操作（beta 阶段粗粒度全局锁，够用）
    pub fn in_tx<T>(&self, f: impl FnOnce(&rusqlite::Transaction<'_>) -> Result<T>) -> Result<T> {
        let mut guard = self.conn.lock().unwrap();
        let tx = guard.transaction()?;
        let r = f(&tx)?;
        tx.commit()?;
        Ok(r)
    }

    /// 只读访问裸连接（对拍测试与后续无事务查询用）
    pub fn with_conn<T>(&self, f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        let guard = self.conn.lock().unwrap();
        f(&guard)
    }

    pub fn list_conversations(
        &self,
        filter: &ListFilter<'_>,
        sort_by_create: bool,
        offset: usize,
        limit: usize,
    ) -> Result<Vec<ConversationRow>> {
        // 排序语义逐分支对齐 ConversationDAO.kt:25-57 的原 SQL：
        // OfAssistant / SearchTitle 恒按 update_at；Unfiled / OfFolder 支持 create_at 切换
        let sort_expr = if sort_by_create { "created_at" } else { "updated_at" };
        let const_sort = "ORDER BY is_pinned DESC, updated_at DESC";
        let dyn_sort = &format!("ORDER BY is_pinned DESC, {sort_expr} DESC");
        let (sql, base_params): (String, Vec<String>) = match filter {
            ListFilter::SearchTitle { assistant_id, keyword } => (
                format!(
                    "SELECT id, assistant_id, title, is_pinned, folder_id, created_at, updated_at FROM conversation \
                     WHERE assistant_id = ?1 AND title LIKE '%' || ?2 || '%' {const_sort} LIMIT ?3 OFFSET ?4"
                ),
                vec![assistant_id.to_string(), keyword.to_string()],
            ),
            ListFilter::OfAssistant { assistant_id } => (
                format!(
                    "SELECT id, assistant_id, title, is_pinned, folder_id, created_at, updated_at FROM conversation \
                     WHERE assistant_id = ?1 {const_sort} LIMIT ?2 OFFSET ?3"
                ),
                vec![assistant_id.to_string()],
            ),
            ListFilter::Unfiled { assistant_id } => (
                format!(
                    "SELECT id, assistant_id, title, is_pinned, folder_id, created_at, updated_at FROM conversation \
                     WHERE assistant_id = ?1 AND folder_id IS NULL {dyn_sort} LIMIT ?2 OFFSET ?3"
                ),
                vec![assistant_id.to_string()],
            ),
            ListFilter::OfFolder { folder_id } => (
                format!(
                    "SELECT id, assistant_id, title, is_pinned, folder_id, created_at, updated_at FROM conversation \
                     WHERE folder_id = ?1 {dyn_sort} LIMIT ?2 OFFSET ?3"
                ),
                vec![folder_id.to_string()],
            ),
        };
        let params: Vec<&dyn rusqlite::types::ToSql> = {
            let mut v: Vec<&dyn rusqlite::types::ToSql> = base_params.iter().map(|s| s as &dyn rusqlite::types::ToSql).collect();
            v.push(&limit);
            v.push(&offset);
            v
        };
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(params.as_slice(), |r| {
            Ok(ConversationRow {
                id: r.get(0)?,
                assistant_id: r.get(1)?,
                title: r.get(2)?,
                is_pinned: r.get::<_, i64>(3)? != 0,
                folder_id: r.get(4)?,
                created_at: r.get(5)?,
                updated_at: r.get(6)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn list_folders(&self, assistant_id: &str) -> Result<Vec<FolderRow>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, assistant_id, name, sort_index, created_at FROM folder \
             WHERE assistant_id = ?1 ORDER BY sort_index ASC",
        )?;
        let rows = stmt.query_map([assistant_id], |r| {
            Ok(FolderRow {
                id: r.get(0)?,
                assistant_id: r.get(1)?,
                name: r.get(2)?,
                sort_index: r.get(3)?,
                created_at: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }
}
