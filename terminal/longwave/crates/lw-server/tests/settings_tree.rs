//! M3 端点对拍测试。初始树 = legacy pb 迁移结果（M2.5 已证与真机快照语义恒等），
//! 所有断言的错误文案/状态码来自 2026-11-30 Kotlin 现网探针实录。

use axum::body::{Body, Bytes};
use axum::http::Request;
use axum::Router;
use lw_core::{Db, SettingsStore};
use lw_server::{api, AppState};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tower::ServiceExt;

const DEFAULT_ASSISTANT: &str = "0950e2dc-9bd5-4801-afa3-aa887aa36b4e";
const OTHER_ASSISTANT: &str = "3d47790c-c415-4b90-9388-751128adb0a0";
const DEFAULT_OPENAI: &str = "1eeea727-9ee5-4cae-93e6-6fb01a4d051e";
const DANGLING_MODEL: &str = "b7055fb4-39f9-4042-a88a-0d80ed76cf08";

fn fixture_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/kotlin")
}

async fn setup() -> (Router, Arc<AppState>) {
    let dir = std::env::temp_dir().join(format!("lw-m3-test-{}", uuid::Uuid::new_v4()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let pb = std::fs::read(fixture_dir().join("legacy_settings.pb")).unwrap();
    let seed = lw_core::import::migrate_legacy_settings(&pb).unwrap();
    let store = SettingsStore::open(&dir.join("settings.json"), seed)
        .await
        .unwrap();
    let db = Db::open(&dir.join("longwave.sqlite")).unwrap();
    let state = Arc::new(AppState {
        settings: store,
        db,
    });
    (
        axum::Router::new().nest("/api", api::api_routes().with_state(Arc::clone(&state))),
        state,
    )
}

async fn post_raw(app: &Router, path: &str, body: Bytes) -> (u16, Value) {
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(path)
                .header("content-type", "application/json")
                .body(Body::from(body))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = res.status().as_u16();
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn post_json(app: &Router, path: &str, body: Value) -> (u16, Value) {
    post_raw(app, path, Bytes::from(serde_json::to_vec(&body).unwrap())).await
}

#[tokio::test]
async fn select_assistant_ok_body_error_and_uuid_guard() {
    let (app, state) = setup().await;
    // 正常切换
    let (code, body) = post_json(
        &app,
        "/api/settings/assistant",
        json!({"assistantId": OTHER_ASSISTANT}),
    )
    .await;
    assert_eq!((code, body), (200, json!({"status": "ok"})));
    assert_eq!(
        state.settings.snapshot()["assistantId"],
        json!(OTHER_ASSISTANT)
    );

    // 语法错 → 500 转换失败包络（ktor 兜底行为，实测）
    let (code, body) = post_raw(
        &app,
        "/api/settings/assistant",
        Bytes::from_static(b"not json"),
    )
    .await;
    assert_eq!(code, 500);
    assert_eq!(
        body,
        json!({"error": "Failed to convert request body to class me.rerere.rikkahub.web.dto.UpdateAssistantRequest", "code": 500})
    );

    // 字段类型错 → 同款 500
    let (code, body) =
        post_json(&app, "/api/settings/assistant", json!({"assistantId": 123})).await;
    assert_eq!(code, 500);
    assert_eq!(
        body["error"],
        "Failed to convert request body to class me.rerere.rikkahub.web.dto.UpdateAssistantRequest"
    );

    // 非法 uuid → 400 Invalid {name}（RouteUtils.kt）
    let (code, body) = post_json(
        &app,
        "/api/settings/assistant",
        json!({"assistantId": "xx"}),
    )
    .await;
    assert_eq!(
        (code, body),
        (400, json!({"error": "Invalid assistantId", "code": 400}))
    );

    // 选了不存在的助手 → 写后被规整回退到列表第一个（真机同款）
    let (code, _) = post_json(
        &app,
        "/api/settings/assistant",
        json!({"assistantId": "11111111-1111-1111-1111-111111111111"}),
    )
    .await;
    assert_eq!(code, 200);
    assert_eq!(
        state.settings.snapshot()["assistantId"],
        json!(DEFAULT_ASSISTANT)
    );
}

#[tokio::test]
async fn assistant_model_not_found_chain() {
    let (app, _) = setup().await;
    let (code, body) = post_json(
        &app,
        "/api/settings/assistant/model",
        json!({"assistantId": "11111111-1111-1111-1111-111111111111", "modelId": "22222222-2222-2222-2222-222222222222"}),
    )
    .await;
    assert_eq!(
        (code, body),
        (404, json!({"error": "Assistant not found", "code": 404}))
    );
}

#[tokio::test]
async fn dangling_model_ids_are_404() {
    let (app, _) = setup().await;
    // 真机数据里 chatModelId 悬空（providers 无模型），选它必须报 Model not found
    for path in ["/api/settings/model/chat", "/api/settings/model/fast"] {
        let (code, body) = post_json(&app, path, json!({"modelId": DANGLING_MODEL})).await;
        assert_eq!(
            (code, body),
            (404, json!({"error": "Model not found", "code": 404})),
            "{path}"
        );
    }
    let (code, body) = post_json(
        &app,
        "/api/settings/model/built-in-tool",
        json!({"modelId": DANGLING_MODEL, "tool": "search", "enabled": true}),
    )
    .await;
    assert_eq!(
        (code, body),
        (404, json!({"error": "Model not found", "code": 404}))
    );
    // 工具别名解析先于模型查找（SettingsRoutes.kt:214 在 update 外）
    let (code, body) = post_json(
        &app,
        "/api/settings/model/built-in-tool",
        json!({"modelId": "22222222-2222-2222-2222-222222222222", "tool": "no_such_tool", "enabled": true}),
    )
    .await;
    assert_eq!(
        (code, body),
        (
            400,
            json!({"error": "Unsupported built-in tool", "code": 400})
        )
    );
}

#[tokio::test]
async fn provider_errors_and_builtin_readd() {
    let (app, state) = setup().await;
    let (code, body) = post_json(
        &app,
        "/api/settings/provider/toggle",
        json!({"providerId": "11111111-1111-1111-1111-111111111111", "enabled": true}),
    )
    .await;
    assert_eq!(
        (code, body),
        (404, json!({"error": "Provider not found", "code": 404}))
    );

    // 判别器缺失 → 400 kotlinx 文案（实测）
    let (code, body) = post_json(&app, "/api/settings/provider", json!({"name": "x"})).await;
    assert_eq!(code, 400);
    assert!(
        body["error"]
            .as_str()
            .unwrap()
            .starts_with("Invalid provider JSON: Class discriminator was missing"),
        "{body}"
    );

    // name 空白 → 400
    let (code, body) = post_json(
        &app,
        "/api/settings/provider",
        json!({"type": "openai", "id": "55555555-5555-5555-5555-555555555555", "name": "  "}),
    )
    .await;
    assert_eq!(
        (code, body),
        (
            400,
            json!({"error": "provider name is required", "code": 400})
        )
    );

    // 新建 → 存在 → 改 → 删（非内置 provider 删除是真删）
    let (code, _) = post_json(
        &app,
        "/api/settings/provider",
        json!({"type": "openai", "id": "55555555-5555-5555-5555-555555555555", "name": "probe", "apiKey": "", "baseUrl": "https://example.com/v1"}),
    )
    .await;
    assert_eq!(code, 200);
    let snap = state.settings.snapshot();
    assert!(snap["providers"]
        .as_array()
        .unwrap()
        .iter()
        .any(|p| p["name"] == "probe"));
    // 大写 uuid 规范化落树
    let (code, _) = post_json(
        &app,
        "/api/settings/provider/toggle",
        json!({"providerId": "55555555-5555-5555-5555-555555555555".to_uppercase(), "enabled": false}),
    )
    .await;
    assert_eq!(code, 200);
    let snap = state.settings.snapshot();
    let probe = snap["providers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"] == "probe")
        .unwrap();
    assert_eq!(probe["enabled"], json!(false));
    let (code, _) = post_json(
        &app,
        "/api/settings/provider/delete",
        json!({"providerId": "55555555-5555-5555-5555-555555555555"}),
    )
    .await;
    assert_eq!(code, 200);
    let snap = state.settings.snapshot();
    assert!(!snap["providers"]
        .as_array()
        .unwrap()
        .iter()
        .any(|p| p["name"] == "probe"));

    // 真机实测：删除内置 provider 返回 ok，但规整按 code 默认补回列表末尾
    let (code, _) = post_json(
        &app,
        "/api/settings/provider/delete",
        json!({"providerId": DEFAULT_OPENAI}),
    )
    .await;
    assert_eq!(code, 200);
    let providers = state.settings.snapshot()["providers"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(providers.len(), 21);
    assert_eq!(providers.last().unwrap()["id"], json!(DEFAULT_OPENAI));
}

#[tokio::test]
async fn reference_validation_errors() {
    let (app, _) = setup().await;
    let cases: Vec<(&str, Value, &str)> = vec![
        (
            "/api/settings/assistant/mcp",
            json!({"assistantId": DEFAULT_ASSISTANT, "mcpServerIds": ["11111111-1111-1111-1111-111111111111"]}),
            "mcpServerIds contains unknown server id",
        ),
        (
            "/api/settings/assistant/injections",
            json!({"assistantId": DEFAULT_ASSISTANT, "modeInjectionIds": ["11111111-1111-1111-1111-111111111111"], "lorebookIds": [], "quickMessageIds": []}),
            "modeInjectionIds contains unknown injection id",
        ),
        (
            "/api/settings/assistant/injections",
            json!({"assistantId": DEFAULT_ASSISTANT, "modeInjectionIds": [], "lorebookIds": ["11111111-1111-1111-1111-111111111111"], "quickMessageIds": []}),
            "lorebookIds contains unknown lorebook id",
        ),
        (
            "/api/settings/assistant/injections",
            json!({"assistantId": DEFAULT_ASSISTANT, "modeInjectionIds": [], "lorebookIds": [], "quickMessageIds": ["11111111-1111-1111-1111-111111111111"]}),
            "quickMessageIds contains unknown quick message id",
        ),
    ];
    for (path, body, msg) in cases {
        let (code, resp) = post_json(&app, path, body).await;
        assert_eq!(
            (code, resp),
            (400, json!({"error": msg, "code": 400})),
            "{path}"
        );
    }

    // 助手不存在的 404 优先
    let (code, body) = post_json(
        &app,
        "/api/settings/assistant/mcp",
        json!({"assistantId": "11111111-1111-1111-1111-111111111111", "mcpServerIds": []}),
    )
    .await;
    assert_eq!(
        (code, body),
        (404, json!({"error": "Assistant not found", "code": 404}))
    );

    // toUuid 的参数名单数（favorite-models 探针实测 "Invalid modelId"）
    let (code, body) = post_json(
        &app,
        "/api/settings/favorite-models",
        json!({"modelIds": ["xx"]}),
    )
    .await;
    assert_eq!(
        (code, body),
        (400, json!({"error": "Invalid modelId", "code": 400}))
    );
    // 合法 uuid 但无模型存在 → 写后被规整清空（favoriteModels 过滤）
    let (code, _) = post_json(
        &app,
        "/api/settings/favorite-models",
        json!({"modelIds": [DANGLING_MODEL]}),
    )
    .await;
    assert_eq!(code, 200);
}

#[tokio::test]
async fn search_and_thinking_budget_write_through() {
    let (app, state) = setup().await;
    // searchServices 现网只有 1 项
    let (code, body) = post_json(&app, "/api/settings/search/service", json!({"index": 999})).await;
    assert_eq!(
        (code, body),
        (
            400,
            json!({"error": "search service index out of range", "code": 400})
        )
    );
    let (code, _) = post_json(&app, "/api/settings/search/service", json!({"index": 0})).await;
    assert_eq!(code, 200);

    let (code, _) = post_json(
        &app,
        "/api/settings/search/enabled",
        json!({"assistantId": DEFAULT_ASSISTANT, "enabled": true}),
    )
    .await;
    assert_eq!(code, 200);
    let snap = state.settings.snapshot();
    let a0 = snap["assistants"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["id"] == DEFAULT_ASSISTANT)
        .unwrap();
    assert_eq!(a0["enableWebSearch"], json!(true));

    let (code, _) = post_json(
        &app,
        "/api/settings/assistant/thinking-budget",
        json!({"assistantId": OTHER_ASSISTANT, "reasoningLevel": "low"}),
    )
    .await;
    assert_eq!(code, 200);
    let snap = state.settings.snapshot();
    let a1 = snap["assistants"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["id"] == OTHER_ASSISTANT)
        .unwrap();
    assert_eq!(a1["reasoningLevel"], json!("low"));

    // 非法推理等级 → DTO 反序列化失败 → 500（ktor typed receive 实测）
    let (code, body) = post_json(
        &app,
        "/api/settings/assistant/thinking-budget",
        json!({"assistantId": DEFAULT_ASSISTANT, "reasoningLevel": "BOGUS"}),
    )
    .await;
    assert_eq!(code, 500);
    assert_eq!(
        body["error"],
        "Failed to convert request body to class me.rerere.rikkahub.web.dto.UpdateAssistantReasoningLevelRequest"
    );
}

#[tokio::test]
async fn assistant_delete_guard_and_fallback() {
    let (app, state) = setup().await;
    // 当前助手是 09，删它 → 200 + assistantId 回退到 3d（真机同款）
    let (code, _) = post_json(
        &app,
        "/api/settings/assistant/delete",
        json!({"assistantId": DEFAULT_ASSISTANT}),
    )
    .await;
    assert_eq!(code, 200);
    let snap = state.settings.snapshot();
    assert_eq!(snap["assistants"].as_array().unwrap().len(), 1);
    assert_eq!(snap["assistantId"], json!(OTHER_ASSISTANT));

    // 最后一个不许删
    let (code, body) = post_json(
        &app,
        "/api/settings/assistant/delete",
        json!({"assistantId": OTHER_ASSISTANT}),
    )
    .await;
    assert_eq!(
        (code, body),
        (
            400,
            json!({"error": "Cannot delete the last assistant", "code": 400})
        )
    );

    // 不存在的助手 → 404（优先级在"最后一个"检查之前，Kotlin 顺序）
    let (code, body) = post_json(
        &app,
        "/api/settings/assistant/delete",
        json!({"assistantId": "11111111-1111-1111-1111-111111111111"}),
    )
    .await;
    assert_eq!(
        (code, body),
        (404, json!({"error": "Assistant not found", "code": 404}))
    );
}

#[tokio::test]
async fn assistant_save_upsert_and_bad_body() {
    let (app, state) = setup().await;
    // receive<JsonObject> 在 runCatching 内 → 坏 body 报 400 而非 500（实测钉死）
    let (code, body) = post_raw(
        &app,
        "/api/settings/assistant/save",
        Bytes::from_static(b"not json"),
    )
    .await;
    assert_eq!(
        (code, &body),
        (
            400,
            &json!({"error": "Invalid assistant JSON: Failed to convert request body to class kotlinx.serialization.json.JsonObject", "code": 400})
        )
    );

    let (code, body) = post_json(
        &app,
        "/api/settings/assistant/save",
        json!({"id": "xx", "name": "t"}),
    )
    .await;
    assert_eq!(code, 400);
    assert!(
        body["error"]
            .as_str()
            .unwrap()
            .starts_with("Invalid assistant JSON:"),
        "{body}"
    );

    // 新建 + upsert 替换
    let new_id = "66666666-6666-6666-6666-666666666666";
    let (code, _) = post_json(
        &app,
        "/api/settings/assistant/save",
        json!({"id": new_id, "name": "first"}),
    )
    .await;
    assert_eq!(code, 200);
    let (code, _) = post_json(
        &app,
        "/api/settings/assistant/save",
        json!({"id": new_id.to_uppercase(), "name": "second"}),
    )
    .await;
    assert_eq!(code, 200);
    let snap = state.settings.snapshot();
    let assistants = snap["assistants"].as_array().unwrap();
    assert_eq!(assistants.len(), 3);
    let saved = assistants.iter().find(|a| a["id"] == new_id).unwrap();
    assert_eq!(
        saved["name"],
        json!("second"),
        "大写 id upsert 应命中同一条"
    );
    // 不存在的引用 id 保存助手时不校验（Kotlin 不校验引用），保存后被规整洗掉
    let (code, _) = post_json(
        &app,
        "/api/settings/assistant/save",
        json!({"id": new_id, "name": "second", "mcpServers": ["99999999-9999-9999-9999-999999999999"]}),
    )
    .await;
    assert_eq!(code, 200);
    let snap = state.settings.snapshot();
    let saved = snap["assistants"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["id"] == new_id)
        .unwrap();
    assert_eq!(saved["mcpServers"], json!([]), "无效引用应被规整洗掉");
}

#[tokio::test]
async fn patch_clamped_by_normalization() {
    let (app, state) = setup().await;
    // Kotlin patch 也走 update{} 全链路 → 越界下标被规整收回（searchServices 只有 1 项 → 0）
    let (code, _) = post_json(
        &app,
        "/api/settings/patch",
        json!({"searchServiceSelected": 9}),
    )
    .await;
    assert_eq!(code, 200);
    assert_eq!(state.settings.snapshot()["searchServiceSelected"], json!(0));

    let (code, body) = post_json(&app, "/api/settings/patch", json!({"providers": []})).await;
    assert_eq!(
        (code, body),
        (
            400,
            json!({"error": "Cannot patch reserved keys: providers", "code": 400})
        )
    );
}

#[tokio::test]
async fn unknown_api_paths_get_kotlin_envelope() {
    let (app, _) = setup().await;
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/settings/nonexistent")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status().as_u16(), 404);
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&bytes).unwrap(),
        json!({"error": "Not Found", "code": 404})
    );

    // 方法不匹配：Ktor 路由按方法注册，GET 打 POST-only 端点也是 404 而非 405
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/settings/provider/delete")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status().as_u16(), 404);
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&bytes).unwrap(),
        json!({"error": "Not Found", "code": 404})
    );
}
