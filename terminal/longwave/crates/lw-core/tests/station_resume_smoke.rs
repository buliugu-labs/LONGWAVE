//! #29 e2e 烟测（#[ignore]，手动跑）：对**活着的**电台实例验证 S1+S2 集成闭环。
//!
//! 流程：发含 `slow` 的消息走真 StationProxyProvider 流 → 拿 meta jobId + 几段
//! chunk 后 drop rx（模拟终端死亡/断连）→ 电台脱管继续跑 → 按杀进程形态落
//! assistant {jobId, partsFrom}（①a flush 的盘上形态）→ resume_interrupted
//! 全量重放 + tail 实时续流到 Finish → 验 assistant finished + 全文在库。
//!
//! 跑法：`cargo test -p lw-core --test station_resume_smoke -- --ignored --nocapture`
//! 环境：LW_E2E_STATION（默认 http://127.0.0.1:19380，大肥鱼 WSL e2e 实例）、
//! LW_E2E_TOKEN（默认 lw_e2e_0123456789abcdef0123456789abcdef）。
//! mock 上游按消息文本关键词控速：`slow` → 90×0.5s ≈ 45s。

use std::sync::Arc;

use lw_ai::agent::AiProvider;
use lw_ai::provider::station::{StationConfig, StationProxyProvider};
use lw_ai::provider::types::{GenerationParams, ModelInfo, OpenAiConfig};
use lw_ai::ui::chunk::StreamChunk;
use lw_ai::ui::{MessageRole, UIMessage, UIMessagePart};
use lw_core::conversation::Conversation;
use lw_core::db::Db;
use lw_core::resume::resume_interrupted;
use lw_core::{ChatService, SettingsStore};
use serde_json::json;

#[tokio::test]
#[ignore = "需要活电台实例（大肥鱼 WSL e2e 实例）；手动 cargo test -- --ignored 跑"]
async fn slow_generation_survives_disconnect_and_resumes() {
    let base =
        std::env::var("LW_E2E_STATION").unwrap_or_else(|_| "http://127.0.0.1:19380".into());
    let token = std::env::var("LW_E2E_TOKEN")
        .unwrap_or_else(|_| "lw_e2e_0123456789abcdef0123456789abcdef".into());
    let station = Arc::new(StationProxyProvider::new(StationConfig {
        base_url: base.clone(),
        token,
    }));

    // 1. 种子会话：user 消息含 slow（mock 按关键词控速 45s）
    let db = Arc::new(Db::in_memory().unwrap());
    let mut conv = Conversation::new("conv-e2e-smoke", "assistant-1");
    conv.upsert_message("node-1", UIMessage::user("slow smoke test please"));
    db.save_conversation(&conv.to_row(), &conv.to_node_rows())
        .unwrap();

    // 2. 真流开打：拿 jobId + 前几段 chunk 后 drop rx（终端死亡模拟：连接关、
    //    电台脱管继续跑）
    let config = OpenAiConfig {
        id: "prov_0123456789abcdef".into(),
        ..Default::default()
    };
    let params = GenerationParams::new(ModelInfo {
        id: "model_0123456789abcdef".into(),
        model_id: "mock-e2e".into(),
        display_name: "Mock E2E".into(),
        ..Default::default()
    });
    let messages = vec![UIMessage::user("slow smoke test please")];
    let mut rx = station
        .stream_text(&config, &messages, &params)
        .await
        .expect("station stream 应开流成功");

    let mut job_id: Option<String> = None;
    let mut chunks_seen = 0usize;
    while let Some(item) = rx.recv().await {
        match item.expect("流内不应有错误帧") {
            StreamChunk::Meta { job_id: j } => {
                assert!(job_id.is_none(), "meta 应只来一次");
                job_id = Some(j);
            }
            StreamChunk::Finish { .. } => panic!("断连前不应收到 Finish"),
            _ => {
                chunks_seen += 1;
                if chunks_seen >= 5 {
                    break;
                }
            }
        }
    }
    drop(rx);
    let job_id = job_id.expect("meta 首帧应带 jobId");
    eprintln!("jobId = {job_id}，断连前已收 {chunks_seen} 段 chunk");

    // 3. 杀进程盘上形态：assistant 未完成 + {jobId, partsFrom} metadata
    //    （①a jobId flush 写的就是这形状）
    let row = db
        .get_conversation("conv-e2e-smoke")
        .unwrap()
        .expect("会话应在库");
    let nodes = db.load_nodes("conv-e2e-smoke").unwrap();
    let mut conv = Conversation::from_db(row, nodes).unwrap();
    let mut assistant = UIMessage::builder(MessageRole::Assistant)
        .id("msg-e2e-smoke")
        .build();
    assistant.metadata = Some(json!({"jobId": job_id, "partsFrom": 0}));
    conv.upsert_message("node-1", assistant);
    db.save_conversation(&conv.to_row(), &conv.to_node_rows())
        .unwrap();

    // 4. resume_interrupted（启动扫描角色）：job 还在跑 → 重放 + tail 实时续流
    //    到 Finish（~45s）。S3② 签名吃 ChatServiceRef（session-aware 回写；
    //    烟测不开 session → 走直写 db 路径，行为同旧版）
    let settings_path =
        std::env::temp_dir().join(format!("lw-smoke-settings-{}.json", uuid::Uuid::new_v4()));
    let store = SettingsStore::open(&settings_path, json!({})).await.unwrap();
    let provider_dyn: Arc<dyn AiProvider> = station.clone();
    let chat = ChatService::new(db.clone(), store, provider_dyn);
    let t0 = std::time::Instant::now();
    let done = resume_interrupted(chat, station.clone()).await;
    let _ = std::fs::remove_file(&settings_path);
    eprintln!("resume_interrupted: done={done}，耗时 {:.1}s", t0.elapsed().as_secs_f64());
    assert_eq!(done, 1, "应补全 1 条");

    // 5. 库内验证：assistant finished + 无 resumeFailed + 全文在
    let row = db
        .get_conversation("conv-e2e-smoke")
        .unwrap()
        .expect("会话应在库");
    let nodes = db.load_nodes("conv-e2e-smoke").unwrap();
    let conv = Conversation::from_db(row, nodes).unwrap();
    let assistant = conv
        .message_nodes
        .iter()
        .find_map(|n| n.messages.iter().find(|m| m.id == "msg-e2e-smoke"))
        .expect("assistant 消息应在");
    assert!(assistant.finished_at.is_some(), "Finish 后应置 finished_at");
    assert!(
        assistant
            .metadata
            .as_ref()
            .map(|m| m.get("resumeFailed").is_none())
            .unwrap_or(true),
        "补全成功不应带 resumeFailed"
    );
    let text: String = assistant
        .parts
        .iter()
        .filter_map(|p| match p {
            UIMessagePart::Text { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert!(!text.is_empty(), "全文应在库: parts={:?}", assistant.parts);
    eprintln!("补全完成：parts={} 段，文本 {} 字", assistant.parts.len(), text.chars().count());
}
