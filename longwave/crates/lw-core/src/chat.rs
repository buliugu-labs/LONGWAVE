//! `ChatService` 的移植（M4 beta 最小集）：Store 实现、收件箱分发、agent 运行、
//! 消息/会话操作、标题与建议后台生成。
//!
//! 语义源：core/.../service/ChatService.kt。beta 差异（有意为之）：
//! - voice deferred / 附件清理 / 自动压缩 / 翻译 / memory / MCP 工具：不建模；
//! - 取消 = 协作式旗（prepare_step 每步开头 + 事件循环 200ms tick 轮询）
//!   + join_cancelled 超时 abort 兜底；
//! - 任务收口不依赖任务体自身 unwind：done_guard 放任务体里（Drop 必发信号），
//!   外层 supervisor 等 `await_done` 后 drop 槽位 guard，abort 路径也不漏槽；
//! - Kotlin 的 appEventBus 通知副作用：SSE 直接消费 session state watch，无需转发；
//! - `launchWithSession` → acquire + spawn + release；
//! - 错误文案对齐 ChatServiceStrings（en）。

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use serde_json::{json, Value};
use tokio::sync::{mpsc, watch};

use lw_ai::agent::retry::RetryAttempt;
use lw_ai::agent::{
    AgentError, AgentEvent, AgentFinishReason, AgentHooks, AgentRequest, AiProvider,
};
use lw_ai::ui::part::ToolApprovalState;
use lw_ai::ui::{is_empty_input_message, MessageRole, ModelSnapshot, UIMessage, UIMessagePart};

use crate::conversation::{fill_model_snapshots, Conversation, MessageNode};
use crate::db::Db;
use crate::request::{self, AssistantView, ChatTurn};
use crate::session::{
    InboxTurn, Job, ManagerConfig, QueuedMessage, SessionManager, SessionRef, Store,
};
use crate::settings::SettingsStore;

// ---------------------------------------------------------------------------
// 错误与文案
// ---------------------------------------------------------------------------

/// 给 lw-server 映射 HTTP 状态码的领域错误
#[derive(Debug)]
pub struct ServiceError {
    pub status: u16,
    pub message: String,
}

impl ServiceError {
    pub fn bad_request(msg: impl Into<String>) -> Self {
        Self {
            status: 400,
            message: msg.into(),
        }
    }
    pub fn not_found(msg: impl Into<String>) -> Self {
        Self {
            status: 404,
            message: msg.into(),
        }
    }
    pub fn internal(msg: impl Into<String>) -> Self {
        Self {
            status: 500,
            message: msg.into(),
        }
    }
}

impl From<anyhow::Error> for ServiceError {
    fn from(e: anyhow::Error) -> Self {
        Self::internal(e.to_string())
    }
}

impl ServiceError {
    /// anyhow 结果直接转（map_err(ServiceError::from_anyhow) 用；From 已覆盖 ?，
    /// 但 map_err 处需要显式函数）
    pub fn from_anyhow(e: anyhow::Error) -> Self {
        Self::internal(e.to_string())
    }
}

/// ChatServiceStrings.kt（en）里错误链路上用户能看到的部分
mod strings {
    pub const ERROR_TITLE_SEND_MESSAGE: &str = "Message send failed";
    pub const ERROR_TITLE_GENERATION: &str = "Message generation failed";
    pub const ERROR_TITLE_REGENERATE_MESSAGE: &str = "Message regeneration failed";
    pub const ERROR_TITLE_TOOL_APPROVAL: &str = "Tool call processing failed";
    pub const ERROR_TITLE_GENERATE_TITLE: &str = "Auto title generation failed";
    pub const NETWORK_UNKNOWN_HOST: &str = "Unable to resolve server address";
    pub const NETWORK_TIMEOUT: &str = "Connection timed out";
    pub const NETWORK_UNREACHABLE: &str = "Unable to connect to server";
    pub const NETWORK_DISCONNECTED: &str = "Network connection lost";
}

/// 网络类错误按 cause 文本粗分类（对应 Kotlin 按异常类型 switch；
/// lw-ai 的 ProviderError::Transport 里带 reqwest 错误链文本）
fn network_reason(cause: &str) -> &'static str {
    let c = cause.to_lowercase();
    if c.contains("resolve")
        || c.contains("dns")
        || c.contains("name or service")
        || c.contains("no host")
    {
        strings::NETWORK_UNKNOWN_HOST
    } else if c.contains("timed out") || c.contains("timeout") {
        strings::NETWORK_TIMEOUT
    } else if c.contains("unable to connect")
        || c.contains("refused")
        || c.contains("unreachable")
        || c.contains("connect")
    {
        strings::NETWORK_UNREACHABLE
    } else {
        strings::NETWORK_DISCONNECTED
    }
}

/// NETWORK_RETRYING = "%1$s. Retrying (%2$d/%3$d)…"
fn retry_status(attempt: &RetryAttempt) -> String {
    format!(
        "{}. Retrying ({}/{})…",
        network_reason(&attempt.cause),
        attempt.retry,
        attempt.max_retries
    )
}

/// ChatError（错误经 SSE error 事件透给 web-ui；title 供 UI 分组）
#[derive(Debug, Clone)]
pub struct ChatError {
    pub id: String,
    pub title: Option<String>,
    pub message: String,
    pub conversation_id: Option<String>,
    /// "checkFastModelSettings" 这类 UI 提示动作
    pub solution: Option<String>,
}

// ---------------------------------------------------------------------------
// ChatService
// ---------------------------------------------------------------------------

const IDLE_TIMEOUT: Duration = Duration::from_secs(5);
const CANCEL_GRACE: Duration = Duration::from_secs(5);
/// runTurn 事件循环的空闲轮询周期：没有 chunk 时靠它检查取消旗
const CANCEL_TICK: Duration = Duration::from_millis(200);

pub type ChatServiceRef = Arc<ChatService>;

pub struct ChatService {
    db: Arc<Db>,
    settings_store: SettingsStore,
    provider: Arc<dyn AiProvider>,
    manager: std::sync::OnceLock<Arc<SessionManager>>,
    errors_tx: watch::Sender<Vec<ChatError>>,
    /// watch 初值保活（receiver_count==0 时 send 不更新值；send_replace 不受影响但照旧保活）
    _errors_rx: watch::Receiver<Vec<ChatError>>,
    /// 对应 Kotlin 的 synchronized(session)：包住 take_next + set_job 的临界区，
    /// 绝不跨 await 持有
    dispatch_lock: std::sync::Mutex<()>,
}

impl ChatService {
    pub fn new(
        db: Arc<Db>,
        settings_store: SettingsStore,
        provider: Arc<dyn AiProvider>,
    ) -> ChatServiceRef {
        let (errors_tx, errors_rx) = watch::channel(Vec::new());
        let this = Arc::new(Self {
            db,
            settings_store,
            provider,
            manager: std::sync::OnceLock::new(),
            errors_tx,
            _errors_rx: errors_rx,
            dispatch_lock: std::sync::Mutex::new(()),
        });
        let weak = Arc::downgrade(&this);
        let manager = SessionManager::new_arc(ManagerConfig {
            store: this.clone(),
            on_slot_cleared: Arc::new(move |session: &SessionRef| {
                let Some(this) = weak.upgrade() else { return };
                // 对应 onGenerationFinished：出错暂停由任务体自己做，这里只重新分发队列
                let _g = this.dispatch_lock.lock().unwrap();
                this.dispatch_inbox(session);
            }), // memory 整理不建模（M5）
            on_session_removed: Arc::new(|_| {}),
            idle_timeout: IDLE_TIMEOUT,
        });
        let _ = this.manager.set(manager);
        this
    }

    pub fn manager(&self) -> &Arc<SessionManager> {
        self.manager.get().expect("manager set in new")
    }
    pub fn db(&self) -> &Arc<Db> {
        &self.db
    }
    pub fn settings_store(&self) -> &SettingsStore {
        &self.settings_store
    }

    fn settings(&self) -> Value {
        self.settings_store.snapshot()
    }

    // ---- 错误列表 ----

    pub fn add_error(
        &self,
        message: String,
        title: Option<String>,
        conversation_id: Option<String>,
        solution: Option<String>,
    ) {
        let error = ChatError {
            id: uuid::Uuid::new_v4().to_string(),
            title,
            message,
            conversation_id,
            solution,
        };
        let latest = {
            let mut current = self.errors_tx.borrow().clone();
            current.push(error);
            current
        };
        self.errors_tx.send_replace(latest);
    }

    pub fn errors_snapshot(&self) -> Vec<ChatError> {
        self.errors_tx.borrow().clone()
    }

    pub fn subscribe_errors(&self) -> watch::Receiver<Vec<ChatError>> {
        self.errors_tx.subscribe()
    }

    pub fn dismiss_error(&self, id: &str) {
        let latest = self
            .errors_tx
            .borrow()
            .iter()
            .filter(|e| e.id != id)
            .cloned()
            .collect();
        self.errors_tx.send_replace(latest);
    }

    pub fn clear_errors(&self) {
        self.errors_tx.send_replace(Vec::new());
    }

    // ---- settings 写回（updateChatAssistant/search 的失败映射）----

