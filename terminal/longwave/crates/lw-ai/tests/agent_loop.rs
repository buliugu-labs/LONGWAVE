//! AgentLoop 行为测试：mock provider 直接喂 StreamChunk 脚本，
//! 覆盖 完成/工具多步/审批暂停续跑/stepLimit/传输重试/非流式/空输出占位。
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use tokio::sync::mpsc;

use lw_ai::agent::retry::RetryPolicy;
use lw_ai::agent::tool::AgentTool;
use lw_ai::agent::{
    run_agent, AgentEvent, AgentFinishReason, AgentHooks, AgentRequest, AiProvider, StepRequest,
};
use lw_ai::provider::types::{
    GenerationParams, ModelInfo, OpenAiConfig, ProviderError, TextGenerationResult, UIMessageParts,
};
use lw_ai::ui::chunk::StreamChunk;
use lw_ai::ui::part::{ToolApprovalState, UIMessagePart};
use lw_ai::ui::usage::TokenUsage;
use lw_ai::ui::{MessageRole, UIMessage};

/// 每步一组 chunk；用完重复最后一组
struct MockProvider {
    steps: Mutex<Vec<Vec<StreamChunk>>>,
    calls: AtomicUsize,
    /// 前 N 次 stream_text 在开流时就抛传输错误
    transport_failures: AtomicUsize,
    /// stream=false 走 generate_text 的脚本
    non_stream: Mutex<Option<TextGenerationResult>>,
}

impl MockProvider {
    fn new(steps: Vec<Vec<StreamChunk>>) -> Arc<Self> {
        Arc::new(Self {
            steps: Mutex::new(steps),
            calls: AtomicUsize::new(0),
            transport_failures: AtomicUsize::new(0),
            non_stream: Mutex::new(None),
        })
    }

    fn non_streaming(result: TextGenerationResult) -> Arc<Self> {
        let p = Self {
            steps: Mutex::new(Vec::new()),
            calls: AtomicUsize::new(0),
            transport_failures: AtomicUsize::new(0),
            non_stream: Mutex::new(Some(result)),
        };
        Arc::new(p)
    }

    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

fn text_step(text: &str) -> Vec<StreamChunk> {
    vec![
        StreamChunk::TextStart {
            id: "t1".into(),
            metadata: None,
        },
        StreamChunk::TextDelta {
            id: "t1".into(),
            text: text.into(),
            metadata: None,
        },
        StreamChunk::TextEnd { id: "t1".into() },
        StreamChunk::Finish {
            finish_reason: Some("stop".into()),
            response_id: None,
            model: None,
        },
    ]
}

fn tool_step(call_id: &str, tool_name: &str, input: &str) -> Vec<StreamChunk> {
    vec![
        StreamChunk::ToolCallStart {
            id: call_id.into(),
            tool_name: tool_name.into(),
            metadata: None,
        },
        StreamChunk::ToolCallDelta {
            id: call_id.into(),
            tool_name_delta: String::new(),
            input_delta: input.into(),
            metadata: None,
        },
        StreamChunk::ToolCallEnd { id: call_id.into() },
        StreamChunk::Finish {
            finish_reason: Some("tool_calls".into()),
            response_id: None,
            model: None,
        },
    ]
}

#[async_trait]
impl AiProvider for MockProvider {
    async fn stream_text(
        &self,
        _config: &OpenAiConfig,
        _messages: &[UIMessage],
        _params: &GenerationParams,
    ) -> Result<mpsc::UnboundedReceiver<Result<StreamChunk, ProviderError>>, ProviderError> {
        let n = self.calls.fetch_add(1, Ordering::SeqCst);
        if n < self.transport_failures.load(Ordering::SeqCst) {
            return Err(ProviderError::Transport("mock connection reset".into()));
        }
        let script = {
            let steps = self.steps.lock().unwrap();
            steps[n.min(steps.len().saturating_sub(1))].clone()
        };
        let (tx, rx) = mpsc::unbounded_channel();
        tokio::spawn(async move {
            for chunk in script {
                let _ = tx.send(Ok(chunk));
            }
        });
        Ok(rx)
    }

    async fn generate_text(
        &self,
        _config: &OpenAiConfig,
        _messages: &[UIMessage],
        _params: &GenerationParams,
    ) -> Result<TextGenerationResult, ProviderError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.non_stream
            .lock()
            .unwrap()
            .clone()
            .ok_or_else(|| ProviderError::http("no script"))
    }
}

