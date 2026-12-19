//! #29 S2：station 模式中断回复补全（resume）。
//!
//! 启动时扫描 finishedAt=null + metadata.jobId 的助手消息（脱管 job 存在过、
//! 终端死在半路），经 `GET /v1/chat/resume?job_id=&from_seq=1` 全量重放折叠，
//! 把回复补完整。合约（大肥鱼 12-19 冻结 + 18:06 补充）：
//! - resume 首帧恒为 meta（jobId 同值）；chunk 按 seq 原样重放；
//! - finished → 重放到 Finish chunk 后直接关流（handler Finish 分支自动置
//!   finished_at + 合并 Usage）；
//! - cancelled / job_aborted / upstream_error → 重放已有 chunk 后补一帧
//!   `{"v":1,"seq":last+1,"error":{code,message}}`（无 event 字段）→ 保持
//!   「已中断」+ metadata.resumeFailed 记原因；
//! - 404 job_not_found（过期/非本人/不存在，三态不分辨）→ 同上终态；
//! - 传输错误（电台不可达）→ 不标记，下次启动重试。
//!
//! 折叠语义：保留 parts[..partsFrom]（前序工具 step 的 parts），新 handler 从零
//! 折叠重放 chunk（Meta 被 handler 忽略；part id 映射每 step 独立，跨 job 无碰撞）。
//!
//! 并发边界（S3② 收口）：会话已加载（用户正开着）→ 回写走 session.update +
//! flush（与用户动作串行化 + 变更实时广播 UI）；未加载 → 直写 db（无 session
//! 即无竞态）。

use std::sync::Arc;

use async_trait::async_trait;
use lw_ai::provider::station::StationProxyProvider;
use lw_ai::provider::types::ProviderError;
use lw_ai::ui::chunk::StreamChunk;
use lw_ai::ui::handler::StreamChunkHandler;
use lw_ai::ui::{MessageRole, UIMessage};
use serde_json::{json, Value};
use tokio::sync::mpsc;

use crate::chat::ChatServiceRef;
use crate::conversation::Conversation;

/// resume 传输抽象：生产 = `StationProxyProvider`，测试 = mock
#[async_trait]
pub trait ResumeTransport: Send + Sync {
    async fn resume_job(
        &self,
        job_id: &str,
        from_seq: i64,
    ) -> Result<mpsc::UnboundedReceiver<Result<StreamChunk, ProviderError>>, ProviderError>;
}

#[async_trait]
impl ResumeTransport for StationProxyProvider {
    async fn resume_job(
        &self,
        job_id: &str,
        from_seq: i64,
    ) -> Result<mpsc::UnboundedReceiver<Result<StreamChunk, ProviderError>>, ProviderError> {
        // 同名固有方法优先于 trait 方法解析，这里显式点名避免歧义
        StationProxyProvider::resume_stream(self, job_id, from_seq).await
    }
}

/// 中断回复候选：会话/节点定位 + job 信息
#[derive(Debug, Clone)]
pub struct InterruptedReply {
    pub conversation_id: String,
    pub node_id: String,
    pub message: UIMessage,
    pub job_id: String,
    /// 该回复当前 step 的起始 part 数（重放折叠时保留其前的 parts）
    pub parts_from: usize,
}

/// 扫描会话里的中断候选：assistant + finished_at=None + metadata.jobId 在 +
/// 未标 resumeFailed（终态不重试；电台不可达不标记、下次启动再试）
pub fn find_interrupted(conv: &Conversation) -> Vec<InterruptedReply> {
    let mut out = Vec::new();
    for node in &conv.message_nodes {
        for msg in &node.messages {
            if msg.role != MessageRole::Assistant || msg.finished_at.is_some() {
                continue;
            }
            let Some(md) = msg.metadata.as_ref() else {
                continue;
            };
            let Some(job_id) = md.get("jobId").and_then(Value::as_str) else {
                continue;
            };
            if md.get("resumeFailed").is_some() {
                continue;
            }
            let parts_from = md.get("partsFrom").and_then(Value::as_u64).unwrap_or(0) as usize;
            out.push(InterruptedReply {
                conversation_id: conv.id.clone(),
                node_id: node.id.clone(),
                message: msg.clone(),
                job_id: job_id.to_string(),
                parts_from,
            });
        }
    }
    out
}

