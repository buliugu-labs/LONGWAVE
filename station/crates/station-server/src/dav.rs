//! WebDAV 数据面子集（LiveSync v1 服务器侧要求）：
//! OPTIONS / GET / HEAD / PUT / DELETE / MKCOL / PROPFIND / MOVE。
//!
//! 语义对齐 Kotlin 参照实现 `WebDavHandler.kt`：
//!  - per-user 隔离：认证后命名空间映射到 `<root>/<username>/`；无用户 = 开放模式（不隔离）
//!  - GET/HEAD 流式响应（含单区间 Range）
//!  - 强 ETag + If-Match / If-None-Match 条件写（manifest 单写者模型的服务端双保险）
//!  - manifest 原子写依赖 MOVE 覆盖语义
//!  - 写操作与鉴权失败进访问日志
//!
//! 认证（D9）：`/dav` 同时接受 Basic（兼容/测试夹具）与 Bearer（终端，可吊销）。
//! 不支持：锁、PROPFIND infinity（按 depth 1 处理）。

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use axum::body::Body;
use axum::extract::State;
use axum::http::header::{
    ACCEPT_RANGES, ALLOW, AUTHORIZATION, CONTENT_LENGTH, CONTENT_RANGE, CONTENT_TYPE, ETAG,
    IF_MATCH, IF_MODIFIED_SINCE, IF_NONE_MATCH, LAST_MODIFIED, RANGE, WWW_AUTHENTICATE,
};
use axum::http::{HeaderMap, HeaderName, Method, Request, Response, StatusCode, Uri};
use base64::Engine as _;
use futures_util::StreamExt;
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tokio_util::io::ReaderStream;

use crate::AppState;
use crate::access_log::{LogEntry, SyncAccessLog};
use crate::storage::StorageRoot;
use crate::tokens::TokenStore;
use crate::users::{UserStore, now_ms};

const SUPPORTED: [&str; 8] = [
    "OPTIONS", "GET", "HEAD", "PUT", "DELETE", "MKCOL", "PROPFIND", "MOVE",
];

type Req = Request<Body>;
type Resp = Response<Body>;

const DESTINATION: HeaderName = HeaderName::from_static("destination");

/// Java `URLEncoder` 保留 `A-Za-z0-9-_.*`（空格编码为 %20，无需把 + 再替换）。
const SEGMENT: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'*');

pub struct DavService {
    mount: String,
    store: Arc<UserStore>,
    tokens: Arc<TokenStore>,
    log: Arc<SyncAccessLog>,
    storage: Arc<StorageRoot>,
}

struct Principal {
    name: Option<String>,
    root: PathBuf,
}

impl DavService {
    pub fn new(
        mount: impl Into<String>,
        store: Arc<UserStore>,
        tokens: Arc<TokenStore>,
        log: Arc<SyncAccessLog>,
        storage: Arc<StorageRoot>,
    ) -> Self {
        let mount = mount.into();
        let mount = if mount.is_empty() || mount == "/" {
            String::new()
        } else {
            mount.trim_end_matches('/').to_string()
        };
        Self {
            mount,
            store,
            tokens,
            log,
            storage,
        }
    }

    pub fn mount(&self) -> &str {
        &self.mount
    }
}

// ---------------------------------------------------------------------------
// 入口
// ---------------------------------------------------------------------------