    fn map_update_err(e: crate::settings::UpdateError) -> ServiceError {
        ServiceError {
            status: e.status,
            message: e.message,
        }
    }

    // ---- 静态小工具 ----

    fn current_assistant_raw(settings: &Value) -> &Value {
        let assistants = settings.get("assistants").and_then(|a| a.as_array());
        let selected = settings.get("assistantId").and_then(|a| a.as_str());
        assistants
            .into_iter()
            .flatten()
            .find(|a| a.get("id").and_then(|x| x.as_str()) == selected)
            .or_else(|| assistants.into_iter().flatten().next())
            .unwrap_or(&Value::Null)
    }

    fn all_model_snapshots(settings: &Value) -> HashMap<String, ModelSnapshot> {
        settings
            .get("providers")
            .and_then(|p| p.as_array())
            .into_iter()
            .flatten()
            .flat_map(|provider| {
                provider
                    .get("models")
                    .and_then(|m| m.as_array())
                    .into_iter()
                    .flatten()
            })
            .filter_map(|model| {
                let id = model.get("id").and_then(|x| x.as_str())?;
                Some((
                    id.to_string(),
                    ModelSnapshot {
                        model_id: model
                            .get("modelId")
                            .and_then(|x| x.as_str())
                            .unwrap_or_default()
                            .to_string(),
                        display_name: model
                            .get("displayName")
                            .and_then(|x| x.as_str())
                            .unwrap_or_default()
                            .to_string(),
                    },
                ))
            })
            .collect()
    }
}

impl Store for ChatService {
    /// `prepareWrite`：落库即开始，把助手配置固定到会话上 + 补模型快照
    fn prepare_write(&self) -> Box<dyn Fn(Conversation) -> Conversation + Send> {
        let settings = self.settings();
        let models = Self::all_model_snapshots(&settings);
        Box::new(move |c| fill_model_snapshots(&request::bind_config(&settings, &c), &models))
    }

    /// `loadConversation`：库里那份 bindConfig 后若有变化，把 config 列当场洗成新值
    fn load(&self, id: &str) -> anyhow::Result<Option<Conversation>> {
        let Some(row) = self.db.get_conversation(id)? else {
            return Ok(None);
        };
        let nodes = self.db.load_nodes(id)?;
        let loaded = Conversation::from_db(row, nodes)?;
        let bound = request::bind_config(&self.settings(), &loaded);
        if bound.to_row().config != loaded.to_row().config {
            self.db
                .update_conversation_config(id, &bound.to_row().config)?;
        }
        Ok(Some(bound))
    }

    /// getOrCreate 初值：当前助手，不带 preset
    fn create_session_initial(&self, id: &str) -> Conversation {
        let assistant_id = Self::current_assistant_raw(&self.settings())
            .get("id")
            .and_then(|x| x.as_str())
            .unwrap_or_default()
            .to_string();
        Conversation::new(id, assistant_id)
    }

    /// `newConversation`：带助手预置消息
    fn create_new(&self, id: &str) -> Conversation {
        let settings = self.settings();
        let mut conversation = self.create_session_initial(id);
        let assistant = assistant_view_of_current(&settings, &conversation);
        conversation.update_current_messages(&assistant.preset_messages);
        conversation
    }

    fn write(&self, current: &Conversation) -> anyhow::Result<()> {
        self.db
            .save_conversation(&current.to_row(), &current.to_node_rows())
    }

    fn update_title(&self, id: &str, title: &str) -> anyhow::Result<()> {
        self.db.update_title(id, title)
    }
    fn update_pin(&self, id: &str, is_pinned: bool) -> anyhow::Result<()> {
        self.db.update_pin_status(id, is_pinned)
    }
    fn update_folder(&self, id: &str, folder_id: Option<&str>) -> anyhow::Result<()> {
        self.db.update_folder_id(id, folder_id)
    }
    fn update_assistant(&self, id: &str, assistant_id: &str) -> anyhow::Result<()> {
        self.db.update_assistant_id(id, assistant_id)
    }
    fn update_config_blob(&self, id: &str, conversation: &Conversation) -> anyhow::Result<()> {
        self.db
            .update_conversation_config(id, &conversation.to_row().config)
    }
}

/// 会话还没开始时用的助手视图（stored_assistant_raw 对空 assistantId 的会话退全局/第一个）
fn assistant_view_of_current(settings: &Value, conversation: &Conversation) -> AssistantView {
    request::assistant_view(request::stored_assistant_raw(settings, conversation))
}

// ---------------------------------------------------------------------------
// 会话加载 / mutate
// ---------------------------------------------------------------------------

impl ChatService {
    /// `withLoadedSession`：get_or_create + initialize；`create_if_missing=false`
    /// 时库里没有 → NotFound（pin/move/folder 这类元数据操作用）
    pub async fn with_loaded_session(
        &self,
        id: &str,
        create_if_missing: bool,
    ) -> Result<SessionRef, ServiceError> {
        let existing = self.manager().get(id);
        let need_check = match &existing {
            Some(session) => !session.is_initialized(),
            None => true,
        };
        if !create_if_missing
            && need_check
            && !self
                .db
                .exists_conversation(id)
                .map_err(ServiceError::from_anyhow)?
        {
            return Err(ServiceError::not_found("Conversation not found"));
        }
        let session = existing.unwrap_or_else(|| self.manager().get_or_create(id));
        session
            .initialize()
            .await
            .map_err(ServiceError::from_anyhow)?;
        Ok(session)
    }

    /// `mutate`：最新状态上变换 → flush → 重新分发队列；transform 可抛领域错误
    async fn mutate_result(
        self: &Arc<Self>,
        id: &str,
        transform: impl FnOnce(&Conversation) -> Result<Conversation, ServiceError>,
    ) -> Result<Arc<Conversation>, ServiceError> {
        let session = self.with_loaded_session(id, true).await?;
        let error_slot: std::sync::Mutex<Option<ServiceError>> = std::sync::Mutex::new(None);
        let applied = session.try_update(|conversation| match transform(conversation) {
            Ok(next) => Some(next),
            Err(e) => {
                *error_slot.lock().unwrap() = Some(e);
                None
            }
        });
        if applied.is_none() {
            if let Some(e) = error_slot.lock().unwrap().take() {
                return Err(e);
            }
        }
        session.flush().await.map_err(ServiceError::from_anyhow)?;
        let _g = self.dispatch_lock.lock().unwrap();
        self.dispatch_inbox(&session);
        Ok(session.state())
    }

    /// `finishInterruptedPendingTools`
    async fn finish_interrupted_pending_tools(
        &self,
        session: &SessionRef,
    ) -> Result<(), ServiceError> {
        session.try_update(|c| {
            let mut next = c.clone();
            next.cancel_interrupted_tools();
            Some(next)
        });
        session.flush().await.map_err(ServiceError::from_anyhow)?;
        Ok(())
    }

    /// `reportFailure`：暂停队列 + 报错（取消不会走到这里）
    fn report_failure(&self, session: &SessionRef, error: String, title: &str) {
        tracing::error!("[{title}] conversation {}: {error}", session.id);
        session.inbox.pause();
        self.add_error(
            error,
            Some(title.to_string()),
            Some(session.id.clone()),
            None,
        );
    }
}

// ---------------------------------------------------------------------------
// 收件箱
// ---------------------------------------------------------------------------

impl ChatService {
    pub fn inbox_snapshot(&self, id: &str) -> Option<Vec<QueuedMessage>> {
        self.manager().get(id).map(|s| s.inbox.snapshot_messages())
    }

    pub fn remove_inbox_item(self: &Arc<Self>, id: &str, item_id: &str) {
        let Some(session) = self.manager().get(id) else {
            return;
        };
        session.inbox.remove(item_id);
        let _g = self.dispatch_lock.lock().unwrap();
        self.dispatch_inbox(&session);
    }

    pub fn begin_edit_queued_message(&self, id: &str, message_id: &str) -> Option<QueuedMessage> {
        self.manager().get(id)?.inbox.begin_edit(message_id)
    }

    pub fn finish_edit_queued_message(
        self: &Arc<Self>,
        id: &str,
        message_id: &str,
        parts: Option<Vec<UIMessagePart>>,
    ) {
        let Some(session) = self.manager().get(id) else {
            return;
        };
        session.inbox.finish_edit(message_id, parts);
        let _g = self.dispatch_lock.lock().unwrap();
        self.dispatch_inbox(&session);
    }

    pub fn resume_inbox(self: &Arc<Self>, id: &str) {
        let Some(session) = self.manager().get(id) else {
            return;
        };
        session.inbox.resume();
        let _g = self.dispatch_lock.lock().unwrap();
        self.dispatch_inbox(&session);
    }

    pub fn post_notice(self: &Arc<Self>, id: &str, key: &str, notice: UIMessagePart) {
        let session = self.manager().get_or_create(id);
        session.inbox.post_notice(key, notice);
        let _g = self.dispatch_lock.lock().unwrap();
        self.dispatch_inbox(&session);
    }

