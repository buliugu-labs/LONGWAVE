//! BackupRoutes.kt 移植：本地备份三端点（status / export / import）。
//! 与 Kotlin 的差异：归档是 Longwave 自定格式（见 lw_core::backup），
//! 响应形状保持一致（`{pendingRestore}` / zip 文件流 / `{restartRequired:true}`）。

use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::multipart::Field;
use axum::extract::{Multipart, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use lw_core::backup::{self, BackupPaths};
use serde::Deserialize;
use serde_json::json;

use crate::error::{ApiError, ApiResponse};
use crate::AppState;

/// 导入包上限 2 GiB（对齐 Kotlin MAX_IMPORT_BYTES）
const MAX_IMPORT_BYTES: usize = 2 * 1024 * 1024 * 1024;

#[derive(Clone)]
pub struct BackupState {
    pub app: Arc<AppState>,
    pub paths: Arc<BackupPaths>,
    /// 同一时刻只跑一个导出/暂存（快照 + zip 内存占用大）
    pub busy: Arc<tokio::sync::Mutex<()>>,
}

pub fn backup_routes() -> Router<Arc<BackupState>> {
    Router::new()
        .route("/backup/status", get(backup_status))
        .route("/backup/export", post(backup_export))
        .route("/backup/import", post(backup_import))
}

// ---------------------------------------------------------------------------
// GET /backup/status
// ---------------------------------------------------------------------------

async fn backup_status(State(st): State<Arc<BackupState>>) -> ApiResponse<Response> {
    let st2 = st.clone();
    let pending = tokio::task::spawn_blocking(move || st2.paths.pending_root().exists())
        .await
        .map_err(|e| ApiError::internal_error(e.to_string()))?;
    Ok((StatusCode::OK, Json(json!({ "pendingRestore": pending }))).into_response())
}

// ---------------------------------------------------------------------------
// POST /backup/export  body: {"includeDatabase":true,"includeFiles":true}
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BackupExportRequest {
    #[serde(default = "yes")]
    include_database: bool,
    #[serde(default = "yes")]
    include_files: bool,
}

fn yes() -> bool {
    true
}

async fn backup_export(
    State(st): State<Arc<BackupState>>,
    Json(req): Json<BackupExportRequest>,
) -> ApiResponse<Response> {
    let _guard = st.busy.lock().await;
    let tree = st.app.settings.snapshot();
    // 提醒卡配置先抠出来（tree 整体还要进快照，别在闭包里再碰）
    let mut reminder = tree
        .get("backupReminderConfig")
        .cloned()
        .unwrap_or_else(|| json!({}));
    let db = st.app.db.clone();
    let paths = st.paths.clone();
    let tree_for_zip = tree.clone();
    let bytes = tokio::task::spawn_blocking(move || {
        backup::create_backup_zip(
            &paths,
            &db,
            &tree_for_zip,
            req.include_database,
            req.include_files,
        )
    })
    .await
    .map_err(|e| ApiError::internal_error(e.to_string()))?
    .map_err(|e| ApiError::internal_error(format!("{e:#}")))?;

    // 备份成功 → 记 lastBackupTime（提醒卡显示"上次备份"）
    let now = chrono::Local::now().timestamp_millis();
    if let Some(obj) = reminder.as_object_mut() {
        obj.insert("lastBackupTime".into(), json!(now));
    }
    let mut patch = serde_json::Map::new();
    patch.insert("backupReminderConfig".into(), reminder);
    st.app
        .settings
        .patch(patch)
        .await
        .map_err(|e| ApiError::from(e))?;

    let name = format!(
        "longwave-backup-{}.zip",
        chrono::Local::now().format("%Y%m%d_%H%M%S")
    );
    Ok((
        StatusCode::OK,
        [
            (
                header::CONTENT_TYPE,
                header::HeaderValue::from_static("application/zip"),
            ),
            (
                header::CONTENT_DISPOSITION,
                header::HeaderValue::from_str(&format!("attachment; filename=\"{name}\""))
                    .expect("valid filename"),
            ),
        ],
        Bytes::from(bytes),
    )
        .into_response())
}

// ---------------------------------------------------------------------------
// POST /backup/import  multipart: includeDatabase/includeFiles/file
// ---------------------------------------------------------------------------

async fn backup_import(
    State(st): State<Arc<BackupState>>,
    mut multipart: Multipart,
) -> ApiResponse<Response> {
    let _guard = st.busy.lock().await;
    let mut include_database = true;
    let mut include_files = true;
    let mut archive: Option<Vec<u8>> = None;

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| ApiError::bad_request(format!("Invalid multipart request: {e}")))?
    {
        if field.file_name().is_some() {
            if archive.is_some() {
                return Err(ApiError::bad_request("Only one backup file is supported"));
            }
            archive = Some(read_field(field, MAX_IMPORT_BYTES).await?);
        } else {
            let name = field.name().unwrap_or_default().to_string();
            let value = field
                .text()
                .await
                .map_err(|e| ApiError::bad_request(format!("Invalid multipart request: {e}")))?;
            // Ktor part.value.toBoolean()：仅 "true"（忽略大小写）为真
            let flag = value.eq_ignore_ascii_case("true");
            match name.as_str() {
                "includeDatabase" => include_database = flag,
                "includeFiles" => include_files = flag,
                _ => {}
            }
        }
    }

    let archive = archive.ok_or_else(|| ApiError::bad_request("No backup file uploaded"))?;
    let paths = st.paths.clone();
    tokio::task::spawn_blocking(move || {
        backup::stage_restore(&paths, &archive, include_database, include_files)
    })
    .await
    .map_err(|e| ApiError::internal_error(e.to_string()))?
    .map_err(|e| ApiError::bad_request(format!("{e:#}")))?;

    Ok((StatusCode::OK, Json(json!({ "restartRequired": true }))).into_response())
}

async fn read_field(mut field: Field<'_>, limit: usize) -> Result<Vec<u8>, ApiError> {
    let mut bytes: Vec<u8> = Vec::new();
    while let Some(chunk) = field
        .chunk()
        .await
        .map_err(|e| ApiError::bad_request(format!("Invalid multipart request: {e}")))?
    {
        if bytes.len() + chunk.len() > limit {
            return Err(ApiError::bad_request(format!(
                "Backup file too large: max {} MB",
                limit / (1024 * 1024)
            )));
        }
        bytes.extend_from_slice(&chunk);
    }
    if bytes.is_empty() {
        return Err(ApiError::bad_request("Uploaded file is empty"));
    }
    Ok(bytes)
}