pub async fn handle(State(state): State<AppState>, req: Req) -> Resp {
    let svc = state.dav;
    let method = req.method().clone();
    if !SUPPORTED.iter().any(|m| method.as_str() == *m) {
        return xml_error(
            StatusCode::METHOD_NOT_ALLOWED,
            &format!("Unsupported method: {method}"),
        );
    }

    // OPTIONS 允许匿名（能力探测只读且无信息泄露）
    let principal = if method == Method::OPTIONS {
        None
    } else {
        match svc.authenticate(&req) {
            Ok(p) => Some(p),
            Err(resp) => return resp,
        }
    };

    let rel = match svc.relative_path(req.uri().path()) {
        Some(rel) => rel,
        None => {
            svc.log.record(LogEntry {
                ts: now_ms(),
                user: principal
                    .as_ref()
                    .and_then(|p| p.name.clone())
                    .unwrap_or_else(|| "-".into()),
                method: method.to_string(),
                path: req.uri().path().to_string(),
                status: 403,
                bytes: 0,
            });
            return xml_error(StatusCode::FORBIDDEN, "Path escapes storage root");
        }
    };

    let headers = req.headers().clone();
    match method.as_str() {
        "OPTIONS" => handle_options(),
        "GET" | "HEAD" => {
            let p = principal.expect("non-OPTIONS authenticated");
            handle_get(&svc, &p, &rel, &headers, method == Method::HEAD).await
        }
        "PUT" => {
            let p = principal.expect("non-OPTIONS authenticated");
            handle_put(&svc, &p, &rel, &headers, req).await
        }
        "DELETE" => {
            let p = principal.expect("non-OPTIONS authenticated");
            handle_delete(&svc, &p, &rel).await
        }
        "MKCOL" => {
            let p = principal.expect("non-OPTIONS authenticated");
            handle_mkcol(&svc, &p, &rel).await
        }
        "PROPFIND" => {
            let p = principal.expect("non-OPTIONS authenticated");
            handle_propfind(&svc, &p, &rel, &headers).await
        }
        "MOVE" => {
            let p = principal.expect("non-OPTIONS authenticated");
            handle_move(&svc, &p, &rel, &headers).await
        }
        _ => unreachable!("method already filtered"),
    }
}

// ---------------------------------------------------------------------------
// 认证
// ---------------------------------------------------------------------------

impl DavService {
    fn authenticate(&self, req: &Req) -> Result<Principal, Resp> {
        // 无用户配置 = 开放模式（仅本机/局域网调试语义），命名空间不隔离
        if self.store.is_empty() {
            let root = self.storage.current();
            let _ = std::fs::create_dir_all(&root);
            return Ok(Principal { name: None, root });
        }

        let header = req
            .headers()
            .get(AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");

        if let Some(raw) = header
            .get(..6)
            .filter(|p| p.eq_ignore_ascii_case("Basic "))
            .map(|_| header[6..].trim())
        {
            if let Some(credential) = decode_b64(raw) {
                let (user, pass) = match credential.split_once(':') {
                    Some(pair) => pair,
                    None => (credential.as_str(), ""),
                };
                if let Some(entry) = self.store.verify(user, pass) {
                    return Ok(self.user_principal(&entry.name));
                }
            }
        }

        if let Some(token) = header
            .get(..7)
            .filter(|p| p.eq_ignore_ascii_case("Bearer "))
            .map(|_| header[7..].trim())
        {
            if let Some(user) = self.tokens.verify(token) {
                // token 指向的用户被删除后自动失效
                if self.store.get(&user).is_some() {
                    self.tokens.mark_used(token);
                    return Ok(self.user_principal(&user));
                }
            }
        }

        self.log.record(LogEntry {
            ts: now_ms(),
            user: "-".into(),
            method: req.method().to_string(),
            path: req.uri().path().to_string(),
            status: 401,
            bytes: 0,
        });

        let mut resp = xml_error(StatusCode::UNAUTHORIZED, "Invalid credentials");
        resp.headers_mut().insert(
            WWW_AUTHENTICATE,
            "Basic realm=\"Longwave Station\"".parse().unwrap(),
        );
        Err(resp)
    }

    fn user_principal(&self, name: &str) -> Principal {
        let root = self.storage.current().join(name);
        let _ = std::fs::create_dir_all(&root);
        Principal {
            name: Some(name.to_string()),
            root,
        }
    }
}

fn decode_b64(raw: &str) -> Option<String> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(raw.as_bytes())
        .ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

// ---------------------------------------------------------------------------
// 路径
// ---------------------------------------------------------------------------

impl DavService {
    /// 取挂载点下的相对路径（先 URL 解码，再按 `/` 分段）；越界返回 None。
    fn relative_path(&self, raw_path: &str) -> Option<String> {
        let decoded = percent_encoding::percent_decode_str(raw_path).decode_utf8_lossy();
        let path = decoded.as_ref();
        let tail = if self.mount.is_empty() {
            path
        } else if path == self.mount {
            ""
        } else {
            path.strip_prefix(&self.mount)?.strip_prefix('/')?
        };

        let mut segments = Vec::new();
        for seg in tail.split('/') {
            if seg.is_empty() || seg == "." {
                continue;
            }
            // Windows 上 `\` 与 `:`（盘符/ADS）也是路径元字符，一律拒绝
            if seg == ".." || seg.contains('\\') || seg.contains(':') || seg.contains('\0') {
                return None;
            }
            segments.push(seg);
        }
        Some(segments.join("/"))
    }