    /// `sendMessage`：队里没有用户输入 → 视作用户要继续，恢复队列
    pub fn send_message(self: &Arc<Self>, id: &str, parts: Vec<UIMessagePart>, answer: bool) {
        if parts.is_empty() || is_empty_input_message(&parts) {
            return;
        }
        let session = self.manager().get_or_create(id);
        let _g = self.dispatch_lock.lock().unwrap();
        if session.inbox.snapshot_messages().is_empty() {
            session.inbox.resume();
        }
        session.inbox.enqueue(parts, answer);
        self.dispatch_inbox(&session);
    }

    /// `dispatchInbox`（调用方须持 dispatch_lock）
    fn dispatch_inbox(self: &Arc<Self>, session: &SessionRef) {
        if !session.can_start_next_turn() {
            return;
        }
        match session.inbox.take_next() {
            Some(InboxTurn::Message(queued)) => {
                session.set_submitting_message(Some(queued.clone()));
                self.clone().send_queued_message(session, queued);
            }
            Some(InboxTurn::Notices) => self.clone().send_queued_notices(session),
            None => {}
        }
    }

    /// 统一的任务启动：child 跑 body（带 done_guard，Drop 必发完成信号），
    /// supervisor 等信号后 drop 槽位 guard（abort 也不会漏槽）。
    /// set_job 必须已在调用方做完（先占槽再 spawn，防快速失败任务永久占槽的时序倒挂）。
    fn spawn_job<F: std::future::Future<Output = ()> + Send + 'static>(
        &self,
        session: &SessionRef,
        job: &Arc<Job>,
        previous: Option<Arc<Job>>,
        body: F,
    ) {
        let done_guard = job.done_guard();
        let child = tokio::spawn(async move {
            let _done = done_guard;
            body.await;
        });
        session.attach_handle(job, child);
        let (session2, job2) = (session.clone(), job.clone());
        tokio::spawn(async move {
            job2.await_done().await;
            // Kotlin setJob 的 invokeOnCompletion：cancelPrevious=false 的新任务被取消时
            // 顺带打前一个（after_previous 的等待会因此快速收口）
            if job2.is_cancelled() {
                if let Some(previous) = &previous {
                    previous.request_cancel();
                }
            }
            drop(session2.guard(&job2));
        });
    }

    /// `afterPreviousGeneration`：等前一个任务收口。自己被取消时旗已打到 previous
    /// （supervisor 负责转打），这里继续等它结束即可。
    async fn after_previous(job: &Arc<Job>, previous: &Arc<Job>) {
        tokio::pin!(job);
        tokio::pin!(previous);
        tokio::select! {
            _ = previous.as_mut().await_done() => {}
            _ = job.as_mut().await_cancelled() => {
                previous.as_mut().request_cancel();
                // 兜底：旗没人接（任务卡在非协作点）也要收口；强杀由 supervisor 的句柄兜底
                let _ = tokio::time::timeout(CANCEL_GRACE, previous.as_mut().await_done()).await;
            }
        }
    }

    /// `sendQueuedMessage`
    fn send_queued_message(self: Arc<Self>, session: &SessionRef, queued: QueuedMessage) {
        let job = session.allocate_job();
        session.set_job(&job, true);
        let this = self.clone();
        let (session2, job2, queued2) = (session.clone(), job.clone(), queued.clone());
        let body = async move {
            let result = this.run_send_turn(&session2, &job2, &queued2).await;
            // invokeOnCompletion：还是这条在提交中就清掉引用
            if session2
                .submitting_message()
                .is_some_and(|m| m.id == queued2.id)
            {
                session2.set_submitting_message(None);
            }
            if let Err(e) = result {
                this.report_failure(&session2, e, strings::ERROR_TITLE_SEND_MESSAGE);
            }
        };
        self.spawn_job(session, &job, None, body);
    }

    async fn run_send_turn(
        self: &Arc<Self>,
        session: &SessionRef,
        job: &Arc<Job>,
        queued: &QueuedMessage,
    ) -> Result<(), String> {
        // 新消息开始初始化前就清掉旧回复（对应 replyMessageId.value = null）
        session.set_reply_message_id(None);
        if job.is_cancelled() {
            return Ok(());
        }
        session.initialize().await.map_err(|e| e.to_string())?;
        self.finish_interrupted_pending_tools(session)
            .await
            .map_err(|e| e.message)?;

        let settings = self.settings();
        let conversation = session.state();
        let assistant = assistant_view_of_current(&settings, &conversation);
        let processed = request::replace_user_regexes(&queued.parts, &assistant);

        // 等待中的通知存成用户消息之前的节点；不回复的轮次留着等单独开一轮
        let notices = if queued.answer {
            session.inbox.take_notices()
        } else {
            Vec::new()
        };
        let user_parts = processed.clone();
        session.update(|c| {
            let mut next = c.clone();
            if !notices.is_empty() {
                next.message_nodes.push(MessageNode::of(
                    UIMessage::builder(MessageRole::User).parts(notices).build(),
                ));
            }
            next.message_nodes.push(MessageNode::of(
                UIMessage::builder(MessageRole::User)
                    .parts(user_parts)
                    .build(),
            ));
            next
        });
        session.flush().await.map_err(|e| e.to_string())?;
        session.set_submitting_message(None);

        if queued.answer {
            self.run_turn(session, job, None).await;
        }
        Ok(())
    }

    /// `sendQueuedNotices`：只有通知在等时单独开一轮
    fn send_queued_notices(self: Arc<Self>, session: &SessionRef) {
        let job = session.allocate_job();
        session.set_reply_message_id(None);
        session.set_job(&job, true);
        let this = self.clone();
        let (session2, job2) = (session.clone(), job.clone());
        let body = async move {
            let result: Result<(), String> = async {
                // 通知来自已经开始过的会话；会话刚被删除时不能重新创建
                if !session2.is_initialized()
                    && !this
                        .db
                        .exists_conversation(&session2.id)
                        .map_err(|e| e.to_string())?
                {
                    session2.inbox.take_notices(); // 丢弃通知
                    return Ok(());
                }
                session2.initialize().await.map_err(|e| e.to_string())?;
                if session2.state().is_awaiting_tool_approval() {
                    return Ok(()); // 等审批时通知并入审批后的那轮
                }
                let notices = session2.inbox.take_notices();
                if notices.is_empty() {
                    return Ok(());
                }
                session2.update(|c| {
                    let mut next = c.clone();
                    next.message_nodes.push(MessageNode::of(
                        UIMessage::builder(MessageRole::User).parts(notices).build(),
                    ));
                    next
                });
                session2.flush().await.map_err(|e| e.to_string())?;
                this.run_turn(&session2, &job2, None).await;
                Ok(())
            }
            .await;
            if let Err(e) = result {
                this.report_failure(&session2, e, strings::ERROR_TITLE_GENERATION);
            }
        };
        self.spawn_job(session, &job, None, body);
    }
}

// ---------------------------------------------------------------------------
// runTurn
// ---------------------------------------------------------------------------

struct ReplyTarget {
    history: Vec<UIMessage>,
    node_id: String,
    continued_message_id: Option<String>,
}

/// `replyTargetOf`：历史截到被重生节点之前；上一条是助手消息就在它原节点上续写
fn reply_target_of(
    conversation: &Conversation,
    regenerate_node_id: Option<&str>,
) -> Option<ReplyTarget> {
    let nodes = &conversation.message_nodes;
    let history = match regenerate_node_id {
        Some(node_id) => {
            let index = nodes.iter().position(|n| n.id == node_id)?;
            conversation
                .current_messages()
                .into_iter()
                .take(index)
                .collect()
        }
        None => conversation.current_messages(),
    };
    let node_id = match history.last() {
        Some(last) if last.role == MessageRole::Assistant => nodes[history.len() - 1].id.clone(),
        _ => match regenerate_node_id {
            Some(node_id) => node_id.to_string(),
            None => uuid::Uuid::new_v4().to_string(),
        },
    };
    let continued_message_id = history
        .last()
        .filter(|m| m.role == MessageRole::Assistant)
        .map(|m| m.id.clone());
    Some(ReplyTarget {
        history,
        node_id,
        continued_message_id,
    })
}

/// 一次 agent 运行的 hooks：beta 只有占位符/展开通知，无模板/注入/工具
struct TurnHooks {
    turn: ChatTurn,
    settings_store: SettingsStore,
    session: SessionRef,
    job: Arc<Job>,
}

#[async_trait]
impl AgentHooks for TurnHooks {
    async fn prepare_step(
        &self,
        messages: Vec<UIMessage>,
    ) -> Result<lw_ai::agent::StepRequest, AgentError> {
        if self.job.is_cancelled() {
            return Err(AgentError::Internal("generation cancelled".into()));
        }
        // 每一步现读设置：会话中途改温度下一请求即生效（对齐 Kotlin buildStep 读实时 settings）
        let settings = self.settings_store.snapshot();
        // 模板语法错等 → 打断本轮生成（对齐 Kotlin Pebble 异常经 transformers 链上抛）
        let step = request::build_step(&self.turn, &settings, &messages)
            .map_err(|e| AgentError::Internal(e.to_string()))?;
        Ok(lw_ai::agent::StepRequest {
            messages: step.messages,
            params: step.params,
        })
    }

    async fn pending_parts(&self) -> Vec<UIMessagePart> {
        self.session.inbox.take_notices()
    }
}

