//! `UIMessageAnnotation`：目前只有 web 搜索引用的 url_citation。
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum UIMessageAnnotation {
    UrlCitation { title: String, url: String },
}
