//! FilesRoutes.kt 逐端点移植：上传/删除/按 id/按相对路径 读 + assets（桌面端 assetsDir=null → 恒 404）。
//! 存储布局对齐 Kotlin：filesDir/<folder>/<uuid>.<ext>，DB managed_files 记 relative_path = `<folder>/<file>`。

use std::path::PathBuf;

use axum::extract::{Multipart, Path as AxPath, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use lw_core::db::ManagedFileRow;
use serde::Serialize;

use crate::error::{ApiError, ApiResponse};
use crate::files::{
    build_uuid_file_name, guess_content_type, now_ms, sanitize_display_name, to_file_url,
    MAX_UPLOAD_FILE_SIZE_BYTES, UPLOAD_FOLDER,
};
use crate::FilesState;

// ---------------------------------------------------------------------------
// DTO（键序 = Kotlin data class 声明序）
// ---------------------------------------------------------------------------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct UploadedFileDto {
    id: i64,
    url: String,
    file_name: String,
    mime: String,
    size: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct UploadFilesResponseDto {
    files: Vec<UploadedFileDto>,
}

// ---------------------------------------------------------------------------
// POST /files/upload
// ---------------------------------------------------------------------------

pub async fn files_upload(
    State(st): State<FilesState>,
    mut multipart: Multipart,
) -> ApiResponse<Response> {
    let mut uploaded: Vec<UploadedFileDto> = Vec::new();
    while let Some(mut field) = multipart
        .next_field()
        .await
        .map_err(|e| ApiError::bad_request(format!("Invalid multipart request: {e}")))?
    {
        // 非文件字段忽略（Ktor: FileItem 判定 = Content-Disposition 带 filename）
        if field.file_name().is_none() {
            continue;
        }
        let original_file_name = field
            .file_name()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("file")
            .to_string();
        let display_name = sanitize_display_name(&original_file_name);
        // 浏览器 FormData 的 part content-type 不带参数；防万一仍剥掉 "; charset=..."
        let mime_type = field
            .content_type()
            .map(|c| c.split(';').next().unwrap_or("").trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "application/octet-stream".to_string());

        // 带 20MB 上限的分块读取（Kotlin readPartBytes：超限即刻 400，不是截断）
        let mut bytes: Vec<u8> = Vec::new();
        let mut over_limit = false;
        while let Some(chunk) = field
            .chunk()
            .await
            .map_err(|e| ApiError::bad_request(format!("Invalid multipart request: {e}")))?
        {
            if bytes.len() + chunk.len() > MAX_UPLOAD_FILE_SIZE_BYTES {
                over_limit = true;
                break;
            }
            bytes.extend_from_slice(&chunk);
        }
        if over_limit {
            return Err(ApiError::bad_request("File too large: max 20 MB"));
        }
        if bytes.is_empty() {
            return Err(ApiError::bad_request("Uploaded file is empty"));
        }

        let file_name = build_uuid_file_name(Some(&display_name), Some(&mime_type));
        let dir = st.files_root.join(UPLOAD_FOLDER);
        tokio::fs::create_dir_all(&dir)
            .await
            .map_err(|e| ApiError::internal_error(e.to_string()))?;
        let file_path = dir.join(&file_name);
        tokio::fs::write(&file_path, &bytes)
            .await
            .map_err(|e| ApiError::internal_error(e.to_string()))?;

        let now = now_ms();
        let row = ManagedFileRow {
            id: 0,
            folder: UPLOAD_FOLDER.to_string(),
            relative_path: format!("{UPLOAD_FOLDER}/{file_name}"),
            display_name: display_name.clone(),
            mime_type: mime_type.clone(),
            size_bytes: bytes.len() as i64,
            created_at: now,
            updated_at: now,
        };
        let db = st.db.clone();
        let id = tokio::task::spawn_blocking(move || db.insert_managed_file(&row))
            .await
            .map_err(|e| ApiError::internal_error(e.to_string()))?
            .map_err(|e| ApiError::internal_error(e.to_string()))?;

        uploaded.push(UploadedFileDto {
            id,
            url: to_file_url(&file_path),
            file_name: display_name,
            mime: mime_type,
            size: bytes.len() as i64,
        });
    }

    if uploaded.is_empty() {
        return Err(ApiError::bad_request("No files uploaded"));
    }
    Ok((
        StatusCode::CREATED,
        axum::Json(UploadFilesResponseDto { files: uploaded }),
    )
        .into_response())
}

// ---------------------------------------------------------------------------
// DELETE /files/{id}
// ---------------------------------------------------------------------------

pub async fn files_delete(
    State(st): State<FilesState>,
    AxPath(id): AxPath<String>,
) -> ApiResponse<Response> {
    let id = parse_file_id(&id)?;
    let db = st.db.clone();
    let files_root = st.files_root.clone();
    let deleted = tokio::task::spawn_blocking(move || {
        let Some(entity) = db.get_managed_file(id)? else {
            return Ok::<bool, anyhow::Error>(false);
        };
        // 磁盘删除尽力而为（Kotlin runCatching），行删除决定返回值
        let _ = std::fs::remove_file(files_root.join(&entity.relative_path));
        db.delete_managed_file(id)
    })
    .await
    .map_err(|e| ApiError::internal_error(e.to_string()))?
    .map_err(|e| ApiError::internal_error(e.to_string()))?;

    if !deleted {
        return Err(not_found("File not found"));
    }
    Ok(axum::Json(serde_json::json!({ "status": "deleted" })).into_response())
}

// ---------------------------------------------------------------------------
// GET /files/id/{id}
// ---------------------------------------------------------------------------

pub async fn files_get_by_id(
    State(st): State<FilesState>,
    AxPath(id): AxPath<String>,
) -> ApiResponse<Response> {
    let id = parse_file_id(&id)?;
    let db = st.db.clone();
    let entity = tokio::task::spawn_blocking(move || db.get_managed_file(id))
        .await
        .map_err(|e| ApiError::internal_error(e.to_string()))?
        .map_err(|e| ApiError::internal_error(e.to_string()))?
        .ok_or_else(|| not_found("File not found"))?;
    let path = st.files_root.join(&entity.relative_path);
    let body = read_file_bytes(&path)
        .await
        .ok_or_else(|| not_found("File not found on disk"))?;
    Ok(file_response(body, &entity.mime_type))
}

// ---------------------------------------------------------------------------
// GET /files/path/{...}
// ---------------------------------------------------------------------------

pub async fn files_get_by_path(
    State(st): State<FilesState>,
    AxPath(rel): AxPath<String>,
) -> ApiResponse<Response> {
    if rel.contains("..") || rel.starts_with('/') {
        return Err(bad_request("Invalid file path"));
    }
    let file = st.files_root.join(&rel);
    if !is_within_root(&st.files_root, &file) {
        return Err(bad_request("Invalid file path"));
    }
    let is_file = tokio::fs::try_exists(&file).await.unwrap_or(false) && file.is_file();
    if !is_file {
        return Err(not_found("File not found"));
    }
    // 托管记录的 MIME 优先（磁盘名只有 UUID 没有语义），回落扩展名猜测（FilesRoutes 那张表）
    let db = st.db.clone();
    let rel_for_db = rel.clone();
    let managed_mime = tokio::task::spawn_blocking(move || {
        db.get_managed_file_by_path(&rel_for_db)
            .ok()
            .flatten()
            .map(|r| r.mime_type)
            .filter(|m| !m.trim().is_empty())
    })
    .await
    .ok()
    .flatten();
    let extension = file
        .extension()
        .map(|e| e.to_string_lossy().to_string())
        .unwrap_or_default();
    let mime = managed_mime.unwrap_or_else(|| guess_content_type(&extension).to_string());
    let body = read_file_bytes(&file)
        .await
        .ok_or_else(|| not_found("File not found"))?;
    Ok(file_response(body, &mime))
}

// ---------------------------------------------------------------------------
// GET /assets/{...}：桌面端 assetsDir=null → 恒 404（验证顺序照抄 Kotlin）
// ---------------------------------------------------------------------------

pub async fn assets_get(AxPath(rel): AxPath<String>) -> ApiResponse<Response> {
    if rel.contains("..") || rel.starts_with('/') {
        return Err(bad_request("Invalid asset path"));
    }
    Err(not_found(format!("Asset not found: {rel}")))
}

// ---------------------------------------------------------------------------
// 小工具
// ---------------------------------------------------------------------------

fn bad_request(msg: impl Into<String>) -> ApiError {
    ApiError::bad_request(msg)
}
fn not_found(msg: impl Into<String>) -> ApiError {
    ApiError::not_found(msg)
}

/// Kotlin `toLongOrNull()`：非纯数字 → 400 "Invalid file id"
/// （Java String.toLongOrNull 也接受 "+5"/前导零，Rust i64::parse 同样接受 "+5"）
fn parse_file_id(raw: &str) -> ApiResponse<i64> {
    raw.parse::<i64>()
        .map_err(|_| bad_request("Invalid file id"))
}

/// respondFile 等价：显式 Content-Type + 原始字节
fn file_response(body: Vec<u8>, content_type: &str) -> Response {
    let mut headers = axum::http::HeaderMap::new();
    headers.insert(
        header::CONTENT_TYPE,
        content_type
            .parse()
            .unwrap_or_else(|_| header::HeaderValue::from_static("application/octet-stream")),
    );
    (StatusCode::OK, headers, body).into_response()
}

async fn read_file_bytes(path: &PathBuf) -> Option<Vec<u8>> {
    tokio::fs::metadata(path)
        .await
        .ok()?
        .is_file()
        .then_some(());
    tokio::fs::read(path).await.ok()
}

/// Kotlin canonicalPath.startsWith 的等价：调用方已拦 ".."，这里做组件级前缀比对
/// （不依赖路径存在；Windows 盘符/卷标大小写不敏感）
fn is_within_root(root: &std::path::Path, file: &std::path::Path) -> bool {
    let rc = root.components().collect::<Vec<_>>();
    let fc = file.components().collect::<Vec<_>>();
    if rc.len() > fc.len() {
        return false;
    }
    rc.iter()
        .zip(fc.iter())
        .all(|(r, f)| format!("{r:?}").to_lowercase() == format!("{f:?}").to_lowercase())
}

pub fn files_routes() -> axum::Router<FilesState> {
    use axum::routing::{delete, get, post};
    axum::Router::new()
        .route("/files/upload", post(files_upload))
        // axum 默认 2MB body limit 会在我们的 20MB 逐块检查前先炸出通用 parse 错误；
        // 放开到 25MB（20MB 文件 + multipart 框架开销），超限语义由 handler 自己给出
        .route_layer(axum::extract::DefaultBodyLimit::max(
            MAX_UPLOAD_FILE_SIZE_BYTES + 5 * 1024 * 1024,
        ))
        .route("/files/id/{id}", get(files_get_by_id))
        .route("/files/path/{*path}", get(files_get_by_path))
        .route("/files/{id}", delete(files_delete))
        .route("/assets/{*path}", get(assets_get))
        // Ktor 无 405 概念：方法不匹配 → 404 通用壳（fallback 不在此注册，
        // merge 语义 = 只保留 api_routes 的一个，chat 子 trie 同例）
        .layer(axum::middleware::from_fn(super::method_not_found_guard))
}