struct MockTool {
    name: &'static str,
    needs_approval: bool,
    empty_output: bool,
    runs: AtomicUsize,
}

impl MockTool {
    fn auto(name: &'static str) -> Arc<Self> {
        Arc::new(Self {
            name,
            needs_approval: false,
            empty_output: false,
            runs: AtomicUsize::new(0),
        })
    }
}

#[async_trait]
impl AgentTool for MockTool {
    fn name(&self) -> &str {
        self.name
    }
    fn description(&self) -> &str {
        "mock"
    }
    fn needs_approval(&self, _args: &serde_json::Value) -> bool {
        self.needs_approval
    }
    async fn execute(&self, _args: serde_json::Value) -> anyhow::Result<Vec<UIMessagePart>> {
        self.runs.fetch_add(1, Ordering::SeqCst);
        if self.empty_output {
            return Ok(Vec::new());
        }
        Ok(vec![UIMessagePart::text(format!("{} executed", self.name))])
    }
}

struct NoopHooks;

#[async_trait]
impl AgentHooks for NoopHooks {
    async fn prepare_step(
        &self,
        messages: Vec<UIMessage>,
    ) -> Result<StepRequest, lw_ai::agent::AgentError> {
        Ok(StepRequest {
            messages,
            params: GenerationParams::new(ModelInfo::default()),
        })
    }
}

fn request(provider: Arc<dyn AiProvider>, tools: Vec<Arc<dyn AgentTool>>) -> AgentRequest {
    AgentRequest {
        provider,
        config: OpenAiConfig::default(),
        messages: vec![UIMessage::builder(MessageRole::User)
            .part(UIMessagePart::text("hi"))
            .build()],
        tools,
        stream: true,
        max_steps: 256,
        retry: RetryPolicy::NONE,
    }
}

async fn collect(mut events: mpsc::UnboundedReceiver<AgentEvent>) -> Vec<AgentEvent> {
    let mut out = Vec::new();
    while let Some(e) = events.recv().await {
        out.push(e);
    }
    out
}

fn finished(events: &[AgentEvent]) -> (UIMessage, AgentFinishReason) {
    for e in events {
        if let AgentEvent::Finished(msg, reason) = e {
            return (msg.clone(), reason.clone());
        }
    }
    panic!("no Finished event; events={events:?}");
}

#[tokio::test]
async fn simple_completion() {
    let provider = MockProvider::new(vec![text_step("hello")]);
    let (tx, rx) = mpsc::unbounded_channel();
    run_agent(request(provider.clone(), vec![]), Arc::new(NoopHooks), tx)
        .await
        .unwrap();
    let events = collect(rx).await;
    let (msg, reason) = finished(&events);
    assert_eq!(reason, AgentFinishReason::Completed);
    assert_eq!(provider.calls(), 1);
    assert_eq!(msg.role, MessageRole::Assistant);
    assert_eq!(msg.parts.len(), 1);
    assert!(matches!(&msg.parts[0], UIMessagePart::Text { text, .. } if text == "hello"));
    assert!(msg.finished_at.is_some());
    assert_eq!(msg.step_count, Some(1));
    assert!(msg.generation_time_ms.is_some());
    assert!(msg.usage.is_none());
    // 中途有增量事件（首个 chunk 合并后至少一条 MessageUpdated）
    assert!(events
        .iter()
        .any(|e| matches!(e, AgentEvent::MessageUpdated(_))));
}

#[tokio::test]
async fn tool_call_then_reply() {
    let provider = MockProvider::new(vec![
        tool_step("c1", "mock_tool", "{\"a\":1}"),
        text_step("done"),
    ]);
    let tool = MockTool::auto("mock_tool");
    let (tx, rx) = mpsc::unbounded_channel();
    run_agent(
        request(provider.clone(), vec![tool.clone()]),
        Arc::new(NoopHooks),
        tx,
    )
    .await
    .unwrap();
    let events = collect(rx).await;
    let (msg, reason) = finished(&events);
    assert_eq!(reason, AgentFinishReason::Completed);
    assert_eq!(provider.calls(), 2);
    assert_eq!(tool.runs.load(Ordering::SeqCst), 1);
    // 同一条助手消息：tool part 带输出 + 第二段文本
    assert_eq!(msg.parts.len(), 2);
    let UIMessagePart::Tool {
        tool_call_id,
        tool_name,
        output,
        started_at,
        finished_at,
        ..
    } = &msg.parts[0]
    else {
        panic!("expected tool part, got {:?}", msg.parts[0]);
    };
    assert_eq!(tool_call_id, "c1");
    assert_eq!(tool_name, "mock_tool");
    assert_eq!(output.len(), 1);
    assert!(started_at.is_some() && finished_at.is_some());
    assert!(matches!(&msg.parts[1], UIMessagePart::Text { text, .. } if text == "done"));
    assert_eq!(msg.step_count, Some(2));
}

