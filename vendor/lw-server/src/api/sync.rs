//! Longwave Sync（LiveSync）控制端点：status / test / run。
//! 响应形状对齐 web-ui 的 LiveSyncPanel：
//! - status → SyncStatus（phase/lastSyncAt/lastError/pushedObjects/pulledObjects/manifestRevision）
//! - run → {pushed,pulled,deleted}；未配置电台时 400（比返回全 0 更 actionable）

use std::sync::Arc;

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use lw_core::sync::SyncEngine;
use serde_json::json;

use crate::error::{ApiError, ApiResponse};

#[derive(Clone)]
pub struct SyncState {
    pub engine: Arc<SyncEngine>,
}

pub fn sync_routes() -> Router<Arc<SyncState>> {
    Router::new()
        .route("/sync/status", get(sync_status))
        .route("/sync/test", post(sync_test))
        .route("/sync/run", post(sync_run))
}

async fn sync_status(State(st): State<Arc<SyncState>>) -> ApiResponse<Response> {
    Ok((StatusCode::OK, Json(st.engine.status_snapshot())).into_response())
}

async fn sync_test(State(st): State<Arc<SyncState>>) -> ApiResponse<Response> {
    st.engine
        .test_connection()
        .await
        .map_err(|e| ApiError::bad_request(format!("{e:#}")))?;
    Ok((StatusCode::OK, Json(json!({ "ok": true }))).into_response())
}

async fn sync_run(State(st): State<Arc<SyncState>>) -> ApiResponse<Response> {
    let stats = st
        .engine
        .sync_once(true)
        .await
        .map_err(|e| ApiError::internal_error(format!("{e:#}")))?
        .ok_or_else(|| {
            ApiError::bad_request(
                "station not configured (need enabled baseUrl + token in account page)",
            )
        })?;
    let (pushed, pulled, deleted) = stats;
    Ok((
        StatusCode::OK,
        Json(json!({ "pushed": pushed, "pulled": pulled, "deleted": deleted })),
    )
        .into_response())
}