    /// 相对路径 -> 规范绝对路径（限定在该 principal 的存储根内），越界返回 None。
    fn safe_file(&self, principal: &Principal, rel: &str) -> Option<PathBuf> {
        if rel.is_empty() {
            return Some(principal.root.clone());
        }
        let candidate = principal.root.join(rel);
        // 存在的路径走 canonicalize 防符号链接逃逸；不存在的深层路径
        // 取最近存在的祖先做同样校验（所有分段已过滤 `..` / `\` / `:`）。
        let mut ancestor = candidate.as_path();
        while !ancestor.exists() {
            ancestor = ancestor.parent()?;
        }
        let ancestor = ancestor.canonicalize().ok()?;
        let root = principal.root.canonicalize().ok()?;
        if ancestor == root || ancestor.starts_with(&root) {
            Some(candidate)
        } else {
            None
        }
    }

    fn href(&self, rel: &str) -> String {
        let encoded = rel
            .split('/')
            .map(|seg| utf8_percent_encode(seg, SEGMENT).to_string())
            .collect::<Vec<_>>()
            .join("/");
        if self.mount.is_empty() {
            format!("/{encoded}")
        } else {
            format!("{}/{encoded}", self.mount)
        }
    }
}

// ---------------------------------------------------------------------------
// ETag / 条件
// ---------------------------------------------------------------------------

fn etag_of(meta: &std::fs::Metadata) -> String {
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_millis() as u64);
    format!("\"{:x}-{:x}\"", meta.len(), mtime)
}

fn etag_matches(header: &str, etag: &str) -> bool {
    let header = header.trim();
    if header.is_empty() {
        return false;
    }
    if header == "*" {
        return true;
    }
    let norm = |s: &str| {
        s.trim()
            .strip_prefix("W/")
            .unwrap_or(s.trim())
            .trim_matches('"')
            .to_string()
    };
    let target = norm(etag);
    header.split(',').any(|part| norm(part) == target)
}

fn header_str(headers: &HeaderMap, name: axum::http::HeaderName) -> Option<&str> {
    headers.get(name).and_then(|v| v.to_str().ok())
}

// ---------------------------------------------------------------------------
// OPTIONS
// ---------------------------------------------------------------------------

fn handle_options() -> Resp {
    Response::builder()
        .status(StatusCode::OK)
        .header("DAV", "1")
        .header("MS-Author-Via", "DAV")
        .header(
            ALLOW,
            "OPTIONS, GET, HEAD, PUT, DELETE, MKCOL, PROPFIND, MOVE",
        )
        .body(Body::empty())
        .expect("valid response")
}

// ---------------------------------------------------------------------------
// GET / HEAD
// ---------------------------------------------------------------------------

