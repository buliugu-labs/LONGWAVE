//! 统一错误包络：Kotlin 版 StatusPages 输出 `{ "error": ..., "code": ... }`，
//! web-ui 的 ky 层按这个形状报错，Rust 侧必须一致。

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};

pub struct ApiError {
    pub code: StatusCode,
    pub message: String,
}

impl ApiError {
    pub fn new(status: StatusCode, msg: impl Into<String>) -> Self {
        Self {
            code: status,
            message: msg.into(),
        }
    }
    pub fn bad_request(msg: impl Into<String>) -> Self {
        Self {
            code: StatusCode::BAD_REQUEST,
            message: msg.into(),
        }
    }
    pub fn not_found(msg: impl Into<String>) -> Self {
        Self {
            code: StatusCode::NOT_FOUND,
            message: msg.into(),
        }
    }
    pub fn internal_error(msg: impl Into<String>) -> Self {
        Self {
            code: StatusCode::INTERNAL_SERVER_ERROR,
            message: msg.into(),
        }
    }
}

impl From<lw_core::chat::ServiceError> for ApiError {
    fn from(e: lw_core::chat::ServiceError) -> Self {
        Self {
            code: StatusCode::from_u16(e.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
            message: e.message,
        }
    }
}

impl From<lw_core::settings::UpdateError> for ApiError {
    fn from(e: lw_core::settings::UpdateError) -> Self {
        Self {
            code: StatusCode::from_u16(e.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
            message: e.message,
        }
    }
}

/// Kotlin StatusPages 包络：键序固定 error→code（Ktor 按 DTO 声明顺序序列化），
/// json! 的 BTreeMap 会排成 code→error → 必须用 struct 字段序钉死。
#[derive(serde::Serialize)]
struct ApiErrorEnvelope {
    error: String,
    code: u16,
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let body = serde_json::to_vec(&ApiErrorEnvelope {
            error: self.message,
            code: self.code.as_u16(),
        })
        .unwrap_or_else(|_| br#"{"error":"Internal Server Error","code":500}"#.to_vec());
        let mut resp = (self.code, body).into_response();
        resp.headers_mut().insert(
            axum::http::header::CONTENT_TYPE,
            "application/json".parse().unwrap(),
        );
        resp
    }
}

pub type ApiResponse<T> = Result<T, ApiError>;
