//! M5-4 记忆 HTTP 端点契约测试（MemoryRoutes.kt 形状）：
//! 走真实 axum 子 trie（与 main.rs 同款 merge 结构），断言 DTO 字段序与错误包络。
//! 整理端点是桩：consolidation 恒 {pendingTurns:0,running:false}、organize 恒 {"ok":true}。

use axum::http::{Request, StatusCode};
use axum::Router;
use serde_json::{json, Value};
use tower::ServiceExt;

use lw_core::memory::memory_version_of;
use lw_core::{Db, SettingsStore};
use lw_server::api::memory_routes::{self, MemoryState};

use axum::body::Body;

fn settings() -> Value {
    json!({
        "assistantId": "a1",
        "chatModelId": "m1",
        "providers": [],
        "assistants": [
            { "id": "a1", "name": "A", "systemPrompt": "", "enableMemory": true },
            { "id": "a2", "name": "B", "systemPrompt": "", "useGlobalMemory": true }
        ]
    })
}

/// 复刻 main.rs 的挂载：nest("/api") + memory 子 trie（fallback 404 壳由外层给）
async fn app(db: Db) -> Router {
    let dir = std::env::temp_dir().join(format!("lw-memory-test-{}", uuid::Uuid::new_v4()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let store = SettingsStore::open(&dir.join("settings.json"), settings())
        .await
        .unwrap();
    let state = MemoryState {
        db,
        settings: store,
    };
    Router::new().nest(
        "/api",
        memory_routes::memory_routes()
            .with_state(state)
            .fallback_service(Router::new().fallback(|| async {
                (
                    StatusCode::NOT_FOUND,
                    [("content-type", "application/json")],
                    br#"{"error":"Not Found","code":404}"#.to_vec(),
                )
            })),
    )
}

async fn call(app: Router, req: Request<Body>) -> (u16, Value) {
    let res = app.oneshot(req).await.unwrap();
    let status = res.status().as_u16();
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, body)
}

fn get(path: &str) -> Request<Body> {
    Request::get(path).body(Body::empty()).unwrap()
}
fn post_req(path: &str, body: Value) -> Request<Body> {
    Request::post(path)
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}
fn delete(path: &str) -> Request<Body> {
    Request::delete(path).body(Body::empty()).unwrap()
}

#[tokio::test]
async fn memory_api_roundtrip() {
    let db = Db::in_memory().unwrap();
    let app = app(db.clone()).await;

    // 空列表 + 整理桩（encodeDefaults=false：lastRun 为 null 不出现）
    let (status, body) = call(app.clone(), get("/api/memory/files?assistantId=a1")).await;
    assert_eq!(status, 200);
    assert_eq!(
        body,
        json!({"files": [], "consolidation": {"pendingTurns": 0, "running": false}})
    );

    // 未知助手 / 缺 assistantId → 404 "assistant not found"
    let (status, body) = call(app.clone(), get("/api/memory/files?assistantId=nope")).await;
    assert_eq!(status, 404);
    assert_eq!(body, json!({"error": "assistant not found", "code": 404}));
    let (status, _) = call(app.clone(), get("/api/memory/files")).await;
    assert_eq!(status, 404);

    // 写入：结构化字段拼 frontmatter → detail DTO
    let (status, detail) = call(
        app.clone(),
        post_req(
            "/api/memory/file",
            json!({
                "assistantId": "a1",
                "path": "topics/food.md",
                "title": "饮食",
                "description": "用户的口味偏好",
                "aliases": ["辣", "spicy"],
                "body": "- [stated] 喜欢辣"
            }),
        ),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(
        detail,
        json!({
            "path": "/topics/food.md",
            "title": "饮食",
            "description": "用户的口味偏好",
            "aliases": ["辣", "spicy"],
            "body": "- [stated] 喜欢辣\n",
            "updatedAt": detail["updatedAt"],
            "version": detail["version"],
        })
    );
    let stored = db
        .with_conn(|c| -> anyhow::Result<String> {
            Ok(c.query_row(
                "SELECT content FROM memory_file WHERE assistant_id='a1' AND path='/topics/food.md'",
                [],
                |r| r.get(0),
            )?)
        })
        .unwrap();
    assert_eq!(
        memory_version_of(&stored),
        detail["version"].as_str().unwrap()
    );
    assert!(
        stored.starts_with("---\nname: food\ntitle: 饮食\n"),
        "{stored}"
    );

    // GET file：同 version；缺 path 400；不存在 404
    let (status, body) = call(
        app.clone(),
        get("/api/memory/file?assistantId=a1&path=/topics/food.md"),
    )
    .await;
    assert_eq!(
        (status, body["version"].as_str()),
        (200, detail["version"].as_str())
    );
    let (status, body) = call(app.clone(), get("/api/memory/file?assistantId=a1")).await;
    assert_eq!(
        (status, &body),
        (400, &json!({"error": "path required", "code": 400}))
    );
    let (status, body) = call(
        app.clone(),
        get("/api/memory/file?assistantId=a1&path=/nope.md"),
    )
    .await;
    assert_eq!(
        (status, &body),
        (404, &json!({"error": "memory file not found", "code": 404}))
    );

    // 列表：目录分组字段 + 全局助手视角为空（memoryId 不同库）
    let (status, body) = call(app.clone(), get("/api/memory/files?assistantId=a1")).await;
    assert_eq!(status, 200);
    assert_eq!(
        body["files"],
        json!([{
            "path": "/topics/food.md",
            "title": "饮食",
            "description": "用户的口味偏好",
            "directory": "/topics",
            "updatedAt": detail["updatedAt"],
        }])
    );
    let (_, body) = call(app.clone(), get("/api/memory/files?assistantId=a2")).await;
    assert_eq!(body["files"], json!([]));

    // 乐观锁：错版本 409；不带 body 的二次写 = 原样重写（当前内容保留）
    let (status, body) = call(
        app.clone(),
        post_req(
            "/api/memory/file",
            json!({"assistantId": "a1", "path": "/topics/food.md", "body": "x", "version": "stale"}),
        ),
    )
    .await;
    assert_eq!(
        (status, &body),
        (
            409,
            &json!({"error": "version conflict, reload the file", "code": 409})
        )
    );
    let (status, body) = call(
        app.clone(),
        post_req(
            "/api/memory/file",
            json!({"assistantId": "a1", "path": "/topics/food.md"}),
        ),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["body"], json!("- [stated] 喜欢辣\n"));

    // 非法路径 400；新文件缺 body 400
    let (status, body) = call(
        app.clone(),
        post_req(
            "/api/memory/file",
            json!({"assistantId": "a1", "path": "/bad.txt", "body": "x"}),
        ),
    )
    .await;
    assert_eq!(
        (status, &body),
        (
            400,
            &json!({"error": "invalid path: use an absolute path ending in .md", "code": 400})
        )
    );
    let (status, body) = call(
        app.clone(),
        post_req(
            "/api/memory/file",
            json!({"assistantId": "a1", "path": "/new.md"}),
        ),
    )
    .await;
    assert_eq!(
        (status, &body),
        (400, &json!({"error": "body required", "code": 400}))
    );

    // DELETE：成功与不存在都算 ok:true
    let (status, body) = call(
        app.clone(),
        delete("/api/memory/file?assistantId=a1&path=/topics/food.md"),
    )
    .await;
    assert_eq!((status, &body), (200, &json!({"ok": true})));
    let (status, body) = call(
        app.clone(),
        delete("/api/memory/file?assistantId=a1&path=/topics/food.md"),
    )
    .await;
    assert_eq!((status, &body), (200, &json!({"ok": true})));
    // 非法路径 → 400（仓储 Rejected 透传）
    let (status, body) = call(
        app.clone(),
        delete("/api/memory/file?assistantId=a1&path=/bad.txt"),
    )
    .await;
    assert_eq!(status, 400);
    assert!(
        body["error"].as_str().unwrap().starts_with("Invalid path"),
        "{body}"
    );

    // 整理端点桩
    let (status, body) = call(app.clone(), get("/api/memory/consolidation?assistantId=a1")).await;
    assert_eq!(
        (status, &body),
        (200, &json!({"pendingTurns": 0, "running": false}))
    );
    let (status, body) = call(
        app.clone(),
        post_req("/api/memory/organize?assistantId=a1", json!(null)),
    )
    .await;
    assert_eq!((status, &body), (200, &json!({"ok": true})));

    // 未知端点落 404 壳
    let (status, body) = call(app, get("/api/memory/unknown")).await;
    assert_eq!(
        (status, &body),
        (404, &json!({"error": "Not Found", "code": 404}))
    );
}
