//! Longwave Sync（LiveSync v1 客户端，M6-b）：与 station `/dav` 的对象级三向合并同步。
//!
//! 协议要点（LIVE_SYNC_PROTOCOL.md，认证走终端 Bearer token = station D9）：
//! - 枚举入口 `live/manifest.json`（path → {hash,size,updatedAt}），每轮一个 GET 知全集；
//! - 对象粒度冲突仲裁：两边都改 → updatedAt 大者赢，输家文本对象复制进 conflicts/；
//! - manifest 原子写 tmp+MOVE（服务器不支持 MOVE 时降级覆盖 PUT）；
//! - **零变更周期绝不写 manifest**；baseline 持久化在本地，重启后仍能感知"本地删除"。
//!
//! 与安卓桌面端的差异（Longwave 自立门户）：
//! - 对象形状是自定 JSON（非 kotlinx），LW 终端 ↔ station ↔ LW 终端闭环即可；
//! - settings.json 恒不含 stationConfig（凭据不进同步面，STATION_PLAN 决策）；
//! - 附件元数据单独成 `files.json` 对象（managed_files 表整包），files/<rel> 只放原始字节。

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use anyhow::{anyhow, bail, Context, Result};
use chrono::Local;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::db::{ConversationFull, ConversationRow, Db, FolderRow, ManagedFileRow, NodeRow};
use crate::SettingsStore;

pub const LIVE_DIR: &str = "live";
pub const MANIFEST_NAME: &str = "manifest.json";

/// 备份内容功能项（webDavConfig.items，对齐 UI 的 SETTINGS/CONVERSATIONS/FILES）
pub const ITEM_SETTINGS: &str = "SETTINGS";
pub const ITEM_CONVERSATIONS: &str = "CONVERSATIONS";
pub const ITEM_FILES: &str = "FILES";

/// 批量远端删除守卫：一轮「远端删除」候选数 ≥ 阈值时，先导出字节到隔离区再删本地
/// （防一次索引事故把所有设备的记录硬删光——#8 修复 d）。
pub const REMOTE_DELETE_QUARANTINE_THRESHOLD: usize = 5;
/// 隔离区根目录（相对 baseline_dir）：quarantine/deleted-remote/<timestamp>/<path>
pub const QUARANTINE_DIR: &str = "quarantine/deleted-remote";

// ---------------------------------------------------------------------------
// manifest / baseline 形状
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ObjectMeta {
    pub hash: String,
    pub size: u64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Manifest {
    version: u32,
    revision: i64,
    updated_at: i64,
    writer: String,
    objects: BTreeMap<String, ObjectMeta>,
}

impl Manifest {
    fn empty(writer: &str) -> Self {
        Self {
            version: 1,
            revision: 0,
            updated_at: 0,
            writer: writer.to_string(),
            objects: BTreeMap::new(),
        }
    }
}

/// 本地基线：path -> 上轮收敛后的对象表。持久化 JSON。
/// `identity` 标记基线对应的同步目标（电台地址+令牌摘要）：换站/换号后旧基线
/// 必须失效，否则新站 404 会被「远端 manifest 丢失」的破坏性合并守卫拦住。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct Baseline {
    #[serde(default)]
    identity: Option<String>,
    objects: BTreeMap<String, ObjectMeta>,
    /// B（Buliugu）：各功能项上次发生对象传输（推/拉/删）的时间（epoch ms）。
    /// 随 baseline 持久化，重启不丢；换同步目标时随对象表一起清空。
    #[serde(default)]
    item_last_sync: BTreeMap<String, i64>,
}

/// 同步目标身份：电台地址 + 令牌的 SHA-256（不落明文令牌）。
fn sync_identity(base: &str, token: &str) -> String {
    sha256_hex(format!("{base}\n{token}").as_bytes())
}

/// 基线只在同一个同步目标内有效；换站/换号时丢弃旧对象表。
/// 新站 manifest 404 因此走「合法空」分支，把本地数据整体推上去；
/// 同一目标下 404 + 非空基线仍按原守卫中止（防 #8 级联网盘被清空后倒删本地）。
fn reset_baseline_if_target_changed(mut baseline: Baseline, identity: &str) -> Baseline {
    if baseline.identity.as_deref() != Some(identity) {
        if !baseline.objects.is_empty() {
            tracing::info!(
                "sync target changed, dropped {} baseline objects",
                baseline.objects.len()
            );
        }
        baseline = Baseline {
            identity: Some(identity.to_string()),
            objects: BTreeMap::new(),
            item_last_sync: BTreeMap::new(),
        };
    }
    baseline
}

/// 远端 settings.json 落到本地时的合并规则（整棵树替换 + 两处本地优先）：
/// - `stationConfig`：凭据面，永不进同步面，永远用本地的；
/// - `webDavConfig.liveSyncEnabled`：本机自动同步开关；远端没有该字段时保留本机值，
///   避免登录/升级后第一次拉回老站设置时把刚打开的开关静默关掉。
fn merge_remote_settings(local: &Value, remote: Value) -> Result<Value> {
    let mut incoming = remote
        .as_object()
        .cloned()
        .ok_or_else(|| anyhow!("settings root not object"))?;
    match local.get("stationConfig").cloned() {
        Some(s) => {
            incoming.insert("stationConfig".into(), s);
        }
        None => {
            incoming.remove("stationConfig");
        }
    }
    // #35：字体脏标记本地优先——拉取整树替换不得清掉「本机改过字体」的标记
    // （标记置位后永不自动复位，见 settings_patch  handler）
    match local.get("fontSyncDirty").cloned() {
        Some(v) => {
            incoming.insert("fontSyncDirty".into(), v);
        }
        None => {
            incoming.remove("fontSyncDirty");
        }
    }
    let remote_has_live = incoming
        .get("webDavConfig")
        .and_then(|w| w.get("liveSyncEnabled"))
        .is_some();
    if !remote_has_live {
        if let Some(local_live) = local
            .get("webDavConfig")
            .and_then(|w| w.get("liveSyncEnabled"))
            .cloned()
        {
            let webdav = incoming
                .entry("webDavConfig")
                .or_insert_with(|| Value::Object(Default::default()));
            if let Some(obj) = webdav.as_object_mut() {
                obj.insert("liveSyncEnabled".into(), local_live);
            }
        }
    }
    Ok(Value::Object(incoming))
}

/// #35 字体跨设备覆盖对策：推送是整对象 PUT（直接剥键会把电台上的字体值
/// 一并删掉），故本设备未改过字体（fontSyncDirty 未置位）时把推送 payload
/// 的字体键回填为电台现值——本机「不推自己的旧字体值」，其余设置变更照常同步。
/// 返回本地字节是否被改动（没改动则调用方可跳过重序列化）。
fn inject_font_keys(local: &mut Value, remote: &Value) -> bool {
    let Some(rds) = remote.get("displaySetting").and_then(Value::as_object) else {
        return false;
    };
    let Some(lroot) = local.as_object_mut() else {
        return false;
    };
    let lds = lroot
        .entry("displaySetting")
        .or_insert_with(|| Value::Object(Default::default()));
    let Some(lds) = lds.as_object_mut() else {
        return false;
    };
    let mut changed = false;
    for k in ["fontSizeRatio", "fontWeight"] {
        if let Some(rv) = rds.get(k) {
            if lds.get(k) != Some(rv) {
                lds.insert(k.into(), rv.clone());
                changed = true;
            }
        }
    }
    changed
}

// ---------------------------------------------------------------------------
// 状态
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncStatus {
    pub phase: String, // disabled | idle | syncing | error
    pub last_sync_at: Option<i64>,
    pub last_error: Option<String>,
    pub pushed_objects: u32,
    pub pulled_objects: u32,
    pub manifest_revision: Option<i64>,
    /// B（Buliugu）：各功能项上次对象传输时间（SETTINGS/CONVERSATIONS/FILES → epoch ms）。
    pub item_last_sync_at: BTreeMap<String, i64>,
}

impl Default for SyncStatus {
    fn default() -> Self {
        Self {
            phase: "disabled".into(),
            last_sync_at: None,
            last_error: None,
            pushed_objects: 0,
            pulled_objects: 0,
            manifest_revision: None,
            item_last_sync_at: BTreeMap::new(),
        }
    }
}

