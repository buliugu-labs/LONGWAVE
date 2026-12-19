//! `me.rerere.ai.agent` 的移植：AgentLoop + 事件流 + hooks。
//!
//! Kotlin 的 `Flow<AgentEvent>` 映射为 `mpsc::UnboundedSender<AgentEvent>`；
//! 取消 = future 被 drop（Kotlin 的 CancellationException 传播在 Rust 里是默认语义），
//! `with_retry` 的 ensureActive 防御不需要等价物 —— block 被 drop 即中止。
pub mod notices;
pub mod retry;
pub mod tool;

pub use notices::expand_notices;

use std::sync::Arc;
use std::time::Instant;

use async_trait::async_trait;
use tokio::sync::mpsc;

use crate::agent::retry::{with_retry, RetryAttempt, RetryPolicy};
use crate::agent::tool::{to_ai_tool, AgentTool};
use crate::provider::types::{GenerationParams, OpenAiConfig, ProviderError, TextGenerationResult};
use crate::ui::chunk::StreamChunk;
use crate::ui::handler::StreamChunkHandler;
use crate::ui::part::{ToolApprovalState, UIMessagePart};
use crate::ui::{time, MessageRole, TokenUsage, UIMessage};

#[derive(Debug, thiserror::Error)]
pub enum AgentError {
    #[error("provider error: {0}")]
    Provider(#[from] ProviderError),
    /// 流合并/preview 失败 —— 不是网络故障，永不重试（Kotlin StreamChunkHandlingException）
    #[error("stream handling error: {0}")]
    Handling(String),
    #[error("agent internal error: {0}")]
    Internal(String),
}

/// provider 抽象：lw-core 把 settings 里的 provider + 具体 config 交进来
#[async_trait]
pub trait AiProvider: Send + Sync {
    async fn stream_text(
        &self,
        config: &OpenAiConfig,
        messages: &[UIMessage],
        params: &GenerationParams,
    ) -> Result<mpsc::UnboundedReceiver<Result<StreamChunk, ProviderError>>, ProviderError>;

    async fn generate_text(
        &self,
        config: &OpenAiConfig,
        messages: &[UIMessage],
        params: &GenerationParams,
    ) -> Result<TextGenerationResult, ProviderError>;
}

/// `AgentRequest`：一次 agent 运行的输入
pub struct AgentRequest {
    pub provider: Arc<dyn AiProvider>,
    pub config: OpenAiConfig,
    pub messages: Vec<UIMessage>,
    pub tools: Vec<Arc<dyn AgentTool>>,
    pub stream: bool,
    /// 最多请求模型的次数
    pub max_steps: usize,
    pub retry: RetryPolicy,
}

impl Default for AgentRequest {
    fn default() -> Self {
        Self {
            provider: Arc::new(NullProvider),
            config: OpenAiConfig::default(),
            messages: Vec::new(),
            tools: Vec::new(),
            stream: true,
            max_steps: 256,
            retry: RetryPolicy::NONE,
        }
    }
}

/// `StepRequest`：prepareStep 的产物
pub struct StepRequest {
    pub messages: Vec<UIMessage>,
    pub params: GenerationParams,
}

/// `AgentHooks`：调用方在循环各节点的介入点
#[async_trait]
pub trait AgentHooks: Send + Sync {
    /// 每次请求模型前：系统提示词、上下文裁剪、输入转换都在这做
    async fn prepare_step(&self, messages: Vec<UIMessage>) -> Result<StepRequest, AgentError>;
    /// 每次发更新前，只影响这一条事件，不写回循环内部
    async fn preview_step(&self, message: UIMessage, _new_parts_from: usize) -> UIMessage {
        message
    }
    /// 每步生成结束、执行工具之前
    async fn finish_step(&self, message: UIMessage, _new_parts_from: usize) -> UIMessage {
        message
    }
    /// 请求模型前追加到助手消息末尾的 part（通常是 Notice）；取出后不得重复返回
    async fn pending_parts(&self) -> Vec<UIMessagePart> {
        Vec::new()
    }
    /// 一批工具执行完、再次请求模型前：true → Paused 结束
    async fn should_pause(&self, _message: &UIMessage) -> bool {
        false
    }
}

/// `AgentEvent`
#[derive(Debug, Clone)]
pub enum AgentEvent {
    /// 本轮助手消息的最新内容，整次运行 id 不变
    MessageUpdated(UIMessage),
    /// 请求失败即将重试；之后收到 MessageUpdated 说明重试已返回内容
    Retrying(RetryAttempt),
    /// 运行结束，总是最后一个事件；出错时直接抛 Err，不发这个
    Finished(UIMessage, AgentFinishReason),
}

/// `AgentFinishReason`
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentFinishReason {
    /// 模型最后一步没有再调用工具
    Completed,
    /// 有工具在等审批；写入审批结果后用这条消息再 run 一次即可继续
    AwaitingApproval(Vec<String>),
    /// shouldPause 要求停下；工具都有结果，再 run 一次继续
    Paused,
    /// 达到 max_steps；最后一步工具已执行，模型还没回复
    StepLimitReached,
}

/// `runAgent`：返回的循环跑在调用方任务里，事件经 sender 流出
pub async fn run_agent(
    request: AgentRequest,
    hooks: Arc<dyn AgentHooks>,
    events: mpsc::UnboundedSender<AgentEvent>,
) -> Result<(), AgentError> {
    if request.max_steps == 0 {
        return Err(AgentError::Internal("maxSteps must be positive".into()));
    }
    AgentLoop::new(request, hooks, events).run().await
}

struct AgentLoop {
    request: AgentRequest,
    hooks: Arc<dyn AgentHooks>,
    events: mpsc::UnboundedSender<AgentEvent>,
    history: Vec<UIMessage>,
    /// 本轮的助手消息；新的一轮在第一次请求模型时才创建
    message: Option<UIMessage>,
}

impl AgentLoop {
    fn new(
        request: AgentRequest,
        hooks: Arc<dyn AgentHooks>,
        events: mpsc::UnboundedSender<AgentEvent>,
    ) -> Self {
        let mut request = request;
        let message = match request.messages.last() {
            Some(m) if m.role == MessageRole::Assistant => Some(request.messages.pop().unwrap()),
            _ => None,
        };
        let history = std::mem::take(&mut request.messages);
        Self {
            request,
            hooks,
            events,
            history,
            message,
        }
    }

