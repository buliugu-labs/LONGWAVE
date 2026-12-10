//! 本地备份（M6）：zip 导出 + 导入暂存 + 启动时安装。
//!
//! 归档形状（Longwave 自立门户格式，不兼容安卓备份）：
//! - `settings.json`          —— 设置树快照（恒有）
//! - `longwave.db`            —— VACUUM INTO 产出的独立一致 SQLite 快照
//! - `files/<相对路径>`        —— 托管文件（upload/xxx.png 等，与 managed_files 相对路径一致）
//!
//! 恢复流程对齐安卓端 PendingRestore 思路（journal + 原子目录发布 + 重启前安装）：
//! import 把 payload 落进暂存目录并原子 rename 为 `pending/`；下次启动在打开
//! SettingsStore/Db 之前调 `apply_pending_restore` 覆盖落位，中断可重放（journal 最后删）。

use std::fs;
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use serde::Deserialize;
use serde_json::Value;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::db::Db;

pub const ARCHIVE_SETTINGS: &str = "settings.json";
pub const ARCHIVE_DATABASE: &str = "longwave.db";
pub const ARCHIVE_FILES_PREFIX: &str = "files/";

/// 暂存恢复的发布目录名（放在 db/settings 同级的数据目录下）
pub const PENDING_RESTORE_DIR: &str = "backup-restore/pending";
const JOURNAL_NAME: &str = "journal.json";

/// 归档 payload 清单（journal.json）
#[derive(Debug, Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct Journal {
    staged_at: i64,
    include_database: bool,
    include_files: bool,
}

pub struct BackupPaths {
    pub settings: PathBuf,
    pub db: PathBuf,
    pub files_root: PathBuf,
}

impl BackupPaths {
    pub fn pending_root(&self) -> PathBuf {
        self.settings
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."))
            .join(PENDING_RESTORE_DIR)
    }
}

// ---------------------------------------------------------------------------
// 导出
// ---------------------------------------------------------------------------

/// 生成备份 zip 字节。`db` 用 VACUUM INTO 拿一致快照（含已提交 WAL），不进热库文件。
pub fn create_backup_zip(
    paths: &BackupPaths,
    db: &Db,
    settings_tree: &Value,
    include_database: bool,
    include_files: bool,
) -> Result<Vec<u8>> {
    let buf = Cursor::new(Vec::new());
    let mut zip = ZipWriter::new(buf);
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    zip.start_file(ARCHIVE_SETTINGS, opts)
        .context("zip settings entry")?;
    let settings_text = serde_json::to_string(settings_tree)?;
    zip.write_all(settings_text.as_bytes())?;

    if include_database {
        let staging = paths
            .db
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."))
            .join(".backup-snapshot");
        fs::create_dir_all(&staging)?;
        let snap = staging.join(ARCHIVE_DATABASE);
        let _ = fs::remove_file(&snap);
        let snap_str = snap.to_string_lossy().into_owned();
        db.with_conn(|conn| {
            conn.execute("VACUUM main INTO ?", [&snap_str])?;
            Ok(())
        })
        .with_context(|| format!("VACUUM INTO {}", snap.display()))?;
        let bytes = fs::read(&snap).with_context(|| format!("read snapshot {}", snap.display()))?;
        let _ = fs::remove_file(&snap);
        let _ = fs::remove_dir_all(&staging);

        zip.start_file(ARCHIVE_DATABASE, opts)
            .context("zip db entry")?;
        zip.write_all(&bytes)?;
    }

    if include_files && paths.files_root.exists() {
        let root = paths.files_root.clone();
        let mut stack = vec![root.clone()];
        while let Some(dir) = stack.pop() {
            for entry in fs::read_dir(&dir).with_context(|| format!("read_dir {}", dir.display()))? {
                let entry = entry?;
                let ft = entry.file_type()?;
                if ft.is_dir() {
                    stack.push(entry.path());
                } else if ft.is_file() {
                    let rel = entry
                        .path()
                        .strip_prefix(&root)
                        .context("file outside files_root")?
                        .to_string_lossy()
                        .replace('\\', "/");
                    zip.start_file(format!("{ARCHIVE_FILES_PREFIX}{rel}"), opts)
                        .with_context(|| format!("zip file entry {rel}"))?;
                    let data = fs::read(entry.path())?;
                    zip.write_all(&data)?;
                }
            }
        }
    }

    let writer = zip.finish().context("zip finish")?;
    Ok(writer.into_inner())
}

