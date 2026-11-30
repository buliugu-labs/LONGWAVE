use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::State;
use axum::http::StatusCode;
use axum::Json;
use serde_json::{json, Value};

use crate::api::settings_tree::json_object;
use crate::error::{ApiError, ApiResponse};
use crate::AppState;

/// POST /api/settings/patch —— 顶层 key 浅合并（对齐 SettingsRoutes.kt:90 的响应形状）。
/// body 非 JSON 对象 → 500 "Failed to convert request body to class kotlinx.serialization.json.JsonObject"
/// （真机实测：ktor receive<JsonObject> 的转换失败走 StatusPages Throwable 兜底）。
pub async fn settings_patch(
    State(state): State<Arc<AppState>>,
    body: Bytes,
) -> ApiResponse<(StatusCode, Json<Value>)> {
    let incoming = json_object(body).await?;
    state
        .settings
        .patch(incoming)
        .await
        .map_err(ApiError::from)?;
    Ok((StatusCode::OK, Json(json!({ "status": "ok" }))))
}
