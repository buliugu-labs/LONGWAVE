//! M5-6 端到端：StationProxyProvider 对打本地假电台（axum）。
//! 覆盖 STATION_API v0.3 §1.4 的 wire 形状：信封 {v,seq,event}、keep-alive 注释、
//! 未知事件类型跳过、流中 error 信封、EOF 无 finish、建连前 502、generate_text 折叠。

use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::extract::{Json, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::Router;
use serde_json::{json, Value};

use lw_ai::agent::AiProvider;
use lw_ai::provider::station::{StationConfig, StationProxyProvider};
use lw_ai::provider::types::{AiTool, GenerationParams, ModelInfo, OpenAiConfig, ReasoningLevel};
use lw_ai::ui::chunk::StreamChunk;
use lw_ai::ui::{MessageRole, UIMessage, UIMessagePart};

/// (status, content-type, body, 收到的请求捕获)
type FakeState = (u16, &'static str, String, Arc<Mutex<Option<Value>>>);

async fn fake_handler(
    State((status, ctype, body, captured)): State<FakeState>,
    headers: HeaderMap,
    req: Json<Value>,
) -> Response {
    let mut hs = serde_json::Map::new();
    for (k, v) in &headers {
        hs.insert(k.as_str().to_lowercase(), json!(v.to_str().unwrap_or("")));
    }
    *captured.lock().unwrap() = Some(json!({ "body": req.0, "headers": Value::Object(hs) }));
    let mut resp = (
        StatusCode::from_u16(status).unwrap(),
        Body::from(body.clone()),
    )
        .into_response();
    resp.headers_mut()
        .insert("content-type", ctype.parse().unwrap());
    resp
}

async fn spawn_station(
    status: u16,
    ctype: &'static str,
    body: String,
) -> (String, Arc<Mutex<Option<Value>>>) {
    let captured = Arc::new(Mutex::new(None));
    let app = Router::new()
        .route("/v1/chat/stream", post(fake_handler))
        .with_state((status, ctype, body, captured.clone()));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (addr, captured)
}

fn provider(addr: &str) -> StationProxyProvider {
    StationProxyProvider::new(StationConfig {
        base_url: addr.to_string(),
        token: "lw_token".into(),
    })
}

fn config() -> OpenAiConfig {
    OpenAiConfig {
        id: "prov_fake".into(),
        ..Default::default()
    }
}

fn params() -> GenerationParams {
    let mut p = GenerationParams::new(ModelInfo {
        model_id: "gpt-4o".into(),
        ..Default::default()
    });
    p.temperature = Some(0.5);
    p.reasoning_level = ReasoningLevel::High;
    p.tools = vec![AiTool {
        name: "read_file".into(),
        description: "Read a file".into(),
        parameters: Some(json!({"type": "object", "properties": {"path": {"type": "string"}}})),
    }];
    p
}

fn messages() -> Vec<UIMessage> {
    vec![UIMessage::builder(MessageRole::User)
        .parts(vec![UIMessagePart::Text {
            text: "hi".into(),
            metadata: None,
        }])
        .build()]
}

const OK_SSE: &str = concat!(
    ": keep-alive\n\n",
    "data: {\"v\":1,\"seq\":1,\"event\":{\"type\":\"some_future_event\",\"data\":1}}\n\n",
    "data: {\"v\":1,\"seq\":2,\"event\":{\"type\":\"text_start\",\"id\":\"t1\",\"metadata\":null}}\n\n",
    "data: {\"v\":1,\"seq\":3,\"event\":{\"type\":\"text_delta\",\"id\":\"t1\",\"text\":\"你好\",\"metadata\":null}}\n\n",
    "data: {\"v\":1,\"seq\":4,\"event\":{\"type\":\"text_delta\",\"id\":\"t1\",\"text\":\"世界\",\"metadata\":null}}\n\n",
    "data: {\"v\":1,\"seq\":5,\"event\":{\"type\":\"text_end\",\"id\":\"t1\"}}\n\n",
    "data: {\"v\":1,\"seq\":6,\"event\":{\"type\":\"usage\",\"usage\":{\"promptTokens\":10,\"completionTokens\":2,\"cachedTokens\":0,\"totalTokens\":12}}}\n\n",
    "data: {\"v\":1,\"seq\":7,\"event\":{\"type\":\"finish\",\"finishReason\":\"stop\",\"responseId\":\"cmpl-9\",\"model\":\"gpt-4o\"}}\n\n",
);

#[tokio::test]
async fn stream_happy_path_envelope_and_request_shape() {
    let (addr, captured) = spawn_station(200, "text/event-stream", OK_SSE.into()).await;
    let mut rx = provider(&addr)
        .stream_text(&config(), &messages(), &params())
        .await
        .unwrap();

    use StreamChunk::*;
    let mut got = Vec::new();
    while let Some(item) = rx.recv().await {
        got.push(item.unwrap());
    }
    // 未知事件类型 + keep-alive 注释被跳过，剩 6 个
    assert_eq!(
        got,
        vec![
            TextStart {
                id: "t1".into(),
                metadata: None
            },
            TextDelta {
                id: "t1".into(),
                text: "你好".into(),
                metadata: None
            },
            TextDelta {
                id: "t1".into(),
                text: "世界".into(),
                metadata: None
            },
            TextEnd { id: "t1".into() },
            Usage {
                usage: lw_ai::ui::TokenUsage {
                    prompt_tokens: 10,
                    completion_tokens: 2,
                    cached_tokens: 0,
                    total_tokens: 12,
                }
            },
            Finish {
                finish_reason: Some("stop".into()),
                response_id: Some("cmpl-9".into()),
                model: Some("gpt-4o".into()),
            },
        ]
    );

    let cap = captured.lock().unwrap().take().unwrap();
    let body = &cap["body"];
    assert_eq!(
        body["providerRef"],
        json!("prov_fake"),
        "providerRef = config.id"
    );
    assert_eq!(body["model"], json!("gpt-4o"));
    assert!(body["sessionId"].is_string());
    assert_eq!(body["messages"][0]["parts"][0]["text"], json!("hi"));
    assert_eq!(body["options"]["temperature"], json!(0.5));
    assert_eq!(body["options"]["reasoningLevel"], json!("high"));
    assert_eq!(body["options"]["tools"][0]["name"], json!("read_file"));
    assert_eq!(
        body["options"]["tools"][0]["parameters"]["type"],
        json!("object")
    );
    let headers = &cap["headers"];
    assert_eq!(headers["authorization"], json!("Bearer lw_token"));
    assert_eq!(headers["x-lw-protocol"], json!("1"));
    assert_eq!(
        headers["x-session-id"], body["sessionId"],
        "X-Session-ID 与 body 同步"
    );
}

#[tokio::test]
async fn midstream_error_event_terminates() {
    let sse = concat!(
        "data: {\"v\":1,\"seq\":1,\"event\":{\"type\":\"text_start\",\"id\":\"t1\",\"metadata\":null}}\n\n",
        "data: {\"v\":1,\"seq\":2,\"event\":{\"type\":\"text_delta\",\"id\":\"t1\",\"text\":\"partial\",\"metadata\":null}}\n\n",
        "data: {\"v\":1,\"seq\":3,\"error\":{\"code\":\"upstream_error\",\"message\":\"connection reset\"}}\n\n",
    );
    let (addr, _) = spawn_station(200, "text/event-stream", sse.into()).await;
    let mut rx = provider(&addr)
        .stream_text(&config(), &messages(), &params())
        .await
        .unwrap();
    assert!(rx.recv().await.unwrap().is_ok());
    assert!(rx.recv().await.unwrap().is_ok());
    let err = rx.recv().await.unwrap().unwrap_err();
    let msg = err.to_string();
    assert!(
        msg.contains("upstream_error") && msg.contains("connection reset"),
        "{msg}"
    );
    assert!(rx.recv().await.is_none(), "错误后通道即关");
}

#[tokio::test]
async fn eof_without_finish_is_transport_error() {
    let sse = "data: {\"v\":1,\"seq\":1,\"event\":{\"type\":\"text_start\",\"id\":\"t1\",\"metadata\":null}}\n\n";
    let (addr, _) = spawn_station(200, "text/event-stream", sse.into()).await;
    let mut rx = provider(&addr)
        .stream_text(&config(), &messages(), &params())
        .await
        .unwrap();
    assert!(rx.recv().await.unwrap().is_ok());
    let err = rx.recv().await.unwrap().unwrap_err();
    assert!(err.to_string().contains("closed before finish"), "{err}");
}

#[tokio::test]
async fn prestream_502_maps_to_http_error() {
    let (addr, _) = spawn_station(
        502,
        "application/json",
        json!({"error": {"code": "upstream_error", "message": "dial tcp: failed"}}).to_string(),
    )
    .await;
    let err = provider(&addr)
        .stream_text(&config(), &messages(), &params())
        .await
        .unwrap_err();
    assert_eq!(err.to_string(), "upstream_error: dial tcp: failed");
    match err {
        lw_ai::provider::types::ProviderError::Http { status, .. } => {
            assert_eq!(status, Some(502));
        }
        other => panic!("expected Http, got {other:?}"),
    }
}

#[tokio::test]
async fn generate_text_folds_stream() {
    let (addr, _) = spawn_station(200, "text/event-stream", OK_SSE.into()).await;
    let result = provider(&addr)
        .generate_text(&config(), &messages(), &params())
        .await
        .unwrap();
    assert_eq!(result.id, "cmpl-9");
    assert_eq!(result.model, "gpt-4o");
    assert_eq!(result.finish_reason, "stop");
    assert_eq!(result.usage.unwrap().total_tokens, 12);
    assert_eq!(result.message.role, MessageRole::Assistant);
    assert_eq!(
        result.message.parts,
        vec![UIMessagePart::Text {
            text: "你好世界".into(),
            metadata: None
        }]
    );
}

#[test]
fn station_config_settings_parsing() {
    use lw_ai::provider::station::StationConfig as C;
    assert_eq!(C::from_settings(&json!({})), None);
    assert_eq!(
        C::from_settings(
            &json!({"stationConfig": {"enabled": false, "baseUrl": "http://h:19080", "token": "t"}})
        ),
        None
    );
    assert_eq!(
        C::from_settings(
            &json!({"stationConfig": {"enabled": true, "baseUrl": "http://h:19080/", "token": " t "}})
        ),
        Some(C {
            base_url: "http://h:19080".into(),
            token: " t ".into()
        })
    );
    assert_eq!(
        C::from_settings(&json!({"stationConfig": {"enabled": true, "baseUrl": "", "token": "t"}})),
        None,
        "缺地址不算启用"
    );
    // 规范化：缺 scheme 补 http；误粘的 /dav 去掉；https 保留
    assert_eq!(
        C::from_settings(&json!({
            "stationConfig": {"enabled": true, "baseUrl": " 192.168.1.16:19080/dav/ ", "token": "t"}
        })),
        Some(C {
            base_url: "http://192.168.1.16:19080".into(),
            token: "t".into()
        })
    );
    assert_eq!(
        C::from_settings(&json!({
            "stationConfig": {"enabled": true, "baseUrl": "https://station.example.com/dav", "token": "t"}
        })),
        Some(C {
            base_url: "https://station.example.com".into(),
            token: "t".into()
        })
    );
    assert_eq!(
        C::from_settings(&json!({
            "stationConfig": {"enabled": true, "baseUrl": "http://192.168.1.16:19080", "token": "t"}
        })),
        Some(C {
            base_url: "http://192.168.1.16:19080".into(),
            token: "t".into()
        })
    );
}
