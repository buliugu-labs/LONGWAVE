//! 长波电台（Longwave Station）服务端。
//!
//! S0：配置 + `/healthz` 探活。
//! S1：WebDAV 数据面子集（`/dav`）+ users.json + Basic/Bearer（LIVE_SYNC_PROTOCOL.md）。
//! S2：管理 API + WebUI + 数据搬迁 + 打包。
//! S3：AI 代理（`/v1`：chat 归一化流 + providers CRUD + search）。
//!
//! 决策记录见 STATION_PLAN.md §0.5（D1–D15）。

pub mod access_log;
pub mod config;
pub mod dav;
pub mod storage;
pub mod tokens;
pub mod users;

use axum::Router;
use axum::routing::{any, get};

pub use dav::AppState;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

async fn healthz() -> String {
    format!("ok {VERSION}")
}

/// 组装 HTTP 路由。`/dav` 同时接住挂载点本身、尾斜杠与任意深层路径。
pub fn app(state: AppState) -> Router {
    let mount = state.dav.mount().to_string();
    debug_assert!(!mount.is_empty(), "mount must be non-empty");

    let mut router = Router::new()
        .route("/healthz", get(healthz))
        .route(&mount, any(dav::handle))
        .route(&format!("{mount}/"), any(dav::handle));
    if !mount.is_empty() {
        router = router.route(&format!("{mount}/{{*path}}"), any(dav::handle));
    }
    router.with_state(state)
}
