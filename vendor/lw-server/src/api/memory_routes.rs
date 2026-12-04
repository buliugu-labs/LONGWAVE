//! MemoryRoutes.kt（M5-4）：助手记忆库（Markdown 文件）管理端点。
//!
//! state 是独立的 MemoryState（Db + SettingsStore），不动 ChatState 的存量装配。
//! assistantId → memoryId 的换算（开全局记忆时共用一份）在这里做，
//! 未知助手 404 "assistant not found"（Kotlin ErrorResponse 同款 {error,code} 包络）。
//!
//! 与 Kotlin 的已知出入：MemoryConsolidationScheduler 未建模——
//! consolidation 恒为 {pendingTurns:0, running:false, lastRun:null}，organize 空操作。

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use lw_core::db::Db;
use lw_core::memory::{MemoryFile, MemoryRepository, MemoryWriteResult};
use lw_core::SettingsStore;

use crate::error::{ApiError, ApiResponse};

#[derive(Clone)]
pub struct MemoryState {
    pub db: Db,
    pub settings: SettingsStore,
}

impl MemoryState {
    fn repo(&self) -> MemoryRepository {
        MemoryRepository::new(self.db.clone())
    }

    /// `memoryIdOf`：assistantId 缺失或助手不存在都是 404 "assistant not found"
    fn memory_id_of(&self, assistant_id: Option<&str>) -> Result<String, ApiError> {
        let settings = self.settings.snapshot();
        let assistant_id =
            assistant_id.ok_or_else(|| ApiError::not_found("assistant not found"))?;
        let assistants = settings.get("assistants").and_then(Value::as_array);
        let raw = assistants
            .into_iter()
            .flatten()
            .find(|a| a.get("id").and_then(Value::as_str) == Some(assistant_id))
            .ok_or_else(|| ApiError::not_found("assistant not found"))?;
        Ok(lw_core::request::assistant_view(raw).memory_id())
    }
}