#[tokio::test]
async fn approval_pauses_and_resumes() {
    let provider = MockProvider::new(vec![
        tool_step("c1", "dangerous", "{}"),
        text_step("ok after approval"),
    ]);
    let tool = Arc::new(MockTool {
        name: "dangerous",
        needs_approval: true,
        empty_output: false,
        runs: AtomicUsize::new(0),
    });
    let (tx, rx) = mpsc::unbounded_channel();
    run_agent(
        request(provider.clone(), vec![tool.clone()]),
        Arc::new(NoopHooks),
        tx,
    )
    .await
    .unwrap();
    let events = collect(rx).await;
    let (msg, reason) = finished(&events);
    // 停在等审批，工具没执行
    assert_eq!(
        reason,
        AgentFinishReason::AwaitingApproval(vec!["c1".into()])
    );
    assert_eq!(provider.calls(), 1);
    assert_eq!(tool.runs.load(Ordering::SeqCst), 0);
    let UIMessagePart::Tool {
        approval_state,
        output,
        ..
    } = &msg.parts[0]
    else {
        panic!("tool expected")
    };
    assert_eq!(*approval_state, ToolApprovalState::Pending);
    assert!(output.is_empty());

    // 用户批准 → 带着这条消息再 run 一次即续跑
    let mut resumed = msg.clone();
    if let UIMessagePart::Tool { approval_state, .. } = &mut resumed.parts[0] {
        *approval_state = ToolApprovalState::Approved;
    }
    let mut req = request(provider.clone(), vec![tool.clone()]);
    req.messages.push(resumed);
    let (tx2, rx2) = mpsc::unbounded_channel();
    run_agent(req, Arc::new(NoopHooks), tx2).await.unwrap();
    let events2 = collect(rx2).await;
    let (msg2, reason2) = finished(&events2);
    assert_eq!(reason2, AgentFinishReason::Completed);
    assert_eq!(tool.runs.load(Ordering::SeqCst), 1);
    assert!(
        matches!(&msg2.parts[1], UIMessagePart::Text { text, .. } if text == "ok after approval")
    );
}

#[tokio::test]
async fn denied_tool_gets_error_output() {
    let provider = MockProvider::new(vec![tool_step("c1", "dangerous", "{}"), text_step("fine")]);
    let tool = Arc::new(MockTool {
        name: "dangerous",
        needs_approval: true,
        empty_output: false,
        runs: AtomicUsize::new(0),
    });
    let (tx, rx) = mpsc::unbounded_channel();
    run_agent(
        request(provider.clone(), vec![tool.clone()]),
        Arc::new(NoopHooks),
        tx,
    )
    .await
    .unwrap();
    let (msg, _) = finished(&collect(rx).await);
    let mut denied = msg.clone();
    if let UIMessagePart::Tool { approval_state, .. } = &mut denied.parts[0] {
        *approval_state = ToolApprovalState::Denied {
            reason: "too risky".into(),
        };
    }
    let mut req = request(provider.clone(), vec![tool.clone()]);
    req.messages.push(denied);
    let (tx2, rx2) = mpsc::unbounded_channel();
    run_agent(req, Arc::new(NoopHooks), tx2).await.unwrap();
    let (msg2, reason2) = finished(&collect(rx2).await);
    assert_eq!(reason2, AgentFinishReason::Completed);
    assert_eq!(tool.runs.load(Ordering::SeqCst), 0);
    // 拒绝输出是 {"error":...} JSON 文本，且不带执行计时
    let UIMessagePart::Tool {
        output,
        started_at,
        finished_at,
        ..
    } = &msg2.parts[0]
    else {
        panic!("tool expected")
    };
    assert_eq!(output.len(), 1);
    let UIMessagePart::Text { text, .. } = &output[0] else {
        panic!("text output expected")
    };
    let v: serde_json::Value = serde_json::from_str(text).unwrap();
    assert_eq!(
        v["error"].as_str().unwrap(),
        "Tool execution denied by user. Reason: too risky"
    );
    assert!(started_at.is_none() && finished_at.is_none());
}

