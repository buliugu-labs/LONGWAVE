//! 电台配置：`station.json`（camelCase，与 Kotlin 参照实现同形，便于存量目录迁移）。
//!
//! 配置缺省即内置默认值；CLI 覆盖在 `main.rs` 完成。

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// 与 Kotlin 参照实现 `SyncServerConfig` 同形（camelCase）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct StationConfig {
    /// `::` = 双栈单监听；无 IPv6 栈时自动降级 0.0.0.0
    pub host: String,
    pub port: u16,
    /// WebDAV 存储根；per-user 隔离为 `<root>/<username>/`
    pub root: String,
    /// WebDAV 挂载前缀
    pub mount: String,
    /// 管理端挂载前缀（S2 起使用）
    pub admin_mount: String,
    pub users_file: String,
    /// 终端 Bearer token 库（可吊销）
    pub tokens_file: String,
    /// AI provider 元数据（S3；不含 key）
    pub providers_file: String,
    /// AI provider key 独立密文文件（S3；Unix 0600）
    pub provider_secrets_file: String,
    /// 账号引擎数据根（S4）：`<engineDir>/<username>/` 存会话库 / settings / files
    pub engine_dir: String,
    pub log_file: String,
    /// 明文仅作迁移引导（落盘一律 bcrypt）
    pub users: BTreeMap<String, String>,
    /// 明文仅作迁移引导（落盘一律 sha256）
    pub tokens: BTreeMap<String, String>,
    pub admin_user: String,
    pub admin_password: String,
}

impl Default for StationConfig {
    fn default() -> Self {
        Self {
            host: "::".into(),
            port: 19080,
            root: "webdav-data".into(),
            mount: "/dav".into(),
            admin_mount: "/admin".into(),
            users_file: "users.json".into(),
            tokens_file: "tokens.json".into(),
            providers_file: "providers.json".into(),
            provider_secrets_file: "provider-secrets.json".into(),
            engine_dir: "engine-data".into(),
            log_file: String::new(),
            users: BTreeMap::new(),
            tokens: BTreeMap::new(),
            admin_user: String::new(),
            admin_password: String::new(),
        }
    }
}

impl StationConfig {
    pub fn load(path: &str) -> anyhow::Result<Self> {
        let file = std::path::Path::new(path);
        if !file.is_file() {
            return Ok(Self::default());
        }
        let text = crate::users::read_json_text(file)?;
        Ok(serde_json::from_str(&text)?)
    }

    /// 规范化挂载前缀（补前导 `/`、去尾 `/`）。
    pub fn normalized_mount(&self) -> String {
        normalize_mount(&self.mount)
    }

    pub fn normalized_admin_mount(&self) -> String {
        normalize_mount(&self.admin_mount)
    }

    /// 启动前校验：挂载点不能为空，且管理端与数据面不能同路径。
    pub fn validate(&self) -> anyhow::Result<()> {
        let mount = self.normalized_mount();
        if mount.is_empty() {
            anyhow::bail!("mount must be non-empty (e.g. /dav)");
        }
        if self.normalized_admin_mount().is_empty() {
            anyhow::bail!("adminMount must be non-empty (e.g. /admin)");
        }
        if mount == self.normalized_admin_mount() {
            anyhow::bail!("adminMount must differ from mount");
        }
        // 四个 JSON 库不能落到同一个文件，否则一次持久化会覆盖另一类数据。
        let files = [
            ("usersFile", &self.users_file),
            ("tokensFile", &self.tokens_file),
            ("providersFile", &self.providers_file),
            ("providerSecretsFile", &self.provider_secrets_file),
        ];
        for (index, (name, path)) in files.iter().enumerate() {
            if path.trim().is_empty() {
                anyhow::bail!("{name} must be non-empty");
            }
            for (other_name, other_path) in &files[index + 1..] {
                if path.trim() == other_path.trim() {
                    anyhow::bail!("{name} and {other_name} must point to different files");
                }
            }
        }
        if self.engine_dir.trim().is_empty() {
            anyhow::bail!("engineDir must be non-empty");
        }
        if paths_overlap(&self.root, &self.engine_dir) {
            anyhow::bail!("engineDir and root must not overlap (WebDAV would expose engine data)");
        }
        Ok(())
    }
}

/// 两个路径是否相等或互相包含（用绝对路径做词法比较，不要求目录已存在）。
pub fn paths_overlap(a: &str, b: &str) -> bool {
    let a = std::path::absolute(a).unwrap_or_else(|_| std::path::PathBuf::from(a));
    let b = std::path::absolute(b).unwrap_or_else(|_| std::path::PathBuf::from(b));
    a == b || a.starts_with(&b) || b.starts_with(&a)
}

pub fn normalize_mount(v: &str) -> String {
    let trimmed = v.trim().trim_end_matches('/');
    if trimmed.is_empty() || trimmed == "/" {
        String::new()
    } else if trimmed.starts_with('/') {
        trimmed.to_string()
    } else {
        format!("/{trimmed}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlap_detects_equal_and_nested_paths() {
        assert!(paths_overlap("webdav-data", "webdav-data"));
        assert!(paths_overlap("webdav-data", "webdav-data/alice"));
        assert!(paths_overlap("webdav-data/alice", "webdav-data"));
    }

    #[test]
    fn overlap_allows_sibling_and_prefix_named_paths() {
        assert!(!paths_overlap("webdav-data", "engine-data"));
        assert!(!paths_overlap("data", "data2"));
        assert!(!paths_overlap("data/engine", "data/engine2"));
    }

    #[test]
    fn validate_rejects_overlapping_engine_dir() {
        let mut cfg = StationConfig {
            root: "webdav-data".into(),
            engine_dir: "webdav-data/engine".into(),
            ..StationConfig::default()
        };
        assert!(cfg.validate().is_err());

        cfg.engine_dir = "engine-data".into();
        assert!(cfg.validate().is_ok());
    }
}
