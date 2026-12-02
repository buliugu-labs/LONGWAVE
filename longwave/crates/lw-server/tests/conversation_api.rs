//! M4 step7：会话端点行为测试（wire 形状、错误分支、SSE /stream）。
//! fixture 字节对拍在 conversation_wire_contract.rs（另起，需要 Kotlin 靶子实录）。

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use axum::body::{Body, Bytes};
use axum::http::Request;
use axum::Router;
use http_body_util::BodyExt;
use lw_ai::agent::AiProvider;
use lw_ai::provider::types::{
    GenerationParams, OpenAiConfig, ProviderError, TextGenerationResult, UIMessageParts,
};
use lw_ai::ui::{MessageRole, StreamChunk, UIMessage, UIMessagePart};
use lw_core::db::{ConversationFull, ConversationRow, FolderRow};
use lw_core::{ChatService, Db, SettingsStore};
use lw_server::{api, AppState, ChatState};
use serde_json::{json, Value};
use tower::ServiceExt;

const ASSISTANT: &str = "0950e2dc-9bd5-4801-afa3-aa887aa36b4e";
const OTHER_ASSISTANT: &str = "3d47790c-c415-4b90-9388-751128adb0a0";
const MODEL_CHAT: &str = "11111111-1111-1111-1111-111111111111";
const MODEL_CHAT_SEARCH: &str = "22222222-2222-2222-2222-222222222222";
const MODEL_EMBED: &str = "33333333-3333-3333-3333-333333333333";
const MODEL_DANGLING: &str = "44444444-4444-4444-4444-444444444444";
const INJECTION: &str = "55555555-5555-5555-5555-555555555555";
const LOREBOOK: &str = "66666666-6666-6666-6666-666666666666";
const MCP_SERVER: &str = "77777777-7777-7777-7777-777777777777";

const CONV: &str = "aaaaaaaa-0000-0000-0000-000000000001";
const MISSING: &str = "bbbbbbbb-0000-0000-0000-000000000002";
const ZERO_UUID: &str = "00000000-0000-0000-0000-000000000000";

fn fixture_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/kotlin")
}

fn test_settings() -> Value {
    json!({
        "assistantId": ASSISTANT,
        "chatModelId": MODEL_CHAT,
        "fastModelId": MODEL_CHAT,
        "enableAutoTitle": false,
        "enableSuggestion": false,
        "networkSetting": { "enableAutoRetry": false },
        "providers": [{
            "type": "openai",
            "id": "p1",
            "apiKey": "sk-test",
            "baseUrl": "https://api.example.com/v1",
            "chatCompletionsPath": "/chat/completions",
            "customHeaders": [],
            "models": [
                { "id": MODEL_CHAT, "modelId": "gpt-4o", "displayName": "GPT-4o", "type": "CHAT" },
                { "id": MODEL_CHAT_SEARCH, "modelId": "gpt-search", "displayName": "Searched", "type": "CHAT", "tools": ["search"] },
                { "id": MODEL_EMBED, "modelId": "embed-v3", "displayName": "Embed", "type": "EMBEDDING" }
            ]
        }],
        "assistants": [{
            "id": ASSISTANT, "name": "A", "systemPrompt": "",
            "chatModelId": MODEL_CHAT, "temperature": null, "topP": null, "maxTokens": null,
            "contextMessageLimit": 32, "streamOutput": false, "reasoningLevel": "off",
            "customHeaders": [], "customBodies": [],
            "allowConversationSystemPrompt": false,
            "enableWebSearch": false, "mcpServers": [], "workspaceId": null,
            "enabledSkills": [], "modeInjectionIds": [], "lorebookIds": []
        }, {
            "id": OTHER_ASSISTANT, "name": "B", "systemPrompt": "",
            "chatModelId": MODEL_CHAT, "temperature": null, "topP": null, "maxTokens": null,
            "contextMessageLimit": 32, "streamOutput": false, "reasoningLevel": "off",
            "customHeaders": [], "customBodies": [],
            "allowConversationSystemPrompt": false,
            "enableWebSearch": false, "mcpServers": [], "workspaceId": null,
            "enabledSkills": [], "modeInjectionIds": [], "lorebookIds": []
        }],
        "modeInjections": [{ "id": INJECTION, "name": "inj", "content": "x", "enabled": true }],
        "lorebooks": [{ "id": LOREBOOK, "name": "lb", "entries": [], "enabled": true }],
        "mcpServers": [{ "id": MCP_SERVER, "name": "mcp", "enabled": true }]
    })
}

