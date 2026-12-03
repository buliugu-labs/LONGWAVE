//! /api/ai-icon 字节级对拍：fixture = Kotlin 靶子实录（aiicon_recordings/，
//! 每例 .bin = body 字节 + .meta = status/content_type/cache_control）。
//! 新测试文件，不动存量。

use std::path::PathBuf;

use axum::body::Body;
use axum::http::Request;
use http_body_util::BodyExt;
use lw_server::ai_icon::ai_icon;
use serde::Deserialize;
use tower::ServiceExt;

#[derive(Deserialize)]
struct Meta {
    status: u16,
    content_type: Option<String>,
    cache_control: Option<String>,
}

fn fixture_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/kotlin/aiicon_recordings")
}

fn router() -> axum::Router {
    axum::Router::new().nest(
        "/api",
        axum::Router::new().route("/ai-icon", axum::routing::get(ai_icon)),
    )
}

/// 回放一例：文件名前缀定位 fixture，body 逐字节 + 状态码 + content-type + cache-control 逐字
async fn check(name: &str, uri: &str) {
    let dir = fixture_dir();
    let metas: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| {
            p.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with(&format!("{name}_"))
                && p.extension().unwrap() == "meta"
        })
        .collect();
    assert_eq!(
        metas.len(),
        1,
        "fixture {name}: 期望恰 1 个 .meta，实得 {metas:?}"
    );
    let meta: Meta = serde_json::from_str(&std::fs::read_to_string(&metas[0]).unwrap()).unwrap();

    let body = std::fs::read(dir.join(format!("{}_{}.bin", name, meta.status))).unwrap();

    let resp = router()
        .oneshot(
            Request::get(format!("http://localhost{uri}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status().as_u16(), meta.status, "{name} status");

    // content-type：两边统一去掉 "; charset..." 尾巴再比
    let got_ct = resp
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.split(';').next().unwrap_or("").trim().to_string());
    let want_ct = meta
        .content_type
        .as_deref()
        .map(|s| s.split(';').next().unwrap_or("").trim().to_string());
    assert_eq!(got_ct, want_ct, "{name} content-type");

    let got_cc = resp
        .headers()
        .get("cache-control")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());
    assert_eq!(
        got_cc.as_deref(),
        meta.cache_control.as_deref(),
        "{name} cache-control"
    );

    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(bytes.as_ref(), body.as_slice(), "{name} body bytes");
}

#[tokio::test]
async fn recorded_icons_byte_exact() {
    let cases = [
        ("icon_auto", "/api/ai-icon?name=auto"),
        ("icon_openai", "/api/ai-icon?name=OpenAI"),
        ("icon_deepseek", "/api/ai-icon?name=deepseek-chat"),
        ("icon_gpt4", "/api/ai-icon?name=gpt4"),
        ("icon_llama3", "/api/ai-icon?name=llama3"),
        ("icon_olama", "/api/ai-icon?name=olama"), // 单 l → 不命中 → fallback "O"
        ("icon_command_r", "/api/ai-icon?name=command-r"),
        ("icon_zh_unmatch", "/api/ai-icon?name=%E9%97%AE%E5%BF%83"), // 问心 → fallback
    ];
    for (name, uri) in cases {
        check(name, uri).await;
    }
}

#[tokio::test]
async fn missing_and_blank_name_400() {
    // 两种缺失形态（无参数 / 全空白）在 Kotlin 都是 400 "Missing name"
    for (name, uri) in [
        ("icon_missing", "/api/ai-icon"),
        ("icon_blank", "/api/ai-icon?name=%20%20"),
    ] {
        check(name, uri).await;
    }
}
