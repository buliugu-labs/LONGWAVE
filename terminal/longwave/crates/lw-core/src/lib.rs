//! lw-core：Longwave 数据与设置层。
//!
//! 策略（见 RUST_MIGRATION_PLAN.md）：Settings 树先以 serde_json::Value 透传保住
//! web-ui 的 API 契约（SSE 推完整 Settings 快照、/settings/patch 顶层合并），
//! 之后按 fixture 对拍逐步 typed 化。磁盘上 Longwave 自立门户，用单文件 JSON，
//! 不再兼容 Android DataStore protobuf 格式（老数据走一次性导入器）。
pub mod backup;
pub mod chat;
pub mod conversation;
pub mod db;
pub mod document;
pub mod fts;
pub mod import;
pub mod mcp;
pub mod memory;
pub mod normalize;
pub mod request;
pub mod resume;
pub mod search;
pub mod session;
pub mod settings;
pub mod sync;
pub mod template;

pub use chat::{ChatConfigChanges, ChatService, ChatServiceRef, ServiceError};
pub use conversation::{fill_model_snapshots, Conversation, MessageNode, DEFAULT_ASSISTANT_ID};
pub use db::Db;
pub use session::{Session, SessionManager};
pub use settings::SettingsStore;
