//! `/api/**` 账号引擎黑盒测试（S4）。
//!
//! 覆盖：Bearer 鉴权 / 每账号独立会话库与 settings / provider 投影（key 永不落
//! settings）/ provider CRUD 后热刷新 / settings 写隔离 / provider 写端点 403。
//!
//! 不加载真实模型：只验证装配、持久化边界与隔离，上游调用由 S3 测试覆盖。

use std::path::PathBuf;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use station_server::AppState;
use station_server::access_log::SyncAccessLog;
use station_server::ai::V1Service;
use station_server::dav::DavService;
use station_server::providers::ProviderStore;
use station_server::storage::StorageRoot;
use station_server::tokens::TokenStore;
use station_server::users::UserStore;
use tempfile::TempDir;
use tower::ServiceExt;

struct Reply {
    status: StatusCode,
    body: Vec<u8>,
}

impl Reply {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or_else(|err| {
            panic!(
                "response must be JSON: {err}; body={}",
                String::from_utf8_lossy(&self.body)
            )
        })
    }
}

struct Harness {
    _dir: TempDir,
    router: Router,
    store: Arc<ProviderStore>,
    engine_root: PathBuf,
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

        let engine_root = dir.path().join("engine");
        let log = Arc::new(SyncAccessLog::new(""));
        let storage = Arc::new(StorageRoot::new(&root));
        let dav = Arc::new(DavService::new(
            "/dav",
            users.clone(),
            tokens.clone(),
            log,
            storage,
        ));
        let ai = Arc::new(V1Service::new(store.clone(), users, tokens).with_engine(&engine_root));

        Self {
            _dir: dir,
            router: station_server::app(AppState {
                dav,
                admin: None,
                ai: Some(ai),
            }),
            store,
            engine_root,
            secrets_file,
        }
    }

    async fn req(
        &self,
        method: Method,
        uri: &str,
        token: Option<&str>,
        body: Option<&Value>,
    ) -> Reply {
        let mut builder = Request::builder().method(method).uri(uri);
        if let Some(token) = token {
            builder = builder.header("Authorization", format!("Bearer {token}"));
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
        let body = response
            .into_body()
            .collect()
            .await
            .unwrap()
            .to_bytes()
            .to_vec();
        Reply { status, body }
    }

    fn settings_file(&self, user: &str) -> PathBuf {
        self.engine_root.join(user).join("settings.json")
    }

    /// 走 `/v1/providers` 建号（真实终端的写路径，触发引擎投影热刷新）。
    async fn provider_http(&self, token: &str, name: &str, key: &str) -> String {
        let body = json!({
            "name": name,
            "kind": "openai",
            "baseUrl": "http://127.0.0.1:9/v1",
            "apiKey": key,
            "models": [{ "modelId": "mock-model", "displayName": "Mock" }],
        });
        let res = self
            .req(Method::POST, "/v1/providers", Some(token), Some(&body))
            .await;
        assert_eq!(
            res.status,
            StatusCode::CREATED,
            "create provider: {}",
            res.json()
        );
        res.json()["id"].as_str().unwrap().to_string()
    }
}

fn providers_of(settings: &Value) -> &Vec<Value> {
    settings
        .get("providers")
        .and_then(Value::as_array)
        .expect("settings tree must contain providers")
}

fn find_provider<'a>(settings: &'a Value, id: &str) -> &'a Value {
    providers_of(settings)
        .iter()
        .find(|p| p.get("id").and_then(Value::as_str) == Some(id))
        .unwrap_or_else(|| panic!("provider {id} not projected into settings: {settings:#}"))
}

fn assistant_model(settings: &Value) -> &str {
    settings
        .get("assistants")
        .and_then(Value::as_array)
        .and_then(|list| list.first())
        .and_then(|a| a.get("chatModelId"))
        .and_then(Value::as_str)
        .expect("assistant chatModelId must be seeded from station model")
}

#[tokio::test]
async fn api_requires_bearer_and_exposes_engine() {
    let h = Harness::new();

    let unauthorized = h.req(Method::GET, "/api/conversations", None, None).await;
    assert_eq!(unauthorized.status, StatusCode::UNAUTHORIZED);
    assert_eq!(unauthorized.json()["code"], 401);

    let list = h
        .req(Method::GET, "/api/conversations", Some("lw_alice"), None)
        .await;
    assert_eq!(list.status, StatusCode::OK);
    assert_eq!(list.json(), json!([]));

    let settings = h
        .req(Method::GET, "/api/settings", Some("lw_alice"), None)
        .await;
    assert_eq!(settings.status, StatusCode::OK);
    let settings = settings.json();
    for provider in providers_of(&settings) {
        assert_eq!(
            provider["apiKey"], "",
            "settings must never hold provider keys"
        );
    }
    assert!(h.settings_file("alice").is_file());

    let unknown = h
        .req(Method::GET, "/api/nope", Some("lw_alice"), None)
        .await;
    assert_eq!(unknown.status, StatusCode::NOT_FOUND);
    assert_eq!(unknown.json()["code"], 404);
}

