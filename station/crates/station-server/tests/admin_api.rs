//! 管理面黑盒测试（从 Kotlin 参照实现 `AdminApiTest.kt` 移植 + S2 新增 token 用例）。
//!
//! 覆盖：WebUI/状态、管理员鉴权、用户 CRUD、弱密码、配置读写与合并、
//! 存储根热切换与搬迁、文件浏览器/下载/越界防护、磁盘目录浏览、同步日志、
//! 终端 Bearer token 签发/吊销。

use std::path::PathBuf;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{HeaderMap, Method, Request, StatusCode};
use base64::Engine as _;
use http_body_util::BodyExt;
use serde_json::Value;
use station_server::AppState;
use station_server::access_log::SyncAccessLog;
use station_server::admin::AdminService;
use station_server::ai::V1Service;
use station_server::config::StationConfig;
use station_server::dav::DavService;
use station_server::providers::ProviderStore;
use station_server::storage::StorageRoot;
use station_server::tokens::TokenStore;
use station_server::users::UserStore;
use tempfile::TempDir;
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
}

struct Harness {
    dir: TempDir,
    router: Router,
    root: PathBuf,
    cfg_file: PathBuf,
}

impl Harness {
    fn new(users: &[(&str, &str, bool)]) -> Self {
        Self::with(users, "data", None)
    }

    fn with(users: &[(&str, &str, bool)], root_name: &str, cfg_json: Option<&str>) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join(root_name);
        std::fs::create_dir_all(&root).unwrap();

        let cfg = StationConfig {
            root: root.display().to_string(),
            users_file: dir.path().join("users.json").display().to_string(),
            tokens_file: dir.path().join("tokens.json").display().to_string(),
            providers_file: dir.path().join("providers.json").display().to_string(),
            provider_secrets_file: dir
                .path()
                .join("provider-secrets.json")
                .display()
                .to_string(),
            engine_dir: dir.path().join("engine").display().to_string(),
            log_file: String::new(),
            ..Default::default()
        };

        let cfg_file = dir.path().join("station.json");
        if let Some(text) = cfg_json {
            std::fs::write(&cfg_file, text).unwrap();
        }

        let store = Arc::new(UserStore::load(&cfg.users_file).unwrap());
        for (name, pass, admin) in users {
            store.upsert(name, pass, *admin).unwrap();
        }
        let tokens = Arc::new(TokenStore::load(&cfg.tokens_file).unwrap());
        let log = Arc::new(SyncAccessLog::new(""));
        let storage = Arc::new(StorageRoot::new(&root));
        let providers =
            Arc::new(ProviderStore::load(&cfg.providers_file, &cfg.provider_secrets_file).unwrap());
        let ai = Arc::new(
            V1Service::new(
                providers,
                store.clone(),
                tokens.clone(),
                dir.path().join("chat-jobs"),
            )
            .with_engine(&cfg.engine_dir),
        );

        let dav = Arc::new(DavService::new(
            "/dav",
            store.clone(),
            tokens.clone(),
            log.clone(),
            storage.clone(),
        ));
        let admin = Arc::new(
            AdminService::new(&cfg_file, &cfg, store, tokens, log, storage).with_ai(ai.clone()),
        );

        Self {
            dir,
            router: station_server::app(AppState {
                dav,
                admin: Some(admin),
                ai: Some(ai),
            }),
            root,
            cfg_file,
        }
    }

    async fn req(
        &self,
        method: Method,
        uri: &str,
        auth: Option<&str>,
        body: Option<&str>,
    ) -> Reply {
        let mut builder = Request::builder().method(method).uri(uri);
        if let Some(auth) = auth {
            builder = builder.header("Authorization", auth);
        }
        if body.is_some() {
            builder = builder.header("Content-Type", "application/json");
        }
        let request = builder
            .body(Body::from(body.unwrap_or("").as_bytes().to_vec()))
            .unwrap();
        let response = self.router.clone().oneshot(request).await.unwrap();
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

    async fn get(&self, uri: &str, auth: Option<&str>) -> Reply {
        self.req(Method::GET, uri, auth, None).await
    }

    async fn admin_get(&self, uri: &str) -> Reply {
        self.get(uri, Some(&basic("admin", "adminpass1"))).await
    }

    async fn admin_json(&self, method: Method, uri: &str, body: &str) -> Reply {
        self.req(method, uri, Some(&basic("admin", "adminpass1")), Some(body))
            .await
    }
}

