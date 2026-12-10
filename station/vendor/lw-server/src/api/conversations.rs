use std::collections::HashMap;
use std::sync::Arc;

use axum::extract::{Query, State};
use axum::Json;
use lw_core::db::ListFilter;
use serde::Serialize;

use crate::error::{ApiError, ApiResponse};
use crate::AppState;

/// GET /api/conversations/paged —— 对齐 ConversationRoutes.kt:72-124：
/// - offset 缺省 0（负数 400）、limit 缺省 20（须在 1..=100）；
/// - query 非空 → 助手内标题 LIKE（忽略 folderId）；folderId ""/none → 未归档；<uuid> → 指定文件夹；
/// - nextOffset = 若本页不满 limit 则 null 否则 offset+limit；hasMore = nextOffset != null；
/// - isGenerating 在 M2 恒 false（生成链 M4 才接）。
///
/// JSON 形状锁 tests/fixtures/kotlin/conversations_paged.json（Kotlin JsonInstant encodeDefaults=true，
/// 所以 nextOffset/hasMore 恒输出）。
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationListDto {
    id: String,
    assistant_id: String,
    title: String,
    is_pinned: bool,
    folder_id: Option<String>,
    create_at: i64,
    update_at: i64,
    is_generating: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PagedResult {
    items: Vec<ConversationListDto>,
    next_offset: Option<usize>,
    has_more: bool,
}

pub async fn conversations_paged(
    State(state): State<Arc<AppState>>,
    Query(params): Query<HashMap<String, String>>,
) -> ApiResponse<Json<PagedResult>> {
    let offset = match params.get("offset") {
        Some(s) => s
            .parse::<i64>()
            .map_err(|_| ApiError::bad_request("offset must be >= 0"))?,
        None => 0,
    };
    let limit = match params.get("limit") {
        Some(s) => s
            .parse::<usize>()
            .map_err(|_| ApiError::bad_request("limit must be in 1..100"))?,
        None => 20,
    };
    if offset < 0 {
        return Err(ApiError::bad_request("offset must be >= 0"));
    }
    if !(1..=100).contains(&limit) {
        return Err(ApiError::bad_request("limit must be in 1..100"));
    }
    let query = params.get("query").map(|s| s.trim()).unwrap_or("");
    let folder_param: Option<&str> = params.get("folderId").map(|s| s.as_str());

    let assistant_id = state.assistant_id().await;
    let sort_by_create = state.sort_by_create_time().await;
    let db = state.db.clone();
    // (kind, 参数, 参数2) → 在 spawn_blocking 内还原 ListFilter（'static 要求）
    let filter_spec: (&str, String, String) = if !query.is_empty() {
        ("search", assistant_id.clone(), query.to_string())
    } else {
        match folder_param.map(str::trim) {
            None => ("assistant", assistant_id.clone(), String::new()),
            Some("") | Some("none") => ("unfiled", assistant_id.clone(), String::new()),
            Some(folder_id) => ("folder", String::new(), folder_id.to_string()),
        }
    };
    let rows = tokio::task::spawn_blocking(move || {
        let (kind, assistant, arg) = filter_spec;
        let filter = match kind {
            "search" => ListFilter::SearchTitle {
                assistant_id: &assistant,
                keyword: &arg,
            },
            "unfiled" => ListFilter::Unfiled {
                assistant_id: &assistant,
            },
            "folder" => ListFilter::OfFolder { folder_id: &arg },
            _ => ListFilter::OfAssistant {
                assistant_id: &assistant,
            },
        };
        db.list_conversations(&filter, sort_by_create, offset as usize, limit)
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| ApiError::internal_error(e.to_string()))?
    .map_err(ApiError::internal_error)?;

    let items = rows
        .into_iter()
        .map(|r| ConversationListDto {
            id: r.id,
            assistant_id: r.assistant_id,
            title: r.title,
            is_pinned: r.is_pinned,
            folder_id: r.folder_id,
            create_at: r.created_at,
            update_at: r.updated_at,
            is_generating: false,
        })
        .collect::<Vec<_>>();
    let next_offset = if items.len() < limit {
        None
    } else {
        Some(offset as usize + limit)
    };
    Ok(Json(PagedResult {
        items,
        has_more: next_offset.is_some(),
        next_offset,
    }))
}
