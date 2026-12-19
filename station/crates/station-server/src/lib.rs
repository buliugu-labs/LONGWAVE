//! 长波电台（Longwave Station）服务端。
//!
//! S0：配置 + `/healthz` 探活。
//! S1：WebDAV 数据面子集（`/dav`）+ users.json + Basic/Bearer（LIVE_SYNC_PROTOCOL.md）。
//! S2：管理 API + WebUI + 数据搬迁 + 打包。
//! S3：AI 代理（`/v1`：chat 归一化流 + providers CRUD + search）。
//!
//! 决策记录见 STATION_PLAN.md §0.5（D1–D16）。

pub mod access_log;
pub mod admin;
mod admin_ai;
pub mod ai;
pub mod config;
pub mod dav;
pub mod engine;
pub mod jobs;
pub mod providers;
pub mod storage;
pub mod tokens;
pub mod users;

use std::sync::Arc;

use axum::Router;
use axum::routing::{any, get};

pub use admin::AdminService;
pub use ai::V1Service;
pub use dav::DavService;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone)]
pub struct AppState {
    pub dav: Arc<DavService>,
    /// 管理面；单元/协议测试可省略（只挂 `/dav`）。
    pub admin: Option<Arc<AdminService>>,
    /// AI 代理；协议测试可省略（只挂 `/dav` + `/admin`）。
    pub ai: Option<Arc<V1Service>>,
}

async fn healthz() -> String {
    format!("ok {VERSION}")
}

/// 组装 HTTP 路由。`/dav`、`/admin` 同时接住挂载点本身、尾斜杠与任意深层路径。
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

    if let Some(admin) = state.admin.as_ref() {
        let admin_mount = admin.mount().to_string();
        debug_assert!(!admin_mount.is_empty(), "adminMount must be non-empty");
        router = router
            .route(&admin_mount, any(AdminService::redirect))
            .route(&format!("{admin_mount}/"), any(admin::handle))
            .route(&format!("{admin_mount}/{{*path}}"), any(admin::handle));
    }

    if state.ai.is_some() {
        router = router
            .route("/v1", any(ai::handle))
            .route("/v1/", any(ai::handle))
            .route("/v1/{*path}", any(ai::handle));
    }

    // LW 终端模式：账号引擎面与终端本地 `/api/*` 契约同形，鉴权后按账号分发。
    if state.ai.as_ref().is_some_and(|ai| ai.engine().is_some()) {
        router = router
            .route("/api", any(engine::handle))
            .route("/api/", any(engine::handle))
            .route("/api/{*path}", any(engine::handle));
    }

    router.with_state(state)
}
