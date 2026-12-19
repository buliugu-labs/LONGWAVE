//! LongwaveStation 启动入口：配置加载（`station.json` + CLI 覆盖）+ 双栈监听（+ 可选 TLS 双监听）。

mod tls;

use std::net::SocketAddr;
use std::sync::Arc;

use clap::Parser;
use socket2::{Domain, Protocol, Socket, Type};

use station_server::access_log::SyncAccessLog;
use station_server::admin::AdminService;
use station_server::ai::V1Service;
use station_server::config::{StationConfig, normalize_mount};
use station_server::dav::DavService;
use station_server::providers::ProviderStore;
use station_server::storage::StorageRoot;
use station_server::tokens::TokenStore;
use station_server::users::UserStore;
use station_server::{AppState, VERSION};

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
    #[arg(long = "tokens-file")]
    tokens_file: Option<String>,
    #[arg(long = "providers-file")]
    providers_file: Option<String>,
    #[arg(long = "provider-secrets-file")]
    provider_secrets_file: Option<String>,
    #[arg(long = "engine-dir")]
    engine_dir: Option<String>,
    #[arg(long = "log-file")]
    log_file: Option<String>,
    /// 引导管理员 name:pass（可重复，幂等）
    #[arg(long = "admin")]
    admin: Vec<String>,
    /// 引导普通用户 name:pass（可重复，幂等）
    #[arg(long = "user")]
    user: Vec<String>,
    /// 引导终端 Bearer token user:token（可重复；落盘存 sha256 与明文，管理端可再次复制）
    #[arg(long = "token")]
    token: Vec<String>,
    /// TLS 证书文件（PEM 全链）；与 --tls-key-file 同时给出即启用 HTTPS 双监听
    #[arg(long = "tls-cert-file")]
    tls_cert_file: Option<String>,
    /// TLS 私钥文件（PKCS#8 PEM）
    #[arg(long = "tls-key-file")]
    tls_key_file: Option<String>,
    /// TLS 监听端口（缺省 0 = 启用 TLS 时用默认 19443）
    #[arg(long = "tls-port")]
    tls_port: Option<u16>,
}

impl Cli {
    fn apply(mut self, cfg: &mut StationConfig) -> anyhow::Result<()> {
        if let Some(v) = self.host.take() {
            cfg.host = v;
        }
        if let Some(v) = self.port.take() {
            cfg.port = v;
        }
        if let Some(v) = self.root.take() {
            cfg.root = v;
        }
        if let Some(v) = self.mount.take() {
            cfg.mount = normalize_mount(&v);
        }
        if let Some(v) = self.admin_mount.take() {
            cfg.admin_mount = normalize_mount(&v);
        }
        if let Some(v) = self.users_file.take() {
            cfg.users_file = v;
        }
        if let Some(v) = self.tokens_file.take() {
            cfg.tokens_file = v;
        }
        if let Some(v) = self.providers_file.take() {
            cfg.providers_file = v;
        }
        if let Some(v) = self.provider_secrets_file.take() {
            cfg.provider_secrets_file = v;
        }
        if let Some(v) = self.engine_dir.take() {
            cfg.engine_dir = v;
        }
        if let Some(v) = self.log_file.take() {
            cfg.log_file = v;
        }
        if let Some(v) = self.tls_cert_file.take() {
            cfg.tls_cert_file = v;
        }
        if let Some(v) = self.tls_key_file.take() {
            cfg.tls_key_file = v;
        }
        if let Some(v) = self.tls_port.take() {
            cfg.tls_port = v;
        }
        for spec in self.admin {
            let (name, pass) = split_credential(&spec, "--admin")?;
            cfg.admin_user = name;
            cfg.admin_password = pass;
        }
        for spec in self.user {
            let (name, pass) = split_credential(&spec, "--user")?;
            cfg.users.insert(name, pass);
        }
        for spec in self.token {
            let (user, token) = split_credential(&spec, "--token")?;
            cfg.tokens.insert(user, token);
        }
        Ok(())
    }
}

