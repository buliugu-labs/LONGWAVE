//! `/v1` AI 代理黑盒测试（S3）。
//!
//! 覆盖：Bearer 鉴权 / 协议版本 / provider CRUD 与 per-user 隔离 / key 不落元数据文件 /
//! chat SSE 归一化转发（seq、事件形状、上游 header/body）/ 上游错误 /
//! search 三种后端的归一化与错误路径。
//!
//! 上游 provider 用本地 axum mock 模拟，不访问外网、不使用真 key。

use std::path::PathBuf;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, Method, Request, StatusCode};
use axum::routing::{get, post};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use station_server::AppState;
use station_server::access_log::SyncAccessLog;
use station_server::ai::V1Service;
use station_server::dav::DavService;
use station_server::providers::{ModelInput, ProviderInput, ProviderStore};
use station_server::storage::StorageRoot;
use station_server::tokens::TokenStore;
use station_server::users::UserStore;
use tempfile::TempDir;
use tokio::sync::Mutex;
use tower::ServiceExt;

struct Reply {
    status: StatusCode,
    headers: HeaderMap,
    body: Vec<u8>,
}

impl Reply {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).and_then(|v| v.to_str().ok())
    }

    fn sse_events(&self) -> Vec<Value> {
        self.text()
            .lines()
            .filter_map(|line| line.strip_prefix("data: "))
            .map(|data| serde_json::from_str(data).expect("SSE data must be JSON"))
            .collect()
    }
}

struct Harness {
    _dir: TempDir,
    router: Router,
    store: Arc<ProviderStore>,
    meta_file: PathBuf,
    secrets_file: PathBuf,
}

impl Harness {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("data");
        std::fs::create_dir_all(&root).unwrap();

        let users = Arc::new(UserStore::load(dir.path().join("users.json")).unwrap());
        users.upsert("alice", "alice-pass", false).unwrap();
        users.upsert("bob", "bob-pass", false).unwrap();

        let tokens = Arc::new(TokenStore::load(dir.path().join("tokens.json")).unwrap());
        tokens.add("alice", "lw_alice", "test").unwrap();
        tokens.add("bob", "lw_bob", "test").unwrap();

        let meta_file = dir.path().join("providers.json");
        let secrets_file = dir.path().join("provider-secrets.json");
        let store = Arc::new(ProviderStore::load(&meta_file, &secrets_file).unwrap());

        let log = Arc::new(SyncAccessLog::new(""));
        let storage = Arc::new(StorageRoot::new(&root));
        let dav = Arc::new(DavService::new(
            "/dav",
            users.clone(),
            tokens.clone(),
            log,
            storage,
        ));
        let ai = Arc::new(V1Service::new(
            store.clone(),
            users,
            tokens,
            dir.path().join("chat-jobs"),
        ));

        Self {
            _dir: dir,
            router: station_server::app(AppState {
                dav,
                admin: None,
                ai: Some(ai),
            }),
            store,
            meta_file,
            secrets_file,
        }
    }

    fn provider(&self, user: &str, name: &str, kind: &str, base_url: &str, key: &str) -> String {
        let input = ProviderInput {
            name: Some(name.into()),
            kind: Some(kind.into()),
            base_url: Some(base_url.into()),
            api_key: Some(key.into()),
            models: if kind == "openai" {
                Some(vec![ModelInput {
                    model_id: "mock-model".into(),
                    display_name: Some("Mock".into()),
                    ..Default::default()
                }])
            } else {
                None
            },
            ..Default::default()
        };
        self.store.create(user, &input).unwrap().id
    }

    async fn req(
        &self,
        method: Method,
        uri: &str,
        token: Option<&str>,
        headers: &[(&str, &str)],
        body: Option<&Value>,
    ) -> Reply {
        let mut builder = Request::builder().method(method).uri(uri);
        if let Some(token) = token {
            builder = builder.header("Authorization", format!("Bearer {token}"));
        }
        for (name, value) in headers {
            builder = builder.header(*name, *value);
        }
        let bytes = match body {
            Some(value) => {
                builder = builder.header("Content-Type", "application/json");
                serde_json::to_vec(value).unwrap()
            }
            None => Vec::new(),
        };
        let response = self
            .router
            .clone()
            .oneshot(builder.body(Body::from(bytes)).unwrap())
            .await
            .unwrap();
        let status = response.status();
        let headers = response.headers().clone();
        let body = response
            .into_body()
            .collect()
            .await
            .unwrap()
            .to_bytes()
            .to_vec();
        Reply {
            status,
            headers,
            body,
        }
    }
}

