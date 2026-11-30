use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::extract::State;
use axum::http::header;
use axum::response::{IntoResponse, Response};
use bytes::Bytes;
use serde_json::json;
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;

use crate::AppState;

/// GET /api/events —— 全局多路复用 SSE，契约对齐 Kotlin EventsRoutes.kt：
/// - 连接即推 `folders`（空表，M1 还没接 DB）与 `settings`（完整快照）；
/// - SettingsStore 每次变更后重推 `settings`；15s 心跳。
///
/// axum 0.8 移除了内置 sse 支持，这里按 SSE wire format 手写：
/// `event: <name>\ndata: <json>\n\n`，心跳用注释行。
pub async fn events_sse(State(state): State<Arc<AppState>>) -> Response {
    let settings = state.settings.snapshot().await;
    let mut rx = state.settings.subscribe();

    let (tx, out) = mpsc::channel::<Result<Bytes, std::io::Error>>(16);
    let pump = tokio::spawn(async move {
        let initial = format!(
            "event: folders\ndata: {}\n\nevent: settings\ndata: {}\n\n",
            json!({ "assistantId": Option::<String>::None, "folders": [] }),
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
                    if tx.send(Ok(Bytes::from_static(b":heartbeat\n\n"))).await.is_err() {
                        break;
                    }
                }
                changed = rx.recv() => {
                    match changed {
                        Ok(()) => {
                            // 合并窗口内多次变更只推一次快照后继续
                            while rx.try_recv().is_ok() {}
                            let snapshot = state.settings.snapshot().await.to_string();
                            let ev = format!("event: settings\ndata: {snapshot}\n\n");
                            if tx.send(Ok(Bytes::from(ev))).await.is_err() {
                                break;
                            }
                        }
                        Err(_) => break, // sender dropped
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
        [(
            header::CONTENT_TYPE,
            "text/event-stream; charset=utf-8",
        )],
        Body::from_stream(body),
    )
        .into_response()
}

/// 组合流：下游关闭（前端断开）时 abort 伴生任务
struct AbortOnDrop<S> {
    pump: Option<tokio::task::JoinHandle<()>>,
    inner: S,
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