impl ChatService {
    /// `runTurn`：生成直到模型不再调工具 / 等审批 / 步数上限。
    /// 失败自带报告（pause + addError），取消按旗静默收口。
    async fn run_turn(
        self: &Arc<Self>,
        session: &SessionRef,
        job: &Arc<Job>,
        regenerate_node_id: Option<String>,
    ) {
        let conversation_id = session.id.clone();
        session.set_reply_message_id(None);

        let settings = self.settings();
        // 清上一轮建议；不可恢复执行的工具调用先去掉（重新生成只清要发的那段）
        let conversation = session.update(|latest| {
            let until_node = regenerate_node_id
                .as_ref()
                .and_then(|node_id| latest.message_nodes.iter().position(|n| &n.id == node_id))
                .unwrap_or(latest.message_nodes.len());
            let mut next = latest.clone();
            next.chat_suggestions = Vec::new();
            next.without_unresumable_tool_calls(until_node);
            next
        });

        let mut target = match reply_target_of(&conversation, regenerate_node_id.as_deref()) {
            Some(target) => target,
            None => return self.fail_turn(session, "message node not found".into()),
        };
        session.set_reply_message_id(target.continued_message_id.clone());

        let turn = match request::create_turn(&settings, &conversation) {
            Ok(turn) => turn,
            Err(e) => return self.fail_turn(session, e.to_string()),
        };

        // Paused（beta 无压缩暂停）后重开 target 再跑；循环结构与 Kotlin 对齐
        let result: Result<AgentFinishReason, String> = loop {
            let (events_tx, mut events_rx) = mpsc::unbounded_channel::<AgentEvent>();
            let agent_request = AgentRequest {
                provider: self.provider.clone(),
                config: turn.openai.clone(),
                messages: target.history.clone(),
                tools: Vec::new(), // beta：不注册真实工具
                stream: turn.stream_output,
                max_steps: 256,
                retry: request::retry_policy(&self.settings()),
            };
            let hooks = Arc::new(TurnHooks {
                turn: turn.clone(),
                settings_store: self.settings_store.clone(),
                session: session.clone(),
                job: job.clone(),
            });
            // run_agent 独立任务跑（对应 Kotlin 的 deferred）：inline future 在
            // 下面 recv 循环里没有 poll 点，事件永远发不出来 → 死锁
            let run_task = tokio::spawn(lw_ai::agent::run_agent(agent_request, hooks, events_tx));
            let mut finished: Option<AgentFinishReason> = None;

            loop {
                // 取消即时唤醒（select 双支），chunk 间隙不再等 tick；
                // provider 挂死、tx 不关时靠取消旗 + abort run 任务收口
                if job.is_cancelled() {
                    run_task.abort();
                    break;
                }
                tokio::select! {
                    _ = job.as_ref().await_cancelled() => continue,
                    recv = events_rx.recv() => match recv {
                        Some(event) => match event {
                            AgentEvent::MessageUpdated(message) => {
                                session.set_processing_status(None); // 新内容说明重试已成功
                                let reply_node_id = target.node_id.clone();
                                session.update(|c| {
                                    let mut next = c.clone();
                                    next.upsert_message(&reply_node_id, message.clone());
                                    next
                                });
                                session.set_reply_message_id(Some(message.id));
                            }
                            AgentEvent::Retrying(attempt) => {
                                tracing::warn!(
                                    "provider retry {}/{}: {}",
                                    attempt.retry,
                                    attempt.max_retries,
                                    attempt.cause
                                );
                                session.set_processing_status(Some(retry_status(&attempt)));
                            }
                            AgentEvent::Finished(_, reason) => finished = Some(reason),
                        },
                        None => break, // events_tx 全部 drop：run 任务已结束
                    },
                }
            }
            // 等 run 任务落定，防止任务泄漏；取消路径刚 abort 过，回收即可
            let run_error = match run_task.await {
                Ok(Ok(_)) => None,
                Ok(Err(e)) => Some(e.to_string()),
                Err(e) => Some(format!("agent run task: {e}")),
            };
            if job.is_cancelled() {
                break Err("cancelled".into());
            }
            match finished {
                Some(AgentFinishReason::Paused) => {
                    // beta 无压缩：检查点不会插入，直接在当前末尾重开
                    target = match reply_target_of(&session.state(), None) {
                        Some(t) => t,
                        None => break Ok(AgentFinishReason::Completed),
                    };
                    session.set_reply_message_id(target.continued_message_id.clone());
                }
                Some(reason) => break Ok(reason),
                None => {
                    break Err(
                        run_error.unwrap_or_else(|| "agent finished without finish reason".into())
                    )
                }
            }
        };

        // finally（NonCancellable 语义：不管前面怎么走都要收口）
        session.set_processing_status(None);
        if let Err(e) = session.finish_generation().await {
            tracing::error!("finishGeneration failed for {conversation_id}: {e}");
        }

        let reason = match result {
            Ok(reason) => reason,
            Err(message) => {
                if message == "cancelled" {
                    return; // 取消只来自停止（已自行暂停）或删除；收尾照常
                }
                return self.fail_turn(session, message);
            }
        };

        // 等审批时这一轮还没结束：标题、建议等审批之后再补
        if !matches!(reason, AgentFinishReason::AwaitingApproval(_)) {
            self.spawn_background(
                self.manager().acquire(&conversation_id),
                |this, session| async move {
                    let _ = this.generate_title_inner(&session, false).await;
                },
            );
            self.spawn_background(
                self.manager().acquire(&conversation_id),
                |this, session| async move { this.generate_suggestion_inner(&session).await },
            );
        }
    }

    fn fail_turn(&self, session: &SessionRef, message: String) {
        session.inbox.pause();
        self.add_error(
            message,
            Some(strings::ERROR_TITLE_GENERATION.to_string()),
            Some(session.id.clone()),
            None,
        );
    }

    /// `launchWithSession`：acquire → 干活 → release（后台元数据生成用）
    fn spawn_background<F, Fut>(self: &Arc<Self>, session: SessionRef, work: F)
    where
        F: FnOnce(ChatServiceRef, SessionRef) -> Fut + Send + 'static,
        Fut: std::future::Future<Output = ()> + Send + 'static,
    {
        let this = self.clone();
        tokio::spawn(async move {
            work(this.clone(), session.clone()).await;
            session.release();
        });
    }
}

// ---------------------------------------------------------------------------
// 消息操作入口
// ---------------------------------------------------------------------------

impl ChatService {
    /// `initializeConversation`：打开会话即切当前助手
    pub async fn initialize_conversation(&self, id: &str) -> Result<(), ServiceError> {
        let session = self.with_loaded_session(id, true).await?;
        let assistant_id = session.state().assistant_id.clone();
        self.settings_store
            .update(move |mut settings| {
                settings["assistantId"] = json!(assistant_id);
                Ok(settings)
            })
            .await
            .map_err(Self::map_update_err)?;
        Ok(())
    }

    /// `getConversation`：已加载的以内存为准，否则读数据库
    pub async fn get_conversation(&self, id: &str) -> Result<Option<Conversation>, ServiceError> {
        if let Some(session) = self.manager().get(id) {
            if session.is_initialized() {
                return Ok(Some((*session.state()).clone()));
            }
        }
        if let Some(row) = self
            .db
            .get_conversation(id)
            .map_err(ServiceError::from_anyhow)?
        {
            let nodes = self.db.load_nodes(id).map_err(ServiceError::from_anyhow)?;
            return Ok(Some(
                Conversation::from_db(row, nodes).map_err(ServiceError::from_anyhow)?,
            ));
        }
        Ok(None)
    }

    pub fn is_generating(&self, id: &str) -> bool {
        self.manager().get(id).is_some_and(|s| s.is_generating())
    }

    pub fn add_conversation_reference(&self, id: &str) {
        self.manager().acquire(id);
    }
    pub fn remove_conversation_reference(&self, id: &str) {
        self.manager().release(id);
    }

    /// `regenerateAtMessage`：重生成用户消息 → 截掉它之后的节点再回复；助手消息 → 它节点上新分支
    pub fn regenerate_at_message(self: &Arc<Self>, id: &str, message_id: &str) {
        let session = self.manager().get_or_create(id);
        let _g = self.dispatch_lock.lock().unwrap();
        let previous = session.current_job();
        let job = session.allocate_job();
        session.set_job(&job, true); // cancelPrevious=true：打旧任务
        let this = self.clone();
        let (session2, job2) = (session.clone(), job.clone());
        let message_id = message_id.to_string();
        let previous_for_body = previous.clone();
        let body = async move {
            if let Some(previous) = &previous_for_body {
                ChatService::after_previous(&job2, previous).await;
            }
            let result = this
                .run_regenerate_turn(&session2, &job2, &message_id)
                .await;
            if let Err(e) = result {
                this.report_failure(&session2, e, strings::ERROR_TITLE_REGENERATE_MESSAGE);
            }
        };
        self.spawn_job(&session, &job, previous.clone(), body);
    }

