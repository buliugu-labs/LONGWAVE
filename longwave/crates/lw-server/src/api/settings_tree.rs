//! /api/settings 树操作端点全集 —— `SettingsRoutes.kt` 的移植。
//!
//! 真机实测钉死的契约（探针记录见 DEV_ARCHIVE / 本文件测试）：
//! - 所有端点成功恒返回 `{"status":"ok"}`（200）；
//! - ktor `receive<Dto>()` 失败（JSON 语法错、缺字段、类型错）→ **500**
//!   `{"error":"Failed to convert request body to class <DtoFQN>","code":500}`
//!   ——不是 400！这是 ktor StatusPages 兜底 Throwable 的现网行为，必须照抄；
//! - 唯一例外：/assistant/save 的 receive 在 runCatching 里 → 400
//!   `Invalid assistant JSON: Failed to convert request body to class kotlinx.serialization.json.JsonObject`；
//! - uuid 校验文案走 RouteUtils.kt：非法 → 400 `Invalid {name}`；
//! - 写路径全部过 lw_core::normalize（内置 provider/tts 会被逐 id 补回，assistantId 会回退）。

use axum::body::Bytes;
use axum::extract::State;
use axum::http::StatusCode;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

use crate::error::{ApiError, ApiResponse};
use crate::AppState;
use lw_core::settings::UpdateError;

// ---------------------------------------------------------------------------
// 请求体解析：精确复刻 ktor 的 500 包络
// ---------------------------------------------------------------------------

const OBJ_FQN: &str = "kotlinx.serialization.json.JsonObject";

/// 语法级解析 + DTO 反序列化，任一失败 → 500 "Failed to convert request body to class {fqn}"
pub(crate) async fn dto<T: serde::de::DeserializeOwned>(
    body: Bytes,
    fqn: &str,
) -> Result<T, ApiError> {
    let value = serde_json::from_slice::<Value>(&body).map_err(|_| convert_fail(fqn))?;
    T::deserialize(&value).map_err(|_| convert_fail(fqn))
}

fn convert_fail(fqn: &str) -> ApiError {
    ApiError::new(
        StatusCode::INTERNAL_SERVER_ERROR,
        format!("Failed to convert request body to class {fqn}"),
    )
}

/// receive<JsonObject>：要求合法 JSON 且顶层是对象
pub(crate) async fn json_object(body: Bytes) -> Result<serde_json::Map<String, Value>, ApiError> {
    let value = serde_json::from_slice::<Value>(&body).map_err(|_| convert_fail(OBJ_FQN))?;
    match value {
        Value::Object(o) => Ok(o),
        _ => Err(convert_fail(OBJ_FQN)),
    }
}

// ---------------------------------------------------------------------------
// UUID 校验（RouteUtils.kt:4 toUuid）。kotlin.uuid 接受 36 位带连字符或 32 位裸十六进制，
// 序列化为小写规范形式 —— 存回树里的 id 一律规范化。
// ---------------------------------------------------------------------------

pub(crate) fn to_uuid(raw: &str, name: &str) -> Result<String, ApiError> {
    let lowered = raw.to_lowercase();
    let hex: Vec<char> = if lowered.len() == 36 {
        let chars: Vec<char> = lowered.chars().collect();
        if chars[8] != '-' || chars[13] != '-' || chars[18] != '-' || chars[23] != '-' {
            return Err(ApiError::bad_request(format!("Invalid {name}")));
        }
        chars.iter().copied().filter(|c| *c != '-').collect()
    } else if lowered.len() == 32 {
        lowered.chars().collect()
    } else {
        return Err(ApiError::bad_request(format!("Invalid {name}")));
    };
    if !hex.iter().all(|c| c.is_ascii_hexdigit()) {
        return Err(ApiError::bad_request(format!("Invalid {name}")));
    }
    let s: String = hex.iter().collect();
    Ok(format!(
        "{}-{}-{}-{}-{}",
        &s[0..8],
        &s[8..12],
        &s[12..16],
        &s[16..20],
        &s[20..32]
    ))
}

/// uuid 数组 → 规范化 + 去重 + 保序（对齐 Kotlin map{toUuid}.toSet() 的 LinkedHashSet）
fn to_uuid_set(ids: &[String], name: &str) -> Result<Vec<String>, ApiError> {
    let mut out: Vec<String> = Vec::new();
    for id in ids {
        let u = to_uuid(id, name)?;
        if !out.contains(&u) {
            out.push(u);
        }
    }
    Ok(out)
}