// ---------------------------------------------------------------------------
// WebDAV 传输（station /dav 子集：GET/PUT/DELETE/MKCOL/MOVE）
// ---------------------------------------------------------------------------

struct DavClient {
    http: reqwest::Client,
    base: String, // 已含 /dav，无尾斜杠
    token: String,
}

impl DavClient {
    fn url(&self, path: &str) -> String {
        format!("{}/{}", self.base, path.trim_start_matches('/'))
    }

    fn auth(&self, req: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        req.header("Authorization", format!("Bearer {}", self.token))
    }

    /// GET → Some(bytes)；404 → None（不存在）
    async fn get(&self, path: &str) -> Result<Option<Vec<u8>>> {
        let resp = self
            .auth(self.http.get(self.url(path)))
            .send()
            .await
            .with_context(|| format!("GET {}", path))?;
        let status = resp.status();
        if status == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
            bail!("station auth failed (HTTP {})", status.as_u16());
        }
        if !status.is_success() {
            bail!("GET {} -> HTTP {}", path, status.as_u16());
        }
        Ok(Some(resp.bytes().await?.to_vec()))
    }

    async fn put(&self, path: &str, bytes: &[u8]) -> Result<()> {
        let resp = self
            .auth(self.http.put(self.url(path)).body(bytes.to_vec()))
            .send()
            .await
            .with_context(|| format!("PUT {}", path))?;
        let status = resp.status();
        if !(status.is_success() || status == reqwest::StatusCode::CREATED) {
            bail!("PUT {} -> HTTP {}", path, status.as_u16());
        }
        Ok(())
    }

    async fn delete(&self, path: &str) -> Result<()> {
        let resp = self
            .auth(self.http.delete(self.url(path)))
            .send()
            .await
            .with_context(|| format!("DELETE {}", path))?;
        let status = resp.status();
        // 204/200 ok；404 = 已被别人删过，幂等成功
        if !(status.is_success() || status == reqwest::StatusCode::NOT_FOUND) {
            bail!("DELETE {} -> HTTP {}", path, status.as_u16());
        }
        Ok(())
    }

    /// MKCOL 建集合；已存在（405）按成功吞掉
    async fn mkcol(&self, path: &str) {
        let _ = self
            .auth(self.http.request(
                reqwest::Method::from_bytes(b"MKCOL").unwrap(),
                self.url(path),
            ))
            .send()
            .await;
    }

    /// MOVE；服务器不支持（405/501）→ false，调用方降级覆盖 PUT
    async fn mov(&self, from: &str, to: &str) -> Result<bool> {
        let resp = self
            .auth(
                self.http
                    .request(
                        reqwest::Method::from_bytes(b"MOVE").unwrap(),
                        self.url(from),
                    )
                    .header("Destination", self.url(to)),
            )
            .send()
            .await
            .with_context(|| format!("MOVE {} -> {}", from, to))?;
        let status = resp.status();
        if status == reqwest::StatusCode::METHOD_NOT_ALLOWED
            || status == reqwest::StatusCode::NOT_IMPLEMENTED
        {
            return Ok(false);
        }
        if !(status.is_success() || status == reqwest::StatusCode::CREATED) {
            bail!("MOVE {} -> {} HTTP {}", from, to, status.as_u16());
        }
        Ok(true)
    }

    /// 确保 path 所有祖先集合存在（MKCOL 幂等容错）
    async fn ensure_dirs(&self, path: &str) {
        let segments: Vec<&str> = path.trim_start_matches('/').split('/').collect();
        let mut acc = String::new();
        for seg in &segments[..segments.len().saturating_sub(1)] {
            if seg.is_empty() {
                continue;
            }
            acc.push('/');
            acc.push_str(seg);
            self.mkcol(&acc).await;
        }
    }
}

// ---------------------------------------------------------------------------
// 本地对象枚举
// ---------------------------------------------------------------------------

/// 一轮里一个本地对象：廉价 marker 先行；正文只在 marker 变了或真要推时读
struct LocalEntry {
    meta: ObjectMeta,
    bytes: Option<Vec<u8>>,
    load: Box<dyn FnOnce() -> Result<Vec<u8>> + Send>,
}

impl LocalEntry {
    fn ensure_bytes(&mut self) -> Result<&Vec<u8>> {
        if self.bytes.is_none() {
            let load = std::mem::replace(&mut self.load, Box::new(|| Ok(Vec::new())));
            let bytes = load()?;
            self.bytes = Some(bytes);
        }
        Ok(self.bytes.as_ref().unwrap())
    }
}

pub struct SyncEngine {
    pub db: Db,
    pub settings: SettingsStore,
    pub files_root: PathBuf,
    pub baseline_path: PathBuf,
    device_id: String,
    pub status: Arc<Mutex<SyncStatus>>,
    /// 同一时刻只跑一轮（循环轮抢不到就跳过，手动轮排队等）
    busy: Arc<tokio::sync::Mutex<()>>,
}

impl SyncEngine {
    pub fn new(
        db: Db,
        settings: SettingsStore,
        files_root: PathBuf,
        baseline_dir: PathBuf,
    ) -> Self {
        Self {
            db,
            settings,
            files_root,
            baseline_path: baseline_dir.join("baseline.json"),
            // (f) device_id 持久化：同数据目录跨进程同 ID，manifest writer 字段可取证
            device_id: load_or_create_device_id(&baseline_dir),
            status: Arc::new(Mutex::new(SyncStatus::default())),
            busy: Arc::new(tokio::sync::Mutex::new(())),
        }
    }

    fn set_status(&self, f: impl FnOnce(&mut SyncStatus)) {
        let mut s = self.status.lock().unwrap();
        f(&mut s);
    }

    pub fn status_snapshot(&self) -> SyncStatus {
        self.status.lock().unwrap().clone()
    }

