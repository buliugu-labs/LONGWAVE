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
use rusqlite::{params, Connection, OptionalExtension};

/// schema 版本，写入 PRAGMA user_version。
/// v4：+memory_file 表（M5-4 记忆库）。
/// v2：加 message_fts（FTS5 trigram）+ message_fts_rowid 辅助表（见 fts.rs）
/// v3：加 managed_files 表（列名对齐 Room ManagedFileEntity，files 端点用；DDL 幂等，v2 库重跑即可）
pub const SCHEMA_VERSION: i32 = 4;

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
CREATE TABLE IF NOT EXISTS managed_files (
  id            INTEGER PRIMARY KEY AUTOINCREMENT,
  folder        TEXT NOT NULL,
  relative_path TEXT NOT NULL,
  display_name  TEXT NOT NULL,
  mime_type     TEXT NOT NULL,
  size_bytes    INTEGER NOT NULL,
  created_at    INTEGER NOT NULL,
  updated_at    INTEGER NOT NULL
);
CREATE UNIQUE INDEX IF NOT EXISTS idx_managed_files_relpath ON managed_files(relative_path);
CREATE INDEX IF NOT EXISTS idx_managed_files_folder         ON managed_files(folder);
CREATE TABLE IF NOT EXISTS memory_file (
  assistant_id TEXT NOT NULL,
  path         TEXT NOT NULL,
  content      TEXT NOT NULL DEFAULT '',
  updated_at   INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (assistant_id, path)
);
"#;

#[derive(Clone)]
pub struct Db {
    conn: Arc<Mutex<Connection>>,
}

/// `/conversations/paged` 的过滤形态，语义逐分支对齐 ConversationDAO.kt:25-52
pub enum ListFilter<'a> {
    /// query 非空：当前助手内标题 LIKE（忽略 folder 过滤）
    SearchTitle {
        assistant_id: &'a str,
        keyword: &'a str,
    },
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

/// managed_files 一行（列名对齐 Room ManagedFileEntity）
#[derive(Debug, Clone)]
pub struct ManagedFileRow {
    pub id: i64,
    pub folder: String,
    pub relative_path: String,
    pub display_name: String,
    pub mime_type: String,
    pub size_bytes: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone)]
pub struct ConversationFull {
    pub base: ConversationRow,
    /// ConversationConfig 的 JSON blob（kotlinx 形态，原样存取）
    pub config: String,
}

#[derive(Debug, Clone)]
pub struct NodeRow {
    pub id: String,
    pub conversation_id: String,
    pub node_index: i32,
    pub select_index: i32,
    /// List<UIMessage> 的 JSON blob
    pub messages: String,
}

