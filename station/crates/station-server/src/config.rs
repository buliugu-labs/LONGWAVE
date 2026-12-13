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
    /// TLS 证书（PEM 全链，服务器证书+中间证书）路径；与 tlsKeyFile 同时非空即启用 TLS 双监听
    pub tls_cert_file: String,
    /// TLS 私钥（PKCS#8 PEM）路径
    pub tls_key_file: String,
    /// TLS 监听端口（双监听过渡期与 HTTP 端口并存）；0 = 启用 TLS 时用默认 19443
    pub tls_port: u16,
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
            tls_cert_file: String::new(),
            tls_key_file: String::new(),
            tls_port: 0,
            users: BTreeMap::new(),
            tokens: BTreeMap::new(),
            admin_user: String::new(),
            admin_password: String::new(),
        }
    }
}

impl StationConfig {
    /// 启用 TLS 且未配置 `tlsPort` 时的默认 TLS 端口（双监听过渡期与 HTTP 19080 并存）。
    pub const DEFAULT_TLS_PORT: u16 = 19443;

    /// TLS 是否启用 = 证书与私钥路径都非空。
    pub fn tls_enabled(&self) -> bool {
        !self.tls_cert_file.trim().is_empty() && !self.tls_key_file.trim().is_empty()
    }

    /// 实际 TLS 监听端口：`tlsPort` > 0 用它，否则 `DEFAULT_TLS_PORT`。
    pub fn effective_tls_port(&self) -> u16 {
        if self.tls_port > 0 {
            self.tls_port
        } else {
            Self::DEFAULT_TLS_PORT
        }
    }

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
        self.validate_tls().map_err(anyhow::Error::msg)?;
        Ok(())
    }

    /// TLS 三项规则（证书/私钥成对、tlsPort 不单独出现、与 HTTP 端口不同）；返回人类可读错误。
    /// `validate()` 与管理台改配置接口共用。
    pub fn validate_tls(&self) -> Result<(), String> {
        let cert_set = !self.tls_cert_file.trim().is_empty();
        let key_set = !self.tls_key_file.trim().is_empty();
        if cert_set != key_set {
            return Err("tlsCertFile and tlsKeyFile must be set together".to_string());
        }
        if !cert_set && self.tls_port > 0 {
            return Err("tlsPort requires tlsCertFile and tlsKeyFile".to_string());
        }
        if cert_set && self.effective_tls_port() == self.port {
            return Err("tlsPort must differ from port (dual-listen needs two distinct ports)".to_string());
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
    fn tls_defaults_to_disabled() {
        let cfg = StationConfig::default();
        assert!(!cfg.tls_enabled());
        assert_eq!(cfg.effective_tls_port(), StationConfig::DEFAULT_TLS_PORT);
        assert!(cfg.validate().is_ok());
    }

    #[test]
    fn validate_tls_field_rules() {
        // 只设证书不设私钥 → 拒绝
        let mut cfg = StationConfig {
            tls_cert_file: "cert.pem".into(),
            ..StationConfig::default()
        };
        assert!(cfg.validate().is_err());
        // 成对设置 → 通过（端口自动取默认 19443）
        cfg.tls_key_file = "key.pem".into();
        assert!(cfg.validate().is_ok());
        assert!(cfg.tls_enabled());
        assert_eq!(cfg.effective_tls_port(), 19443);
        // 只设 tlsPort → 拒绝
        let mut cfg = StationConfig {
            tls_port: 19443,
            ..StationConfig::default()
        };
        assert!(cfg.validate().is_err());
        // tlsPort 与 port 冲突 → 拒绝
        let mut cfg = StationConfig {
            tls_cert_file: "cert.pem".into(),
            tls_key_file: "key.pem".into(),
            tls_port: 19080,
            ..StationConfig::default()
        };
        assert!(cfg.validate().is_err());
        // 显式 tlsPort 且不与 port 冲突 → 通过
        cfg.tls_port = 19443;
        assert!(cfg.validate().is_ok());
        assert_eq!(cfg.effective_tls_port(), 19443);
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
