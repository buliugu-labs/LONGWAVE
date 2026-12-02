//! OpenAiChatClient 集成测试：mock axum SSE server 全链路
//! （建连、header、SSE 分片重组、decoder、错误路径）。
use std::sync::Arc;

use axum::body::{to_bytes, Body};
use axum::http::{HeaderMap, Request, StatusCode};
use axum::routing::post;
use axum::{Json, Router};
use lw_ai::provider::openai::client::pick_api_key;
use lw_ai::provider::openai::OpenAiChatClient;
use lw_ai::provider::types::{CustomBody, CustomHeader, GenerationParams, ModelInfo, OpenAiConfig};
use lw_ai::ui::chunk::StreamChunk;
use lw_ai::ui::handler::StreamChunkHandler;
use lw_ai::ui::{UIMessage, UIMessagePart};
use serde_json::json;
use tokio::sync::Mutex;

#[derive(Default)]
struct Captured {
    headers: Vec<HeaderMap>,
    bodies: Vec<serde_json::Value>,
}

/// 起 mock server，返回 (base_url, 捕获记录)。response 由闭包给出 SSE 帧列表。
async fn spawn_mock(
    response_frames: Vec<String>,
    status: StatusCode,
) -> (String, Arc<Mutex<Captured>>) {
    let captured = Arc::new(Mutex::new(Captured::default()));
    let frames: Arc<Vec<String>> = Arc::new(response_frames);
    let captured2 = captured.clone();
    let app = Router::new().route(
        "/v1/chat/completions",
        post(move |headers: HeaderMap, req: Request<Body>| {
            let frames = frames.clone();
            let captured = captured2.clone();
            async move {
                let body = to_bytes(req.into_body(), 10 * 1024 * 1024).await.unwrap();
                let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
                captured.lock().await.headers.push(headers);
                captured.lock().await.bodies.push(body);
                if status != StatusCode::OK {
                    return (
                        status,
                        [(axum::http::header::CONTENT_TYPE, "text/event-stream")],
                        Body::from(frames.concat()),
                    );
                }
                // 拼成整字节流后按 7 字节撕裂写出，模拟真实网络分片
                let bytes: Vec<u8> = (*frames).iter().flat_map(|f| f.as_str().bytes()).collect();
                let chunks: Vec<_> = bytes
                    .chunks(7)
                    .map(|c| Ok::<_, std::io::Error>(c.to_vec()))
                    .collect();
                let stream = futures::stream::iter(chunks);
                (
                    StatusCode::OK,
                    [(axum::http::header::CONTENT_TYPE, "text/event-stream")],
                    Body::from_stream(stream),
                )
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (format!("http://{addr}/v1"), captured)
}

fn sse(data: &str) -> String {
    format!("data: {data}\n\n")
}

fn config(base_url: String) -> OpenAiConfig {
    OpenAiConfig {
        id: "p1".into(),
        api_key: "sk-a sk-b".into(),
        base_url,
        chat_completions_path: "/chat/completions".into(),
        include_history_reasoning: false,
        custom_headers: vec![CustomHeader {
            name: "X-Provider".into(),
            value: "pv".into(),
        }],
    }
}

fn params() -> GenerationParams {
    GenerationParams::new(ModelInfo {
        model_id: "mock-model".into(),
        abilities: vec![lw_ai::provider::ModelAbility::Reasoning],
        ..Default::default()
    })
}

#[tokio::test]
async fn full_stream_roundtrip() {
    let (base_url, captured) = spawn_mock(
        vec![
            sse(r#"{"id":"cmpl-1","model":"mock","choices":[{"delta":{"reasoning_content":"think"}}]}"#),
            sse(r#"{"id":"cmpl-1","choices":[{"delta":{"content":"Hello"}}]}"#),
            sse(r#"{"id":"cmpl-1","choices":[{"delta":{"content":" world"}}]}"#),
            sse(r#"{"id":"cmpl-1","choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":11,"completion_tokens":2,"total_tokens":13}}"#),
            sse("[DONE]"),
        ],
        StatusCode::OK,
    )
    .await;

    let mut body_params = params();
    body_params.custom_body = vec![CustomBody {
        key: "vendor_x".into(),
        value: json!({"on": 1}),
    }];
    let mut rx = OpenAiChatClient::new()
        .stream_chat(&config(base_url), &body_params, &[UIMessage::user("hi")])
        .await
        .unwrap();

    let mut handler = StreamChunkHandler::new(None);
    let mut messages = vec![UIMessage::system("s"), UIMessage::user("hi")];
    let mut saw_finish = false;
    while let Some(chunk) = rx.recv().await {
        let done = matches!(&chunk, Ok(StreamChunk::Finish { .. }));
        handler.handle(&mut messages, chunk.unwrap());
        if done {
            saw_finish = true;
        }
    }
    assert!(saw_finish, "stream must end with Finish");

    let assistant = messages.last().unwrap();
    assert_eq!(assistant.parts.len(), 2);
    assert!(
        matches!(&assistant.parts[0], UIMessagePart::Reasoning { reasoning, .. } if reasoning == "think")
    );
    assert!(
        matches!(&assistant.parts[1], UIMessagePart::Text { text, .. } if text == "Hello world")
    );
    assert_eq!(assistant.usage.as_ref().unwrap().total_tokens, 13);

    // 请求侧：body 字段 + header
    let cap = captured.lock().await;
    let body = &cap.bodies[0];
    assert_eq!(body["model"], json!("mock-model"));
    assert_eq!(body["stream"], json!(true));
    assert_eq!(body["stream_options"], json!({"include_usage": true}));
    assert_eq!(body["vendor_x"], json!({"on": 1}));
    assert_eq!(body["messages"].as_array().unwrap().len(), 1); // 发给 wire 的只有 user 一条
    let headers = &cap.headers[0];
    assert!(headers["Authorization"]
        .to_str()
        .unwrap()
        .starts_with("Bearer sk-"));
    assert_eq!(headers["X-Provider"], "pv");
    assert_eq!(headers["Content-Type"], "application/json");
}

#[tokio::test]
async fn error_status_parsed_from_body() {
    let (base_url, _captured) = spawn_mock(
        vec![r#"{"error":{"message":"invalid api key","code":"invalid_api_key"}}"#.into()],
        StatusCode::UNAUTHORIZED,
    )
    .await;
    let err = OpenAiChatClient::new()
        .stream_chat(&config(base_url), &params(), &[UIMessage::user("hi")])
        .await
        .unwrap_err();
    assert_eq!(err.to_string(), "invalid api key");
}

#[tokio::test]
async fn in_stream_error_mid_flight() {
    let (base_url, _) = spawn_mock(
        vec![
            sse(r#"{"id":"c","choices":[{"delta":{"content":"ok"}}]}"#),
            sse(r#"{"error":{"message":"engine overloaded"}}"#),
        ],
        StatusCode::OK,
    )
    .await;
    let mut rx = OpenAiChatClient::new()
        .stream_chat(&config(base_url), &params(), &[UIMessage::user("hi")])
        .await
        .unwrap();
    let mut texts = Vec::new();
    let mut err = None;
    while let Some(item) = rx.recv().await {
        match item {
            Ok(StreamChunk::TextDelta { text, .. }) => texts.push(text),
            Err(e) => err = Some(e.to_string()),
            _ => {}
        }
    }
    assert_eq!(texts, vec!["ok"]);
    assert_eq!(err.as_deref(), Some("engine overloaded"));
}

#[tokio::test]
async fn eof_without_done_synthesizes_finish() {
    let (base_url, _) = spawn_mock(
        vec![sse(
            r#"{"id":"c","choices":[{"delta":{"content":"half"}}]}"#,
        )],
        StatusCode::OK,
    )
    .await;
    let mut rx = OpenAiChatClient::new()
        .stream_chat(&config(base_url), &params(), &[UIMessage::user("hi")])
        .await
        .unwrap();
    let mut finish = false;
    let mut text = String::new();
    while let Some(item) = rx.recv().await {
        match item.unwrap() {
            StreamChunk::TextDelta { text: t, .. } => text.push_str(&t),
            StreamChunk::Finish { .. } => finish = true,
            _ => {}
        }
    }
    assert_eq!(text, "half");
    assert!(finish, "EOF must synthesize a Finish chunk");
}

#[test]
fn key_rotation_splits() {
    // 单个 key 原样返回
    assert_eq!(pick_api_key("sk-only"), "sk-only");
    // 多 key 拆分后必属其一，且去重
    for _ in 0..20 {
        let k = pick_api_key("a,b\nc  a");
        assert!(["a", "b", "c"].contains(&k.as_str()), "unexpected key {k}");
    }
    // 空 key 透传
    assert_eq!(pick_api_key(""), "");
}

#[tokio::test]
async fn non_streaming_generate_text() {
    let body = json!({
        "id": "cmpl-9",
        "model": "mock",
        "choices": [{
            "index": 0,
            "message": {
                "role": "assistant",
                "reasoning_content": "deep",
                "tool_calls": [{ "id": "c1", "type": "function", "function": { "name": "f", "arguments": "{}" } }],
                "content": "hi",
                "images": [{ "type": "image_url", "image_url": { "url": "data:image/png;base64,AAA" } }]
            },
            "finish_reason": "stop"
        }],
        "usage": { "prompt_tokens": 5, "completion_tokens": 2, "total_tokens": 7, "prompt_tokens_details": { "cached_tokens": 1 } }
    })
    .to_string();
    let (base_url, captured) = spawn_mock(vec![body], StatusCode::OK).await;
    let result = OpenAiChatClient::new()
        .generate_text(&config(base_url), &params(), &[UIMessage::user("hi")])
        .await
        .unwrap();
    assert_eq!(result.id, "cmpl-9");
    assert_eq!(result.model, "mock");
    assert_eq!(result.finish_reason, "stop");
    let usage = result.usage.unwrap();
    assert_eq!(
        (
            usage.prompt_tokens,
            usage.completion_tokens,
            usage.total_tokens,
            usage.cached_tokens
        ),
        (5, 2, 7, 1)
    );
    // part 顺序对齐 Kotlin buildList：reasoning → tool → text → image
    let parts = &result.message.parts;
    assert_eq!(parts.len(), 4);
    assert!(
        matches!(&parts[0], UIMessagePart::Reasoning { reasoning, finished_at, .. } if reasoning == "deep" && finished_at.is_none())
    );
    assert!(
        matches!(&parts[1], UIMessagePart::Tool { tool_call_id, tool_name, input, output, .. }
        if tool_call_id == "c1" && tool_name == "f" && input == "{}" && output.is_empty())
    );
    assert!(matches!(&parts[2], UIMessagePart::Text { text, .. } if text == "hi"));
    // 非流式 image 保留完整 data URL
    assert!(
        matches!(&parts[3], UIMessagePart::Image { url, .. } if url == "data:image/png;base64,AAA")
    );
    // 请求体 stream=false
    let sent = captured.lock().await.bodies.pop().unwrap();
    assert_eq!(sent["stream"], json!(false));
}

#[tokio::test]
async fn non_streaming_unsupported_tool_type_errors() {
    let body = json!({
        "id": "x",
        "choices": [{ "message": { "role": "assistant", "tool_calls": [{ "id": "c1", "type": "custom", "function": { "name": "f", "arguments": "{}" } }] }, "finish_reason": "tool_calls" }]
    })
    .to_string();
    let (base_url, _) = spawn_mock(vec![body], StatusCode::OK).await;
    let err = OpenAiChatClient::new()
        .generate_text(&config(base_url), &params(), &[UIMessage::user("hi")])
        .await
        .unwrap_err();
    assert_eq!(
        err.to_string(),
        "invalid response: tool call type not supported: custom"
    );
}
