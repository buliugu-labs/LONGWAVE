//! 一次性导入器：老 RikkaHub Windows 数据 → Longwave 自立门户格式。
//!
//! - `import_legacy_db`：Room sqlite（ConversationEntity/message_node/conversation_folder）
//!   → v1 schema；`messages` JSON blob 原样搬运（UIMessage 类型化在 M4）；folder_id '' → NULL。
//! - `parse_legacy_settings`：AndroidX DataStore PreferencesMap protobuf → camelCase JSON 树
//!   （与 Settings 字段 snake→camel 的映射一致；未识别的 key 原样保留，无害）。

use std::path::Path;

use anyhow::{bail, Context, Result};
use rusqlite::{params, Connection, OpenFlags};
use serde_json::{Map, Value};

use crate::db::Db;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct ImportStats {
    pub conversations: usize,
    pub message_nodes: usize,
    pub folders: usize,
    pub managed_files: usize,
    pub settings_keys: usize,
}

/// 把旧库导入 target（target 必须 conversation 表为空，避免重复导入）
pub fn import_legacy_db(legacy_path: &Path, target: &Db) -> Result<ImportStats> {
    let mut stats = ImportStats::default();
    if target.conversation_count()? > 0 {
        // 幂等保护：非空库直接跳过，绝不清库
        return Ok(stats);
    }
    let legacy = Connection::open_with_flags(
        legacy_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI,
    )
    .with_context(|| format!("open legacy {}", legacy_path.display()))?;

    // 老表空名检查：Room 表是 ConversationEntity（大小写敏感靠 sqlite 默认不敏感处理）。
    // suggestions/custom_system_prompt/mode_injection_ids/lorebook_ids/workspace_cwd 在 Room
    // 里是独立列，我们（自立门户 schema）全折进 config 列的 ConversationExtra 信封。
    let mut stmt = legacy.prepare(
        "SELECT id, assistant_id, title, is_pinned, folder_id, create_at, update_at, config, \
         suggestions, custom_system_prompt, mode_injection_ids, lorebook_ids, workspace_cwd \
         FROM ConversationEntity",
    )?;
    let conns: Vec<LegacyConversation> = stmt
        .query_map([], |r| {
            Ok(LegacyConversation {
                id: r.get(0)?,
                assistant_id: r.get(1)?,
                title: r.get(2)?,
                pinned: r.get(3)?,
                folder_id: r.get::<_, String>(4)?, // 旧库用 '' 表示未归档
                created_at: r.get(5)?,
                updated_at: r.get(6)?,
                config: r.get::<_, String>(7)?,
                suggestions: r.get::<_, String>(8)?,
                custom_system_prompt: r.get::<_, String>(9)?,
                mode_injection_ids: r.get::<_, String>(10)?,
                lorebook_ids: r.get::<_, String>(11)?,
                workspace_cwd: r.get::<_, String>(12)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    drop(stmt);

    let mut stmt = legacy.prepare(
        "SELECT id, conversation_id, node_index, select_index, messages FROM message_node",
    )?;
    let nodes: Vec<(String, String, i64, i64, String)> = stmt
        .query_map([], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })?
        .collect::<rusqlite::Result<_>>()?;
    drop(stmt);

    let mut stmt = legacy
        .prepare("SELECT id, assistant_id, name, sort_index, create_at FROM conversation_folder")?;
    let folders: Vec<(String, String, String, i64, i64)> = stmt
        .query_map([], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })?
        .collect::<rusqlite::Result<_>>()?;
    drop(stmt);

    // managed_files 表：老 Room 库必有；万一缺表（更老安卓备份）就跳过，不阻断会话导入
    let files: Vec<(i64, String, String, String, String, i64, i64, i64)> = legacy
        .prepare(
            "SELECT id, folder, relative_path, display_name, mime_type, size_bytes, created_at, updated_at \
             FROM managed_files",
        )
        .and_then(|mut s| {
            s.query_map([], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?))
            })?
            .collect::<rusqlite::Result<_>>()
        })
        .unwrap_or_else(|e| {
            tracing::warn!("legacy managed_files skipped: {e}");
            Vec::new()
        });

    target.in_tx(|tx| {
        for row in &conns {
            let folder = if row.folder_id.is_empty() { None } else { Some(row.folder_id.as_str()) };
            let config = row.config_blob();
            tx.execute(
                "INSERT OR REPLACE INTO conversation (id, assistant_id, title, is_pinned, folder_id, created_at, updated_at, config) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![row.id, row.assistant_id, row.title, row.pinned, folder, row.created_at, row.updated_at, config],
            )?;
        }
        for (id, cid, node_index, select_index, messages) in &nodes {
            tx.execute(
                "INSERT OR REPLACE INTO message_node (id, conversation_id, node_index, select_index, messages) \
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![id, cid, node_index, select_index, messages],
            )?;
        }
        for (id, assistant_id, name, sort_index, created_at) in &folders {
            tx.execute(
                "INSERT OR REPLACE INTO folder (id, assistant_id, name, sort_index, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![id, assistant_id, name, sort_index, created_at],
            )?;
        }
        // 保留老自增 id：消息里的 /api/files/id/{id} 引用不失效
        for (id, folder, relative_path, display_name, mime_type, size_bytes, created_at, updated_at) in &files {
            tx.execute(
                "INSERT OR REPLACE INTO managed_files (id, folder, relative_path, display_name, mime_type, size_bytes, created_at, updated_at) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![id, folder, relative_path, display_name, mime_type, size_bytes, created_at, updated_at],
            )?;
        }
        Ok(())
    })?;

    stats.conversations = conns.len();
    stats.message_nodes = nodes.len();
    stats.folders = folders.len();
    stats.managed_files = files.len();

    // 裸 SQL 导入绕开了 save_conversation 的 FTS 增量路径，必须一次性回填
    target.rebuild_fts()?;

    Ok(stats)
}

