//! 用户存储：`users.json`（bcrypt 哈希 + 管理员标记），进程内缓存 + 读写锁。
//!
//! 与 Kotlin 参照实现逐字段同形，存量 `users.json` 可直接读取：
//! ```json
//! { "version": 1, "users": [
//!   { "name": "rikka", "hash": "$2b$10$...", "admin": true, "createdAt": 1764312340000 }
//! ] }
//! ```
//!
//! 用户名限制 `[A-Za-z0-9_-]{2,64}`，因为用户名直接当数据目录名用（per-user 隔离）。

use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::RwLock;

use serde::{Deserialize, Serialize};

const BCRYPT_COST: u32 = 10;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserEntry {
    pub name: String,
    pub hash: String,
    #[serde(default)]
    pub admin: bool,
    #[serde(default, rename = "createdAt")]
    pub created_at: i64,
}

#[derive(Debug, Serialize, Deserialize)]
struct UsersFileData {
    #[serde(default = "default_version")]
    version: u32,
    #[serde(default)]
    users: Vec<UserEntry>,
}

fn default_version() -> u32 {
    1
}

pub struct UserStore {
    file: PathBuf,
    users: RwLock<BTreeMap<String, UserEntry>>,
}

impl UserStore {
    pub fn load(path: impl AsRef<Path>) -> anyhow::Result<Self> {
        let file = path.as_ref().to_path_buf();
        let mut users = BTreeMap::new();
        if file.is_file() {
            let text = read_json_text(&file)?;
            let text = text.trim();
            if !text.is_empty() {
                let data: UsersFileData = serde_json::from_str(text).map_err(|e| {
                    // 落盘文件损坏时绝不静默清空：抛出让运维先手动备份修复
                    anyhow::anyhow!("users.json at {} is corrupted: {e}", file.display())
                })?;
                for entry in data.users {
                    users.insert(entry.name.clone(), entry);
                }
            }
        }
        Ok(Self {
            file,
            users: RwLock::new(users),
        })
    }

    pub fn path(&self) -> &Path {
        &self.file
    }

    /// 迁移 config 里的明文 users（已是 bcrypt 的直接保留），返回是否发生了变更。
    pub fn import_plaintext(&self, map: &BTreeMap<String, String>) -> anyhow::Result<bool> {
        if map.is_empty() {
            return Ok(false);
        }
        let mut users = self.users.write().unwrap();
        let mut changed = false;
        for (name, pass) in map {
            if users.contains_key(name) {
                continue;
            }
            if !valid_username(name) {
                tracing::warn!("skip invalid username in config: {name}");
                continue;
            }
            let stored = if is_bcrypt_hash(pass) {
                pass.clone()
            } else {
                hash_password(pass)?
            };
            users.insert(
                name.clone(),
                UserEntry {
                    name: name.clone(),
                    hash: stored,
                    admin: false,
                    created_at: now_ms(),
                },
            );
            changed = true;
        }
        drop(users);
        if changed {
            self.persist()?;
        }
        Ok(changed)
    }

    /// 幂等建号/改密：已存在则只更新密码，管理员标记保留。
    pub fn upsert(&self, name: &str, password: &str, admin: bool) -> anyhow::Result<UserEntry> {
        if !valid_username(name) {
            anyhow::bail!("invalid username (allowed: [A-Za-z0-9_-]{{2,64}}): {name}");
        }
        let entry = {
            let mut users = self.users.write().unwrap();
            let old = users.get(name);
            let entry = UserEntry {
                name: name.to_string(),
                hash: hash_password(password)?,
                admin: admin || old.is_some_and(|o| o.admin),
                created_at: old.map_or_else(now_ms, |o| o.created_at),
            };
            users.insert(name.to_string(), entry.clone());
            entry
        };
        self.persist()?;
        Ok(entry)
    }