/// 单条 resume 的结果
#[derive(Debug, PartialEq)]
pub enum ResumeOutcome {
    /// Finish chunk 收到——handler 已置 finished_at；resumeFailed 标记（若有）清除
    Finished,
    /// job 终态异常（cancelled/job_aborted/upstream_error/job_not_found）：
    /// 内容已折到断点，保持「已中断」+ metadata.resumeFailed 记原因
    Failed(String),
    /// 电台不可达（开流传输错误 / 流中途断开）：不标记不落库，下次启动重试
    Unreachable,
}

/// 把重放流折进中断消息：parts[..partsFrom] 保留，其余从零折叠。
/// 流以 Finish 收尾 → Finished；以 error/断流收尾 → Failed(原因)（内容保留断点前）。
pub async fn fold_resume(
    base: &UIMessage,
    mut rx: mpsc::UnboundedReceiver<Result<StreamChunk, ProviderError>>,
) -> (UIMessage, ResumeOutcome) {
    let mut kept = base.clone();
    let from = base
        .metadata
        .as_ref()
        .and_then(|m| m.get("partsFrom"))
        .and_then(Value::as_u64)
        .unwrap_or(0) as usize;
    kept.parts.truncate(from.min(kept.parts.len()));
    kept.finished_at = None; // 重折期间保持「中断」态；Finish 到达由 handler 置回

    let mut handler = StreamChunkHandler::new(base.model_id.clone());
    let mut holder = vec![kept];
    let mut saw_finish = false;
    let mut err: Option<ProviderError> = None;
    while let Some(item) = rx.recv().await {
        match item {
            Ok(chunk) => {
                if matches!(chunk, StreamChunk::Finish { .. }) {
                    saw_finish = true;
                }
                handler.handle(&mut holder, chunk);
            }
            Err(e) => {
                err = Some(e);
                break;
            }
        }
    }
    let mut msg = holder.pop().expect("handler keeps the message");
    if saw_finish {
        // job 完整：清终态标记（若有）
        if let Some(obj) = msg.metadata.as_mut().and_then(Value::as_object_mut) {
            obj.remove("resumeFailed");
        }
        (msg, ResumeOutcome::Finished)
    } else {
        // 错误类型分流（大肥鱼复核②）：SSE error 帧（cancelled/job_aborted/
        // upstream_error，spawn_sse_parse 包成 Http）= job 终态 → 标记落库；
        // Transport（电台/网络中途断）及其余模糊形态 → 不标记不落库，下次
        // 启动重试（一次 Wi-Fi 抖动不该把还可补全的回复永久截断）
        match &err {
            Some(ProviderError::Http { message, .. }) => {
                let md = msg.metadata.get_or_insert_with(|| json!({}));
                if let Some(obj) = md.as_object_mut() {
                    obj.insert("resumeFailed".into(), json!(message.clone()));
                }
                (msg, ResumeOutcome::Failed(message.clone()))
            }
            _ => (msg, ResumeOutcome::Unreachable),
        }
    }
}

/// 单条候选：开流失败分类（job_not_found → 终态；其余 → 不可达），成功则折叠
pub async fn resume_one(
    station: &dyn ResumeTransport,
    cand: &InterruptedReply,
) -> (UIMessage, ResumeOutcome) {
    // from_seq=1 全量重放（大肥鱼 18:06 ③：符合 log 语义，不依赖 seq 跟踪）
    let rx = match station.resume_job(&cand.job_id, 1).await {
        Ok(rx) => rx,
        Err(e) => {
            let reason = match &e {
                ProviderError::Http { message, .. } => message.clone(),
                _ => e.to_string(),
            };
            return if reason.starts_with("job_not_found") {
                // 过期/非本人/不存在：内容保持断点样，记终态原因
                let mut msg = cand.message.clone();
                let md = msg.metadata.get_or_insert_with(|| json!({}));
                if let Some(obj) = md.as_object_mut() {
                    obj.insert("resumeFailed".into(), json!(reason));
                }
                (msg, ResumeOutcome::Failed(reason))
            } else {
                (cand.message.clone(), ResumeOutcome::Unreachable)
            };
        }
    };
    fold_resume(&cand.message, rx).await
}