/// 老 ConversationEntity 的一行（Room 独立列由 [`LegacyConversation::config_blob`] 折进 config 信封）
struct LegacyConversation {
    id: String,
    assistant_id: String,
    title: String,
    pinned: i64,
    folder_id: String,
    created_at: i64,
    updated_at: i64,
    config: String,
    suggestions: String,
    custom_system_prompt: String,
    mode_injection_ids: String,
    lorebook_ids: String,
    workspace_cwd: String,
}

/// 列值形如 JSON 数组字符串（"[]"、'["a"]'），坏了就当空
fn parse_json_array(raw: &str) -> Vec<Value> {
    serde_json::from_str::<Vec<Value>>(raw).unwrap_or_default()
}

impl LegacyConversation {
    /// 生成目标库 config 列：extra 列全默认 → 原样搬 config（保持老导入器纯 ConversationConfig 产物逐字节不变）；
    /// 否则包成 ConversationExtra 信封（键名与 lw-core conversation.rs 的 EXTRA_KEYS 对齐）
    fn config_blob(&self) -> String {
        let suggestions = parse_json_array(&self.suggestions);
        let mode_ids = parse_json_array(&self.mode_injection_ids);
        let lorebook_ids = parse_json_array(&self.lorebook_ids);
        let has_extra = !suggestions.is_empty()
            || !self.custom_system_prompt.is_empty()
            || !mode_ids.is_empty()
            || !lorebook_ids.is_empty()
            || !self.workspace_cwd.is_empty();
        if !has_extra {
            return if self.config.trim().is_empty() {
                "{}".to_string()
            } else {
                self.config.clone()
            };
        }
        let mut map = Map::new();
        map.insert("chatSuggestions".to_string(), Value::Array(suggestions));
        if !self.custom_system_prompt.is_empty() {
            map.insert(
                "customSystemPrompt".to_string(),
                Value::String(self.custom_system_prompt.clone()),
            );
        }
        if !mode_ids.is_empty() {
            map.insert("modeInjectionIds".to_string(), Value::Array(mode_ids));
        }
        if !lorebook_ids.is_empty() {
            map.insert("lorebookIds".to_string(), Value::Array(lorebook_ids));
        }
        if !self.workspace_cwd.is_empty() {
            map.insert(
                "workspaceCwd".to_string(),
                Value::String(self.workspace_cwd.clone()),
            );
        }
        if let Ok(config) = serde_json::from_str::<Value>(self.config.trim()) {
            if !config.is_null() {
                map.insert("config".to_string(), config);
            }
        }
        Value::Object(map).to_string()
    }
}

/// 解析 + 迁移一步到位：pb → Longwave settings 树（API 字段命名）
pub fn migrate_legacy_settings(pb: &[u8]) -> Result<Value> {
    Ok(migrate_settings_tree(parse_legacy_settings(pb)?))
}

