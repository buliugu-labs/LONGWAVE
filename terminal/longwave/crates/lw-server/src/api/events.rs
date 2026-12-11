use std::sync::{Arc, OnceLock};
use std::time::Duration;

use axum::body::Body;
use axum::extract::State;
use axum::http::header;
use axum::response::{IntoResponse, Response};
use bytes::Bytes;
use serde_json::json;
use tokio::sync::broadcast;
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;

use crate::AppState;

/// folders 变更广播：folder CRUD 落库后戳一下，所有 SSE 连接重推当前助手的
/// 文件夹列表（对齐 Kotlin EventsRoutes 的 folders 事件；前端 use-folders
/// 按 assistantId 过滤，跨助手事件会被忽略）。
static FOLDER_CHANGES: OnceLock<broadcast::Sender<()>> = OnceLock::new();

pub(crate) fn folder_change_tx() -> &'static broadcast::Sender<()> {
    FOLDER_CHANGES.get_or_init(|| broadcast::channel(16).0)
}

/// folder 变更后调用：best-effort 广播（无订阅者/无人接收都不是错误）
pub(crate) fn notify_folders_changed() {
    let _ = folder_change_tx().send(());
}

/// GET /api/events —— 全局多路复用 SSE，契约对齐 Kotlin EventsRoutes.kt：
/// - 连接即推 `folders`（当前助手真实列表）与 `settings`（完整快照）；
/// - SettingsStore 每次变更后重推 `settings`；folder CRUD 后重推 `folders`；
///   15s 心跳。
///
/// axum 0.8 移除了内置 sse 支持，这里按 Ktor 实测字节手写（fixtures/kotlin/events_raw.sse）：
/// `event: <name>\r\ndata: <json>\r\n\r\n`（冒号后带空格、CRLF 结尾），
/// 心跳为注释行 `: heartbeat\r\n\r\n`。
pub async fn events_sse(State(state): State<Arc<AppState>>) -> Response {
    let settings = state.settings.snapshot();
    let mut rx = state.settings.subscribe();
    let mut folder_rx = folder_change_tx().subscribe();
    let assistant_id = state.assistant_id().await;

    let (tx, out) = mpsc::channel::<Result<Bytes, std::io::Error>>(16);
    let pump_state = Arc::clone(&state);
    let pump_assistant = assistant_id.clone();
    let pump = tokio::spawn(async move {
        // folders 事件载荷：当前助手真实列表（查询失败退化为空表，不断流）
        let folders_event = || {
            let st = Arc::clone(&pump_state);
            let aid = pump_assistant.clone();
            async move {
                let db = st.db.clone();
                let rows = tokio::task::spawn_blocking({
                    let aid = aid.clone();
                    move || db.list_folders(&aid)
                })
                .await
                .ok()
                .and_then(|r| r.ok())
                .unwrap_or_default();
                let payload = json!({
                    "assistantId": aid,
                    "folders": rows.iter().map(|r| json!({
                        "id": r.id,
                        "assistantId": r.assistant_id,
                        "name": r.name,
                        "sortIndex": r.sort_index,
                        "createAt": r.created_at,
                    })).collect::<Vec<_>>(),
                });
                format!("event: folders\r\ndata: {payload}\r\n\r\n")
            }
        };

        let initial = format!(
            "{}event: settings\r\ndata: {}\r\n\r\n",
            folders_event().await,
            settings,
        );
        if tx.send(Ok(Bytes::from(initial))).await.is_err() {
            return;
        }
        let mut heartbeat = tokio::time::interval(Duration::from_secs(15));
        heartbeat.reset();
        loop {
            tokio::select! {
                _ = heartbeat.tick() => {
                    if tx
                        .send(Ok(Bytes::from_static(b": heartbeat\r\n\r\n")))
                        .await
                        .is_err()
                    {
                        break;
                    }
                }
                changed = rx.recv() => {
                    match changed {
                        Ok(()) => {
                            // 合并窗口内多次变更只推一次快照后继续
                            while rx.try_recv().is_ok() {}
                            let snapshot = pump_state.settings.snapshot().to_string();
                            let ev = format!("event: settings\r\ndata: {snapshot}\r\n\r\n");
                            if tx.send(Ok(Bytes::from(ev))).await.is_err() {
                                break;
                            }
                        }
                        Err(_) => break, // sender dropped
                    }
                }
                changed = folder_rx.recv() => {
                    match changed {
                        Ok(()) => {
                            // 同理合并窗口：一次重推当前列表即可
                            while folder_rx.try_recv().is_ok() {}
                            let ev = folders_event().await;
                            if tx.send(Ok(Bytes::from(ev))).await.is_err() {
                                break;
                            }
                        }
                        Err(broadcast::error::RecvError::Lagged(_)) => continue,
                        Err(_) => break,
                    }
                }
            }
        }
    });

    // 前端断开时流 drop → 关闭 pump 任务
    let body = AbortOnDrop {
        pump: Some(pump),
        inner: ReceiverStream::new(out),
    };

    (
        [(header::CONTENT_TYPE, "text/event-stream; charset=utf-8")],
        Body::from_stream(body),
    )
        .into_response()
}

/// 组合流：下游关闭（前端断开）时 abort 伴生任务
pub(crate) struct AbortOnDrop<S> {
    pub(crate) pump: Option<tokio::task::JoinHandle<()>>,
    pub(crate) inner: S,
}

impl<S: futures::Stream<Item = Result<Bytes, std::io::Error>> + Unpin> futures::Stream
    for AbortOnDrop<S>
{
    type Item = Result<Bytes, std::io::Error>;
    fn poll_next(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Self::Item>> {
        let this = self.get_mut();
        std::pin::Pin::new(&mut this.inner).poll_next(cx)
    }
}

impl<S> Drop for AbortOnDrop<S> {
    fn drop(&mut self) {
        if let Some(pump) = self.pump.take() {
            pump.abort();
        }
    }
}