    /// 首次启动注册：仅当用户表为空时创建管理员，检查与写入在同一把写锁内，
    /// 并发请求只有一个能成功。返回 `None` 表示电台已完成初始化。
    pub fn create_first_admin(
        &self,
        name: &str,
        password: &str,
    ) -> anyhow::Result<Option<UserEntry>> {
        if !valid_username(name) {
            anyhow::bail!("invalid username (allowed: [A-Za-z0-9_-]{{2,64}}): {name}");
        }
        let entry = {
            let mut users = self.users.write().unwrap();
            if !users.is_empty() {
                return Ok(None);
            }
            let entry = UserEntry {
                name: name.to_string(),
                hash: hash_password(password)?,
                admin: true,
                created_at: now_ms(),
            };
            users.insert(name.to_string(), entry.clone());
            entry
        };
        self.persist()?;
        Ok(Some(entry))
    }

    pub fn verify(&self, name: &str, password: &str) -> Option<UserEntry> {
        let entry = self.users.read().unwrap().get(name)?.clone();
        verify_password(password, &entry.hash).then_some(entry)
    }

    pub fn get(&self, name: &str) -> Option<UserEntry> {
        self.users.read().unwrap().get(name).cloned()
    }

    pub fn list(&self) -> Vec<UserEntry> {
        self.users.read().unwrap().values().cloned().collect()
    }

    pub fn has_admins(&self) -> bool {
        self.users.read().unwrap().values().any(|u| u.admin)
    }

    pub fn is_empty(&self) -> bool {
        self.users.read().unwrap().is_empty()
    }

    pub fn remove(&self, name: &str) -> anyhow::Result<bool> {
        let removed = self.users.write().unwrap().remove(name).is_some();
        if removed {
            self.persist()?;
        }
        Ok(removed)
    }

    /// 原子写：tmp + rename（对齐 Live Sync manifest 的做法）。
    fn persist(&self) -> anyhow::Result<()> {
        let data = {
            let users = self.users.read().unwrap();
            UsersFileData {
                version: 1,
                users: users.values().cloned().collect(),
            }
        };
        let json = serde_json::to_string_pretty(&data)?;
        atomic_write(&self.file, json.as_bytes())
    }
}