    async fn run_regenerate_turn(
        self: &Arc<Self>,
        session: &SessionRef,
        job: &Arc<Job>,
        message_id: &str,
    ) -> Result<(), String> {
        session.set_reply_message_id(None);
        if job.is_cancelled() {
            return Ok(());
        }
        session.initialize().await.map_err(|e| e.to_string())?;
        let Some((node_id, role)) = session
            .state()
            .message_node_by_message_id(message_id)
            .map(|node| (node.id.clone(), node.role()))
        else {
            return Ok(()); // 消息已不在
        };
        if role == MessageRole::User {
            let edited = session.try_update(|c| {
                let index = c.message_nodes.iter().position(|n| n.id == node_id)?;
                let mut next = c.clone();
                next.message_nodes.truncate(index + 1);
                Some(next)
            });
            if edited.is_none() {
                return Ok(()); // 查找之后节点被删了
            }
            session.flush().await.map_err(|e| e.to_string())?;
            self.run_turn(session, job, None).await;
        } else {
            self.run_turn(session, job, Some(node_id)).await;
        }
        Ok(())
    }

    /// `handleToolApproval`：写审批结果；当前分支全部处理完才继续生成
    pub fn handle_tool_approval(
        self: &Arc<Self>,
        id: &str,
        tool_call_id: &str,
        approved: bool,
        reason: String,
        answer: Option<String>,
    ) {
        let session = self.manager().get_or_create(id);
        let _g = self.dispatch_lock.lock().unwrap();
        let previous = session.current_job();
        let job = session.allocate_job();
        session.set_job(&job, false); // 不取消上一轮（比如等审批的生成不算结束）
        let this = self.clone();
        let (session2, job2) = (session.clone(), job.clone());
        let tool_call_id = tool_call_id.to_string();
        let state = match &answer {
            Some(answer) => ToolApprovalState::Answered {
                answer: answer.clone(),
            },
            None if approved => ToolApprovalState::Approved,
            None => ToolApprovalState::Denied {
                reason: reason.clone(),
            },
        };
        let previous_for_body = previous.clone();
        let body = async move {
            if let Some(previous) = &previous_for_body {
                ChatService::after_previous(&job2, previous).await;
            }
            if job2.is_cancelled() {
                return;
            }
            let result: Result<(), String> = async {
                session2.initialize().await.map_err(|e| e.to_string())?;
                let updated = session2.try_update(|c| {
                    let mut next = c.clone();
                    if next.with_tool_approval(&tool_call_id, state.clone()) {
                        Some(next)
                    } else {
                        None // 当前分支没有这个待审批调用：过期审批，忽略
                    }
                });
                let Some(updated) = updated else {
                    return Ok(());
                };
                session2.flush().await.map_err(|e| e.to_string())?;
                if !updated.is_awaiting_tool_approval() {
                    this.run_turn(&session2, &job2, None).await;
                }
                Ok(())
            }
            .await;
            if let Err(e) = result {
                this.report_failure(&session2, e, strings::ERROR_TITLE_TOOL_APPROVAL);
            }
        };
        self.spawn_job(&session, &job, previous.clone(), body);
    }

    /// `stopGeneration`
    pub async fn stop_generation(&self, id: &str) -> Result<(), ServiceError> {
        let Some(session) = self.manager().get(id) else {
            return Ok(());
        };
        let jobs = {
            let _g = self.dispatch_lock.lock().unwrap();
            session.inbox.pause();
            session.cancel_jobs()
        };
        if jobs.is_empty() {
            return Ok(());
        }
        session.join_cancelled(&jobs, CANCEL_GRACE).await;
        if session.is_initialized() {
            self.finish_interrupted_pending_tools(&session).await?;
        }
        Ok(())
    }

    pub async fn edit_message(
        self: &Arc<Self>,
        id: &str,
        message_id: &str,
        parts: Vec<UIMessagePart>,
    ) -> Result<(), ServiceError> {
        if parts.is_empty() || is_empty_input_message(&parts) {
            return Ok(());
        }
        self.mutate_result(id, move |conversation| {
            let mut next = conversation.clone();
            next.edit_message(message_id, parts);
            Ok(next)
        })
        .await
        .map(|_| ())
    }

    pub async fn select_message_node(
        self: &Arc<Self>,
        id: &str,
        node_id: &str,
        select_index: usize,
    ) -> Result<(), ServiceError> {
        self.mutate_result(id, move |conversation| {
            let node = conversation
                .message_nodes
                .iter()
                .find(|n| n.id == node_id)
                .ok_or_else(|| ServiceError::not_found("Message node not found"))?;
            if select_index >= node.messages.len() {
                return Err(ServiceError::bad_request("Invalid selectIndex"));
            }
            if node.select_index == select_index {
                return Ok(conversation.clone());
            }
            let mut next = conversation.clone();
            next.select_branch(node_id, select_index);
            Ok(next)
        })
        .await
        .map(|_| ())
    }

    pub async fn delete_message(
        self: &Arc<Self>,
        id: &str,
        message_id: &str,
        fail_if_missing: bool,
    ) -> Result<(), ServiceError> {
        self.mutate_result(id, move |conversation| {
            let mut next = conversation.clone();
            if !next.delete_message(message_id) && fail_if_missing {
                return Err(ServiceError::not_found("Message not found"));
            }
            Ok(next)
        })
        .await
        .map(|_| ())
    }

    /// `forkConversationAtMessage`：直接落库，打开时再从数据库加载
    pub async fn fork_conversation_at_message(
        &self,
        id: &str,
        message_id: &str,
    ) -> Result<Conversation, ServiceError> {
        let session = self.with_loaded_session(id, true).await?;
        let source = session.state();
        let existing_titles = self
            .db
            .get_titles_of_assistant(&source.assistant_id)
            .map_err(ServiceError::from_anyhow)?;
        let fork = source
            .fork(message_id, &existing_titles)
            .ok_or_else(|| ServiceError::not_found("Message not found"))?;
        let prepared = (self.prepare_write())(fork);
        self.db
            .save_conversation(&prepared.to_row(), &prepared.to_node_rows())
            .map_err(ServiceError::from_anyhow)?;
        Ok(prepared)
    }

    // ---- 会话元数据 ----

    /// `updateColumn`：按列写 + 内存同步；未落库的新会话补整份落库
    async fn update_column(
        &self,
        id: &str,
        transform: impl FnOnce(&Conversation) -> Conversation + Send + 'static,
        persist: impl FnOnce(&Conversation) -> anyhow::Result<()> + Send + 'static,
    ) -> Result<(), ServiceError> {
        let session = self.with_loaded_session(id, true).await?;
        session
            .update_metadata(transform, Box::new(persist), None)
            .await
            .map_err(ServiceError::from_anyhow)?;
        if !session.exists_in_database() {
            session.flush().await.map_err(ServiceError::from_anyhow)?;
        }
        Ok(())
    }

    /// `updateColumn`（createIfMissing=false：库里没有就 NotFound 的元数据操作）
    async fn update_metadata_op(
        &self,
        id: &str,
        transform: impl FnOnce(&Conversation) -> Conversation + Send + 'static,
        persist: impl FnOnce(&Conversation) -> anyhow::Result<()> + Send + 'static,
    ) -> Result<(), ServiceError> {
        let session = self.with_loaded_session(id, false).await?;
        session
            .update_metadata(transform, Box::new(persist), None)
            .await
            .map_err(ServiceError::from_anyhow)?;
        Ok(())
    }

    pub async fn update_title(&self, id: &str, title: &str) -> Result<(), ServiceError> {
        let db = self.db.clone();
        let title = title.to_string();
        self.update_column(
            id,
            move |c| {
                let mut next = c.clone();
                next.title = title.clone();
                next
            },
            move |updated| db.update_title(&updated.id, &updated.title),
        )
        .await
    }

    pub async fn update_system_prompt(
        &self,
        id: &str,
        system_prompt: Option<String>,
    ) -> Result<(), ServiceError> {
        let db = self.db.clone();
        self.update_column(
            id,
            move |c| {
                let mut next = c.clone();
                next.custom_system_prompt = system_prompt;
                next
            },
            move |updated| db.update_conversation_config(&updated.id, &updated.to_row().config),
        )
        .await
    }

    pub async fn toggle_pinned(&self, id: &str) -> Result<(), ServiceError> {
        let db = self.db.clone();
        self.update_metadata_op(
            id,
            |c| {
                let mut next = c.clone();
                next.is_pinned = !next.is_pinned;
                next
            },
            move |updated| db.update_pin_status(&updated.id, updated.is_pinned),
        )
        .await
    }

    pub async fn move_to_assistant(
        &self,
        id: &str,
        assistant_id: &str,
    ) -> Result<(), ServiceError> {
        let db = self.db.clone();
        let target = assistant_id.to_string();
        self.update_metadata_op(
            id,
            move |c| {
                let mut next = c.clone();
                // 文件夹属于助手，移动后清除原助手的文件夹归属
                next.assistant_id = target;
                next.folder_id = None;
                next
            },
            move |updated| db.update_assistant_id(&updated.id, &updated.assistant_id),
        )
        .await
    }

    pub async fn move_to_folder(
        &self,
        id: &str,
        folder_id: Option<&str>,
    ) -> Result<(), ServiceError> {
        if self.manager().get(id).is_none() {
            self.db
                .update_folder_id(id, folder_id)
                .map_err(ServiceError::from_anyhow)?;
            // 写库期间页面可能刚好打开了这个会话；还没有就直接完成
            if self.manager().get(id).is_none() {
                return Ok(());
            }
        }
        let db = self.db.clone();
        let folder = folder_id.map(|f| f.to_string());
        self.update_metadata_op(
            id,
            move |c| {
                let mut next = c.clone();
                next.folder_id = folder;
                next
            },
            move |updated| db.update_folder_id(&updated.id, updated.folder_id.as_deref()),
        )
        .await
    }

