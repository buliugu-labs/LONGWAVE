//! WebDAV 黑盒协议测试（从 Kotlin 参照实现 `WebDavProtocolTest.kt` 逐条移植）。
//!
//! 对齐 docs/LIVE_SYNC_PROTOCOL.md 的服务器侧要求：
//! 鉴权 / 路径防护 / manifest 原子写（PUT tmp + MOVE）/ per-user 隔离 /
//! 条件写（If-Match）/ 条件读（If-None-Match → 304）/ PROPFIND 枚举 / 删除传播。

use std::path::PathBuf;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{HeaderMap, Method, Request, StatusCode};
use base64::Engine as _;
use http_body_util::BodyExt;
use station_server::AppState;
use station_server::access_log::SyncAccessLog;
use station_server::dav::DavService;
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

    fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).and_then(|v| v.to_str().ok())
    }
}

struct Harness {
    _dir: TempDir,
    router: Router,
    root: PathBuf,
    #[allow(dead_code)]
    users: Arc<UserStore>,
    tokens: Arc<TokenStore>,
}

impl Harness {
    fn new(users: &[(&str, &str, bool)]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("data");
        std::fs::create_dir_all(&root).unwrap();

        let store = Arc::new(UserStore::load(dir.path().join("users.json")).unwrap());
        for (name, pass, admin) in users {
            store.upsert(name, pass, *admin).unwrap();
        }
        let tokens = Arc::new(TokenStore::load(dir.path().join("tokens.json")).unwrap());
        let log = Arc::new(SyncAccessLog::new(""));
        let storage = Arc::new(StorageRoot::new(&root));
        let dav = Arc::new(DavService::new(
            "/dav",
            store.clone(),
            tokens.clone(),
            log,
            storage,
        ));

        Self {
            _dir: dir,
            router: station_server::app(AppState {
                dav,
                admin: None,
                ai: None,
            }),
            root,
            users: store,
            tokens,
        }
    }

