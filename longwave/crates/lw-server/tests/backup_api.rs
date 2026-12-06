//! 本地备份三端点集成测试（M6）。新文件，不动存量测试。
//! 覆盖：status 形状、export zip 魔数 + 文件名 + lastBackupTime 回写、
//! import 暂存 → pendingRestore=true → 二次 import 400。

use std::path::PathBuf;
use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use lw_core::backup::BackupPaths;
use lw_core::db::Db;
use lw_core::SettingsStore;
use lw_server::api::backup::{backup_routes, BackupState};
use lw_server::AppState;
use serde_json::{json, Value};
use tower::ServiceExt;

const BOUNDARY: &str = "lwbk20261206a";

struct Env {
    router: axum::Router,
    app: Arc<AppState>,
    _dir: PathBuf,
}

async fn setup() -> Env {
    let dir = std::env::temp_dir().join(format!("lw-backup-api-{}", uuid::Uuid::new_v4()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("files/upload")).unwrap();
    std::fs::write(dir.join("files/upload/a.txt"), b"hello").unwrap();

    let settings = SettingsStore::open(&dir.join("settings.json"), json!({}))
        .await
        .unwrap();
    let db = Db::open(&dir.join("longwave.sqlite")).unwrap();
    let app = Arc::new(AppState {
        settings: settings.clone(),
        db: db.clone(),
    });
    let paths = Arc::new(BackupPaths {
        settings: dir.join("settings.json"),
        db: dir.join("longwave.sqlite"),
        files_root: dir.join("files"),
    });
    let state = Arc::new(BackupState {
        app: Arc::clone(&app),
        paths,
        busy: Arc::new(tokio::sync::Mutex::new(())),
    });
    let router = axum::Router::new()
        .nest("/api", backup_routes().with_state(state))
        // 兜底 404 壳（同真机：/api 命名空间外的路径不该命中 backup router）
        .fallback(|| async { (StatusCode::NOT_FOUND, "{}") });
    Env {
        router,
        app,
        _dir: dir,
    }
}

async fn read_resp(resp: axum::response::Response) -> (StatusCode, Vec<u8>, Vec<(String, String)>) {
    let status = resp.status();
    let headers = resp
        .headers()
        .iter()
        .map(|(k, v)| (k.as_str().to_string(), v.to_str().unwrap_or_default().to_string()))
        .collect();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (status, bytes.to_vec(), headers)
}

async fn get_status(env: &Env) -> Value {
    let resp = env
        .router
        .clone()
        .oneshot(
            Request::get("http://localhost/api/backup/status")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let (_, bytes, _) = read_resp(resp).await;
    serde_json::from_slice(&bytes).unwrap()
}

async fn export(env: &Env, body: Value) -> (StatusCode, Vec<u8>, Vec<(String, String)>) {
    let resp = env
        .router
        .clone()
        .oneshot(
            Request::post("http://localhost/api/backup/export")
                .header("content-type", "application/json")
                .body(Body::from(serde_json::to_vec(&body).unwrap()))
                .unwrap(),
        )
        .await
        .unwrap();
    read_resp(resp).await
}

fn multipart_body(parts: &[(&str, Option<&str>, &[u8])]) -> Vec<u8> {
    let mut body = Vec::new();
    for (name, filename, bytes) in parts {
        body.extend_from_slice(format!("--{BOUNDARY}\r\n").as_bytes());
        match filename {
            Some(f) => body.extend_from_slice(
                format!(
                    "Content-Disposition: form-data; name=\"{name}\"; filename=\"{f}\"\r\nContent-Type: application/zip\r\n\r\n"
                )
                .as_bytes(),
            ),
            None => body.extend_from_slice(
                format!("Content-Disposition: form-data; name=\"{name}\"\r\n\r\n").as_bytes(),
            ),
        }
        body.extend_from_slice(bytes);
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("--{BOUNDARY}--\r\n").as_bytes());
    body
}

#[tokio::test]
async fn status_export_import_flow() {
    let env = setup().await;

    // 1) 初始无 pending
    assert_eq!(get_status(&env).await, json!({ "pendingRestore": false }));

    // 2) 导出：zip 魔数 + 文件名头
    let (status, zip, headers) = export(&env, json!({ "includeDatabase": true, "includeFiles": true })).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(&zip[..2], b"PK");
    let cd = headers
        .iter()
        .find(|(k, _)| k == "content-disposition")
        .map(|(_, v)| v.clone())
        .unwrap();
    assert!(cd.starts_with("attachment; filename=\"longwave-backup-") && cd.ends_with(".zip\""), "{cd}");
    let ct = headers
        .iter()
        .find(|(k, _)| k == "content-type")
        .map(|(_, v)| v.clone())
        .unwrap();
    assert_eq!(ct, "application/zip");

    // 3) 导出成功后 lastBackupTime 已回写
    let snap = env.app.settings.snapshot();
    assert!(snap["backupReminderConfig"]["lastBackupTime"].is_i64());

    // 4) 导入 → restartRequired；status 变 true
    let form = multipart_body(&[
        ("includeDatabase", None, b"true"),
        ("includeFiles", None, b"true"),
        ("file", Some("backup.zip"), &zip),
    ]);
    let resp = env
        .router
        .clone()
        .oneshot(
            Request::post("http://localhost/api/backup/import")
                .header("content-type", format!("multipart/form-data; boundary={BOUNDARY}"))
                .body(Body::from(form))
                .unwrap(),
        )
        .await
        .unwrap();
    let (status, bytes, _) = read_resp(resp).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(serde_json::from_slice::<Value>(&bytes).unwrap(), json!({ "restartRequired": true }));
    assert_eq!(get_status(&env).await, json!({ "pendingRestore": true }));

    // 5) 二次导入 → 400（已有暂存，须先重启）
    let form2 = multipart_body(&[("file", Some("b2.zip"), &zip)]);
    let resp = env
        .router
        .clone()
        .oneshot(
            Request::post("http://localhost/api/backup/import")
                .header("content-type", format!("multipart/form-data; boundary={BOUNDARY}"))
                .body(Body::from(form2))
                .unwrap(),
        )
        .await
        .unwrap();
    let (status, bytes, _) = read_resp(resp).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let body: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(body["code"], 400);
    assert!(body["error"]
        .as_str()
        .unwrap()
        .contains("already pending"));
}

#[tokio::test]
async fn export_bad_zip_content_and_import_guards() {
    let env = setup().await;

    // 非 zip 导入 → 400
    let form = multipart_body(&[("file", Some("junk.zip"), b"not a zip at all")]);
    let resp = env
        .router
        .clone()
        .oneshot(
            Request::post("http://localhost/api/backup/import")
                .header("content-type", format!("multipart/form-data; boundary={BOUNDARY}"))
                .body(Body::from(form))
                .unwrap(),
        )
        .await
        .unwrap();
    let (status, bytes, _) = read_resp(resp).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let body: Value = serde_json::from_slice(&bytes).unwrap();
    assert!(body["error"].as_str().unwrap().contains("valid zip"), "{body}");

    // 无文件字段 → 400 "No backup file uploaded"
    let form = multipart_body(&[("includeFiles", None, b"true")]);
    let resp = env
        .router
        .clone()
        .oneshot(
            Request::post("http://localhost/api/backup/import")
                .header("content-type", format!("multipart/form-data; boundary={BOUNDARY}"))
                .body(Body::from(form))
                .unwrap(),
        )
        .await
        .unwrap();
    let (status, bytes, _) = read_resp(resp).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let body: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(body["error"], "No backup file uploaded");
}