fn sse(data: &str) -> String {
    format!("data: {data}\n\n")
}

struct Captured {
    authorization: String,
    body: Value,
}

async fn spawn_openai_mock(
    frames: Vec<String>,
    status: StatusCode,
) -> (String, Arc<Mutex<Vec<Captured>>>) {
    let captured = Arc::new(Mutex::new(Vec::new()));
    let frames = Arc::new(frames);
    let captured2 = captured.clone();
    let app = Router::new().route(
        "/v1/chat/completions",
        post(move |headers: HeaderMap, req: Request<Body>| {
            let frames = frames.clone();
            let captured = captured2.clone();
            async move {
                let bytes = axum::body::to_bytes(req.into_body(), 10 * 1024 * 1024)
                    .await
                    .unwrap();
                captured.lock().await.push(Captured {
                    authorization: headers
                        .get("authorization")
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("")
                        .to_string(),
                    body: serde_json::from_slice(&bytes).unwrap_or(Value::Null),
                });
                (
                    status,
                    [(axum::http::header::CONTENT_TYPE, "text/event-stream")],
                    Body::from(frames.concat()),
                )
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (format!("http://{addr}/v1"), captured)
}

async fn spawn_tavily_mock() -> (String, Arc<Mutex<Vec<Value>>>) {
    #[derive(Clone)]
    struct Captured(Arc<Mutex<Vec<Value>>>);

    let captured = Captured(Arc::new(Mutex::new(Vec::new())));
    let app = Router::new()
        .route(
            "/search",
            post(
                |State(captured): State<Captured>, axum::Json(body): axum::Json<Value>| async move {
                    captured.0.lock().await.push(body);
                    axum::Json(json!({
                        "answer": "Rust is a language.",
                        "results": [
                            { "title": "Rust", "url": "https://rust-lang.org", "content": "Systems language" },
                            { "title": "", "url": "https://example.com", "content": "snippet" },
                            { "title": "no url", "content": "dropped" }
                        ]
                    }))
                },
            ),
        )
        .with_state(captured.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (format!("http://{addr}"), captured.0)
}

async fn spawn_brave_mock() -> (String, Arc<Mutex<Vec<String>>>) {
    let header = Arc::new(Mutex::new(Vec::new()));
    let header2 = header.clone();
    let app = Router::new().route(
        "/res/v1/web/search",
        get(move |headers: HeaderMap| {
            let header = header2.clone();
            async move {
                header.lock().await.push(
                    headers
                        .get("x-subscription-token")
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("")
                        .to_string(),
                );
                axum::Json(json!({
                    "web": { "results": [
                        { "title": "Brave", "url": "https://search.brave.com", "description": "Brave result" }
                    ] }
                }))
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (format!("http://{addr}"), header)
}

async fn spawn_serpapi_mock() -> String {
    let app = Router::new().route(
        "/search.json",
        get(|| async {
            axum::Json(json!({
                "organic_results": [
                    { "title": "Serp", "link": "https://serpapi.com", "snippet": "Serp result" }
                ]
            }))
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{addr}")
}

fn user_message(text: &str) -> Value {
    serde_json::to_value(lw_ai::ui::UIMessage::user(text)).unwrap()
}

#[tokio::test]
async fn auth_and_protocol_guard() {
    let h = Harness::new();

    let no_auth = h.req(Method::GET, "/v1/providers", None, &[], None).await;
    assert_eq!(no_auth.status, StatusCode::UNAUTHORIZED);
    assert_eq!(no_auth.json()["error"]["code"], "unauthorized");
    assert!(
        no_auth
            .header("www-authenticate")
            .unwrap_or_default()
            .contains("Bearer")
    );

    let bad = h
        .req(Method::GET, "/v1/providers", Some("lw_nope"), &[], None)
        .await;
    assert_eq!(bad.status, StatusCode::UNAUTHORIZED);

    let wrong_protocol = h
        .req(
            Method::GET,
            "/v1/providers",
            Some("lw_alice"),
            &[("X-LW-Protocol", "2")],
            None,
        )
        .await;
    assert_eq!(wrong_protocol.status, StatusCode::BAD_REQUEST);
    assert_eq!(
        wrong_protocol.json()["error"]["code"],
        "unsupported_protocol"
    );

    let ok = h
        .req(
            Method::GET,
            "/v1/providers",
            Some("lw_alice"),
            &[("X-LW-Protocol", "1")],
            None,
        )
        .await;
    assert_eq!(ok.status, StatusCode::OK);
    assert_eq!(ok.json()["providers"], json!([]));
    assert_eq!(ok.header("x-lw-protocol"), Some("1"));
}

#[tokio::test]
async fn provider_crud_is_per_user_and_hides_key() {
    let h = Harness::new();

    let created = h
        .req(
            Method::POST,
            "/v1/providers",
            Some("lw_alice"),
            &[],
            Some(&json!({
                "name": "OpenAI",
                "kind": "openai",
                "baseUrl": "https://api.example.com/v1",
                "apiKey": "sk-super-secret",
                "models": [{
                    "modelId": "gpt-4o",
                    "displayName": "GPT-4o",
                    "abilities": ["tool", "reasoning"]
                }]
            })),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.text());
    let body = created.json();
    let id = body["id"].as_str().unwrap().to_string();
    assert!(id.starts_with("prov_"));
    assert_eq!(body["hasKey"], json!(true));
    assert_eq!(body["capabilities"], json!(["chat"]));
    assert!(body.get("apiKey").is_none());
    assert_eq!(body["models"][0]["abilities"], json!(["TOOL", "REASONING"]));

    // per-user 隔离
    let alice = h
        .req(Method::GET, "/v1/providers", Some("lw_alice"), &[], None)
        .await;
    assert_eq!(alice.json()["providers"].as_array().unwrap().len(), 1);
    let bob = h
        .req(Method::GET, "/v1/providers", Some("lw_bob"), &[], None)
        .await;
    assert_eq!(bob.json()["providers"], json!([]));
    let bob_get = h
        .req(
            Method::GET,
            &format!("/v1/providers/{id}"),
            Some("lw_bob"),
            &[],
            None,
        )
        .await;
    assert_eq!(bob_get.status, StatusCode::NOT_FOUND);

    // PUT 不带 apiKey = 保留；空串 = 清除
    let renamed = h
        .req(
            Method::PUT,
            &format!("/v1/providers/{id}"),
            Some("lw_alice"),
            &[],
            Some(&json!({ "name": "Renamed" })),
        )
        .await;
    assert_eq!(renamed.status, StatusCode::OK);
    assert_eq!(renamed.json()["name"], "Renamed");
    assert_eq!(renamed.json()["hasKey"], json!(true));
    assert_eq!(renamed.json()["models"].as_array().unwrap().len(), 1);

    // key 只在 secrets 文件，不进元数据文件（此时 key 仍在）
    let meta = std::fs::read_to_string(&h.meta_file).unwrap();
    let secrets = std::fs::read_to_string(&h.secrets_file).unwrap();
    assert!(!meta.contains("sk-super-secret"));
    assert!(secrets.contains("sk-super-secret"));

    let cleared = h
        .req(
            Method::PUT,
            &format!("/v1/providers/{id}"),
            Some("lw_alice"),
            &[],
            Some(&json!({ "apiKey": "" })),
        )
        .await;
    assert_eq!(cleared.status, StatusCode::OK);
    assert_eq!(cleared.json()["hasKey"], json!(false));
    let secrets = std::fs::read_to_string(&h.secrets_file).unwrap();
    assert!(!secrets.contains("sk-super-secret"));

    let deleted = h
        .req(
            Method::DELETE,
            &format!("/v1/providers/{id}"),
            Some("lw_alice"),
            &[],
            None,
        )
        .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT);
    let after = h
        .req(Method::GET, "/v1/providers", Some("lw_alice"), &[], None)
        .await;
    assert_eq!(after.json()["providers"], json!([]));
}

#[tokio::test]
async fn provider_validation_errors() {
    let h = Harness::new();

    let bad_kind = h
        .req(
            Method::POST,
            "/v1/providers",
            Some("lw_alice"),
            &[],
            Some(&json!({ "name": "X", "kind": "anthropic" })),
        )
        .await;
    assert_eq!(bad_kind.status, StatusCode::BAD_REQUEST);
    assert_eq!(
        bad_kind.json()["error"]["code"],
        "unsupported_provider_kind"
    );

    let bad_url = h
        .req(
            Method::POST,
            "/v1/providers",
            Some("lw_alice"),
            &[],
            Some(&json!({
                "name": "X", "kind": "openai", "baseUrl": "ftp://example.com"
            })),
        )
        .await;
    assert_eq!(bad_url.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad_url.json()["error"]["code"], "invalid_provider");

    let duplicate_models = h
        .req(
            Method::POST,
            "/v1/providers",
            Some("lw_alice"),
            &[],
            Some(&json!({
                "name": "X", "kind": "openai",
                "models": [
                    { "id": "m1", "modelId": "a" },
                    { "id": "m1", "modelId": "b" }
                ]
            })),
        )
        .await;
    assert_eq!(duplicate_models.status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn chat_stream_proxies_normalized_chunks() {
    let h = Harness::new();
    let (base_url, captured) = spawn_openai_mock(
        vec![
            sse(r#"{"id":"cmpl-1","model":"mock","choices":[{"delta":{"reasoning_content":"think"}}]}"#),
            sse(r#"{"id":"cmpl-1","choices":[{"delta":{"content":"Hello"}}]}"#),
            sse(r#"{"id":"cmpl-1","choices":[{"delta":{"content":" world"}}]}"#),
            sse(r#"{"id":"cmpl-1","choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":11,"completion_tokens":2,"total_tokens":13}}"#),
            sse("[DONE]"),
        ],
        StatusCode::OK,
    )
    .await;
    let provider_id = h.provider("alice", "Mock", "openai", &base_url, "sk-test");

    let resp = h
        .req(
            Method::POST,
            "/v1/chat/stream",
            Some("lw_alice"),
            &[("X-LW-Protocol", "1")],
            Some(&json!({
                "providerRef": provider_id,
                "messages": [user_message("hi")],
                "options": {
                    "temperature": 0.5,
                    "maxTokens": 64,
                    "reasoningLevel": "auto"
                },
                "sessionId": "conv-1"
            })),
        )
        .await;
    assert_eq!(resp.status, StatusCode::OK, "{}", resp.text());
    assert!(
        resp.header("content-type")
            .unwrap_or_default()
            .starts_with("text/event-stream")
    );
    assert!(
        resp.header("x-lw-request-id")
            .unwrap_or_default()
            .starts_with("lwreq_")
    );

    let job_id = resp.header("x-lw-job-id").unwrap_or_default().to_string();
    assert!(job_id.starts_with("lwjob_"), "x-lw-job-id = {job_id}");

    let events = resp.sse_events();
    assert!(events.len() >= 2);
    // #29：首帧 meta（不带 seq）回带 jobId；chunk 仍从 seq=1 起。
    let meta = &events[0];
    assert_eq!(meta["v"], json!(1));
    assert_eq!(meta["event"], json!({ "type": "meta", "jobId": job_id }));
    assert!(meta.get("seq").is_none());

    let mut text = String::new();
    let mut saw_finish = false;
    for (index, event) in events[1..].iter().enumerate() {
        assert_eq!(event["v"], json!(1));
        assert_eq!(event["seq"], json!(index as u64 + 1));
        assert!(event.get("event").is_some());
        let event_type = event["event"]["type"].as_str().unwrap_or("");
        if event_type == "text_delta" {
            text.push_str(event["event"]["text"].as_str().unwrap_or(""));
        }
        if event_type == "finish" {
            saw_finish = true;
        }
    }
    assert_eq!(text, "Hello world");
    assert!(saw_finish, "stream must end with a finish event");
    assert!(
        events
            .iter()
            .any(|e| e["event"]["type"] == json!("reasoning_delta"))
    );
    assert!(events.iter().any(|e| e["event"]["type"] == json!("usage")));

    // 上游请求：key 注入、model 走 provider.models、sessionId 透传
    let captured = captured.lock().await;
    let first = &captured[0];
    assert_eq!(first.authorization, "Bearer sk-test");
    assert_eq!(first.body["model"], json!("mock-model"));
    assert_eq!(first.body["temperature"], json!(0.5));
    assert_eq!(first.body["max_tokens"], json!(64));
    assert_eq!(first.body["stream"], json!(true));
}

#[tokio::test]
async fn chat_request_errors() {
    let h = Harness::new();
    let (base_url, _) = spawn_openai_mock(vec![sse("[DONE]")], StatusCode::OK).await;
    let provider_id = h.provider("alice", "Mock", "openai", &base_url, "sk-test");
    let search_id = h.provider("alice", "Search", "tavily", "https://api.tavily.com", "k");

    let missing = h
        .req(
            Method::POST,
            "/v1/chat/stream",
            Some("lw_alice"),
            &[],
            Some(&json!({
                "providerRef": "prov_missing",
                "messages": [user_message("hi")]
            })),
        )
        .await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
    assert_eq!(missing.json()["error"]["code"], "provider_not_found");

    let wrong_kind = h
        .req(
            Method::POST,
            "/v1/chat/stream",
            Some("lw_alice"),
            &[],
            Some(&json!({
                "providerRef": search_id,
                "messages": [user_message("hi")]
            })),
        )
        .await;
    assert_eq!(wrong_kind.status, StatusCode::BAD_REQUEST);
    assert_eq!(wrong_kind.json()["error"]["code"], "provider_kind_mismatch");

    let wrong_model = h
        .req(
            Method::POST,
            "/v1/chat/stream",
            Some("lw_alice"),
            &[],
            Some(&json!({
                "providerRef": provider_id,
                "model": "nope",
                "messages": [user_message("hi")]
            })),
        )
        .await;
    assert_eq!(wrong_model.status, StatusCode::NOT_FOUND);
    assert_eq!(wrong_model.json()["error"]["code"], "model_not_found");

    let empty = h
        .req(
            Method::POST,
            "/v1/chat/stream",
            Some("lw_alice"),
            &[],
            Some(&json!({ "providerRef": provider_id, "messages": [] })),
        )
        .await;
    assert_eq!(empty.status, StatusCode::BAD_REQUEST);

    let bad_options = h
        .req(
            Method::POST,
            "/v1/chat/stream",
            Some("lw_alice"),
            &[],
            Some(&json!({
                "providerRef": provider_id,
                "messages": [user_message("hi")],
                "options": { "temperature": 9 }
            })),
        )
        .await;
    assert_eq!(bad_options.status, StatusCode::BAD_REQUEST);

    let reserved_body = h
        .req(
            Method::POST,
            "/v1/chat/stream",
            Some("lw_alice"),
            &[],
            Some(&json!({
                "providerRef": provider_id,
                "messages": [user_message("hi")],
                "options": { "customBody": [ { "key": "stream", "value": false } ] }
            })),
        )
        .await;
    assert_eq!(reserved_body.status, StatusCode::BAD_REQUEST);
    assert_eq!(reserved_body.json()["error"]["code"], "invalid_request");
}

#[tokio::test]
async fn chat_upstream_http_error_is_502() {
    let h = Harness::new();
    let (base_url, _) = spawn_openai_mock(
        vec![r#"{"error":{"message":"invalid api key"}}"#.into()],
        StatusCode::UNAUTHORIZED,
    )
    .await;
    let provider_id = h.provider("alice", "Mock", "openai", &base_url, "sk-bad");

    let resp = h
        .req(
            Method::POST,
            "/v1/chat/stream",
            Some("lw_alice"),
            &[],
            Some(&json!({
                "providerRef": provider_id,
                "messages": [user_message("hi")]
            })),
        )
        .await;
    assert_eq!(resp.status, StatusCode::BAD_GATEWAY);
    let body = resp.json();
    assert_eq!(body["error"]["code"], "upstream_error");
    assert!(
        body["error"]["message"]
            .as_str()
            .unwrap_or_default()
            .contains("invalid api key")
    );
}

#[tokio::test]
async fn search_normalizes_tavily_brave_serpapi() {
    let h = Harness::new();

    let (tavily_url, tavily_captured) = spawn_tavily_mock().await;
    let tavily = h.provider("alice", "Tavily", "tavily", &tavily_url, "tv-key");
    let resp = h
        .req(
            Method::POST,
            "/v1/search",
            Some("lw_alice"),
            &[],
            Some(&json!({ "providerRef": tavily, "query": "rust", "maxResults": 5 })),
        )
        .await;
    assert_eq!(resp.status, StatusCode::OK, "{}", resp.text());
    let body = resp.json();
    assert_eq!(body["query"], "rust");
    assert_eq!(body["answer"], "Rust is a language.");
    // 无 url 的结果被丢弃，空 title 用 url 兜底
    assert_eq!(body["results"].as_array().unwrap().len(), 2);
    assert_eq!(body["results"][0]["url"], "https://rust-lang.org");
    assert_eq!(body["results"][1]["title"], "https://example.com");
    let tavily_body = tavily_captured.lock().await;
    assert_eq!(tavily_body[0]["api_key"], "tv-key");
    assert_eq!(tavily_body[0]["max_results"], 5);

    let (brave_url, brave_token) = spawn_brave_mock().await;
    let brave = h.provider("alice", "Brave", "brave", &brave_url, "br-key");
    let resp = h
        .req(
            Method::POST,
            "/v1/search",
            Some("lw_alice"),
            &[],
            Some(&json!({ "providerRef": brave, "query": "rust" })),
        )
        .await;
    assert_eq!(resp.status, StatusCode::OK, "{}", resp.text());
    assert_eq!(resp.json()["results"][0]["title"], "Brave");
    assert_eq!(brave_token.lock().await[0], "br-key");

    let serp_url = spawn_serpapi_mock().await;
    let serp = h.provider("alice", "Serp", "serpapi", &serp_url, "sp-key");
    let resp = h
        .req(
            Method::POST,
            "/v1/search",
            Some("lw_alice"),
            &[],
            Some(&json!({ "providerRef": serp, "query": "rust" })),
        )
        .await;
    assert_eq!(resp.status, StatusCode::OK, "{}", resp.text());
    assert_eq!(resp.json()["results"][0]["url"], "https://serpapi.com");
}

#[tokio::test]
async fn search_errors() {
    let h = Harness::new();
    let chat = h.provider("alice", "Chat", "openai", "https://api.example.com/v1", "k");
    let no_key = h.provider("alice", "No key", "tavily", "https://api.tavily.com", "");

    let wrong_kind = h
        .req(
            Method::POST,
            "/v1/search",
            Some("lw_alice"),
            &[],
            Some(&json!({ "providerRef": chat, "query": "x" })),
        )
        .await;
    assert_eq!(wrong_kind.status, StatusCode::BAD_REQUEST);
    assert_eq!(wrong_kind.json()["error"]["code"], "provider_kind_mismatch");

    let missing_key = h
        .req(
            Method::POST,
            "/v1/search",
            Some("lw_alice"),
            &[],
            Some(&json!({ "providerRef": no_key, "query": "x" })),
        )
        .await;
    assert_eq!(missing_key.status, StatusCode::BAD_REQUEST);
    assert_eq!(missing_key.json()["error"]["code"], "provider_key_missing");

    let empty_query = h
        .req(
            Method::POST,
            "/v1/search",
            Some("lw_alice"),
            &[],
            Some(&json!({ "providerRef": no_key, "query": "  " })),
        )
        .await;
    assert_eq!(empty_query.status, StatusCode::BAD_REQUEST);
}