    async fn run(&mut self) -> Result<(), AgentError> {
        let mut steps = 0usize;
        loop {
            let mut tools_executed = false;
            let has_unexecuted = self
                .message
                .as_ref()
                .is_some_and(|m| m.get_tools().into_iter().any(|t| !t.is_executed()));
            if has_unexecuted {
                let pending = self.request_approvals().await?;
                if !pending.is_empty() {
                    return self.finish(AgentFinishReason::AwaitingApproval(pending));
                }
                self.execute_tools().await?;
                tools_executed = true;
            } else if self.message.is_some() && steps > 0 {
                return self.finish(AgentFinishReason::Completed);
            }
            if steps == self.request.max_steps {
                return self.finish(AgentFinishReason::StepLimitReached);
            }
            // 只在刚执行完工具时问：暂停后再运行不会立刻又暂停
            if tools_executed {
                let msg = self
                    .message
                    .clone()
                    .expect("message is Some after tool execution");
                if self.hooks.should_pause(&msg).await {
                    return self.finish(AgentFinishReason::Paused);
                }
            }
            self.generate_step().await?;
            steps += 1;
        }
    }

    /// 新的工具调用按定义判断是否需要审批，需要的标 Pending；返回仍在等待的调用 id（保序去重）
    async fn request_approvals(&mut self) -> Result<Vec<String>, AgentError> {
        let current = self.message.clone().expect("checked by caller");
        let mut updated = current.clone();
        // 两遍：只读收集要标 Pending 的下标，再写回，避免借用冲突
        let to_pending: Vec<usize> = updated
            .parts
            .iter()
            .enumerate()
            .filter(|(_, part)| {
                matches!(part, UIMessagePart::Tool { output, approval_state, .. }
                    if output.is_empty() && *approval_state == ToolApprovalState::Auto)
                    && part.tool_name().is_some_and(|name| {
                        self.find_tool(name)
                            .is_some_and(|t| t.needs_approval(&part.input_as_json()))
                    })
            })
            .map(|(idx, _)| idx)
            .collect();
        for idx in to_pending {
            if let UIMessagePart::Tool { approval_state, .. } = &mut updated.parts[idx] {
                *approval_state = ToolApprovalState::Pending;
            }
        }
        if updated != current {
            self.update(updated.clone())?;
        }
        let mut pending: Vec<String> = Vec::new();
        for t in updated.get_tools() {
            if t.is_pending() {
                let id = t.tool_call_id().unwrap_or_default().to_string();
                if !pending.contains(&id) {
                    pending.push(id);
                }
            }
        }
        Ok(pending)
    }