enum ProviderKind {
    Echo,
    Fail,
}

/// 把 seed 写进临时 settings.json，走真实 open 路径（含 normalize）
async fn setup_with_provider(
    kind: ProviderKind,
) -> (Router, Arc<AppState>, lw_core::ChatServiceRef) {
    let dir = std::env::temp_dir().join(format!("lw-conv-test-{}", uuid::Uuid::new_v4()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let store = SettingsStore::open(&dir.join("settings.json"), test_settings())
        .await
        .unwrap();
    let db = Db::open(&dir.join("longwave.sqlite")).unwrap();
    let provider: Arc<dyn AiProvider> = match kind {
        ProviderKind::Echo => Arc::new(EchoProvider::default()),
        ProviderKind::Fail => Arc::new(FailProvider),
    };
    let app_state = Arc::new(AppState {
        settings: store.clone(),
        db: db.clone(),
    });
    let chat = ChatService::new(Arc::new(db), store, provider);
    let chat_state = Arc::new(ChatState {
        app: Arc::clone(&app_state),
        chat: Arc::clone(&chat),
    });
    let app = Router::new().nest(
        "/api",
        api::api_routes()
            .with_state(Arc::clone(&app_state))
            .merge(api::chat_api_routes().with_state(Arc::clone(&chat_state))),
    );
    (app, app_state, chat)
}

async fn setup() -> (Router, Arc<AppState>) {
    let (app, state, _) = setup_with_provider(ProviderKind::Echo).await;
    (app, state)
}

// ---------------------------------------------------------------------------
// 假 provider（非流式 generate_text：第 0 次回显，后续是标题/建议类调用）
// ---------------------------------------------------------------------------

#[derive(Default)]
struct EchoProvider {
    calls: AtomicUsize,
}

#[async_trait]
impl AiProvider for EchoProvider {
    async fn stream_text(
        &self,
        _c: &OpenAiConfig,
        _m: &[UIMessage],
        _p: &GenerationParams,
    ) -> Result<
        tokio::sync::mpsc::UnboundedReceiver<Result<StreamChunk, ProviderError>>,
        ProviderError,
    > {
        Err(ProviderError::http("stream not used in these tests"))
    }

    async fn generate_text(
        &self,
        _c: &OpenAiConfig,
        messages: &[UIMessage],
        _p: &GenerationParams,
    ) -> Result<TextGenerationResult, ProviderError> {
        let n = self.calls.fetch_add(1, Ordering::Relaxed);
        let parts = if n == 0 {
            let last_user = messages
                .iter()
                .rev()
                .find(|m| m.role == MessageRole::User)
                .unwrap();
            vec![UIMessagePart::text(format!(
                "echo: {}",
                last_user.to_text()
            ))]
        } else {
            vec![UIMessagePart::text("Title")]
        };
        Ok(TextGenerationResult {
            id: "gen-1".into(),
            model: "gpt-4o".into(),
            message: UIMessageParts {
                role: MessageRole::Assistant,
                parts,
                annotations: vec![],
            },
            finish_reason: "stop".into(),
            usage: None,
        })
    }
}

struct FailProvider;

#[async_trait]
impl AiProvider for FailProvider {
    async fn stream_text(
        &self,
        _c: &OpenAiConfig,
        _m: &[UIMessage],
        _p: &GenerationParams,
    ) -> Result<
        tokio::sync::mpsc::UnboundedReceiver<Result<StreamChunk, ProviderError>>,
        ProviderError,
    > {
        Err(ProviderError::http("upstream 400 bad request"))
    }

    async fn generate_text(
        &self,
        _c: &OpenAiConfig,
        _m: &[UIMessage],
        _p: &GenerationParams,
    ) -> Result<TextGenerationResult, ProviderError> {
        Err(ProviderError::http("upstream 400 bad request"))
    }
}

// ---------------------------------------------------------------------------
// HTTP 小工具
// ---------------------------------------------------------------------------

async fn get_json(app: &Router, path: &str) -> (u16, Value) {
    let (status, text) = get_raw(app, path).await;
    let json = if text.is_empty() {
        Value::Null
    } else {
        serde_json::from_str(&text).unwrap_or(Value::Null)
    };
    (status, json)
}

async fn get_raw(app: &Router, path: &str) -> (u16, String) {
    let res = app
        .clone()
        .oneshot(Request::get(path).body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = res.status().as_u16();
    let body = res.into_body().collect().await.unwrap().to_bytes();
    (status, String::from_utf8(body.to_vec()).unwrap())
}

/// 按**输出序**提取响应里第一个 JSON 对象的 top-level 键
/// （serde_json 的 Value 是 BTreeMap，不能用来验键序；M2/M3 定的规矩：形状对拍走原始字节）
fn first_object_keys(text: &str) -> Vec<String> {
    let start = match text.find('{') {
        Some(i) => i,
        None => return Vec::new(),
    };
    let bytes: Vec<char> = text[start..].chars().collect();
    let mut depth = 0usize;
    let mut keys = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() {
        match bytes[i] {
            '{' | '[' => depth += 1,
            ']' | '}' => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            '"' if depth == 1 => {
                let mut key = String::new();
                i += 1;
                while i < bytes.len() && bytes[i] != '"' {
                    if bytes[i] == '\\' {
                        i += 1;
                    }
                    key.push(bytes[i]);
                    i += 1;
                }
                // 后面第一个非空白字符是 : → 是键
                let mut j = i + 1;
                while j < bytes.len() && bytes[j].is_whitespace() {
                    j += 1;
                }
                if j < bytes.len() && bytes[j] == ':' {
                    keys.push(key);
                }
            }
            _ => {}
        }
        i += 1;
    }
    keys
}

async fn post_json(app: &Router, path: &str, body: Value) -> (u16, Value) {
    post_raw(app, path, Bytes::from(body.to_string())).await
}

async fn post_raw(app: &Router, path: &str, body: Bytes) -> (u16, Value) {
    let res = app
        .clone()
        .oneshot(
            Request::post(path)
                .header("content-type", "application/json")
                .body(Body::from(body))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = res.status().as_u16();
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    let json = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, json)
}

async fn delete_res(app: &Router, path: String) -> u16 {
    let res = app
        .clone()
        .oneshot(Request::delete(path).body(Body::empty()).unwrap())
        .await
        .unwrap();
    res.status().as_u16()
}

/// 库里直插一个会话（不经过 ChatService，制造"存在于 DB"的前置状态）
fn seed_conversation(app: &AppState, id: &str) {
    let row = ConversationRow {
        id: id.into(),
        assistant_id: ASSISTANT.into(),
        title: "seed".into(),
        is_pinned: false,
        folder_id: None,
        created_at: 1000,
        updated_at: 2000,
    };
    app.db
        .insert_conversation(&ConversationFull {
            base: row,
            config: "{}".into(),
        })
        .unwrap();
}

/// 等会话生成收口（轮询详情的 isGenerating）
async fn wait_generating_done(app: &Router, id: &str) {
    for _ in 0..200 {
        let (_, body) = get_json(app, &format!("/api/conversations/{id}")).await;
        if body["isGenerating"] == json!(false) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("generation did not finish for {id}");
}

// ---------------------------------------------------------------------------
// 形状与基本动作
// ---------------------------------------------------------------------------

#[tokio::test]
async fn list_and_paged_empty() {
    let (app, _) = setup().await;
    let (code, body) = get_json(&app, "/api/conversations").await;
    assert_eq!((code, body), (200, json!([])));
    let (code, body) = get_json(&app, "/api/conversations/paged").await;
    assert_eq!(code, 200);
    assert_eq!(
        body,
        json!({ "items": [], "nextOffset": null, "hasMore": false }),
        "encodeDefaults：nextOffset/hasMore 恒输出"
    );
}

#[tokio::test]
async fn list_item_shape_and_is_generating() {
    let (app, state) = setup().await;
    seed_conversation(&state, CONV);
    let (code, body) = get_json(&app, "/api/conversations").await;
    assert_eq!(code, 200);
    assert_eq!(
        body[0],
        json!({
            "id": CONV,
            "assistantId": ASSISTANT,
            "title": "seed",
            "isPinned": false,
            "folderId": null,
            "createAt": 1000,
            "updateAt": 2000,
            "isGenerating": false,
        }),
        "ConversationListDto 恒输出形状"
    );
}

#[tokio::test]
async fn get_detail_shape_and_404() {
    let (app, state) = setup().await;
    seed_conversation(&state, CONV);
    let (code, body) = get_json(&app, &format!("/api/conversations/{CONV}")).await;
    assert_eq!(code, 200);
    // ConversationDto 完整键序（WebDto.kt:219）按输出字节验证，空会话形态
    let (_, text) = get_raw(&app, &format!("/api/conversations/{CONV}")).await;
    let keys = first_object_keys(&text);
    assert_eq!(
        keys,
        [
            "id",
            "assistantId",
            "title",
            "messages",
            "chatSuggestions",
            "isPinned",
            "customSystemPrompt",
            "modeInjectionIds",
            "lorebookIds",
            "config",
            "workspaceCwd",
            "folderId",
            "createAt",
            "updateAt",
            "isGenerating"
        ]
    );
    // "{}" blob = 无 config（conversation.rs config_blob_roundtrip 钉死的语义）
    assert_eq!(body["config"], json!(null));
    assert_eq!(body["messages"], json!([]));

    let (code, body) = get_json(&app, &format!("/api/conversations/{MISSING}")).await;
    assert_eq!(
        (code, body),
        (
            404,
            json!({ "error": "Conversation not found", "code": 404 })
        )
    );

    let (code, body) = get_json(&app, "/api/conversations/not-a-uuid").await;
    assert_eq!(
        (code, body),
        (
            400,
            json!({ "error": "Invalid conversation id", "code": 400 })
        )
    );
}

#[tokio::test]
async fn delete_paths() {
    let (app, state) = setup().await;
    assert_eq!(
        delete_res(&app, format!("/api/conversations/{MISSING}")).await,
        404
    );
    seed_conversation(&state, CONV);
    assert_eq!(
        delete_res(&app, format!("/api/conversations/{CONV}")).await,
        204
    );
    assert!(!state.db.exists_conversation(CONV).unwrap());
}

#[tokio::test]
async fn pin_title_flows() {
    let (app, state) = setup().await;
    seed_conversation(&state, CONV);

    let (code, body) = post_json(&app, &format!("/api/conversations/{CONV}/pin"), json!({})).await;
    assert_eq!((code, body), (200, json!({ "status": "updated" })));
    let (_, detail) = get_json(&app, &format!("/api/conversations/{CONV}")).await;
    assert_eq!(detail["isPinned"], json!(true));

    let (code, body) = post_json(
        &app,
        &format!("/api/conversations/{CONV}/title"),
        json!({ "title": "  新标题  " }),
    )
    .await;
    assert_eq!((code, body), (200, json!({ "status": "updated" })));
    let (_, detail) = get_json(&app, &format!("/api/conversations/{CONV}")).await;
    assert_eq!(detail["title"], json!("新标题"), "trim 后入库");

    let (code, body) = post_json(
        &app,
        &format!("/api/conversations/{CONV}/title"),
        json!({ "title": "   " }),
    )
    .await;
    assert_eq!(
        (code, body),
        (
            400,
            json!({ "error": "Title must not be blank", "code": 400 })
        )
    );

    // 不存在会话：先 requireConversation → 404
    let (code, body) = post_json(
        &app,
        &format!("/api/conversations/{MISSING}/title"),
        json!({ "title": "x" }),
    )
    .await;
    assert_eq!(
        (code, body),
        (
            404,
            json!({ "error": "Conversation not found", "code": 404 })
        )
    );
}

// ---------------------------------------------------------------------------
// /config 与 /injections
// ---------------------------------------------------------------------------

#[tokio::test]
async fn config_validation() {
    let (app, state) = setup().await;
    seed_conversation(&state, CONV);

    // 不存在的模型 → 404 Model not found
    let (code, body) = post_json(
        &app,
        &format!("/api/conversations/{CONV}/config"),
        json!({ "chatModelId": MODEL_DANGLING }),
    )
    .await;
    assert_eq!(
        (code, body),
        (404, json!({ "error": "Model not found", "code": 404 }))
    );

    // 存在但不是 chat 模型 → 400
    let (code, body) = post_json(
        &app,
        &format!("/api/conversations/{CONV}/config"),
        json!({ "chatModelId": MODEL_EMBED }),
    )
    .await;
    assert_eq!(
        (code, body),
        (
            400,
            json!({ "error": "chatModelId must be a chat model", "code": 400 })
        )
    );

    // 未知 mcp server → 400
    let (code, body) = post_json(
        &app,
        &format!("/api/conversations/{CONV}/config"),
        json!({ "mcpServerIds": [ZERO_UUID] }),
    )
    .await;
    assert_eq!(
        (code, body),
        (
            400,
            json!({ "error": "mcpServerIds contains unknown server id", "code": 400 })
        )
    );

    // 非法 uuid 的参数名
    let (code, body) = post_json(
        &app,
        &format!("/api/conversations/{CONV}/config"),
        json!({ "chatModelId": "nope" }),
    )
    .await;
    assert_eq!(
        (code, body),
        (400, json!({ "error": "Invalid chatModelId", "code": 400 }))
    );

    // 非法枚举值 → kotlinx 也是 500 转换失败
    let (code, body) = post_json(
        &app,
        &format!("/api/conversations/{CONV}/config"),
        json!({ "reasoningLevel": "ultra" }),
    )
    .await;
    assert_eq!(
        (code, body["error"].clone()),
        (
            500,
            json!("Failed to convert request body to class me.rerere.rikkahub.web.dto.UpdateConversationConfigRequest")
        )
    );
}

#[tokio::test]
async fn config_model_change_recomputes_builtin_search() {
    let (app, state) = setup().await;
    seed_conversation(&state, CONV);
    post_json(
        &app,
        &format!("/api/conversations/{CONV}/messages"),
        json!({ "parts": [{ "type": "text", "text": "hello" }] }),
    )
    .await;
    wait_generating_done(&app, CONV).await;

    let (code, body) = post_json(
        &app,
        &format!("/api/conversations/{CONV}/config"),
        json!({ "chatModelId": MODEL_CHAT_SEARCH }),
    )
    .await;
    assert_eq!(code, 200);
    // 换模型 → builtInSearch 跟随新模型能力重算；chatModelId 落在会话 config 快照
    assert_eq!(body["config"]["chatModelId"], json!(MODEL_CHAT_SEARCH));
    assert_eq!(body["config"]["builtInSearch"], json!(true));
    assert_eq!(body["isGenerating"], json!(false));
}

#[tokio::test]
async fn injections_roundtrip_and_validation() {
    let (app, state) = setup().await;
    seed_conversation(&state, CONV);

    let (code, body) = post_json(
        &app,
        &format!("/api/conversations/{CONV}/injections"),
        json!({ "modeInjectionIds": [INJECTION], "lorebookIds": [LOREBOOK] }),
    )
    .await;
    assert_eq!(code, 200);
    assert_eq!(body["modeInjectionIds"], json!([INJECTION]));
    assert_eq!(body["lorebookIds"], json!([LOREBOOK]));

    let (code, body) = post_json(
        &app,
        &format!("/api/conversations/{CONV}/injections"),
        json!({ "modeInjectionIds": [ZERO_UUID], "lorebookIds": [] }),
    )
    .await;
    assert_eq!(
        (code, body),
        (
            400,
            json!({ "error": "modeInjectionIds contains unknown injection id", "code": 400 })
        )
    );

    let (code, body) = post_json(
        &app,
        &format!("/api/conversations/{CONV}/injections"),
        json!({ "modeInjectionIds": [], "lorebookIds": [ZERO_UUID] }),
    )
    .await;
    assert_eq!(
        (code, body),
        (
            400,
            json!({ "error": "lorebookIds contains unknown lorebook id", "code": 400 })
        )
    );
}

// ---------------------------------------------------------------------------
// move / folder
// ---------------------------------------------------------------------------

#[tokio::test]
async fn move_and_folder_validation() {
    let (app, state) = setup().await;
    seed_conversation(&state, CONV);

    let (code, body) = post_json(
        &app,
        &format!("/api/conversations/{CONV}/move"),
        json!({ "assistantId": ZERO_UUID }),
    )
    .await;
    assert_eq!(
        (code, body),
        (400, json!({ "error": "Assistant not found", "code": 400 }))
    );

    let (code, body) = post_json(
        &app,
        &format!("/api/conversations/{CONV}/move"),
        json!({ "assistantId": OTHER_ASSISTANT }),
    )
    .await;
    assert_eq!((code, body), (200, json!({ "status": "updated" })));

    // 文件夹不存在 → 404 Folder not found
    let (code, body) = post_json(
        &app,
        &format!("/api/conversations/{CONV}/folder"),
        json!({ "folderId": ZERO_UUID }),
    )
    .await;
    assert_eq!(
        (code, body),
        (404, json!({ "error": "Folder not found", "code": 404 }))
    );

    // 建文件夹（新助手名下）后移入成功
    let folder_id = "88888888-0000-0000-0000-000000000008";
    state
        .db
        .insert_folder(&FolderRow {
            id: folder_id.into(),
            assistant_id: OTHER_ASSISTANT.into(),
            name: "f".into(),
            sort_index: 0,
            created_at: 1,
        })
        .unwrap();
    let (code, body) = post_json(
        &app,
        &format!("/api/conversations/{CONV}/folder"),
        json!({ "folderId": folder_id }),
    )
    .await;
    assert_eq!((code, body), (200, json!({ "status": "updated" })));
    let (_, detail) = get_json(&app, &format!("/api/conversations/{CONV}")).await;
    assert_eq!(detail["folderId"], json!(folder_id));

    // 空串 → 移出文件夹
    let (code, _) = post_json(
        &app,
        &format!("/api/conversations/{CONV}/folder"),
        json!({ "folderId": "" }),
    )
    .await;
    assert_eq!(code, 200);
    let (_, detail) = get_json(&app, &format!("/api/conversations/{CONV}")).await;
    assert_eq!(detail["folderId"], json!(null));
}

// ---------------------------------------------------------------------------
// 消息动作
// ---------------------------------------------------------------------------

#[tokio::test]
async fn send_message_creates_pair() {
    let (app, _) = setup().await;
    let (code, body) = post_json(
        &app,
        &format!("/api/conversations/{CONV}/messages"),
        json!({ "parts": [{ "type": "text", "text": "hello" }] }),
    )
    .await;
    assert_eq!((code, body), (202, json!({ "status": "accepted" })));
    wait_generating_done(&app, CONV).await;

    let (_, detail) = get_json(&app, &format!("/api/conversations/{CONV}")).await;
    let nodes = detail["messages"].as_array().unwrap();
    assert_eq!(nodes.len(), 2);
    assert_eq!(
        nodes[0]["messages"][0]["role"],
        json!("USER"),
        "DTO 层 role 大写"
    );
    assert_eq!(nodes[1]["messages"][0]["role"], json!("ASSISTANT"));
    assert_eq!(
        nodes[1]["messages"][0]["parts"][0]["text"],
        json!("echo: hello")
    );
    assert_eq!(nodes[0]["selectIndex"], json!(0));
    assert_eq!(detail["isGenerating"], json!(false));
    // 新会话带 config 快照（initializeConversation 生成）
    assert_eq!(detail["config"].is_object(), true);
}

#[tokio::test]
async fn send_bad_body_500() {
    let (app, _) = setup().await;
    let (code, body) = post_raw(
        &app,
        &format!("/api/conversations/{CONV}/messages"),
        Bytes::from("not json"),
    )
    .await;
    assert_eq!(
        (code, body),
        (
            500,
            json!({
                "error": "Failed to convert request body to class me.rerere.rikkahub.web.dto.SendMessageRequest",
                "code": 500
            })
        ),
        "ktor receive 失败 = 500 包络（M3 探针钉死），FQN 换成本 DTO"
    );
}

#[tokio::test]
async fn regenerate_fork_select_delete_message() {
    let (app, _) = setup().await;
    post_json(
        &app,
        &format!("/api/conversations/{CONV}/messages"),
        json!({ "parts": [{ "type": "text", "text": "hello" }] }),
    )
    .await;
    wait_generating_done(&app, CONV).await;
    let (_, detail) = get_json(&app, &format!("/api/conversations/{CONV}")).await;
    let user_msg = detail["messages"][0]["messages"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let user_node = detail["messages"][0]["id"].as_str().unwrap().to_string();

    // selectIndex 越界
    let (code, body) = post_json(
        &app,
        &format!("/api/conversations/{CONV}/nodes/{user_node}/select"),
        json!({ "selectIndex": 5 }),
    )
    .await;
    assert_eq!(
        (code, body),
        (400, json!({ "error": "Invalid selectIndex", "code": 400 }))
    );

    // 不存在的消息 → 404 Message not found
    let (code, body) = post_json(
        &app,
        &format!("/api/conversations/{CONV}/regenerate"),
        json!({ "messageId": ZERO_UUID }),
    )
    .await;
    assert_eq!(
        (code, body),
        (404, json!({ "error": "Message not found", "code": 404 }))
    );

    // fork → 201 {conversationId}
    let (code, body) = post_json(
        &app,
        &format!("/api/conversations/{CONV}/fork"),
        json!({ "messageId": user_msg }),
    )
    .await;
    assert_eq!(code, 201);
    assert!(body["conversationId"].is_string(), "fork 响应 {body}");

    // delete message 成功
    assert_eq!(
        delete_res(
            &app,
            format!("/api/conversations/{CONV}/messages/{user_msg}")
        )
        .await,
        200
    );

    let (code, _) = post_json(
        &app,
        &format!("/api/conversations/{CONV}/regenerate"),
        json!({ "messageId": user_msg }),
    )
    .await;
    assert_eq!(code, 404, "删掉的节点再 regenerate 必须 404");
}

#[tokio::test]
async fn stop_and_tool_approval_ok() {
    let (app, state) = setup().await;
    seed_conversation(&state, CONV);
    let (code, body) = post_json(&app, &format!("/api/conversations/{CONV}/stop"), json!({})).await;
    assert_eq!((code, body), (200, json!({ "status": "stopped" })));

    let (code, body) = post_json(
        &app,
        &format!("/api/conversations/{CONV}/tool-approval"),
        json!({ "toolCallId": "tc-1", "approved": true }),
    )
    .await;
    assert_eq!(
        (code, body),
        (202, json!({ "status": "accepted" })),
        "reason/answer 有默认值"
    );
}

#[tokio::test]
async fn search_endpoints() {
    let (app, _) = setup().await;
    post_json(
        &app,
        &format!("/api/conversations/{CONV}/messages"),
        json!({ "parts": [{ "type": "text", "text": "hello searchable world" }] }),
    )
    .await;
    wait_generating_done(&app, CONV).await;

    let (code, body) = get_json(&app, "/api/conversations/search?query=%20%20").await;
    assert_eq!((code, body), (200, json!([])), "空白 query 恒空数组");

    let (code, body) = get_json(&app, "/api/conversations/search?query=searchable").await;
    assert_eq!(code, 200);
    let hits = body.as_array().unwrap();
    assert!(!hits.is_empty(), "FTS 命中: {body}");
    let (_, text) = get_raw(&app, "/api/conversations/search?query=searchable").await;
    let keys = first_object_keys(&text);
    assert_eq!(
        keys,
        [
            "nodeId",
            "messageId",
            "conversationId",
            "title",
            "updateAt",
            "snippet"
        ]
    );
    assert_eq!(hits[0]["conversationId"], json!(CONV));
}

// ---------------------------------------------------------------------------
// SSE /stream
// ---------------------------------------------------------------------------

/// 起一条 /stream，后台持续把 chunk 塞进 channel；返回接收端
fn spawn_stream_reader(app: &Router, path: &str) -> tokio::sync::mpsc::Receiver<Vec<u8>> {
    let app = app.clone();
    let path = path.to_string();
    let (tx, rx) = tokio::sync::mpsc::channel::<Vec<u8>>(64);
    tokio::spawn(async move {
        let res = app
            .oneshot(Request::get(path).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(res.status().as_u16(), 200);
        assert_eq!(
            res.headers()["content-type"],
            "text/event-stream; charset=utf-8"
        );
        let mut stream = res.into_body();
        while let Some(Ok(frame)) = stream.frame().await {
            if let Some(chunk) = frame.data_ref() {
                if tx.send(chunk.to_vec()).await.is_err() {
                    break;
                }
            }
        }
    });
    rx
}

/// 读到超时为止的全部字节
async fn drain(rx: &mut tokio::sync::mpsc::Receiver<Vec<u8>>, dur: Duration) -> String {
    let mut buf: Vec<u8> = Vec::new();
    let deadline = tokio::time::Instant::now() + dur;
    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            break;
        }
        match tokio::time::timeout(remaining, rx.recv()).await {
            Ok(Some(chunk)) => buf.extend_from_slice(&chunk),
            _ => break,
        }
    }
    String::from_utf8(buf).unwrap()
}

#[tokio::test]
async fn stream_bad_uuid_is_empty_200() {
    let (app, _) = setup().await;
    let mut rx = spawn_stream_reader(&app, "/api/conversations/not-a-uuid/stream");
    let text = drain(&mut rx, Duration::from_millis(300)).await;
    assert!(text.is_empty(), "坏 uuid → 200 空流，实际收到 {text:?}");
}

#[tokio::test]
async fn stream_first_frame_snapshot_and_heartbeat() {
    let (app, state) = setup().await;
    seed_conversation(&state, CONV);
    let mut rx = spawn_stream_reader(&app, &format!("/api/conversations/{CONV}/stream"));
    // 心跳 1s：读 1.3s 至少一帧 snapshot + 一帧心跳注释
    let text = drain(&mut rx, Duration::from_millis(1300)).await;
    assert!(
        text.starts_with(": heartbeat\r\n\r\n"),
        "连接即发首拍心跳注释（Ktor 实录字节序）：{text}"
    );
    let snap_pos = text
        .find("event: snapshot\r\ndata: ")
        .unwrap_or_else(|| panic!("第二帧必须 snapshot：{text}"));
    let frame_end = text[snap_pos..].find("\r\n\r\n").unwrap();
    let data_line = &text[snap_pos + "event: snapshot\r\ndata: ".len()..snap_pos + frame_end];
    let event: Value = serde_json::from_str(data_line).unwrap();
    assert_eq!(event["type"], json!("snapshot"));
    assert_eq!(event["seq"], json!(1), "seq 从 1 起");
    assert!(event["serverTime"].is_number());
    assert_eq!(event["conversation"]["id"], json!(CONV));
    assert!(
        text.contains(": heartbeat\r\n\r\n"),
        "1s 心跳注释必须出现：{text}"
    );
}

#[tokio::test]
async fn stream_node_update_on_generation() {
    let (app, state) = setup().await;
    seed_conversation(&state, CONV);
    let mut rx = spawn_stream_reader(&app, &format!("/api/conversations/{CONV}/stream"));
    // 先等首帧 snapshot（pump 挂上流），再起生成，避免 current-thread runtime 上的竞态
    let mut text = String::new();
    while !text.contains("event: snapshot\r\n") {
        match tokio::time::timeout(Duration::from_secs(2), rx.recv()).await {
            Ok(Some(chunk)) => text.push_str(&String::from_utf8_lossy(&chunk)),
            _ => panic!("首帧 snapshot 未到"),
        }
    }
    // 触发生成
    post_json(
        &app,
        &format!("/api/conversations/{CONV}/messages"),
        json!({ "parts": [{ "type": "text", "text": "hello" }] }),
    )
    .await;
    text.push_str(&drain(&mut rx, Duration::from_secs(2)).await);
    // 首帧 snapshot（空会话）→ 后续帧：用户节点出现时整棵树 snapshot 或逐节点 node_update
    let mut seqs = vec![];
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("data: ") {
            let v: Value = serde_json::from_str(rest).unwrap();
            if v["seq"].is_number() {
                seqs.push((
                    v["type"].as_str().unwrap().to_string(),
                    v["seq"].as_i64().unwrap(),
                ));
            }
        }
    }
    assert!(seqs.len() >= 2, "至少两帧状态：{seqs:?}\n原文：{text}");
    assert_eq!(seqs[0], ("snapshot".into(), 1));
    // seq 必须严格递增 1 步（error 不占 seq，这里无 error）
    for w in seqs.windows(2) {
        assert_eq!(w[1].1, w[0].1 + 1, "seq 连续：{seqs:?}");
    }
    // 生成结束后最终会话有两个节点
    wait_generating_done(&app, CONV).await;
    let (_, detail) = get_json(&app, &format!("/api/conversations/{CONV}")).await;
    assert_eq!(detail["messages"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn stream_error_event_for_failed_generation() {
    let (app, state, chat) = setup_with_provider(ProviderKind::Fail).await;
    seed_conversation(&state, CONV);
    let mut rx = spawn_stream_reader(&app, &format!("/api/conversations/{CONV}/stream"));
    // 等首帧 snapshot（knownErrorIds 已 seed），再触发失败生成
    let mut text = String::new();
    while !text.contains("event: snapshot\r\n") {
        match tokio::time::timeout(Duration::from_secs(2), rx.recv()).await {
            Ok(Some(chunk)) => text.push_str(&String::from_utf8_lossy(&chunk)),
            _ => panic!("首帧 snapshot 未到"),
        }
    }
    chat.send_message(CONV, vec![UIMessagePart::text("boom")], true);
    for _ in 0..100 {
        match tokio::time::timeout(Duration::from_secs(2), rx.recv()).await {
            Ok(Some(chunk)) => {
                text.push_str(&String::from_utf8_lossy(&chunk));
                if text.contains("event: error\r\n") {
                    break;
                }
            }
            _ => break,
        }
    }
    let error_pos = text
        .find("event: error\r\n")
        .unwrap_or_else(|| panic!("必须收到 error 帧：{text}"));
    let data_start = error_pos + "event: error\r\ndata: ".len();
    let frame_end = text[data_start..].find("\r\n\r\n").unwrap();
    let event: Value = serde_json::from_str(&text[data_start..data_start + frame_end]).unwrap();
    assert_eq!(event["type"], json!("error"));
    // 精确文案待 Kotlin fixture 对拍钉死，先断含底层消息
    assert!(
        event["message"]
            .as_str()
            .unwrap()
            .contains("upstream 400 bad request"),
        "{event}"
    );
}

#[tokio::test]
async fn fixture_dir_exists() {
    assert!(fixture_dir().join("legacy.db").exists());
}
