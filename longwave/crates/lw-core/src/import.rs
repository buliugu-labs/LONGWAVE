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

    // 老表空名检查：Room 表是 ConversationEntity（大小写敏感靠 sqlite 默认不敏感处理）
    let mut stmt = legacy.prepare(
        "SELECT id, assistant_id, title, is_pinned, folder_id, create_at, update_at, config FROM ConversationEntity",
    )?;
    let conns: Vec<(String, String, String, i64, String, i64, i64, String)> = stmt
        .query_map([], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get::<_, String>(4)?, // 旧库用 '' 表示未归档
                r.get(5)?,
                r.get(6)?,
                r.get::<_, String>(7)?,
            ))
        })?
        .collect::<rusqlite::Result<_>>()?;
    drop(stmt);

    let mut stmt = legacy.prepare(
        "SELECT id, conversation_id, node_index, select_index, messages FROM message_node",
    )?;
    let nodes: Vec<(String, String, i64, i64, String)> = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?
        .collect::<rusqlite::Result<_>>()?;
    drop(stmt);

    let mut stmt =
        legacy.prepare("SELECT id, assistant_id, name, sort_index, create_at FROM conversation_folder")?;
    let folders: Vec<(String, String, String, i64, i64)> = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?
        .collect::<rusqlite::Result<_>>()?;
    drop(stmt);

    target.in_tx(|tx| {
        for (id, assistant_id, title, pinned, folder_id, created_at, updated_at, config) in &conns {
            let folder = if folder_id.is_empty() { None } else { Some(folder_id.as_str()) };
            tx.execute(
                "INSERT OR REPLACE INTO conversation (id, assistant_id, title, is_pinned, folder_id, created_at, updated_at, config) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![id, assistant_id, title, *pinned, folder, created_at, updated_at, if config.is_empty() { "{}" } else { config.as_str() }],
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
        Ok(())
    })?;

    stats.conversations = conns.len();
    stats.message_nodes = nodes.len();
    stats.folders = folders.len();

    Ok(stats)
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
    for f in read_message(msg)? {
        return Ok(match (f.field, f.wire) {
            (1, 0) => Value::Bool(f.varint != 0),
            (2, 5) => Value::Number(json_number_from_f64(f32::from_bits(f.fixed32) as f64)),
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
                        items.push(Value::Number(json_number_from_f64(f32::from_bits(bits) as f64)));
                    }
                }
                Value::Array(items)
            }
            _ => bail!("unsupported preference value field {} wire {}", f.field, f.wire),
        });
    }
    Ok(Value::Null)
}

fn json_number_from_f64(v: f64) -> serde_json::Number {
    serde_json::Number::from_f64(v).unwrap_or_else(|| serde_json::Number::from(0))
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
        let mut f = Field { field, wire, varint: 0, fixed64: 0, fixed32: 0, payload: Vec::new() };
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