    /// 从 settings 树解析同步配置（终端模式 + baseUrl + token 都齐才跑）
    fn config(&self) -> Option<(String, String, Vec<String>, bool)> {
        let tree = self.settings.snapshot();
        let station = tree.get("stationConfig")?;
        let enabled = station.get("enabled")?.as_bool()?;
        if !enabled {
            return None;
        }
        let base = station
            .get("baseUrl")?
            .as_str()?
            .trim()
            .trim_end_matches('/')
            .to_string();
        let token = station.get("token")?.as_str()?.trim().to_string();
        if base.is_empty() || token.is_empty() {
            return None;
        }
        let webdav = tree.get("webDavConfig");
        let raw_items: Option<Vec<String>> = webdav
            .and_then(|w| w.get("items"))
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(String::from))
                    .collect()
            });
        let items: Vec<String> = match raw_items {
            Some(raw) => normalize_sync_items(raw),
            None => vec![
                ITEM_SETTINGS.into(),
                ITEM_CONVERSATIONS.into(),
                ITEM_FILES.into(),
            ],
        };
        let live = webdav
            .and_then(|w| w.get("liveSyncEnabled"))
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        Some((format!("{base}/dav"), token, items, live))
    }

    // ------------------------------------------------------------------
    // 本地枚举
    // ------------------------------------------------------------------

    fn enumerate_local(&self, items: &[String]) -> Result<BTreeMap<String, LocalEntry>> {
        let mut out: BTreeMap<String, LocalEntry> = BTreeMap::new();

        if items.iter().any(|i| i == ITEM_SETTINGS) {
            let (mtime, size) = file_meta(&self.settings.path_marker())?;
            let settings = self.settings.clone();
            out.insert(
                "settings.json".into(),
                LocalEntry {
                    meta: ObjectMeta {
                        hash: String::new(),
                        size,
                        updated_at: mtime,
                    },
                    bytes: None,
                    load: Box::new(move || {
                        let mut tree = settings.snapshot().as_object().cloned().unwrap_or_default();
                        // 凭据面绝不进同步（stationConfig 不进 settings 对象）
                        tree.remove("stationConfig");
                        // #35：字体脏标记是本地语义（本机改过字体才置位），不进推送 payload
                        tree.remove("fontSyncDirty");
                        Ok(serde_json::to_vec(&Value::Object(tree))?)
                    }),
                },
            );
        }

        if items.iter().any(|i| i == ITEM_CONVERSATIONS) {
            // 会话逐个对象：marker = conversation.updated_at
            let metas = self.db.with_conn(|conn| {
                let mut stmt = conn.prepare("SELECT id, updated_at FROM conversation")?;
                let rows = stmt
                    .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                Ok(rows)
            })?;
            for (id, updated_at) in metas {
                let db = self.db.clone();
                out.insert(
                    format!("conversations/{id}.json"),
                    LocalEntry {
                        meta: ObjectMeta {
                            hash: String::new(),
                            size: 0,
                            updated_at,
                        },
                        bytes: None,
                        load: Box::new(move || {
                            let full = db
                                .get_conversation(&id)?
                                .ok_or_else(|| anyhow!("conversation {id} vanished"))?;
                            let nodes = db.load_nodes(&id)?;
                            Ok(serde_json::to_vec(&conversation_json(&full, &nodes))?)
                        }),
                    },
                );
            }
            // folders.json 整包对象（LWW 全量替换）
            let rows = self.db.all_folders()?;
            let updated = rows.iter().map(|f| f.created_at).max().unwrap_or(0);
            let json_rows = folders_json(rows);
            out.insert(
                "folders.json".into(),
                LocalEntry {
                    meta: ObjectMeta {
                        hash: String::new(),
                        size: 0,
                        updated_at: updated,
                    },
                    bytes: Some(serde_json::to_vec(&json!({ "folders": json_rows }))?),
                    load: Box::new(|| Ok(Vec::new())),
                },
            );
            // memories/<assistantId>.json
            let assistant_ids = self.db.with_conn(|conn| {
                let mut stmt =
                    conn.prepare("SELECT DISTINCT assistant_id FROM memory_file ORDER BY 1")?;
                let rows = stmt
                    .query_map([], |r| r.get::<_, String>(0))?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                Ok(rows)
            })?;
            for assistant_id in assistant_ids {
                let repo = crate::memory::MemoryRepository::new(self.db.clone());
                let files = repo.get_files(&assistant_id)?;
                let updated = files.iter().map(|f| f.updated_at).max().unwrap_or(0);
                let arr: Vec<Value> = files
                    .iter()
                    .map(|f| json!({ "path": f.path, "content": f.content }))
                    .collect();
                out.insert(
                    format!("memories/{assistant_id}.json"),
                    LocalEntry {
                        meta: ObjectMeta {
                            hash: String::new(),
                            size: 0,
                            updated_at: updated,
                        },
                        bytes: Some(serde_json::to_vec(&json!({ "files": arr }))?),
                        load: Box::new(|| Ok(Vec::new())),
                    },
                );
            }
        }

        if items.iter().any(|i| i == ITEM_FILES) {
            // files.json = managed_files 表整包；files/<rel> = 原始字节
            let rows = self.db.all_managed_files()?;
            let updated = rows.iter().map(|f| f.updated_at).max().unwrap_or(0);
            let json_rows = managed_files_json(&rows);
            out.insert(
                "files.json".into(),
                LocalEntry {
                    meta: ObjectMeta {
                        hash: String::new(),
                        size: 0,
                        updated_at: updated,
                    },
                    bytes: Some(serde_json::to_vec(&json!({ "files": json_rows }))?),
                    load: Box::new(|| Ok(Vec::new())),
                },
            );
            if self.files_root.exists() {
                let mut stack = vec![self.files_root.clone()];
                while let Some(dir) = stack.pop() {
                    for entry in fs_read_dir(&dir)? {
                        let entry = entry?;
                        let ft = entry.file_type()?;
                        if ft.is_dir() {
                            stack.push(entry.path());
                            continue;
                        }
                        let path = entry.path();
                        let rel = path
                            .strip_prefix(&self.files_root)
                            .context("file outside files_root")?
                            .to_string_lossy()
                            .replace('\\', "/");
                        let meta = entry.metadata()?;
                        out.insert(
                            format!("files/{rel}"),
                            LocalEntry {
                                meta: ObjectMeta {
                                    hash: String::new(),
                                    size: meta.len(),
                                    updated_at: epoch_ms(meta.modified()?),
                                },
                                bytes: None,
                                load: Box::new(move || Ok(std::fs::read(&path)?)),
                            },
                        );
                    }
                }
            }
        }

        Ok(out)
    }

    // ------------------------------------------------------------------
    // 远端应用
    // ------------------------------------------------------------------

    async fn apply_remote(&self, path: &str, bytes: &[u8]) -> Result<()> {
        if path == "settings.json" {
            let value: Value = serde_json::from_slice(bytes)?;
            let merged = merge_remote_settings(&self.settings.snapshot(), value)?;
            let store = self.settings.clone();
            store
                .update(|_| Ok::<_, crate::settings::UpdateError>(merged))
                .await
                .map_err(|e| anyhow!("settings apply: {}", e.message))?;
        } else if let Some(rest) = path.strip_prefix("conversations/") {
            let id = rest.trim_end_matches(".json");
            let value: Value = serde_json::from_slice(bytes)?;
            let (full, nodes) = conversation_from_json(id, &value)?;
            self.db.save_conversation(&full, &nodes)?;
        } else if path == "folders.json" {
            let value: Value = serde_json::from_slice(bytes)?;
            let folders = value
                .get("folders")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();
            self.db.replace_all_folders(
                folders
                    .iter()
                    .map(folder_from_json)
                    .collect::<Result<Vec<_>>>()?,
            )?;
        } else if let Some(rest) = path.strip_prefix("memories/") {
            let assistant_id = rest.trim_end_matches(".json");
            let value: Value = serde_json::from_slice(bytes)?;
            let files = value
                .get("files")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();
            let repo = crate::memory::MemoryRepository::new(self.db.clone());
            // 整对象 LWW：清掉远端没有的，再覆盖写远端的
            let wanted: Vec<String> = files
                .iter()
                .filter_map(|f| f.get("path").and_then(|v| v.as_str()).map(String::from))
                .collect();
            for existing in repo.get_files(assistant_id)? {
                if !wanted.contains(&existing.path) {
                    repo.delete_file(assistant_id, &existing.path, None)?;
                }
            }
            for f in &files {
                let p = f.get("path").and_then(|v| v.as_str()).unwrap_or("");
                let content = f.get("content").and_then(|v| v.as_str()).unwrap_or("");
                if p.is_empty() {
                    continue;
                }
                repo.write_file(assistant_id, p, content.to_string(), None)?;
            }
        } else if path == "files.json" {
            let value: Value = serde_json::from_slice(bytes)?;
            let rows = value
                .get("files")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();
            for row in rows
                .iter()
                .map(managed_file_from_json)
                .collect::<Result<Vec<_>>>()?
            {
                self.db.upsert_managed_file(&row)?;
            }
        } else if let Some(rel) = path.strip_prefix("files/") {
            let target = safe_join(&self.files_root, rel)?;
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&target, bytes)?;
        }
        Ok(())
    }

    fn delete_local(&self, path: &str) -> Result<()> {
        if let Some(rest) = path.strip_prefix("conversations/") {
            self.db
                .delete_conversation(rest.trim_end_matches(".json"))?;
        } else if let Some(rel) = path.strip_prefix("files/") {
            let target = safe_join(&self.files_root, rel)?;
            let _ = std::fs::remove_file(target);
            if let Some(id) = self.db.get_managed_file_by_path(rel)?.map(|r| r.id) {
                self.db.delete_managed_file(id)?;
            }
        }
        // settings/folders/memories/files.json 是整包对象，没有"本地删除"概念
        Ok(())
    }

    // ------------------------------------------------------------------
    // 单轮同步
    // ------------------------------------------------------------------

    /// 一轮；force=true 忽略 liveSyncEnabled（手动"立即同步"）。
    /// 返回 Some((pushed,pulled,deleted)) = 跑完了；None = 配置不足没跑。
    pub async fn sync_once(&self, force: bool) -> Result<Option<(u32, u32, u32)>> {
        let Some((base, token, items, live)) = self.config() else {
            self.set_status(|s| s.phase = "disabled".into());
            return Ok(None);
        };
        if !live && !force {
            return Ok(None);
        }
        let _guard = if force {
            self.busy.lock().await
        } else {
            match self.busy.try_lock() {
                Ok(g) => g,
                Err(_) => return Ok(None), // 已有轮在跑，循环轮直接跳过
            }
        };
        self.set_status(|s| s.phase = "syncing".into());
        let result = self.round(&base, &token, &items).await;
        match &result {
            Ok((p, q, _)) => {
                let (p, q) = (*p, *q);
                self.set_status(|s| {
                    s.phase = "idle".into();
                    s.last_sync_at = Some(Local::now().timestamp_millis());
                    s.last_error = None;
                    s.pushed_objects = p;
                    s.pulled_objects = q;
                });
            }
            Err(e) => {
                let msg = format!("{e:#}");
                self.set_status(|s| {
                    s.phase = "error".into();
                    s.last_error = Some(msg);
                });
            }
        }
        result.map(Some)
    }

    async fn round(&self, base: &str, token: &str, items: &[String]) -> Result<(u32, u32, u32)> {
        let dav = DavClient {
            http: reqwest::Client::builder()
                .timeout(std::time::Duration::from_secs(60))
                .build()?,
            base: base.to_string(),
            token: token.to_string(),
        };
        let manifest_path = format!("{LIVE_DIR}/{MANIFEST_NAME}");
        dav.mkcol(LIVE_DIR).await;
        let identity = sync_identity(base, token);
        let baseline = reset_baseline_if_target_changed(self.load_baseline(), &identity);
        // (c)(e) manifest 读取三原则：404 = 合法空（但基线非空时拒绝破坏性合并）；
        // 解析失败 ≠ 空——立刻中止本轮，绝不把损坏 manifest 当空索引（#8 根因）。
        let remote = match dav.get(&manifest_path).await? {
            Some(bytes) => serde_json::from_slice::<Manifest>(&bytes).map_err(|e| {
                anyhow!(
                    "remote manifest corrupt ({} bytes): {e} — aborting round to prevent cascade deletion",
                    bytes.len()
                )
            })?,
            None => {
                if !baseline.objects.is_empty() {
                    bail!(
                        "remote manifest 404 but local baseline has {} objects — refusing destructive merge (station data dir may have been switched or wiped)",
                        baseline.objects.len()
                    );
                }
                Manifest::empty(&self.device_id)
            }
        };

        // 本地对象表：marker 未变沿用 baseline hash（不重读正文）
        let mut entries: BTreeMap<String, LocalEntry> = self.enumerate_local(items)?;
        for (path, entry) in entries.iter_mut() {
            if entry.meta.hash.is_empty() {
                if let Some(prev) = baseline.objects.get(path) {
                    if prev.size == entry.meta.size && prev.updated_at == entry.meta.updated_at {
                        entry.meta.hash = prev.hash.clone();
                    }
                }
            }
            if entry.meta.hash.is_empty() {
                let bytes = match entry.bytes.take() {
                    Some(b) => b,
                    None => {
                        let load = std::mem::replace(&mut entry.load, Box::new(|| Ok(Vec::new())));
                        load()?
                    }
                };
                let hash = sha256_hex(&bytes);
                let size = bytes.len() as u64;
                entry.meta.hash = hash;
                entry.meta.size = size;
                entry.bytes = Some(bytes);
            }
        }

        // #35：本设备未改过字体（fontSyncDirty 未置位）时，推送 payload 的字体键
        // 回填电台现值（整对象 PUT 语义下剥键会删电台字体值）；拉取路径不动。
        if entries.contains_key("settings.json") {
            let dirty = self
                .settings
                .snapshot()
                .get("fontSyncDirty")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if !dirty {
                if let Ok(Some(rbytes)) = dav.get(&format!("{LIVE_DIR}/settings.json")).await {
                    if let Ok(rtree) = serde_json::from_slice::<Value>(&rbytes) {
                        let entry = entries
                            .get_mut("settings.json")
                            .ok_or_else(|| anyhow!("lost settings entry"))?;
                        let mut tree: Value = serde_json::from_slice(entry.ensure_bytes()?)?;
                        if inject_font_keys(&mut tree, &rtree) {
                            let nb = serde_json::to_vec(&tree)?;
                            entry.meta.hash = sha256_hex(&nb);
                            entry.meta.size = nb.len() as u64;
                            entry.bytes = Some(nb);
                        }
                    }
                }
            }
        }

        let mut pushed = 0u32;
        let mut pulled = 0u32;
        let mut deleted = 0u32;
        let mut changed = false;
        // B（Buliugu）：本轮发生对象传输的功能项集合（按项「上次同步」时间用）
        let mut item_touched: BTreeSet<&'static str> = BTreeSet::new();
        // 本轮收敛后的全量对象表（写 baseline/manifest 用）
        let mut converged: BTreeMap<String, ObjectMeta> = BTreeMap::new();
        // (a) 本轮显式 DELETE 掉的路径（合法本地删除传播到远端）：从新索引剔除
        let mut explicit_deleted: BTreeSet<String> = BTreeSet::new();

        let mut paths: Vec<String> = entries.keys().cloned().collect();
        for p in remote.objects.keys() {
            if !paths.iter().any(|x| x == p) {
                paths.push(p.clone());
            }
        }
        for p in baseline.objects.keys() {
            if !paths.iter().any(|x| x == p) {
                paths.push(p.clone());
            }
        }

        // (d) 批量远端删除预检：候选数 ≥ 阈值 → 删本地前先把字节导出隔离区
        let remote_delete_bulk = {
            let n = paths
                .iter()
                .filter(|p| {
                    remote.objects.get(*p).is_none()
                        && entries.contains_key(*p)
                        && baseline.objects.contains_key(*p)
                        && ((*p).starts_with("conversations/") || (*p).starts_with("files/"))
                })
                .count();
            if n >= REMOTE_DELETE_QUARANTINE_THRESHOLD {
                tracing::warn!(
                    count = n,
                    threshold = REMOTE_DELETE_QUARANTINE_THRESHOLD,
                    "bulk remote-delete detected — quarantining bodies before local delete (#8 guard)"
                );
                true
            } else {
                false
            }
        };

        for path in paths {
            let (pushed0, pulled0, deleted0) = (pushed, pulled, deleted);
            let lb = baseline.objects.get(&path).cloned();
            let lm = entries.get(&path).map(|e| e.meta.clone());
            let rm = remote.objects.get(&path).cloned();

            let local_changed = match (&lm, &lb) {
                (Some(m), Some(b)) => m.hash != b.hash,
                (Some(_), None) => true,
                (None, Some(_)) => true, // 本地删除
                (None, None) => false,
            };
            let remote_changed = match (&rm, &lb) {
                (Some(m), Some(b)) => m.hash != b.hash,
                (Some(_), None) => true,
                (None, Some(_)) => true, // 远端删除
                (None, None) => false,
            };
            if !local_changed && !remote_changed {
                if let Some(m) = lm {
                    converged.insert(path, m);
                }
                continue;
            }
            changed = true;

            match (lm.clone(), rm.clone()) {
                (Some(l), Some(r)) if l.hash == r.hash => {
                    converged.insert(path.clone(), l);
                }
                (Some(l), Some(r)) => {
                    // 双端都变：updatedAt 大者赢
                    if local_changed && remote_changed {
                        if l.updated_at >= r.updated_at {
                            // 本地赢：远端输家副本进 conflicts/，再覆盖推
                            if !path.starts_with("files/") {
                                if let Ok(Some(victim)) =
                                    dav.get(&format!("{LIVE_DIR}/{path}")).await
                                {
                                    let rev = remote.revision.max(1);
                                    let _ = dav
                                        .put(&format!("{LIVE_DIR}/conflicts/{path}@{rev}"), &victim)
                                        .await;
                                }
                            }
                            let bytes = entries
                                .get_mut(&path)
                                .ok_or_else(|| anyhow!("lost local object {path}"))?
                                .ensure_bytes()?
                                .clone();
                            dav.ensure_dirs(&format!("{LIVE_DIR}/{path}")).await;
                            dav.put(&format!("{LIVE_DIR}/{path}"), &bytes).await?;
                            pushed += 1;
                            converged.insert(path.clone(), l);
                        } else {
                            // 远端赢：拉取应用
                            if let Some(bytes) = dav.get(&format!("{LIVE_DIR}/{path}")).await? {
                                self.apply_remote(&path, &bytes).await?;
                                pulled += 1;
                            }
                            converged.insert(path.clone(), r);
                        }
                    } else if local_changed {
                        let bytes = entries
                            .get_mut(&path)
                            .ok_or_else(|| anyhow!("lost local object {path}"))?
                            .ensure_bytes()?
                            .clone();
                        dav.ensure_dirs(&format!("{LIVE_DIR}/{path}")).await;
                        dav.put(&format!("{LIVE_DIR}/{path}"), &bytes).await?;
                        pushed += 1;
                        converged.insert(path.clone(), l);
                    } else {
                        if let Some(bytes) = dav.get(&format!("{LIVE_DIR}/{path}")).await? {
                            self.apply_remote(&path, &bytes).await?;
                            pulled += 1;
                        }
                        converged.insert(path.clone(), r);
                    }
                }
                (Some(_), None) if lb.is_some() => {
                    // 远端删除（基线有 → 远端没了）
                    if path.starts_with("conversations/") || path.starts_with("files/") {
                        // 对象级数据：删除是合法意图，删本地（块内处理）
                    } else {
                        // 聚合整包对象（settings/folders/files.json/memories）：
                        // 远端缺失视为意外，反向补推修复
                        let bytes = entries
                            .get_mut(&path)
                            .ok_or_else(|| anyhow!("lost local object {path}"))?
                            .ensure_bytes()?
                            .clone();
                        dav.ensure_dirs(&format!("{LIVE_DIR}/{path}")).await;
                        dav.put(&format!("{LIVE_DIR}/{path}"), &bytes).await?;
                        pushed += 1;
                        if let Some(l) = lm.clone() {
                            converged.insert(path.clone(), l);
                        }
                    }
                }
                (Some(l), None) => {
                    // 本地独有新对象 → 推
                    let bytes = entries
                        .get_mut(&path)
                        .ok_or_else(|| anyhow!("lost local object {path}"))?
                        .ensure_bytes()?
                        .clone();
                    dav.ensure_dirs(&format!("{LIVE_DIR}/{path}")).await;
                    dav.put(&format!("{LIVE_DIR}/{path}"), &bytes).await?;
                    pushed += 1;
                    converged.insert(path.clone(), l);
                }
                (None, Some(_)) if lb.is_some() => {
                    // 本地删除（基线有 → 现在没了）：不拉回，交给下面的 DELETE 远端块
                }
                (None, Some(r)) => {
                    // 远端独有（基线没有=别设备新推）→ 拉
                    match dav.get(&format!("{LIVE_DIR}/{path}")).await? {
                        Some(bytes) => {
                            self.apply_remote(&path, &bytes).await?;
                            pulled += 1;
                            converged.insert(path.clone(), r);
                        }
                        None => {
                            // (b) 索引说有、正文 404：保留索引条目（新 manifest 不因它
                            // 掉条目——13P 事故里 21 条就是这么静默消失的），只警告；
                            // 正文可由其它设备补推。
                            tracing::warn!(
                                path = %path,
                                "manifest entry present but remote body 404 — keeping index entry"
                            );
                            converged.insert(path.clone(), r);
                        }
                    }
                }
                (None, None) => {
                    // 两边都没、基线有：双方同删 → 出表即可
                }
            }

            // 本地删除：远端还在 → DELETE 远端 + 出表
            if lm.is_none() && rm.is_some() && lb.is_some() {
                if items_cover(items, &path) {
                    dav.delete(&format!("{LIVE_DIR}/{path}")).await?;
                    deleted += 1;
                    explicit_deleted.insert(path.clone());
                } else if let Some(r) = rm.clone() {
                    // (g) 本地缺席发生在同步范围之外（items 缩圈/功能未启用）≠ 删除意图：
                    // 不传播 DELETE，远端对象保留进收敛表。
                    tracing::warn!(
                        path = %path,
                        "local absence outside sync scope — keeping remote object, not propagating delete"
                    );
                    converged.insert(path.clone(), r);
                }
            }
            // 远端删除：本地文件类对象还在 → 删本地
            if rm.is_none()
                && lm.is_some()
                && lb.is_some()
                && (path.starts_with("conversations/") || path.starts_with("files/"))
            {
                // (d) 批量远端删除守卫：先导出字节到本地隔离区再删（隔离区不参与同步）
                if remote_delete_bulk {
                    if let Some(entry) = entries.get_mut(&path) {
                        let bytes = entry.ensure_bytes()?.clone();
                        self.quarantine_bytes(&path, &bytes)?;
                    }
                }
                self.delete_local(&path)?;
                deleted += 1;
            }
            // B：本路径本轮有对象传输（推/拉/删任一）→ 标记对应功能项
            if pushed != pushed0 || pulled != pulled0 || deleted != deleted0 {
                if let Some(cat) = item_of_path(&path) {
                    item_touched.insert(cat);
                }
            }
        }

        // (a) 新索引 = 远端 ∪ 本地收敛 − 本轮显式删除：远端对象默认保留，
        // 不再因「本设备不认识它」而从 manifest 消失（13P 事故根因）。
        let mut new_objects: BTreeMap<String, ObjectMeta> = remote.objects.clone();
        for (p, m) in converged.iter() {
            new_objects.insert(p.clone(), m.clone());
        }
        for p in explicit_deleted.iter() {
            new_objects.remove(p);
        }

        // 铁律：零变更周期绝不写 manifest
        if changed {
            let mut manifest = remote.clone();
            manifest.revision += 1;
            manifest.updated_at = Local::now().timestamp_millis();
            manifest.writer = self.device_id.clone();
            manifest.objects = new_objects.clone();
            let bytes = serde_json::to_vec(&manifest)?;
            let tmp = format!(
                "{LIVE_DIR}/manifest.json.tmp-{}-{}",
                self.device_id, manifest.revision
            );
            dav.put(&tmp, &bytes).await?;
            if !dav.mov(&tmp, &manifest_path).await? {
                dav.put(&manifest_path, &bytes).await?;
                let _ = dav.delete(&tmp).await;
            }
            self.set_status(|s| s.manifest_revision = Some(manifest.revision));
        } else {
            self.set_status(|s| s.manifest_revision = Some(remote.revision));
        }

        // baseline 只在 manifest 写成功之后推进：索引没落盘而基线先走，
        // 下一轮会把「刚推上去的对象」误判成远端删除 → 级联事故（顺序交换）。
        // B（Buliugu）：各功能项上次同步时间随 baseline 持久化（重启不丢），
        // 本轮有传输的项刷新为当前时间；同时暴露给 SyncStatus 供备份页按项展示。
        let mut item_last_sync = baseline.item_last_sync.clone();
        if !item_touched.is_empty() {
            let now_ms = Local::now().timestamp_millis();
            for cat in item_touched {
                item_last_sync.insert(cat.to_string(), now_ms);
            }
        }
        self.save_baseline(&Baseline {
            identity: Some(identity),
            objects: new_objects,
            item_last_sync: item_last_sync.clone(),
        })?;
        self.set_status(|s| s.item_last_sync_at = item_last_sync);

        Ok((pushed, pulled, deleted))
    }

    // ------------------------------------------------------------------
    // baseline 持久化
    // ------------------------------------------------------------------

    fn load_baseline(&self) -> Baseline {
        std::fs::read(&self.baseline_path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    fn save_baseline(&self, baseline: &Baseline) -> Result<()> {
        if let Some(parent) = self.baseline_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut tmp = self.baseline_path.clone();
        tmp.set_extension("json.tmp");
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(&serde_json::to_vec(baseline)?)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, &self.baseline_path)?;
        Ok(())
    }

    /// (d) 批量远端删除守卫：删本地前把对象字节导出到隔离区，留恢复之路。
    /// 隔离区是纯本地目录，不参与同步、不镜像到远端。
    fn quarantine_bytes(&self, path: &str, bytes: &[u8]) -> Result<()> {
        let dir = self
            .baseline_path
            .parent()
            .ok_or_else(|| anyhow!("baseline path has no parent"))?;
        let stamp = Local::now().timestamp_millis();
        let dest_dir = dir.join(QUARANTINE_DIR).join(stamp.to_string());
        let dest = safe_join(&dest_dir, path)?;
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&dest, bytes)?;
        tracing::warn!(
            path = %path,
            bytes = bytes.len(),
            dest = %dest.display(),
            "remote-delete quarantine: bytes exported before local delete"
        );
        Ok(())
    }

    /// 连通性探测：GET manifest 区分 401（认证失败）/ 其它（网络不通）
    pub async fn test_connection(&self) -> Result<()> {
        let Some((base, token, _, _)) = self.config() else {
            bail!("station not configured (need enabled baseUrl + token)");
        };
        let dav = DavClient {
            http: reqwest::Client::builder()
                .timeout(std::time::Duration::from_secs(10))
                .build()?,
            base,
            token,
        };
        dav.get(&format!("{LIVE_DIR}/{MANIFEST_NAME}")).await?;
        Ok(())
    }
}

