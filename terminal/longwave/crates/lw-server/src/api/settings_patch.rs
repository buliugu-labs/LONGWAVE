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
    let mut incoming = json_object(body).await?;
    // #35：字体是跨设备同步里唯一「本机改过才推」的展示键——本机提交字号/粗细时
    // 置本地脏标记 fontSyncDirty（推送剥除、拉取本地优先，见 sync.rs）
    let font_touched = incoming
        .get("displaySetting")
        .and_then(Value::as_object)
        .map(|o| o.contains_key("fontSizeRatio") || o.contains_key("fontWeight"))
        .unwrap_or(false);
    if font_touched {
        incoming.insert("fontSyncDirty".into(), json!(true));
    }
    state
        .settings
        .patch(incoming)
        .await
        .map_err(ApiError::from)?;
    Ok((StatusCode::OK, Json(json!({ "status": "ok" }))))
}
