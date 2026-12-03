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
        let text = std::fs::read_to_string(file)?;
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
        Ok(())
    }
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