/// (f) device_id 持久化：同一数据目录跨进程复用同一 ID（manifest writer 字段
/// 可取证到「哪台设备哪一轮」），取代旧版每进程随机的 `win-xxxxxxxx`。
/// 存储：<baseline_dir>/device-id.json = { "deviceId": "...", "createdAt": ms }
pub fn load_or_create_device_id(baseline_dir: &Path) -> String {
    let path = baseline_dir.join("device-id.json");
    if let Ok(text) = std::fs::read_to_string(&path) {
        if let Ok(v) = serde_json::from_str::<Value>(&text) {
            if let Some(id) = v.get("deviceId").and_then(|v| v.as_str()) {
                if !id.is_empty() {
                    return id.to_string();
                }
            }
        }
    }
    let id = format!(
        "{}-{}",
        std::env::consts::OS,
        &uuid::Uuid::new_v4().to_string()[..8]
    );
    let doc = json!({ "deviceId": id, "createdAt": Local::now().timestamp_millis() });
    let _ = std::fs::create_dir_all(baseline_dir);
    let _ = std::fs::write(&path, serde_json::to_vec_pretty(&doc).unwrap_or_default());
    id
}

// ---------------------------------------------------------------------------
// 序列化辅助（Longwave 自定对象形状，camelCase 对齐 web-ui DTO）
// ---------------------------------------------------------------------------

