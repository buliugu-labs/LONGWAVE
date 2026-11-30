use std::sync::Arc;

use axum::extract::State;
use axum::Json;
use serde_json::{json, Value};

use crate::error::ApiResponse;
use crate::AppState;

/// GET /api/settings/desktop-state —— 桌面壳（关窗行为/主题）轮询用。
/// 值直接从透传的 Settings 树里取，缺省语义与 Kotlin 默认值一致。
pub async fn desktop_state(State(state): State<Arc<AppState>>) -> ApiResponse<Json<Value>> {
    let settings = state.settings.snapshot().await;
    let get = |key: &str, default: &str| -> String {
        settings
            .get(key)
            .and_then(|v| v.as_str())
            .unwrap_or(default)
            .to_string()
    };
    Ok(Json(json!({
        "desktopCloseBehavior": get("desktopCloseBehavior", "ASK"),
        "desktopThemeMode": get("desktopThemeMode", "SYSTEM"),
    })))
}