    async fn generate_step(&mut self) -> Result<(), AgentError> {
        self.append_pending_parts().await?;
        let current = self.message.clone();
        let mut step_messages = self.history.clone();
        if let Some(cur) = &current {
            step_messages.push(cur.clone());
        }
        let step = self.hooks.prepare_step(step_messages).await?;
        let mut params = step.params;
        // 声明给模型的工具和能执行的工具始终是同一份
        params.tools = self
            .request
            .tools
            .iter()
            .map(|t| to_ai_tool(t.as_ref()))
            .collect();
        // 只带着追加内容创建的消息还没有模型 id
        let base = match current {
            Some(mut m) => {
                if m.model_id.is_none() {
                    m.model_id = Some(params.model.id.clone());
                }
                m
            }
            None => UIMessage::builder(MessageRole::Assistant)
                .model_id_opt(Some(params.model.id.clone()))
                .build(),
        };
        let new_parts_from = base.parts.len();
        let generated = if self.request.stream {
            self.stream_step(step.messages, params, &base, new_parts_from)
                .await?
        } else {
            self.generate_step_once(step.messages, params, &base, new_parts_from)
                .await?
        };
        let mut final_msg = self.hooks.finish_step(generated, new_parts_from).await;
        final_msg.finished_at = Some(time::kotlinx_local_now());
        self.update(final_msg)
    }

    /// 续写普通回复时最后一个 part 不是执行完的工具或通知，这时追加会把续写变成新的一轮
    async fn append_pending_parts(&mut self) -> Result<(), AgentError> {
        if let Some(cur) = &self.message {
            if !cur.parts.last().is_some_and(|p| p.is_models_turn()) {
                return Ok(());
            }
        }
        let parts = self.hooks.pending_parts().await;
        if parts.is_empty() {
            return Ok(());
        }
        let mut base = match self.message.clone() {
            Some(m) => m,
            None => UIMessage::builder(MessageRole::Assistant).build(),
        };
        base.parts.extend(parts);
        self.update(base)
    }

    /// 多轮工具调用共用同一条助手消息：本步从清空统计开始（merge 只适合同一次请求内的快照），
    /// 再与之前步骤累加；每次重试从本步开始时的消息重新合并，各次尝试共用同一个消息 id
    async fn stream_step(
        &mut self,
        messages: Vec<UIMessage>,
        params: GenerationParams,
        base: &UIMessage,
        new_parts_from: usize,
    ) -> Result<UIMessage, AgentError> {
        let mut step_start = base.clone();
        step_start.usage = None;
        step_start.generation_time_ms = None;
        let base_owned = base.clone();
        let hooks = self.hooks.clone();
        let events = self.events.clone();
        let provider = self.request.provider.clone();
        let config = self.request.config.clone();
        let policy = self.request.retry.clone();
        let mut on_retry = |attempt: RetryAttempt| {
            let _ = events.send(AgentEvent::Retrying(attempt));
        };
        let (attempt, elapsed) = with_retry(&policy, &mut on_retry, || {
            let messages = messages.clone();
            let params = params.clone();
            let step_start = step_start.clone();
            let base_owned = base_owned.clone();
            let hooks = hooks.clone();
            let events = events.clone();
            let provider = provider.clone();
            let config = config.clone();
            async move {
                let mut handler = StreamChunkHandler::new(Some(params.model.id.clone()));
                let mut attempt = step_start.clone();
                let mut first_chunk_at: Option<Instant> = None;
                let mut rx = provider
                    .stream_text(&config, &messages, &params)
                    .await
                    .map_err(AgentError::Provider)?;
                while let Some(item) = rx.recv().await {
                    let chunk = item.map_err(AgentError::Provider)?;
                    first_chunk_at.get_or_insert_with(Instant::now);
                    // #29：电台脱管 job 首帧 → jobId + 本 step 起始 part 数落消息
                    // metadata（resume 按 partsFrom 保留前序 step parts、本 step 从
                    // seq=1 全量重放折叠；多步工具轮取最新 jobId）。meta 帧本身
                    // handler 忽略（不建消息壳、不进 parts）。
                    if let StreamChunk::Meta { job_id } = &chunk {
                        attempt.metadata = Some(serde_json::json!({
                            "jobId": job_id,
                            "partsFrom": new_parts_from,
                        }));
                    }
                    let mut holder = vec![attempt];
                    handler.handle(&mut holder, chunk);
                    attempt = holder.pop().expect("handler keeps the message");
                    let elapsed = first_chunk_at
                        .map(|t| t.elapsed().as_millis() as i64)
                        .unwrap_or(0);
                    let mut stats = attempt.clone();
                    with_step_stats(&mut stats, &base_owned, elapsed);
                    let previewed = hooks.preview_step(stats, new_parts_from).await;
                    let _ = events.send(AgentEvent::MessageUpdated(previewed));
                }
                let elapsed = first_chunk_at
                    .map(|t| t.elapsed().as_millis() as i64)
                    .unwrap_or(0);
                Ok((attempt, elapsed))
            }
        })
        .await?;
        let mut generated = attempt;
        with_step_stats(&mut generated, base, elapsed);
        Ok(generated)
    }

