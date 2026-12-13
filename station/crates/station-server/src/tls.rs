//! TLS 支持：PEM 读取 + rustls `ServerConfig` + axum 监听器适配（方案 C：只接外部证书文件，不生成自签证书）。
//!
//! 设计要点：
//! - 零新增依赖：`rustls` / `tokio-rustls` / `ring` 已在依赖树中（reqwest rustls 路径带入）；
//!   PEM 解析手写（base64 + `rustls::pki_types`），不引入 rustls-pemfile。
//! - 单个连接的握手失败只跳过、不拖垮监听（见 [`TlsListener::accept`]）。

use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::ServerConfig;
use tokio_rustls::TlsAcceptor;

/// 握手超时：慢速/异常连接直接断开，避免拖住 accept 循环。
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);

/// 读取 PEM 证书/私钥文件，构建 rustls `ServerConfig`。
///
/// - `cert_path`：PEM 全链文件（服务器证书 + 中间证书，按原顺序，certbot 的 `fullchain.pem`）。
/// - `key_path`：PKCS#8 PEM 私钥（`-----BEGIN PRIVATE KEY-----`，certbot 的 `privkey.pem`）。
pub fn build_server_config(cert_path: &str, key_path: &str) -> anyhow::Result<Arc<ServerConfig>> {
    let cert_pem = std::fs::read_to_string(cert_path)
        .map_err(|e| anyhow::anyhow!("cannot read tlsCertFile '{cert_path}': {e}"))?;
    let key_pem = std::fs::read_to_string(key_path)
        .map_err(|e| anyhow::anyhow!("cannot read tlsKeyFile '{key_path}': {e}"))?;

    let certs =
        parse_certificates(&cert_pem).map_err(|e| anyhow::anyhow!("tlsCertFile '{cert_path}': {e}"))?;
    let key =
        parse_private_key(&key_pem).map_err(|e| anyhow::anyhow!("tlsKeyFile '{key_path}': {e}"))?;

    let config = ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(certs, key)
        .map_err(|e| anyhow::anyhow!("invalid TLS certificate/key pair: {e}"))?;
    // 不协商 ALPN：本服务只讲 HTTP/1.1，浏览器/WebDAV 客户端会自然回落。
    Ok(Arc::new(config))
}

/// 解析 PEM 文本中全部 CERTIFICATE 块（全链文件含多段，保持原顺序）。
fn parse_certificates(pem: &str) -> anyhow::Result<Vec<CertificateDer<'static>>> {
    const BEGIN: &str = "-----BEGIN CERTIFICATE-----";
    const END: &str = "-----END CERTIFICATE-----";
    let mut certs = Vec::new();
    let mut rest = pem;
    while let Some(start) = rest.find(BEGIN) {
        let after = &rest[start + BEGIN.len()..];
        let Some(end_rel) = after.find(END) else {
            anyhow::bail!("unterminated CERTIFICATE block");
        };
        let der = decode_block(&after[..end_rel], "certificate")?;
        certs.push(CertificateDer::from(der));
        rest = &after[end_rel + END.len()..];
    }
    if certs.is_empty() {
        anyhow::bail!("no CERTIFICATE block found (expected a PEM full-chain file)");
    }
    Ok(certs)
}

/// 解析 PKCS#8 私钥块（certbot `privkey.pem` 即此格式）。
fn parse_private_key(pem: &str) -> anyhow::Result<PrivateKeyDer<'static>> {
    const BEGIN: &str = "-----BEGIN PRIVATE KEY-----";
    const END: &str = "-----END PRIVATE KEY-----";
    let Some(start) = pem.find(BEGIN) else {
        anyhow::bail!("no PKCS#8 'PRIVATE KEY' block found (expected certbot privkey.pem format)");
    };
    let after = &pem[start + BEGIN.len()..];
    let Some(end_rel) = after.find(END) else {
        anyhow::bail!("unterminated PRIVATE KEY block");
    };
    let der = decode_block(&after[..end_rel], "private key")?;
    PrivateKeyDer::try_from(der).map_err(|e| anyhow::anyhow!("private key DER parse failed: {e}"))
}

