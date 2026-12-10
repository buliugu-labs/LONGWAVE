//! files/assets 端点字节级对拍：fixture = Kotlin 靶子 --serve-only 实录
//! （tests/fixtures/kotlin/files_recordings/）。
//! upload 成功响应含随机 uuid/自增 id → 结构断言；其余分支全部逐字节。
//! 本文件只做新测试（不改存量测试文件）。

use std::path::{Path, PathBuf};

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use lw_core::db::Db;
use lw_server::api::files::files_routes;
use lw_server::FilesState;
use serde_json::Value;
use tower::ServiceExt;

fn fixture_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/kotlin/files_recordings")
}

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(fixture_dir().join(name)).expect("fixture missing")
}

struct Env {
    router: axum::Router,
    db: Db,
    files_root: PathBuf,
    _dir: PathBuf, // 保活到测试结束（临时目录，不清理）
}

fn setup() -> Env {
    let dir = std::env::temp_dir().join(format!("lw-files-test-{}", uuid::Uuid::new_v4()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let db = Db::open(&dir.join("longwave.sqlite")).unwrap();
    let files_root = dir.join("files");
    let router = axum::Router::new().nest(
        "/api",
        files_routes().with_state(FilesState {
            db: db.clone(),
            files_root: files_root.clone(),
        }),
    );
    Env {
        router,
        db,
        files_root,
        _dir: dir,
    }
}

/// 用显式 id 灌 managed_files 行（回放录制里的 uuid 路径需要 id 稳定）
fn seed_managed(env: &Env, id: i64, rel: &str, display: &str, mime: &str, size: i64) {
    env.db
        .seed_managed_file(&lw_core::db::ManagedFileRow {
            id,
            folder: "upload".into(),
            relative_path: rel.into(),
            display_name: display.into(),
            mime_type: mime.into(),
            size_bytes: size,
            created_at: 1796000000000,
            updated_at: 1796000000000,
        })
        .unwrap();
}

async fn send_get(env: &Env, uri: &str) -> (StatusCode, Vec<u8>, Option<String>) {
    let req = Request::get(format!("http://localhost{uri}"))
        .body(Body::empty())
        .unwrap();
    let resp = env.router.clone().oneshot(req).await.unwrap();
    read_resp(resp).await
}
async fn send_delete(env: &Env, uri: &str) -> (StatusCode, Vec<u8>, Option<String>) {
    let req = Request::delete(format!("http://localhost{uri}"))
        .body(Body::empty())
        .unwrap();
    let resp = env.router.clone().oneshot(req).await.unwrap();
    read_resp(resp).await
}
async fn send_post(
    env: &Env,
    uri: &str,
    body: Vec<u8>,
    content_type: &str,
) -> (StatusCode, Vec<u8>, Option<String>) {
    let req = Request::post(format!("http://localhost{uri}"))
        .header("content-type", content_type)
        .body(Body::from(body))
        .unwrap();
    let resp = env.router.clone().oneshot(req).await.unwrap();
    read_resp(resp).await
}

async fn read_resp(resp: axum::response::Response) -> (StatusCode, Vec<u8>, Option<String>) {
    let status = resp.status();
    let ct = resp
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (status, bytes.to_vec(), ct)
}

const BOUNDARY: &str = "lwfx20261203a";

/// 复刻录制脚本的 multipart（parts = (name, filename?, content-type?, bytes)）
fn multipart_body(parts: &[(&str, Option<&str>, Option<&str>, &[u8])]) -> Vec<u8> {
    let mut body = Vec::new();
    for (name, filename, ctype, bytes) in parts {
        body.extend_from_slice(format!("--{BOUNDARY}\r\n").as_bytes());
        match filename {
            Some(f) => {
                body.extend_from_slice(
                    format!(
                        "Content-Disposition: form-data; name=\"{name}\"; filename=\"{f}\"\r\n"
                    )
                    .as_bytes(),
                );
                body.extend_from_slice(
                    format!(
                        "Content-Type: {}\r\n\r\n",
                        ctype.unwrap_or("application/octet-stream")
                    )
                    .as_bytes(),
                );
            }
            None => {
                body.extend_from_slice(
                    format!("Content-Disposition: form-data; name=\"{name}\"\r\n\r\n").as_bytes(),
                );
            }
        }
        body.extend_from_slice(bytes);
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("--{BOUNDARY}--\r\n").as_bytes());
    body
}

fn manifest() -> Value {
    serde_json::from_slice(&fixture("manifest.json")).unwrap()
}

// ---------------------------------------------------------------------------
// upload：成功响应结构（随机量） + 三个错误分支逐字节
// ---------------------------------------------------------------------------

#[tokio::test]
async fn upload_two_structural_and_error_bytes() {
    let env = setup();
    let payload = fixture("payload.png");
    let txt = b"hello files fixture";

    // 与录制同款三 part：png + txt + 非文件字段（必须被忽略）
    let body = multipart_body(&[
        ("files", Some("photo.png"), Some("image/png"), &payload),
        ("files", Some("note.txt"), Some("text/plain"), txt),
        ("extra", None, None, b"ignore-me"),
    ]);
    let (status, resp_body, ct) = send_post(
        &env,
        "/api/files/upload",
        body,
        &format!("multipart/form-data; boundary={BOUNDARY}"),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(
        ct.as_deref().map(|s| s.split(';').next().unwrap()),
        Some("application/json")
    );

    let v: Value = serde_json::from_slice(&resp_body).unwrap();
    let files = v["files"].as_array().unwrap();
    assert_eq!(files.len(), 2, "非文件 part 必须忽略：{v}");

    // 键序 = Kotlin data class 声明序（preserve_order 下可断言）
    let keys: Vec<&String> = files[0].as_object().unwrap().keys().collect();
    assert_eq!(keys, vec!["id", "url", "fileName", "mime", "size"]);

    let f0 = &files[0];
    assert!(f0["id"].is_i64());
    assert_eq!(f0["fileName"], "photo.png");
    assert_eq!(f0["mime"], "image/png");
    assert_eq!(f0["size"], 70);
    let url0 = f0["url"].as_str().unwrap();
    assert!(url0.starts_with("file:///"), "{url0}");
    let rel0 = url0.rsplit("/files/").next().unwrap().to_string();
    assert!(
        rel0.starts_with("upload/") && rel0.ends_with(".png"),
        "{rel0}"
    );
    // 磁盘落点与字节 = url 指向位置
    let disk = env.files_root.join(&rel0);
    assert!(disk.is_file(), "落盘缺失: {}", disk.display());
    assert_eq!(std::fs::read(&disk).unwrap(), payload);

    let f1 = &files[1];
    assert_eq!(f1["fileName"], "note.txt");
    assert_eq!(f1["mime"], "text/plain");
    assert_eq!(f1["size"], 19);
    let rel1 = f1["url"]
        .as_str()
        .unwrap()
        .rsplit("/files/")
        .next()
        .unwrap()
        .to_string();
    assert!(rel1.ends_with(".txt"), "{rel1}"); // 扩展名取自文件名

    // 无文件可传 / 空文件 / 超限：逐字节
    let empty = multipart_body(&[(
        "files",
        Some("zero.bin"),
        Some("application/octet-stream"),
        b"",
    )]);
    let (s, b, _) = send_post(
        &env,
        "/api/files/upload",
        empty,
        &format!("multipart/form-data; boundary={BOUNDARY}"),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(b, fixture("upload_empty_400.bin"));

    let none = multipart_body(&[("extra", None, None, b"x")]);
    let (s, b, _) = send_post(
        &env,
        "/api/files/upload",
        none,
        &format!("multipart/form-data; boundary={BOUNDARY}"),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(b, fixture("upload_none_400.bin"));

    let big = vec![0u8; 21 * 1024 * 1024];
    let huge = multipart_body(&[(
        "files",
        Some("big.bin"),
        Some("application/octet-stream"),
        &big,
    )]);
    let (s, b, _) = send_post(
        &env,
        "/api/files/upload",
        huge,
        &format!("multipart/form-data; boundary={BOUNDARY}"),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(b, fixture("upload_huge_400.bin"));
}

// ---------------------------------------------------------------------------
// GET /files/path/{...} 与 /files/id/{id}：字节 + 头部
// ---------------------------------------------------------------------------

#[tokio::test]
async fn get_by_path_and_id_bytes() {
    let env = setup();
    let m = manifest();
    let (rel0, id0, mime0, name0) = (
        m["rel0"].as_str().unwrap(),
        m["id0"].as_i64().unwrap(),
        m["mime0"].as_str().unwrap(),
        m["name0"].as_str().unwrap(),
    );
    // 复制造盘（录制时 upload_two 落的文件），再灌同款 DB 行
    let disk = env
        .files_root
        .join(rel0.replace('/', std::path::MAIN_SEPARATOR_STR));
    std::fs::create_dir_all(disk.parent().unwrap()).unwrap();
    let payload = fixture("payload.png");
    std::fs::write(&disk, &payload).unwrap();
    seed_managed(&env, id0, rel0, name0, mime0, payload.len() as i64);

    // path 命中：字节 = 文件内容，MIME 取托管记录
    let (s, b, ct) = send_get(&env, &format!("/api/files/path/{rel0}")).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(b, payload);
    assert_eq!(ct.as_deref(), Some("image/png"));

    // id 命中
    let (s, b, ct) = send_get(&env, &format!("/api/files/id/{id0}")).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(b, payload);
    assert_eq!(ct.as_deref(), Some("image/png"));

    // 不存在
    let (s, b, _) = send_get(&env, "/api/files/path/upload/nope.png").await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    assert_eq!(b, fixture("path_404_404.bin"));
    let (s, b, _) = send_get(&env, "/api/files/id/987654321").await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    assert_eq!(b, fixture("id_404_404.bin"));

    // 非法 id
    let (s, b, _) = send_get(&env, "/api/files/id/abc").await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(b, fixture("id_badid_400.bin"));

    // 穿越（http::Uri 不做路径规范化，".." 原样进 handler）
    let (s, b, _) = send_get(&env, "/api/files/path/../rikka_hub").await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(b, fixture("path_traversal_400.bin"));
}

#[tokio::test]
async fn ghost_file_on_disk_404s() {
    let env = setup();
    // 行存在、盘上没有（录制里 upload 后手工删了磁盘文件）
    seed_managed(&env, 999, "upload/ghost.png", "ghost.png", "image/png", 70);
    let (s, b, _) = send_get(&env, "/api/files/id/999").await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    assert_eq!(b, fixture("id_ghost_404.bin"));
    let (s, b, _) = send_get(&env, "/api/files/path/upload/ghost.png").await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    assert_eq!(b, fixture("path_ghost_404.bin"));
}

// ---------------------------------------------------------------------------
// DELETE：成功 → 幂等二删 → 非法 id，全逐字节
// ---------------------------------------------------------------------------

#[tokio::test]
async fn delete_flow_bytes() {
    let env = setup();
    let m = manifest();
    let (rel1, id1) = (m["rel1"].as_str().unwrap(), m["id1"].as_i64().unwrap());
    let disk = env
        .files_root
        .join(rel1.replace('/', std::path::MAIN_SEPARATOR_STR));
    std::fs::create_dir_all(disk.parent().unwrap()).unwrap();
    std::fs::write(&disk, b"hello files fixture").unwrap();
    seed_managed(&env, id1, rel1, "note.txt", "text/plain", 19);

    let (s, b, _) = send_delete(&env, &format!("/api/files/{id1}")).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(b, fixture("delete_ok_200.bin"));
    assert!(!disk.exists(), "删行必须连带删盘");

    let (s, b, _) = send_delete(&env, &format!("/api/files/{id1}")).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    assert_eq!(b, fixture("delete_again_404.bin"));

    let (s, b, _) = send_delete(&env, "/api/files/notanumber").await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(b, fixture("delete_badid_400.bin"));
}

// ---------------------------------------------------------------------------
// assets：桌面端 assetsDir=null → 一切皆 404（消息带路径），穿越先行 400
// ---------------------------------------------------------------------------

#[tokio::test]
async fn assets_always_404() {
    let env = setup();
    let (s, b, _) = send_get(&env, "/api/assets/logo.png").await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    assert_eq!(b, fixture("assets_404_404.bin"));
    let (s, b, _) = send_get(&env, "/api/assets/../../windows/win.ini").await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(b, fixture("assets_traversal_400.bin"));
}