fn conversation_json(full: &ConversationFull, nodes: &[NodeRow]) -> Value {
    let b = &full.base;
    json!({
        "conversation": {
            "id": b.id,
            "assistantId": b.assistant_id,
            "title": b.title,
            "isPinned": b.is_pinned,
            "folderId": b.folder_id,
            "createdAt": b.created_at,
            "updatedAt": b.updated_at,
            "config": serde_json::from_str::<Value>(&full.config).unwrap_or_else(|_| json!({})),
        },
        "nodes": nodes.iter().map(|n| json!({
            "id": n.id,
            "nodeIndex": n.node_index,
            "selectIndex": n.select_index,
            "messages": serde_json::from_str::<Value>(&n.messages).unwrap_or_else(|_| json!([])),
        })).collect::<Vec<_>>(),
    })
}

fn conversation_from_json(id: &str, value: &Value) -> Result<(ConversationFull, Vec<NodeRow>)> {
    let c = value
        .get("conversation")
        .ok_or_else(|| anyhow!("conversation object missing 'conversation'"))?;
    let base = ConversationRow {
        id: c
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or(id)
            .to_string(),
        assistant_id: required_str(c, "assistantId")?,
        title: c
            .get("title")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        is_pinned: c.get("isPinned").and_then(|v| v.as_bool()).unwrap_or(false),
        folder_id: c.get("folderId").and_then(|v| v.as_str()).map(String::from),
        created_at: c.get("createdAt").and_then(|v| v.as_i64()).unwrap_or(0),
        updated_at: c.get("updatedAt").and_then(|v| v.as_i64()).unwrap_or(0),
    };
    let config = match c.get("config") {
        Some(v @ Value::Object(_)) => serde_json::to_string(v)?,
        _ => "{}".into(),
    };
    let full = ConversationFull { base, config };
    let nodes = value
        .get("nodes")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|n| {
            Ok(NodeRow {
                id: required_str(n, "id")?,
                conversation_id: full.base.id.clone(),
                node_index: n.get("nodeIndex").and_then(|v| v.as_i64()).unwrap_or(0) as i32,
                select_index: n.get("selectIndex").and_then(|v| v.as_i64()).unwrap_or(0) as i32,
                messages: match n.get("messages") {
                    Some(v) => serde_json::to_string(v)?,
                    None => "[]".into(),
                },
            })
        })
        .collect::<Result<Vec<_>>>()?;
    Ok((full, nodes))
}