async fn handle_get(
    svc: &DavService,
    principal: &Principal,
    rel: &str,
    headers: &HeaderMap,
    head: bool,
) -> Resp {
    let Some(file) = svc.safe_file(principal, rel) else {
        return xml_error(StatusCode::FORBIDDEN, "Bad path");
    };
    let meta = match tokio::fs::metadata(&file).await {
        Ok(m) => m,
        Err(_) => return xml_error(StatusCode::NOT_FOUND, "Not found"),
    };
    if meta.is_dir() {
        // 目录不提供服务端渲染，客户端应使用 PROPFIND
        return xml_error(
            StatusCode::METHOD_NOT_ALLOWED,
            "Collection requires PROPFIND",
        );
    }
    if !meta.is_file() {
        return xml_error(StatusCode::NOT_FOUND, "Not found");
    }

    let len = meta.len();
    let etag = etag_of(&meta);
    let last_modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);

    // 条件读：命中回 304
    let if_none_match = header_str(headers, IF_NONE_MATCH).unwrap_or("");
    if !if_none_match.trim().is_empty() && etag_matches(if_none_match, &etag) {
        return Response::builder()
            .status(StatusCode::NOT_MODIFIED)
            .header(ETAG, etag.clone())
            .header(LAST_MODIFIED, httpdate::fmt_http_date(last_modified))
            .body(Body::empty())
            .expect("valid response");
    }
    let if_modified_since =
        header_str(headers, IF_MODIFIED_SINCE).and_then(|v| httpdate::parse_http_date(v).ok());
    if if_none_match.trim().is_empty() {
        if let Some(since) = if_modified_since {
            let mtime_secs = last_modified
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
            let since_secs = since.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
            if mtime_secs <= since_secs {
                return Response::builder()
                    .status(StatusCode::NOT_MODIFIED)
                    .header(ETAG, etag.clone())
                    .header(LAST_MODIFIED, httpdate::fmt_http_date(last_modified))
                    .body(Body::empty())
                    .expect("valid response");
            }
        }
    }

    let builder = Response::builder()
        .status(StatusCode::OK)
        .header(ETAG, etag.clone())
        .header(LAST_MODIFIED, httpdate::fmt_http_date(last_modified))
        .header(ACCEPT_RANGES, "bytes")
        .header(CONTENT_TYPE, guess_content_type(&file));

    if head {
        return builder
            .header(CONTENT_LENGTH, len.to_string())
            .body(Body::empty())
            .expect("valid response");
    }

    // Range（单区间；客户端当前不发，产品化预留）
    let range_header = header_str(headers, RANGE).unwrap_or("");
    if !range_header.trim().is_empty() {
        let Some((start, end)) = parse_single_range(range_header, len) else {
            return Response::builder()
                .status(StatusCode::RANGE_NOT_SATISFIABLE)
                .header(CONTENT_RANGE, format!("bytes */{len}"))
                .body(Body::from(
                    "<?xml version=\"1.0\"?><error>Unsatisfiable range</error>",
                ))
                .expect("valid response");
        };
        let take = end - start + 1;
        let mut file = match tokio::fs::File::open(&file).await {
            Ok(f) => f,
            Err(e) => {
                return xml_error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    &format!("GET failed: {e}"),
                );
            }
        };
        if let Err(e) = file.seek(io::SeekFrom::Start(start)).await {
            return xml_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                &format!("GET failed: {e}"),
            );
        }
        return builder
            .status(StatusCode::PARTIAL_CONTENT)
            .header(CONTENT_LENGTH, take.to_string())
            .header(CONTENT_RANGE, format!("bytes {start}-{end}/{len}"))
            .body(Body::from_stream(ReaderStream::new(file.take(take))))
            .expect("valid response");
    }

    let file = match tokio::fs::File::open(&file).await {
        Ok(f) => f,
        Err(e) => {
            return xml_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                &format!("GET failed: {e}"),
            );
        }
    };
    builder
        .header(CONTENT_LENGTH, len.to_string())
        .body(Body::from_stream(ReaderStream::new(file)))
        .expect("valid response")
}

fn parse_single_range(header: &str, size: u64) -> Option<(u64, u64)> {
    let spec = header.strip_prefix("bytes=")?.trim();
    if spec.contains(',') {
        return None; // 多区间不处理
    }
    let (from_part, to_part) = spec.split_once('-')?;
    let (from, to) = if from_part.trim().is_empty() {
        // suffix range: -500
        let len: u64 = to_part.trim().parse().ok()?;
        (size.saturating_sub(len), size.saturating_sub(1))
    } else if to_part.trim().is_empty() {
        // open-ended: 500-
        (from_part.trim().parse().ok()?, size.saturating_sub(1))
    } else {
        (from_part.trim().parse().ok()?, to_part.trim().parse().ok()?)
    };
    if from >= size {
        return None; // 起点越界才 unsatisfiable
    }
    let end = to.min(size.saturating_sub(1)); // 终点超界按 RFC 7233 钳制
    (end >= from).then_some((from, end))
}

// ---------------------------------------------------------------------------
// PUT
// ---------------------------------------------------------------------------