    /// 非流式拿不到首 token 时间，只能统计最后一次尝试的整个请求耗时
    async fn generate_step_once(
        &mut self,
        messages: Vec<UIMessage>,
        params: GenerationParams,
        base: &UIMessage,
        new_parts_from: usize,
    ) -> Result<UIMessage, AgentError> {
        let provider = self.request.provider.clone();
        let config = self.request.config.clone();
        let policy = self.request.retry.clone();
        let events = self.events.clone();
        let mut on_retry = |attempt: RetryAttempt| {
            let _ = events.send(AgentEvent::Retrying(attempt));
        };
        let (result, request_time_ms) = with_retry(&policy, &mut on_retry, || {
            let provider = provider.clone();
            let config = config.clone();
            let messages = messages.clone();
            let params = params.clone();
            async move {
                let start = Instant::now();
                let result = provider
                    .generate_text(&config, &messages, &params)
                    .await
                    .map_err(AgentError::Provider)?;
                Ok((result, start.elapsed().as_millis() as i64))
            }
        })
        .await?;
        // 和流式一样只追加 part，不并进之前步骤的文本或推理里
        let mut generated = base.clone();
        generated.parts.extend(result.message.parts);
        if !result.message.annotations.is_empty() {
            generated.annotations = result.message.annotations;
        }
        generated.model_id = Some(params.model.id.clone());
        generated.usage = result.usage;
        let mut generated = crate::ui::message::finish_reasoning(&generated);
        with_step_stats(&mut generated, base, request_time_ms);
        let previewed = self
            .hooks
            .preview_step(generated.clone(), new_parts_from)
            .await;
        let _ = self.events.send(AgentEvent::MessageUpdated(previewed));
        Ok(generated)
    }

    /// 按调用顺序逐个执行，每执行完一个就更新一次，中途取消时已执行结果不丢
    async fn execute_tools(&mut self) -> Result<(), AgentError> {
        let tools: Vec<UIMessagePart> = self
            .message
            .clone()
            .expect("checked by caller")
            .get_tools()
            .into_iter()
            .filter(|t| !t.is_executed())
            .cloned()
            .collect();
        for tool in tools {
            // 只给真正运行的工具计时；开始时先写一次，界面才能在执行中实时显示耗时
            let runs = matches!(
                tool.approval_state(),
                Some(ToolApprovalState::Auto | ToolApprovalState::Approved)
            );
            let id = tool.tool_call_id().unwrap_or_default().to_string();
            if runs {
                self.update_tool(&id, |t| {
                    if let UIMessagePart::Tool {
                        started_at,
                        finished_at,
                        ..
                    } = t
                    {
                        *started_at = Some(time::kotlinx_instant_now());
                        *finished_at = None;
                    }
                })?;
            }
            let output = self.execute_tool(&tool).await;
            self.update_tool(&id, move |t| {
                if let UIMessagePart::Tool {
                    output: slot,
                    finished_at,
                    ..
                } = t
                {
                    *slot = output.clone();
                    if runs {
                        *finished_at = Some(time::kotlinx_instant_now());
                    }
                }
            })?;
        }
        Ok(())
    }

    fn update_tool(
        &mut self,
        tool_call_id: &str,
        transform: impl Fn(&mut UIMessagePart),
    ) -> Result<(), AgentError> {
        let mut current = self.message.clone().expect("checked by caller");
        for part in &mut current.parts {
            if part.tool_call_id() == Some(tool_call_id) {
                transform(part);
            }
        }
        self.update(current)
    }

