//! lw-server：HTTP 壳。业务全在 lw-core，这里只做 axum 装配
//! （见 RUST_MIGRATION_PLAN.md：未来 Tauri/系统壳直接嵌库或用 `LONGWAVE_PORT=` 握手起进程）。

pub mod api;
pub mod error;

use lw_core::{Db, SettingsStore};

pub use error::{ApiError, ApiResponse};

pub struct AppState {
    pub settings: SettingsStore,
    pub db: Db,
}

impl AppState {
    /// 当前助手 id：Kotlin 侧是 Settings.assistantId，透传树上取，缺省用默认助手
    pub async fn assistant_id(&self) -> String {
        self.settings
            .snapshot()
            .await
            .get("assistantId")
            .and_then(|v| v.as_str())
            .unwrap_or("0950e2dc-9bd5-4801-afa3-aa887aa36b4e")
            .to_string()
    }

    pub async fn sort_by_create_time(&self) -> bool {
        self.settings
            .snapshot()
            .await
            .get("conversation")
            .and_then(|c| c.get("sortByCreateTime"))
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
    }
}