/// DataStore snake key（snake→camel 后）→ web-ui API 契约字段名。
/// 映射依据：真机 Kotlin SSE settings 快照与 seed 树的逐 key 对拍（2026-11-30）。
/// 特别注意上游自己的拼写：translateModeId（Mode 不是 Model）、webDavConfig 大写 D，必须照抄。
const SETTINGS_KEY_MAP: &[(&str, Option<&str>)] = &[
    ("selectAssistant", Some("assistantId")),
    ("chatModel", Some("chatModelId")),
    ("fastModel", Some("fastModelId")),
    ("imageGenerationModel", Some("imageGenerationModelId")),
    ("ocrModel", Some("ocrModelId")),
    ("translateModel", Some("translateModeId")),
    ("translationPrompt", Some("translatePrompt")),
    ("searchCommon", Some("searchCommonOptions")),
    ("searchSelected", Some("searchServiceSelected")),
    ("webdavConfig", Some("webDavConfig")),
    ("selectedTtsProvider", Some("selectedTTSProviderId")),
    ("defaultTtsPlaybackSpeed", Some("defaultTTSPlaybackSpeed")),
    // 磁盘内部 key，不进 API 快照
    ("dataVersion", None),
    ("launchCount", None),
];

/// 推理等级在 pb 里是大写枚举名（"AUTO"），API 契约是 kotlinx @SerialName 小写（"auto"）
const LOWERCASE_ENUM_KEYS: &[&str] = &["fastModelReasoningLevel", "memoryModelReasoningLevel"];

pub fn migrate_settings_tree(tree: Value) -> Value {
    let mut obj = match tree {
        Value::Object(o) => o,
        other => return other,
    };
    let renames: Vec<(String, Option<String>)> = obj
        .keys()
        .filter_map(|k| {
            SETTINGS_KEY_MAP
                .iter()
                .find(|(from, _)| *from == k.as_str())
                .map(|(_, to)| (k.clone(), to.map(|s| s.to_string())))
        })
        .collect();
    for (from, to) in renames {
        if let Some(v) = obj.remove(&from) {
            if let Some(to) = to {
                obj.insert(to, v);
            }
        }
    }
    for key in LOWERCASE_ENUM_KEYS {
        if let Some(v) = obj.get_mut(*key).and_then(|v| v.as_str()) {
            let lowered = v.to_lowercase();
            if let Some(slot) = obj.get_mut(*key) {
                *slot = Value::String(lowered);
            }
        }
    }
    // API 快照里恒存在的 null 字段（DataStore 不存 null，seed 需补）
    for key in ["memoryModelId", "selectedASRProviderId"] {
        if !obj.contains_key(key) {
            obj.insert(key.to_string(), Value::Null);
        }
    }
    // API 快照里恒存在的 null 字段（DataStore 不存 null，seed 需补）
    for key in ["memoryModelId", "selectedASRProviderId"] {
        if !obj.contains_key(key) {
            obj.insert(key.to_string(), Value::Null);
        }
    }
    // 桌面壳两字段在老数据缺失时按 Kotlin Settings 默认值补
    obj.entry("desktopCloseBehavior")
        .or_insert_with(|| Value::String("ASK".into()));
    obj.entry("desktopThemeMode")
        .or_insert_with(|| Value::String("SYSTEM".into()));
    Value::Object(obj)
}

// ---------------------------------------------------------------------------
// DataStore PreferencesMap protobuf 解析（wire format 手撸，无代码生成）
//
// message PreferencesMap { map<string, Value> preferences = 1; }
//
// Value 的 oneof 按真机 legacy_settings.pb 探针（tools pbprobe）实测：
//   bool=1(varint)  float=2(fixed32)  int64=3(varint)  double=4(fixed64)
//   str=5(ld)  strings=7/ints=8/longs=9/floats=10(ld, 内嵌 field1 重复)
// （与 androidx 文档里的经典编号不同，RikkaHub Desktop JVM 版实际写的是这套）
// ---------------------------------------------------------------------------

pub fn parse_legacy_settings(pb: &[u8]) -> Result<Value> {
    let mut out = Map::new();
    for entry in read_message(pb)? {
        if entry.field != 1 || entry.wire != 2 {
            continue; // map entry
        }
        let mut key: Option<String> = None;
        let mut val: Option<Value> = None;
        for kv in read_message(&entry.payload)? {
            match kv.field {
                1 => key = Some(String::from_utf8_lossy(&kv.payload).into_owned()),
                2 => val = Some(decode_preference_value(&kv.payload)?),
                _ => {}
            }
        }
        if let (Some(k), Some(v)) = (key, val) {
            out.insert(snake_to_camel(&k), v);
        }
    }
    Ok(Value::Object(out))
}