#[tokio::test]
async fn provider_metadata_projects_without_key() {
    let h = Harness::new();
    let before = h.provider_http("lw_alice", "Before", "sk-before").await;
    // 引擎创建后的新增必须被热刷新投射进来。
    let settings = h
        .req(Method::GET, "/api/settings", Some("lw_alice"), None)
        .await
        .json();
    assert_eq!(find_provider(&settings, &before)["apiKey"], "");
    assert_eq!(
        find_provider(&settings, &before)["models"][0]["modelId"],
        "mock-model"
    );
    assert_eq!(
        assistant_model(&settings),
        find_provider(&settings, &before)["models"][0]["id"]
            .as_str()
            .unwrap()
    );

    let after = h.provider_http("lw_alice", "After", "sk-after").await;
    let refreshed = h
        .req(Method::GET, "/api/settings", Some("lw_alice"), None)
        .await
        .json();
    assert_eq!(find_provider(&refreshed, &after)["apiKey"], "");

    // key 只在独立 secrets 文件里，settings 落盘不含明文。
    let secrets = std::fs::read_to_string(&h.secrets_file).unwrap();
    assert!(secrets.contains("sk-before"));
    assert!(secrets.contains("sk-after"));
    let disk = std::fs::read_to_string(h.settings_file("alice")).unwrap();
    assert!(!disk.contains("sk-before"));
    assert!(!disk.contains("sk-after"));
    assert_eq!(
        h.store.secret(&before).as_deref(),
        Some("sk-before"),
        "key stays in ProviderStore"
    );
}

#[tokio::test]
async fn settings_are_isolated_per_account() {
    let h = Harness::new();

    let patch = json!({ "desktopThemeMode": "DARK" });
    let res = h
        .req(
            Method::POST,
            "/api/settings/patch",
            Some("lw_alice"),
            Some(&patch),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK);

    let alice = h
        .req(Method::GET, "/api/settings", Some("lw_alice"), None)
        .await
        .json();
    assert_eq!(alice["desktopThemeMode"], "DARK");

    // bob 尚未创建引擎：读取时使用独立默认 settings。
    let bob = h
        .req(Method::GET, "/api/settings", Some("lw_bob"), None)
        .await
        .json();
    assert_ne!(bob["desktopThemeMode"], "DARK");

    assert!(h.settings_file("alice").is_file());
    assert!(h.settings_file("bob").is_file());
    assert_ne!(
        std::fs::read_to_string(h.settings_file("alice")).unwrap(),
        String::new()
    );
}

#[tokio::test]
async fn provider_write_routes_are_owned_by_v1() {
    let h = Harness::new();
    for path in [
        "/api/settings/provider",
        "/api/settings/provider/toggle",
        "/api/settings/provider/delete",
    ] {
        let res = h
            .req(
                Method::POST,
                path,
                Some("lw_alice"),
                Some(&json!({ "providerId": "x" })),
            )
            .await;
        assert_eq!(res.status, StatusCode::FORBIDDEN, "path {path}");
        assert!(
            res.json()["error"]
                .as_str()
                .unwrap()
                .contains("/v1/providers")
        );
    }
}

#[tokio::test]
async fn concurrent_first_requests_share_one_engine() {
    let h = Harness::new();
    let (settings, conversations) = tokio::join!(
        h.req(Method::GET, "/api/settings", Some("lw_alice"), None),
        h.req(Method::GET, "/api/conversations", Some("lw_alice"), None),
    );
    assert_eq!(settings.status, StatusCode::OK);
    assert_eq!(conversations.status, StatusCode::OK);

    let disk =
        std::fs::read_to_string(h.settings_file("alice")).expect("settings must be persisted once");
    let disk: Value = serde_json::from_str(&disk).expect("settings file must stay valid JSON");
    assert!(disk.get("providers").and_then(Value::as_array).is_some());
}

#[tokio::test]
async fn engine_data_is_created_on_demand() {
    let h = Harness::new();
    let alice_dir = h.engine_root.join("alice");
    assert!(!alice_dir.exists());

    let res = h
        .req(Method::GET, "/api/conversations", Some("lw_alice"), None)
        .await;
    assert_eq!(res.status, StatusCode::OK);

    assert!(alice_dir.is_dir());
    assert!(alice_dir.join("conversations.db").is_file());
    assert!(alice_dir.join("settings.json").is_file());
    assert!(alice_dir.join("files").is_dir());

    let bob_dir = h.engine_root.join("bob");
    assert!(!bob_dir.exists(), "other accounts must not be touched");
}