    /// `updateDraftConversationFolder`：还没开始的新会话跟随抽屉选中的文件夹
    pub async fn update_draft_folder(
        &self,
        id: &str,
        folder_id: Option<&str>,
    ) -> Result<(), ServiceError> {
        let session = self.with_loaded_session(id, true).await?;
        let assistant_id = session.state().assistant_id.clone();
        // 文件夹属于助手：不存在或不属于会话助手时不归入
        let target = match folder_id {
            None => None,
            Some(f) => self
                .db
                .list_folders(&assistant_id)
                .map_err(ServiceError::from_anyhow)?
                .into_iter()
                .find(|folder| folder.id == f)
                .map(|folder| folder.id),
        };
        session
            .update_draft(move |latest| {
                if latest.folder_id == target {
                    latest.clone()
                } else {
                    let mut next = latest.clone();
                    next.folder_id = target;
                    next
                }
            })
            .await;
        Ok(())
    }

    /// `hasGeneratingConversationInFolder`
    pub fn has_generating_in_folder(&self, folder_id: &str) -> bool {
        self.manager()
            .snapshot()
            .into_iter()
            .any(|s| s.is_generating() && s.state().folder_id.as_deref() == Some(folder_id))
    }

    /// `deleteFolder`：已加载的会话先清内存归属再删库
    pub async fn delete_folder(&self, folder_id: &str) -> Result<(), ServiceError> {
        for session in self.manager().snapshot() {
            if session.is_initialized() && session.state().folder_id.as_deref() == Some(folder_id) {
                let folder = folder_id.to_string();
                // 这一列由删文件夹时统一清空（FK 级联）；只改内存，不让会话变成脏
                let _ = session
                    .update_metadata(
                        move |c| {
                            let mut next = c.clone();
                            if next.folder_id.as_deref() == Some(folder.as_str()) {
                                next.folder_id = None;
                            }
                            next
                        },
                        Box::new(|_| Ok(())),
                        None,
                    )
                    .await;
            }
        }
        self.db
            .delete_folder(folder_id)
            .map_err(ServiceError::from_anyhow)?;
        Ok(())
    }

    // ---- 删除会话 ----

    /// `discardQueuedMessages`
    fn discard_queued_messages(&self, session: &SessionRef) {
        session.inbox.pause();
        for queued in session.inbox.snapshot_messages() {
            session.inbox.remove(&queued.id);
        }
        session.inbox.take_notices();
    }

    pub async fn delete_conversation(&self, id: &str) -> Result<(), ServiceError> {
        let session = self.manager().get_or_create(id);
        self.discard_queued_messages(&session);
        let fresh = self.create_new(id);
        let db = self.db.clone();
        let id_owned = id.to_string();
        session
            .replace(fresh, false, move |_| {
                // 内存那份和库里那份都要删；beta 无附件文件管理
                if db.exists_conversation(&id_owned)? {
                    db.delete_conversation(&id_owned)?;
                }
                Ok(())
            })
            .await
            .map_err(ServiceError::from_anyhow)?;
        self.manager().remove_if_idle(&session);
        Ok(())
    }

    pub async fn delete_conversations_of_assistant(
        &self,
        assistant_id: &str,
    ) -> Result<(), ServiceError> {
        let rows = self
            .db
            .list_conversations(
                &crate::db::ListFilter::OfAssistant { assistant_id },
                false,
                0,
                usize::MAX,
            )
            .map_err(ServiceError::from_anyhow)?;
        let mut ids: Vec<String> = rows.into_iter().map(|row| row.id).collect();
        for session in self.manager().snapshot() {
            if session.is_initialized()
                && session.state().assistant_id == assistant_id
                && !ids.iter().any(|id| id == &session.id)
            {
                ids.push(session.id.clone());
            }
        }
        for id in ids {
            self.delete_conversation(&id).await?;
        }
        Ok(())
    }

    // ---- 聊天页配置（updateChatAssistant / updateChatSearch 的 beta 形态）----

    /// POST /{id}/config 与 /{id}/injections 的合并语义（None = 不动）
    pub async fn update_chat_config(
        &self,
        id: &str,
        changes: ChatConfigChanges,
    ) -> Result<(), ServiceError> {
        let session = self.with_loaded_session(id, true).await?;
        let settings = self.settings();
        let conversation = session.state();

        if conversation.config.is_none() {
            // 会话还没开始：这些开关本就写在助手设置上
            let stored_id = request::stored_assistant_raw(&settings, &conversation)
                .get("id")
                .and_then(|x| x.as_str())
                .unwrap_or_default()
                .to_string();
            self.settings_store
                .update(move |mut settings| {
                    if let Some(assistants) = settings
                        .get_mut("assistants")
                        .and_then(|a| a.as_array_mut())
                    {
                        for assistant in assistants {
                            if assistant.get("id").and_then(|x| x.as_str())
                                == Some(stored_id.as_str())
                            {
                                apply_changes_to_assistant(assistant, &changes);
                            }
                        }
                    }
                    Ok(settings)
                })
                .await
                .map_err(Self::map_update_err)?;
            return Ok(());
        }

        // 会话持有的配置：只改这份 blob（持久化走 config 列 = ConversationExtra 信封）
        let old_chat_model_id = conversation.config.as_ref().and_then(|c| {
            c.get("chatModelId")
                .and_then(|x| x.as_str())
                .map(|s| s.to_string())
        });
        let mut next = (*conversation).clone();
        // injections 是域字段（Room 独立列 → 我们进 ConversationExtra 信封），不是 config blob 内容
        if let Some(ids) = &changes.mode_injection_ids {
            next.mode_injection_ids = ids.clone();
        }
        if let Some(ids) = &changes.lorebook_ids {
            next.lorebook_ids = ids.clone();
        }
        let mut config = next.config.take().unwrap_or_else(|| json!({}));
        apply_changes_to_config(&mut config, &changes);
        next.config = Some(config);
        // 内置搜索是模型自身的能力：模型变了才跟着新模型重算开关
        if let Some(new_id) = &changes.chat_model_id {
            if new_id.as_deref() != old_chat_model_id.as_deref() {
                let built_in = request::get_chat_model(&settings, &next)
                    .map(|resolved| model_has_search(resolved.model))
                    .unwrap_or(false);
                next.config.as_mut().unwrap()["builtInSearch"] = json!(built_in);
            }
        }
        let db = self.db.clone();
        session
            .update_metadata(
                move |_| next,
                Box::new(move |updated| {
                    db.update_conversation_config(&updated.id, &updated.to_row().config)
                }),
                None,
            )
            .await
            .map_err(ServiceError::from_anyhow)?;
        Ok(())
    }

    /// `updateChatSearch`：已开始的会话改 config blob；没开始的写回助手/模型
    pub async fn update_chat_search(
        &self,
        id: &str,
        enable_web_search: Option<bool>,
        built_in_search: Option<bool>,
    ) -> Result<(), ServiceError> {
        let session = self.with_loaded_session(id, true).await?;
        let conversation = session.state();
        if conversation.config.is_some() {
            let mut next = (*conversation).clone();
            if let Some(config) = next.config.as_mut().and_then(|c| c.as_object_mut()) {
                if let Some(v) = enable_web_search {
                    config.insert("enableWebSearch".into(), json!(v));
                }
                if let Some(v) = built_in_search {
                    config.insert("builtInSearch".into(), json!(v));
                }
            }
            let db = self.db.clone();
            session
                .update_metadata(
                    move |_| next,
                    Box::new(move |updated| {
                        db.update_conversation_config(&updated.id, &updated.to_row().config)
                    }),
                    None,
                )
                .await
                .map_err(ServiceError::from_anyhow)?;
            return Ok(());
        }
        let settings = self.settings();
        let model_id = request::get_chat_model(&settings, &conversation).and_then(|resolved| {
            resolved
                .model
                .get("id")
                .and_then(|x| x.as_str())
                .map(|s| s.to_string())
        });
        let stored_id = request::stored_assistant_raw(&settings, &conversation)
            .get("id")
            .and_then(|x| x.as_str())
            .unwrap_or_default()
            .to_string();
        self.settings_store
            .update(move |mut settings| {
                if let Some(enabled) = enable_web_search {
                    if let Some(assistants) = settings
                        .get_mut("assistants")
                        .and_then(|a| a.as_array_mut())
                    {
                        for assistant in assistants {
                            if assistant.get("id").and_then(|x| x.as_str())
                                == Some(stored_id.as_str())
                            {
                                assistant["enableWebSearch"] = json!(enabled);
                            }
                        }
                    }
                }
                if let (Some(built_in), Some(model_id)) = (built_in_search, &model_id) {
                    if let Some(providers) =
                        settings.get_mut("providers").and_then(|p| p.as_array_mut())
                    {
                        for provider in providers {
                            let Some(models) =
                                provider.get_mut("models").and_then(|m| m.as_array_mut())
                            else {
                                continue;
                            };
                            for model in models {
                                if model.get("id").and_then(|x| x.as_str())
                                    != Some(model_id.as_str())
                                {
                                    continue;
                                }
                                let mut tools: Vec<Value> = model
                                    .get("tools")
                                    .and_then(|t| t.as_array())
                                    .cloned()
                                    .unwrap_or_default()
                                    .into_iter()
                                    .filter(|t| t.as_str() != Some("search"))
                                    .collect();
                                if built_in {
                                    tools.push(json!("search"));
                                }
                                model["tools"] = json!(tools);
                            }
                        }
                    }
                }
                Ok(settings)
            })
            .await
            .map_err(Self::map_update_err)?;
        Ok(())
    }
}

