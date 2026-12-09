use std::path::PathBuf;

use anyhow::Context;
use lw_server::ServerConfig;

#[derive(Default)]
struct Args {
    static_root: Option<PathBuf>,
    settings: Option<PathBuf>,
    db: Option<PathBuf>,
    files_dir: Option<PathBuf>,
    import_pb: Option<PathBuf>,
    import_legacy_db: Option<PathBuf>,
    port: u16,
}

fn parse_args() -> anyhow::Result<ServerConfig> {
    // M1 先手写参数解析，等 Rust 后端定型再引入 clap
    let mut a = Args {
        port: 8080,
        ..Default::default()
    };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--static-root" => a.static_root = args.next().map(PathBuf::from),
            "--settings" => a.settings = args.next().map(PathBuf::from),
            "--db" => a.db = args.next().map(PathBuf::from),
            "--files-dir" => a.files_dir = args.next().map(PathBuf::from),
            "--import-legacy-settings" => a.import_pb = args.next().map(PathBuf::from),
            "--import-legacy-db" => a.import_legacy_db = args.next().map(PathBuf::from),
            s if s.starts_with("--port=") => {
                a.port = s["--port=".len()..].parse().context("bad --port")?
            }
            other => anyhow::bail!("unknown argument: {other}"),
        }
    }
    let static_root = a.static_root.context("--static-root is required")?;
    let settings = a.settings.context("--settings is required")?;
    let db = a.db.context("--db is required")?;
    Ok(ServerConfig {
        static_root,
        settings,
        db,
        files_dir: a.files_dir,
        import_pb: a.import_pb,
        import_legacy_db: a.import_legacy_db,
        port: a.port,
    })
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,lw_server=debug".into()),
        )
        .init();

    let cfg = parse_args()?;
    // 装配 + 绑定 + spawn，立即返回（服务器组装逻辑在 lw_server::run，安卓 JNI 壳共用）
    let mut handle = lw_server::start(cfg).await?;
    // 和 Kotlin sidecar 同款握手行，供 Tauri/系统壳解析
    println!("LONGWAVE_PORT={}", handle.port());

    // 进程存活：Ctrl-C 触发优雅关停；平台不支持信号时永久等待
    if tokio::signal::ctrl_c().await.is_ok() {
        handle.shutdown();
    } else {
        std::future::pending::<()>().await;
    }
    Ok(())
}
