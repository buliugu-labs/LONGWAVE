//! lw-server：HTTP 壳。业务全在 lw-core，这里只做 axum 装配
//! （见 RUST_MIGRATION_PLAN.md：未来 Tauri/系统壳直接嵌库或用 `LONGWAVE_PORT=` 握手起进程）。

pub mod ai_icon;
pub mod api;
pub mod error;
pub mod files;
pub mod run;
pub mod station_sync;

pub use run::{start, ServerConfig, ServerHandle};

use std::sync::Arc;

use lw_core::{ChatServiceRef, Db, SettingsStore};

pub use error::{ApiError, ApiResponse};

pub struct AppState {
    pub settings: SettingsStore,
    pub db: Db,
}

/// files 端点层 state（同 ChatState 套路：不动 AppState 字面量装配的存量测试）。
/// files_root = 托管文件根目录（Kotlin AppPaths.filesDir），上传落 `<root>/upload/<uuid>.<ext>`。
#[derive(Clone)]
pub struct FilesState {
    pub db: Db,
    pub files_root: std::path::PathBuf,
}

/// 会话端点层 state：AppState + ChatService（会话状态权威在内存 session）。
/// 单独一层是为了不破坏既有 AppState 字面量构造的测试装配。
pub struct ChatState {
    pub app: Arc<AppState>,
    pub chat: ChatServiceRef,
}

impl std::ops::Deref for ChatState {
    type Target = AppState;
    fn deref(&self) -> &AppState {
        &self.app
    }
}

impl AppState {
    /// 当前助手 id：Kotlin 侧是 Settings.assistantId，透传树上取，缺省用默认助手
    pub async fn assistant_id(&self) -> String {
        self.settings
            .snapshot()
            .get("assistantId")
            .and_then(|v| v.as_str())
            .unwrap_or("0950e2dc-9bd5-4801-afa3-aa887aa36b4e")
            .to_string()
    }

    pub async fn sort_by_create_time(&self) -> bool {
        self.settings
            .snapshot()
            .get("conversation")
            .and_then(|c| c.get("sortByCreateTime"))
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
    }
}