/// POST /{id}/config + /{id}/injections 的请求语义映射（None = 不动；
/// chatModelId 的 Option<Option<..>> 区分"传了 null 清除"与"没传"）
#[derive(Debug, Clone, Default)]
pub struct ChatConfigChanges {
    pub chat_model_id: Option<Option<String>>,
    pub reasoning_level: Option<Value>,
    pub mcp_servers: Option<Vec<String>>,
    pub enable_web_search: Option<bool>,
    pub mode_injection_ids: Option<Vec<String>>,
    pub lorebook_ids: Option<Vec<String>>,
}

fn apply_changes_to_config(config: &mut Value, changes: &ChatConfigChanges) {
    if let Some(chat_model_id) = &changes.chat_model_id {
        config["chatModelId"] = json!(chat_model_id);
    }
    if let Some(reasoning_level) = &changes.reasoning_level {
        config["reasoningLevel"] = reasoning_level.clone();
    }
    if let Some(mcp_servers) = &changes.mcp_servers {
        config["mcpServers"] = json!(mcp_servers);
    }
    if let Some(enable_web_search) = &changes.enable_web_search {
        config["enableWebSearch"] = json!(enable_web_search);
    }
}

fn apply_changes_to_assistant(assistant: &mut Value, changes: &ChatConfigChanges) {
    if let Some(chat_model_id) = &changes.chat_model_id {
        assistant["chatModelId"] = json!(chat_model_id);
    }
    if let Some(reasoning_level) = &changes.reasoning_level {
        assistant["reasoningLevel"] = reasoning_level.clone();
    }
    if let Some(mcp_servers) = &changes.mcp_servers {
        assistant["mcpServers"] = json!(mcp_servers);
    }
    if let Some(enable_web_search) = &changes.enable_web_search {
        assistant["enableWebSearch"] = json!(enable_web_search);
    }
    if let Some(ids) = &changes.mode_injection_ids {
        assistant["modeInjectionIds"] = json!(ids);
    }
    if let Some(ids) = &changes.lorebook_ids {
        assistant["lorebookIds"] = json!(ids);
    }
}

fn model_has_search(model: &Value) -> bool {
    model
        .get("tools")
        .and_then(|t| t.as_array())
        .into_iter()
        .flatten()
        .any(|t| t.as_str() == Some("search"))
}

// ---------------------------------------------------------------------------
// 标题 / 建议（后台生成）
// ---------------------------------------------------------------------------

impl ChatService {
    pub async fn generate_title(&self, id: &str, force: bool) -> Result<(), ServiceError> {
        let session = self.with_loaded_session(id, true).await?;
        self.generate_title_inner(&session, force).await
    }

    /// `generateTitle`：只写标题这一列；incarnation 防"生成期间会话被删"
    async fn generate_title_inner(
        &self,
        session: &SessionRef,
        force: bool,
    ) -> Result<(), ServiceError> {
        let incarnation = session.incarnation();
        let conversation = session.state();
        if !force && !conversation.title.trim().is_empty() {
            return Ok(());
        }
        let settings = self.settings();
        // enableAutoTitle 默认开（Settings 的默认值）
        let auto_title = settings
            .get("enableAutoTitle")
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
        if !force && !auto_title {
            return Ok(());
        }
        match request::generate_title(&settings, self.provider.as_ref(), &conversation).await {
            Ok(title) => {
                let db = self.db.clone();
                session
                    .update_metadata(
                        move |c| {
                            let mut next = c.clone();
                            next.title = title.clone();
                            next
                        },
                        Box::new(move |updated| db.update_title(&updated.id, &updated.title)),
                        Some(incarnation),
                    )
                    .await
                    .map_err(ServiceError::from_anyhow)?;
            }
            Err(e) => {
                // 快模型没配好这类失败只进错误列表，不阻断会话
                self.add_error(
                    e.to_string(),
                    Some(strings::ERROR_TITLE_GENERATE_TITLE.to_string()),
                    Some(session.id.clone()),
                    Some("checkFastModelSettings".into()),
                );
            }
        }
        Ok(())
    }

    /// `generateSuggestion`：只写建议列；失败静默（对齐 Kotlin onFailure 只打日志）
    async fn generate_suggestion_inner(&self, session: &SessionRef) {
        let incarnation = session.incarnation();
        let settings = self.settings();
        let enabled = settings
            .get("enableSuggestion")
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
        if !enabled {
            return;
        }
        let _ = session.initialize().await;
        match request::generate_suggestions(&settings, self.provider.as_ref(), &session.state())
            .await
        {
            Ok(Some(suggestions)) => {
                let db = self.db.clone();
                let applied = session
                    .update_metadata(
                        move |c| {
                            let mut next = c.clone();
                            next.chat_suggestions = suggestions.clone();
                            next
                        },
                        Box::new(move |updated| {
                            db.update_conversation_config(&updated.id, &updated.to_row().config)
                        }),
                        Some(incarnation),
                    )
                    .await;
                if applied.is_err() {
                    tracing::warn!(
                        "persist suggestions failed for {}: maybe deleted",
                        session.id
                    );
                }
            }
            Ok(None) => {}
            Err(e) => tracing::warn!("generateSuggestions failed for {}: {e}", session.id),
        }
    }

    // ---- SSE 支撑 ----

