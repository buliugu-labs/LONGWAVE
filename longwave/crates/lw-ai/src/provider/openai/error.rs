//! `me.rerere.ai.util.ErrorParser` 移植：从任意错误 JsonElement 递归挖出错误文本。
//!
//! 字段优先级 error > detail > message > description；
//! 数组取首元素递归；字符串直接用；数字/布尔用序列化文本。
use serde_json::Value;

use crate::provider::types::ProviderError;

pub fn parse_error_detail(element: &Value) -> ProviderError {
    match element {
        Value::Object(obj) => {
            const ERROR_FIELDS: [&str; 4] = ["error", "detail", "message", "description"];
            match ERROR_FIELDS.iter().find(|f| obj.contains_key(**f)) {
                Some(field) => parse_error_detail(&obj[*field]),
                None => ProviderError::http(
                    serde_json::to_string(obj).unwrap_or_else(|_| "Unknown error".into()),
                ),
            }
        }
        Value::Array(arr) => match arr.first() {
            None => ProviderError::http("Unknown error: Empty JSON array"),
            Some(first) => parse_error_detail(first),
        },
        Value::String(s) => ProviderError::http(s.clone()),
        other => ProviderError::http(other.to_string()),
    }
}

/// HTTP 响应体字符串 → ProviderError（先试 JSON 解析，失败回原文）
pub fn parse_error_body(body: &str) -> ProviderError {
    match serde_json::from_str::<Value>(body) {
        Ok(value) => parse_error_detail(&value),
        Err(_) => ProviderError::http(body.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn openai_shape() {
        let v = serde_json::json!({"error": {"message": "invalid api key", "type": "invalid_request_error"}});
        assert_eq!(parse_error_detail(&v).to_string(), "invalid api key");
    }

    #[test]
    fn deepseek_shape() {
        let v = serde_json::json!({"error": "quota exhausted"});
        assert_eq!(parse_error_detail(&v).to_string(), "quota exhausted");
    }

    #[test]
    fn array_and_primitives() {
        let v = serde_json::json!([{"detail": "bad request"}]);
        assert_eq!(parse_error_detail(&v).to_string(), "bad request");
        let v = serde_json::json!({"foo": "bar", "baz": 1});
        // preserve_order：未知 JSON 回退按输入序输出（对齐 Kotlin JsonObject 保序）
        assert_eq!(
            parse_error_detail(&v).to_string(),
            r#"{"foo":"bar","baz":1}"#
        );
        let v = serde_json::json!([]);
        assert_eq!(
            parse_error_detail(&v).to_string(),
            "Unknown error: Empty JSON array"
        );
    }
}
