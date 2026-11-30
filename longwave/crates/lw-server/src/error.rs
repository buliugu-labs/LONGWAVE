//! 统一错误包络：Kotlin 版 StatusPages 输出 `{ "error": ..., "code": ... }`，
//! web-ui 的 ky 层按这个形状报错，Rust 侧必须一致。

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde_json::json;

pub struct ApiError {
    pub code: StatusCode,
    pub message: String,
}

impl ApiError {
    pub fn bad_request(msg: impl Into<String>) -> Self {
        Self { code: StatusCode::BAD_REQUEST, message: msg.into() }
    }
    pub fn not_found(msg: impl Into<String>) -> Self {
        Self { code: StatusCode::NOT_FOUND, message: msg.into() }
    }
    pub fn internal_error(msg: impl Into<String>) -> Self {
        Self { code: StatusCode::INTERNAL_SERVER_ERROR, message: msg.into() }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (
            self.code,
            axum::Json(json!({ "error": self.message, "code": self.code.as_u16() })),
        )
            .into_response()
    }
}

pub type ApiResponse<T> = Result<T, ApiError>;
