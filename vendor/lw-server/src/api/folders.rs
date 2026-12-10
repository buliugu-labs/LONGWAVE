use std::sync::Arc;

use axum::extract::State;
use axum::Json;
use serde::Serialize;

use crate::error::ApiResponse;
use crate::AppState;

/// GET /api/folders —— 当前助手的文件夹列表（对齐 FolderRoutes.kt:27 + FolderDto）
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FolderDto {
    id: String,
    assistant_id: String,
    name: String,
    sort_index: i32,
    /// Kotlin 字段名是 createAt（不是 createdAt），照抄
    create_at: i64,
}

pub async fn folders_list(State(state): State<Arc<AppState>>) -> ApiResponse<Json<Vec<FolderDto>>> {
    let assistant_id = state.assistant_id().await;
    let db = state.db.clone();
    let rows = tokio::task::spawn_blocking(move || db.list_folders(&assistant_id))
        .await
        .map_err(|e| crate::error::ApiError::internal_error(e.to_string()))?
        .map_err(|e| crate::error::ApiError::internal_error(e.to_string()))?;
    Ok(Json(
        rows.into_iter()
            .map(|r| FolderDto {
                id: r.id,
                assistant_id: r.assistant_id,
                name: r.name,
                sort_index: r.sort_index,
                create_at: r.created_at,
            })
            .collect(),
    ))
}
