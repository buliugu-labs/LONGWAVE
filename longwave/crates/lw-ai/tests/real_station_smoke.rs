//! M5-6 真机冒烟（#[ignore]，手动跑）：
//! 拉真电台 exe（`D:\dev\longwave_station\dist\...\LongwaveStation.exe`，可用
//! `LW_STATION_EXE` 覆盖）+ 本地假 OpenAI 上游 → 建 provider → StationProxyProvider 全程对打。
//!
//! 跑法：`cargo test -p lw-ai --test real_station_smoke -- --ignored --nocapture`

use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use axum::body::Body;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::Router;
use serde_json::{json, Value};

use lw_ai::agent::AiProvider;
use lw_ai::provider::station::{StationConfig, StationProxyProvider};
use lw_ai::provider::types::{GenerationParams, ModelInfo, OpenAiConfig};
use lw_ai::ui::chunk::StreamChunk;
use lw_ai::ui::{MessageRole, UIMessage, UIMessagePart};

/// 真电台进程，Drop 即杀
struct Station {
    child: Child,
}

impl Drop for Station {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// 假 OpenAI 上游：固定回 "你好，电台"
async fn fake_upstream() -> Response {
    let sse = concat!(
        "data: {\"id\":\"chatcmpl-f1\",\"model\":\"fake-model\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"你好\"},\"finish_reason\":null}]}\n\n",
        "data: {\"id\":\"chatcmpl-f1\",\"model\":\"fake-model\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"，电台\"},\"finish_reason\":null}]}\n\n",
        "data: {\"id\":\"chatcmpl-f1\",\"model\":\"fake-model\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n",
        "data: [DONE]\n\n",
    );
    let mut resp = (StatusCode::OK, Body::from(sse)).into_response();
    resp.headers_mut()
        .insert("content-type", "text/event-stream".parse().unwrap());
    resp
}

#[tokio::test]
#[ignore = "需要真电台 exe；手动 cargo test -- --ignored 跑"]
async fn terminal_against_real_station() {
    let exe = std::env::var("LW_STATION_EXE").unwrap_or_else(|_| {
        r"D:\dev\longwave_station\dist\longwave-station-0.1.0-windows-x64\LongwaveStation.exe"
            .into()
    });
    let exe = PathBuf::from(&exe);
    if !exe.exists() {
        eprintln!("跳过：找不到电台 exe {exe:?}（设 LW_STATION_EXE 指定）");
        return;
    }

    // 1. 假上游
    let up_app = Router::new().route("/v1/chat/completions", post(fake_upstream));
    let up_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let up_addr = up_listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(up_listener, up_app).await.unwrap() });

    // 2. 真电台（固定测端口，冲突时改这里）
    const PORT: u16 = 19531;
    // /v1 恒要求 Bearer 且 token 必须有 owner（users/tokens 明文引导，落盘即哈希）
    const TOKEN: &str = "lw_0123456789abcdef0123456789abcdef";
    let work = std::env::temp_dir().join(format!("lw-station-smoke-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&work).unwrap();
    let cfg = json!({
        "host": "127.0.0.1",
        "port": PORT,
        "root": work.join("webdav-data").to_string_lossy().replace('\\', "/"),
        "mount": "/dav",
        "adminMount": "/admin",
        "usersFile": work.join("users.json").to_string_lossy().replace('\\', "/"),
        "tokensFile": work.join("tokens.json").to_string_lossy().replace('\\', "/"),
        "providersFile": work.join("providers.json").to_string_lossy().replace('\\', "/"),
        "providerSecretsFile": work.join("provider-secrets.json").to_string_lossy().replace('\\', "/"),
        "logFile": "",
        "users": { "tester": "station-smoke-pass" },
        "tokens": { "tester": TOKEN },
        "adminUser": "", "adminPassword": ""
    });
    let cfg_path = work.join("station.json");
    std::fs::write(&cfg_path, cfg.to_string()).unwrap();
    let station = Station {
        child: Command::new(&exe)
            .args(["--config", cfg_path.to_str().unwrap()])
            .current_dir(&work)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    };
    let station_url = format!("http://127.0.0.1:{PORT}");

    // 3. 等服务就绪（无用户 = 开放模式，/v1 不校验 token）
    let http = reqwest::Client::new();
    let mut ready = false;
    for _ in 0..40 {
        if http
            .get(format!("{station_url}/v1/providers"))
            .bearer_auth(TOKEN)
            .send()
            .await
            .map(|r| r.status().is_success())
            .unwrap_or(false)
        {
            ready = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(ready, "电台没起来？");

    // 4. 建 provider 指向假上游
    let created = http
        .post(format!("{station_url}/v1/providers"))
        .bearer_auth(TOKEN)
        .json(&json!({
            "name": "FakeLocal",
            "kind": "openai",
            "baseUrl": format!("http://{up_addr}/v1"),
            "apiKey": "sk-test",
            "models": [{ "modelId": "fake-model" }]
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(created.status(), StatusCode::CREATED);
    let provider_id = created.json::<Value>().await.unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();

    // 5. 终端 provider 全程对打
    let proxy = StationProxyProvider::new(StationConfig {
        base_url: station_url,
        token: TOKEN.into(),
    });
    let config = OpenAiConfig {
        id: provider_id,
        ..Default::default()
    };
    let mut params = GenerationParams::new(ModelInfo {
        model_id: "fake-model".into(),
        ..Default::default()
    });
    params.temperature = Some(0.3);
    let messages = vec![UIMessage::builder(MessageRole::User)
        .parts(vec![UIMessagePart::Text {
            text: "ping".into(),
            metadata: None,
        }])
        .build()];

    let mut rx = proxy
        .stream_text(&config, &messages, &params)
        .await
        .unwrap();
    let mut text = String::new();
    let mut finish = None;
    let mut usage = None;
    let mut seq_seen = Vec::new();
    while let Some(item) = rx.recv().await {
        match item.unwrap() {
            StreamChunk::TextDelta { text: t, .. } => text.push_str(&t),
            StreamChunk::Usage { usage: u } => usage = Some(u.total_tokens),
            StreamChunk::Finish {
                response_id, model, ..
            } => {
                finish = Some((response_id, model));
                seq_seen.push("finish");
            }
            _ => {}
        }
    }
    assert_eq!(text, "你好，电台", "经真电台代理的流式内容");
    assert_eq!(usage, None, "假上游没发 usage 事件");
    assert!(seq_seen.len() == 1, "finish 恒最后且只一次");
    let (rid, model) = finish.expect("finish 事件");
    assert_eq!(rid.as_deref(), Some("chatcmpl-f1"));
    assert_eq!(model.as_deref(), Some("fake-model"));

    // 6. 非流式折叠路径
    let folded = proxy
        .generate_text(&config, &messages, &params)
        .await
        .unwrap();
    assert_eq!(folded.finish_reason, "stop");
    assert_eq!(
        folded.message.parts,
        vec![UIMessagePart::Text {
            text: "你好，电台".into(),
            metadata: None
        }]
    );

    // 7. 未知 providerRef → 契约错误映射（404 provider_not_found）
    let bad = OpenAiConfig {
        id: "prov_nope".into(),
        ..Default::default()
    };
    let err = proxy
        .stream_text(&bad, &messages, &params)
        .await
        .unwrap_err()
        .to_string();
    assert!(err.contains("provider_not_found"), "{err}");

    drop(station);
    let _ = std::fs::remove_dir_all(&work);
}