async fn handle_put(
    svc: &DavService,
    principal: &Principal,
    rel: &str,
    headers: &HeaderMap,
    req: Req,
) -> Resp {
    if rel.is_empty() {
        return xml_error(StatusCode::METHOD_NOT_ALLOWED, "Cannot PUT root");
    }
    let Some(file) = svc.safe_file(principal, rel) else {
        return xml_error(StatusCode::FORBIDDEN, "Bad path");
    };
    if file.is_dir() {
        return xml_error(StatusCode::METHOD_NOT_ALLOWED, "Target is collection");
    }

    // 条件写（客户端当前不发送，给未来的双保险协议用）
    if file.is_file() {
        let Ok(meta) = std::fs::metadata(&file) else {
            return xml_error(StatusCode::INTERNAL_SERVER_ERROR, "PUT failed: stat");
        };
        let etag = etag_of(&meta);
        if let Some(if_match) = header_str(headers, IF_MATCH) {
            if !if_match.trim().is_empty() && !etag_matches(if_match, &etag) {
                return xml_error(StatusCode::PRECONDITION_FAILED, "If-Match failed");
            }
        }
        if header_str(headers, IF_NONE_MATCH).is_some_and(|v| v.trim() == "*") {
            return xml_error(
                StatusCode::PRECONDITION_FAILED,
                "If-None-Match: * but target exists",
            );
        }
    }

    let existed = file.exists();
    if let Some(parent) = file.parent() {
        if let Err(e) = tokio::fs::create_dir_all(parent).await {
            return xml_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                &format!("PUT failed: {e}"),
            );
        }
    }

    let name = file
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "object".into());
    // 唯一临时名：多设备可能同时 PUT 同一对象（LiveSync LWW），共享 tmp 会互相截断。
    let tmp = file.with_file_name(format!("{name}.syncsrv-tmp-{}", tmp_suffix()));

    let mut out = match tokio::fs::File::create(&tmp).await {
        Ok(f) => f,
        Err(e) => {
            return xml_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                &format!("PUT failed: {e}"),
            );
        }
    };
    let mut bytes = 0u64;
    let mut stream = req.into_body().into_data_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = match chunk {
            Ok(c) => c,
            Err(e) => {
                let _ = tokio::fs::remove_file(&tmp).await;
                return xml_error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    &format!("PUT failed: {e}"),
                );
            }
        };
        if let Err(e) = out.write_all(&chunk).await {
            let _ = tokio::fs::remove_file(&tmp).await;
            return xml_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                &format!("PUT failed: {e}"),
            );
        }
        bytes += chunk.len() as u64;
    }
    if let Err(e) = out.flush().await {
        let _ = tokio::fs::remove_file(&tmp).await;
        return xml_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            &format!("PUT failed: {e}"),
        );
    }
    drop(out);

    // 原子替换：同目录 rename 在 Windows 也会覆盖目标（MoveFileEx replace）。
    // 先直接 rename，读端只会看到旧内容或新内容；失败再退化为删除+rename / copy。
    let replace = async {
        match tokio::fs::rename(&tmp, &file).await {
            Ok(()) => Ok::<(), io::Error>(()),
            Err(_) => {
                if file.exists() {
                    let _ = tokio::fs::remove_file(&file).await;
                }
                match tokio::fs::rename(&tmp, &file).await {
                    Ok(()) => Ok(()),
                    Err(_) => {
                        tokio::fs::copy(&tmp, &file).await?;
                        let _ = tokio::fs::remove_file(&tmp).await;
                        Ok(())
                    }
                }
            }
        }
    }
    .await;
    if let Err(e) = replace {
        let _ = tokio::fs::remove_file(&tmp).await;
        return xml_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            &format!("PUT failed: {e}"),
        );
    }

    svc.log.record(LogEntry {
        ts: now_ms(),
        user: principal.name.clone().unwrap_or_else(|| "-".into()),
        method: "PUT".into(),
        path: rel.into(),
        status: if existed { 204 } else { 201 },
        bytes,
    });
    empty(if existed {
        StatusCode::NO_CONTENT
    } else {
        StatusCode::CREATED
    })
}

// ---------------------------------------------------------------------------
// DELETE
// ---------------------------------------------------------------------------

