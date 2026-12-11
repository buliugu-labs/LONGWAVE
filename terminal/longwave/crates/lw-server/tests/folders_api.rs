//! folders CRUD 三端点集成测试（N1 补全：create/rename/delete）。
//! 覆盖：create 返回 FolderDto 形状 + sortIndex 递增、rename 生效、
//! delete 后夹内会话回未归档（folder_id=NULL）、404/400 包络。

use std::path::PathBuf;
use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use lw_core::db::{ConversationFull, ConversationRow, Db};
use lw_core::SettingsStore;
use lw_server::api::api_routes;
use lw_server::AppState;
use serde_json::{json, Value};
use tower::ServiceExt;

const DEFAULT_ASSISTANT: &str = "0950e2dc-9bd5-4801-afa3-aa887aa36b4e";

struct Env {
    router: axum::Router,
    app: Arc<AppState>,
    _dir: PathBuf,
}

async fn setup() -> Env {
    let dir = std::env::temp_dir().join(format!("lw-folders-api-{}", uuid::Uuid::new_v4()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let settings = SettingsStore::open(&dir.join("settings.json"), json!({}))
        .await
        .unwrap();
    let db = Db::open(&dir.join("longwave.sqlite")).unwrap();
    let app = Arc::new(AppState {
        settings: settings.clone(),
        db: db.clone(),
    });
    let router = axum::Router::new().nest("/api", api_routes().with_state(app.clone()));
    Env {
        router,
        app,
        _dir: dir,
    }
}

async fn read_json(resp: axum::response::Response) -> (StatusCode, Value) {
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, value)
}

async fn call(env: &Env, method: &str, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
    let builder = Request::builder().method(method).uri(uri);
    let req = if let Some(b) = body {
        builder
            .header("content-type", "application/json")
            .body(Body::from(serde_json::to_vec(&b).unwrap()))
            .unwrap()
    } else {
        builder.body(Body::empty()).unwrap()
    };
    read_json(env.router.clone().oneshot(req).await.unwrap()).await
}

#[tokio::test]
async fn folder_crud_full_cycle() {
    let env = setup().await;

    // create #1 → FolderDto 形状 + sortIndex=0
    let (status, created) = call(
        &env,
        "POST",
        "/api/folders",
        Some(json!({ "name": "工作" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(created["name"], "工作");
    assert_eq!(created["assistantId"], DEFAULT_ASSISTANT);
    assert_eq!(created["sortIndex"], 0);
    assert!(created["createAt"].as_i64().unwrap() > 0);
    let folder_id = created["id"].as_str().unwrap().to_string();
    assert!(uuid::Uuid::parse_str(&folder_id).is_ok());

    // create #2 → sortIndex=1（追加末尾）
    let (status, created2) = call(
        &env,
        "POST",
        "/api/folders",
        Some(json!({ "name": "生活" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(created2["sortIndex"], 1);
    let folder2_id = created2["id"].as_str().unwrap().to_string();

    // list → 两个，按 sortIndex 序
    let (status, list) = call(&env, "GET", "/api/folders", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list.as_array().unwrap().len(), 2);
    assert_eq!(list[0]["name"], "工作");
    assert_eq!(list[1]["name"], "生活");

    // 夹内会话：folder_id 指向 folder #1
    let conv_id = uuid::Uuid::new_v4().to_string();
    env.app.db.insert_conversation(&ConversationFull {
        base: ConversationRow {
            id: conv_id.clone(),
            assistant_id: DEFAULT_ASSISTANT.to_string(),
            title: "夹内会话".to_string(),
            is_pinned: false,
            folder_id: Some(folder_id.clone()),
            created_at: 1,
            updated_at: 1,
        },
        config: "{}".to_string(),
    }).unwrap();

    // rename #1 → status 形状 + list 生效
    let (status, renamed) = call(
        &env,
        "POST",
        &format!("/api/folders/{folder_id}/rename"),
        Some(json!({ "name": "工作 rename" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(renamed["status"], "updated");
    let (_, list) = call(&env, "GET", "/api/folders", None).await;
    assert_eq!(list[0]["name"], "工作 rename");

    // delete #1 → 夹内会话回未归档
    let (status, deleted) = call(
        &env,
        "DELETE",
        &format!("/api/folders/{folder_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(deleted["status"], "deleted");
    let conv = env.app.db.get_conversation(&conv_id).unwrap().unwrap();
    assert_eq!(conv.base.folder_id, None, "夹内会话应回未归档");
    let (_, list) = call(&env, "GET", "/api/folders", None).await;
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(list[0]["id"], folder2_id);

    // delete 不存在的 → 404 包络（error→code 键序在 Value 里不敏感，值要对）
    let (status, err) = call(
        &env,
        "DELETE",
        &format!("/api/folders/{}", uuid::Uuid::new_v4()),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(err["error"], "Folder not found");
    assert_eq!(err["code"], 404);

    // rename 不存在的 → 404
    let (status, _) = call(
        &env,
        "POST",
        &format!("/api/folders/{}/rename", uuid::Uuid::new_v4()),
        Some(json!({ "name": "x" })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // 空名 → 400
    let (status, err) = call(
        &env,
        "POST",
        "/api/folders",
        Some(json!({ "name": "   " })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(err["code"], 400);
}
