use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::State;
use axum::http::StatusCode;
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::api::events;
use crate::api::settings_tree::{dto, to_uuid};
use crate::error::{ApiError, ApiResponse};
use crate::AppState;

/// GET /api/folders —— 当前助手的文件夹列表（对齐 FolderRoutes.kt:27 + FolderDto）
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderDto {
    id: String,
    assistant_id: String,
    name: String,
    sort_index: i32,
    /// Kotlin 字段名是 createAt（不是 createdAt），照抄
    create_at: i64,
}

impl From<lw_core::db::FolderRow> for FolderDto {
    fn from(r: lw_core::db::FolderRow) -> Self {
        FolderDto {
            id: r.id,
            assistant_id: r.assistant_id,
            name: r.name,
            sort_index: r.sort_index,
            create_at: r.created_at,
        }
    }
}

pub async fn folders_list(State(state): State<Arc<AppState>>) -> ApiResponse<Json<Vec<FolderDto>>> {
    let assistant_id = state.assistant_id().await;
    let db = state.db.clone();
    let rows = tokio::task::spawn_blocking(move || db.list_folders(&assistant_id))
        .await
        .map_err(|e| crate::error::ApiError::internal_error(e.to_string()))?
        .map_err(|e| crate::error::ApiError::internal_error(e.to_string()))?;
    Ok(Json(rows.into_iter().map(FolderDto::from).collect()))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateFolderRequest {
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RenameFolderRequest {
    name: String,
}

/// POST /api/folders —— 新建文件夹，返回完整 FolderDto
/// （对齐 use-folders.ts createFolder：`api.post<FolderDto>("folders", { name })`）
pub async fn folder_create(
    State(state): State<Arc<AppState>>,
    body: Bytes,
) -> ApiResponse<Json<FolderDto>> {
    let request: CreateFolderRequest =
        dto(body, "me.rerere.rikkahub.web.dto.CreateFolderRequest").await?;
    let name = request.name.trim().to_string();
    if name.is_empty() {
        return Err(ApiError::bad_request("Folder name must not be blank"));
    }
    let assistant_id = state.assistant_id().await;
    let db = state.db.clone();
    let row = tokio::task::spawn_blocking(move || db.create_folder(&assistant_id, &name))
        .await
        .map_err(|e| ApiError::internal_error(e.to_string()))?
        .map_err(|e| ApiError::internal_error(e.to_string()))?;
    events::notify_folders_changed();
    Ok(Json(FolderDto::from(row)))
}

/// POST /api/folders/{id}/rename —— 改名（use-folders.ts renameFolder 只认 status 形状）
pub async fn folder_rename(
    State(state): State<Arc<AppState>>,
    axum::extract::Path(id): axum::extract::Path<String>,
    body: Bytes,
) -> ApiResponse<(StatusCode, Json<Value>)> {
    let id = to_uuid(&id, "folder id")?;
    let request: RenameFolderRequest =
        dto(body, "me.rerere.rikkahub.web.dto.RenameFolderRequest").await?;
    let name = request.name.trim().to_string();
    if name.is_empty() {
        return Err(ApiError::bad_request("Folder name must not be blank"));
    }
    let db = state.db.clone();
    let changed = tokio::task::spawn_blocking(move || db.rename_folder(&id, &name))
        .await
        .map_err(|e| ApiError::internal_error(e.to_string()))?
        .map_err(|e| ApiError::internal_error(e.to_string()))?;
    if !changed {
        return Err(ApiError::not_found("Folder not found"));
    }
    events::notify_folders_changed();
    Ok((StatusCode::OK, Json(json!({ "status": "updated" }))))
}

/// DELETE /api/folders/{id} —— 删除（夹内会话回未归档）
pub async fn folder_delete(
    State(state): State<Arc<AppState>>,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> ApiResponse<(StatusCode, Json<Value>)> {
    let id = to_uuid(&id, "folder id")?;
    let db = state.db.clone();
    let changed = tokio::task::spawn_blocking(move || db.delete_folder(&id))
        .await
        .map_err(|e| ApiError::internal_error(e.to_string()))?
        .map_err(|e| ApiError::internal_error(e.to_string()))?;
    if !changed {
        return Err(ApiError::not_found("Folder not found"));
    }
    events::notify_folders_changed();
    Ok((StatusCode::OK, Json(json!({ "status": "deleted" }))))
}