fn split_credential(spec: &str, flag: &str) -> anyhow::Result<(String, String)> {
    match spec.split_once(':') {
        Some((name, pass)) if !name.is_empty() => Ok((name.to_string(), pass.to_string())),
        _ => anyhow::bail!("bad {flag} value '{spec}' (want name:value)"),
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

/// 绑定监听 socket。
///
/// `::` 需要显式 `IPV6_V6ONLY=0`：Windows 默认开启 V6ONLY，tokio 直接 bind 会变成
/// 只收 IPv6（127.0.0.1 连不上）。关闭后一个 socket 同时收 IPv4+IPv6。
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

/// 绑定监听；`::` 无 IPv6 栈时自动降级 `0.0.0.0`（返回实际绑定 host，供日志/二次绑定复用）。
fn listen(host: &str, port: u16) -> anyhow::Result<(std::net::TcpListener, String)> {
    match make_listener(host, port) {
        Ok(l) => Ok((l, host.to_string())),
        Err(e) if host == "::" => {
            tracing::warn!("cannot bind '::' ({e}), falling back to 0.0.0.0 (IPv4 only)");
            Ok((make_listener("0.0.0.0", port)?, "0.0.0.0".to_string()))
        }
        Err(e) => Err(e),
    }
}

fn bootstrap(cfg: &StationConfig, config_path: &str) -> anyhow::Result<AppState> {
    std::fs::create_dir_all(&cfg.root)?;

    let store = Arc::new(UserStore::load(&cfg.users_file)?);
    if store.import_plaintext(&cfg.users)? {
        tracing::info!(
            "migrated plaintext users from config into {} (bcrypt)",
            cfg.users_file
        );
    }
    if !cfg.admin_user.is_empty()
        && !cfg.admin_password.is_empty()
        && store.get(&cfg.admin_user).is_none()
    {
        store.upsert(&cfg.admin_user, &cfg.admin_password, true)?;
        tracing::info!("bootstrapped admin user '{}'", cfg.admin_user);
    }

    let tokens = Arc::new(TokenStore::load(&cfg.tokens_file)?);
    if tokens.import_plaintext(&cfg.tokens)? {
        tracing::info!(
            "migrated plaintext tokens from config into {} (sha256 + plaintext)",
            cfg.tokens_file
        );
    }

    let access_log = Arc::new(SyncAccessLog::new(&cfg.log_file));
    let storage = Arc::new(StorageRoot::new(&cfg.root));
    let providers = Arc::new(ProviderStore::load(
        &cfg.providers_file,
        &cfg.provider_secrets_file,
    )?);
    // #29 job log 目录：与 providers.json 同级的 `chat-jobs/`（不进 WebDAV）。
    let chat_jobs_dir = station_server::jobs::dir_beside(&cfg.providers_file);
    let ai = Arc::new(
        V1Service::new(providers, store.clone(), tokens.clone(), chat_jobs_dir.clone())
            .with_engine(&cfg.engine_dir),
    );
    let dav = Arc::new(DavService::new(
        cfg.normalized_mount(),
        store.clone(),
        tokens.clone(),
        access_log.clone(),
        storage.clone(),
    ));
    let admin = Arc::new(
        AdminService::new(config_path, cfg, store.clone(), tokens, access_log, storage)
            .with_ai(ai.clone()),
    );

    tracing::info!("version   : {VERSION}");
    tracing::info!("root      : {}", cfg.root);
    tracing::info!("mount     : {}", cfg.normalized_mount());
    tracing::info!("admin     : {}", cfg.normalized_admin_mount());
    tracing::info!("ai        : /v1 (providers: {})", cfg.providers_file);
    tracing::info!("chat jobs : #29 log dir {}", chat_jobs_dir.display());
    tracing::info!("engine    : /api (data: {})", cfg.engine_dir);
    tracing::info!("users     : {}", describe_users(&store));
    if store.is_empty() {
        tracing::warn!(
            "no users configured; open {}/ to register the first admin (or use --admin name:pass)",
            cfg.normalized_admin_mount()
        );
    }
    for url in station_server::admin::lan_urls(&cfg.host, cfg.port, &cfg.normalized_mount()) {
        tracing::info!("terminal  : {url}");
    }
    if cfg.tls_enabled() {
        tracing::info!(
            "terminal  : HTTPS 已启用（:{tls}）——终端填 https://<域名>:{tls}{}；证书按域名签发，IP 直连无法通过校验",
            cfg.normalized_mount(),
            tls = cfg.effective_tls_port(),
        );
    }

    Ok(AppState {
        dav,
        admin: Some(admin),
        ai: Some(ai),
    })
}

fn describe_users(store: &UserStore) -> String {
    if store.is_empty() {
        return "<none - open access, debug only>".into();
    }
    store
        .list()
        .iter()
        .map(|u| {
            if u.admin {
                format!("{}(admin)", u.name)
            } else {
                u.name.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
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
    let config_path = cli.config.clone();
    let mut cfg = StationConfig::load(&config_path)?;
    cli.apply(&mut cfg)?;
    cfg.validate()?;

    let state = bootstrap(&cfg, &config_path)?;

    let (listener, actual_host) = listen(&cfg.host, cfg.port)?;
    let listener = tokio::net::TcpListener::from_std(listener)?;

    if state.dav.mount().is_empty() {
        anyhow::bail!("mount must be non-empty");
    }

    let stack = if actual_host.contains(':') {
        "dual-stack"
    } else {
        "IPv4"
    };
    let app = station_server::app(state);

    if cfg.tls_enabled() {
        // 双监听过渡期：HTTP 原端口保留，HTTPS 加在 tlsPort（缺省 19443）。
        let tls_port = cfg.effective_tls_port();
        let server_config = tls::build_server_config(&cfg.tls_cert_file, &cfg.tls_key_file)?;
        let (tls_listener, _) = listen(&actual_host, tls_port)?;
        let tls_listener = tokio::net::TcpListener::from_std(tls_listener)?;
        tracing::info!(
            "listening : {stack} http://{actual_host}:{}{}",
            cfg.port,
            cfg.normalized_mount()
        );
        tracing::info!(
            "listening : {stack} https://{actual_host}:{tls_port}{} (TLS)",
            cfg.normalized_mount()
        );
        let http = axum::serve(listener, app.clone());
        let https = axum::serve(tls::TlsListener::new(tls_listener, server_config), app);
        tokio::select! {
            result = http => result?,
            result = https => result?,
        }
    } else {
        tracing::info!(
            "listening : {stack} http://{actual_host}:{}{}",
            cfg.port,
            cfg.normalized_mount()
        );
        axum::serve(listener, app).await?;
    }
    Ok(())
}