async fn handle_delete(svc: &DavService, principal: &Principal, rel: &str) -> Resp {
    if rel.is_empty() {
        return xml_error(StatusCode::METHOD_NOT_ALLOWED, "Cannot DELETE root");
    }
    let Some(file) = svc.safe_file(principal, rel) else {
        return xml_error(StatusCode::FORBIDDEN, "Bad path");
    };
    let meta = match tokio::fs::symlink_metadata(&file).await {
        Ok(m) => m,
        Err(_) => return xml_error(StatusCode::NOT_FOUND, "Not found"),
    };
    let result = if meta.is_dir() {
        tokio::fs::remove_dir_all(&file).await
    } else {
        tokio::fs::remove_file(&file).await
    };
    if let Err(e) = result {
        return xml_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            &format!("DELETE failed: {e}"),
        );
    }
    svc.log.record(LogEntry {
        ts: now_ms(),
        user: principal.name.clone().unwrap_or_else(|| "-".into()),
        method: "DELETE".into(),
        path: rel.into(),
        status: 204,
        bytes: 0,
    });
    empty(StatusCode::NO_CONTENT)
}

// ---------------------------------------------------------------------------
// MKCOL
// ---------------------------------------------------------------------------

async fn handle_mkcol(svc: &DavService, principal: &Principal, rel: &str) -> Resp {
    if rel.is_empty() {
        return xml_error(StatusCode::METHOD_NOT_ALLOWED, "Cannot MKCOL root");
    }
    let Some(file) = svc.safe_file(principal, rel) else {
        return xml_error(StatusCode::FORBIDDEN, "Bad path");
    };
    if file.is_dir() {
        return xml_error(StatusCode::METHOD_NOT_ALLOWED, "Collection exists");
    }
    if file.exists() {
        return xml_error(StatusCode::CONFLICT, "Name conflict");
    }
    let parent_ok = match file.parent() {
        Some(parent) => tokio::fs::metadata(parent)
            .await
            .map(|m| m.is_dir())
            .unwrap_or(false),
        None => false,
    };
    if !parent_ok {
        return xml_error(StatusCode::CONFLICT, "Parent collection missing");
    }
    if let Err(e) = tokio::fs::create_dir(&file).await {
        return xml_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            &format!("mkdir failed: {e}"),
        );
    }
    svc.log.record(LogEntry {
        ts: now_ms(),
        user: principal.name.clone().unwrap_or_else(|| "-".into()),
        method: "MKCOL".into(),
        path: rel.into(),
        status: 201,
        bytes: 0,
    });
    empty(StatusCode::CREATED)
}

// ---------------------------------------------------------------------------
// MOVE
// ---------------------------------------------------------------------------

async fn handle_move(
    svc: &DavService,
    principal: &Principal,
    rel: &str,
    headers: &HeaderMap,
) -> Resp {
    if rel.is_empty() {
        return xml_error(StatusCode::METHOD_NOT_ALLOWED, "Cannot MOVE root");
    }
    let Some(source) = svc.safe_file(principal, rel) else {
        return xml_error(StatusCode::FORBIDDEN, "Bad path");
    };
    if !source.exists() {
        return xml_error(StatusCode::NOT_FOUND, "Source not found");
    }

    let Some(destination_header) = header_str(headers, DESTINATION) else {
        return xml_error(StatusCode::BAD_REQUEST, "Missing Destination");
    };
    // Destination 可能是绝对 URL（客户端就是），也可能是本站点相对路径
    let dest_path = destination_path(destination_header);
    let dest_rel = if svc.mount.is_empty() {
        dest_path.clone()
    } else {
        dest_path
            .strip_prefix(&svc.mount)
            .map(str::to_string)
            .unwrap_or(dest_path)
    };
    if dest_rel.split('/').any(|seg| seg == "..") {
        return xml_error(StatusCode::FORBIDDEN, "Destination escapes root");
    }
    let dest_rel = dest_rel.trim_start_matches('/');
    let Some(dest) = svc.safe_file(principal, dest_rel) else {
        return xml_error(StatusCode::FORBIDDEN, "Destination escapes root");
    };

    let source_canonical = source.canonicalize().unwrap_or_else(|_| source.clone());
    let dest_canonical = dest.canonicalize().ok();
    if dest_canonical.as_deref() == Some(source_canonical.as_path()) {
        return empty(StatusCode::NO_CONTENT);
    }

    if dest.exists() {
        // Overwrite: F = 禁止覆盖（语义与 Kotlin 参照实现一致）
        if header_str(headers, axum::http::HeaderName::from_static("overwrite"))
            .is_some_and(|v| v.eq_ignore_ascii_case("F"))
        {
            return xml_error(StatusCode::METHOD_NOT_ALLOWED, "Destination exists");
        }
        // 文件→文件保留目标，用 rename 原子替换；目录或类型不同才必须先删。
        if dest.is_dir() || source.is_dir() {
            let remove = if dest.is_dir() {
                tokio::fs::remove_dir_all(&dest).await
            } else {
                tokio::fs::remove_file(&dest).await
            };
            if let Err(e) = remove {
                return xml_error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    &format!("MOVE failed: {e}"),
                );
            }
        }
    }
    if let Some(parent) = dest.parent() {
        if let Err(e) = tokio::fs::create_dir_all(parent).await {
            return xml_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                &format!("MOVE failed: {e}"),
            );
        }
    }
    if let Err(e) = move_path(&source, &dest).await {
        return xml_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            &format!("MOVE failed: {e}"),
        );
    }

    svc.log.record(LogEntry {
        ts: now_ms(),
        user: principal.name.clone().unwrap_or_else(|| "-".into()),
        method: "MOVE".into(),
        path: format!("{rel} -> {dest_rel}"),
        status: 201,
        bytes: 0,
    });
    empty(StatusCode::CREATED)
}