fn required_str(v: &Value, key: &str) -> Result<String> {
    v.get(key)
        .and_then(|x| x.as_str())
        .map(String::from)
        .ok_or_else(|| anyhow!("missing field {key}"))
}

fn folders_json(rows: Vec<FolderRow>) -> Vec<Value> {
    rows.into_iter()
        .map(|f| {
            json!({
                "id": f.id,
                "assistantId": f.assistant_id,
                "name": f.name,
                "sortIndex": f.sort_index,
                "createdAt": f.created_at,
            })
        })
        .collect()
}

fn folder_from_json(v: &Value) -> Result<FolderRow> {
    Ok(FolderRow {
        id: required_str(v, "id")?,
        assistant_id: required_str(v, "assistantId")?,
        name: v
            .get("name")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string(),
        sort_index: v.get("sortIndex").and_then(|x| x.as_i64()).unwrap_or(0) as i32,
        created_at: v.get("createdAt").and_then(|x| x.as_i64()).unwrap_or(0),
    })
}

fn managed_files_json(rows: &[ManagedFileRow]) -> Vec<Value> {
    rows.iter()
        .map(|f| {
            json!({
                "folder": f.folder,
                "relativePath": f.relative_path,
                "displayName": f.display_name,
                "mimeType": f.mime_type,
                "sizeBytes": f.size_bytes,
                "createdAt": f.created_at,
                "updatedAt": f.updated_at,
            })
        })
        .collect()
}

fn managed_file_from_json(v: &Value) -> Result<ManagedFileRow> {
    Ok(ManagedFileRow {
        id: 0,
        folder: required_str(v, "folder")?,
        relative_path: required_str(v, "relativePath")?,
        display_name: v
            .get("displayName")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string(),
        mime_type: v
            .get("mimeType")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string(),
        size_bytes: v.get("sizeBytes").and_then(|x| x.as_i64()).unwrap_or(0),
        created_at: v.get("createdAt").and_then(|x| x.as_i64()).unwrap_or(0),
        updated_at: v.get("updatedAt").and_then(|x| x.as_i64()).unwrap_or(0),
    })
}

fn safe_join(root: &Path, rel: &str) -> Result<PathBuf> {
    let mut p = root.to_path_buf();
    for comp in rel.split('/') {
        if comp.is_empty() || comp == "." {
            continue;
        }
        if comp == ".." || comp.contains(':') {
            bail!("invalid sync path: {rel}");
        }
        p.push(comp);
    }
    Ok(p)
}

/// 老 WebDAV 表单的 DATABASE 口径展开为 SETTINGS + CONVERSATIONS，
/// 并去掉重复项；其他值按原样保留。
fn normalize_sync_items(raw: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut push = |item: &str| {
        if !out.iter().any(|existing| existing == item) {
            out.push(item.to_string());
        }
    };
    for item in raw {
        if item == "DATABASE" {
            push(ITEM_SETTINGS);
            push(ITEM_CONVERSATIONS);
        } else {
            push(&item);
        }
    }
    out
}

/// (g) 路径属于哪个同步范围功能项；未知路径保守返回 true（保持旧行为不误伤）。
/// 用于「本地缺席是否代表删除意图」判定：缺席发生在同步范围之外（items 缩圈、
/// 功能未启用）≠ 删除意图，不得向远端传播 DELETE。
fn items_cover(items: &[String], path: &str) -> bool {
    let scope = if path == "settings.json" {
        ITEM_SETTINGS
    } else if path == "files.json" || path.starts_with("files/") {
        ITEM_FILES
    } else if path == "folders.json"
        || path.starts_with("conversations/")
        || path.starts_with("memories/")
    {
        ITEM_CONVERSATIONS
    } else {
        return true;
    };
    items.iter().any(|i| i == scope)
}