// ---------------------------------------------------------------------------
// DTO（kotlinx 默认 encodeDefaults=false：带默认值的可空字段为 null 时不出现）
// ---------------------------------------------------------------------------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MemoryFileSummaryDto {
    path: String,
    title: String,
    description: String,
    directory: String,
    updated_at: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MemoryFileDetailDto {
    path: String,
    title: String,
    description: String,
    aliases: Vec<String>,
    body: String,
    updated_at: i64,
    version: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MemoryConsolidationStatusDto {
    pending_turns: i32,
    running: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    last_run: Option<Value>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MemoryFilesResponse {
    files: Vec<MemoryFileSummaryDto>,
    consolidation: MemoryConsolidationStatusDto,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MemoryFileWriteRequest {
    assistant_id: String,
    path: String,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    aliases: Option<Vec<String>>,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    version: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FileQuery {
    #[serde(default)]
    assistant_id: Option<String>,
    #[serde(default)]
    path: Option<String>,
}

fn summary(file: &MemoryFile) -> MemoryFileSummaryDto {
    MemoryFileSummaryDto {
        path: file.path.clone(),
        title: file.title(),
        description: file.description(),
        directory: file.directory(),
        updated_at: file.updated_at,
    }
}

fn detail(file: &MemoryFile) -> MemoryFileDetailDto {
    MemoryFileDetailDto {
        path: file.path.clone(),
        title: file.title(),
        description: file.description(),
        aliases: file.aliases(),
        body: file.editable_body(),
        updated_at: file.updated_at,
        version: file.version(),
    }
}

/// 整理状态桩（见文件头）
fn consolidation_status() -> MemoryConsolidationStatusDto {
    MemoryConsolidationStatusDto {
        pending_turns: 0,
        running: false,
        last_run: None,
    }
}

// ---------------------------------------------------------------------------
// 端点
// ---------------------------------------------------------------------------

async fn files_list(
    State(state): State<MemoryState>,
    Query(q): Query<FileQuery>,
) -> ApiResponse<Json<MemoryFilesResponse>> {
    let memory_id = state.memory_id_of(q.assistant_id.as_deref())?;
    let files = state
        .repo()
        .get_files(&memory_id)
        .map_err(|e| ApiError::internal_error(e.to_string()))?
        .iter()
        .map(summary)
        .collect();
    Ok(Json(MemoryFilesResponse {
        files,
        consolidation: consolidation_status(),
    }))
}

async fn file_get(
    State(state): State<MemoryState>,
    Query(q): Query<FileQuery>,
) -> ApiResponse<Json<MemoryFileDetailDto>> {
    let memory_id = state.memory_id_of(q.assistant_id.as_deref())?;
    let path = q
        .path
        .as_deref()
        .ok_or_else(|| ApiError::bad_request("path required"))?;
    let file = state
        .repo()
        .get_file(&memory_id, path)
        .map_err(|e| ApiError::internal_error(e.to_string()))?
        .ok_or_else(|| ApiError::not_found("memory file not found"))?;
    Ok(Json(detail(&file)))
}

async fn file_post(
    State(state): State<MemoryState>,
    Json(request): Json<MemoryFileWriteRequest>,
) -> ApiResponse<Json<MemoryFileDetailDto>> {
    let memory_id = state.memory_id_of(Some(&request.assistant_id))?;
    let normalized = MemoryFile::normalize_path(&request.path)
        .ok_or_else(|| ApiError::bad_request("invalid path: use an absolute path ending in .md"))?;
    let current = state
        .repo()
        .get_file(&memory_id, &normalized)
        .map_err(|e| ApiError::internal_error(e.to_string()))?;
    // 与安卓端编辑页一致：由结构化字段拼回 frontmatter + 正文
    let content = match &request.body {
        Some(body) => current
            .clone()
            .unwrap_or_else(|| MemoryFile {
                path: normalized.clone(),
                content: String::new(),
                updated_at: 0,
            })
            .content_with(
                request.title.as_deref().unwrap_or_default(),
                request.description.as_deref().unwrap_or_default(),
                &request.aliases.clone().unwrap_or_default(),
                body,
            ),
        None => current
            .clone()
            .map(|c| c.content)
            .ok_or_else(|| ApiError::bad_request("body required"))?,
    };
    let result = state
        .repo()
        .write_file(&memory_id, &normalized, content, request.version.as_deref())
        .map_err(|e| ApiError::internal_error(e.to_string()))?;
    match result {
        MemoryWriteResult::Success(file) => Ok(Json(detail(file.as_ref().unwrap()))),
        MemoryWriteResult::Conflict(_) => Err(ApiError::new(
            StatusCode::CONFLICT,
            "version conflict, reload the file",
        )),
        MemoryWriteResult::Rejected(reason) => Err(ApiError::bad_request(reason)),
    }
}

async fn file_delete(
    State(state): State<MemoryState>,
    Query(q): Query<FileQuery>,
) -> ApiResponse<Json<Value>> {
    let memory_id = state.memory_id_of(q.assistant_id.as_deref())?;
    let path = q
        .path
        .as_deref()
        .ok_or_else(|| ApiError::bad_request("path required"))?;
    let result = state
        .repo()
        .delete_file(&memory_id, path, None)
        .map_err(|e| ApiError::internal_error(e.to_string()))?;
    match result {
        // 文件本来就不存在也算删除成功（前端列表可能过期）
        MemoryWriteResult::Success(_) | MemoryWriteResult::Conflict(_) => {
            Ok(Json(json!({"ok": true})))
        }
        MemoryWriteResult::Rejected(reason) => Err(ApiError::bad_request(reason)),
    }
}

async fn consolidation_get(
    State(state): State<MemoryState>,
    Query(q): Query<FileQuery>,
) -> ApiResponse<Json<MemoryConsolidationStatusDto>> {
    state.memory_id_of(q.assistant_id.as_deref())?;
    Ok(Json(consolidation_status()))
}

async fn organize_post(
    State(state): State<MemoryState>,
    Query(q): Query<FileQuery>,
) -> ApiResponse<Json<Value>> {
    // 调度器未建模：Kotlin 侧 organize 也立即返回（内部 running 防抖）
    state.memory_id_of(q.assistant_id.as_deref())?;
    Ok(Json(json!({"ok": true})))
}

pub fn memory_routes() -> axum::Router<MemoryState> {
    axum::Router::new()
        .route("/memory/files", get(files_list))
        .route(
            "/memory/file",
            get(file_get).post(file_post).delete(file_delete),
        )
        .route("/memory/consolidation", get(consolidation_get))
        .route("/memory/organize", post(organize_post))
}
