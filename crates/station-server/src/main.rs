//! 长波电台（Longwave Station）服务端。
//!
//! S0 骨架：配置加载（station.json + CLI 覆盖）+ `/healthz` 探活。
//! 后续里程碑：
//!   S1 WebDAV 数据面（LIVE_SYNC_PROTOCOL.md）
//!   S2 管理 API + WebUI + 数据搬迁 + 打包
//!   S3 AI 代理（/v1：chat 归一化流 + providers CRUD + search）
//!
//! 决策记录见 STATION_PLAN.md §0.5（D1–D15）。

use std::collections::BTreeMap;
use std::net::SocketAddr;

use axum::{Router, routing::get};
use clap::Parser;
use serde::{Deserialize, Serialize};
use socket2::{Domain, Protocol, Socket, Type};

const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Parser)]
#[command(name = "LongwaveStation", version, about = "Longwave Station server")]
struct Cli {
    /// 配置文件路径（缺省 station.json；不存在则用内置默认值）
    #[arg(long, default_value = "station.json")]
    config: String,
    #[arg(long)]
    host: Option<String>,
    #[arg(long)]
    port: Option<u16>,
    #[arg(long)]
    root: Option<String>,
    #[arg(long)]
    mount: Option<String>,
    #[arg(long = "admin-mount")]
    admin_mount: Option<String>,
    #[arg(long = "users-file")]
    users_file: Option<String>,
    #[arg(long = "log-file")]
    log_file: Option<String>,
    /// 引导管理员 name:pass（可重复，幂等）
    #[arg(long = "admin")]
    admin: Vec<String>,
    /// 引导普通用户 name:pass（可重复）
    #[arg(long = "user")]
    user: Vec<String>,
}

/// 与 Kotlin 参照实现同形（camelCase），方便存量数据目录迁移（D1/D14）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct StationConfig {
    /// '::' = 双栈单监听；无 IPv6 栈时降级 0.0.0.0
    host: String,
    port: u16,
    /// WebDAV 存储根；per-user 隔离为 <root>/<username>/
    root: String,
    /// WebDAV 挂载前缀
    mount: String,
    /// 管理端挂载前缀
    admin_mount: String,
    users_file: String,
    log_file: String,
    /// 明文仅作迁移引导（S1 起 bcrypt 落盘 users.json）
    users: BTreeMap<String, String>,
    admin_user: String,
    admin_password: String,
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
            log_file: String::new(),
            users: BTreeMap::new(),
            admin_user: String::new(),
            admin_password: String::new(),
        }
    }
}

impl StationConfig {
    fn load(path: &str) -> anyhow::Result<Self> {
        let file = std::path::Path::new(path);
        if !file.is_file() {
            return Ok(Self::default());
        }
        let text = std::fs::read_to_string(file)?;
        Ok(serde_json::from_str(&text)?)
    }

    fn apply_cli(mut self, cli: &Cli) -> anyhow::Result<Self> {
        if let Some(v) = &cli.host {
            self.host = v.clone();
        }
        if let Some(v) = cli.port {
            self.port = v;
        }
        if let Some(v) = &cli.root {
            self.root = v.clone();
        }
        if let Some(v) = &cli.mount {
            self.mount = normalize_mount(v);
        }
        if let Some(v) = &cli.admin_mount {
            self.admin_mount = normalize_mount(v);
        }
        if let Some(v) = &cli.users_file {
            self.users_file = v.clone();
        }
        if let Some(v) = &cli.log_file {
            self.log_file = v.clone();
        }
        for spec in &cli.admin {
            let (name, pass) = split_credential(spec)?;
            self.admin_user = name;
            self.admin_password = pass;
        }
        for spec in &cli.user {
            let (name, pass) = split_credential(spec)?;
            self.users.insert(name, pass);
        }
        Ok(self)
    }
}

fn normalize_mount(v: &str) -> String {
    if v.starts_with('/') {
        v.to_string()
    } else {
        format!("/{v}")
    }
}

fn split_credential(spec: &str) -> anyhow::Result<(String, String)> {
    match spec.split_once(':') {
        Some((name, pass)) if !name.is_empty() => Ok((name.to_string(), pass.to_string())),
        _ => anyhow::bail!("bad credential '{spec}' (want name:pass)"),
    }
}

/// '::' / '0.0.0.0' / 具体地址 → SocketAddr（v6 字面量自动加方括号）
fn bind_addr(host: &str, port: u16) -> anyhow::Result<SocketAddr> {
    let text = if host.contains(':') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    };
    text.parse()
        .map_err(|e| anyhow::anyhow!("invalid bind address '{text}': {e}"))
}

async fn healthz() -> String {
    format!("ok {VERSION}")
}

/// 绑定监听 socket。
///
/// `::` 需要显式 `IPV6_V6ONLY=0`：Windows 默认开启 V6ONLY，tokio 直接 bind 会变成
/// 只收 IPv6（127.0.0.1 连不上）。关闭后一个 socket 同时收 IPv4+IPv6（对齐 D 计划）。
fn make_listener(host: &str, port: u16) -> anyhow::Result<std::net::TcpListener> {
    let addr = bind_addr(host, port)?;
    let domain = if addr.is_ipv6() {
        Domain::IPV6
    } else {
        Domain::IPV4
    };
    let socket = Socket::new(domain, Type::STREAM, Some(Protocol::TCP))?;
    socket.set_reuse_address(true)?;
    if addr.is_ipv6() {
        socket.set_only_v6(false)?;
    }
    socket.bind(&addr.into())?;
    socket.listen(1024)?;
    socket.set_nonblocking(true)?;
    Ok(socket.into())
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let cli = Cli::parse();
    let cfg = StationConfig::load(&cli.config)?.apply_cli(&cli)?;

    let (listener, actual_host) = match make_listener(&cfg.host, cfg.port) {
        Ok(l) => (l, cfg.host.clone()),
        Err(e) if cfg.host == "::" => {
            tracing::warn!("cannot bind '::' ({e}), falling back to 0.0.0.0 (IPv4 only)");
            (make_listener("0.0.0.0", cfg.port)?, "0.0.0.0".to_string())
        }
        Err(e) => return Err(e),
    };
    let listener = tokio::net::TcpListener::from_std(listener)?;

    tracing::info!("version   : {VERSION}");
    tracing::info!("root      : {}", cfg.root);
    tracing::info!("mount     : {}", cfg.mount);
    tracing::info!("admin     : {}", cfg.admin_mount);
    tracing::info!(
        "users     : {}",
        if cfg.users.is_empty() && cfg.admin_user.is_empty() {
            "<none - open access, debug only>".to_string()
        } else {
            cfg.users.keys().cloned().collect::<Vec<_>>().join(", ")
        }
    );

    let app = Router::new().route("/healthz", get(healthz));
    let stack = if actual_host.contains(':') {
        "dual-stack"
    } else {
        "IPv4"
    };
    tracing::info!("listening : {stack} http://{actual_host}:{}", cfg.port);
    axum::serve(listener, app).await?;
    Ok(())
}