fn id_eq_str(v: &Value, id_lower: &str) -> bool {
    v.get("id")
        .and_then(|x| x.as_str())
        .is_some_and(|s| s.to_lowercase() == id_lower)
}

fn find_assistant_idx(tree: &Value, id_lower: &str) -> Option<usize> {
    tree.get("assistants")
        .and_then(|a| a.as_array())?
        .iter()
        .position(|a| id_eq_str(a, id_lower))
}

fn find_model<'a>(tree: &'a Value, id_lower: &str) -> Option<&'a Value> {
    tree.get("providers")?.as_array()?.iter().find_map(|p| {
        p.get("models")?
            .as_array()?
            .iter()
            .find(|m| id_eq_str(m, id_lower))
    })
}

fn model_is_chat(model: &Value) -> bool {
    model.get("type").and_then(|v| v.as_str()) == Some("CHAT")
}

fn ok() -> ApiResponse<(StatusCode, Json<Value>)> {
    Ok((StatusCode::OK, Json(json!({ "status": "ok" }))))
}

// ---------------------------------------------------------------------------
// DTO（WebDto.kt；serde 默认忽略未知字段 ≈ kotlinx ignoreUnknownKeys=true）
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AssistantIdReq {
    assistant_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdateAssistantModelReq {
    assistant_id: String,
    model_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReasoningLevelReq {
    assistant_id: String,
    reasoning_level: ReasoningLevel,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct McpServersReq {
    assistant_id: String,
    mcp_server_ids: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct InjectionsReq {
    assistant_id: String,
    mode_injection_ids: Vec<String>,
    lorebook_ids: Vec<String>,
    #[serde(default)]
    quick_message_ids: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SearchEnabledReq {
    assistant_id: String,
    enabled: bool,
}

#[derive(Deserialize)]
struct IndexReq {
    index: i64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BuiltInToolReq {
    model_id: String,
    tool: String,
    enabled: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FavoriteModelsReq {
    model_ids: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ToggleProviderReq {
    provider_id: String,
    enabled: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProviderIdReq {
    provider_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ModelIdReq {
    model_id: String,
}

/// Reasoning.kt:11-30 @SerialName 全小写
#[derive(Deserialize)]
enum ReasoningLevel {
    #[serde(rename = "off")]
    Off,
    #[serde(rename = "auto")]
    Auto,
    #[serde(rename = "low")]
    Low,
    #[serde(rename = "medium")]
    Medium,
    #[serde(rename = "high")]
    High,
    #[serde(rename = "xhigh")]
    Xhigh,
    #[serde(rename = "max")]
    Max,
}

impl ReasoningLevel {
    fn as_str(&self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Auto => "auto",
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Xhigh => "xhigh",
            Self::Max => "max",
        }
    }
}

// ---------------------------------------------------------------------------
// 助手相关端点
// ---------------------------------------------------------------------------

const FQN_UPDATE_ASSISTANT: &str = "me.rerere.rikkahub.web.dto.UpdateAssistantRequest";
const FQN_ASSISTANT_MODEL: &str = "me.rerere.rikkahub.web.dto.UpdateAssistantModelRequest";
const FQN_THINKING: &str = "me.rerere.rikkahub.web.dto.UpdateAssistantReasoningLevelRequest";
const FQN_MCP: &str = "me.rerere.rikkahub.web.dto.UpdateAssistantMcpServersRequest";
const FQN_INJECTIONS: &str = "me.rerere.rikkahub.web.dto.UpdateAssistantInjectionsRequest";
const FQN_SEARCH_ENABLED: &str = "me.rerere.rikkahub.web.dto.UpdateSearchEnabledRequest";
const FQN_SEARCH_SERVICE: &str = "me.rerere.rikkahub.web.dto.UpdateSearchServiceRequest";
const FQN_BUILT_IN_TOOL: &str = "me.rerere.rikkahub.web.dto.UpdateBuiltInToolRequest";
const FQN_FAVORITE: &str = "me.rerere.rikkahub.web.dto.UpdateFavoriteModelsRequest";
const FQN_TOGGLE: &str = "me.rerere.rikkahub.web.dto.ToggleProviderRequest";
const FQN_PROVIDER_ID: &str = "me.rerere.rikkahub.web.dto.DeleteProviderRequest";
const FQN_MODEL_ID: &str = "me.rerere.rikkahub.web.dto.SelectModelRequest";
const FQN_DELETE_ASSISTANT: &str = "me.rerere.rikkahub.web.dto.DeleteAssistantRequest";

/// POST /settings/assistant —— 切换当前助手（PreferencesStore.kt:326 只写 assistantId；
/// 选了不存在的助手不报错，由规整把 assistantId 回退到第一个，真机验证同款）
pub async fn select_assistant(
    State(state): State<Arc<AppState>>,
    body: Bytes,
) -> ApiResponse<(StatusCode, Json<Value>)> {
    let req: AssistantIdReq = dto(body, FQN_UPDATE_ASSISTANT).await?;
    let id = to_uuid(&req.assistant_id, "assistantId")?;
    state
        .settings
        .update(move |mut tree| {
            tree["assistantId"] = json!(id);
            Ok(tree)
        })
        .await
        .map_err(ApiError::from)?;
    ok()
}

/// POST /settings/assistant/model（SettingsRoutes.kt:58）
pub async fn assistant_model(
    State(state): State<Arc<AppState>>,
    body: Bytes,
) -> ApiResponse<(StatusCode, Json<Value>)> {
    let req: UpdateAssistantModelReq = dto(body, FQN_ASSISTANT_MODEL).await?;
    let aid = to_uuid(&req.assistant_id, "assistantId")?;
    let mid = to_uuid(&req.model_id, "modelId")?;
    state
        .settings
        .update(move |mut tree| {
            let idx = find_assistant_idx(&tree, &aid)
                .ok_or_else(|| UpdateError::not_found("Assistant not found"))?;
            let model =
                find_model(&tree, &mid).ok_or_else(|| UpdateError::not_found("Model not found"))?;
            if !model_is_chat(model) {
                return Err(UpdateError::bad_request("modelId must be a chat model"));
            }
            tree["assistants"][idx]["chatModelId"] = json!(mid);
            Ok(tree)
        })
        .await
        .map_err(ApiError::from)?;
    ok()
}

/// POST /settings/assistant/thinking-budget（SettingsRoutes.kt:78）
pub async fn assistant_thinking_budget(
    State(state): State<Arc<AppState>>,
    body: Bytes,
) -> ApiResponse<(StatusCode, Json<Value>)> {
    let req: ReasoningLevelReq = dto(body, FQN_THINKING).await?;
    let aid = to_uuid(&req.assistant_id, "assistantId")?;
    let level = req.reasoning_level.as_str();
    state
        .settings
        .update(move |mut tree| {
            let idx = find_assistant_idx(&tree, &aid)
                .ok_or_else(|| UpdateError::not_found("Assistant not found"))?;
            tree["assistants"][idx]["reasoningLevel"] = json!(level);
            Ok(tree)
        })
        .await
        .map_err(ApiError::from)?;
    ok()
}

/// POST /settings/assistant/mcp（SettingsRoutes.kt:126）
pub async fn assistant_mcp(
    State(state): State<Arc<AppState>>,
    body: Bytes,
) -> ApiResponse<(StatusCode, Json<Value>)> {
    let req: McpServersReq = dto(body, FQN_MCP).await?;
    let aid = to_uuid(&req.assistant_id, "assistantId")?;
    let requested = to_uuid_set(&req.mcp_server_ids, "mcpServerIds")?;
    state
        .settings
        .update(move |mut tree| {
            let idx = find_assistant_idx(&tree, &aid)
                .ok_or_else(|| UpdateError::not_found("Assistant not found"))?;
            let valid: Vec<String> = tree
                .get("mcpServers")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|s| s.get("id"))
                        .filter_map(|s| s.as_str())
                        .map(|s| s.to_lowercase())
                        .collect()
                })
                .unwrap_or_default();
            if requested.iter().any(|id| !valid.contains(id)) {
                return Err(UpdateError::bad_request(
                    "mcpServerIds contains unknown server id",
                ));
            }
            tree["assistants"][idx]["mcpServers"] =
                Value::Array(requested.iter().map(|s| json!(s)).collect());
            Ok(tree)
        })
        .await
        .map_err(ApiError::from)?;
    ok()
}

/// POST /settings/assistant/injections（SettingsRoutes.kt:145，三列表逐项校验、先到先报错）
pub async fn assistant_injections(
    State(state): State<Arc<AppState>>,
    body: Bytes,
) -> ApiResponse<(StatusCode, Json<Value>)> {
    let req: InjectionsReq = dto(body, FQN_INJECTIONS).await?;
    let aid = to_uuid(&req.assistant_id, "assistantId")?;
    let mode = to_uuid_set(&req.mode_injection_ids, "modeInjectionIds")?;
    let lore = to_uuid_set(&req.lorebook_ids, "lorebookIds")?;
    let quick = to_uuid_set(&req.quick_message_ids, "quickMessageIds")?;
    state
        .settings
        .update(move |mut tree| {
            let idx = find_assistant_idx(&tree, &aid)
                .ok_or_else(|| UpdateError::not_found("Assistant not found"))?;
            let check = |ids: &[String], tree_key: &str, err: &str| -> Result<(), UpdateError> {
                let valid: Vec<String> = tree
                    .get(tree_key)
                    .and_then(|v| v.as_array())
                    .map(|a| {
                        a.iter()
                            .filter_map(|s| s.get("id"))
                            .filter_map(|s| s.as_str())
                            .map(|s| s.to_lowercase())
                            .collect()
                    })
                    .unwrap_or_default();
                if ids.iter().any(|id| !valid.contains(id)) {
                    return Err(UpdateError::bad_request(err));
                }
                Ok(())
            };
            check(
                &mode,
                "modeInjections",
                "modeInjectionIds contains unknown injection id",
            )?;
            check(
                &lore,
                "lorebooks",
                "lorebookIds contains unknown lorebook id",
            )?;
            check(
                &quick,
                "quickMessages",
                "quickMessageIds contains unknown quick message id",
            )?;
            let a = &mut tree["assistants"][idx];
            a["modeInjectionIds"] = Value::Array(mode.iter().map(|s| json!(s)).collect());
            a["lorebookIds"] = Value::Array(lore.iter().map(|s| json!(s)).collect());
            a["quickMessageIds"] = Value::Array(quick.iter().map(|s| json!(s)).collect());
            Ok(tree)
        })
        .await
        .map_err(ApiError::from)?;
    ok()
}

/// POST /settings/search/enabled（SettingsRoutes.kt:183）
pub async fn search_enabled(
    State(state): State<Arc<AppState>>,
    body: Bytes,
) -> ApiResponse<(StatusCode, Json<Value>)> {
    let req: SearchEnabledReq = dto(body, FQN_SEARCH_ENABLED).await?;
    let aid = to_uuid(&req.assistant_id, "assistantId")?;
    state
        .settings
        .update(move |mut tree| {
            let idx = find_assistant_idx(&tree, &aid)
                .ok_or_else(|| UpdateError::not_found("Assistant not found"))?;
            tree["assistants"][idx]["enableWebSearch"] = json!(req.enabled);
            Ok(tree)
        })
        .await
        .map_err(ApiError::from)?;
    ok()
}

/// POST /settings/search/service（SettingsRoutes.kt:196）
pub async fn search_service(
    State(state): State<Arc<AppState>>,
    body: Bytes,
) -> ApiResponse<(StatusCode, Json<Value>)> {
    let req: IndexReq = dto(body, FQN_SEARCH_SERVICE).await?;
    state
        .settings
        .update(move |mut tree| {
            let len = tree
                .get("searchServices")
                .and_then(|v| v.as_array())
                .map(|a| a.len())
                .unwrap_or(0);
            if len == 0 {
                return Err(UpdateError::bad_request("No search services configured"));
            }
            if req.index < 0 || req.index as usize >= len {
                return Err(UpdateError::bad_request(
                    "search service index out of range",
                ));
            }
            tree["searchServiceSelected"] = json!(req.index);
            Ok(tree)
        })
        .await
        .map_err(ApiError::from)?;
    ok()
}

// ---------------------------------------------------------------------------
// 模型端点
// ---------------------------------------------------------------------------

/// SettingsRoutes.kt:396 parseBuiltInTool：三种写法归一
fn parse_builtin_tool(tool: &str) -> Result<&'static str, ApiError> {
    match tool.trim().to_lowercase().as_str() {
        "search" => Ok("search"),
        "url_context" | "url-context" | "urlcontext" => Ok("url_context"),
        "image_generation" | "image-generation" | "imagegeneration" => Ok("image_generation"),
        _ => Err(ApiError::bad_request("Unsupported built-in tool")),
    }
}

/// POST /settings/model/built-in-tool（SettingsRoutes.kt:211）
/// Model.tools 是 Set<BuiltInTools>：加已存在的项不重复，删把相等项全删。
pub async fn model_builtin_tool(
    State(state): State<Arc<AppState>>,
    body: Bytes,
) -> ApiResponse<(StatusCode, Json<Value>)> {
    let req: BuiltInToolReq = dto(body, FQN_BUILT_IN_TOOL).await?;
    let mid = to_uuid(&req.model_id, "modelId")?;
    let alias = parse_builtin_tool(&req.tool)?;
    state
        .settings
        .update(move |mut tree| {
            let model =
                find_model(&tree, &mid).ok_or_else(|| UpdateError::not_found("Model not found"))?;
            if !model_is_chat(model) {
                return Err(UpdateError::bad_request("modelId must be a chat model"));
            }
            let mut updated = model.clone();
            let mut tools: Vec<Value> = updated
                .get("tools")
                .and_then(|t| t.as_array())
                .cloned()
                .unwrap_or_default();
            if req.enabled {
                if !tools
                    .iter()
                    .any(|t| t.get("type").and_then(|v| v.as_str()) == Some(alias))
                {
                    tools.push(json!({ "type": alias }));
                }
            } else {
                tools.retain(|t| t.get("type").and_then(|v| v.as_str()) != Some(alias));
            }
            updated["tools"] = Value::Array(tools);
            // providers.map { it.editModel(updated) }：按 id 原位替换
            if let Some(providers) = tree.get_mut("providers").and_then(|p| p.as_array_mut()) {
                for p in providers.iter_mut() {
                    if let Some(models) = p.get_mut("models").and_then(|m| m.as_array_mut()) {
                        for m in models.iter_mut() {
                            if id_eq_str(m, &mid) {
                                *m = updated.clone();
                            }
                        }
                    }
                }
            }
            Ok(tree)
        })
        .await
        .map_err(ApiError::from)?;
    ok()
}

/// POST /settings/favorite-models（SettingsRoutes.kt:241；
/// 注意 toUuid 的参数名是 "modelId" 单数；写后被规整过滤掉不存在的模型 id）
pub async fn favorite_models(
    State(state): State<Arc<AppState>>,
    body: Bytes,
) -> ApiResponse<(StatusCode, Json<Value>)> {
    let req: FavoriteModelsReq = dto(body, FQN_FAVORITE).await?;
    let ids = to_uuid_set(&req.model_ids, "modelId")?;
    state
        .settings
        .update(move |mut tree| {
            tree["favoriteModels"] = Value::Array(ids.iter().map(|s| json!(s)).collect());
            Ok(tree)
        })
        .await
        .map_err(ApiError::from)?;
    ok()
}

macro_rules! select_model_endpoint {
    ($name:ident, $key:literal) => {
        /// POST /settings/model/chat | /model/fast（SettingsRoutes.kt:321/336）
        pub async fn $name(
            State(state): State<Arc<AppState>>,
            body: Bytes,
        ) -> ApiResponse<(StatusCode, Json<Value>)> {
            let req: ModelIdReq = dto(body, FQN_MODEL_ID).await?;
            let mid = to_uuid(&req.model_id, "modelId")?;
            state
                .settings
                .update(move |mut tree| {
                    let model = find_model(&tree, &mid)
                        .ok_or_else(|| UpdateError::not_found("Model not found"))?;
                    if !model_is_chat(model) {
                        return Err(UpdateError::bad_request("modelId must be a chat model"));
                    }
                    tree[$key] = json!(mid);
                    Ok(tree)
                })
                .await
                .map_err(ApiError::from)?;
            ok()
        }
    };
}
select_model_endpoint!(model_chat, "chatModelId");
select_model_endpoint!(model_fast, "fastModelId");

// ---------------------------------------------------------------------------
// 提供商端点
// ---------------------------------------------------------------------------

/// ProviderSetting 多态判别 @SerialName 全集（ProviderSetting.kt）
const PROVIDER_TYPES: &[&str] = &["openai", "google", "claude", "chatgpt", "grok"];

/// POST /settings/provider —— 原始 JSON 多态透传 upsert（SettingsRoutes.kt:253）
/// Rust 侧不做全字段 schema 校验（Value 树透传），只复刻判别器与 name 检查；
/// kotlinx 的深度类型错误文案不逐字对齐（web-ui 只把 error 字符串原样弹出）。
pub async fn provider_save(
    State(state): State<Arc<AppState>>,
    body: Bytes,
) -> ApiResponse<(StatusCode, Json<Value>)> {
    let mut obj = json_object(body).await?;
    let Some(ty) = obj.get("type").and_then(|v| v.as_str()) else {
        return Err(ApiError::bad_request(
            "Invalid provider JSON: Class discriminator was missing and no default serializers were registered in the polymorphic scope of 'ProviderSetting'",
        ));
    };
    if !PROVIDER_TYPES.contains(&ty) {
        return Err(ApiError::bad_request(format!(
            "Invalid provider JSON: Serializer for subclass '{ty}' is not found in the polymorphic scope of 'ProviderSetting'"
        )));
    }
    // id：缺省时 kotlinx 按 Uuid.random() 默认值生成；存回树里的 id 规范化
    let id = match obj.get("id") {
        None => uuid::Uuid::new_v4().to_string(),
        Some(v) => match v.as_str().map(|s| s.to_string()) {
            Some(s) => to_uuid(&s, "id").map_err(|_| {
                ApiError::bad_request("Invalid provider JSON: cannot deserialize Uuid for field id")
            })?,
            None => {
                return Err(ApiError::bad_request(
                    "Invalid provider JSON: expected string for field id",
                ))
            }
        },
    };
    obj.insert("id".into(), json!(id));
    // provider.models[].id 同样规范化（kotlinx 解码 Model.id 为 Uuid 后重编码）
    if let Some(models) = obj.get_mut("models").and_then(|m| m.as_array_mut()) {
        for m in models.iter_mut() {
            if let Some(mid) = m.get("id").and_then(|v| v.as_str()).map(|s| s.to_string()) {
                if let Ok(u) = to_uuid(&mid, "id") {
                    m["id"] = json!(u);
                }
            }
        }
    }
    let name_blank = obj
        .get("name")
        .map(|v| v.as_str().is_none_or(|s| s.trim().is_empty()))
        .unwrap_or(true);
    if name_blank {
        return Err(ApiError::bad_request("provider name is required"));
    }
    state
        .settings
        .update(move |mut tree| {
            let providers = tree
                .get_mut("providers")
                .and_then(|p| p.as_array_mut())
                .ok_or_else(|| UpdateError::bad_request("settings providers is not an array"))?;
            if let Some(existing) = providers
                .iter_mut()
                .position(|p| id_eq_str(p, &id.to_lowercase()))
            {
                providers[existing] = Value::Object(obj.clone());
            } else {
                providers.push(Value::Object(obj.clone()));
            }
            Ok(tree)
        })
        .await
        .map_err(ApiError::from)?;
    ok()
}

/// POST /settings/provider/toggle（SettingsRoutes.kt:289）
pub async fn provider_toggle(
    State(state): State<Arc<AppState>>,
    body: Bytes,
) -> ApiResponse<(StatusCode, Json<Value>)> {
    let req: ToggleProviderReq = dto(body, FQN_TOGGLE).await?;
    let pid = to_uuid(&req.provider_id, "providerId")?;
    state
        .settings
        .update(move |mut tree| {
            let providers = tree
                .get_mut("providers")
                .and_then(|p| p.as_array_mut())
                .ok_or_else(|| UpdateError::not_found("Provider not found"))?;
            let idx = providers
                .iter_mut()
                .position(|p| id_eq_str(p, &pid.to_lowercase()))
                .ok_or_else(|| UpdateError::not_found("Provider not found"))?;
            providers[idx]["enabled"] = json!(req.enabled);
            Ok(tree)
        })
        .await
        .map_err(ApiError::from)?;
    ok()
}

/// POST /settings/provider/delete（SettingsRoutes.kt:306；
/// 内置 provider 删了会被规整按默认值补回末尾 —— 真机实测同款行为）
pub async fn provider_delete(
    State(state): State<Arc<AppState>>,
    body: Bytes,
) -> ApiResponse<(StatusCode, Json<Value>)> {
    let req: ProviderIdReq = dto(body, FQN_PROVIDER_ID).await?;
    let pid = to_uuid(&req.provider_id, "providerId")?;
    state
        .settings
        .update(move |mut tree| {
            let providers = tree
                .get_mut("providers")
                .and_then(|p| p.as_array_mut())
                .ok_or_else(|| UpdateError::not_found("Provider not found"))?;
            let before = providers.len();
            providers.retain(|p| !id_eq_str(p, &pid.to_lowercase()));
            if providers.len() == before {
                return Err(UpdateError::not_found("Provider not found"));
            }
            Ok(tree)
        })
        .await
        .map_err(ApiError::from)?;
    ok()
}

// ---------------------------------------------------------------------------
// 助手 CRUD
// ---------------------------------------------------------------------------

/// POST /settings/assistant/save（SettingsRoutes.kt:353；
/// receive<JsonObject> 在 runCatching 内 → 非对象 body 也报 400 而非 500，实测钉死）
pub async fn assistant_save(
    State(state): State<Arc<AppState>>,
    body: Bytes,
) -> ApiResponse<(StatusCode, Json<Value>)> {
    let mut obj = match json_object(body).await {
        Ok(o) => o,
        Err(_) => {
            return Err(ApiError::bad_request(
                "Invalid assistant JSON: Failed to convert request body to class kotlinx.serialization.json.JsonObject",
            ))
        }
    };
    // 最小 schema 检查：id 必须是合法 Uuid（kotlinx Assistant.id: Uuid 解码失败 → 400）
    let id = match obj.get("id").and_then(|v| v.as_str()).map(|s| s.to_string()) {
        Some(s) => to_uuid(&s, "id").map_err(|_| {
            ApiError::bad_request(
                "Invalid assistant JSON: Expected either a 36-char string in the standard hex-and-dash UUID format or a 32-char hexadecimal string",
            )
        })?,
        None => {
            return Err(ApiError::bad_request(
                "Invalid assistant JSON: missing value for id",
            ))
        }
    };
    obj.insert("id".into(), json!(id));
    state
        .settings
        .update(move |mut tree| {
            let assistants = tree
                .get_mut("assistants")
                .and_then(|a| a.as_array_mut())
                .ok_or_else(|| UpdateError::bad_request("settings assistants is not an array"))?;
            if let Some(existing) = assistants
                .iter_mut()
                .position(|a| id_eq_str(a, &id.to_lowercase()))
            {
                assistants[existing] = Value::Object(obj.clone());
            } else {
                assistants.push(Value::Object(obj.clone()));
            }
            Ok(tree)
        })
        .await
        .map_err(ApiError::from)?;
    ok()
}

/// POST /settings/assistant/delete（SettingsRoutes.kt:372；
/// 删的是当前助手时由规整把 assistantId 回退到列表第一个 —— 真机实测同款）
pub async fn assistant_delete(
    State(state): State<Arc<AppState>>,
    body: Bytes,
) -> ApiResponse<(StatusCode, Json<Value>)> {
    let req: AssistantIdReq = dto(body, FQN_DELETE_ASSISTANT).await?;
    let aid = to_uuid(&req.assistant_id, "assistantId")?;
    state
        .settings
        .update(move |mut tree| {
            let assistants = tree
                .get("assistants")
                .and_then(|a| a.as_array())
                .map(|a| a.len())
                .unwrap_or(0);
            if find_assistant_idx(&tree, &aid.to_lowercase()).is_none() {
                return Err(UpdateError::not_found("Assistant not found"));
            }
            if assistants <= 1 {
                return Err(UpdateError::bad_request("Cannot delete the last assistant"));
            }
            let list = tree.get_mut("assistants").unwrap().as_array_mut().unwrap();
            list.retain(|a| !id_eq_str(a, &aid.to_lowercase()));
            Ok(tree)
        })
        .await
        .map_err(ApiError::from)?;
    ok()
}