    async fn req(
        &self,
        method: Method,
        uri: &str,
        headers: &[(&str, String)],
        body: &[u8],
    ) -> Reply {
        let mut builder = Request::builder().method(method).uri(uri);
        for (name, value) in headers {
            builder = builder.header(*name, value);
        }
        let request = builder.body(Body::from(body.to_vec())).unwrap();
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

    async fn get(&self, uri: &str, auth: &str) -> Reply {
        self.req(Method::GET, uri, &[("Authorization", auth.into())], b"")
            .await
    }

    async fn put(&self, uri: &str, auth: &str, body: &[u8]) -> Reply {
        self.req(Method::PUT, uri, &[("Authorization", auth.into())], body)
            .await
    }

    async fn delete(&self, uri: &str, auth: &str) -> Reply {
        self.req(Method::DELETE, uri, &[("Authorization", auth.into())], b"")
            .await
    }
}

fn basic(user: &str, pass: &str) -> String {
    format!(
        "Basic {}",
        base64::engine::general_purpose::STANDARD.encode(format!("{user}:{pass}"))
    )
}

fn propfind() -> Method {
    Method::from_bytes(b"PROPFIND").unwrap()
}

fn mkcol() -> Method {
    Method::from_bytes(b"MKCOL").unwrap()
}

fn move_method() -> Method {
    Method::from_bytes(b"MOVE").unwrap()
}

fn auth_rikka() -> String {
    basic("rikka", "secret123")
}

fn auth_other() -> String {
    basic("other", "otherpass1")
}

// ---------------------------------------------------------------------------
// 用例
// ---------------------------------------------------------------------------

#[tokio::test]
async fn open_mode_allows_anonymous_roundtrip() {
    let h = Harness::new(&[]);
    let mk = h.req(mkcol(), "/dav/live", &[], b"").await;
    assert_eq!(mk.status, StatusCode::CREATED);

    let put = h
        .put(
            "/dav/live/manifest.json",
            "",
            br#"{"version":1,"revision":1}"#,
        )
        .await;
    assert_eq!(put.status, StatusCode::CREATED);

    let overwrite = h
        .put(
            "/dav/live/manifest.json",
            "",
            br#"{"version":1,"revision":2}"#,
        )
        .await;
    assert_eq!(overwrite.status, StatusCode::NO_CONTENT);

    let get = h.get("/dav/live/manifest.json", "").await;
    assert_eq!(get.status, StatusCode::OK);
    assert!(get.text().contains(r#""revision":2"#));
}

#[tokio::test]
async fn auth_required_and_basic_works() {
    let h = Harness::new(&[("rikka", "secret123", true), ("other", "otherpass1", false)]);

    let anon = h.get("/dav/live/manifest.json", "").await;
    assert_eq!(anon.status, StatusCode::UNAUTHORIZED);
    assert!(
        anon.header("WWW-Authenticate")
            .unwrap_or("")
            .contains("Basic")
    );

    let bad = h
        .get("/dav/live/manifest.json", &basic("rikka", "wrong"))
        .await;
    assert_eq!(bad.status, StatusCode::UNAUTHORIZED);

    let ok = h.get("/dav/anything", &auth_rikka()).await;
    assert_eq!(ok.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn path_traversal_rejected() {
    let h = Harness::new(&[("rikka", "secret123", true)]);
    // 在 root 外放一个哨兵文件；三种穿越写法都不得让它可读
    let secret = h.root.parent().unwrap().join("secret.txt");
    std::fs::write(&secret, "top secret").unwrap();

    let variants = [
        "/dav/%2e%2e/secret.txt",           // 编码的点段
        "/dav/live%2F..%2F..%2Fsecret.txt", // 编码斜杠 + 点段
        "/dav/live/../../secret.txt",       // 明文点段
        "/dav/live/%5c..%5csecret.txt",     // Windows 反斜杠
    ];
    for variant in variants {
        let res = h.get(variant, &auth_rikka()).await;
        assert!(
            matches!(
                res.status,
                StatusCode::FORBIDDEN | StatusCode::NOT_FOUND | StatusCode::BAD_REQUEST
            ),
            "variant {variant} got {}",
            res.status
        );
        assert!(
            !res.text().contains("top secret"),
            "sentinel leaked via {variant}"
        );
    }
    assert!(secret.exists());
}

#[tokio::test]
async fn manifest_atomic_write_put_tmp_then_move() {
    let h = Harness::new(&[("rikka", "secret123", true)]);
    let auth = auth_rikka();

    h.put("/dav/live/manifest.json.tmp-rikka-1", &auth, b"rev-1")
        .await;
    let move1 = h
        .req(
            move_method(),
            "/dav/live/manifest.json.tmp-rikka-1",
            &[
                ("Authorization", auth.clone()),
                (
                    "Destination",
                    "http://localhost/dav/live/manifest.json".into(),
                ),
            ],
            b"",
        )
        .await;
    assert_eq!(move1.status, StatusCode::CREATED);
    assert_eq!(
        h.get("/dav/live/manifest.json", &auth).await.text(),
        "rev-1"
    );
    // tmp 已被搬走
    assert_eq!(
        h.get("/dav/live/manifest.json.tmp-rikka-1", &auth)
            .await
            .status,
        StatusCode::NOT_FOUND
    );

    // 第二次覆盖（manifest 原子写依赖覆盖语义）
    h.put("/dav/live/manifest.json.tmp-rikka-2", &auth, b"rev-2")
        .await;
    let move2 = h
        .req(
            move_method(),
            "/dav/live/manifest.json.tmp-rikka-2",
            &[
                ("Authorization", auth.clone()),
                (
                    "Destination",
                    "http://localhost/dav/live/manifest.json".into(),
                ),
            ],
            b"",
        )
        .await;
    assert_eq!(move2.status, StatusCode::CREATED);
    assert_eq!(
        h.get("/dav/live/manifest.json", &auth).await.text(),
        "rev-2"
    );
}

#[tokio::test]
async fn per_user_isolation() {
    let h = Harness::new(&[("rikka", "secret123", true), ("other", "otherpass1", false)]);

    h.put("/dav/live/settings.json", &auth_rikka(), b"rikka-data")
        .await;
    h.put("/dav/live/settings.json", &auth_other(), b"other-data")
        .await;

    assert_eq!(
        h.get("/dav/live/settings.json", &auth_rikka()).await.text(),
        "rikka-data"
    );
    assert_eq!(
        h.get("/dav/live/settings.json", &auth_other()).await.text(),
        "other-data"
    );
    // 磁盘布局：各自目录，互不可见
    assert_eq!(
        std::fs::read_to_string(h.root.join("rikka/live/settings.json")).unwrap(),
        "rikka-data"
    );
    assert_eq!(
        std::fs::read_to_string(h.root.join("other/live/settings.json")).unwrap(),
        "other-data"
    );
}

#[tokio::test]
async fn conditional_get_and_put() {
    let h = Harness::new(&[("rikka", "secret123", true)]);
    let auth = auth_rikka();

    h.put("/dav/live/conversations/a.json", &auth, b"v1").await;

    let etag = h
        .get("/dav/live/conversations/a.json", &auth)
        .await
        .header("ETag")
        .unwrap()
        .to_string();
    assert!(etag.starts_with('"'));

    // If-None-Match 命中 → 304
    let not_mod = h
        .req(
            Method::GET,
            "/dav/live/conversations/a.json",
            &[
                ("Authorization", auth.clone()),
                ("If-None-Match", etag.clone()),
            ],
            b"",
        )
        .await;
    assert_eq!(not_mod.status, StatusCode::NOT_MODIFIED);

    // If-Match 过期 → 412（服务器侧 manifest 双保险）
    let conflict = h
        .req(
            Method::PUT,
            "/dav/live/conversations/a.json",
            &[
                ("Authorization", auth.clone()),
                ("If-Match", "\"deadbeef-0\"".into()),
            ],
            b"v2",
        )
        .await;
    assert_eq!(conflict.status, StatusCode::PRECONDITION_FAILED);

    // If-Match 当前值 → 成功
    let ok = h
        .req(
            Method::PUT,
            "/dav/live/conversations/a.json",
            &[("Authorization", auth.clone()), ("If-Match", etag)],
            b"v2",
        )
        .await;
    assert_eq!(ok.status, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn propfind_depth1_and_delete() {
    let h = Harness::new(&[("rikka", "secret123", true)]);
    let auth = auth_rikka();

    h.put("/dav/live/conversations/a.json", &auth, b"aa").await;
    h.put("/dav/live/conversations/b.json", &auth, b"bbbb")
        .await;

    let pf = h
        .req(
            propfind(),
            "/dav/live/conversations",
            &[("Authorization", auth.clone()), ("Depth", "1".into())],
            b"",
        )
        .await;
    assert_eq!(pf.status, StatusCode::MULTI_STATUS);
    let xml = pf.text();
    assert!(xml.contains("a.json") && xml.contains("b.json"));
    assert!(xml.contains("getcontentlength") && xml.contains("getetag"));

    let del = h.delete("/dav/live/conversations/b.json", &auth).await;
    assert_eq!(del.status, StatusCode::NO_CONTENT);
    // 幂等靠客户端侧吞 404，服务器如实回 404
    assert_eq!(
        h.delete("/dav/live/conversations/b.json", &auth)
            .await
            .status,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn put_auto_mkdirs_deep_path() {
    let h = Harness::new(&[("rikka", "secret123", true)]);
    let auth = auth_rikka();

    let res = h
        .put("/dav/live/files/upload/deep/a/b/c.png", &auth, &[1, 2, 3])
        .await;
    assert_eq!(res.status, StatusCode::CREATED);
    assert_eq!(
        h.get("/dav/live/files/upload/deep/a/b/c.png", &auth)
            .await
            .status,
        StatusCode::OK
    );
}

#[tokio::test]
async fn range_single_and_clamped() {
    let h = Harness::new(&[("rikka", "secret123", true)]);
    let auth = auth_rikka();
    h.put("/dav/live/f.json", &auth, b"0123456789").await;

    let res = h
        .req(
            Method::GET,
            "/dav/live/f.json",
            &[
                ("Authorization", auth.clone()),
                ("Range", "bytes=2-5".into()),
            ],
            b"",
        )
        .await;
    assert_eq!(res.status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(
        res.header("Content-Range")
            .unwrap()
            .strip_prefix("bytes ")
            .unwrap(),
        "2-5/10"
    );
    assert_eq!(res.text(), "2345");

    // RFC 7233：终点越界钳制，起点越界才 416
    let clamped = h
        .req(
            Method::GET,
            "/dav/live/f.json",
            &[
                ("Authorization", auth.clone()),
                ("Range", "bytes=5-99".into()),
            ],
            b"",
        )
        .await;
    assert_eq!(clamped.status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(
        clamped
            .header("Content-Range")
            .unwrap()
            .strip_prefix("bytes ")
            .unwrap(),
        "5-9/10"
    );

    let unsat = h
        .req(
            Method::GET,
            "/dav/live/f.json",
            &[
                ("Authorization", auth.clone()),
                ("Range", "bytes=99-".into()),
            ],
            b"",
        )
        .await;
    assert_eq!(unsat.status, StatusCode::RANGE_NOT_SATISFIABLE);
}

#[tokio::test]
async fn options_is_anonymous_and_advertises_dav() {
    let h = Harness::new(&[("rikka", "secret123", true)]);
    let res = h.req(Method::OPTIONS, "/dav/live", &[], b"").await;
    assert_eq!(res.status, StatusCode::OK);
    assert_eq!(res.header("DAV"), Some("1"));
    assert!(res.header("Allow").unwrap().contains("PROPFIND"));
}

#[tokio::test]
async fn head_returns_headers_without_body() {
    let h = Harness::new(&[("rikka", "secret123", true)]);
    let auth = auth_rikka();
    h.put("/dav/live/settings.json", &auth, b"0123456789").await;

    let res = h
        .req(
            Method::HEAD,
            "/dav/live/settings.json",
            &[("Authorization", auth)],
            b"",
        )
        .await;
    assert_eq!(res.status, StatusCode::OK);
    assert!(res.header("ETag").is_some());
    assert!(res.body.is_empty());
}

#[tokio::test]
async fn bearer_token_works_and_revocation_is_immediate() {
    let h = Harness::new(&[("rikka", "secret123", true)]);
    let entry = h.tokens.add("rikka", "lw_test_token", "desktop").unwrap();
    let bearer = "Bearer lw_test_token".to_string();

    let put = h
        .put("/dav/live/settings.json", &bearer, b"via-bearer")
        .await;
    assert_eq!(put.status, StatusCode::CREATED);
    assert_eq!(
        h.get("/dav/live/settings.json", &bearer).await.text(),
        "via-bearer"
    );

    // 吊销后立即 401
    assert!(h.tokens.remove(&entry.id).unwrap());
    assert_eq!(
        h.get("/dav/live/settings.json", &bearer).await.status,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn bearer_token_for_deleted_user_is_invalid() {
    let h = Harness::new(&[("rikka", "secret123", true)]);
    h.tokens.add("ghost", "lw_ghost", "").unwrap();
    assert_eq!(
        h.get("/dav/live/x.json", "Bearer lw_ghost").await.status,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn move_respects_overwrite_f() {
    let h = Harness::new(&[("rikka", "secret123", true)]);
    let auth = auth_rikka();
    h.put("/dav/live/a.json", &auth, b"a").await;
    h.put("/dav/live/b.json", &auth, b"b").await;

    let res = h
        .req(
            move_method(),
            "/dav/live/a.json",
            &[
                ("Authorization", auth.clone()),
                ("Destination", "http://localhost/dav/live/b.json".into()),
                ("Overwrite", "F".into()),
            ],
            b"",
        )
        .await;
    assert_eq!(res.status, StatusCode::METHOD_NOT_ALLOWED);
    // 两边都还在
    assert_eq!(h.get("/dav/live/a.json", &auth).await.text(), "a");
    assert_eq!(h.get("/dav/live/b.json", &auth).await.text(), "b");
}

#[tokio::test]
async fn mkcol_existing_and_missing_parent() {
    let h = Harness::new(&[("rikka", "secret123", true)]);
    let auth = auth_rikka();

    assert_eq!(
        h.req(
            mkcol(),
            "/dav/live",
            &[("Authorization", auth.clone())],
            b""
        )
        .await
        .status,
        StatusCode::CREATED
    );
    // 已存在 → 405（客户端按幂等吞掉）
    assert_eq!(
        h.req(
            mkcol(),
            "/dav/live",
            &[("Authorization", auth.clone())],
            b""
        )
        .await
        .status,
        StatusCode::METHOD_NOT_ALLOWED
    );
    // 父目录缺失 → 409
    assert_eq!(
        h.req(
            mkcol(),
            "/dav/missing/child",
            &[("Authorization", auth.clone())],
            b""
        )
        .await
        .status,
        StatusCode::CONFLICT
    );
}

#[tokio::test]
async fn unsupported_method_returns_405() {
    let h = Harness::new(&[("rikka", "secret123", true)]);
    let res = h
        .req(
            Method::from_bytes(b"LOCK").unwrap(),
            "/dav/live/x",
            &[("Authorization", auth_rikka())],
            b"",
        )
        .await;
    assert_eq!(res.status, StatusCode::METHOD_NOT_ALLOWED);
}