/// PUT 临时文件后缀：随机 8 字节，避免并发 PUT 同一对象时共用 tmp。
fn tmp_suffix() -> String {
    let mut raw = [0u8; 8];
    match getrandom::fill(&mut raw) {
        Ok(()) => hex::encode(raw),
        Err(_) => now_ms().to_string(),
    }
}

fn destination_path(header: &str) -> String {
    let raw = if let Ok(uri) = header.parse::<Uri>() {
        uri.path().to_string()
    } else {
        header.split('?').next().unwrap_or(header).to_string()
    };
    // 与请求路径一致：先解码再匹配挂载点/落盘
    percent_encoding::percent_decode_str(&raw)
        .decode_utf8_lossy()
        .into_owned()
}

fn move_path<'a>(
    from: &'a Path,
    to: &'a Path,
) -> Pin<Box<dyn std::future::Future<Output = io::Result<()>> + Send + 'a>> {
    Box::pin(async move {
        match tokio::fs::rename(from, to).await {
            Ok(()) => Ok(()),
            Err(_) => {
                // 跨卷（EXDEV）等场景降级 copy + delete
                copy_recursively(from, to).await?;
                if from.is_dir() {
                    tokio::fs::remove_dir_all(from).await
                } else {
                    tokio::fs::remove_file(from).await
                }
            }
        }
    })
}

fn copy_recursively<'a>(
    from: &'a Path,
    to: &'a Path,
) -> Pin<Box<dyn std::future::Future<Output = io::Result<()>> + Send + 'a>> {
    Box::pin(async move {
        if from.is_dir() {
            tokio::fs::create_dir_all(to).await?;
            let mut entries = tokio::fs::read_dir(from).await?;
            while let Some(entry) = entries.next_entry().await? {
                let child_to = to.join(entry.file_name());
                copy_recursively(&entry.path(), &child_to).await?;
            }
            Ok(())
        } else {
            if let Some(parent) = to.parent() {
                tokio::fs::create_dir_all(parent).await?;
            }
            tokio::fs::copy(from, to).await?;
            Ok(())
        }
    })
}

// ---------------------------------------------------------------------------
// PROPFIND
// ---------------------------------------------------------------------------