fn decode_preference_value(msg: &[u8]) -> Result<Value> {
    // 取 oneof 的第一个字段即可（DataStore 保证只有一个）
    let Some(f) = read_message(msg)?.into_iter().next() else {
        return Ok(Value::Null);
    };
    Ok(match (f.field, f.wire) {
        (1, 0) => Value::Bool(f.varint != 0),
        (2, 5) => Value::Number(json_number_from_f32(f32::from_bits(f.fixed32))),
        (3, 0) | (12, 0) => Value::Number(f.varint.into()),
        (4, 1) => Value::Number(json_number_from_f64(f64::from_bits(f.fixed64))),
        (5, 2) => {
            let s = String::from_utf8_lossy(&f.payload).into_owned();
            // str 里存的是整段 JSON 的 key（providers/assistants/...）：能解析则还原结构
            serde_json::from_str::<Value>(&s).unwrap_or(Value::String(s))
        }
        (7, 2) => {
            let items = read_message(&f.payload)?
                .into_iter()
                .filter(|e| e.field == 1)
                .map(|e| Value::String(String::from_utf8_lossy(&e.payload).into_owned()))
                .collect();
            Value::Array(items)
        }
        (8, 2) | (9, 2) => {
            let mut items = Vec::new();
            for e in read_message(&f.payload)? {
                if e.field == 1 {
                    items.push(Value::Number(read_varint(&e.payload)?.0.into()));
                }
            }
            Value::Array(items)
        }
        (10, 2) => {
            let mut items = Vec::new();
            for e in read_message(&f.payload)? {
                if e.field == 1 {
                    if e.payload.len() < 4 {
                        bail!("truncated float array element");
                    }
                    let bits = u32::from_le_bytes(e.payload[..4].try_into().unwrap());
                    items.push(Value::Number(json_number_from_f32(f32::from_bits(bits))));
                }
            }
            Value::Array(items)
        }
        _ => bail!(
            "unsupported preference value field {} wire {}",
            f.field,
            f.wire
        ),
    })
}

fn json_number_from_f64(v: f64) -> serde_json::Number {
    serde_json::Number::from_f64(v).unwrap_or_else(|| serde_json::Number::from(0))
}

/// f32 用 Rust 最短往返显示（0.8f32 → "0.8"）再进 JSON，
/// 避免 f32→f64 的噪音尾数（0.800000011920929）污染 API 快照
fn json_number_from_f32(v: f32) -> serde_json::Number {
    if v.is_finite() {
        if let Ok(n) = serde_json::from_str::<serde_json::Number>(&format!("{v:?}")) {
            return n;
        }
    }
    json_number_from_f64(0.0)
}

/// snake_case -> camelCase（DataStore key 即 Settings 字段的 snake 形态）
fn snake_to_camel(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut upper_next = false;
    for ch in s.chars() {
        if ch == '_' {
            upper_next = true;
            continue;
        }
        if upper_next {
            out.extend(ch.to_uppercase());
            upper_next = false;
        } else {
            out.push(ch);
        }
    }
    out
}

// ---------------------------------------------------------------------------
// 迷你 protobuf wire reader
// ---------------------------------------------------------------------------

struct Field {
    field: u32,
    wire: u8,
    varint: u64,
    fixed64: u64,
    fixed32: u32,
    payload: Vec<u8>,
}

fn read_varint(buf: &[u8]) -> Result<(u64, usize)> {
    let mut acc: u64 = 0;
    let mut shift = 0;
    for (i, &b) in buf.iter().enumerate().take(10) {
        acc |= ((b & 0x7f) as u64) << shift;
        if b & 0x80 == 0 {
            return Ok((acc, i + 1));
        }
        shift += 7;
    }
    bail!("varint too long")
}

fn read_message(mut buf: &[u8]) -> Result<Vec<Field>> {
    let mut fields = Vec::new();
    while !buf.is_empty() {
        let (tag, used) = read_varint(buf)?;
        buf = &buf[used..];
        let field = (tag >> 3) as u32;
        let wire = (tag & 0x7) as u8;
        let mut f = Field {
            field,
            wire,
            varint: 0,
            fixed64: 0,
            fixed32: 0,
            payload: Vec::new(),
        };
        match wire {
            0 => {
                let (v, used) = read_varint(buf)?;
                buf = &buf[used..];
                f.varint = v;
            }
            1 => {
                if buf.len() < 8 {
                    bail!("truncated fixed64");
                }
                f.fixed64 = u64::from_le_bytes(buf[..8].try_into().unwrap());
                buf = &buf[8..];
            }
            2 => {
                let (len, used) = read_varint(buf)?;
                buf = &buf[used..];
                let len = len as usize;
                if buf.len() < len {
                    bail!("truncated length-delimited field");
                }
                f.payload = buf[..len].to_vec();
                buf = &buf[len..];
            }
            5 => {
                if buf.len() < 4 {
                    bail!("truncated fixed32");
                }
                f.fixed32 = u32::from_le_bytes(buf[..4].try_into().unwrap());
                buf = &buf[4..];
            }
            other => bail!("unsupported wire type {other}"),
        }
        fields.push(f);
    }
    Ok(fields)
}
