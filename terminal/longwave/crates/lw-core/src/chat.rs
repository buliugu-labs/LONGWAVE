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
    // 压缩（M5-3）：文案对齐 Android values/strings.xml 英文资源
    pub const ERROR_TITLE_COMPRESS_CONVERSATION: &str = "Conversation compression failed";
    pub const ERROR_TITLE_AUTO_COMPRESS: &str = "Auto-compression failed";
    pub const CHAT_PAGE_COMPRESSING: &str = "Compressing...";
    pub const CHAT_PAGE_COMPRESS_BLOCKED: &str =
        "Stop the generation before compressing the context";
    pub const CHAT_PAGE_COMPRESS_NOTHING: &str =
        "No new messages to compress since the last summary";
    pub const CHAT_PAGE_COMPRESS_NOT_ENOUGH: &str =
        "Not enough messages to compress. Reduce the number of messages to keep.";
    pub const CHAT_PAGE_COMPRESS_HANDLE_PENDING: &str =
        "Handle the pending tool calls before compressing";
    pub const CHAT_PAGE_COMPRESS_CHANGED: &str =
        "The conversation changed during compression. Please try again.";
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
    /// 记忆库（M5-4）：从 db 派生，不扩签名
    memory: crate::memory::MemoryRepository,
    /// MCP 运行时（M5-5）：lw-server 启动时 attach，测试环境可以永远为空
    mcp: std::sync::OnceLock<Arc<crate::mcp::McpManager>>,
    /// #29：电台代理实例（lw-server 启动时 attach；直连模式/测试环境无）。
    /// 只用于取消脱管 job——cancel 是 StationProxyProvider 的具体方法，
    /// AiProvider trait 对象表达不了
    station: std::sync::OnceLock<Arc<lw_ai::provider::station::StationProxyProvider>>,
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
            memory: crate::memory::MemoryRepository::new((*db).clone()),
            mcp: Default::default(),
            station: Default::default(),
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
                // 先压缩再处理收件箱：压缩任务结束时会再回到这里（memory 整理不建模，M5-4 补）
                if this.launch_auto_compress_if_needed(session) {
                    return;
                }
                this.dispatch_inbox(session);
            }),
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

    /// 装配 MCP 运行时（lw-server main 调用；重复调用只认第一个）
    pub fn attach_mcp(&self, manager: Arc<crate::mcp::McpManager>) {
        let _ = self.mcp.set(manager);
    }

    /// 装配电台代理实例（#29 cancel 用；lw-server main 调用；重复调用只认第一个）
    pub fn attach_station(&self, station: Arc<lw_ai::provider::station::StationProxyProvider>) {
        let _ = self.station.set(station);
    }

    /// #29：会话里最后一条未 finished 助手消息的 jobId（当前正在生成的，或
    /// 最近的中断残尾）。仅在带 jobId 时取——直连模式中断的消息没有电台 job。
    /// 限定当前分支路径（current_messages）：生成中/残尾消息必在选中分支，
    /// 旧分支不参与 stop/regenerate 的取消语义（大肥鱼复核建议）
    fn pending_job_id(&self, id: &str) -> Option<String> {
        let session = self.manager().get(id)?;
        let state = session.state();
        let msgs = state.current_messages(); // owned Vec：先绑定再借用（E0716）
        let msg = msgs
            .iter()
            .rev()
            .find(|m| m.role == MessageRole::Assistant && m.finished_at.is_none())?;
        msg.metadata
            .as_ref()
            .and_then(|md| md.get("jobId"))
            .and_then(Value::as_str)
            .map(String::from)
    }

    /// #29：尽力取消电台脱管 job（detached 任务不阻塞调用方；404 = job 已不在
    /// 视同成功，见 StationProxyProvider::cancel_job；未 attach station
    /// （直连模式/测试）= 静默 no-op）
    fn spawn_station_cancel(&self, job_id: String) {
        let Some(station) = self.station.get() else {
            return;
        };
        let station = station.clone();
        tokio::spawn(async move {
            if let Err(e) = station.cancel_job(&job_id).await {
                tracing::warn!("#29 cancel_job({job_id}) failed: {e}");
            }
        });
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
    /// 中途压缩的 shouldPause 判定输入（Kotlin 的 pauseAfterTools 闭包捕获）
    pause_enabled: bool,
    fresh_reply: bool,
    compression_useless: Arc<std::sync::atomic::AtomicBool>,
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
        let mut step = request::build_step(&self.turn, &settings, &messages)
            .map_err(|e| AgentError::Internal(e.to_string()))?;
        // #29：电台契约 messageId = 本轮助手消息——agent 先现造/pop 尾部 assistant
        // 再调 prepare_step（step_messages 末位恒为 assistant），此处直接取；
        // 非电台 provider 忽略该字段（仅 station chat_body 消费）
        if let Some(last) = messages.last() {
            if last.role == MessageRole::Assistant {
                step.params.message_id = Some(last.id.clone());
            }
        }
        Ok(lw_ai::agent::StepRequest {
            messages: step.messages,
            params: step.params,
        })
    }

    async fn pending_parts(&self) -> Vec<UIMessagePart> {
        self.session.inbox.take_notices()
    }

    /// `pauseAfterTools`：一批工具执行完、再次请求模型前判断要不要停下来中途压缩
    async fn should_pause(&self, message: &UIMessage) -> bool {
        if !self.pause_enabled
            || self
                .compression_useless
                .load(std::sync::atomic::Ordering::Relaxed)
        {
            return false;
        }
        // 同一条回复只试一次，压缩失败后接着它写时不再重试
        if self.session.auto_compressed_reply_id().as_deref() == Some(message.id.as_str()) {
            return false;
        }
        if !request::reaches_auto_compress_threshold(
            &self.settings_store.snapshot(),
            self.turn.context_length,
            message.context_tokens(),
        ) {
            return false;
        }
        // 摘要加系统提示词本身就超阈值时再压也没用：新回复第一步就达标 → 放弃
        if self.fresh_reply && message.step_count.unwrap_or(0) <= 1 {
            self.compression_useless
                .store(true, std::sync::atomic::Ordering::Relaxed);
            return false;
        }
        true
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

        let mut turn = match request::create_turn(&settings, &conversation) {
            Ok(turn) => turn,
            Err(e) => return self.fail_turn(session, e.to_string()),
        };
        // 记忆（M5-4）：开记忆的助手注入记忆片段 + 6 个读写工具（工具 systemPrompt 为空，
        // Kotlin 逐工具 appendLine() 仍占一个换行位）
        let mut agent_tools: Vec<Arc<dyn lw_ai::agent::tool::AgentTool>> =
            if turn.assistant.enable_memory {
                let memory_id = turn.assistant.memory_id();
                let files = self.memory.get_files(&memory_id).unwrap_or_default();
                turn.memory_prompt = Some(crate::memory::build_memory_prompt(&files));
                crate::memory::build_memory_tools(self.memory.clone(), memory_id)
            } else {
                Vec::new()
            };
        // 联网搜索（M6-c）：助手开 webSearch 且模型无原生 search → 注入 search_web(+scrape_web)
        if turn.external_web_search {
            agent_tools.extend(crate::search::build_search_tools(self.settings_store.clone()));
        }
        // MCP（M5-5）：助手绑定的 server 的启用工具进循环；
        // serverName 非法（非空且非全字母数字）直接打断这一轮（Kotlin 同款异常路径）
        if let Some(manager) = self.mcp.get() {
            let resolved = manager.available_tools(&turn.assistant.mcp_servers);
            let invalid = crate::mcp::invalid_server_names(&resolved);
            if !invalid.is_empty() {
                return self.fail_turn(
                    session,
                    format!(
                        "Invalid MCP server name (only alphanumeric characters allowed): {}",
                        invalid.join(", ")
                    ),
                );
            }
            for t in &resolved {
                agent_tools.push(crate::mcp::McpAgentTool::new(manager.clone(), t));
            }
        }
        // #4 去静默丢弃：注入了工具但模型无 Tool 能力时，下游请求闸门（终端直连
        // openai/request.rs、电台转发 vendor 同名闸门）会静默剥掉 tools，模型凭
        // 记忆作答、用户一头雾水（2026-12-17 搜索事故）。宁可直接失败这一轮并给
        // 可操作指引（MCP 非法服务器名同款路径），不再装死。
        // #30 v2：abilities 空 = 「未配置」（fetch 路径模型的默认形态，如 Strata），
        // 不是「明确不支持」——该组合不前置报错，工具照发由上游裁决（真不支持的模型
        // 上游会自己报错，比这里误报诚实）；仅 abilities 非空且缺 Tool 才前置报错，
        // 保 #4 语义。
        if !agent_tools.is_empty()
            && !turn.model.abilities.is_empty()
            && !turn.model.has_ability(lw_ai::provider::types::ModelAbility::Tool)
        {
            let names: Vec<&str> = agent_tools.iter().map(|t| t.name()).collect();
            return self.fail_turn(
                session,
                format!(
                    "Model '{}' does not support tool calls (missing Tool ability); dropped tools: {}. Enable tool calling for this model in its provider settings, or select a tool-capable model.",
                    model_label_for_message(&turn.model),
                    names.join(", ")
                ),
            );
        }
        if !agent_tools.is_empty() && turn.model.abilities.is_empty() {
            tracing::warn!(
                model = %turn.model.model_id,
                "tools injected but model abilities unset — passing tools through, upstream decides"
            );
        }
        turn.tool_prompts = vec![String::new(); agent_tools.len()];

        // 中途压缩把检查点插在回复之后；重新生成较早的消息时后面还有别的节点，不压缩
        let can_compress = regenerate_node_id.is_none()
            || conversation
                .message_nodes
                .last()
                .is_some_and(|n| Some(&n.id) == regenerate_node_id.as_ref());
        // 上一段是压缩后新开的；摘要加系统提示词本身就超过阈值时再压也没用，这一轮不再压缩
        let mut after_compression = false;
        let compression_useless = Arc::new(std::sync::atomic::AtomicBool::new(false));

        // Paused（中途压缩暂停）后重开 target 再跑；循环结构与 Kotlin 对齐
        let result: Result<AgentFinishReason, String> = loop {
            let fresh_reply = after_compression;
            let (events_tx, mut events_rx) = mpsc::unbounded_channel::<AgentEvent>();
            let agent_request = AgentRequest {
                provider: self.provider.clone(),
                config: turn.openai.clone(),
                messages: target.history.clone(),
                tools: agent_tools.clone(),
                stream: turn.stream_output,
                max_steps: 256,
                retry: request::retry_policy(&self.settings()),
            };
            let hooks = Arc::new(TurnHooks {
                turn: turn.clone(),
                settings_store: self.settings_store.clone(),
                session: session.clone(),
                job: job.clone(),
                pause_enabled: can_compress
                    && !compression_useless.load(std::sync::atomic::Ordering::Relaxed),
                fresh_reply,
                compression_useless: compression_useless.clone(),
            });
            // run_agent 独立任务跑（对应 Kotlin 的 deferred）：inline future 在
            // 下面 recv 循环里没有 poll 点，事件永远发不出来 → 死锁
            let run_task = tokio::spawn(lw_ai::agent::run_agent(agent_request, hooks, events_tx));
            let mut finished: Option<AgentFinishReason> = None;
            // #29：流式落盘检查点——jobId metadata 必须先落盘（杀进程后 resume
            // 靠它找候选）；断点残尾按周期落盘（job 已死时不丢 UI 已显示的半截）。
            // 仅电台模式（jobId 到达后）生效，直连模式零行为变化。flush 失败只
            // warn 不打断生成。
            let mut resume_flush_job: Option<String> = None;
            let mut flush_tick = tokio::time::interval(Duration::from_millis(750));
            flush_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

            loop {
                // 取消即时唤醒（select 双支），chunk 间隙不再等 tick；
                // provider 挂死、tx 不关时靠取消旗 + abort run 任务收口
                if job.is_cancelled() {
                    run_task.abort();
                    break;
                }
                tokio::select! {
                    _ = job.as_ref().await_cancelled() => continue,
                    _ = flush_tick.tick(), if resume_flush_job.is_some() => {
                        if let Err(e) = session.flush().await {
                            tracing::warn!("#29 流式检查点 flush 失败: {e}");
                        }
                    }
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
                                // #29：jobId 变化（首次 meta / 多步换 job）立即落盘，
                                // 保证 assistant {jobId, partsFrom} 杀进程不丢
                                let job_id = message
                                    .metadata
                                    .as_ref()
                                    .and_then(|md| md.get("jobId"))
                                    .and_then(Value::as_str)
                                    .map(String::from);
                                if job_id.is_some() && job_id != resume_flush_job {
                                    resume_flush_job = job_id;
                                    if let Err(e) = session.flush().await {
                                        tracing::warn!("#29 jobId 落盘 flush 失败: {e}");
                                    }
                                }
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
                    // 工具跑完、要再请求模型前停下：中途压缩把到它为止的历史压成检查点。
                    // 压缩成功检查点在末尾新开回复；失败接着刚才那条回复写（replyTargetOf 语义相同）
                    after_compression = self.compress_mid_turn(session, job).await;
                    if job.is_cancelled() {
                        break Err("cancelled".into());
                    }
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
// 上下文压缩（M5-3）：ChatService.compressConversation / launchAutoCompressIfNeeded /
// launchCompressionJob / insertCompressionCheckpoint / compressMidTurn
// ---------------------------------------------------------------------------

impl ChatService {
    /// `compressConversation`：手动压缩入口（对应 Android 压缩对话框）。
    /// desktop 的 web-ui 没有这个入口，所以不挂 HTTP；返回 Err 只表示没能开始（比如正在生成），
    /// 压缩任务本身的结果走 add_error 报告。
    pub async fn compress_conversation(
        self: &Arc<Self>,
        id: &str,
        additional_prompt: String,
        keep_recent_messages: usize,
    ) -> Result<(), ServiceError> {
        let session = self.with_loaded_session(id, false).await?;
        // Kotlin 的 synchronized(session)：与 dispatch_inbox 共用 dispatch_lock
        let _g = self.dispatch_lock.lock().unwrap();
        // 生成中的回复还没写完，压缩不到它，检查点也不能插到它前面
        if session.is_generating() {
            return Err(ServiceError::bad_request(
                strings::CHAT_PAGE_COMPRESS_BLOCKED,
            ));
        }
        let this = self.clone();
        let cid = session.id.clone();
        self.launch_compression_job(
            &session,
            &additional_prompt,
            keep_recent_messages,
            true,
            false,
            move |msg| {
                this.add_error(
                    msg,
                    Some(strings::ERROR_TITLE_COMPRESS_CONVERSATION.to_string()),
                    Some(cid),
                    None,
                );
            },
        );
        Ok(())
    }

    /// `launchAutoCompressIfNeeded`：回复结束后占用达到设置比例时开自动压缩，返回是否开了任务。
    /// 上一轮失败或被停止时队列是暂停的，这时不压缩，等用户恢复队列、下一轮结束后再看。
    fn launch_auto_compress_if_needed(self: &Arc<Self>, session: &SessionRef) -> bool {
        let settings = self.settings();
        let enable_auto = settings
            .get("enableAutoCompress")
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
        if !enable_auto || !session.is_initialized() {
            return false;
        }
        if !session.can_start_next_turn() || session.inbox.is_paused() {
            return false;
        }
        let conversation = session.state();
        let Some(reply) = conversation
            .current_messages()
            .into_iter()
            .rev()
            .find(|m| m.role == MessageRole::Assistant)
        else {
            return false;
        };
        if session.auto_compressed_reply_id().as_deref() == Some(reply.id.as_str()) {
            return false;
        }
        let Some(resolved) = request::get_chat_model(&settings, &conversation) else {
            return false;
        };
        // 已经压缩过的话检查点在回复之后，lastContextTokens 取到的是 None
        let context_length = resolved
            .model
            .get("contextLength")
            .and_then(|v| v.as_i64())
            .unwrap_or(1_000_000)
            .min(i32::MAX as i64) as i32;
        if !request::reaches_auto_compress_threshold(
            &settings,
            context_length,
            conversation.last_context_tokens(),
        ) {
            return false;
        }
        session.set_auto_compressed_reply_id(Some(reply.id));
        let this = self.clone();
        let cid = session.id.clone();
        self.launch_compression_job(session, "", 0, false, false, move |msg| {
            tracing::warn!("Auto compression failed: {msg}");
            // 这一轮的回复已经完成，压缩失败不暂停队列；取消时不上报
            this.add_error(
                msg,
                Some(strings::ERROR_TITLE_AUTO_COMPRESS.to_string()),
                Some(cid),
                None,
            );
        });
        true
    }

    /// `launchCompressionJob`：开一个压缩任务占住任务槽（调用方须持锁并确认槽是空的）。
    /// 和生成共用任务槽：期间界面显示压缩中，新消息照常排队、压缩完再发，停止生成能取消它。
    /// 失败只交给 on_failure、任务本身正常结束，免得被当成生成失败暂停收件箱；取消不上报。
    fn launch_compression_job(
        self: &Arc<Self>,
        session: &SessionRef,
        additional_prompt: &str,
        keep_recent_messages: usize,
        clear_suggestions: bool,
        mid_turn: bool,
        on_failure: impl FnOnce(String) + Send + 'static,
    ) {
        let job = session.allocate_job();
        // Kotlin setJob(job, cancelPrevious=true)：调用方已确认槽空，这里占位
        session.set_job(&job, true);
        let this = self.clone();
        let (session2, job2) = (session.clone(), job.clone());
        let additional_prompt = additional_prompt.to_string();
        let body = async move {
            session2.set_processing_status(Some(strings::CHAT_PAGE_COMPRESSING.to_string()));
            let outcome = this
                .insert_compression_checkpoint(
                    &session2,
                    &job2,
                    &additional_prompt,
                    keep_recent_messages,
                    clear_suggestions,
                    mid_turn,
                )
                .await;
            session2.set_processing_status(None);
            match outcome {
                Ok(()) => {}
                // 被取消的不算失败（Kotlin：invokeOnCompletion 报 CancellationException，addError 忽略）
                Err(m) if m == "cancelled" => {}
                Err(m) => on_failure(m),
            }
        };
        self.spawn_job(session, &job, None, body);
    }

    /// `insertCompressionCheckpoint`：把上一个检查点之后、最近 keep_recent_messages 条之前的
    /// 消息压缩成摘要检查点。只在占着任务槽的任务里调用。
    async fn insert_compression_checkpoint(
        &self,
        session: &SessionRef,
        job: &Arc<Job>,
        additional_prompt: &str,
        keep_recent_messages: usize,
        clear_suggestions: bool,
        mid_turn: bool,
    ) -> Result<(), String> {
        let settings = self.settings();
        let conversation = session.state();
        let nodes = &conversation.message_nodes;
        let cp_end = nodes
            .iter()
            .rposition(|n| n.current_message().is_context_checkpoint)
            .map_or(-1i64, |i| i as i64);
        // 压缩范围是 (cpEnd, endIndex)，之后的节点原样保留
        let end_index = nodes.len().saturating_sub(keep_recent_messages);
        if end_index as i64 <= cp_end + 1 {
            return Err(if keep_recent_messages > 0 {
                strings::CHAT_PAGE_COMPRESS_NOT_ENOUGH.to_string()
            } else {
                strings::CHAT_PAGE_COMPRESS_NOTHING.to_string()
            });
        }
        // 未完成的工具调用没有结果，请求会被服务端拒绝；保留区里的不用检查
        if nodes[(cp_end + 1) as usize..end_index].iter().any(|n| {
            let message = n.current_message();
            message
                .get_tools()
                .into_iter()
                .any(|t| t.is_pending() || t.can_resume_execution())
        }) {
            return Err(strings::CHAT_PAGE_COMPRESS_HANDLE_PENDING.to_string());
        }
        if job.is_cancelled() {
            return Err("cancelled".into());
        }
        // 必须和对话用同一个模型、同一套请求组装（含记忆片段与逐工具空 prompt 的换行位），
        // 才能命中提示词缓存
        let mut turn = request::create_turn(&settings, &conversation).map_err(|e| e.to_string())?;
        let mut tool_count = 0usize;
        if turn.assistant.enable_memory {
            let files = self
                .memory
                .get_files(&turn.assistant.memory_id())
                .unwrap_or_default();
            turn.memory_prompt = Some(crate::memory::build_memory_prompt(&files));
            tool_count += crate::memory::MEMORY_TOOL_COUNT;
        }
        if let Some(manager) = self.mcp.get() {
            // 只数数不建对象：名字校验在 run_turn 做过，这里失败已轮不到压缩
            tool_count += manager.available_tools(&turn.assistant.mcp_servers).len();
        }
        turn.tool_prompts = vec![String::new(); tool_count];
        let messages: Vec<UIMessage> = nodes[..end_index]
            .iter()
            .map(|n| n.current_message().clone())
            .collect();
        let prompt = request::build_compress_prompt(
            additional_prompt,
            &request::placeholder_env().locale,
            mid_turn,
        );
        let summary = request::generate_compression_summary(
            &turn,
            &settings,
            self.provider.as_ref(),
            job,
            &messages,
            &prompt,
        )
        .await
        .map_err(|e| e.to_string())?;
        // 原消息原样保留，摘要插在压缩范围的最后一条消息之后；摘要生成期间对话可能已变化，
        // 因此按节点定位插入到最新状态
        let anchor = nodes[end_index - 1].id.clone();
        let inserted = session.try_update(|latest| {
            let mut updated = latest.insert_context_checkpoint(&anchor, summary.clone())?;
            if clear_suggestions {
                updated.chat_suggestions = Vec::new();
            }
            Some(updated)
        });
        if inserted.is_none() {
            return Err(strings::CHAT_PAGE_COMPRESS_CHANGED.to_string());
        }
        session.flush().await.map_err(|e| e.to_string())?;
        Ok(())
    }

    /// `compressMidTurn`：一轮回复的中途压缩上下文。这时回复里的工具都已执行完，
    /// 把到它为止的全部消息压成检查点；在生成任务里直接做，停止生成同样能取消。
    /// 返回是否成功；失败时报错误，这一轮照常接着刚才的回复写。
    async fn compress_mid_turn(&self, session: &SessionRef, job: &Arc<Job>) -> bool {
        let reply = session
            .state()
            .current_messages()
            .into_iter()
            .rev()
            .find(|m| m.role == MessageRole::Assistant);
        // 同一条回复只试一次：失败后 shouldPause 不会再要求暂停
        session.set_auto_compressed_reply_id(reply.map(|r| r.id));
        // 压缩前把已经生成的内容存下来
        if let Err(e) = session.finish_generation().await {
            tracing::error!("finishGeneration failed before mid-turn compression: {e}");
        }
        session.set_processing_status(Some(strings::CHAT_PAGE_COMPRESSING.to_string()));
        let outcome = self
            .insert_compression_checkpoint(session, job, "", 0, false, true)
            .await;
        session.set_processing_status(None);
        match outcome {
            Ok(()) => true,
            Err(m) if m == "cancelled" => false, // 外层循环看到旗自会收口
            Err(m) => {
                tracing::warn!("Mid-turn compression failed: {m}");
                self.add_error(
                    m,
                    Some(strings::ERROR_TITLE_AUTO_COMPRESS.to_string()),
                    Some(session.id.clone()),
                    None,
                );
                false
            }
        }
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
        // #29：重生成前若有未 finished 的生成（正在生成或中断残尾），先取消其
        // 电台 job（旧任务本地 job 由 set_job cancelPrevious 收；电台侧要显式
        // cancel 才停上游）
        if let Some(job_id) = self.pending_job_id(id) {
            self.spawn_station_cancel(job_id);
        }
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
        // #29：电台脱管 job——本地断连 ≠ 上游停，cancel 防电台继续跑上游烧
        // token（尽力而为；必须在 finish 收口 finished_at 之前取）
        if let Some(job_id) = self.pending_job_id(id) {
            self.spawn_station_cancel(job_id);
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
            Ok(Some(title)) => {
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
            // 快速模型未配置/孤儿引用：静默跳过标题（不进错误列表、不打扰用户）
            Ok(None) => {}
            Err(e) => {
                // provider 配置真坏这类失败只进错误列表，不阻断会话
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

/// #30：报错消息里的模型名。displayName 可能是空串（数据形态允许：新增模型
/// 默认 displayName 空，UI 侧有 getModelDisplayName(displayName, modelId) 回退
/// 惯例），旧版消息直接取 display_name，空串时用户看到 `Model ''` 不知指哪个
/// 模型（工单 #30，2026-12-19）。按 model_id → id 回退；全空（不可解析引用）
/// 用占位文案，避免空引号。
fn model_label_for_message(model: &lw_ai::provider::types::ModelInfo) -> String {
    if !model.display_name.is_empty() {
        model.display_name.clone()
    } else if !model.model_id.is_empty() {
        model.model_id.clone()
    } else if !model.id.is_empty() {
        model.id.clone()
    } else {
        "(unresolved model reference)".to_string()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn model_label_fallback_chain() {
        use lw_ai::provider::types::ModelInfo;
        let mut m = ModelInfo::default();
        assert_eq!(model_label_for_message(&m), "(unresolved model reference)");
        m.id = "uuid-1".into();
        assert_eq!(model_label_for_message(&m), "uuid-1");
        m.model_id = "qwen-x".into();
        assert_eq!(model_label_for_message(&m), "qwen-x");
        m.display_name = "Qwen X".into();
        assert_eq!(model_label_for_message(&m), "Qwen X");
    }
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
    async fn pending_job_id_finds_last_unfinished_assistant_with_job() {
        let db = Arc::new(Db::in_memory().unwrap());
        // 种子会话：user + 已 finished 助手（无 job）+ 未 finished 助手（带 jobId）
        let mut conv = Conversation::new("conv-j", "a1");
        conv.upsert_message("n1", UIMessage::user("hi"));
        let mut done = UIMessage::builder(MessageRole::Assistant)
            .part(UIMessagePart::text("done"))
            .build();
        done.finished_at = Some("2026-12-19T10:00:00".into());
        conv.upsert_message("n2", done);
        let mut pend = UIMessage::builder(MessageRole::Assistant)
            .part(UIMessagePart::text("half"))
            .build();
        pend.metadata = Some(json!({"jobId": "lwjob_x", "partsFrom": 0}));
        conv.upsert_message("n3", pend);
        db.save_conversation(&conv.to_row(), &conv.to_node_rows())
            .unwrap();
        // 对照会话：未 finished 但无 jobId（直连模式中断残尾）→ 不取
        // （节点 id 全局唯一，换前缀防撞）
        let mut conv2 = Conversation::new("conv-j2", "a1");
        conv2.upsert_message("j2-n1", UIMessage::user("hi"));
        conv2.upsert_message(
            "j2-n2",
            UIMessage::builder(MessageRole::Assistant)
                .part(UIMessagePart::text("half"))
                .build(),
        );
        db.save_conversation(&conv2.to_row(), &conv2.to_node_rows())
            .unwrap();

        let service = ChatService::new(
            db,
            SettingsStore::from_value_for_test(test_settings()),
            EchoProvider::new_arc(),
        );
        let session = service.manager().get_or_create("conv-j");
        session.initialize().await.unwrap();
        assert_eq!(
            service.pending_job_id("conv-j").as_deref(),
            Some("lwjob_x")
        );
        let session2 = service.manager().get_or_create("conv-j2");
        session2.initialize().await.unwrap();
        assert!(service.pending_job_id("conv-j2").is_none());
        assert!(service.pending_job_id("nope").is_none());
        // 未 attach station（直连/测试形态）→ cancel 静默 no-op 不 panic
        service.spawn_station_cancel("lwjob_x".into());
    }

    #[tokio::test]
    async fn mid_generation_job_metadata_persisted_before_finish() {
        // #29 ①（大肥鱼复核阻塞项）：模拟杀进程——流式已出 meta + 半截文本、
        // finish_generation 未跑；盘上应已有 assistant {jobId, partsFrom} +
        // 断点残尾（jobId 变立即落盘 + 750ms 周期检查点），resume 靠它找候选
        struct MetaHangingProvider;
        #[async_trait]
        impl AiProvider for MetaHangingProvider {
            async fn stream_text(
                &self,
                _c: &OpenAiConfig,
                _m: &[UIMessage],
                _p: &GenerationParams,
            ) -> Result<mpsc::UnboundedReceiver<Result<StreamChunk, ProviderError>>, ProviderError>
            {
                let (tx, rx) = mpsc::unbounded_channel();
                let _ = tx.send(Ok(StreamChunk::Meta {
                    job_id: "lwjob_p".into(),
                }));
                let _ = tx.send(Ok(StreamChunk::TextStart {
                    id: "t1".into(),
                    metadata: None,
                }));
                let _ = tx.send(Ok(StreamChunk::TextDelta {
                    id: "t1".into(),
                    text: "half".into(),
                    metadata: None,
                }));
                let _ = tx.send(Ok(StreamChunk::TextEnd { id: "t1".into() }));
                // 挂住：模拟「进程将死」——无 Finish、流不关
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
        let mut settings = test_settings();
        settings["assistants"][0]["streamOutput"] = json!(true);
        let service = ChatService::new(
            db.clone(),
            SettingsStore::from_value_for_test(settings),
            Arc::new(MetaHangingProvider),
        );
        let id = "conv-persist";
        service.send_message(id, vec![UIMessagePart::text("hello")], true);

        // 轮询库（至多 5s）：jobId flush 应立即落盘，残尾靠周期检查点写入
        let mut found = None;
        for _ in 0..50 {
            tokio::time::sleep(Duration::from_millis(100)).await;
            let Ok(nodes) = db.load_nodes(id) else {
                continue;
            };
            for node in &nodes {
                let Ok(msgs) = serde_json::from_str::<Vec<UIMessage>>(&node.messages) else {
                    continue;
                };
                for m in msgs {
                    let has_job = m.role == MessageRole::Assistant
                        && m.metadata
                            .as_ref()
                            .and_then(|md| md.get("jobId"))
                            .and_then(Value::as_str)
                            == Some("lwjob_p");
                    if has_job {
                        found = Some(m);
                        break;
                    }
                }
            }
            if found
                .as_ref()
                .is_some_and(|m| {
                    m.parts
                        .iter()
                        .any(|p| matches!(p, UIMessagePart::Text { text, .. } if text.contains("half")))
                })
            {
                break;
            }
        }
        let msg =
            found.expect("盘上应有带 jobId 的 assistant（jobId 变化立即 flush，大肥鱼复核①）");
        assert!(msg.finished_at.is_none(), "杀进程模拟：不应 finished");
        assert_eq!(
            msg.metadata
                .as_ref()
                .unwrap()
                .get("partsFrom")
                .and_then(Value::as_u64),
            Some(0)
        );
        assert!(
            msg.parts.iter().any(
                |p| matches!(p, UIMessagePart::Text { text, .. } if text.contains("half"))
            ),
            "断点残尾应落盘（周期检查点）: {:?}",
            msg.parts
        );

        // 收口：取消 job 结束挂起任务（无 station → cancel no-op）
        service.stop_generation(id).await.unwrap();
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

// ---------------------------------------------------------------------------
// M5-3 压缩测试（新模块，不动存量 tests）
// ---------------------------------------------------------------------------

#[cfg(test)]
mod compress_tests {
    use super::*;
    use crate::settings::SettingsStore;
    use lw_ai::provider::types::{
        GenerationParams, OpenAiConfig, ProviderError, TextGenerationResult, UIMessageParts,
    };
    use lw_ai::ui::StreamChunk;
    use lw_ai::ui::TokenUsage;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// 假 provider：正式生成回一条带大 usage 的回复（触发自动压缩）；
    /// 压缩请求（末条消息含压缩指令）回带 <think> 前缀的摘要，验证剥 think 链路
    struct CompressProvider {
        compress_calls: AtomicUsize,
        summary_text: &'static str,
    }

    #[async_trait]
    impl AiProvider for CompressProvider {
        async fn stream_text(
            &self,
            _c: &OpenAiConfig,
            _m: &[UIMessage],
            _p: &GenerationParams,
        ) -> Result<mpsc::UnboundedReceiver<Result<StreamChunk, ProviderError>>, ProviderError>
        {
            Err(ProviderError::http("unused in this test"))
        }

        async fn generate_text(
            &self,
            _c: &OpenAiConfig,
            messages: &[UIMessage],
            _p: &GenerationParams,
        ) -> Result<TextGenerationResult, ProviderError> {
            let is_compress = messages.last().is_some_and(|m| {
                m.to_text()
                    .contains("Stop the current task and write a structured summary")
            });
            let (parts, usage) = if is_compress {
                self.compress_calls.fetch_add(1, Ordering::Relaxed);
                (vec![UIMessagePart::text(self.summary_text)], None)
            } else {
                // usage 900 / contextLength 1000 / 阈值 0.8 → 回复结束即达标自动压缩
                (
                    vec![UIMessagePart::text("reply")],
                    Some(TokenUsage {
                        prompt_tokens: 900,
                        completion_tokens: 0,
                        cached_tokens: 0,
                        total_tokens: 900,
                    }),
                )
            };
            Ok(TextGenerationResult {
                id: "gen".into(),
                model: "gpt-4o".into(),
                message: UIMessageParts {
                    role: MessageRole::Assistant,
                    parts,
                    annotations: vec![],
                },
                finish_reason: "stop".into(),
                usage,
            })
        }
    }

    fn compress_settings() -> Value {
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
                "models": [{
                    "id": "m1", "modelId": "gpt-4o", "displayName": "GPT-4o",
                    "contextLength": 1000
                }]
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

    async fn wait_checkpoint(service: &ChatServiceRef, id: &str) -> Conversation {
        for _ in 0..100 {
            // 会话落库前 get_conversation 是 None，轮询容忍
            if let Some(c) = service.get_conversation(id).await.unwrap() {
                if c.message_nodes
                    .iter()
                    .any(|n| n.current_message().is_context_checkpoint)
                {
                    return c;
                }
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("checkpoint must appear within 5s");
    }

    #[tokio::test]
    async fn auto_compress_inserts_checkpoint_after_reply() {
        let db = Arc::new(Db::in_memory().unwrap());
        let settings_store = SettingsStore::from_value_for_test(compress_settings());
        let provider = Arc::new(CompressProvider {
            compress_calls: AtomicUsize::new(0),
            summary_text: "<think>pondering</think>Compressed summary.",
        });
        let service = ChatService::new(db.clone(), settings_store, provider.clone());
        let id = "conv-compress";
        service.send_message(id, vec![UIMessagePart::text("hi")], true);

        let conversation = wait_checkpoint(&service, id).await;
        // user → assistant → checkpoint（插在压缩范围最后一条即 assistant 之后）
        assert_eq!(conversation.message_nodes.len(), 3);
        assert!(
            conversation.message_nodes[2]
                .current_message()
                .is_context_checkpoint
        );
        let cp = conversation.message_nodes[2].current_message();
        assert_eq!(cp.role, MessageRole::User);
        // 正文开头的 <think> 被剥掉，只剩摘要正文
        assert_eq!(cp.to_text(), "Compressed summary.");
        // 压缩只发了一次（自动）
        assert_eq!(provider.compress_calls.load(Ordering::Relaxed), 1);
        // 检查点在最后一条助手消息之后：token 占用作废
        assert_eq!(conversation.last_context_tokens(), None);
        // flush 已落库：库里的节点形状与内存一致（等 flush 收口再读）
        tokio::time::sleep(Duration::from_millis(100)).await;
        let nodes = db.load_nodes(id).unwrap();
        assert_eq!(nodes.len(), 3);
        // 无错误上报
        assert!(
            service.errors_snapshot().is_empty(),
            "{:?}",
            service.errors_snapshot()
        );

        // 再手动压一次：入口本身成功返回（Kotlin 语义：只报告能否开始），
        // 任务里发现没有可压内容 → 错误进 errors 列表，且不发压缩请求
        service
            .compress_conversation(id, "".into(), 0)
            .await
            .expect("launch must succeed");
        let mut last_err = None;
        for _ in 0..100 {
            if let Some(e) = service
                .errors_snapshot()
                .into_iter()
                .find(|e| e.title.as_deref() == Some("Conversation compression failed"))
            {
                last_err = Some(e.message);
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let msg = last_err.expect("nothing-to-compress error must be reported");
        assert!(msg.contains("No new messages"), "{msg}");
        assert_eq!(provider.compress_calls.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn threshold_formula_and_compress_prompt() {
        // 占用 >= contextLength × 阈值；禁用/无 usage/contextLength<=0 都不压
        let settings = json!({ "enableAutoCompress": true, "autoCompressThreshold": 0.5 });
        assert!(request::reaches_auto_compress_threshold(
            &settings,
            1000,
            Some(500)
        ));
        assert!(!request::reaches_auto_compress_threshold(
            &settings,
            1000,
            Some(499)
        ));
        assert!(!request::reaches_auto_compress_threshold(
            &settings, 1000, None
        ));
        assert!(!request::reaches_auto_compress_threshold(
            &settings,
            0,
            Some(9999)
        ));
        assert!(!request::reaches_auto_compress_threshold(
            &json!({"enableAutoCompress": false, "autoCompressThreshold": 0.1}),
            1000,
            Some(9999)
        ));
        // 缺省与 Settings.kt 一致：开、0.8
        assert!(request::reaches_auto_compress_threshold(
            &json!({}),
            1000,
            Some(800)
        ));
        assert!(!request::reaches_auto_compress_threshold(
            &json!({}),
            1000,
            Some(799)
        ));

        // 压缩指令：结构齐全、locale 插值、无尾随空白；midTurn 与 additional 段
        let p = request::build_compress_prompt("", "English", false);
        for heading in [
            "## User Goals",
            "## Key Context",
            "## Decisions and Conclusions",
            "## Tool Results and Artifacts",
            "## Errors and Resolutions",
            "## Open Items",
            "## Current State",
        ] {
            assert!(p.contains(heading), "missing {heading}");
        }
        assert!(p.contains("if unclear, use English\n"));
        assert!(!p.contains("middle of your work"));
        assert!(!p.ends_with('\n'));

        let mid = request::build_compress_prompt("keep the code", "Chinese", true);
        assert!(mid.contains("middle of your work"));
        assert!(mid.contains("Additional instructions from user: keep the code"));
        assert!(mid.contains("if unclear, use Chinese\n"));

        // 纯空白 additional 不追加（Kotlin isNotBlank）
        let blank = request::build_compress_prompt("   ", "English", false);
        assert!(!blank.contains("Additional instructions"));
        assert_eq!(blank, p);
    }
}
