//! 本地 OpenAI 兼容软件图标（longwave 侧扩充表）：Ollama / LM Studio / Unsloth / Strata。
//! 无 Kotlin 靶子录制，故直接对拍 assets/icons 下的源文件字节。新测试文件，不动存量。

use axum::body::Body;
use axum::http::Request;
use http_body_util::BodyExt;
use lw_server::ai_icon::ai_icon;
use tower::ServiceExt;

async fn fetch_icon(uri: &str) -> (u16, Option<String>, Vec<u8>) {
    let resp = axum::Router::new()
        .nest(
            "/api",
            axum::Router::new().route("/ai-icon", axum::routing::get(ai_icon)),
        )
        .oneshot(Request::get(format!("http://localhost{uri}")).body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = resp.status().as_u16();
    let ct = resp
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());
    let bytes = resp.into_body().collect().await.unwrap().to_bytes().to_vec();
    (status, ct, bytes)
}

#[tokio::test]
async fn local_provider_icons_served() {
    let cases = [
        ("Ollama", "ollama.svg"),
        ("LM Studio", "lmstudio.svg"),
        ("lm-studio", "lmstudio.svg"),
        ("Unsloth", "unsloth.svg"),
        ("Strata", "strata.svg"),
    ];
    for (query, file) in cases {
        let (status, ct, got) = fetch_icon(&format!(
            "/api/ai-icon?name={}",
            query.replace(' ', "%20")
        ))
        .await;
        let want = std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("assets/icons")
            .join(file))
        .unwrap();
        assert_eq!(status, 200, "{query} status");
        assert_eq!(
            ct.as_deref(),
            Some("image/svg+xml"),
            "{query} content-type"
        );
        assert_eq!(got, want, "{query} body != {file}");
    }
}