fn basic(user: &str, pass: &str) -> String {
    let raw = format!("{user}:{pass}");
    format!(
        "Basic {}",
        base64::engine::general_purpose::STANDARD.encode(raw.as_bytes())
    )
}

fn bearer(token: &str) -> String {
    format!("Bearer {token}")
}

const ADMIN: &str = "adminpass1";

#[tokio::test]
async fn status_and_webui_served() {
    let h = Harness::new(&[("admin", ADMIN, true), ("plain", "userpass12", false)]);

    // WebUI 静态页无需鉴权（敏感数据都在 API 侧）
    let ui = h.get("/admin/", None).await;
    assert_eq!(ui.status, StatusCode::OK);
    assert!(ui.text().contains("Longwave Station"));
    assert!(ui.text().contains("assets/logo.png"));
    assert!(ui.text().contains("assets/geist-mono-latin.woff2"));
    assert!(ui.text().contains("assets/harmonyos-sans-sc-regular.woff2"));

    // 品牌资源（logo/字体）免鉴权，随二进制内嵌
    let logo = h.get("/admin/assets/logo.png", None).await;
    assert_eq!(logo.status, StatusCode::OK);
    assert_eq!(logo.header("content-type"), Some("image/png"));
    assert_eq!(&logo.body[..8], b"\x89PNG\r\n\x1a\n");

    let geist = h.get("/admin/assets/geist-mono-latin.woff2", None).await;
    assert_eq!(geist.status, StatusCode::OK);
    assert_eq!(geist.header("content-type"), Some("font/woff2"));
    assert_eq!(&geist.body[..4], b"wOF2");

    let harmony = h
        .get("/admin/assets/harmonyos-sans-sc-regular.woff2", None)
        .await;
    assert_eq!(harmony.status, StatusCode::OK);
    assert_eq!(harmony.header("content-type"), Some("font/woff2"));
    assert_eq!(&harmony.body[..4], b"wOF2");
    assert!(harmony.body.len() > 1_000_000);

    // 三档中文字重都随二进制分发
    for name in [
        "harmonyos-sans-sc-medium.woff2",
        "harmonyos-sans-sc-bold.woff2",
    ] {
        let font = h.get(&format!("/admin/assets/{name}"), None).await;
        assert_eq!(font.status, StatusCode::OK);
        assert_eq!(&font.body[..4], b"wOF2");
    }

    assert_eq!(
        h.get("/admin/assets/nope.png", None).await.status,
        StatusCode::NOT_FOUND
    );

    // /admin 重定向到 /admin/
    let redirect = h.get("/admin", None).await;
    assert_eq!(redirect.status, StatusCode::FOUND);
    assert_eq!(redirect.header("location"), Some("/admin/"));

    let status = h.admin_get("/admin/api/status").await;
    assert_eq!(status.status, StatusCode::OK);
    assert_eq!(status.json()["openAccess"], Value::Bool(false));
    assert_eq!(status.json()["userCount"], Value::from(2));

    // 尚未同步过任何文件的账号：命名空间根不存在时返回空列表，而不是 403
    let files = h.admin_get("/admin/api/files?path=").await;
    assert_eq!(files.status, StatusCode::OK);
    assert_eq!(files.json()["entries"], Value::Array(Vec::new()));

    // 健康检查免鉴权
    assert_eq!(h.get("/healthz", None).await.status, StatusCode::OK);
}