// ---------------------------------------------------------------------------
// 导入暂存
// ---------------------------------------------------------------------------

/// 校验并暂存备份 zip。已有未生效的暂存 → Err（前端据此提示先重启）。
/// 返回本次实际收录的内容，供调用方写 lastBackupTime 之类的记录。
pub fn stage_restore(
    paths: &BackupPaths,
    archive: &[u8],
    include_database: bool,
    include_files: bool,
) -> Result<()> {
    let pending = paths.pending_root();
    if pending.exists() {
        bail!("A backup restore is already pending. Restart the app first.");
    }
    let staging = pending.with_file_name("pending.staging");
    let _ = fs::remove_dir_all(&staging);
    fs::create_dir_all(staging.join("payload")).context("create staging")?;

    let mut reader = ZipArchive::new(Cursor::new(archive))
        .map_err(|e| anyhow::anyhow!("Not a valid zip archive: {e}"))?;

    let mut saw_settings = false;
    let mut saw_database = false;
    let mut saw_files = false;

    for i in 0..reader.len() {
        let mut file = reader.by_index(i)?;
        // zip 里统一 '/'，但导入别的来源的包时防御性归一化
        let name = file.name().replace('\\', "/");
        let target = if name == ARCHIVE_SETTINGS {
            saw_settings = true;
            staging.join(ARCHIVE_SETTINGS)
        } else if name == ARCHIVE_DATABASE {
            if !include_database {
                continue;
            }
            saw_database = true;
            staging.join("payload").join(ARCHIVE_DATABASE)
        } else if let Some(rel) = name.strip_prefix(ARCHIVE_FILES_PREFIX) {
            if !include_files || rel.is_empty() {
                continue;
            }
            // 路径穿越防护：纯成分检查（不碰磁盘，canonicalize 在暂存期不可用）
            let mut clean = PathBuf::from("payload").join("files");
            for comp in rel.split('/') {
                if comp.is_empty() || comp == "." {
                    continue;
                }
                if comp == ".." || comp.contains(':') || comp.contains(std::path::is_separator) {
                    bail!("Invalid backup entry: {name}");
                }
                clean.push(comp);
            }
            saw_files = true;
            staging.join(clean)
        } else {
            continue;
        };
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut out = fs::File::create(&target)?;
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            let n = file.read(&mut buf)?;
            if n == 0 {
                break;
            }
            out.write_all(&buf[..n])?;
        }
    }

    if !saw_settings && !saw_database {
        bail!("No selected data found in the backup");
    }

    // 暂存库必须能打开且版本不高于当前二进制（拒绝高版本包/坏包）
    let staged_db = staging.join("payload").join(ARCHIVE_DATABASE);
    if staged_db.exists() {
        let conn = rusqlite::Connection::open(&staged_db)
            .with_context(|| format!("open staged {}", staged_db.display()))?;
        let version: i32 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        if version > crate::db::SCHEMA_VERSION {
            bail!(
                "Backup database is newer than this app (schema v{version} > v{})",
                crate::db::SCHEMA_VERSION
            );
        }
        drop(conn);
    }

    let journal = Journal {
        staged_at: chrono::Local::now().timestamp_millis(),
        include_database: saw_database,
        include_files: saw_files,
    };
    fs::write(
        staging.join(JOURNAL_NAME),
        serde_json::to_vec(&journal)?,
    )?;

    // 原子发布：rename 整目录，中断最坏留下 .staging（下次 import 前清）
    if let Some(parent) = pending.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::rename(&staging, &pending).with_context(|| {
        format!(
            "publish {} -> {}",
            staging.display(),
            pending.display()
        )
    })?;
    Ok(())
}

