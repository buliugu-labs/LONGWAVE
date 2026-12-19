//! #29 P1 脱管生成 job（chat jobs）黑盒测试。
//!
//! 覆盖：meta 首帧 / X-LW-Job-Id / 断连后后台跑完并落 log / resume 重放+续流 /
//! from_seq / cancel 幂等与上游截断 / owner 隔离 / TTL 过期 404 /
//! 启动扫描补 aborted / format=json 调试快照 / 归属字段校验。

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::http::{HeaderMap, Method, Request, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use station_server::AppState;
use station_server::access_log::SyncAccessLog;
use station_server::ai::V1Service;
use station_server::dav::DavService;
use station_server::providers::{ModelInput, ProviderInput, ProviderStore};
use station_server::storage::StorageRoot;
use station_server::tokens::TokenStore;
use station_server::users::UserStore;
use tempfile::TempDir;
use tokio::sync::{Mutex, mpsc};
use tower::ServiceExt;

struct Reply {
    status: StatusCode,
    headers: HeaderMap,
    body: Vec<u8>,
}

impl Reply {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).and_then(|v| v.to_str().ok())
    }

    fn sse_events(&self) -> Vec<Value> {
        String::from_utf8_lossy(&self.body)
            .lines()
            .filter_map(|line| line.strip_prefix("data:"))
            .map(|data| data.strip_prefix(' ').unwrap_or(data))
            .filter_map(|data| serde_json::from_str::<Value>(data).ok())
            .collect()
    }
}

struct Harness {
    _dir: TempDir,
    jobs_dir: PathBuf,
    router: Router,
    store: Arc<ProviderStore>,
}

impl Harness {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let jobs_dir = dir.path().join("chat-jobs");
        Self::from_dir(dir, jobs_dir)
    }

    fn new_seeded(seed: &[(&str, String)]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let jobs_dir = dir.path().join("chat-jobs");
        std::fs::create_dir_all(&jobs_dir).unwrap();
        for (name, content) in seed {
            std::fs::write(jobs_dir.join(name), content).unwrap();
        }
        Self::from_dir(dir, jobs_dir)
    }

    fn from_dir(dir: TempDir, jobs_dir: PathBuf) -> Self {
        let root = dir.path().join("data");
        std::fs::create_dir_all(&root).unwrap();

        let users = Arc::new(UserStore::load(dir.path().join("users.json")).unwrap());
        users.upsert("alice", "alice-pass", false).unwrap();
        users.upsert("bob", "bob-pass", false).unwrap();

        let tokens = Arc::new(TokenStore::load(dir.path().join("tokens.json")).unwrap());
        tokens.add("alice", "lw_alice", "test").unwrap();
        tokens.add("bob", "lw_bob", "test").unwrap();

        let store = Arc::new(
            ProviderStore::load(
                dir.path().join("providers.json"),
                dir.path().join("provider-secrets.json"),
            )
            .unwrap(),
        );

        let log = Arc::new(SyncAccessLog::new(""));
        let storage = Arc::new(StorageRoot::new(&root));
        let dav = Arc::new(DavService::new(
            "/dav",
            users.clone(),
            tokens.clone(),
            log,
            storage,
        ));
        // JobManager::new 在此触发启动扫描（残留无 end 的 log 补 aborted）。
        let ai = Arc::new(V1Service::new(store.clone(), users, tokens, jobs_dir.clone()));

        Self {
            _dir: dir,
            jobs_dir,
            router: station_server::app(AppState {
                dav,
                admin: None,
                ai: Some(ai),
            }),
            store,
        }
    }

    fn provider(&self, user: &str, base_url: &str) -> String {
        let input = ProviderInput {
            name: Some("Mock".into()),
            kind: Some("openai".into()),
            base_url: Some(base_url.into()),
            api_key: Some("sk-test".into()),
            models: Some(vec![ModelInput {
                model_id: "mock-model".into(),
                display_name: Some("Mock".into()),
                ..Default::default()
            }]),
            ..Default::default()
        };
        self.store.create(user, &input).unwrap().id
    }

    fn log_path(&self, job_id: &str) -> PathBuf {
        self.jobs_dir.join(format!("{job_id}.jsonl"))
    }

    fn request(
        &self,
        method: Method,
        uri: &str,
        token: Option<&str>,
        body: Option<&Value>,
    ) -> Request<Body> {
        let mut builder = Request::builder().method(method).uri(uri);
        if let Some(token) = token {
            builder = builder.header("Authorization", format!("Bearer {token}"));
        }
        let bytes = match body {
            Some(value) => {
                builder = builder.header("Content-Type", "application/json");
                serde_json::to_vec(value).unwrap()
            }
            None => Vec::new(),
        };
        builder.body(Body::from(bytes)).unwrap()
    }

    /// 只等响应头（SSE 流式 body 留着自己读）。
    async fn start(
        &self,
        method: Method,
        uri: &str,
        token: Option<&str>,
        body: Option<&Value>,
    ) -> (StatusCode, HeaderMap, Body) {
        let resp = self
            .router
            .clone()
            .oneshot(self.request(method, uri, token, body))
            .await
            .unwrap();
        let status = resp.status();
        let headers = resp.headers().clone();
        (status, headers, resp.into_body())
    }

    /// 等完整响应体（一次性响应 / 已结束的 SSE）。
    async fn call(
        &self,
        method: Method,
        uri: &str,
        token: Option<&str>,
        body: Option<&Value>,
    ) -> Reply {
        let (status, headers, body) = self.start(method, uri, token, body).await;
        let bytes = body.collect().await.unwrap().to_bytes().to_vec();
        Reply {
            status,
            headers,
            body: bytes,
        }
    }
}