/// B（Buliugu）：路径属于哪个功能项（按项「上次同步」时间用）；
/// 未知路径（含 conflicts/ 隔离区）返回 None，不归属任何项。
fn item_of_path(path: &str) -> Option<&'static str> {
    if path == "settings.json" {
        Some(ITEM_SETTINGS)
    } else if path == "files.json" || path.starts_with("files/") {
        Some(ITEM_FILES)
    } else if path == "folders.json"
        || path.starts_with("conversations/")
        || path.starts_with("memories/")
    {
        Some(ITEM_CONVERSATIONS)
    } else {
        None
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let out = hasher.finalize();
    out.iter().map(|b| format!("{b:02x}")).collect()
}

fn fs_read_dir(dir: &Path) -> Result<std::fs::ReadDir> {
    std::fs::read_dir(dir).with_context(|| format!("read_dir {}", dir.display()))
}

fn epoch_ms(t: std::time::SystemTime) -> i64 {
    t.duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn file_meta(path: &Path) -> Result<(i64, u64)> {
    let meta = std::fs::metadata(path).with_context(|| format!("stat {}", path.display()))?;
    Ok((epoch_ms(meta.modified()?), meta.len()))
}

// ---------------------------------------------------------------------------
// 常驻循环
// ---------------------------------------------------------------------------

/// 自动同步间隔：`webDavConfig.syncIntervalMinutes`（分钟，可为小数：0.5 = 30 秒）。
/// - `<= 0` → None（仅手动：不跑定时轮，也不跑设置变更轮）
/// - 缺失 / 非数字 → 默认 30 秒（兼容旧版固定 30 秒节拍）
/// - 下限 1 秒（防手改 settings 写出热循环）
fn auto_sync_interval(tree: &Value) -> Option<std::time::Duration> {
    const DEFAULT_MINUTES: f64 = 0.5;
    const MIN_SECONDS: f64 = 1.0;
    let minutes = tree
        .get("webDavConfig")
        .and_then(|w| w.get("syncIntervalMinutes"))
        .and_then(Value::as_f64)
        .filter(|m| m.is_finite())
        .unwrap_or(DEFAULT_MINUTES);
    if minutes <= 0.0 {
        return None;
    }
    Some(std::time::Duration::from_secs_f64(
        (minutes * 60.0).max(MIN_SECONDS),
    ))
}

impl SyncEngine {
    /// 常驻循环：按 `syncIntervalMinutes` 定时轮（0 = 仅手动不自动跑）+ 设置变更 debounce 5s 一轮。
    /// 每轮结束（或设置变更）后重新读取间隔：改档立即按新间隔生效；启动首拍立即跑一轮（沿用旧 ticker 首拍行为）。
    /// liveSyncEnabled=false 时 sync_once(false) 内部自己跳过，循环只剩空转探测，成本为零。
    pub fn spawn_loop(self: &Arc<Self>) {
        let engine = Arc::clone(self);
        tokio::spawn(async move {
            let mut rx = engine.settings.subscribe();
            let mut immediate = true;
            loop {
                let interval = auto_sync_interval(&engine.settings.snapshot());
                let auto = interval.is_some();
                let delay = match interval {
                    Some(d) if immediate => Some(std::time::Duration::ZERO),
                    Some(d) => Some(d),
                    None => None,
                };
                immediate = false;
                // 仅手动：分支永不就绪，只等设置变更唤醒重算
                let tick = async move {
                    match delay {
                        Some(d) => tokio::time::sleep(d).await,
                        None => std::future::pending::<()>().await,
                    }
                };
                tokio::pin!(tick);
                tokio::select! {
                    _ = &mut tick => {
                        let _ = engine.sync_once(false).await;
                    }
                    r = rx.recv() => {
                        match r {
                            Ok(()) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                            Err(_) => break,
                        }
                        if !auto {
                            // 仅手动：只重算定时器（比如刚切回自动档），不自动同步
                            continue;
                        }
                        // debounce：等 5 秒静默窗口，吞掉窗口内的后续事件再跑一轮
                        loop {
                            tokio::time::sleep(std::time::Duration::from_secs(5)).await;
                            match rx.try_recv() {
                                Ok(()) | Err(tokio::sync::broadcast::error::TryRecvError::Lagged(_)) => continue,
                                _ => break,
                            }
                        }
                        let _ = engine.sync_once(false).await;
                    }
                }
            }
        });
    }
}

// ---------------------------------------------------------------------------
// tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_join_blocks_traversal() {
        assert!(safe_join(Path::new("/root"), "upload/a.png").is_ok());
        assert!(safe_join(Path::new("/root"), "../evil").is_err());
        assert!(safe_join(Path::new("/root"), "a/../b").is_err());
        assert!(safe_join(Path::new("/root"), "c:\\x").is_err());
    }

    #[test]
    fn auto_sync_interval_parses_minutes_and_manual() {
        let with = |v: Value| {
            auto_sync_interval(&json!({ "webDavConfig": { "syncIntervalMinutes": v } }))
        };
        // 缺失/非法 → 默认 30 秒（旧版固定节拍）
        assert_eq!(
            auto_sync_interval(&json!({})),
            Some(std::time::Duration::from_secs(30))
        );
        assert_eq!(
            auto_sync_interval(&json!({ "webDavConfig": {} })),
            Some(std::time::Duration::from_secs(30))
        );
        assert_eq!(with(json!("abc")), Some(std::time::Duration::from_secs(30)));
        // 0 / 负数 → 仅手动
        assert_eq!(with(json!(0)), None);
        assert_eq!(with(json!(-5)), None);
        // 30 秒档（0.5 分钟小数）与整分钟档
        assert_eq!(with(json!(0.5)), Some(std::time::Duration::from_secs(30)));
        assert_eq!(with(json!(5)), Some(std::time::Duration::from_secs(300)));
        assert_eq!(with(json!(60)), Some(std::time::Duration::from_secs(3600)));
        // 下限 1 秒
        assert_eq!(with(json!(0.001)), Some(std::time::Duration::from_secs(1)));
    }

    #[test]
    fn baseline_resets_only_when_sync_target_changes() {
        let mut objects = BTreeMap::new();
        objects.insert(
            "settings.json".to_string(),
            ObjectMeta {
                hash: "h".into(),
                size: 1,
                updated_at: 1,
            },
        );
        // 同一目标：基线原样保留
        let same = reset_baseline_if_target_changed(
            Baseline {
                identity: Some("same".into()),
                objects: objects.clone(),
                ..Default::default()
            },
            "same",
        );
        assert_eq!(same.objects.len(), 1);
        // 换站/换号：对象表清空，新站 404 不再撞破坏性合并守卫
        let moved = reset_baseline_if_target_changed(
            Baseline {
                identity: Some("old".into()),
                objects: objects.clone(),
                ..Default::default()
            },
            "new",
        );
        assert!(moved.objects.is_empty());
        assert_eq!(moved.identity.as_deref(), Some("new"));
        // 旧版 baseline（无 identity 字段）也能反序列化，并按「换目标」处理
        let legacy: Baseline = serde_json::from_str(r#"{"objects":{}}"#).unwrap();
        assert!(legacy.identity.is_none());
        assert!(reset_baseline_if_target_changed(legacy, "any")
            .objects
            .is_empty());
        // 身份是地址+令牌的摘要，换令牌或换地址都会变，且不含明文令牌
        assert_ne!(
            sync_identity("http://a", "t1"),
            sync_identity("http://a", "t2")
        );
        assert_ne!(
            sync_identity("http://a", "t"),
            sync_identity("http://b", "t")
        );
        assert!(!sync_identity("http://a", "lw_secret").contains("lw_secret"));
    }

    #[test]
    fn remote_settings_keep_local_credentials_and_live_flag() {
        let local = json!({
            "stationConfig": { "enabled": true, "baseUrl": "http://s", "token": "lw_local" },
            "webDavConfig": { "liveSyncEnabled": true, "items": ["SETTINGS"] },
            "themeId": "black"
        });
        // 老站数据：没有 liveSyncEnabled 字段 → 保留本机开关，其余照远端
        let merged = merge_remote_settings(
            &local,
            json!({ "themeId": "minimal", "webDavConfig": { "items": ["CONVERSATIONS"] } }),
        )
        .unwrap();
        assert_eq!(merged["themeId"], "minimal");
        assert_eq!(merged["webDavConfig"]["liveSyncEnabled"], true);
        assert_eq!(merged["webDavConfig"]["items"][0], "CONVERSATIONS");
        // 凭据面永远用本地
        assert_eq!(merged["stationConfig"]["token"], "lw_local");
        // 远端显式给出 false → 尊重远端
        let merged = merge_remote_settings(
            &local,
            json!({ "webDavConfig": { "liveSyncEnabled": false } }),
        )
        .unwrap();
        assert_eq!(merged["webDavConfig"]["liveSyncEnabled"], false);
        // 本地没有 stationConfig 时，远端也不能塞进来
        let merged = merge_remote_settings(
            &json!({}),
            json!({ "stationConfig": { "token": "leak" }, "webDavConfig": {} }),
        )
        .unwrap();
        assert!(merged.get("stationConfig").is_none());
        // 本地没有开关时，不凭空造字段
        let merged = merge_remote_settings(&json!({}), json!({ "themeId": "black" })).unwrap();
        assert!(merged.get("webDavConfig").is_none());
    }

    #[test]
    fn conversation_roundtrip_json() {
        let full = ConversationFull {
            base: ConversationRow {
                id: "c1".into(),
                assistant_id: "a1".into(),
                title: "t".into(),
                is_pinned: true,
                folder_id: None,
                created_at: 1,
                updated_at: 2,
            },
            config: r#"{"enableWebSearch":true}"#.into(),
        };
        let nodes = vec![NodeRow {
            id: "n1".into(),
            conversation_id: "c1".into(),
            node_index: 0,
            select_index: 0,
            messages: r#"[{"role":"user"}]"#.into(),
        }];
        let v = conversation_json(&full, &nodes);
        let (f2, n2) = conversation_from_json("c1", &v).unwrap();
        assert_eq!(f2.base.title, "t");
        assert!(f2.base.is_pinned);
        assert_eq!(n2[0].messages, nodes[0].messages);
        assert_eq!(f2.config, r#"{"enableWebSearch":true}"#);
    }

    #[test]
    fn legacy_database_items_expand() {
        assert_eq!(
            normalize_sync_items(["DATABASE".to_string(), "FILES".to_string()]),
            vec!["SETTINGS", "CONVERSATIONS", "FILES"]
        );
        assert_eq!(
            normalize_sync_items(["SETTINGS", "DATABASE", "FILES"].map(String::from)),
            vec!["SETTINGS", "CONVERSATIONS", "FILES"]
        );
    }

    #[test]
    fn items_cover_maps_scopes() {
        let all = vec![
            ITEM_SETTINGS.to_string(),
            ITEM_CONVERSATIONS.to_string(),
            ITEM_FILES.to_string(),
        ];
        assert!(items_cover(&all, "settings.json"));
        assert!(items_cover(&all, "conversations/c1.json"));
        assert!(items_cover(&all, "folders.json"));
        assert!(items_cover(&all, "memories/m1.json"));
        assert!(items_cover(&all, "files/a.png"));
        assert!(items_cover(&all, "files.json"));
        // 缩圈场景：只勾 settings → conversations/files 缺席 ≠ 删除意图
        let only_settings = vec![ITEM_SETTINGS.to_string()];
        assert!(items_cover(&only_settings, "settings.json"));
        assert!(!items_cover(&only_settings, "conversations/c1.json"));
        assert!(!items_cover(&only_settings, "files/a.png"));
        // 未知路径保守 true（保持旧行为）
        assert!(items_cover(&only_settings, "whatever/x.json"));
    }

    #[test]
    fn device_id_persists_and_is_os_prefixed() {
        let dir = std::env::temp_dir().join(format!("lw-device-id-test-{}", uuid::Uuid::new_v4()));
        let id1 = load_or_create_device_id(&dir);
        let id2 = load_or_create_device_id(&dir);
        assert_eq!(id1, id2, "same dir must reuse the same device_id across processes");
        assert!(id1.starts_with(&format!("{}-", std::env::consts::OS)));
        assert!(dir.join("device-id.json").is_file());
        let other = std::env::temp_dir().join(format!("lw-device-id-test-{}", uuid::Uuid::new_v4()));
        assert_ne!(id1, load_or_create_device_id(&other), "different dirs get different ids");
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&other);
    }
}