pub fn valid_username(name: &str) -> bool {
    (2..=64).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

pub fn hash_password(plain: &str) -> anyhow::Result<String> {
    bcrypt::hash(plain, BCRYPT_COST).map_err(|e| anyhow::anyhow!("bcrypt hash failed: {e}"))
}

pub fn verify_password(plain: &str, hash: &str) -> bool {
    bcrypt::verify(plain, hash).unwrap_or(false)
}

fn is_bcrypt_hash(s: &str) -> bool {
    s.starts_with("$2a$") || s.starts_with("$2b$") || s.starts_with("$2y$")
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// 读取 JSON 文本并去掉可能存在的 UTF-8 BOM（Windows 记事本/部分 PowerShell
/// 写出的文件会带 BOM，serde_json 会报 "expected value at line 1 column 1"）。
pub fn read_json_text(path: &Path) -> anyhow::Result<String> {
    let text = std::fs::read_to_string(path)?;
    Ok(text.strip_prefix('\u{feff}').unwrap_or(&text).to_string())
}

/// tmp 写入后替换目标；Windows 上 rename 不能覆盖已存在文件，故先删后 rename，
/// 失败再降级 copy + remove（与 Kotlin 参照实现一致）。
pub fn atomic_write(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    atomic_write_mode(path, bytes, None)
}

/// 敏感文件（AI key 等）用：Unix 上 tmp 与最终文件都设 0600。
/// Windows 没有等价 mode，权限由 NTFS ACL 决定（默认继承目录 ACL）。
pub fn atomic_write_private(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    #[cfg(unix)]
    {
        atomic_write_mode(path, bytes, Some(0o600))
    }
    #[cfg(not(unix))]
    {
        atomic_write_mode(path, bytes, None)
    }
}

fn atomic_write_mode(path: &Path, bytes: &[u8], mode: Option<u32>) -> anyhow::Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    let tmp = path.with_file_name(format!(
        "{}.tmp",
        path.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("station")
    ));
    // 私密文件：清掉可能残留的 tmp，确保随后的 create 以 0600 生效
    // （OpenOptions::mode 只在新建时应用）。
    #[cfg(unix)]
    if mode.is_some() {
        let _ = std::fs::remove_file(&tmp);
    }
    {
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        if let Some(mode) = mode {
            use std::os::unix::fs::OpenOptionsExt as _;
            options.mode(mode);
        }
        #[cfg(not(unix))]
        let _ = mode;
        let mut f = options.open(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    if path.exists() {
        std::fs::remove_file(path)?;
    }
    if std::fs::rename(&tmp, path).is_err() {
        std::fs::copy(&tmp, path)?;
        let _ = std::fs::remove_file(&tmp);
    }
    #[cfg(unix)]
    if let Some(mode) = mode {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_store() -> (tempfile::TempDir, UserStore) {
        let dir = tempfile::tempdir().unwrap();
        let store = UserStore::load(dir.path().join("users.json")).unwrap();
        (dir, store)
    }

    #[test]
    fn upsert_verify_basics() {
        let (_dir, s) = temp_store();
        assert!(s.is_empty());
        s.upsert("rikka", "secret123", true).unwrap();
        assert!(!s.is_empty());
        assert!(s.has_admins());
        assert!(s.verify("rikka", "secret123").is_some());
        assert!(s.verify("rikka", "wrong-pass").is_none());
        assert!(s.verify("nope", "secret123").is_none());

        // 同名再 upsert = 改密，admin 标记保留
        s.upsert("rikka", "newpass456", false).unwrap();
        assert!(s.verify("rikka", "secret123").is_none());
        assert!(s.verify("rikka", "newpass456").unwrap().admin);
    }

    #[test]
    fn persist_reload_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("users2.json");
        UserStore::load(&path)
            .unwrap()
            .upsert("alice", "passphrase1", false)
            .unwrap();
        let reloaded = UserStore::load(&path).unwrap();
        assert!(reloaded.verify("alice", "passphrase1").is_some());
        assert!(reloaded.verify("alice", "passphrase2").is_none());
    }

    #[test]
    fn plaintext_import_migration() {
        let (_dir, s) = temp_store();
        let map = BTreeMap::from([("bob".to_string(), "plaintext".to_string())]);
        assert!(s.import_plaintext(&map).unwrap());
        assert!(s.verify("bob", "plaintext").is_some());
        assert!(!s.import_plaintext(&map).unwrap());
    }

    #[test]
    fn first_admin_only_once() {
        let (_dir, s) = temp_store();
        assert!(s.is_empty());

        let first = s.create_first_admin("root", "rootpass1").unwrap();
        assert_eq!(first.unwrap().name, "root");
        assert!(s.has_admins());
        assert!(s.verify("root", "rootpass1").is_some());

        // 已有账号后不能再走首次注册
        assert!(
            s.create_first_admin("other", "otherpass1")
                .unwrap()
                .is_none()
        );
        assert!(s.verify("other", "otherpass1").is_none());
        assert_eq!(s.list().len(), 1);

        // 非法用户名同样拒绝
        let (_dir2, empty) = temp_store();
        assert!(empty.create_first_admin("../evil", "password1").is_err());
        assert!(empty.is_empty());
    }

    #[test]
    fn invalid_username_rejected() {
        let (_dir, s) = temp_store();
        let bad = ["a", "with space", "../evil", "中文名", &"a".repeat(65)];
        for name in bad {
            assert!(
                s.upsert(name, "password1", false).is_err(),
                "should reject: {name}"
            );
        }
    }

    #[test]
    fn corrupted_file_is_not_silently_cleared() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("users.json");
        std::fs::write(&path, "{ not json").unwrap();
        assert!(UserStore::load(&path).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{ not json");
    }
}