// ---------------------------------------------------------------------------
// 可控上游 mock（可逐帧喂 SSE，流被丢弃时 drop 信号通知）
// ---------------------------------------------------------------------------

struct DropSignal(Option<tokio::sync::oneshot::Sender<()>>);

impl Drop for DropSignal {
    fn drop(&mut self) {
        if let Some(tx) = self.0.take() {
            let _ = tx.send(());
        }
    }
}

struct ControlledMock {
    base_url: String,
    frames: mpsc::UnboundedSender<String>,
    dropped: tokio::sync::oneshot::Receiver<()>,
}

async fn spawn_controlled_mock() -> ControlledMock {
    let (frames_tx, frames_rx) = mpsc::unbounded_channel::<String>();
    let rx_slot = Arc::new(Mutex::new(Some(frames_rx)));
    let (drop_tx, drop_rx) = tokio::sync::oneshot::channel::<()>();
    let drop_slot = Arc::new(Mutex::new(Some(drop_tx)));

    let app = Router::new().route(
        "/v1/chat/completions",
        post(move || {
            let rx_slot = rx_slot.clone();
            let drop_slot = drop_slot.clone();
            async move {
                let body_rx = rx_slot.lock().await.take();
                let drop_tx = drop_slot.lock().await.take();
                let Some(body_rx) = body_rx else {
                    return (StatusCode::INTERNAL_SERVER_ERROR, "no stream slot")
                        .into_response();
                };
                let guard = DropSignal(drop_tx);
                let stream = futures_util::stream::unfold(
                    (body_rx, guard),
                    |(mut rx, guard)| async move {
                        match rx.recv().await {
                            Some(text) => Some((
                                Ok::<_, std::io::Error>(axum::body::Bytes::from(text)),
                                (rx, guard),
                            )),
                            None => {
                                drop(guard);
                                None
                            }
                        }
                    },
                );
                Response::builder()
                    .status(StatusCode::OK)
                    .header("content-type", "text/event-stream")
                    .body(Body::from_stream(stream))
                    .unwrap()
                    .into_response()
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    ControlledMock {
        base_url: format!("http://{addr}/v1"),
        frames: frames_tx,
        dropped: drop_rx,
    }
}

fn openai_text(text: &str) -> String {
    format!(
        "data: {}\n\n",
        json!({"id": "cmpl-1", "choices": [{"delta": {"content": text}}]})
    )
}

fn openai_finish() -> String {
    format!(
        "data: {}\n\n",
        json!({
            "id": "cmpl-1",
            "choices": [{"delta": {}, "finish_reason": "stop"}],
            "usage": {"prompt_tokens": 1, "completion_tokens": 1, "total_tokens": 2}
        })
    )
}

fn openai_done() -> String {
    "data: [DONE]\n\n".into()
}

// ---------------------------------------------------------------------------
// SSE 帧读取器（增量读 body）
// ---------------------------------------------------------------------------

struct SseReader {
    body: Body,
    buf: String,
}

impl SseReader {
    fn new(body: Body) -> Self {
        Self {
            body,
            buf: String::new(),
        }
    }

    async fn next(&mut self) -> Option<Value> {
        loop {
            while let Some(pos) = self.buf.find("\n\n") {
                let event: String = self.buf[..pos].to_string();
                self.buf.drain(..pos + 2);
                for line in event.lines() {
                    if let Some(data) = line.strip_prefix("data:") {
                        let data = data.strip_prefix(' ').unwrap_or(data);
                        if let Ok(value) = serde_json::from_str::<Value>(data) {
                            return Some(value);
                        }
                    }
                }
            }
            match self.body.frame().await {
                Some(Ok(frame)) => {
                    if let Ok(bytes) = frame.into_data() {
                        self.buf.push_str(&String::from_utf8_lossy(&bytes));
                    }
                }
                _ => return None,
            }
        }
    }
}

async fn next_within(reader: &mut SseReader, ms: u64) -> Option<Value> {
    match tokio::time::timeout(Duration::from_millis(ms), reader.next()).await {
        Ok(value) => value,
        Err(_) => panic!("timed out waiting for SSE frame"),
    }
}

/// 读到下一帧 text_delta（跳过 text_start 等），返回 (文本, seq)。
async fn next_text_delta(reader: &mut SseReader) -> (String, u64) {
    loop {
        let frame = next_within(reader, 4000)
            .await
            .expect("stream ended before text_delta");
        if frame.get("error").is_some() {
            panic!("unexpected error frame: {frame}");
        }
        if frame["event"]["type"] == json!("text_delta") {
            let text = frame["event"]["text"].as_str().unwrap_or("").to_string();
            let seq = frame["seq"].as_u64().expect("text_delta must carry seq");
            return (text, seq);
        }
    }
}

// ---------------------------------------------------------------------------
// log 构造/等待辅助
// ---------------------------------------------------------------------------

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64
}

fn meta_line(job_id: &str, user: &str, created_at: i64) -> String {
    json!({
        "type": "meta",
        "jobId": job_id,
        "user": user,
        "providerRef": "prov_seed",
        "model": "mock-model",
        "sessionId": "sess-seed",
        "createdAt": created_at
    })
    .to_string()
}

fn chunk_line(seq: u64, text: &str) -> String {
    json!({
        "type": "chunk",
        "seq": seq,
        "event": {"type": "text_delta", "id": "t1", "text": text, "metadata": null}
    })
    .to_string()
}

fn finish_chunk_line(seq: u64) -> String {
    json!({
        "type": "chunk",
        "seq": seq,
        "event": {"type": "finish", "finishReason": "stop", "responseId": null, "model": null}
    })
    .to_string()
}

fn end_line(status: &str) -> String {
    json!({"type": "end", "status": status}).to_string()
}

fn chat_body(provider: &str, prompt: &str, extra: Value) -> Value {
    let mut body = json!({
        "providerRef": provider,
        "messages": [serde_json::to_value(lw_ai::ui::UIMessage::user(prompt)).unwrap()],
        "sessionId": "sess-1"
    });
    if let (Some(map), Some(extra)) = (body.as_object_mut(), extra.as_object()) {
        for (key, value) in extra {
            map.insert(key.clone(), value.clone());
        }
    }
    body
}

async fn wait_for_end(path: &Path) -> Vec<Value> {
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        if let Ok(text) = std::fs::read_to_string(path) {
            let lines: Vec<Value> = text
                .lines()
                .filter_map(|line| serde_json::from_str::<Value>(line).ok())
                .collect();
            if lines.last().map(|v| v["type"] == json!("end")).unwrap_or(false) {
                return lines;
            }
        }
        if std::time::Instant::now() > deadline {
            panic!(
                "job end not written in time: {}",
                std::fs::read_to_string(path).unwrap_or_default()
            );
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

// ---------------------------------------------------------------------------
// 测试
// ---------------------------------------------------------------------------

#[tokio::test]
async fn meta_first_frame_and_job_log_persisted() {
    let h = Harness::new();
    let mock = spawn_controlled_mock().await;
    let provider = h.provider("alice", &mock.base_url);

    let (status, headers, body) = h
        .start(
            Method::POST,
            "/v1/chat/stream",
            Some("lw_alice"),
            Some(&chat_body(
                &provider,
                "PROMPT-SECRET-123",
                json!({"conversationId": "conv-42", "messageId": "msg-7"}),
            )),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        headers["content-type"]
            .to_str()
            .unwrap()
            .starts_with("text/event-stream")
    );
    let job_id = headers["x-lw-job-id"].to_str().unwrap().to_string();
    assert!(job_id.starts_with("lwjob_"), "job id = {job_id}");
    assert!(
        headers["x-lw-request-id"]
            .to_str()
            .unwrap()
            .starts_with("lwreq_")
    );
    let mut reader = SseReader::new(body);

    let meta = next_within(&mut reader, 2000).await.unwrap();
    assert_eq!(
        meta,
        json!({"v": 1, "event": {"type": "meta", "jobId": job_id}})
    );
    assert!(meta.get("seq").is_none(), "meta 首帧不带 seq");

    mock.frames.send(openai_text("Hello")).unwrap();
    mock.frames.send(openai_text(" world")).unwrap();
    mock.frames.send(openai_finish()).unwrap();
    mock.frames.send(openai_done()).unwrap();

    let mut seqs = Vec::new();
    let mut text = String::new();
    let mut saw_finish = false;
    while let Some(frame) = next_within(&mut reader, 3000).await {
        assert_eq!(frame["v"], json!(1));
        assert!(frame.get("error").is_none(), "unexpected error: {frame}");
        seqs.push(frame["seq"].as_u64().unwrap());
        let event = &frame["event"];
        if event["type"] == "text_delta" {
            text.push_str(event["text"].as_str().unwrap_or(""));
        }
        if event["type"] == "finish" {
            saw_finish = true;
        }
    }
    assert_eq!(text, "Hello world");
    assert!(saw_finish, "stream must end with a finish chunk");
    let expected: Vec<u64> = (1..=seqs.len() as u64).collect();
    assert_eq!(seqs, expected);
    assert!(seqs.len() >= 4, "seqs = {seqs:?}");

    let log = wait_for_end(&h.log_path(&job_id)).await;
    let raw = std::fs::read_to_string(h.log_path(&job_id)).unwrap();
    // 隐私：请求消息正文不落盘；生成 chunk 落盘
    assert!(!raw.contains("PROMPT-SECRET-123"));
    assert!(raw.contains("Hello") && raw.contains("world"));

    assert_eq!(log[0]["type"], json!("meta"));
    assert_eq!(log[0]["jobId"], json!(job_id));
    assert_eq!(log[0]["user"], json!("alice"));
    assert_eq!(log[0]["providerRef"], json!(provider));
    assert_eq!(log[0]["model"], json!("mock-model"));
    assert_eq!(log[0]["conversationId"], json!("conv-42"));
    assert_eq!(log[0]["messageId"], json!("msg-7"));
    assert_eq!(log[0]["sessionId"], json!("sess-1"));
    assert!(log[0]["createdAt"].as_i64().unwrap() > 0);

    let chunks: Vec<&Value> = log.iter().filter(|v| v["type"] == json!("chunk")).collect();
    assert_eq!(chunks.len(), seqs.len());
    for (index, chunk) in chunks.iter().enumerate() {
        assert_eq!(chunk["seq"], json!(index as u64 + 1));
        assert!(chunk["event"]["type"].is_string());
    }
    let last = log.last().unwrap();
    assert_eq!(last["type"], json!("end"));
    assert_eq!(last["status"], json!("finished"));
    assert!(last.get("error").is_none());
}

#[tokio::test]
async fn disconnect_mid_stream_job_completes_and_resume_replays() {
    let h = Harness::new();
    let mock = spawn_controlled_mock().await;
    let provider = h.provider("alice", &mock.base_url);

    let (status, headers, body) = h
        .start(
            Method::POST,
            "/v1/chat/stream",
            Some("lw_alice"),
            Some(&chat_body(&provider, "hi", json!({}))),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let job_id = headers["x-lw-job-id"].to_str().unwrap().to_string();
    let mut live = SseReader::new(body);
    let meta = next_within(&mut live, 2000).await.unwrap();
    assert_eq!(meta["event"]["jobId"], json!(job_id));

    mock.frames.send(openai_text("A")).unwrap();
    // 归一化流先出 text_start，再出 text_delta；记录 delta 的实际 seq。
    let (first_text, first_seq) = next_text_delta(&mut live).await;
    assert_eq!(first_text, "A");

    // 模拟终端关闭：丢掉 SSE 响应体；job 必须在后台继续跑完。
    drop(live);

    mock.frames.send(openai_text("B")).unwrap();
    mock.frames.send(openai_text("C")).unwrap();
    mock.frames.send(openai_finish()).unwrap();
    mock.frames.send(openai_done()).unwrap();

    let log = wait_for_end(&h.log_path(&job_id)).await;
    assert_eq!(log.last().unwrap()["status"], json!("finished"));
    let logged: String = log
        .iter()
        .filter(|v| v["type"] == json!("chunk"))
        .filter_map(|v| v["event"]["text"].as_str())
        .collect();
    assert_eq!(logged, "ABC");

    // resume from_seq = 终端已落库的 last_seq + 1
    let from_seq = first_seq + 1;
    let reply = h
        .call(
            Method::GET,
            &format!("/v1/chat/resume?job_id={job_id}&from_seq={from_seq}"),
            Some("lw_alice"),
            None,
        )
        .await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.header("x-lw-job-id"), Some(job_id.as_str()));
    assert!(
        reply
            .header("content-type")
            .unwrap_or_default()
            .starts_with("text/event-stream")
    );
    let events = reply.sse_events();
    assert_eq!(
        events[0],
        json!({"v": 1, "event": {"type": "meta", "jobId": job_id}})
    );
    let rest = &events[1..];
    assert!(rest.len() >= 3, "events: {events:?}");
    let seqs: Vec<u64> = rest.iter().map(|e| e["seq"].as_u64().unwrap()).collect();
    let expected: Vec<u64> = (from_seq..from_seq + rest.len() as u64).collect();
    assert_eq!(seqs, expected);
    assert!(rest.iter().all(|e| e.get("error").is_none()));
    let text: String = rest
        .iter()
        .filter(|e| e["event"]["type"] == json!("text_delta"))
        .filter_map(|e| e["event"]["text"].as_str())
        .collect();
    assert_eq!(text, "BC");
    assert!(rest.iter().any(|e| e["event"]["type"] == json!("finish")));

    // 缺省 from_seq=1：全量重放
    let full = h
        .call(
            Method::GET,
            &format!("/v1/chat/resume?job_id={job_id}"),
            Some("lw_alice"),
            None,
        )
        .await;
    assert_eq!(full.status, StatusCode::OK);
    let full_events = full.sse_events();
    assert_eq!(full_events[1]["seq"], json!(1));
    let full_text: String = full_events
        .iter()
        .filter(|e| e["event"]["type"] == json!("text_delta"))
        .filter_map(|e| e["event"]["text"].as_str())
        .collect();
    assert_eq!(full_text, "ABC");
}

#[tokio::test]
async fn resume_tails_running_job_live() {
    let h = Harness::new();
    let mock = spawn_controlled_mock().await;
    let provider = h.provider("alice", &mock.base_url);

    let (status, headers, body) = h
        .start(
            Method::POST,
            "/v1/chat/stream",
            Some("lw_alice"),
            Some(&chat_body(&provider, "hi", json!({}))),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let job_id = headers["x-lw-job-id"].to_str().unwrap().to_string();
    let mut live = SseReader::new(body);
    let _ = next_within(&mut live, 2000).await.unwrap(); // meta
    mock.frames.send(openai_text("one")).unwrap();
    let (one_text, one_seq) = next_text_delta(&mut live).await;
    assert_eq!(one_text, "one");
    drop(live); // 终端关掉原流，job 仍在跑

    // job 运行中 resume（from_seq = last_seq+1）：先 meta，然后实时 tail 后续 chunk
    let (rstatus, rheaders, rbody) = h
        .start(
            Method::GET,
            &format!("/v1/chat/resume?job_id={job_id}&from_seq={}", one_seq + 1),
            Some("lw_alice"),
            None,
        )
        .await;
    assert_eq!(rstatus, StatusCode::OK);
    assert_eq!(rheaders["x-lw-job-id"].to_str().unwrap(), job_id);
    let mut resumed = SseReader::new(rbody);
    let meta = next_within(&mut resumed, 2000).await.unwrap();
    assert_eq!(
        meta,
        json!({"v": 1, "event": {"type": "meta", "jobId": job_id}})
    );

    mock.frames.send(openai_text("two")).unwrap();
    let (two_text, two_seq) = next_text_delta(&mut resumed).await;
    assert_eq!(two_text, "two");
    assert_eq!(two_seq, one_seq + 1);

    mock.frames.send(openai_text("three")).unwrap();
    let (three_text, three_seq) = next_text_delta(&mut resumed).await;
    assert_eq!(three_text, "three");
    assert_eq!(three_seq, one_seq + 2);

    mock.frames.send(openai_finish()).unwrap();
    mock.frames.send(openai_done()).unwrap();
    let mut finish_seen = false;
    while let Some(frame) = next_within(&mut resumed, 3000).await {
        assert!(frame.get("error").is_none(), "unexpected error: {frame}");
        if frame["event"]["type"] == json!("finish") {
            finish_seen = true;
        }
    }
    assert!(finish_seen);
    let log = wait_for_end(&h.log_path(&job_id)).await;
    assert_eq!(log.last().unwrap()["status"], json!("finished"));
}

#[tokio::test]
async fn cancel_stops_running_job_and_is_idempotent() {
    let h = Harness::new();
    let mock = spawn_controlled_mock().await;
    let provider = h.provider("alice", &mock.base_url);

    let (status, headers, body) = h
        .start(
            Method::POST,
            "/v1/chat/stream",
            Some("lw_alice"),
            Some(&chat_body(&provider, "hi", json!({}))),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let job_id = headers["x-lw-job-id"].to_str().unwrap().to_string();
    let mut live = SseReader::new(body);
    let _ = next_within(&mut live, 2000).await.unwrap();
    mock.frames.send(openai_text("A")).unwrap();
    let (first_text, first_seq) = next_text_delta(&mut live).await;
    assert_eq!(first_text, "A");
    assert_eq!(first_seq, 2, "text_start seq=1, text_delta seq=2");
    drop(live);

    // bob 不能取消/续传 alice 的 job（不泄露存在性）
    let bob_cancel = h
        .call(
            Method::POST,
            &format!("/v1/chat/jobs/{job_id}/cancel"),
            Some("lw_bob"),
            None,
        )
        .await;
    assert_eq!(bob_cancel.status, StatusCode::NOT_FOUND);
    assert_eq!(bob_cancel.json()["error"]["code"], json!("job_not_found"));
    let bob_resume = h
        .call(
            Method::GET,
            &format!("/v1/chat/resume?job_id={job_id}"),
            Some("lw_bob"),
            None,
        )
        .await;
    assert_eq!(bob_resume.status, StatusCode::NOT_FOUND);
    assert_eq!(bob_resume.json()["error"]["code"], json!("job_not_found"));

    // alice 取消 → 上游被停（mock 流被 drop）、log 落 end cancelled
    let cancelled = h
        .call(
            Method::POST,
            &format!("/v1/chat/jobs/{job_id}/cancel"),
            Some("lw_alice"),
            None,
        )
        .await;
    assert_eq!(
        cancelled.status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&cancelled.body)
    );
    assert_eq!(
        cancelled.json(),
        json!({"jobId": job_id, "status": "cancelled"})
    );
    tokio::time::timeout(Duration::from_secs(3), mock.dropped)
        .await
        .expect("upstream should be dropped after cancel")
        .unwrap();

    let log = wait_for_end(&h.log_path(&job_id)).await;
    assert_eq!(log.last().unwrap()["status"], json!("cancelled"));
    let chunk_count = log.iter().filter(|v| v["type"] == json!("chunk")).count();
    assert_eq!(
        chunk_count, first_seq as usize,
        "only chunks emitted before cancel: {log:?}"
    );
    let delta_count = log
        .iter()
        .filter(|v| v["type"] == json!("chunk") && v["event"]["type"] == json!("text_delta"))
        .count();
    assert_eq!(delta_count, 1, "no chunk after cancel: {log:?}");
    let last_chunk_seq = chunk_count as u64;

    // 已取消 job 再 cancel：幂等返回 cancelled，不篡改
    let again = h
        .call(
            Method::POST,
            &format!("/v1/chat/jobs/{job_id}/cancel"),
            Some("lw_alice"),
            None,
        )
        .await;
    assert_eq!(again.status, StatusCode::OK);
    assert_eq!(again.json()["status"], json!("cancelled"));

    // resume：重放已有 chunk + cancelled 错误帧（seq = last_chunk_seq+1）后关流
    let resumed = h
        .call(
            Method::GET,
            &format!("/v1/chat/resume?job_id={job_id}&from_seq=1"),
            Some("lw_alice"),
            None,
        )
        .await;
    assert_eq!(resumed.status, StatusCode::OK);
    let events = resumed.sse_events();
    assert_eq!(events.len(), chunk_count + 2, "events: {events:?}");
    assert_eq!(events[0]["event"]["type"], json!("meta"));
    assert_eq!(events[1]["seq"], json!(1));
    let text: String = events
        .iter()
        .filter(|e| e["event"]["type"] == json!("text_delta"))
        .filter_map(|e| e["event"]["text"].as_str())
        .collect();
    assert_eq!(text, "A");
    let err_frame = events.last().unwrap();
    assert_eq!(err_frame["seq"], json!(last_chunk_seq + 1));
    assert_eq!(err_frame["error"]["code"], json!("cancelled"));
    assert!(err_frame.get("event").is_none());

    // from_seq = last_chunk_seq+1（终端已有全部 chunk）也得到 cancelled 帧
    let resumed2 = h
        .call(
            Method::GET,
            &format!(
                "/v1/chat/resume?job_id={job_id}&from_seq={}",
                last_chunk_seq + 1
            ),
            Some("lw_alice"),
            None,
        )
        .await;
    let events2 = resumed2.sse_events();
    assert_eq!(events2.len(), 2, "events: {events2:?}");
    assert_eq!(events2[1]["seq"], json!(last_chunk_seq + 1));
    assert_eq!(events2[1]["error"]["code"], json!("cancelled"));
}

#[tokio::test]
async fn cancel_after_finish_is_noop() {
    let h = Harness::new();
    let mock = spawn_controlled_mock().await;
    let provider = h.provider("alice", &mock.base_url);

    let (_, headers, body) = h
        .start(
            Method::POST,
            "/v1/chat/stream",
            Some("lw_alice"),
            Some(&chat_body(&provider, "hi", json!({}))),
        )
        .await;
    let job_id = headers["x-lw-job-id"].to_str().unwrap().to_string();
    let mut live = SseReader::new(body);
    let _ = next_within(&mut live, 2000).await.unwrap();
    mock.frames.send(openai_text("done")).unwrap();
    mock.frames.send(openai_finish()).unwrap();
    mock.frames.send(openai_done()).unwrap();
    while next_within(&mut live, 3000).await.is_some() {}
    let _ = wait_for_end(&h.log_path(&job_id)).await;

    let resp = h
        .call(
            Method::POST,
            &format!("/v1/chat/jobs/{job_id}/cancel"),
            Some("lw_alice"),
            None,
        )
        .await;
    assert_eq!(resp.status, StatusCode::OK);
    assert_eq!(
        resp.json(),
        json!({"jobId": job_id, "status": "finished"})
    );
    let log = wait_for_end(&h.log_path(&job_id)).await;
    assert_eq!(log.last().unwrap()["status"], json!("finished"));
    assert_eq!(log.iter().filter(|v| v["type"] == json!("end")).count(), 1);
}

#[tokio::test]
async fn resume_errors_owner_scope_and_expiry() {
    let now = now_ms();
    let expired_id = "lwjob_00000000000000aa";
    let owned_id = "lwjob_00000000000000bb";
    let expired_name = format!("{expired_id}.jsonl");
    let owned_name = format!("{owned_id}.jsonl");
    let expired = [
        meta_line(expired_id, "alice", now - 25 * 3600 * 1000),
        chunk_line(1, "old"),
        end_line("finished"),
    ]
    .join("\n")
        + "\n";
    let owned = [
        meta_line(owned_id, "alice", now),
        chunk_line(1, "hi"),
        end_line("finished"),
    ]
    .join("\n")
        + "\n";
    let h = Harness::new_seeded(&[(&expired_name, expired), (&owned_name, owned)]);

    // 过期 → 404 job_not_found，且文件被清
    let expired_resp = h
        .call(
            Method::GET,
            &format!("/v1/chat/resume?job_id={expired_id}&from_seq=1"),
            Some("lw_alice"),
            None,
        )
        .await;
    assert_eq!(expired_resp.status, StatusCode::NOT_FOUND);
    assert_eq!(expired_resp.json()["error"]["code"], json!("job_not_found"));
    assert!(!h.log_path(expired_id).exists());
    let expired_cancel = h
        .call(
            Method::POST,
            &format!("/v1/chat/jobs/{expired_id}/cancel"),
            Some("lw_alice"),
            None,
        )
        .await;
    assert_eq!(expired_cancel.status, StatusCode::NOT_FOUND);
    assert_eq!(
        expired_cancel.json()["error"]["code"],
        json!("job_not_found")
    );

    // 本人可续
    let ok = h
        .call(
            Method::GET,
            &format!("/v1/chat/resume?job_id={owned_id}"),
            Some("lw_alice"),
            None,
        )
        .await;
    assert_eq!(ok.status, StatusCode::OK);
    let events = ok.sse_events();
    assert_eq!(events[0]["event"]["jobId"], json!(owned_id));
    assert_eq!(events[1]["event"]["text"], json!("hi"));

    // 非本人：resume/cancel 均 404 job_not_found（不泄露）
    let foreign = h
        .call(
            Method::GET,
            &format!("/v1/chat/resume?job_id={owned_id}"),
            Some("lw_bob"),
            None,
        )
        .await;
    assert_eq!(foreign.status, StatusCode::NOT_FOUND);
    assert_eq!(foreign.json()["error"]["code"], json!("job_not_found"));
    let foreign_cancel = h
        .call(
            Method::POST,
            &format!("/v1/chat/jobs/{owned_id}/cancel"),
            Some("lw_bob"),
            None,
        )
        .await;
    assert_eq!(foreign_cancel.status, StatusCode::NOT_FOUND);
    assert_eq!(
        foreign_cancel.json()["error"]["code"],
        json!("job_not_found")
    );

    // 未知/非法 id 一律 404 job_not_found
    for bad in ["lwjob_ffffffffffffffff", "not-a-job", "..%2F..%2Fetc"] {
        let resp = h
            .call(
                Method::GET,
                &format!("/v1/chat/resume?job_id={bad}"),
                Some("lw_alice"),
                None,
            )
            .await;
        assert_eq!(resp.status, StatusCode::NOT_FOUND, "id={bad}");
        assert_eq!(resp.json()["error"]["code"], json!("job_not_found"), "id={bad}");
    }

    // 参数校验
    let missing = h
        .call(Method::GET, "/v1/chat/resume", Some("lw_alice"), None)
        .await;
    assert_eq!(missing.status, StatusCode::BAD_REQUEST);
    assert_eq!(missing.json()["error"]["code"], json!("invalid_request"));
    let bad_seq = h
        .call(
            Method::GET,
            &format!("/v1/chat/resume?job_id={owned_id}&from_seq=abc"),
            Some("lw_alice"),
            None,
        )
        .await;
    assert_eq!(bad_seq.status, StatusCode::BAD_REQUEST);
    // 未鉴权
    let no_auth = h
        .call(
            Method::GET,
            &format!("/v1/chat/resume?job_id={owned_id}"),
            None,
            None,
        )
        .await;
    assert_eq!(no_auth.status, StatusCode::UNAUTHORIZED);

    // 畸形 cancel 路径只回 404（不得切片 panic）
    for path in [
        "/v1/chat/jobs/cancel",
        "/v1/chat/jobs//cancel",
        "/v1/chat/jobs/a/b/cancel",
    ] {
        let resp = h
            .call(Method::POST, path, Some("lw_alice"), None)
            .await;
        assert_eq!(resp.status, StatusCode::NOT_FOUND, "path={path}");
        assert_eq!(resp.json()["error"]["code"], json!("not_found"), "path={path}");
    }
}

#[tokio::test]
async fn startup_sweep_marks_unfinished_job_as_aborted() {
    let now = now_ms();
    let job_id = "lwjob_00000000000000cc";
    let name = format!("{job_id}.jsonl");
    let content = [
        meta_line(job_id, "alice", now),
        chunk_line(1, "partial"),
        finish_chunk_line(2),
    ]
    .join("\n")
        + "\n";
    // 构造 Harness 时 JobManager::new 触发启动扫描：补记 aborted end。
    let h = Harness::new_seeded(&[(&name, content)]);

    let log = wait_for_end(&h.log_path(job_id)).await;
    let last = log.last().unwrap();
    assert_eq!(last["type"], json!("end"));
    assert_eq!(last["status"], json!("error"));
    assert_eq!(last["error"]["code"], json!("job_aborted"));

    // resume from_seq=1：重放 2 个 chunk 后补 job_aborted 错误帧 seq=3
    let resumed = h
        .call(
            Method::GET,
            &format!("/v1/chat/resume?job_id={job_id}&from_seq=1"),
            Some("lw_alice"),
            None,
        )
        .await;
    assert_eq!(resumed.status, StatusCode::OK);
    let events = resumed.sse_events();
    assert_eq!(events.len(), 4, "events: {events:?}");
    assert_eq!(events[0]["event"]["type"], json!("meta"));
    assert_eq!(events[1]["seq"], json!(1));
    assert_eq!(events[1]["event"]["text"], json!("partial"));
    assert_eq!(events[2]["seq"], json!(2));
    assert_eq!(events[2]["event"]["type"], json!("finish"));
    assert_eq!(events[3]["seq"], json!(3));
    assert_eq!(events[3]["error"]["code"], json!("job_aborted"));

    // from_seq=2：只重放 seq2 + 错误帧 seq3
    let resumed2 = h
        .call(
            Method::GET,
            &format!("/v1/chat/resume?job_id={job_id}&from_seq=2"),
            Some("lw_alice"),
            None,
        )
        .await;
    let events2 = resumed2.sse_events();
    assert_eq!(events2.len(), 3, "events: {events2:?}");
    assert_eq!(events2[1]["seq"], json!(2));
    assert_eq!(events2[2]["seq"], json!(3));
    assert_eq!(events2[2]["error"]["code"], json!("job_aborted"));
}

#[tokio::test]
async fn startup_sweep_repairs_unterminated_tail_line() {
    let now = now_ms();
    let job_id = "lwjob_00000000000000ee";
    let name = format!("{job_id}.jsonl");
    // 模拟崩溃留下无换行结尾的半行：启动扫描须先补换行再追加 end，
    // 不能把 end 粘在半行后面（否则 end 永远解析不到）。
    let content = format!(
        "{}\n{}\n{}",
        meta_line(job_id, "alice", now),
        chunk_line(1, "kept"),
        chunk_line(2, "cut-no-newline"),
    );
    let h = Harness::new_seeded(&[(&name, content)]);

    let resumed = h
        .call(
            Method::GET,
            &format!("/v1/chat/resume?job_id={job_id}&from_seq=1"),
            Some("lw_alice"),
            None,
        )
        .await;
    assert_eq!(resumed.status, StatusCode::OK);
    let events = resumed.sse_events();
    assert_eq!(events.len(), 4, "events: {events:?}");
    assert_eq!(events[0]["event"]["type"], json!("meta"));
    assert_eq!(events[1]["seq"], json!(1));
    assert_eq!(events[2]["seq"], json!(2));
    assert_eq!(events[2]["event"]["text"], json!("cut-no-newline"));
    assert_eq!(events[3]["seq"], json!(3));
    assert_eq!(events[3]["error"]["code"], json!("job_aborted"));

    // 启动扫描落盘的 end 行完整可解析（不是粘在上一行后面）
    let log = wait_for_end(&h.log_path(job_id)).await;
    assert_eq!(log.last().unwrap()["status"], json!("error"));
    assert_eq!(log.last().unwrap()["error"]["code"], json!("job_aborted"));
}

#[tokio::test]
async fn format_json_returns_persisted_snapshot() {
    let now = now_ms();
    let job_id = "lwjob_00000000000000dd";
    let name = format!("{job_id}.jsonl");
    let content = [
        meta_line(job_id, "alice", now),
        chunk_line(1, "one"),
        chunk_line(2, "two"),
        end_line("finished"),
    ]
    .join("\n")
        + "\n";
    let h = Harness::new_seeded(&[(&name, content)]);

    let resp = h
        .call(
            Method::GET,
            &format!("/v1/chat/resume?job_id={job_id}&from_seq=2&format=json"),
            Some("lw_alice"),
            None,
        )
        .await;
    assert_eq!(resp.status, StatusCode::OK);
    assert_eq!(resp.header("x-lw-job-id"), Some(job_id));
    let body = resp.json();
    assert_eq!(body["jobId"], json!(job_id));
    assert_eq!(body["status"], json!("finished"));
    let frames = body["frames"].as_array().unwrap();
    assert_eq!(frames.len(), 2, "frames: {frames:?}");
    assert_eq!(
        frames[0],
        json!({"v": 1, "event": {"type": "meta", "jobId": job_id}})
    );
    assert_eq!(frames[1]["seq"], json!(2));
    assert_eq!(frames[1]["event"]["text"], json!("two"));
}

#[tokio::test]
async fn chat_reference_fields_are_validated() {
    let h = Harness::new();
    let mock = spawn_controlled_mock().await;
    let provider = h.provider("alice", &mock.base_url);

    let long = "x".repeat(201);
    let too_long = h
        .call(
            Method::POST,
            "/v1/chat/stream",
            Some("lw_alice"),
            Some(&chat_body(
                &provider,
                "hi",
                json!({"conversationId": long}),
            )),
        )
        .await;
    assert_eq!(too_long.status, StatusCode::BAD_REQUEST);
    assert_eq!(too_long.json()["error"]["code"], json!("invalid_request"));

    let control = h
        .call(
            Method::POST,
            "/v1/chat/stream",
            Some("lw_alice"),
            Some(&chat_body(&provider, "hi", json!({"messageId": "bad\nid"}))),
        )
        .await;
    assert_eq!(control.status, StatusCode::BAD_REQUEST);
    assert_eq!(control.json()["error"]["code"], json!("invalid_request"));

    // 空串/空白 = 省略（正常建 job；meta 不带这两个字段）
    let (status, headers, body) = h
        .start(
            Method::POST,
            "/v1/chat/stream",
            Some("lw_alice"),
            Some(&chat_body(
                &provider,
                "hi",
                json!({"conversationId": "  ", "messageId": ""}),
            )),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let job_id = headers["x-lw-job-id"].to_str().unwrap().to_string();
    drop(body);
    mock.frames.send(openai_text("ok")).unwrap();
    mock.frames.send(openai_finish()).unwrap();
    mock.frames.send(openai_done()).unwrap();
    let log = wait_for_end(&h.log_path(&job_id)).await;
    assert!(log[0].get("conversationId").is_none());
    assert!(log[0].get("messageId").is_none());
    assert_eq!(log[0]["jobId"], json!(job_id));
}