    async fn execute_tool(&self, tool: &UIMessagePart) -> Vec<UIMessagePart> {
        match tool.approval_state().cloned() {
            Some(ToolApprovalState::Denied { reason }) => {
                let reason = if reason.trim().is_empty() {
                    "No reason provided".to_string()
                } else {
                    reason
                };
                error_output(format!("Tool execution denied by user. Reason: {reason}"))
            }
            Some(ToolApprovalState::Answered { answer }) => vec![UIMessagePart::text(answer)],
            Some(ToolApprovalState::Auto) | Some(ToolApprovalState::Approved) => {
                self.run_tool(tool).await
            }
            Some(ToolApprovalState::Pending) => {
                // 理论上不可达：request_approvals 已在有 Pending 时退出循环
                let id = tool.tool_call_id().unwrap_or_default();
                error_output(format!("Tool {id} is still waiting for approval"))
            }
            None => Vec::new(),
        }
    }

    async fn run_tool(&self, tool: &UIMessagePart) -> Vec<UIMessagePart> {
        let UIMessagePart::Tool {
            tool_name, input, ..
        } = tool
        else {
            return Vec::new();
        };
        let Some(definition) = self.find_tool(tool_name) else {
            return error_output(format!(
                "[ToolNotFoundException] Tool {tool_name} not found\n"
            ));
        };
        let src = if input.trim().is_empty() {
            "{}"
        } else {
            input.as_str()
        };
        let args = match serde_json::from_str::<serde_json::Value>(src) {
            Ok(v) => v,
            Err(e) => {
                return error_output(format!(
                    "[InvalidToolArgsException] Invalid tool arguments JSON for {tool_name}: {e}\n"
                ));
            }
        };
        match definition.execute(args).await {
            Ok(out) if !out.is_empty() => out,
            // 输出为空的工具会被当成没执行过，之后每一步都会再执行一次，所以换成占位文本
            Ok(_) => vec![UIMessagePart::text("(no output)")],
            Err(e) => error_output(format!("[ToolExecutionException] {e:#}\n")),
        }
    }

    fn find_tool(&self, name: &str) -> Option<&Arc<dyn AgentTool>> {
        self.request.tools.iter().find(|t| t.name() == name)
    }

    fn update(&mut self, updated: UIMessage) -> Result<(), AgentError> {
        self.message = Some(updated.clone());
        self.events
            .send(AgentEvent::MessageUpdated(updated))
            .map_err(|_| AgentError::Internal("event receiver dropped (cancelled)".into()))
    }

    fn finish(&mut self, reason: AgentFinishReason) -> Result<(), AgentError> {
        let message = self.message.clone().expect("finish requires message");
        self.events
            .send(AgentEvent::Finished(message, reason))
            .map_err(|_| AgentError::Internal("event receiver dropped (cancelled)".into()))
    }
}

fn error_output(error: String) -> Vec<UIMessagePart> {
    vec![UIMessagePart::text(
        serde_json::json!({ "error": error }).to_string(),
    )]
}

/// 把本步的 usage 和生成耗时累加到之前步骤的统计上；接收者只带本步的统计
fn with_step_stats(message: &mut UIMessage, step_base: &UIMessage, step_time_ms: i64) {
    message.usage = sum_usage(step_base.usage.as_ref(), message.usage.as_ref());
    message.generation_time_ms = Some(step_base.generation_time_ms.unwrap_or(0) + step_time_ms);
    // 上下文占用只看最后一次请求，usage 是多步累计值；本步没返回 usage 时沿用之前步骤的
    message.last_usage = message
        .usage
        .clone()
        .or_else(|| step_base.last_usage.clone());
    message.step_count = Some(step_base.step_count.unwrap_or(0) + 1);
}

fn sum_usage(a: Option<&TokenUsage>, b: Option<&TokenUsage>) -> Option<TokenUsage> {
    match (a, b) {
        (None, x) | (x, None) => x.cloned(),
        (Some(a), Some(b)) => Some(a.add(b)),
    }
}

/// 测试/默认占位 provider：永远报错（max_steps>0 保证 run 至少调一次 generate_step 前的检查）
struct NullProvider;
#[async_trait]
impl AiProvider for NullProvider {
    async fn stream_text(
        &self,
        _config: &OpenAiConfig,
        _messages: &[UIMessage],
        _params: &GenerationParams,
    ) -> Result<mpsc::UnboundedReceiver<Result<StreamChunk, ProviderError>>, ProviderError> {
        Err(ProviderError::http("NullProvider: no provider configured"))
    }
    async fn generate_text(
        &self,
        _config: &OpenAiConfig,
        _messages: &[UIMessage],
        _params: &GenerationParams,
    ) -> Result<TextGenerationResult, ProviderError> {
        Err(ProviderError::http("NullProvider: no provider configured"))
    }
}
