pub mod conversations;
pub mod desktop_state;
pub mod events;
pub mod folders;
pub mod settings_patch;
pub mod settings_tree;

use std::sync::Arc;

use axum::extract::Request;
use axum::http::StatusCode;
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{routing::get, Router};
use serde_json::json;

use crate::AppState;

/// 全部 API 路由（**去掉 /api 前缀**，由 main/tests 用 `nest("/api", ...)` 挂载，
/// 这样未匹配路径进本 router 的 fallback（404 壳），而 SPA/静态文件走外层
/// fallback_service，两层互不干扰——matchit 不允许 catch-all 与静态兄弟路由共存，
/// 只有 nest 的子 trie 边界能干净地划分 /api 命名空间）。
pub fn api_routes() -> Router<Arc<AppState>> {
    Router::new()
        .route("/events", get(events::events_sse))
        .route("/folders", get(folders::folders_list))
        .route("/conversations/paged", get(conversations::conversations_paged))
        .route("/settings/desktop-state", get(desktop_state::desktop_state))
        .route("/settings/patch", post(settings_patch::settings_patch))
        // ---- SettingsRoutes.kt 全集 ----
        .route("/settings/assistant", post(settings_tree::select_assistant))
        .route("/settings/assistant/model", post(settings_tree::assistant_model))
        .route(
            "/settings/assistant/thinking-budget",
            post(settings_tree::assistant_thinking_budget),
        )
        .route("/settings/assistant/mcp", post(settings_tree::assistant_mcp))
        .route(
            "/settings/assistant/injections",
            post(settings_tree::assistant_injections),
        )
        .route("/settings/assistant/save", post(settings_tree::assistant_save))
        .route(
            "/settings/assistant/delete",
            post(settings_tree::assistant_delete),
        )
        .route("/settings/search/enabled", post(settings_tree::search_enabled))
        .route("/settings/search/service", post(settings_tree::search_service))
        .route(
            "/settings/model/built-in-tool",
            post(settings_tree::model_builtin_tool),
        )
        .route("/settings/model/chat", post(settings_tree::model_chat))
        .route("/settings/model/fast", post(settings_tree::model_fast))
        .route("/settings/favorite-models", post(settings_tree::favorite_models))
        .route("/settings/provider", post(settings_tree::provider_save))
        .route("/settings/provider/toggle", post(settings_tree::provider_toggle))
        .route("/settings/provider/delete", post(settings_tree::provider_delete))
        // 未匹配的 /api/* → Kotlin StatusPages 的通用 404 壳（handler 主动的 404
        // 带具体消息走 exception<ApiException>，不会被这里覆盖）
        .fallback(api_not_found)
        // 方法不匹配：Ktor 路由按方法注册，没有 405 的概念，同样落到 NotFound
        .layer(middleware::from_fn(ktor_method_not_found))
}

pub async fn api_not_found() -> Response {
    not_found_envelope()
}

/// handler 主动返回的 404（"Assistant not found" 等）在 Kotlin 走 exception<ApiException>
/// 带具体消息；只有路径/方法不匹配才进 StatusPages NotFound 的通用壳。
/// 注意：nest("/api") 会剥掉前缀，这里不要按路径判断——本 router 只存在于 /api 命名空间内。
async fn ktor_method_not_found(req: Request, next: Next) -> Response {
    let res = next.run(req).await;
    if res.status() == StatusCode::METHOD_NOT_ALLOWED {
        return not_found_envelope();
    }
    res
}

fn not_found_envelope() -> Response {
    (
        StatusCode::NOT_FOUND,
        axum::Json(json!({ "error": "Not Found", "code": 404 })),
    )
        .into_response()
}
