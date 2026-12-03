//! 终端 Bearer token 库（D9）：token 明文只在签发时出现一次，落盘只存 sha256。
//!
//! ```json
//! { "version": 1, "tokens": [
//!   { "id": "a1b2c3d4e5f6a7b8", "user": "rikka", "hash": "<sha256hex>",
//!     "label": "desktop", "createdAt": 1764312340000, "lastUsedAt": 0 }
//! ] }
//! ```
//!
//! 与用户解耦：token 指向的用户被删除后，该 token 自动失效（DAV 侧校验用户仍存在）。
//! 管理 API 的签发/吊销在 S2 落地；S1 提供 CLI `--token user:token` 引导。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::RwLock;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::users::{atomic_write, now_ms};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenEntry {
    pub id: String,
    pub user: String,
    pub hash: String,
    #[serde(default)]
    pub label: String,
    #[serde(default, rename = "createdAt")]
    pub created_at: i64,
    #[serde(default, rename = "lastUsedAt")]
    pub last_used_at: i64,
}

#[derive(Debug, Serialize, Deserialize)]
struct TokensFileData {
    #[serde(default = "default_version")]
    version: u32,
    #[serde(default)]
    tokens: Vec<TokenEntry>,
}

fn default_version() -> u32 {
    1
}

pub struct TokenStore {
    file: PathBuf,
    tokens: RwLock<BTreeMap<String, TokenEntry>>,
}

impl TokenStore {
    pub fn load(path: impl AsRef<Path>) -> anyhow::Result<Self> {
        let file = path.as_ref().to_path_buf();
        let mut tokens = BTreeMap::new();
        if file.is_file() {
            let text = crate::users::read_json_text(&file)?;
            let text = text.trim();
            if !text.is_empty() {
                let data: TokensFileData = serde_json::from_str(text).map_err(|e| {
                    anyhow::anyhow!("tokens.json at {} is corrupted: {e}", file.display())
                })?;
                for entry in data.tokens {
                    tokens.insert(entry.id.clone(), entry);
                }
            }
        }
        Ok(Self {
            file,
            tokens: RwLock::new(tokens),
        })
    }

    pub fn path(&self) -> &Path {
        &self.file
    }

    /// 引导导入 `user -> token` 明文（幂等：同 user 已有同 hash 则跳过）。
    pub fn import_plaintext(&self, map: &BTreeMap<String, String>) -> anyhow::Result<bool> {
        if map.is_empty() {
            return Ok(false);
        }
        let mut tokens = self.tokens.write().unwrap();
        let mut changed = false;
        for (user, token) in map {
            let hash = hash_token(token);
            if tokens.values().any(|t| t.user == *user && t.hash == hash) {
                continue;
            }
            let entry = TokenEntry {
                id: id_for_hash(&hash),
                user: user.clone(),
                hash,
                label: "bootstrap".into(),
                created_at: now_ms(),
                last_used_at: 0,
            };
            tokens.insert(entry.id.clone(), entry);
            changed = true;
        }
        drop(tokens);
        if changed {
            self.persist()?;
        }
        Ok(changed)
    }

    /// 签发 token（S2 管理 API 用；S1 测试直接调用）。
    pub fn add(&self, user: &str, token: &str, label: &str) -> anyhow::Result<TokenEntry> {
        let hash = hash_token(token);
        let entry = TokenEntry {
            id: id_for_hash(&hash),
            user: user.to_string(),
            hash,
            label: label.to_string(),
            created_at: now_ms(),
            last_used_at: 0,
        };
        self.tokens
            .write()
            .unwrap()
            .insert(entry.id.clone(), entry.clone());
        self.persist()?;
        Ok(entry)
    }

    /// 校验明文 token，返回所属用户名（不校验用户是否存在，由调用方决定）。
    pub fn verify(&self, token: &str) -> Option<String> {
        let hash = hash_token(token);
        self.tokens
            .read()
            .unwrap()
            .values()
            .find(|t| t.hash == hash)
            .map(|t| t.user.clone())
    }

    pub fn remove(&self, id: &str) -> anyhow::Result<bool> {
        let removed = self.tokens.write().unwrap().remove(id).is_some();
        if removed {
            self.persist()?;
        }
        Ok(removed)
    }

    pub fn list(&self) -> Vec<TokenEntry> {
        self.tokens.read().unwrap().values().cloned().collect()
    }

    fn persist(&self) -> anyhow::Result<()> {
        let data = {
            let tokens = self.tokens.read().unwrap();
            TokensFileData {
                version: 1,
                tokens: tokens.values().cloned().collect(),
            }
        };
        let json = serde_json::to_string_pretty(&data)?;
        atomic_write(&self.file, json.as_bytes())
    }
}

pub fn hash_token(token: &str) -> String {
    hex::encode(Sha256::digest(token.as_bytes()))
}

fn id_for_hash(hash: &str) -> String {
    hash[..16].to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_verify_remove() {
        let dir = tempfile::tempdir().unwrap();
        let store = TokenStore::load(dir.path().join("tokens.json")).unwrap();
        let entry = store.add("rikka", "lw_secret", "desktop").unwrap();
        assert_eq!(store.verify("lw_secret").as_deref(), Some("rikka"));
        assert!(store.verify("lw_wrong").is_none());

        let reloaded = TokenStore::load(dir.path().join("tokens.json")).unwrap();
        assert_eq!(reloaded.verify("lw_secret").as_deref(), Some("rikka"));

        assert!(store.remove(&entry.id).unwrap());
        assert!(store.verify("lw_secret").is_none());
    }

    #[test]
    fn plaintext_import_is_idempotent() {
        let dir = tempfile::tempdir().unwrap();
        let store = TokenStore::load(dir.path().join("tokens.json")).unwrap();
        let map = BTreeMap::from([("rikka".to_string(), "lw_boot".to_string())]);
        assert!(store.import_plaintext(&map).unwrap());
        assert!(!store.import_plaintext(&map).unwrap());
        assert_eq!(store.verify("lw_boot").as_deref(), Some("rikka"));
    }

    #[test]
    fn token_is_never_stored_in_plaintext() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tokens.json");
        let store = TokenStore::load(&path).unwrap();
        store.add("rikka", "lw_plain", "").unwrap();
        let text = std::fs::read_to_string(path).unwrap();
        assert!(!text.contains("lw_plain"));
        assert!(text.contains(&hash_token("lw_plain")));
    }
}