/// 扫描全部会话 → 逐条补全中断回复。返回补全条数（Finished）。
/// 电台不可达即整轮早停（剩余 resume 同因必败）。
///
/// 回写分流（S3② 并发收口）：会话已加载（用户正开着该会话）→ 走
/// session.update + flush——与用户动作串行化，消除「resume 直写 db 被
/// session flush 覆盖」竞态，且变更实时广播 UI；未加载 → 直写 db（无
/// session 即无竞态）。
pub async fn resume_interrupted(
    chat: ChatServiceRef,
    station: Arc<StationProxyProvider>,
) -> usize {
    resume_interrupted_with(chat, &*station).await
}

/// 可测核心（S3②）：transport 抽象——生产 = StationProxyProvider，单测 = mock
/// （session 回写路径不依赖活电台）。
pub async fn resume_interrupted_with(
    chat: ChatServiceRef,
    station: &dyn ResumeTransport,
) -> usize {
    let db = chat.db().clone();
    let ids: Vec<String> = match db.with_conn(|c| {
        let mut stmt = c.prepare("SELECT id FROM conversation")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        let ids = rows.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(ids)
    }) {
        Ok(ids) => ids,
        Err(e) => {
            tracing::warn!("#29 resume: 会话列表读取失败: {e}");
            return 0;
        }
    };

    let mut done = 0usize;
    'outer: for cid in ids {
        let Ok(Some(row)) = db.get_conversation(&cid) else {
            continue;
        };
        let Ok(nodes) = db.load_nodes(&cid) else {
            continue;
        };
        let Ok(mut conv) = Conversation::from_db(row, nodes) else {
            continue;
        };
        let cands = find_interrupted(&conv);
        if cands.is_empty() {
            continue;
        }
        let mut changed = false;
        let mut unreachable = false;
        for cand in &cands {
            let (msg, outcome) = resume_one(station, cand).await;
            match &outcome {
                ResumeOutcome::Finished => {
                    done += 1;
                    tracing::info!(
                        conversation = %cid,
                        job = %cand.job_id,
                        "#29 resume: 中断回复已补全"
                    );
                }
                ResumeOutcome::Failed(reason) => {
                    tracing::warn!(conversation = %cid, job = %cand.job_id, "resume 终态: {reason}");
                }
                ResumeOutcome::Unreachable => {
                    tracing::info!(job = %cand.job_id, "station 不可达，下次启动重试");
                    unreachable = true;
                    break;
                }
            }
            // 有实质变化才回写（Finished：finished_at/内容；Failed：resumeFailed
            // 标记）；Unreachable 不落库不标记（下次启动整轮重试，大肥鱼复核②）。
            // S3② 分流：会话已加载（用户正开着）→ session.update + flush（与用户
            // 动作串行化 + 实时广播 UI）；未加载 → 直写 db（无 session 即无竞态）
            let differs = msg.metadata != cand.message.metadata
                || msg.finished_at != cand.message.finished_at
                || msg.parts != cand.message.parts;
            if differs && !matches!(outcome, ResumeOutcome::Unreachable) {
                let session = chat.manager().get(&cid).filter(|s| s.is_initialized());
                if let Some(session) = session {
                    let node_id = cand.node_id.clone();
                    let m = msg.clone();
                    session.update(move |c| {
                        let mut next = c.clone();
                        next.upsert_message(&node_id, m);
                        // 补全 = finishGeneration 等价物：bump updated_at（同 db 路径口径）
                        next.updated_at = std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map(|d| d.as_millis() as i64)
                            .unwrap_or(next.updated_at);
                        next
                    });
                    if let Err(e) = session.flush().await {
                        tracing::warn!("#29 resume: {cid} session flush 失败: {e}");
                    }
                } else {
                    conv.upsert_message(&cand.node_id, msg);
                    changed = true;
                }
            }
        }
        if changed {
            // 补全 = finishGeneration 等价物：bump updated_at（Kotlin 只在 finish
            // bump 的同款口径）
            conv.updated_at = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis() as i64)
                .unwrap_or(conv.updated_at);
            if let Err(e) = db.save_conversation(&conv.to_row(), &conv.to_node_rows()) {
                tracing::warn!("#29 resume: {cid} 落库失败: {e}");
            }
        }
        if unreachable {
            break 'outer;
        }
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;
    use lw_ai::ui::part::UIMessagePart;

    fn interrupted_msg(job_id: &str, parts_from: u64, extra_text: Option<&str>) -> UIMessage {
        let mut msg = UIMessage::builder(MessageRole::Assistant)
            .part(UIMessagePart::text("half text"))
            .build();
        msg.finished_at = None;
        msg.metadata = Some(json!({
            "jobId": job_id,
            "partsFrom": parts_from,
        }));
        if let Some(t) = extra_text {
            // partsFrom 之前的保留 parts 模拟：额外文本 part 放在索引 0
            msg.parts.insert(0, UIMessagePart::text(t));
        }
        msg
    }

    fn conv_with(msg: UIMessage) -> Conversation {
        let mut conv = Conversation::new("conv-1", "assistant-1");
        conv.upsert_message("node-1", msg);
        conv
    }

    #[test]
    fn find_interrupted_picks_job_marked_unfinished_assistant() {
        let good = interrupted_msg("lwjob_a", 0, None);
        let mut conv = conv_with(good.clone());

        // 各种不候选：finished / 无 metadata / 无 jobId / 已标 resumeFailed / user
        let mut finished = good.clone();
        finished.finished_at = Some("2026-12-19T10:00:00".into());
        conv.upsert_message("node-2", finished);
        let mut no_md = good.clone();
        no_md.metadata = None;
        conv.upsert_message("node-3", no_md);
        let mut no_job = UIMessage::builder(MessageRole::Assistant).build();
        no_job.metadata = Some(json!({"partsFrom": 0}));
        conv.upsert_message("node-4", no_job);
        let mut dead = good.clone();
        dead.metadata = Some(json!({"jobId": "lwjob_d", "resumeFailed": "job_not_found: x"}));
        conv.upsert_message("node-5", dead);
        conv.upsert_message("node-6", UIMessage::user("hi"));

        let cands = find_interrupted(&conv);
        assert_eq!(cands.len(), 1, "cands={cands:?}");
        assert_eq!(cands[0].job_id, "lwjob_a");
        assert_eq!(cands[0].node_id, "node-1");
        assert_eq!(cands[0].conversation_id, "conv-1");
    }

    fn script_rx(
        items: Vec<Result<StreamChunk, ProviderError>>,
    ) -> mpsc::UnboundedReceiver<Result<StreamChunk, ProviderError>> {
        let (tx, rx) = mpsc::unbounded_channel();
        for it in items {
            let _ = tx.send(it);
        }
        rx
    }

    fn text_chunks(id: &str, text: &str) -> Vec<Result<StreamChunk, ProviderError>> {
        vec![
            Ok(StreamChunk::Meta {
                job_id: "lwjob_r".into(),
            }),
            Ok(StreamChunk::TextStart {
                id: id.into(),
                metadata: None,
            }),
            Ok(StreamChunk::TextDelta {
                id: id.into(),
                text: text.into(),
                metadata: None,
            }),
            Ok(StreamChunk::TextEnd { id: id.into() }),
            Ok(StreamChunk::Finish {
                finish_reason: Some("stop".into()),
                response_id: None,
                model: None,
            }),
        ]
    }

    #[tokio::test]
    async fn fold_resume_finish_keeps_prior_parts_and_clears_flag() {
        // partsFrom=1：索引 0 的「前序 step part」保留，其后重折
        let base = interrupted_msg("lwjob_r", 1, Some("prior step"));
        let (msg, outcome) = fold_resume(&base, script_rx(text_chunks("t1", "full tail"))).await;
        assert_eq!(outcome, ResumeOutcome::Finished);
        assert_eq!(msg.parts.len(), 2);
        assert!(matches!(&msg.parts[0], UIMessagePart::Text { text, .. } if text == "prior step"));
        assert!(matches!(&msg.parts[1], UIMessagePart::Text { text, .. } if text == "full tail"));
        assert!(msg.finished_at.is_some(), "handler Finish 分支置 finished_at");
        // resumeFailed（若曾标）被清
        assert!(msg
            .metadata
            .as_ref()
            .map(|m| m.get("resumeFailed").is_none())
            .unwrap_or(true));
    }

    #[tokio::test]
    async fn fold_resume_error_frame_keeps_partial_and_marks_failed() {
        // 重放两个 chunk 后补 error 帧（cancelled）：内容保留、finished_at 保持 None、
        // resumeFailed 记原因
        let base = interrupted_msg("lwjob_r", 0, None);
        let items = vec![
            Ok(StreamChunk::TextStart {
                id: "t1".into(),
                metadata: None,
            }),
            Ok(StreamChunk::TextDelta {
                id: "t1".into(),
                text: "partial".into(),
                metadata: None,
            }),
            Err(ProviderError::http("cancelled: user stopped")),
        ];
        let (msg, outcome) = fold_resume(&base, script_rx(items)).await;
        match outcome {
            ResumeOutcome::Failed(reason) => assert!(reason.contains("cancelled")),
            other => panic!("expected Failed, got {other:?}"),
        }
        assert!(msg.finished_at.is_none(), "中断态保持");
        assert_eq!(
            msg.metadata
                .as_ref()
                .and_then(|m| m.get("resumeFailed"))
                .and_then(Value::as_str),
            Some("cancelled: user stopped")
        );
        // 断点前内容已折入
        assert!(msg
            .parts
            .iter()
            .any(|p| matches!(p, UIMessagePart::Text { text, .. } if text == "partial")));
    }

    #[tokio::test]
    async fn fold_resume_transport_error_is_retryable_not_failed() {
        // 大肥鱼复核②：流中途 Transport 断开（电台/网络抖动）→ Unreachable
        // （不标 resumeFailed，下次启动重试）；只有 SSE error 帧（Http）才是
        // job 终态
        let base = interrupted_msg("lwjob_r", 0, None);
        let items = vec![
            Ok(StreamChunk::TextStart {
                id: "t1".into(),
                metadata: None,
            }),
            Ok(StreamChunk::TextDelta {
                id: "t1".into(),
                text: "partial".into(),
                metadata: None,
            }),
            Err(ProviderError::Transport(
                "station stream closed before finish".into(),
            )),
        ];
        let (msg, outcome) = fold_resume(&base, script_rx(items)).await;
        assert_eq!(outcome, ResumeOutcome::Unreachable);
        assert!(
            msg.metadata
                .map(|m| m.get("resumeFailed").is_none())
                .unwrap_or(true),
            "Transport 不得标终态"
        );
        // 内容折到断点（内存态；resume_interrupted 对 Unreachable 不落库）
        assert!(msg
            .parts
            .iter()
            .any(|p| matches!(p, UIMessagePart::Text { text, .. } if text == "partial")));
    }

    struct MockTransport {
        /// 开流错误工厂（ProviderError 无 Clone，测试用闭包现造）
        open_err: Option<Arc<dyn Fn() -> ProviderError + Send + Sync>>,
        /// 脚本流（take 一次即空，免 Clone）
        script: std::sync::Mutex<Option<Vec<Result<StreamChunk, ProviderError>>>>,
    }

    #[async_trait]
    impl ResumeTransport for MockTransport {
        async fn resume_job(
            &self,
            _job_id: &str,
            _from_seq: i64,
        ) -> Result<mpsc::UnboundedReceiver<Result<StreamChunk, ProviderError>>, ProviderError>
        {
            if let Some(f) = &self.open_err {
                return Err(f());
            }
            let script = self.script.lock().unwrap().take().unwrap_or_default();
            Ok(script_rx(script))
        }
    }

    fn cand(job_id: &str) -> InterruptedReply {
        InterruptedReply {
            conversation_id: "conv-1".into(),
            node_id: "node-1".into(),
            message: interrupted_msg(job_id, 0, None),
            job_id: job_id.into(),
            parts_from: 0,
        }
    }

    #[tokio::test]
    async fn resume_one_classifies_open_errors() {
        // job_not_found → Failed（终态标记）
        let t = MockTransport {
            open_err: Some(Arc::new(|| ProviderError::Http {
                message: "job_not_found: not found".into(),
                status: Some(404),
            })),
            script: std::sync::Mutex::new(None),
        };
        let (msg, outcome) = resume_one(&t, &cand("lwjob_x")).await;
        assert!(matches!(outcome, ResumeOutcome::Failed(_)));
        assert!(msg.metadata.map(|m| m.get("resumeFailed").is_some()).unwrap_or(false));

        // 传输错误 → Unreachable（不标记，下次启动重试）
        let t = MockTransport {
            open_err: Some(Arc::new(|| {
                ProviderError::Transport("connection refused".into())
            })),
            script: std::sync::Mutex::new(None),
        };
        let (msg, outcome) = resume_one(&t, &cand("lwjob_x")).await;
        assert_eq!(outcome, ResumeOutcome::Unreachable);
        assert!(msg.metadata.map(|m| m.get("resumeFailed").is_none()).unwrap_or(true));
    }

    #[tokio::test]
    async fn resume_one_folds_scripted_stream() {
        let t = MockTransport {
            open_err: None,
            script: std::sync::Mutex::new(Some(text_chunks("t1", "replayed tail"))),
        };
        let (msg, outcome) = resume_one(&t, &cand("lwjob_r")).await;
        assert_eq!(outcome, ResumeOutcome::Finished);
        assert!(msg.finished_at.is_some());
        assert!(msg
            .parts
            .iter()
            .any(|p| matches!(p, UIMessagePart::Text { text, .. } if text == "replayed tail")));
    }

    /// S3② session 路径：会话已加载（session 存在且初始化）→ 回写走
    /// session.update + flush（非直写 db），补全后 session 态与 db 一致。
    #[tokio::test]
    async fn session_path_writes_back_via_session() {
        use crate::{ChatService, SettingsStore};
        use lw_ai::provider::types::{GenerationParams, OpenAiConfig, TextGenerationResult};
        use tokio::sync::mpsc;

        struct StubProvider;
        #[async_trait]
        impl lw_ai::agent::AiProvider for StubProvider {
            async fn stream_text(
                &self,
                _c: &OpenAiConfig,
                _m: &[UIMessage],
                _p: &GenerationParams,
            ) -> Result<mpsc::UnboundedReceiver<Result<StreamChunk, ProviderError>>, ProviderError>
            {
                Err(ProviderError::http("stub"))
            }
            async fn generate_text(
                &self,
                _c: &OpenAiConfig,
                _m: &[UIMessage],
                _p: &GenerationParams,
            ) -> Result<TextGenerationResult, ProviderError> {
                Err(ProviderError::http("stub"))
            }
        }

        let transport = MockTransport {
            open_err: None,
            script: std::sync::Mutex::new(Some(text_chunks("t1", "resumed full"))),
        };

        let db = Arc::new(Db::in_memory().unwrap());
        let mut conv = Conversation::new("conv-sess", "assistant-1");
        conv.upsert_message("n-user", UIMessage::user("hi"));
        let mut half = UIMessage::builder(MessageRole::Assistant)
            .id("msg-sess")
            .build();
        half.metadata = Some(json!({"jobId": "lwjob_sess", "partsFrom": 0}));
        conv.upsert_message("n-reply", half);
        db.save_conversation(&conv.to_row(), &conv.to_node_rows())
            .unwrap();

        let settings_path =
            std::env::temp_dir().join(format!("lw-resume-test-{}.json", uuid::Uuid::new_v4()));
        let store = SettingsStore::open(&settings_path, json!({})).await.unwrap();
        let chat = ChatService::new(db.clone(), store, Arc::new(StubProvider));
        let session = chat.manager().get_or_create("conv-sess");
        session.initialize().await.unwrap();

        let done = resume_interrupted_with(chat.clone(), &transport).await;
        let _ = std::fs::remove_file(&settings_path);
        assert_eq!(done, 1, "应补全 1 条");

        // session 态：已补全
        let state = session.state();
        let m = state
            .message_nodes
            .iter()
            .find_map(|n| n.messages.iter().find(|m| m.id == "msg-sess"))
            .expect("msg-sess 应在");
        assert!(m.finished_at.is_some(), "session 态应已补全");
        assert!(m
            .parts
            .iter()
            .any(|p| matches!(p, UIMessagePart::Text { text, .. } if text == "resumed full")));

        // db 已 flush：重读验证
        let row = db.get_conversation("conv-sess").unwrap().unwrap();
        let nodes = db.load_nodes("conv-sess").unwrap();
        let conv2 = Conversation::from_db(row, nodes).unwrap();
        let m2 = conv2
            .message_nodes
            .iter()
            .find_map(|n| n.messages.iter().find(|m| m.id == "msg-sess"))
            .expect("msg-sess 应在");
        assert!(m2.finished_at.is_some(), "db 应已 flush");
    }
}