    pub fn subscribe_state(&self, id: &str) -> Option<watch::Receiver<Arc<Conversation>>> {
        self.manager().get(id).map(|s| s.subscribe_state())
    }
    pub fn subscribe_generating(&self, id: &str) -> Option<watch::Receiver<bool>> {
        self.manager().get(id).map(|s| s.subscribe_generating())
    }
    pub fn generating_ids(&self) -> Vec<String> {
        self.manager().generating_ids()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::SettingsStore;
    use lw_ai::provider::types::{
        GenerationParams, OpenAiConfig, ProviderError, TextGenerationResult, UIMessageParts,
    };
    use lw_ai::ui::StreamChunk;
    use std::sync::atomic::AtomicUsize;

    #[test]
    fn retry_status_classifies_cause_text() {
        let base = RetryAttempt {
            cause: String::new(),
            retry: 1,
            max_retries: 3,
            delay: Duration::from_millis(100),
        };
        let attempt = RetryAttempt {
            cause: "transport error: dns resolve failed".into(),
            ..base
        };
        assert_eq!(
            retry_status(&attempt),
            "Unable to resolve server address. Retrying (1/3)…"
        );
        let attempt = RetryAttempt {
            cause: "timed out connecting".into(),
            ..attempt
        };
        assert_eq!(
            retry_status(&attempt),
            "Connection timed out. Retrying (1/3)…"
        );
        let attempt = RetryAttempt {
            cause: "connection refused".into(),
            ..attempt
        };
        assert_eq!(
            retry_status(&attempt),
            "Unable to connect to server. Retrying (1/3)…"
        );
        let attempt = RetryAttempt {
            cause: "boom".into(),
            ..attempt
        };
        assert_eq!(
            retry_status(&attempt),
            "Network connection lost. Retrying (1/3)…"
        );
    }

    #[test]
    fn reply_target_continues_last_assistant() {
        let mut c = Conversation::new("c1", "a1");
        c.upsert_message(
            "n1",
            UIMessage::builder(MessageRole::User)
                .part(UIMessagePart::text("hi"))
                .build(),
        );
        c.upsert_message(
            "n2",
            UIMessage::builder(MessageRole::Assistant)
                .part(UIMessagePart::text("yo"))
                .build(),
        );
        // 普通发送：历史全带上，最后一条助手 → 在 n2 续写
        let target = reply_target_of(&c, None).unwrap();
        assert_eq!(target.node_id, "n2");
        assert!(target.continued_message_id.is_some());
        // 重新生成助手消息：历史截到它之前，回复写回它自己的节点，不续写
        let target = reply_target_of(&c, Some("n2")).unwrap();
        assert_eq!(target.history.len(), 1);
        assert_eq!(target.node_id, "n2");
        assert!(target.continued_message_id.is_none());
        // 重新生成用户消息：历史在它之前
        let target = reply_target_of(&c, Some("n1")).unwrap();
        assert_eq!(target.history.len(), 0);
        assert_eq!(target.node_id, "n1");
        // 节点不存在 → None
        assert!(reply_target_of(&c, Some("nope")).is_none());
    }

    // ---- 端到端（假 provider）：发送 → 生成 → 落库 ----

    struct EchoProvider {
        calls: AtomicUsize,
    }

    impl EchoProvider {
        fn new_arc() -> Arc<Self> {
            Arc::new(Self {
                calls: AtomicUsize::new(0),
            })
        }
    }

    #[async_trait]
    impl AiProvider for EchoProvider {
        async fn stream_text(
            &self,
            _config: &OpenAiConfig,
            _messages: &[UIMessage],
            _params: &GenerationParams,
        ) -> Result<mpsc::UnboundedReceiver<Result<StreamChunk, ProviderError>>, ProviderError>
        {
            Err(ProviderError::http("stream not used in this test"))
        }

        async fn generate_text(
            &self,
            _config: &OpenAiConfig,
            messages: &[UIMessage],
            _params: &GenerationParams,
        ) -> Result<TextGenerationResult, ProviderError> {
            let n = self
                .calls
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            // 第 0 次：正式生成；第 1 次起：标题/建议这类后台请求
            let parts = if n == 0 {
                let last_user = messages
                    .iter()
                    .rev()
                    .find(|m| m.role == MessageRole::User)
                    .unwrap();
                let echo = format!("echo: {}", last_user.to_text());
                vec![UIMessagePart::text(echo)]
            } else {
                vec![UIMessagePart::text("Title")]
            };
            Ok(TextGenerationResult {
                id: "gen-1".into(),
                model: "gpt-4o".into(),
                message: UIMessageParts {
                    role: MessageRole::Assistant,
                    parts,
                    annotations: vec![],
                },
                finish_reason: "stop".into(),
                usage: None,
            })
        }
    }

    fn test_settings() -> Value {
        json!({
            "assistantId": "a1",
            "chatModelId": "m1",
            "fastModelId": "m1",
            "enableAutoTitle": false,
            "enableSuggestion": false,
            "networkSetting": { "enableAutoRetry": false },
            "providers": [{
                "type": "openai",
                "id": "p1",
                "apiKey": "sk-test",
                "baseUrl": "https://api.example.com/v1",
                "chatCompletionsPath": "/chat/completions",
                "customHeaders": [],
                "models": [{ "id": "m1", "modelId": "gpt-4o", "displayName": "GPT-4o" }]
            }],
            "assistants": [{
                "id": "a1", "name": "A", "systemPrompt": "",
                "chatModelId": "m1", "temperature": null, "topP": null, "maxTokens": null,
                "contextMessageLimit": 32, "streamOutput": false, "reasoningLevel": "off",
                "customHeaders": [], "customBodies": [],
                "allowConversationSystemPrompt": false,
                "enableWebSearch": false, "mcpServers": [], "workspaceId": null,
                "enabledSkills": [], "modeInjectionIds": [], "lorebookIds": []
            }]
        })
    }

    async fn send_and_wait(service: &ChatServiceRef, id: &str) -> Conversation {
        let session = service
            .manager()
            .get(id)
            .expect("session exists after send");
        // 等生成结束（slot 清空）再等落库收口
        let mut rx = session.subscribe_generating();
        for _ in 0..50 {
            if !session.is_generating() {
                break;
            }
            let _ = tokio::time::timeout(Duration::from_millis(100), rx.changed()).await;
        }
        assert!(!session.is_generating(), "generation must finish");
        tokio::time::sleep(Duration::from_millis(100)).await;
        (*session.state()).clone()
    }

    #[tokio::test]
    async fn send_message_generates_and_persists() {
        let db = Arc::new(Db::in_memory().unwrap());
        let settings_store = SettingsStore::from_value_for_test(test_settings());
        let service = ChatService::new(db.clone(), settings_store, EchoProvider::new_arc());
        let id = "conv-e2e";
        service.send_message(id, vec![UIMessagePart::text("hello")], true);
        let conversation = send_and_wait(&service, id).await;

        // 用户 + 助手两个节点
        assert_eq!(conversation.message_nodes.len(), 2);
        assert_eq!(conversation.current_messages()[1].to_text(), "echo: hello");
        assert_eq!(
            conversation.current_messages()[1].role,
            MessageRole::Assistant
        );
        // 已落库：库里形状与内存一致
        let row = db.get_conversation(id).unwrap().expect("must be persisted");
        assert_eq!(row.base.title, "");
        let nodes = db.load_nodes(id).unwrap();
        assert_eq!(nodes.len(), 2);
        // 错误列表为空
        assert!(service.errors_snapshot().is_empty());
        assert!(!service.is_generating(id));
    }

    #[tokio::test]
    async fn failed_generation_pauses_inbox_and_reports_error() {
        struct FailProvider;
        #[async_trait]
        impl AiProvider for FailProvider {
            async fn stream_text(
                &self,
                _c: &OpenAiConfig,
                _m: &[UIMessage],
                _p: &GenerationParams,
            ) -> Result<mpsc::UnboundedReceiver<Result<StreamChunk, ProviderError>>, ProviderError>
            {
                Err(ProviderError::http("upstream 400 bad request"))
            }
            async fn generate_text(
                &self,
                _c: &OpenAiConfig,
                _m: &[UIMessage],
                _p: &GenerationParams,
            ) -> Result<TextGenerationResult, ProviderError> {
                Err(ProviderError::http("upstream 400 bad request"))
            }
        }
        let db = Arc::new(Db::in_memory().unwrap());
        let settings_store = SettingsStore::from_value_for_test(test_settings());
        let service = ChatService::new(db.clone(), settings_store, Arc::new(FailProvider));
        let id = "conv-fail";
        service.send_message(id, vec![UIMessagePart::text("hello")], true);
        let session = service.manager().get(id).unwrap();
        let mut rx = session.subscribe_generating();
        for _ in 0..50 {
            if !session.is_generating() {
                break;
            }
            let _ = tokio::time::timeout(Duration::from_millis(100), rx.changed()).await;
        }
        assert!(!session.is_generating());
        // 用户消息已入库，助手消息没有
        let conversation = (*session.state()).clone();
        assert_eq!(conversation.message_nodes.len(), 1);
        // 队列被暂停 + 错误可见
        assert!(session.inbox.is_paused());
        let errors = service.errors_snapshot();
        assert_eq!(errors.len(), 1);
        assert_eq!(
            errors[0].title.as_deref(),
            Some(strings::ERROR_TITLE_GENERATION)
        );
        assert!(errors[0].message.contains("upstream 400"));
    }

    #[tokio::test]
    async fn stop_generation_cancels_without_error() {
        struct HangingProvider;
        #[async_trait]
        impl AiProvider for HangingProvider {
            async fn stream_text(
                &self,
                _c: &OpenAiConfig,
                _m: &[UIMessage],
                _p: &GenerationParams,
            ) -> Result<mpsc::UnboundedReceiver<Result<StreamChunk, ProviderError>>, ProviderError>
            {
                let (tx, rx) = mpsc::unbounded_channel();
                // 先吐一段内容；sender 扣在一个永不返回的后台任务手里（rx 必须立刻交出去，
                // 否则 run_agent 连 receiver 都拿不到）：靠取消旗 + abort 退出
                let _ = tx.send(Ok(StreamChunk::TextStart {
                    id: "t1".into(),
                    metadata: None,
                }));
                let _ = tx.send(Ok(StreamChunk::TextDelta {
                    id: "t1".into(),
                    text: "partial".into(),
                    metadata: None,
                }));
                let _ = tx.send(Ok(StreamChunk::TextEnd { id: "t1".into() }));
                tokio::spawn(async move {
                    let _tx = tx;
                    std::future::pending::<()>().await;
                });
                Ok(rx)
            }
            async fn generate_text(
                &self,
                _c: &OpenAiConfig,
                _m: &[UIMessage],
                _p: &GenerationParams,
            ) -> Result<TextGenerationResult, ProviderError> {
                Err(ProviderError::http("not used"))
            }
        }
        let db = Arc::new(Db::in_memory().unwrap());
        // 流式：HangingProvider 只在 stream_text 里挂，必须走流路
        let mut settings = test_settings();
        settings["assistants"][0]["streamOutput"] = json!(true);
        let settings_store = SettingsStore::from_value_for_test(settings);
        let service = ChatService::new(db.clone(), settings_store, Arc::new(HangingProvider));
        let id = "conv-stop";
        service.send_message(id, vec![UIMessagePart::text("hello")], true);
        // 等部分内容真正落进会话（is_generating 在任务体跑之前就置位，不能作为就绪信号）
        let mut partial_seen = false;
        for _ in 0..100 {
            if service.manager().get(id).is_some_and(|s| {
                s.state()
                    .current_messages()
                    .iter()
                    .any(|m| m.to_text().contains("partial"))
            }) {
                partial_seen = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(partial_seen, "partial 内容必须先产出，才有东西可停");
        assert!(service.is_generating(id));
        service.stop_generation(id).await.unwrap();
        assert!(!service.is_generating(id), "stop 后槽必须清空");
        assert!(service.errors_snapshot().is_empty(), "取消不算失败");
        // 已产出的部分内容要保住并落库
        let conversation = service.get_conversation(id).await.unwrap().unwrap();
        assert_eq!(conversation.message_nodes.len(), 2);
        assert_eq!(conversation.current_messages()[1].to_text(), "partial");
        // 停止会暂停队列
        let session = service.manager().get(id).unwrap();
        assert!(session.inbox.is_paused());
    }
}
