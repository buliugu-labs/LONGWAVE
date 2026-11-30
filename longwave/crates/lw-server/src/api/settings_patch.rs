use std::sync::Arc;

use axum::extract::State;
use axum::http::StatusCode;
use axum::Json;
use serde_json::{json, Map, Value};

use crate::error::ApiResponse;
use crate::AppState;

/// POST /api/settings/patch —— 顶层 key 浅合并（对齐 SettingsRoutes.kt:90 的响应形状）
pub async fn settings_patch(
    State(state): State<Arc<AppState>>,
    Json(incoming): Json<Map<String, Value>>,
) -> ApiResponse<(StatusCode, Json<Value>)> {
    state
        .settings
        .patch(incoming)
        .await
        .map_err(crate::error::ApiError::bad_request)?;
    Ok((StatusCode::OK, Json(json!({ "status": "ok" }))))
}