#[tokio::test]
async fn empty_tool_output_placeholder() {
    let provider = MockProvider::new(vec![tool_step("c1", "quiet", "{}"), text_step("end")]);
    let tool = Arc::new(MockTool {
        name: "quiet",
        needs_approval: false,
        empty_output: true,
        runs: AtomicUsize::new(0),
    });
    let (tx, rx) = mpsc::unbounded_channel();
    run_agent(
        request(provider.clone(), vec![tool.clone()]),
        Arc::new(NoopHooks),
        tx,
    )
    .await
    .unwrap();
    let (msg, reason) = finished(&collect(rx).await);
    assert_eq!(reason, AgentFinishReason::Completed);
    // 空输出换成占位文本，否则会被当成没执行过而每步重跑
    let UIMessagePart::Tool { output, .. } = &msg.parts[0] else {
        panic!("tool expected")
    };
    assert!(matches!(&output[0], UIMessagePart::Text { text, .. } if text == "(no output)"));
    assert_eq!(tool.runs.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn step_limit_reached() {
    let provider = MockProvider::new(vec![
        tool_step("c1", "loop", "{}"),
        tool_step("c2", "loop", "{}"),
    ]);
    let tool = MockTool::auto("loop");
    let mut req = request(provider.clone(), vec![tool.clone()]);
    req.max_steps = 2;
    let (tx, rx) = mpsc::unbounded_channel();
    run_agent(req, Arc::new(NoopHooks), tx).await.unwrap();
    let (msg, reason) = finished(&collect(rx).await);
    assert_eq!(reason, AgentFinishReason::StepLimitReached);
    // 2 次生成 + 2 次执行完工具；最后一步工具已执行，模型没再回
    assert_eq!(provider.calls(), 2);
    assert_eq!(tool.runs.load(Ordering::SeqCst), 2);
    assert_eq!(msg.parts.len(), 2);
}

#[tokio::test]
async fn transport_error_retries() {
    let provider = MockProvider::new(vec![text_step("eventually")]);
    provider.transport_failures.store(2, Ordering::SeqCst);
    let mut req = request(provider.clone(), vec![]);
    req.retry = RetryPolicy::network().with_initial_delay(std::time::Duration::from_millis(1));
    let (tx, rx) = mpsc::unbounded_channel();
    run_agent(req, Arc::new(NoopHooks), tx).await.unwrap();
    let events = collect(rx).await;
    let (msg, reason) = finished(&events);
    assert_eq!(reason, AgentFinishReason::Completed);
    assert_eq!(provider.calls(), 3);
    let retrying = events
        .iter()
        .filter(|e| matches!(e, AgentEvent::Retrying(_)))
        .count();
    assert_eq!(retrying, 2);
    assert!(matches!(&msg.parts[0], UIMessagePart::Text { text, .. } if text == "eventually"));
}

#[tokio::test]
async fn http_error_not_retried() {
    struct BrokenProvider;
    #[async_trait]
    impl AiProvider for BrokenProvider {
        async fn stream_text(
            &self,
            _c: &OpenAiConfig,
            _m: &[UIMessage],
            _p: &GenerationParams,
        ) -> Result<mpsc::UnboundedReceiver<Result<StreamChunk, ProviderError>>, ProviderError>
        {
            Err(ProviderError::http("429 rate limited"))
        }
        async fn generate_text(
            &self,
            _c: &OpenAiConfig,
            _m: &[UIMessage],
            _p: &GenerationParams,
        ) -> Result<TextGenerationResult, ProviderError> {
            Err(ProviderError::http("429 rate limited"))
        }
    }
    let mut req = request(Arc::new(BrokenProvider), vec![]);
    req.retry = RetryPolicy::network().with_initial_delay(std::time::Duration::from_millis(1));
    let (tx, _rx) = mpsc::unbounded_channel();
    let err = run_agent(req, Arc::new(NoopHooks), tx).await.unwrap_err();
    assert!(matches!(
        err,
        lw_ai::agent::AgentError::Provider(ProviderError::Http { .. })
    ));
}

#[tokio::test]
async fn usage_accumulates_across_steps() {
    let mut step1 = tool_step("c1", "mock_tool", "{}");
    step1.push(StreamChunk::Usage {
        usage: TokenUsage {
            prompt_tokens: 10,
            completion_tokens: 5,
            ..Default::default()
        },
    });
    let mut step2 = text_step("final");
    step2.push(StreamChunk::Usage {
        usage: TokenUsage {
            prompt_tokens: 20,
            completion_tokens: 7,
            ..Default::default()
        },
    });
    let provider = MockProvider::new(vec![step1, step2]);
    let tool = MockTool::auto("mock_tool");
    let (tx, rx) = mpsc::unbounded_channel();
    run_agent(request(provider, vec![tool]), Arc::new(NoopHooks), tx)
        .await
        .unwrap();
    let (msg, _) = finished(&collect(rx).await);
    // usage 多步累计；last_usage 只带最后一次请求（本步有值时覆盖）
    let usage = msg.usage.clone().unwrap();
    assert_eq!(usage.prompt_tokens, 30);
    assert_eq!(usage.completion_tokens, 12);
    assert_eq!(msg.last_usage.as_ref().unwrap().prompt_tokens, 30);
    assert_eq!(msg.step_count, Some(2));
}

#[tokio::test]
async fn non_streaming_path() {
    let provider = MockProvider::non_streaming(TextGenerationResult {
        id: "r1".into(),
        model: "m".into(),
        message: UIMessageParts {
            role: MessageRole::Assistant,
            parts: vec![UIMessagePart::text("sync reply")],
            annotations: Vec::new(),
        },
        finish_reason: "stop".into(),
        usage: Some(TokenUsage {
            prompt_tokens: 3,
            completion_tokens: 4,
            ..Default::default()
        }),
    });
    let mut req = request(provider.clone(), vec![]);
    req.stream = false;
    let (tx, rx) = mpsc::unbounded_channel();
    run_agent(req, Arc::new(NoopHooks), tx).await.unwrap();
    let (msg, reason) = finished(&collect(rx).await);
    assert_eq!(reason, AgentFinishReason::Completed);
    assert_eq!(provider.calls(), 1);
    assert!(matches!(&msg.parts[0], UIMessagePart::Text { text, .. } if text == "sync reply"));
    assert_eq!(msg.usage.as_ref().unwrap().completion_tokens, 4);
    assert_eq!(msg.step_count, Some(1));
}

// ---------------------------------------------------------------- #29 脱管 job

fn meta_chunk(job_id: &str) -> StreamChunk {
    StreamChunk::Meta {
        job_id: job_id.into(),
    }
}

#[tokio::test]
async fn meta_chunk_records_job_metadata_without_leaking_into_parts() {
    // 电台模式：首帧 meta → jobId + partsFrom(=0) 落 metadata；Meta 不进 parts、不建壳
    let mut script = vec![meta_chunk("lwjob_a")];
    script.extend(text_step("hello"));
    let provider = MockProvider::new(vec![script]);
    let (tx, rx) = mpsc::unbounded_channel();
    run_agent(request(provider.clone(), vec![]), Arc::new(NoopHooks), tx)
        .await
        .unwrap();
    let (msg, reason) = finished(&collect(rx).await);
    assert_eq!(reason, AgentFinishReason::Completed);
    assert_eq!(msg.parts.len(), 1, "Meta 不得泄漏进 parts");
    let md = msg.metadata.as_ref().expect("metadata 应记录 jobId");
    assert_eq!(md.get("jobId").and_then(|v| v.as_str()), Some("lwjob_a"));
    assert_eq!(md.get("partsFrom").and_then(|v| v.as_u64()), Some(0));
}

#[tokio::test]
async fn meta_metadata_last_step_wins_with_step_parts_from() {
    // 多步工具轮：每步一个新 job，metadata 取最新 jobId；partsFrom = 该步起始 part 数
    // （step1 产出一个 Tool part → step2 的 partsFrom = 1）
    let mut step1 = vec![meta_chunk("lwjob_1")];
    step1.extend(tool_step("c1", "mock_tool", "{}"));
    let mut step2 = vec![meta_chunk("lwjob_2")];
    step2.extend(text_step("done"));
    let provider = MockProvider::new(vec![step1, step2]);
    let tool = MockTool::auto("mock_tool");
    let (tx, rx) = mpsc::unbounded_channel();
    run_agent(request(provider.clone(), vec![tool.clone()]), Arc::new(NoopHooks), tx)
        .await
        .unwrap();
    let (msg, reason) = finished(&collect(rx).await);
    assert_eq!(reason, AgentFinishReason::Completed);
    assert_eq!(provider.calls(), 2);
    assert_eq!(tool.runs.load(Ordering::SeqCst), 1);
    let md = msg.metadata.as_ref().expect("metadata 应记录最新 jobId");
    assert_eq!(md.get("jobId").and_then(|v| v.as_str()), Some("lwjob_2"));
    assert_eq!(md.get("partsFrom").and_then(|v| v.as_u64()), Some(1));
}