/// 启动早期（打开 SettingsStore/Db 之前）应用暂存恢复。
/// 返回 true = 本次启动装了备份，调用方需要重建 FTS 索引。幂等：journal 最后删。
pub fn apply_pending_restore(paths: &BackupPaths) -> Result<bool> {
    let pending = paths.pending_root();
    let journal_path = pending.join(JOURNAL_NAME);
    if !journal_path.exists() {
        return Ok(false);
    }
    let journal: Journal = serde_json::from_slice(&fs::read(&journal_path)?)?;

    if journal.include_database {
        let staged_db = pending.join("payload").join(ARCHIVE_DATABASE);
        if staged_db.exists() {
            // 覆盖当前库前先把 WAL/SHM 一并清掉，避免旧 WAL 混进新库
            let wal = format!("{}-wal", paths.db.display());
            let shm = format!("{}-shm", paths.db.display());
            let _ = fs::remove_file(&wal);
            let _ = fs::remove_file(&shm);
            fs::copy(&staged_db, &paths.db).with_context(|| {
                format!("install db from {}", staged_db.display())
            })?;
        }
    }

    let staged_settings = pending.join(ARCHIVE_SETTINGS);
    if staged_settings.exists() {
        if let Some(parent) = paths.settings.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(&staged_settings, &paths.settings).with_context(|| {
            format!("install settings from {}", staged_settings.display())
        })?;
    }

    if journal.include_files {
        let staged_files = pending.join("payload/files");
        if staged_files.exists() {
            copy_tree(&staged_files, &paths.files_root)?;
        }
    }

    fs::remove_dir_all(&pending)
        .with_context(|| format!("remove {}", pending.display()))?;
    Ok(true)
}

fn copy_tree(from: &Path, to: &Path) -> Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let ft = entry.file_type()?;
        let target = to.join(entry.file_name());
        if ft.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn temp_paths(tag: &str) -> BackupPaths {
        let dir = std::env::temp_dir().join(format!("lw-backup-{tag}-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(dir.join("files/upload")).unwrap();
        BackupPaths {
            settings: dir.join("settings.json"),
            db: dir.join("longwave.sqlite"),
            files_root: dir.join("files"),
        }
    }

    #[test]
    fn export_import_apply_roundtrip() {
        let paths = temp_paths("roundtrip");
        // 真库 + 一行数据 + 一个附件
        let db = Db::open(&paths.db).unwrap();
        db.conversation_count().unwrap();
        fs::write(paths.files_root.join("upload/a.txt"), b"hello").unwrap();

        let tree = json!({"a": 1});
        let zip = create_backup_zip(&paths, &db, &tree, true, true).unwrap();

        // 改盘后导入 → 重启应用 → 全部回滚
        fs::write(paths.settings.clone(), r#"{"a":2}"#).unwrap();
        fs::write(paths.files_root.join("upload/b.txt"), b"newer").unwrap();
        stage_restore(&paths, &zip, true, true).unwrap();
        assert!(paths.pending_root().exists());
        assert!(apply_pending_restore(&paths).unwrap());
        assert!(!paths.pending_root().exists());
        assert_eq!(fs::read_to_string(&paths.settings).unwrap(), "{\"a\":1}");
        // 附件按覆盖式合并（不删本地多出文件，同安卓端语义）
        assert!(paths.files_root.join("upload/b.txt").exists());
        assert_eq!(fs::read_to_string(paths.files_root.join("upload/a.txt")).unwrap(), "hello");
        let _ = fs::remove_dir_all(paths.settings.parent().unwrap());
    }

    #[test]
    fn stage_rejects_double_pending() {
        let paths = temp_paths("double");
        let db = Db::open(&paths.db).unwrap();
        let zip = create_backup_zip(&paths, &db, &json!({}), false, false).unwrap();
        stage_restore(&paths, &zip, true, true).unwrap();
        assert!(stage_restore(&paths, &zip, true, true).is_err());
        let _ = fs::remove_dir_all(paths.settings.parent().unwrap());
    }
}
