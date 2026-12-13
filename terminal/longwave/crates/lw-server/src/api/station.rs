//! 电台连接测试：`GET {base}/v1/providers`（Bearer token + `X-LW-Protocol: 1`）。
//!
//! 账户页「测试连接」用：保存前就能发现地址 / 协议 / 令牌问题。重点覆盖
//! 「`https://` 打到明文端口」这一常见误配——TLS 握手会一直等，客户端侧
//! 用 8s 连接超时 + 提示文案快速给出可操作的错误。

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::json;

use crate::error::{ApiError, ApiResponse};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StationTestBody {
    pub base_url: String,
    #[serde(default)]
    pub token: String,
}

pub async fn station_test(Json(body): Json<StationTestBody>) -> ApiResponse<Response> {
    let base = lw_ai::provider::station::normalize_station_base_url(&body.base_url);
    if base.is_empty() {
        return Err(ApiError::bad_request("station baseUrl is empty"));
    }
    let token = body.token.trim();
    let client = reqwest::Client::builder()
        .connect_timeout(lw_ai::provider::station::StationConfig::CONNECT_TIMEOUT)
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| ApiError::internal_error(format!("build http client: {e}")))?;

    let resp = client
        .get(format!("{base}/v1/providers"))
        .header("Authorization", format!("Bearer {token}"))
        .header("X-LW-Protocol", "1")
        .send()
        .await
        .map_err(|e| ApiError::bad_request(connect_hint(&base, &e)))?;

    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        let body: String = text.trim().chars().take(300).collect();
        return Err(ApiError::bad_request(format!("HTTP {status}: {body}")));
    }

    let parsed: serde_json::Value = serde_json::from_str(&text)
        .map_err(|e| ApiError::bad_request(format!("bad json: {e}")))?;
    let providers = parsed
        .get("providers")
        .and_then(serde_json::Value::as_array)
        .map(Vec::len)
        .unwrap_or(0);
    Ok((
        StatusCode::OK,
        Json(json!({ "ok": true, "providers": providers })),
    )
        .into_response())
}

/// 把底层 reqwest 错误翻成能指导用户改配置的提示。
fn connect_hint(base: &str, err: &reqwest::Error) -> String {
    let mut msg = format!("{err}");
    if base.starts_with("https://") {
        msg.push_str(
            " — 该地址是 https://，但自建电台默认只监听明文 HTTP（http://<IP>:19080）。\
             直连电台请改用 http://；必须用 HTTPS 时请在前面加 Caddy / nginx 或隧道做 TLS 终止，\
             并把地址改成反代后的 https:// 域名。",
        );
    } else if base.starts_with("http://") {
        msg.push_str(
            " — 连不上：确认电台已启动、手机与电台同网段/端口可达（默认 19080），\
             且地址没有误填成 https://。",
        );
    }
    msg
}