#[cfg(test)]
mod font_sync_tests {
    use super::*;

    #[test]
    fn item_of_path_classifies_sync_categories() {
        assert_eq!(item_of_path("settings.json"), Some(ITEM_SETTINGS));
        assert_eq!(item_of_path("files.json"), Some(ITEM_FILES));
        assert_eq!(item_of_path("files/a/b.png"), Some(ITEM_FILES));
        assert_eq!(item_of_path("folders.json"), Some(ITEM_CONVERSATIONS));
        assert_eq!(
            item_of_path("conversations/x/y.json"),
            Some(ITEM_CONVERSATIONS)
        );
        assert_eq!(item_of_path("memories/m.json"), Some(ITEM_CONVERSATIONS));
        // conflicts/ 隔离区与未知路径不归属任何功能项
        assert_eq!(item_of_path("conflicts/settings.json@1"), None);
        assert_eq!(item_of_path("manifest.json"), None);
    }

    #[test]
    fn baseline_roundtrips_item_last_sync() {
        let mut b = Baseline::default();
        b.item_last_sync.insert(ITEM_SETTINGS.to_string(), 123);
        let json = serde_json::to_vec(&b).unwrap();
        let back: Baseline = serde_json::from_slice(&json).unwrap();
        assert_eq!(back.item_last_sync.get(ITEM_SETTINGS), Some(&123));
        // 旧格式（无 item_last_sync 字段）→ 空 map，兼容不报错
        let old = serde_json::json!({"identity": null, "objects": {}});
        let back2: Baseline = serde_json::from_value(old).unwrap();
        assert!(back2.item_last_sync.is_empty());
    }

    #[test]
    fn inject_backfills_remote_font_when_local_stale() {
        let mut local = serde_json::json!({"displaySetting": {"fontSizeRatio": 1}, "themeId": "x"});
        let remote = serde_json::json!({"displaySetting": {"fontSizeRatio": 1.25, "fontWeight": 700}});
        assert!(inject_font_keys(&mut local, &remote));
        assert_eq!(local["displaySetting"]["fontSizeRatio"], serde_json::json!(1.25));
        assert_eq!(local["displaySetting"]["fontWeight"], serde_json::json!(700));
        assert_eq!(local["themeId"], serde_json::json!("x"), "其余键不动");
    }

    #[test]
    fn inject_noop_when_remote_lacks_keys_or_local_equal() {
        let mut local = serde_json::json!({"displaySetting": {"fontSizeRatio": 1}});
        let remote = serde_json::json!({"displaySetting": {"fontSizeRatio": 1}});
        assert!(!inject_font_keys(&mut local, &remote), "相等不重序列化");
        let remote2 = serde_json::json!({"themeId": "y"});
        let mut local2 = serde_json::json!({"displaySetting": {"fontWeight": 500}});
        assert!(!inject_font_keys(&mut local2, &remote2), "电台缺键不回填");
        assert_eq!(local2["displaySetting"]["fontWeight"], serde_json::json!(500));
    }

    #[test]
    fn merge_keeps_local_font_dirty_flag() {
        let local = serde_json::json!({"fontSyncDirty": true, "stationConfig": {"a": 1}});
        let remote = serde_json::json!({"fontSyncDirty": false, "themeId": "t"});
        let merged = merge_remote_settings(&local, remote).unwrap();
        assert_eq!(merged["fontSyncDirty"], serde_json::json!(true), "脏标记本地优先");
        assert_eq!(merged["stationConfig"]["a"], serde_json::json!(1));
        assert_eq!(merged["themeId"], serde_json::json!("t"));
    }
}
