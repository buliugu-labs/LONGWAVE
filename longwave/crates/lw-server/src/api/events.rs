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
/// axum 0.8 移除了内置 sse 支持，这里按 Ktor 实测字节手写（fixtures/kotlin/events_raw.sse）：
/// `event: <name>\r\ndata: <json>\r\n\r\n`（冒号后带空格、CRLF 结尾），
/// 心跳为注释行 `: heartbeat\r\n\r\n`。
pub async fn events_sse(State(state): State<Arc<AppState>>) -> Response {
    let settings = state.settings.snapshot();
    let mut rx = state.settings.subscribe();

    let (tx, out) = mpsc::channel::<Result<Bytes, std::io::Error>>(16);
    let pump = tokio::spawn(async move {
        let initial = format!(
            "event: folders\r\ndata: {}\r\n\r\nevent: settings\r\ndata: {}\r\n\r\n",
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
                            let snapshot = state.settings.snapshot().to_string();
                            let ev = format!("event: settings\r\ndata: {snapshot}\r\n\r\n");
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