/// base64 解码一个 PEM 块体（容忍换行/缩进等空白）。
fn decode_block(body: &str, label: &str) -> anyhow::Result<Vec<u8>> {
    let b64: String = body.chars().filter(|c| !c.is_whitespace()).collect();
    base64::engine::general_purpose::STANDARD
        .decode(&b64)
        .map_err(|e| anyhow::anyhow!("{label} base64 decode failed: {e}"))
}

/// axum 监听器：TCP accept → rustls 握手 → 交给 axum。
///
/// 健壮性设计：
/// 1. 握手失败（客户端对 TLS 端口发明文 / 证书不匹配 / 超时）只记录并跳过，
///    不向 axum 返回错误——否则一个坏客户端就会拖垮整个 HTTPS 监听。
/// 2. 握手带 10 秒超时，防慢速连接阻塞。
///
/// 代价：握手串行化（同一时刻只做一个握手）。家用局域网规模（数台设备）无感；
/// 若将来有并发需求，再改为后台任务 + 通道并行握手。
pub struct TlsListener {
    tcp: tokio::net::TcpListener,
    acceptor: TlsAcceptor,
}

impl TlsListener {
    pub fn new(tcp: tokio::net::TcpListener, config: Arc<ServerConfig>) -> Self {
        Self {
            tcp,
            acceptor: TlsAcceptor::from(config),
        }
    }
}

impl axum::serve::Listener for TlsListener {
    type Io = tokio_rustls::server::TlsStream<tokio::net::TcpStream>;
    type Addr = std::net::SocketAddr;

    fn local_addr(&self) -> std::io::Result<std::net::SocketAddr> {
        self.tcp.local_addr()
    }

    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        loop {
            let (stream, addr) = match self.tcp.accept().await {
                Ok(tup) => tup,
                Err(e) => {
                    // 与 axum 内置 TcpListener 同策略：连接类错误直接重试，
                    // 其余（如 EMFILE）记日志 + 1 秒退避再试。
                    if !matches!(
                        e.kind(),
                        std::io::ErrorKind::ConnectionRefused
                            | std::io::ErrorKind::ConnectionAborted
                            | std::io::ErrorKind::ConnectionReset
                    ) {
                        tracing::error!("accept error: {e}");
                        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
                    }
                    continue;
                }
            };
            // 握手失败/超时只丢这一个连接，绝不把错误抛给 axum（否则会拖垮整个监听）。
            match tokio::time::timeout(HANDSHAKE_TIMEOUT, self.acceptor.accept(stream)).await {
                Err(_elapsed) => {
                    tracing::warn!(%addr, "TLS handshake timed out; dropping connection");
                }
                Ok(Err(e)) => {
                    tracing::warn!(%addr, error = %e, "TLS handshake failed; dropping connection");
                }
                Ok(Ok(tls)) => return (tls, addr),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_certificates_reads_chain_in_order() {
        // 两段伪 CERTIFICATE 块（内容非真实证书，只验证切块与 base64 通路）。
        let pem = "-----BEGIN CERTIFICATE-----\nQUJD\n-----END CERTIFICATE-----\nsome text\n-----BEGIN CERTIFICATE-----\nREYR\n-----END CERTIFICATE-----\n";
        let certs = parse_certificates(pem).unwrap();
        assert_eq!(certs.len(), 2);
    }

    #[test]
    fn parse_certificates_rejects_garbage() {
        assert!(parse_certificates("not a pem file").is_err());
        assert!(parse_certificates("-----BEGIN CERTIFICATE-----\nQUJD\n").is_err());
    }

    #[test]
    fn parse_private_key_rejects_other_formats() {
        // 只认 PKCS#8；SEC1/传统格式给出明确报错。
        let sec1 = "-----BEGIN EC PRIVATE KEY-----\nQUJD\n-----END EC PRIVATE KEY-----\n";
        assert!(parse_private_key(sec1).is_err());
        assert!(parse_private_key("empty").is_err());
    }

    #[test]
    fn decode_block_tolerates_whitespace() {
        // base64("ABCDEF") == "QUJDREVG"；换行/空格应被容忍。
        assert_eq!(decode_block(" QUJD\nREVG ", "test").unwrap(), b"ABCDEF");
    }
}