impl Db {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).ok();
        }
        let conn = Connection::open(path).with_context(|| format!("open {}", path.display()))?;
        Self::from_conn(conn)
    }

    /// 内存库（测试专用）
    pub fn in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        Self::from_conn(conn)
    }

    fn from_conn(mut conn: Connection) -> Result<Self> {
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        let version: i32 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        if version > SCHEMA_VERSION {
            anyhow::bail!("db schema version {version} > binary version {SCHEMA_VERSION}");
        }
        if version < SCHEMA_VERSION {
            // DDL 全部 IF NOT EXISTS：v1 库升级时补建 FTS 表并回填索引（库里已有数据）
            conn.execute_batch(DDL)?;
            conn.execute_batch(crate::fts::FTS_DDL)?;
            crate::fts::rebuild_fts(&mut conn)?;
            conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        }
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    pub fn conversation_count(&self) -> Result<i64> {
        let conn = self.conn.lock().unwrap();
        let n: i64 = conn.query_row("SELECT COUNT(*) FROM conversation", [], |r| r.get(0))?;
        Ok(n)
    }

    /// FTS 全量回填：批量裸插（如 import_legacy_db）后必须调用；
    /// 日常写路径走 save_conversation 的增量索引，不经过这里。
    pub fn rebuild_fts(&self) -> Result<()> {
        let mut guard = self.conn.lock().unwrap();
        crate::fts::rebuild_fts(&mut guard)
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
        let sort_expr = if sort_by_create {
            "created_at"
        } else {
            "updated_at"
        };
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
            let mut v: Vec<&dyn rusqlite::types::ToSql> = base_params
                .iter()
                .map(|s| s as &dyn rusqlite::types::ToSql)
                .collect();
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

    /// 全量 folder 行（LiveSync folders.json 对象用）
    pub fn all_folders(&self) -> Result<Vec<FolderRow>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, assistant_id, name, sort_index, created_at FROM folder ORDER BY sort_index ASC",
        )?;
        let rows = stmt.query_map([], |r| {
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

    /// folders.json LWW 全量替换
    pub fn replace_all_folders(&self, folders: Vec<FolderRow>) -> Result<()> {
        self.in_tx(|tx| {
            tx.execute("DELETE FROM folder", [])?;
            for f in &folders {
                tx.execute(
                    "INSERT INTO folder (id, assistant_id, name, sort_index, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![f.id, f.assistant_id, f.name, f.sort_index, f.created_at],
                )?;
            }
            Ok(())
        })
    }

    /// 新建文件夹：sort_index 追加到当前助手末尾
    pub fn create_folder(&self, assistant_id: &str, name: &str) -> Result<FolderRow> {
        let conn = self.conn.lock().unwrap();
        let id = uuid::Uuid::new_v4().to_string();
        let created_at = chrono::Utc::now().timestamp_millis();
        let sort_index: i32 = conn.query_row(
            "SELECT COALESCE(MAX(sort_index), -1) + 1 FROM folder WHERE assistant_id = ?1",
            [assistant_id],
            |r| r.get(0),
        )?;
        conn.execute(
            "INSERT INTO folder (id, assistant_id, name, sort_index, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![id, assistant_id, name, sort_index, created_at],
        )?;
        Ok(FolderRow {
            id,
            assistant_id: assistant_id.to_string(),
            name: name.to_string(),
            sort_index,
            created_at,
        })
    }

    /// 改名；返回文件夹是否存在
    pub fn rename_folder(&self, id: &str, name: &str) -> Result<bool> {
        let conn = self.conn.lock().unwrap();
        let changed =
            conn.execute("UPDATE folder SET name = ?2 WHERE id = ?1", params![id, name])?;
        Ok(changed > 0)
    }

    pub fn get_conversation(&self, id: &str) -> Result<Option<ConversationFull>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, assistant_id, title, is_pinned, folder_id, created_at, updated_at, config \
             FROM conversation WHERE id = ?1",
        )?;
        let mut row = stmt.query_map([id], |r| {
            Ok(ConversationFull {
                base: ConversationRow {
                    id: r.get(0)?,
                    assistant_id: r.get(1)?,
                    title: r.get(2)?,
                    is_pinned: r.get::<_, i64>(3)? != 0,
                    folder_id: r.get(4)?,
                    created_at: r.get(5)?,
                    updated_at: r.get(6)?,
                },
                config: r.get(7)?,
            })
        })?;
        Ok(row.next().transpose()?)
    }

    pub fn insert_conversation(&self, row: &ConversationFull) -> Result<()> {
        self.in_tx(|tx| {
            tx.execute(
                "INSERT INTO conversation (id, assistant_id, title, is_pinned, folder_id, created_at, updated_at, config) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    row.base.id,
                    row.base.assistant_id,
                    row.base.title,
                    row.base.is_pinned as i64,
                    row.base.folder_id,
                    row.base.created_at,
                    row.base.updated_at,
                    row.config
                ],
            )?;
            Ok(())
        })
    }

    /// 整行更新（flush 用）：列全部来自内存态，updated_at 由调用方管（Kotlin 只在
    /// finishGeneration 里 bump，见 ConversationSession.kt:209）
    pub fn update_conversation(&self, row: &ConversationFull) -> Result<()> {
        self.in_tx(|tx| {
            tx.execute(
                "UPDATE conversation SET assistant_id = ?2, title = ?3, is_pinned = ?4, folder_id = ?5, created_at = ?6, updated_at = ?7, config = ?8 WHERE id = ?1",
                params![
                    row.base.id,
                    row.base.assistant_id,
                    row.base.title,
                    row.base.is_pinned as i64,
                    row.base.folder_id,
                    row.base.created_at,
                    row.base.updated_at,
                    row.config
                ],
            )?;
            Ok(())
        })
    }

    /// flush 落库：行 + 整棵节点在一个事务里写（要么都有要么都没有），
    /// 行按 id 不存在则 insert、存在则 update（对齐 ConversationStore.write）
    pub fn save_conversation(&self, row: &ConversationFull, nodes: &[NodeRow]) -> Result<()> {
        self.in_tx(|tx| {
            let updated = tx.execute(
                "UPDATE conversation SET assistant_id = ?2, title = ?3, is_pinned = ?4, folder_id = ?5, created_at = ?6, updated_at = ?7, config = ?8 WHERE id = ?1",
                params![
                    row.base.id,
                    row.base.assistant_id,
                    row.base.title,
                    row.base.is_pinned as i64,
                    row.base.folder_id,
                    row.base.created_at,
                    row.base.updated_at,
                    row.config
                ],
            )?;
            if updated == 0 {
                tx.execute(
                    "INSERT INTO conversation (id, assistant_id, title, is_pinned, folder_id, created_at, updated_at, config) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                    params![
                        row.base.id,
                        row.base.assistant_id,
                        row.base.title,
                        row.base.is_pinned as i64,
                        row.base.folder_id,
                        row.base.created_at,
                        row.base.updated_at,
                        row.config
                    ],
                )?;
            }
            tx.execute("DELETE FROM message_node WHERE conversation_id = ?1", [&row.base.id])?;
            for node in nodes {
                tx.execute(
                    "INSERT INTO message_node (id, conversation_id, node_index, select_index, messages) VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![node.id, node.conversation_id, node.node_index, node.select_index, node.messages],
                )?;
            }
            // FTS 增量索引与会话写入同事务（见 fts.rs 顶注的口径说明）
            crate::fts::index_messages_tx(tx, &row.base.id, &crate::fts::fts_messages_of_nodes(nodes))?;
            Ok(())
        })
    }

    pub fn exists_conversation(&self, id: &str) -> Result<bool> {
        let conn = self.conn.lock().unwrap();
        let exists: i64 = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM conversation WHERE id = ?1)",
            [id],
            |r| r.get(0),
        )?;
        Ok(exists != 0)
    }

    /// GET /conversations/search —— FTS5 trigram 全文检索，语义见 fts.rs 顶注；
    /// `assistant_ids = None` 不限助手（对齐 Kotlin searchMessages 默认）
    pub fn search_messages(
        &self,
        keyword: &str,
        assistant_ids: Option<&[String]>,
    ) -> Result<Vec<crate::fts::MessageSearchResult>> {
        let conn = self.conn.lock().unwrap();
        crate::fts::search_messages_conn(&conn, keyword, assistant_ids)
    }

    /// fork 标题去重用（ConversationDAO.kt:20）
    pub fn get_titles_of_assistant(&self, assistant_id: &str) -> Result<Vec<String>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare("SELECT title FROM conversation WHERE assistant_id = ?1")?;
        let rows = stmt.query_map([assistant_id], |r| r.get::<_, String>(0))?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    // ---- 列级更新：逐条对齐 ConversationDAO.kt:118-145，一律不动 updated_at ----

    pub fn update_title(&self, id: &str, title: &str) -> Result<()> {
        self.in_tx(|tx| {
            tx.execute(
                "UPDATE conversation SET title = ?1 WHERE id = ?2",
                params![title, id],
            )?;
            Ok(())
        })
    }

    pub fn update_pin_status(&self, id: &str, is_pinned: bool) -> Result<()> {
        self.in_tx(|tx| {
            tx.execute(
                "UPDATE conversation SET is_pinned = ?1 WHERE id = ?2",
                params![is_pinned as i64, id],
            )?;
            Ok(())
        })
    }

    pub fn update_folder_id(&self, id: &str, folder_id: Option<&str>) -> Result<()> {
        self.in_tx(|tx| {
            tx.execute(
                "UPDATE conversation SET folder_id = ?1 WHERE id = ?2",
                params![folder_id, id],
            )?;
            Ok(())
        })
    }

    /// 移动助手：同 DAO 语义，顺带清文件夹（文件夹属于助手）
    pub fn update_assistant_id(&self, id: &str, assistant_id: &str) -> Result<()> {
        self.in_tx(|tx| {
            tx.execute(
                "UPDATE conversation SET assistant_id = ?1, folder_id = NULL WHERE id = ?2",
                params![assistant_id, id],
            )?;
            Ok(())
        })
    }

    pub fn update_conversation_config(&self, id: &str, config: &str) -> Result<()> {
        self.in_tx(|tx| {
            tx.execute(
                "UPDATE conversation SET config = ?1 WHERE id = ?2",
                params![config, id],
            )?;
            Ok(())
        })
    }

    pub fn delete_conversation(&self, id: &str) -> Result<()> {
        self.in_tx(|tx| {
            // 先清 FTS 再删行（Kotlin 在事务外先删 FTS，这里同事务更原子）
            crate::fts::delete_conversation_fts_tx(tx, id)?;
            tx.execute("DELETE FROM conversation WHERE id = ?1", [id])?;
            Ok(())
        })
    }

    /// 按 node_index 升序读出整棵节点列表
    pub fn load_nodes(&self, conversation_id: &str) -> Result<Vec<NodeRow>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, conversation_id, node_index, select_index, messages \
             FROM message_node WHERE conversation_id = ?1 ORDER BY node_index ASC",
        )?;
        let rows = stmt.query_map([conversation_id], |r| {
            Ok(NodeRow {
                id: r.get(0)?,
                conversation_id: r.get(1)?,
                node_index: r.get(2)?,
                select_index: r.get(3)?,
                messages: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// flush 落盘：整棵节点列表 delete + reinsert（对齐 Kotlin 会话 flush 语义，
    /// 避免逐条 upsert 漏删）
    pub fn save_nodes(&self, conversation_id: &str, nodes: &[NodeRow]) -> Result<()> {
        self.in_tx(|tx| {
            tx.execute("DELETE FROM message_node WHERE conversation_id = ?1", [conversation_id])?;
            for node in nodes {
                tx.execute(
                    "INSERT INTO message_node (id, conversation_id, node_index, select_index, messages) VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![node.id, node.conversation_id, node.node_index, node.select_index, node.messages],
                )?;
            }
            Ok(())
        })
    }

    pub fn insert_folder(&self, row: &FolderRow) -> Result<()> {
        self.in_tx(|tx| {
            tx.execute(
                "INSERT OR REPLACE INTO folder (id, assistant_id, name, sort_index, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![row.id, row.assistant_id, row.name, row.sort_index, row.created_at],
            )?;
            Ok(())
        })
    }

    pub fn update_folder(&self, id: &str, name: &str, sort_index: i32) -> Result<()> {
        self.in_tx(|tx| {
            tx.execute(
                "UPDATE folder SET name = ?1, sort_index = ?2 WHERE id = ?3",
                params![name, sort_index, id],
            )?;
            Ok(())
        })
    }

    pub fn delete_folder(&self, id: &str) -> Result<bool> {
        self.in_tx(|tx| {
            // Kotlin：删文件夹只把里面的会话置回未归档，不删会话
            tx.execute(
                "UPDATE conversation SET folder_id = NULL WHERE folder_id = ?1",
                [id],
            )?;
            let changed = tx.execute("DELETE FROM folder WHERE id = ?1", [id])?;
            Ok(changed > 0)
        })
    }

    // ---- managed_files（对齐 Kotlin FilesRepository）----

    const MANAGED_FILE_COLS: &'static str =
        "id, folder, relative_path, display_name, mime_type, size_bytes, created_at, updated_at";

    fn row_to_managed_file(r: &rusqlite::Row<'_>) -> rusqlite::Result<ManagedFileRow> {
        Ok(ManagedFileRow {
            id: r.get(0)?,
            folder: r.get(1)?,
            relative_path: r.get(2)?,
            display_name: r.get(3)?,
            mime_type: r.get(4)?,
            size_bytes: r.get(5)?,
            created_at: r.get(6)?,
            updated_at: r.get(7)?,
        })
    }

    /// 插入并返回自增 id（对齐 Room insert 返回 rowId）
    pub fn insert_managed_file(&self, row: &ManagedFileRow) -> Result<i64> {
        self.in_tx(|tx| {
            tx.execute(
                "INSERT INTO managed_files (folder, relative_path, display_name, mime_type, size_bytes, created_at, updated_at) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    row.folder,
                    row.relative_path,
                    row.display_name,
                    row.mime_type,
                    row.size_bytes,
                    row.created_at,
                    row.updated_at
                ],
            )?;
            Ok(tx.last_insert_rowid())
        })
    }

    /// 带显式 id 插入（导入 legacy / 测试回放用；id 冲突语义 = REPLACE）
    pub fn seed_managed_file(&self, row: &ManagedFileRow) -> Result<()> {
        self.in_tx(|tx| {
            tx.execute(
                "INSERT OR REPLACE INTO managed_files (id, folder, relative_path, display_name, mime_type, size_bytes, created_at, updated_at) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    row.id,
                    row.folder,
                    row.relative_path,
                    row.display_name,
                    row.mime_type,
                    row.size_bytes,
                    row.created_at,
                    row.updated_at
                ],
            )?;
            Ok(())
        })
    }

    pub fn get_managed_file(&self, id: i64) -> Result<Option<ManagedFileRow>> {
        let conn = self.conn.lock().unwrap();
        let sql = format!(
            "SELECT {} FROM managed_files WHERE id = ?1",
            Self::MANAGED_FILE_COLS
        );
        let mut stmt = conn.prepare(&sql)?;
        let mut rows = stmt.query_map([id], Self::row_to_managed_file)?;
        Ok(rows.next().transpose()?)
    }

    pub fn get_managed_file_by_path(&self, relative_path: &str) -> Result<Option<ManagedFileRow>> {
        let conn = self.conn.lock().unwrap();
        let sql = format!(
            "SELECT {} FROM managed_files WHERE relative_path = ?1",
            Self::MANAGED_FILE_COLS
        );
        let mut stmt = conn.prepare(&sql)?;
        let mut rows = stmt.query_map([relative_path], Self::row_to_managed_file)?;
        Ok(rows.next().transpose()?)
    }

    /// 全量 managed_files 行（LiveSync files.json 对象用）
    pub fn all_managed_files(&self) -> Result<Vec<ManagedFileRow>> {
        let conn = self.conn.lock().unwrap();
        let sql = format!(
            "SELECT {} FROM managed_files ORDER BY id ASC",
            Self::MANAGED_FILE_COLS
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map([], Self::row_to_managed_file)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// LiveSync files.json 合并写：relative_path 冲突则覆盖元数据并保留本地 id
    pub fn upsert_managed_file(&self, row: &ManagedFileRow) -> Result<()> {
        self.in_tx(|tx| {
            let existing: Option<i64> = tx
                .query_row(
                    "SELECT id FROM managed_files WHERE relative_path = ?1",
                    params![row.relative_path],
                    |r| r.get(0),
                )
                .optional()?;
            match existing {
                Some(id) => {
                    tx.execute(
                        "UPDATE managed_files SET folder = ?2, display_name = ?3, mime_type = ?4, size_bytes = ?5, created_at = ?6, updated_at = ?7 WHERE id = ?1",
                        params![id, row.folder, row.display_name, row.mime_type, row.size_bytes, row.created_at, row.updated_at],
                    )?;
                }
                None => {
                    tx.execute(
                        "INSERT INTO managed_files (folder, relative_path, display_name, mime_type, size_bytes, created_at, updated_at) \
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                        params![
                            row.folder,
                            row.relative_path,
                            row.display_name,
                            row.mime_type,
                            row.size_bytes,
                            row.created_at,
                            row.updated_at
                        ],
                    )?;
                }
            }
            Ok(())
        })
    }

    /// 返回是否有行被删（对齐 Room deleteById > 0）
    pub fn delete_managed_file(&self, id: i64) -> Result<bool> {
        self.in_tx(|tx| {
            let n = tx.execute("DELETE FROM managed_files WHERE id = ?1", [id])?;
            Ok(n > 0)
        })
    }
}