#[tokio::test]
async fn admin_api_requires_admin() {
    let h = Harness::new(&[("admin", ADMIN, true), ("plain", "userpass12", false)]);

    assert_eq!(
        h.get("/admin/api/users", None).await.status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        h.get("/admin/api/users", Some(&basic("plain", "userpass12")))
            .await
            .status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        h.get("/admin/api/users", Some(&basic("admin", "wrong")))
            .await
            .status,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn user_crud_lifecycle() {
    let h = Harness::new(&[("admin", ADMIN, true)]);

    // 建号
    let create = h
        .admin_json(
            Method::POST,
            "/admin/api/users",
            r#"{"name":"newuser","password":"6+chars!","admin":false}"#,
        )
        .await;
    assert_eq!(create.status, StatusCode::CREATED);

    // 列表含新用户
    let list = h.admin_get("/admin/api/users").await;
    assert!(
        list.json()
            .as_array()
            .unwrap()
            .iter()
            .any(|u| u["name"] == "newuser")
    );

    // 新用户可登录 WebDAV（per-user 目录出现）
    let put = h
        .req(
            Method::PUT,
            "/dav/live/settings.json",
            Some(&basic("newuser", "6+chars!")),
            Some("x"),
        )
        .await;
    assert_eq!(put.status, StatusCode::CREATED);
    assert!(h.root.join("newuser/live/settings.json").is_file());

    // 重置密码生效、旧密码失效
    let reset = h
        .admin_json(
            Method::PUT,
            "/admin/api/users/newuser/password",
            r#"{"password":"fresh-pass-9"}"#,
        )
        .await;
    assert_eq!(reset.status, StatusCode::OK);
    assert_eq!(
        h.get("/dav/x", Some(&basic("newuser", "6+chars!")))
            .await
            .status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        h.get("/dav/x", Some(&basic("newuser", "fresh-pass-9")))
            .await
            .status,
        StatusCode::NOT_FOUND
    );

    // 删号
    let del = h
        .req(
            Method::DELETE,
            "/admin/api/users/newuser",
            Some(&basic("admin", ADMIN)),
            None,
        )
        .await;
    assert_eq!(del.status, StatusCode::OK);
    assert_eq!(
        h.get("/dav/x", Some(&basic("newuser", "fresh-pass-9")))
            .await
            .status,
        StatusCode::UNAUTHORIZED
    );

    // 不能删自己
    let self_del = h
        .req(
            Method::DELETE,
            "/admin/api/users/admin",
            Some(&basic("admin", ADMIN)),
            None,
        )
        .await;
    assert_eq!(self_del.status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn weak_password_rejected() {
    let h = Harness::new(&[("admin", ADMIN, true)]);
    let res = h
        .admin_json(
            Method::POST,
            "/admin/api/users",
            r#"{"name":"victim","password":"123"}"#,
        )
        .await;
    assert_eq!(res.status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn first_run_setup_creates_admin_once() {
    let h = Harness::new(&[]);

    // 空电台：未鉴权也能读到 openAccess 状态（前端据此显示注册页）
    let status = h.get("/admin/api/status", None).await;
    assert_eq!(status.status, StatusCode::OK);
    assert_eq!(status.json()["openAccess"], Value::from(true));

    // 首次注册成功，固定创建管理员
    let res = h
        .req(
            Method::POST,
            "/admin/api/setup",
            None,
            Some(r#"{"name":"root","password":"rootpass1"}"#),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED);
    assert_eq!(res.json()["name"], Value::from("root"));
    assert_eq!(res.json()["admin"], Value::from(true));

    // 注册后开放模式关闭：未鉴权 401，新账号可登录
    let status = h.get("/admin/api/status", None).await;
    assert_eq!(status.status, StatusCode::UNAUTHORIZED);
    let status = h
        .get("/admin/api/status", Some(&basic("root", "rootpass1")))
        .await;
    assert_eq!(status.status, StatusCode::OK);
    assert_eq!(status.json()["openAccess"], Value::from(false));

    // 已有用户后再次注册 → 409
    let res = h
        .req(
            Method::POST,
            "/admin/api/setup",
            None,
            Some(r#"{"name":"other","password":"otherpass1"}"#),
        )
        .await;
    assert_eq!(res.status, StatusCode::CONFLICT);

    // 密码过短 / 用户名非法 → 400
    let fresh = Harness::new(&[]);
    let short = fresh
        .req(
            Method::POST,
            "/admin/api/setup",
            None,
            Some(r#"{"name":"root","password":"123"}"#),
        )
        .await;
    assert_eq!(short.status, StatusCode::BAD_REQUEST);
    let bad_name = fresh
        .req(
            Method::POST,
            "/admin/api/setup",
            None,
            Some(r#"{"name":"../evil","password":"rootpass1"}"#),
        )
        .await;
    assert_eq!(bad_name.status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn config_get_and_put_persists_to_file() {
    let h = Harness::with(
        &[("admin", ADMIN, true)],
        "data",
        Some(r#"{"host":"127.0.0.1","port":19080,"adminUser":"keepme","unknown":"preserve"}"#),
    );

    let got = h.admin_get("/admin/api/config").await;
    assert_eq!(got.status, StatusCode::OK);
    assert_eq!(got.json()["mount"], Value::from("/dav"));
    // 敏感引导字段不暴露给配置端点
    let text = got.text();
    assert!(!text.contains("adminUser") && !text.contains("adminPassword"));

    let put = h
        .admin_json(
            Method::PUT,
            "/admin/api/config",
            r#"{"host":"0.0.0.0","port":19181,"mount":"/webdav"}"#,
        )
        .await;
    assert_eq!(put.status, StatusCode::OK);
    let saved = std::fs::read_to_string(&h.cfg_file).unwrap();
    assert!(
        saved.contains("\"host\": \"0.0.0.0\"") || saved.contains("\"host\":\"0.0.0.0\""),
        "{saved}"
    );
    // 合并写回：API 不管理的字段必须原样保留
    assert!(
        saved.contains("adminUser") && saved.contains("preserve"),
        "{saved}"
    );

    // 校验
    assert_eq!(
        h.admin_json(Method::PUT, "/admin/api/config", r#"{"port":99999}"#)
            .await
            .status,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        h.admin_json(
            Method::PUT,
            "/admin/api/config",
            r#"{"mount":"/webdav","adminMount":"/webdav"}"#
        )
        .await
        .status,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        h.req(
            Method::PUT,
            "/admin/api/config",
            None,
            Some(r#"{"port":2}"#)
        )
        .await
        .status,
        StatusCode::UNAUTHORIZED
    );
    // 校验失败的请求不得污染配置文件
    assert!(
        std::fs::read_to_string(&h.cfg_file)
            .unwrap()
            .contains("preserve")
    );
}

#[tokio::test]
async fn status_exposes_lan_urls() {
    let h = Harness::new(&[("admin", ADMIN, true)]);
    let status = h.admin_get("/admin/api/status").await;
    let lans = status.json()["lanUrls"].as_array().cloned().unwrap();
    assert!(!lans.is_empty());
    for url in lans {
        let url = url.as_str().unwrap();
        assert!(url.starts_with("http://") && url.ends_with("/dav"), "{url}");
    }
}

#[tokio::test]
async fn config_put_root_hot_switches_and_migrates_data() {
    let h = Harness::with(&[("admin", ADMIN, true)], "data-a", None);
    let root_a = h.root.clone();
    let root_b = h.dir.path().join("data-b");

    // 先写一份数据到旧根
    let put1 = h
        .req(
            Method::PUT,
            "/dav/live/settings.json",
            Some(&basic("admin", ADMIN)),
            Some("hello-old-root"),
        )
        .await;
    let old_file = root_a.join("admin/live/settings.json");
    assert!(
        old_file.is_file(),
        "PUT1 status={} body={} exists={}:{}",
        put1.status,
        put1.text(),
        old_file.display(),
        old_file.is_file()
    );

    // 只改 root：即时切换 + 自动搬迁，不需要重启
    let body = serde_json::json!({ "root": root_b.display().to_string() }).to_string();
    let put = h.admin_json(Method::PUT, "/admin/api/config", &body).await;
    assert_eq!(put.status, StatusCode::OK, "{}", put.text());
    assert_eq!(put.json()["rootChanged"], Value::Bool(true));
    assert_eq!(put.json()["restartRequired"], Value::Bool(false));

    // 数据整体搬到新根（旧根清空），此后新写入也落新根
    let new_file = root_b.join("admin/live/settings.json");
    assert!(new_file.is_file());
    assert_eq!(
        std::fs::read_to_string(&new_file).unwrap(),
        "hello-old-root"
    );
    assert!(!old_file.exists());
    assert!(std::fs::read_dir(&root_a).unwrap().next().is_none());

    h.req(
        Method::PUT,
        "/dav/live/manifest.json",
        Some(&basic("admin", ADMIN)),
        Some("{}"),
    )
    .await;
    assert!(root_b.join("admin/live/manifest.json").is_file());

    // status / config / 配置文件 全部反映新路径
    let norm = |s: &str| s.replace('\\', "/").to_lowercase();
    let status = h.admin_get("/admin/api/status").await;
    assert!(norm(status.json()["root"].as_str().unwrap()).ends_with("data-b"));
    let cfg = h.admin_get("/admin/api/config").await;
    assert!(norm(cfg.json()["root"].as_str().unwrap()).ends_with("data-b"));
    assert!(norm(&std::fs::read_to_string(&h.cfg_file).unwrap()).contains("data-b"));

    // 拒绝：目标目录非空（防误覆盖/混数据），且不切换
    let dir_d = h.dir.path().join("data-d");
    std::fs::create_dir_all(&dir_d).unwrap();
    std::fs::write(dir_d.join("stale"), "x").unwrap();
    let body = serde_json::json!({ "root": dir_d.display().to_string() }).to_string();
    let bad_target = h.admin_json(Method::PUT, "/admin/api/config", &body).await;
    assert_eq!(bad_target.status, StatusCode::BAD_REQUEST);
    assert!(
        bad_target.text().contains("not empty"),
        "{}",
        bad_target.text()
    );

    // 拒绝：新根位于旧根内（迁移会自嵌套）
    let nested = root_b.join("nested");
    let body = serde_json::json!({ "root": nested.display().to_string() }).to_string();
    let nested_resp = h.admin_json(Method::PUT, "/admin/api/config", &body).await;
    assert_eq!(nested_resp.status, StatusCode::BAD_REQUEST);
    assert!(
        nested_resp.text().contains("inside"),
        "{}",
        nested_resp.text()
    );

    // 两次拒绝后存储仍在 rootB
    h.req(
        Method::PUT,
        "/dav/live/after.json",
        Some(&basic("admin", ADMIN)),
        Some("still-b"),
    )
    .await;
    assert!(root_b.join("admin/live/after.json").is_file());
}

#[tokio::test]
async fn files_browser_scoped_to_caller_with_download_and_traversal_guard() {
    let h = Harness::new(&[("admin", ADMIN, true), ("plain", "userpass12", false)]);

    h.req(
        Method::PUT,
        "/dav/live/settings.json",
        Some(&basic("admin", ADMIN)),
        Some("admin-data"),
    )
    .await;
    h.req(
        Method::PUT,
        "/dav/live/other.txt",
        Some(&basic("plain", "userpass12")),
        Some("plain-private"),
    )
    .await;

    let list = h.admin_get("/admin/api/files?path=live").await;
    assert_eq!(list.status, StatusCode::OK);
    let names: Vec<String> = list.json()["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["name"].as_str().unwrap().to_string())
        .collect();
    assert!(names.contains(&"settings.json".to_string()), "{names:?}");
    assert!(!names.contains(&"other.txt".to_string()), "{names:?}");

    let dl = h
        .admin_get("/admin/api/files/download?path=live/settings.json")
        .await;
    assert_eq!(dl.status, StatusCode::OK);
    assert_eq!(dl.text(), "admin-data");
    assert!(
        dl.header("content-disposition")
            .unwrap()
            .contains("settings.json")
    );

    // 越界（逃逸出自己命名空间）一律 403
    assert_eq!(
        h.admin_get("/admin/api/files?path=../../plain/live")
            .await
            .status,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        h.admin_get("/admin/api/files/download?path=../../plain/live/other.txt")
            .await
            .status,
        StatusCode::FORBIDDEN
    );

    // 普通用户进不了文件页 API
    assert_eq!(
        h.get(
            "/admin/api/files?path=",
            Some(&basic("plain", "userpass12"))
        )
        .await
        .status,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn server_dir_browse_for_settings_folder_picker() {
    let h = Harness::new(&[("admin", ADMIN, true)]);
    let dir = h.dir.path().join("browse-src");
    std::fs::create_dir_all(dir.join("sub1")).unwrap();
    std::fs::create_dir_all(dir.join("sub2")).unwrap();
    std::fs::write(dir.join("afile.txt"), "x").unwrap();

    let uri = format!(
        "/admin/api/browse?path={}",
        urlencode(&dir.display().to_string())
    );
    let list = h.admin_get(&uri).await;
    assert_eq!(list.status, StatusCode::OK);
    let names: Vec<String> = list.json()["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["name"].as_str().unwrap().to_string())
        .collect();
    assert!(names.contains(&"sub1".to_string()) && names.contains(&"sub2".to_string()));
    assert!(!names.contains(&"afile.txt".to_string()));
    assert_eq!(
        list.json()["path"],
        Value::from(dir.canonicalize().unwrap().display().to_string())
    );

    // 空 path = 磁盘根列表（Windows 至少 C:\）
    let roots = h.admin_get("/admin/api/browse").await;
    assert!(!roots.json()["entries"].as_array().unwrap().is_empty());

    let bad = h
        .admin_get(&format!(
            "/admin/api/browse?path={}",
            urlencode(&format!("{}\\no-such-dir", dir.display()))
        ))
        .await;
    assert_eq!(bad.status, StatusCode::NOT_FOUND);
    assert_eq!(
        h.get("/admin/api/browse", Some(&basic("plain", "userpass12")))
            .await
            .status,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn logs_reflect_write_operations() {
    let h = Harness::new(&[("admin", ADMIN, true)]);
    h.req(
        Method::PUT,
        "/dav/live/settings.json",
        Some(&basic("admin", ADMIN)),
        Some("hello-logs"),
    )
    .await;

    let logs = h.admin_get("/admin/api/logs?limit=10").await;
    assert_eq!(logs.status, StatusCode::OK);
    let found = logs.json()["entries"]
        .as_array()
        .unwrap()
        .iter()
        .any(|e| e["method"] == "PUT" && e["path"] == "live/settings.json");
    assert!(found, "{}", logs.text());
}

#[tokio::test]
async fn tokens_issue_use_list_and_revoke() {
    let h = Harness::new(&[("admin", ADMIN, true), ("plain", "userpass12", false)]);

    // 签发
    let issue = h
        .admin_json(
            Method::POST,
            "/admin/api/tokens",
            r#"{"user":"plain","label":"desktop"}"#,
        )
        .await;
    assert_eq!(issue.status, StatusCode::CREATED);
    let issued = issue.json();
    let token = issued["token"].as_str().unwrap().to_string();
    let id = issued["id"].as_str().unwrap().to_string();
    assert!(token.starts_with("lw_"));
    assert_eq!(issued["user"], "plain");

    // 终端 Bearer 可用（GET 缺失文件 → 404 说明鉴权通过）
    assert_eq!(
        h.get("/dav/live/nope.json", Some(&bearer(&token)))
            .await
            .status,
        StatusCode::NOT_FOUND
    );

    // 列表带明文，便于管理端直接复制到终端账号页；仍不含哈希
    let list = h.admin_get("/admin/api/tokens").await;
    assert_eq!(list.status, StatusCode::OK);
    let text = list.text();
    assert!(text.contains(&id) && text.contains("desktop"));
    assert!(text.contains(&token), "token plaintext missing: {text}");
    assert!(
        !text.contains(&station_server::tokens::hash_token(&token)),
        "token hash leaked: {text}"
    );

    // 吊销后立即失效
    let revoke = h
        .req(
            Method::DELETE,
            &format!("/admin/api/tokens/{id}"),
            Some(&basic("admin", ADMIN)),
            None,
        )
        .await;
    assert_eq!(revoke.status, StatusCode::OK);
    assert_eq!(
        h.get("/dav/live/nope.json", Some(&bearer(&token)))
            .await
            .status,
        StatusCode::UNAUTHORIZED
    );

    // 不存在用户不能签发；普通用户不能进管理 API
    assert_eq!(
        h.admin_json(
            Method::POST,
            "/admin/api/tokens",
            r#"{"user":"ghost","label":""}"#
        )
        .await
        .status,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        h.get("/admin/api/tokens", Some(&basic("plain", "userpass12")))
            .await
            .status,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn ai_engine_providers_and_settings_are_per_user() {
    let h = Harness::new(&[
        ("admin", ADMIN, true),
        ("plain", "userpass12", false),
        ("other", "otherpass12", false),
    ]);

    // 新增 provider：key 只回 hasKey，不回明文。
    let create = h
        .admin_json(
            Method::POST,
            "/admin/api/ai/providers?user=plain",
            r#"{"name":"OpenAI","kind":"openai","baseUrl":"https://api.openai.com/v1",
                "apiKey":"sk-test-secret","models":[{"modelId":"gpt-4o","displayName":"GPT-4o"}]}"#,
        )
        .await;
    assert_eq!(create.status, StatusCode::CREATED, "{}", create.text());
    let created = create.json();
    let id = created["id"].as_str().unwrap().to_string();
    let model_id = created["models"][0]["id"].as_str().unwrap().to_string();
    assert_eq!(created["hasKey"], Value::Bool(true));
    assert_eq!(created["capabilities"][0], Value::from("chat"));
    assert!(!create.text().contains("sk-test-secret"));

    // 列表按账号隔离。
    let list = h.admin_get("/admin/api/ai/providers?user=plain").await;
    assert_eq!(list.status, StatusCode::OK);
    assert_eq!(list.json()["providers"].as_array().unwrap().len(), 1);
    let other = h.admin_get("/admin/api/ai/providers?user=other").await;
    assert_eq!(other.status, StatusCode::OK);
    assert_eq!(other.json()["providers"], Value::Array(Vec::new()));

    // 打开设置页会创建账号引擎；settings.json 只含无 key 投影。
    let settings = h.admin_get("/admin/api/ai/settings?user=plain").await;
    assert_eq!(settings.status, StatusCode::OK);
    let settings_file = h.dir.path().join("engine/plain/settings.json");
    let text = std::fs::read_to_string(&settings_file).unwrap();
    assert!(text.contains(&id), "{text}");
    assert!(text.contains("\"apiKey\": \"\""), "{text}");
    assert!(!text.contains("sk-test-secret"), "{text}");

    // 默认模型 / 提示词 patch 生效。
    let patch = h
        .admin_json(
            Method::PUT,
            "/admin/api/ai/settings?user=plain",
            &format!(
                r#"{{"chatModelId":"{model_id}","fastModelId":"{model_id}",
                    "enableAutoTitle":false,"enableSuggestion":true,
                    "fastModelReasoningLevel":"low","titlePrompt":"custom title prompt"}}"#
            ),
        )
        .await;
    assert_eq!(patch.status, StatusCode::OK, "{}", patch.text());
    assert_eq!(patch.json()["chatModelId"], Value::from(model_id.clone()));
    assert_eq!(patch.json()["enableAutoTitle"], Value::Bool(false));
    assert_eq!(patch.json()["fastModelReasoningLevel"], Value::from("low"));
    assert_eq!(
        patch.json()["titlePrompt"],
        Value::from("custom title prompt")
    );

    // 非白名单字段（providers 真源在 /v1/providers）拒绝。
    let reserved = h
        .admin_json(
            Method::PUT,
            "/admin/api/ai/settings?user=plain",
            r#"{"providers":[]}"#,
        )
        .await;
    assert_eq!(reserved.status, StatusCode::BAD_REQUEST);
    let bad_level = h
        .admin_json(
            Method::PUT,
            "/admin/api/ai/settings?user=plain",
            r#"{"fastModelReasoningLevel":"turbo"}"#,
        )
        .await;
    assert_eq!(bad_level.status, StatusCode::BAD_REQUEST);

    // 修改保留 key（apiKey 缺省 = 不变）。
    let update = h
        .admin_json(
            Method::PUT,
            &format!("/admin/api/ai/providers/{id}?user=plain"),
            r#"{"name":"Renamed"}"#,
        )
        .await;
    assert_eq!(update.status, StatusCode::OK, "{}", update.text());
    assert_eq!(update.json()["name"], Value::from("Renamed"));
    assert_eq!(update.json()["hasKey"], Value::Bool(true));

    // 删除后投影同步移除。
    let del = h
        .req(
            Method::DELETE,
            &format!("/admin/api/ai/providers/{id}?user=plain"),
            Some(&basic("admin", ADMIN)),
            None,
        )
        .await;
    assert_eq!(del.status, StatusCode::OK);
    let list = h.admin_get("/admin/api/ai/providers?user=plain").await;
    assert_eq!(list.json()["providers"], Value::Array(Vec::new()));
    let text = std::fs::read_to_string(&settings_file).unwrap();
    assert!(!text.contains(&id), "{text}");

    // 参数 / 权限校验。
    assert_eq!(
        h.admin_get("/admin/api/ai/providers?user=ghost")
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        h.admin_get("/admin/api/ai/providers").await.status,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        h.get(
            "/admin/api/ai/providers?user=plain",
            Some(&basic("plain", "userpass12"))
        )
        .await
        .status,
        StatusCode::UNAUTHORIZED
    );
}

fn urlencode(text: &str) -> String {
    use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
    utf8_percent_encode(text, NON_ALPHANUMERIC).to_string()
}