async fn handle_propfind(
    svc: &DavService,
    principal: &Principal,
    rel: &str,
    headers: &HeaderMap,
) -> Resp {
    let depth = headers
        .get("Depth")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .unwrap_or("infinity");
    let Some(file) = svc.safe_file(principal, rel) else {
        return xml_error(StatusCode::FORBIDDEN, "Bad path");
    };
    let meta = match tokio::fs::metadata(&file).await {
        Ok(m) => m,
        Err(_) => return xml_error(StatusCode::NOT_FOUND, "Not found"),
    };

    let mut entries: Vec<(String, PathBuf)> = vec![(rel.to_string(), file.clone())];
    if depth != "0" && meta.is_dir() {
        let mut children: Vec<(String, PathBuf)> = Vec::new();
        if let Ok(mut rd) = tokio::fs::read_dir(&file).await {
            while let Ok(Some(entry)) = rd.next_entry().await {
                let name = entry.file_name().to_string_lossy().into_owned();
                let child_rel = if rel.is_empty() {
                    name
                } else {
                    format!("{rel}/{name}")
                };
                children.push((child_rel, entry.path()));
            }
        }
        children.sort_by(|a, b| a.0.cmp(&b.0));
        entries.extend(children);
    }

    let mut xml = String::with_capacity(512 + entries.len() * 384);
    xml.push_str("<?xml version=\"1.0\" encoding=\"utf-8\"?>");
    xml.push_str("<D:multistatus xmlns:D=\"DAV:\">");
    for (entry_rel, entry_path) in &entries {
        let entry_meta = tokio::fs::metadata(entry_path).await.ok();
        let is_dir = entry_meta.as_ref().is_some_and(|m| m.is_dir());
        let href_base = svc.href(entry_rel);
        let href = if is_dir && !href_base.ends_with('/') {
            format!("{href_base}/")
        } else {
            href_base
        };
        let display = entry_path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| {
                if entry_rel.is_empty() {
                    "root".into()
                } else {
                    entry_rel.clone()
                }
            });

        xml.push_str("<D:response><D:href>");
        xml.push_str(&xml_escape(&href));
        xml.push_str("</D:href><D:propstat><D:prop>");
        xml.push_str("<D:displayname>");
        xml.push_str(&xml_escape(&display));
        xml.push_str("</D:displayname>");
        if is_dir {
            xml.push_str("<D:resourcetype><D:collection/></D:resourcetype>");
        } else if let Some(meta) = &entry_meta {
            xml.push_str("<D:resourcetype/>");
            xml.push_str(&format!(
                "<D:getcontentlength>{}</D:getcontentlength>",
                meta.len()
            ));
            xml.push_str("<D:getcontenttype>");
            xml.push_str(&xml_escape(guess_content_type(entry_path)));
            xml.push_str("</D:getcontenttype>");
            xml.push_str("<D:getetag>");
            xml.push_str(&xml_escape(&etag_of(meta)));
            xml.push_str("</D:getetag>");
        }
        if let Some(modified) = entry_meta.as_ref().and_then(|m| m.modified().ok()) {
            xml.push_str("<D:getlastmodified>");
            xml.push_str(&httpdate::fmt_http_date(modified));
            xml.push_str("</D:getlastmodified>");
        }
        xml.push_str("</D:prop><D:status>HTTP/1.1 200 OK</D:status></D:propstat></D:response>");
    }
    xml.push_str("</D:multistatus>");

    Response::builder()
        .status(StatusCode::MULTI_STATUS)
        .header(CONTENT_TYPE, "application/xml; charset=utf-8")
        .body(Body::from(xml))
        .expect("valid response")
}

// ---------------------------------------------------------------------------
// 杂项
// ---------------------------------------------------------------------------

fn guess_content_type(file: &Path) -> &'static str {
    let ext = file
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "json" => "application/json",
        "xml" => "application/xml",
        "txt" | "md" => "text/plain",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "zip" => "application/zip",
        "pdf" => "application/pdf",
        "db" => "application/vnd.sqlite3",
        _ => "application/octet-stream",
    }
}

fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(c),
        }
    }
    out
}

fn empty(status: StatusCode) -> Resp {
    Response::builder()
        .status(status)
        .body(Body::empty())
        .expect("valid response")
}

fn xml_error(status: StatusCode, message: &str) -> Resp {
    let body = format!(
        "<?xml version=\"1.0\"?><error>{}</error>",
        xml_escape(message)
    );
    Response::builder()
        .status(status)
        .header(CONTENT_TYPE, "application/xml")
        .body(Body::from(body))
        .expect("valid response")
}

// 供 S2 管理端复用：按用户枚举磁盘占用等（占位，避免 dead_code 警告）
#[allow(dead_code)]
fn user_roots(store: &UserStore, root: &Path) -> HashMap<String, PathBuf> {
    store
        .list()
        .into_iter()
        .map(|u| (u.name.clone(), root.join(u.name)))
        .collect()
}
