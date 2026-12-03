//! `ConversationSession` / `ConversationSessionManager` / `ConversationInbox` 的移植（M4 beta）。
//!
//! 语义对齐铁律（源：ConversationSession.kt / ConversationSessionManager.kt / ConversationInbox.kt）：
//! - session 加载后就是唯一权威：只按最新状态做变换，落库写内存此刻内容；
//! - 判脏用 Arc 指针相等（对应 Kotlin 结构共享的 `===`）；空的新会话（无 title 无节点）绝不落库；
//! - `incarnation` 跨挂起点防"会话被删后还写回"；`update_metadata` 在写锁内比较；
//! - refcount 归 0 → 5s 空闲检查 → 已落库的先 flush 再驱逐；
//! - inbox：暂停只挡新一轮；编辑中的队首挡用户消息但不挡通知；同 key 通知原地替换。
//!
//! beta 差异：voice reply deferred、自动压缩、文件清理、workspace 均不建模；
//! 任务取消用协作式 flag（run_turn 在 chunk 边界检查）+ 超时后 abort 兜底。

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::Duration;

use anyhow::Result;
use tokio::sync::{watch, Notify};

use crate::conversation::Conversation;
use lw_ai::ui::is_empty_input_message;
use lw_ai::ui::part::UIMessagePart;

// ---------------------------------------------------------------------------
// Store：会话持久化，由 ChatService 实现（对应 ConversationStore）
// ---------------------------------------------------------------------------

pub trait Store: Send + Sync {
    /// 落库前补全（bindConfig + fillModelSnapshots），结果同样写回内存
    fn prepare_write(&self) -> Box<dyn Fn(Conversation) -> Conversation + Send>;
    /// 按 id 加载（域模型，节点齐）；没有返回 None
    fn load(&self, id: &str) -> Result<Option<Conversation>>;
    /// getOrCreate 的初值：不落 preset（对应 createInitialConversation）
    fn create_session_initial(&self, id: &str) -> Conversation;
    /// initialize 的 create 分支：带助手 preset（对应 ChatService.newConversation）
    fn create_new(&self, id: &str) -> Conversation;
    /// 整行 + 节点全量落库（flush 用）；调用方保证 current 与 previous 相比确有修改
    fn write(&self, current: &Conversation) -> Result<()>;

    // ---- 列级更新（update_metadata 的 persist 用），一律不动 updated_at ----
    fn update_title(&self, id: &str, title: &str) -> Result<()>;
    fn update_pin(&self, id: &str, is_pinned: bool) -> Result<()>;
    fn update_folder(&self, id: &str, folder_id: Option<&str>) -> Result<()>;
    /// 移动助手（顺带清文件夹归属）
    fn update_assistant(&self, id: &str, assistant_id: &str) -> Result<()>;
    /// config 信封列：suggestions/customSystemPrompt/workspaceCwd/config 全在这里
    fn update_config_blob(&self, id: &str, conversation: &Conversation) -> Result<()>;
}

// ---------------------------------------------------------------------------
// Inbox（ConversationInbox.kt）
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct QueuedMessage {
    pub id: String,
    pub parts: Vec<UIMessagePart>,
    pub answer: bool,
    pub is_editing: bool,
}

#[derive(Debug, Clone)]
pub struct QueuedNotice {
    pub id: String,
    pub key: String,
    pub notice: UIMessagePart,
}

#[derive(Debug, Clone)]
pub enum InboxItem {
    Message(QueuedMessage),
    Notice(QueuedNotice),
}

#[derive(Debug, Clone)]
pub enum InboxTurn {
    /// 发送这条用户输入；要回复时等待中的通知存成它之前的节点
    Message(QueuedMessage),
    /// 只有通知在等，单独开一轮
    Notices,
}

#[derive(Default)]
struct InboxInner {
    items: Vec<InboxItem>,
    paused: bool,
}

#[derive(Default)]
pub struct Inbox(Mutex<InboxInner>);

impl Inbox {
    fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// 队列里的用户输入快照（前端显示排队消息用）
    pub fn snapshot_messages(&self) -> Vec<QueuedMessage> {
        self.0
            .lock()
            .unwrap()
            .items
            .iter()
            .filter_map(|i| match i {
                InboxItem::Message(m) => Some(m.clone()),
                _ => None,
            })
            .collect()
    }

    pub fn notice_count(&self) -> usize {
        self.0
            .lock()
            .unwrap()
            .items
            .iter()
            .filter(|i| matches!(i, InboxItem::Notice { .. }))
            .count()
    }

    pub fn is_empty(&self) -> bool {
        self.0.lock().unwrap().items.is_empty()
    }

    pub fn is_paused(&self) -> bool {
        self.0.lock().unwrap().paused
    }

    /// 空输入直接吞掉（Kotlin 会 complete(null) 回调 voice，beta 没有 voice）
    pub fn enqueue(&self, parts: Vec<UIMessagePart>, answer: bool) {
        if parts.is_empty() || is_empty_input_message(&parts) {
            return;
        }
        self.0
            .lock()
            .unwrap()
            .items
            .push(InboxItem::Message(QueuedMessage {
                id: uuid::Uuid::new_v4().to_string(),
                parts,
                answer,
                is_editing: false,
            }));
    }

    /// 同 key 的未发出通知原地替换
    pub fn post_notice(&self, key: &str, notice: UIMessagePart) {
        let mut inner = self.0.lock().unwrap();
        if let Some(existing) = inner
            .items
            .iter_mut()
            .find(|i| matches!(i, InboxItem::Notice(n) if n.key == key))
        {
            if let InboxItem::Notice(n) = existing {
                n.notice = notice;
            }
        } else {
            inner.items.push(InboxItem::Notice(QueuedNotice {
                id: uuid::Uuid::new_v4().to_string(),
                key: key.to_string(),
                notice,
            }));
        }
    }

    pub fn withdraw_notice(&self, key: &str) {
        let mut inner = self.0.lock().unwrap();
        inner
            .items
            .retain(|i| !matches!(i, InboxItem::Notice(n) if n.key == key));
    }

    /// 取出下一轮：先发用户输入，只剩通知时单独开一轮；暂停时返回 None；
    /// 编辑中的队首挡住后面的用户输入，但不挡通知
    pub fn take_next(&self) -> Option<InboxTurn> {
        let mut inner = self.0.lock().unwrap();
        if inner.paused {
            return None;
        }
        let head_index = inner
            .items
            .iter()
            .position(|i| matches!(i, InboxItem::Message(_)))?;
        if let InboxItem::Message(msg) = &inner.items[head_index] {
            if !msg.is_editing {
                let InboxItem::Message(msg) = inner.items.remove(head_index) else {
                    unreachable!()
                };
                return Some(InboxTurn::Message(msg));
            }
        }
        // 队首消息在编辑（或压根没有消息）：只剩通知时开通知轮
        let has_notice = inner
            .items
            .iter()
            .any(|i| matches!(i, InboxItem::Notice(_)));
        has_notice.then_some(InboxTurn::Notices)
    }

    /// 取出全部通知（按放入顺序），不受暂停影响
    pub fn take_notices(&self) -> Vec<UIMessagePart> {
        let mut inner = self.0.lock().unwrap();
        let mut notices: Vec<UIMessagePart> = Vec::new();
        inner.items.retain(|item| match item {
            InboxItem::Notice(n) => {
                notices.push(n.notice.clone());
                false
            }
            _ => true,
        });
        notices
    }

    pub fn remove(&self, id: &str) -> Option<InboxItem> {
        let mut inner = self.0.lock().unwrap();
        let index = inner.items.iter().position(|i| match i {
            InboxItem::Message(m) => m.id == id,
            InboxItem::Notice(n) => n.id == id,
        })?;
        Some(inner.items.remove(index))
    }

    /// 返回 true 表示消息进入了编辑态
    pub fn begin_edit(&self, id: &str) -> Option<QueuedMessage> {
        let mut inner = self.0.lock().unwrap();
        let slot = inner.items.iter_mut().find_map(|i| match i {
            InboxItem::Message(m) if m.id == id && !m.is_editing => Some(m),
            _ => None,
        })?;
        slot.is_editing = true;
        Some(slot.clone())
    }

    /// parts=None 是"取消编辑"（只释放占位）；Some 且内容为空则拒绝（返回 None）
    pub fn finish_edit(
        &self,
        id: &str,
        parts: Option<Vec<UIMessagePart>>,
    ) -> Option<QueuedMessage> {
        if let Some(parts) = &parts {
            if parts.is_empty() || is_empty_input_message(parts) {
                return None;
            }
        }
        let mut inner = self.0.lock().unwrap();
        let slot = inner.items.iter_mut().find_map(|i| match i {
            InboxItem::Message(m) if m.id == id => Some(m),
            _ => None,
        })?;
        let previous = slot.clone();
        if let Some(parts) = parts {
            slot.parts = parts;
        }
        slot.is_editing = false;
        // Kotlin：取消编辑（parts=null）返回 previous 但调用方不做附件清理；这里同样返回，语义由调用方决定
        Some(previous)
    }

    pub fn pause(&self) {
        self.0.lock().unwrap().paused = true;
    }

    pub fn resume(&self) {
        self.0.lock().unwrap().paused = false;
    }
}

// ---------------------------------------------------------------------------
// 生成任务句柄
// ---------------------------------------------------------------------------

pub struct Job {
    pub id: u64,
    /// 协作式取消：run_turn 在每个 chunk 边界检查
    pub cancelled: Arc<AtomicBool>,
    /// 唤醒卡在 select! 里的任务
    notify: Notify,
    /// abort 兜底用
    join_handle: Mutex<Option<tokio::task::JoinHandle<()>>>,
    /// 任务体是否已收口（done_guard Drop / 外层 supervisor 判断用）
    done: AtomicBool,
    /// await_done 信号；done 旗保证信号不会丢
    done_tx: watch::Sender<bool>,
    _done_rx: watch::Receiver<bool>,
    /// 自引用弱链：done_guard 被放进任务体后仍能反向 complete 自己
    self_ref: OnceLock<Weak<Job>>,
}

impl Job {
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }

    /// 打旗并唤醒 `await_cancelled`（setJob cancelPrevious=false 的新任务被取消时顺带打前一个用）
    pub fn request_cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
        self.notify.notify_waiters();
    }

    /// 等取消旗；被多次调用安全（notify_waiters 不留存，调用方总配合 is_cancelled 判断）
    pub async fn await_cancelled(&self) {
        self.notify.notified().await;
    }

    /// 摘走任务句柄（join/abort 用；摘走后 join_cancelled 只能靠旗）
    pub fn take_handle(self: &Arc<Self>) -> Option<tokio::task::JoinHandle<()>> {
        self.join_handle.lock().unwrap().take()
    }

    pub fn is_done(&self) -> bool {
        self.done.load(Ordering::Acquire)
    }

    /// 等任务体收口（done 旗 + 通道双保险：done 已置立即返回，信号丢失也不会挂死）
    pub async fn await_done(&self) {
        if self.is_done() {
            return;
        }
        let mut rx = self.done_tx.subscribe();
        while rx.changed().await.is_ok() {
            if self.is_done() {
                return;
            }
        }
        // 发送端全部关闭也视为收口（正常路径永远先 complete 再关闭）
    }

    /// 放进任务体的完成信号：正常返回、报错 panic unwind、abort 都会 Drop 它
    pub fn done_guard(self: &Arc<Self>) -> JobDoneGuard {
        JobDoneGuard {
            job: self.self_ref.get().cloned().unwrap_or_default(),
        }
    }

    fn complete(&self) {
        if self.done.swap(true, Ordering::AcqRel) {
            return;
        }
        let _ = self.done_tx.send(true);
    }
}

/// 见 [`Job::done_guard`]：Drop 即 complete（Kotlin runCatching + finally 的等价物）
pub struct JobDoneGuard {
    job: Weak<Job>,
}

impl Drop for JobDoneGuard {
    fn drop(&mut self) {
        if let Some(job) = self.job.upgrade() {
            job.complete();
        }
    }
}

pub fn new_job(id: u64) -> Arc<Job> {
    let (done_tx, done_rx) = watch::channel(false);
    let job = Arc::new(Job {
        id,
        cancelled: Arc::new(AtomicBool::new(false)),
        notify: Notify::new(),
        join_handle: Mutex::new(None),
        done: AtomicBool::new(false),
        done_tx,
        _done_rx: done_rx,
        self_ref: OnceLock::new(),
    });
    let _ = job.self_ref.set(Arc::downgrade(&job));
    job
}

// ---------------------------------------------------------------------------
// Session
// ---------------------------------------------------------------------------

struct Inner {
    state: Arc<Conversation>,
    /// 上次落库/加载/替换时的状态；Arc::ptr_eq 判脏（对应 lastWritten ===）
    last_written: Arc<Conversation>,
    initialized: bool,
    exists_in_db: bool,
    incarnation: u64,
    ref_count: i64,
    /// 每次 acquire/release/cancel-idle 递增，作废过期的空闲检查任务
    idle_seq: u64,
    /// 任务槽：正在占着的一轮生成/压缩
    slot: Option<Arc<Job>>,
    /// 所有活跃任务（含排队审批的）；cancel_jobs 全打
    jobs: Vec<Arc<Job>>,
    next_job_id: u64,
    processing_status: Option<String>,
    reply_message_id: Option<String>,
    /// `autoCompressedReplyId`：已针对哪条回复自动压缩过（同一条回复不重复压）
    auto_compressed_reply_id: Option<String>,
    generation_started_at: Option<i64>,
    /// 从队列取出到写入历史之间的引用保活（beta 无附件清理，仅占位语义）
    submitting: Option<QueuedMessage>,
}

pub struct Session {
    pub id: String,
    pub inbox: Arc<Inbox>,
    store: Arc<dyn Store>,
    sync: Arc<Mutex<Inner>>,
    /// 落库串行锁（对应 writeMutex）：flush/update_draft/update_metadata/replace 持有
    write_mutex: Arc<tokio::sync::Mutex<()>>,
    state_tx: watch::Sender<Arc<Conversation>>,
    /// 初始接收者必须保活：tokio watch 的 send() 在 receiver_count==0 时直接返回 Err 且**不更新值**，
    /// 会让首个 SSE 订阅者拿到过期初值（state_tx 走 send_replace 不受影响，但 generating_tx 走 send）
    _state_rx: watch::Receiver<Arc<Conversation>>,
    generating_tx: watch::Sender<bool>,
    _generating_rx: watch::Receiver<bool>,
    /// 任务槽清空后由 manager 注入（ChatService 借此 dispatchInbox）
    on_slot_cleared: OnceLock<Arc<dyn Fn(&SessionRef) + Send + Sync + 'static>>,
    manager: OnceLock<Weak<SessionManager>>,
    /// 自身弱引用：end_job 这类 &self 路径需要 Arc 时用
    this: OnceLock<Weak<Session>>,
    idle_timeout: Duration,
}

pub type SessionRef = Arc<Session>;

impl Session {
    fn new(id: &str, store: Arc<dyn Store>, idle_timeout: Duration) -> SessionRef {
        let initial = store.create_session_initial(id);
        let state = Arc::new(initial);
        let (state_tx, state_rx) = watch::channel(state.clone());
        let (generating_tx, generating_rx) = watch::channel(false);
        let session = Arc::new(Self {
            id: id.to_string(),
            inbox: Inbox::new(),
            store,
            sync: Arc::new(Mutex::new(Inner {
                last_written: state.clone(),
                state,
                initialized: false,
                exists_in_db: false,
                incarnation: 0,
                ref_count: 0,
                idle_seq: 0,
                slot: None,
                jobs: Vec::new(),
                next_job_id: 1,
                processing_status: None,
                reply_message_id: None,
                auto_compressed_reply_id: None,
                generation_started_at: None,
                submitting: None,
            })),
            write_mutex: Arc::new(tokio::sync::Mutex::new(())),
            state_tx,
            _state_rx: state_rx,
            generating_tx,
            _generating_rx: generating_rx,
            on_slot_cleared: OnceLock::new(),
            manager: OnceLock::new(),
            this: OnceLock::new(),
            idle_timeout,
        });
        let _ = session.this.set(Arc::downgrade(&session));
        session
    }

    // ---- 只读访问 ----

    pub fn state(&self) -> Arc<Conversation> {
        self.state_tx.borrow().clone()
    }

    pub fn subscribe_state(&self) -> watch::Receiver<Arc<Conversation>> {
        self.state_tx.subscribe()
    }

    pub fn subscribe_generating(&self) -> watch::Receiver<bool> {
        self.generating_tx.subscribe()
    }

    pub fn is_initialized(&self) -> bool {
        self.sync.lock().unwrap().initialized
    }

    pub fn exists_in_database(&self) -> bool {
        self.sync.lock().unwrap().exists_in_db
    }

    pub fn incarnation(&self) -> u64 {
        self.sync.lock().unwrap().incarnation
    }

    pub fn is_generating(&self) -> bool {
        self.sync.lock().unwrap().slot.is_some()
    }

    /// `getJob`：当前占槽任务（regenerate/approval 要排在它后面）
    pub fn current_job(&self) -> Option<Arc<Job>> {
        self.sync.lock().unwrap().slot.clone()
    }

    /// `canStartNextTurn`：任务槽空 + 当前分支没有待审批工具
    pub fn can_start_next_turn(&self) -> bool {
        self.sync.lock().unwrap().slot.is_none() && !self.state().is_awaiting_tool_approval()
    }

    pub fn is_in_use(&self) -> bool {
        let inner = self.sync.lock().unwrap();
        inner.ref_count > 0 || inner.slot.is_some() || !self.inbox.is_empty()
    }

    // ---- 同步修改 ----

    /// `update`：在最新状态上变换并广播
    pub fn update(
        &self,
        transform: impl FnOnce(&Conversation) -> Conversation,
    ) -> Arc<Conversation> {
        let updated = self
            .try_update(|c| Some(transform(c)))
            .expect("update transform returned None");
        updated
    }

    /// `tryUpdate`：返回 None 表示无事可做
    pub fn try_update(
        &self,
        transform: impl FnOnce(&Conversation) -> Option<Conversation>,
    ) -> Option<Arc<Conversation>> {
        let mut inner = self.sync.lock().unwrap();
        assert!(
            inner.initialized,
            "Conversation {} is not loaded yet",
            self.id
        );
        let updated = transform(&inner.state)?;
        assert_eq!(
            updated.id, self.id,
            "transform must not change conversation id"
        );
        let updated = Arc::new(updated);
        inner.state = updated.clone();
        // send_replace 对无订阅者也会更新 borrow()，state() 因此总能读到最新值
        let _ = self.state_tx.send_replace(updated.clone());
        Some(updated)
    }

    pub fn processing_status(&self) -> Option<String> {
        self.sync.lock().unwrap().processing_status.clone()
    }

    pub fn set_processing_status(&self, status: Option<String>) {
        self.sync.lock().unwrap().processing_status = status;
    }

    pub fn reply_message_id(&self) -> Option<String> {
        self.sync.lock().unwrap().reply_message_id.clone()
    }

    pub fn set_reply_message_id(&self, id: Option<String>) {
        self.sync.lock().unwrap().reply_message_id = id;
    }

    pub fn auto_compressed_reply_id(&self) -> Option<String> {
        self.sync.lock().unwrap().auto_compressed_reply_id.clone()
    }

    pub fn set_auto_compressed_reply_id(&self, id: Option<String>) {
        self.sync.lock().unwrap().auto_compressed_reply_id = id;
    }

    pub fn generation_started_at(&self) -> Option<i64> {
        self.sync.lock().unwrap().generation_started_at
    }

    pub fn submitting_message(&self) -> Option<QueuedMessage> {
        self.sync.lock().unwrap().submitting.clone()
    }

    pub fn set_submitting_message(&self, msg: Option<QueuedMessage>) {
        self.sync.lock().unwrap().submitting = msg;
    }

    // ---- 任务槽 ----

    pub fn allocate_job(self: &Arc<Self>) -> Arc<Job> {
        let mut inner = self.sync.lock().unwrap();
        let id = inner.next_job_id;
        inner.next_job_id += 1;
        new_job(id)
    }

    /// `setJob`：占槽；cancel_previous 时打旧任务。
    /// 调用方负责在 spawn 后 [`Job::attach`]，任务体内用 `job.attach` 返回的 guard 结束槽位。
    pub fn set_job(&self, job: &Arc<Job>, cancel_previous: bool) {
        let previous = {
            let mut inner = self.sync.lock().unwrap();
            if cancel_previous {
                inner.slot.take().inspect(|prev| self.request_cancel(prev))
            } else {
                None
            }
        };
        // 挂 handle 前就要占住槽（Kotlin 同序：generationStartedAt → activity → slot）
        let mut inner = self.sync.lock().unwrap();
        inner.generation_started_at = Some(chrono::Utc::now().timestamp_millis());
        inner.slot = Some(job.clone());
        inner.jobs.push(job.clone());
        drop(inner);
        let _ = self.generating_tx.send(true);
        let _ = previous; // 旧任务的清槽由它自己的 guard 负责
    }

    fn request_cancel(&self, job: &Arc<Job>) {
        job.cancelled.store(true, Ordering::Relaxed);
        job.notify.notify_waiters();
    }

    /// `cancelJobs`：反向打（队列语义：先排队的后取消）。返回被打的任务。
    pub fn cancel_jobs(self: &Arc<Self>) -> Vec<Arc<Job>> {
        let jobs: Vec<Arc<Job>> = self
            .sync
            .lock()
            .unwrap()
            .jobs
            .iter()
            .rev()
            .cloned()
            .collect();
        for job in &jobs {
            self.request_cancel(job);
        }
        jobs
    }

    /// 兜底强杀：请求取消后等 `grace`，还活着就 abort
    pub async fn join_cancelled(self: &Arc<Self>, jobs: &[Arc<Job>], grace: Duration) {
        for job in jobs {
            // guard 必须在 await 之前释放，否则 future 不 Send
            let handle = job.take_handle();
            if let Some(mut handle) = handle {
                if tokio::time::timeout(grace, &mut handle).await.is_err() {
                    handle.abort();
                    tracing::warn!("job {} did not unwind after cancel, aborting", job.id);
                }
            }
        }
    }

    fn end_job(&self, job_id: u64) {
        let cleared = {
            let mut inner = self.sync.lock().unwrap();
            inner.jobs.retain(|j| j.id != job_id);
            match &inner.slot {
                Some(current) if current.id == job_id => {
                    inner.slot = None;
                    inner.processing_status = None;
                    true
                }
                _ => false, // 被替换的新任务不能动它的槽
            }
        };
        if cleared {
            let _ = self.generating_tx.send(false);
            // 任务没了引用也可能触发驱逐（&self 路径经 this 弱引用升级回 Arc）
            let arc = self.this.get().and_then(|w| w.upgrade());
            if let Some(on_cleared) = self.on_slot_cleared.get() {
                if let Some(arc) = &arc {
                    on_cleared(arc);
                }
            }
            if let Some(arc) = &arc {
                arc.schedule_idle_check();
            }
        }
    }
}

/// 任务结束时清槽；abort/Drop 都会走到（Drop guard 模式）
pub struct JobGuard {
    session: Arc<Session>,
    job: Arc<Job>,
}

impl Drop for JobGuard {
    fn drop(&mut self) {
        self.session.end_job(self.job.id);
    }
}

impl Session {
    /// 任务体包住这个 guard：正常返回、报错、abort 都会清槽
    pub fn guard(self: &Arc<Self>, job: &Arc<Job>) -> JobGuard {
        JobGuard {
            session: self.clone(),
            job: job.clone(),
        }
    }

    /// 挂上任务句柄（join_cancelled 兜底 abort 用）；ChatService spawn run_turn 后调用
    pub fn attach_handle(&self, job: &Arc<Job>, handle: tokio::task::JoinHandle<()>) {
        *job.join_handle.lock().unwrap() = Some(handle);
    }

    // ---- 异步生命周期 ----

    pub(crate) fn bind_manager(&self, manager: &Weak<SessionManager>) {
        let _ = self.manager.set(manager.clone());
    }

    pub(crate) fn set_slot_cleared(&self, f: Arc<dyn Fn(&SessionRef) + Send + Sync + 'static>) {
        let _ = self.on_slot_cleared.set(f);
    }

    /// `initialize`：只加载一次；库里没有走 create 分支
    pub async fn initialize(self: &Arc<Self>) -> Result<()> {
        let _guard = self.write_mutex.lock().await;
        {
            let inner = self.sync.lock().unwrap();
            if inner.initialized {
                return Ok(());
            }
        }
        let loaded = self.store.load(&self.id)?;
        let conversation = loaded
            .clone()
            .unwrap_or_else(|| self.store.create_new(&self.id));
        assert_eq!(conversation.id, self.id);
        let mut inner = self.sync.lock().unwrap();
        if inner.initialized {
            return Ok(()); // 双保险：理论上 write_mutex 已串行化
        }
        let conversation = Arc::new(conversation);
        inner.state = conversation.clone();
        inner.last_written = conversation.clone();
        inner.exists_in_db = loaded.is_some();
        inner.initialized = true;
        drop(inner);
        let _ = self.state_tx.send_replace(conversation);
        Ok(())
    }

    /// `flush`：串行落库；无修改的零变更周期绝不写库。
    /// 落库失败返回 Err（Kotlin 的 flush 会 throw），lastWritten 不动，下次再试
    pub async fn flush(self: &Arc<Self>) -> Result<Arc<Conversation>> {
        if !self.is_initialized() {
            return Ok(self.state());
        }
        let _guard = self.write_mutex.lock().await;
        let (latest, dirty) = {
            let inner = self.sync.lock().unwrap();
            let latest = inner.state.clone();
            // 还没内容的新会话不落库（对应 title.isBlank() && messageNodes.isEmpty()）
            let has_content = !latest.title.trim().is_empty() || !latest.message_nodes.is_empty();
            let dirty = !std::ptr::eq(&*inner.last_written, &*latest)
                && (inner.exists_in_db || has_content);
            (latest.clone(), dirty)
        };
        if !dirty {
            return Ok(latest);
        }
        // prepareWrite 要读 settings，先算好变换（锁外）
        let transform = self.store.prepare_write();
        let current = self.update(|c| transform(c.clone()));
        self.store.write(&current)?;
        let mut inner = self.sync.lock().unwrap();
        inner.last_written = current.clone();
        inner.exists_in_db = true;
        Ok(current)
    }

    /// 只改还没落库的新会话；已落库返回 false（不修改）
    pub async fn update_draft(
        &self,
        transform: impl FnOnce(&Conversation) -> Conversation,
    ) -> bool {
        let _guard = self.write_mutex.lock().await;
        let mut inner = self.sync.lock().unwrap();
        if inner.exists_in_db {
            return false;
        }
        let updated = Arc::new(transform(&inner.state));
        assert_eq!(updated.id, self.id);
        inner.state = updated.clone();
        drop(inner);
        let _ = self.state_tx.send_replace(updated);
        true
    }

    /// `updateMetadata`：改内存 + 按列落库；incarnation 不匹配（会话被删/整条换掉）不写并返回 false
    pub async fn update_metadata(
        self: &Arc<Self>,
        transform: impl FnOnce(&Conversation) -> Conversation,
        persist: Box<dyn FnOnce(&Conversation) -> Result<()> + Send>,
        expected_incarnation: Option<u64>,
    ) -> Result<bool> {
        let expected = expected_incarnation.unwrap_or_else(|| self.incarnation());
        let _guard = self.write_mutex.lock().await;
        let (before, updated) = {
            let mut inner = self.sync.lock().unwrap();
            if inner.incarnation != expected {
                return Ok(false);
            }
            let before = inner.state.clone();
            let updated = Arc::new(transform(&before));
            assert_eq!(updated.id, self.id);
            inner.state = updated.clone();
            drop(inner);
            let _ = self.state_tx.send_replace(updated.clone());
            (before, updated)
        };
        persist(&updated)?;
        let mut inner = self.sync.lock().unwrap();
        // 改之前内存与库一致 → 按列写完又一致：回收时不必整份重写
        if inner.exists_in_db && std::ptr::eq(&*inner.last_written, &*before) {
            inner.last_written = updated;
        }
        Ok(true)
    }

    /// `replace`：删会话/撤销删除这类整条换：停任务 → 等齐 → 锁内改库 → 换内存
    pub async fn replace(
        self: &Arc<Self>,
        conversation: Conversation,
        exists_in_database: bool,
        write: impl FnOnce(Option<Arc<Conversation>>) -> Result<()>,
    ) -> Result<()> {
        assert_eq!(conversation.id, self.id);
        let jobs = self.cancel_jobs();
        self.join_cancelled(&jobs, Duration::from_secs(5)).await;
        let _guard = self.write_mutex.lock().await;
        let previous = {
            let inner = self.sync.lock().unwrap();
            inner.initialized.then(|| inner.state.clone())
        };
        write(previous)?;
        let conversation = Arc::new(conversation);
        {
            let mut inner = self.sync.lock().unwrap();
            inner.state = conversation.clone();
            inner.initialized = true;
            inner.incarnation += 1;
            inner.last_written = conversation.clone();
            inner.exists_in_db = exists_in_database;
            inner.processing_status = None;
            inner.reply_message_id = None;
            inner.generation_started_at = None;
        }
        let _ = self.state_tx.send_replace(conversation);
        Ok(())
    }

    /// `finishGeneration`：reasoning 全部收口 + bump updated_at，再 flush
    pub async fn finish_generation(self: &Arc<Self>) -> Result<Arc<Conversation>> {
        self.update(|current| {
            let mut next = current.clone();
            for node in &mut next.message_nodes {
                for message in &mut node.messages {
                    *message = lw_ai::ui::finish_reasoning(message);
                }
            }
            next.updated_at = chrono::Utc::now().timestamp_millis();
            next
        });
        self.flush().await
    }

    // ---- 引用计数与驱逐 ----

    pub fn acquire(self: &Arc<Self>) {
        let mut inner = self.sync.lock().unwrap();
        inner.ref_count += 1;
        inner.idle_seq += 1; // 作废排程中的空闲检查
    }

    pub fn release(self: &Arc<Self>) {
        let hit_zero = {
            let mut inner = self.sync.lock().unwrap();
            inner.ref_count -= 1;
            inner.idle_seq += 1;
            inner.ref_count <= 0
        };
        if hit_zero {
            self.schedule_idle_check();
        }
    }

    fn schedule_idle_check(self: &Arc<Self>) {
        let (seq, idle_timeout, session) = {
            let mut inner = self.sync.lock().unwrap();
            inner.idle_seq += 1;
            (inner.idle_seq, self.idle_timeout, self.clone())
        };
        let _handle: tokio::task::JoinHandle<()> = tokio::spawn(async move {
            tokio::time::sleep(idle_timeout).await;
            let current_seq = session.sync.lock().unwrap().idle_seq;
            if current_seq != seq {
                return; // 期间又有人 acquire/release 或任务进出，作废本次检查
            }
            if session.is_in_use() {
                return;
            }
            // 回收前把只改了内存的内容落库；失败就留在内存里等下次释放引用或生成结束时再检查
            if session.exists_in_database() {
                if let Err(e) = session.flush().await {
                    tracing::error!(
                        "Failed to persist conversation {} before eviction: {e}",
                        session.id
                    );
                    return;
                }
            }
            if let Some(manager) = session.manager.get().and_then(|w| w.upgrade()) {
                manager.remove_if_idle(&session);
            }
        });
    }
}

// ---------------------------------------------------------------------------
// SessionManager
// ---------------------------------------------------------------------------

pub struct ManagerConfig {
    pub store: Arc<dyn Store>,
    /// 任务槽清空后（对应 onGenerationFinished → dispatchInbox）
    pub on_slot_cleared: Arc<dyn Fn(&SessionRef) + Send + Sync + 'static>,
    /// 会话被驱逐（无引用且不在生成）
    pub on_session_removed: Arc<dyn Fn(&str) + Send + Sync + 'static>,
    pub idle_timeout: Duration,
}

pub struct SessionManager {
    sessions: Mutex<HashMap<String, SessionRef>>,
    store: Arc<dyn Store>,
    on_slot_cleared: Arc<dyn Fn(&SessionRef) + Send + Sync + 'static>,
    on_session_removed: Arc<dyn Fn(&str) + Send + Sync + 'static>,
    idle_timeout: Duration,
    this: OnceLock<Weak<SessionManager>>,
}

impl SessionManager {
    pub fn new_arc(config: ManagerConfig) -> Arc<Self> {
        let manager = Arc::new(Self {
            sessions: Mutex::new(HashMap::new()),
            store: config.store,
            on_slot_cleared: config.on_slot_cleared,
            on_session_removed: config.on_session_removed,
            idle_timeout: config.idle_timeout,
            this: OnceLock::new(),
        });
        let _ = manager.this.set(Arc::downgrade(&manager));
        manager
    }

    pub fn get(&self, id: &str) -> Option<SessionRef> {
        self.sessions.lock().unwrap().get(id).cloned()
    }

    pub fn snapshot(&self) -> Vec<SessionRef> {
        self.sessions.lock().unwrap().values().cloned().collect()
    }

    pub fn get_or_create(self: &Arc<Self>, id: &str) -> SessionRef {
        let mut map = self.sessions.lock().unwrap();
        if let Some(session) = map.get(id) {
            return session.clone();
        }
        let session = Session::new(id, self.store.clone(), self.idle_timeout);
        // 槽清空回调：先确认注册表里还是这个 session（对应 get(id) === session）
        let weak = self.this.get().cloned().unwrap_or_else(|| Weak::new());
        let on_slot_cleared = self.on_slot_cleared.clone();
        session.set_slot_cleared(Arc::new(move |s: &SessionRef| {
            let alive = weak
                .upgrade()
                .and_then(|m| m.get(&s.id).map(|g| Arc::ptr_eq(&g, s)))
                .unwrap_or(false);
            if alive {
                on_slot_cleared(s);
            }
        }));
        session.bind_manager(&Weak::clone(
            self.this.get().expect("manager self weak set in new_arc"),
        ));
        map.insert(id.to_string(), session.clone());
        session
    }

    pub fn acquire(self: &Arc<Self>, id: &str) -> SessionRef {
        let session = self.get_or_create(id);
        session.acquire();
        session
    }

    pub fn release(&self, id: &str) {
        if let Some(session) = self.get(id) {
            session.release();
        }
    }

    /// `withSession`：acquire + ensure-init 语义由调用方管（ChatService 会再 initialize）
    pub async fn with_session<T>(
        self: &Arc<Self>,
        id: &str,
        block: impl std::future::Future<Output = T> + Send + 'static,
    ) -> T {
        let session = self.acquire(id);
        // release 要在 block 结束后：用 scopeguard 风格手写
        let result = block.await;
        session.release();
        result
    }

    pub fn remove_if_idle(&self, session: &SessionRef) {
        let removed = {
            let mut map = self.sessions.lock().unwrap();
            match map.get(&session.id) {
                Some(current) if Arc::ptr_eq(current, session) => {}
                _ => return,
            }
            if session.is_in_use() {
                return;
            }
            map.remove(&session.id)
        };
        if let Some(session) = removed {
            // cleanup 语义同 Kotlin：打旗不走 join（驱逐路径不能再挂起等任务）
            let _jobs = session.cancel_jobs();
            (self.on_session_removed)(&session.id);
        }
    }

    pub fn cleanup(&self) {
        let sessions: Vec<SessionRef> = {
            let mut map = self.sessions.lock().unwrap();
            map.drain().map(|(_, v)| v).collect()
        };
        for session in sessions {
            let jobs = session.cancel_jobs();
            let _handle = tokio::spawn(async move {
                session
                    .join_cancelled(&jobs, Duration::from_millis(50))
                    .await;
            });
        }
    }

    /// 列表接口的 isGenerating 来源（对应 getConversationJobs().first()）
    pub fn generating_ids(&self) -> Vec<String> {
        self.sessions
            .lock()
            .unwrap()
            .iter()
            .filter_map(|(id, s)| s.is_generating().then(|| id.clone()))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conversation::MessageNode;
    use lw_ai::ui::{MessageRole, UIMessage};
    use std::sync::atomic::AtomicU64;

    struct FakeStore {
        writes: AtomicU64,
        column_writes: AtomicU64,
        rows: Mutex<HashMap<String, Conversation>>,
    }

    impl FakeStore {
        fn new() -> Arc<Self> {
            Arc::new(Self {
                writes: AtomicU64::new(0),
                column_writes: AtomicU64::new(0),
                rows: Mutex::new(HashMap::new()),
            })
        }
    }

    impl Store for FakeStore {
        fn prepare_write(&self) -> Box<dyn Fn(Conversation) -> Conversation + Send> {
            Box::new(|c| c)
        }
        fn load(&self, id: &str) -> Result<Option<Conversation>> {
            Ok(self.rows.lock().unwrap().get(id).cloned())
        }
        fn create_session_initial(&self, id: &str) -> Conversation {
            Conversation::new(id, "assistant-1")
        }
        fn create_new(&self, id: &str) -> Conversation {
            Conversation::new(id, "assistant-1")
        }
        fn write(&self, current: &Conversation) -> Result<()> {
            self.writes.fetch_add(1, Ordering::Relaxed);
            self.rows
                .lock()
                .unwrap()
                .insert(current.id.clone(), current.clone());
            Ok(())
        }
        fn update_title(&self, id: &str, _title: &str) -> Result<()> {
            self.column_writes.fetch_add(1, Ordering::Relaxed);
            let _ = id;
            Ok(())
        }
        fn update_pin(&self, _id: &str, _is_pinned: bool) -> Result<()> {
            self.column_writes.fetch_add(1, Ordering::Relaxed);
            Ok(())
        }
        fn update_folder(&self, _id: &str, _folder_id: Option<&str>) -> Result<()> {
            self.column_writes.fetch_add(1, Ordering::Relaxed);
            Ok(())
        }
        fn update_assistant(&self, _id: &str, _assistant_id: &str) -> Result<()> {
            self.column_writes.fetch_add(1, Ordering::Relaxed);
            Ok(())
        }
        fn update_config_blob(&self, _id: &str, _conversation: &Conversation) -> Result<()> {
            self.column_writes.fetch_add(1, Ordering::Relaxed);
            Ok(())
        }
    }

    fn text_msg(text: &str) -> UIMessage {
        UIMessage::builder(MessageRole::User)
            .part(UIMessagePart::text(text))
            .build()
    }

    struct TestKit {
        manager: Arc<SessionManager>,
        store: Arc<FakeStore>,
    }

    fn kit() -> TestKit {
        let store = FakeStore::new();
        let noop: Arc<dyn Fn(&SessionRef) + Send + Sync + 'static> = Arc::new(|_| {});
        let removed: Arc<dyn Fn(&str) + Send + Sync + 'static> = Arc::new(|_| {});
        let manager = SessionManager::new_arc(ManagerConfig {
            store: store.clone(),
            on_slot_cleared: noop,
            on_session_removed: removed,
            idle_timeout: Duration::from_millis(50),
        });
        TestKit { manager, store }
    }

    #[tokio::test]
    async fn flush_dirty_check_never_writes_clean() {
        let kit = kit();
        let session = kit.manager.get_or_create("conv-1");
        session.initialize().await.unwrap();

        // 空的新会话：即使 update 出内容也不许提前落库——这里先什么都不做
        let flushed = session.flush().await.unwrap();
        assert_eq!(flushed.message_nodes.len(), 0);
        assert_eq!(
            kit.store.writes.load(Ordering::Relaxed),
            0,
            "零变更周期绝不写库"
        );

        // 加内容 → 首次 flush 落库
        let node_id = "node-1".to_string();
        session.update(|c| {
            let mut next = c.clone();
            next.message_nodes.push(MessageNode {
                id: node_id.clone(),
                messages: vec![text_msg("hi")],
                select_index: 0,
            });
            next
        });
        session.flush().await.unwrap();
        assert_eq!(kit.store.writes.load(Ordering::Relaxed), 1);

        // 再 flush 不改任何东西：仍然不写（lastWritten 指针相等）
        session.flush().await.unwrap();
        session.flush().await.unwrap();
        assert_eq!(
            kit.store.writes.load(Ordering::Relaxed),
            1,
            "未修改的会话绝不重复写"
        );

        // 改了又 flush：写第二次
        session.update(|c| {
            let mut next = c.clone();
            next.title = "t".into();
            next
        });
        session.flush().await.unwrap();
        assert_eq!(kit.store.writes.load(Ordering::Relaxed), 2);
    }

    #[tokio::test]
    async fn empty_new_conversation_is_not_persisted() {
        let kit = kit();
        let session = kit.manager.get_or_create("conv-empty");
        session.initialize().await.unwrap();
        // 只改标题为空白 + 无节点 → 不算内容，不落库
        session.update(|c| {
            let mut next = c.clone();
            next.title = "   ".trim().into();
            next
        });
        session.flush().await.unwrap();
        assert_eq!(kit.store.writes.load(Ordering::Relaxed), 0);
        assert!(!session.exists_in_database());
    }

    #[tokio::test]
    async fn update_metadata_persists_column_and_tracks_incarnation() {
        let kit = kit();
        let session = kit.manager.get_or_create("conv-2");
        session.initialize().await.unwrap();
        // 先落一次库
        session.update(|c| {
            let mut next = c.clone();
            next.message_nodes.push(MessageNode::of(text_msg("hi")));
            next
        });
        session.flush().await.unwrap();

        let store = kit.store.clone();
        let ok = session
            .update_metadata(
                |c| {
                    let mut next = c.clone();
                    next.title = "new title".into();
                    next
                },
                Box::new(move |updated| store.update_title(&updated.id, "new title")),
                None,
            )
            .await
            .unwrap();
        assert!(ok);
        assert_eq!(session.state().title, "new title");
        assert_eq!(kit.store.column_writes.load(Ordering::Relaxed), 1);

        // 旧 incarnation 作废（replace 后）
        let stale = session.incarnation();
        let session_arc = session.clone();
        session_arc
            .replace(
                Conversation::new("conv-2", "assistant-1"),
                false,
                |_| Ok(()),
            )
            .await
            .unwrap();
        let applied = session
            .update_metadata(|c| c.clone(), Box::new(|_| Ok(())), Some(stale))
            .await
            .unwrap();
        assert!(!applied, "会话被整条换掉后旧操作必须作废");
    }

    #[tokio::test]
    async fn eviction_flushes_and_removes_after_idle() {
        let kit = kit();
        let session = kit.manager.get_or_create("conv-3");
        session.initialize().await.unwrap();
        session.update(|c| {
            let mut next = c.clone();
            next.message_nodes.push(MessageNode::of(text_msg("hi")));
            next
        });
        session.flush().await.unwrap();

        // acquire → release → 等 idle_timeout → 驱逐
        let session = kit.manager.acquire("conv-3");
        session.release();
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert!(kit.manager.get("conv-3").is_none(), "空闲超时必须被驱逐");
        assert_eq!(
            kit.store.writes.load(Ordering::Relaxed),
            1,
            "驱逐前 flush 只写过一次（已无脏数据）"
        );
    }

    #[tokio::test]
    async fn job_slot_generating_flag_and_cancel() {
        let kit = kit();
        let session = kit.manager.get_or_create("conv-4");
        assert!(!session.is_generating());

        let job = session.allocate_job();
        let session_for_task = session.clone();
        let job_for_task = job.clone();
        let handle = tokio::spawn(async move {
            let guard = session_for_task.guard(&job_for_task);
            tokio::time::sleep(Duration::from_millis(30)).await;
            drop(guard);
        });
        session.attach_handle(&job, handle);
        session.set_job(&job, false);
        assert!(session.is_generating());
        assert_eq!(*session.subscribe_generating().borrow_and_update(), true);

        // cancel_jobs 打旗，任务自己收口（协作式取消）
        let jobs = session.cancel_jobs();
        assert_eq!(jobs.len(), 1);
        assert!(job.is_cancelled());
        tokio::time::sleep(Duration::from_millis(80)).await;
        assert!(!session.is_generating(), "guard drop 后槽必须清空");
        assert_eq!(*session.subscribe_generating().borrow_and_update(), false);
    }

    #[test]
    fn inbox_pause_edit_and_notice_semantics() {
        let inbox = Inbox::new();
        // 空输入吞掉
        inbox.enqueue(vec![UIMessagePart::text("")], true);
        assert_eq!(inbox.snapshot_messages().len(), 0);

        inbox.enqueue(vec![UIMessagePart::text("a")], true);
        inbox.enqueue(vec![UIMessagePart::text("b")], true);
        assert_eq!(inbox.snapshot_messages().len(), 2);

        // 同 key 通知原地替换
        inbox.post_notice("k1", UIMessagePart::notice("t", "n1"));
        inbox.post_notice("k1", UIMessagePart::notice("t", "n2"));
        assert_eq!(inbox.notice_count(), 1);

        // 暂停挡 take_next 但通知照常可取
        inbox.pause();
        assert!(inbox.take_next().is_none());
        let notices = inbox.take_notices();
        assert_eq!(notices.len(), 1);

        // 编辑中的队首挡住后面的用户输入
        inbox.resume();
        let first = inbox.snapshot_messages()[0].clone();
        assert!(inbox.begin_edit(&first.id).is_some());
        assert!(matches!(inbox.take_next(), None)); // 只有消息没有通知 → None
        let edited = inbox.finish_edit(&first.id, Some(vec![UIMessagePart::text("a2")]));
        assert!(edited.is_some());
        assert!(matches!(inbox.take_next(), Some(InboxTurn::Message(m)) if m.parts.len() == 1));
        // 第二项还在
        assert!(matches!(inbox.take_next(), Some(InboxTurn::Message(_))));
        assert!(inbox.take_next().is_none());
    }

    #[test]
    fn inbox_take_notices_when_head_editing() {
        let inbox = Inbox::new();
        inbox.enqueue(vec![UIMessagePart::text("a")], true);
        let first = inbox.snapshot_messages()[0].clone();
        inbox.begin_edit(&first.id);
        inbox.post_notice("k", UIMessagePart::notice("t", "n"));
        // 队首在编辑，但通知不挡：给 Notices 轮
        assert!(matches!(inbox.take_next(), Some(InboxTurn::Notices)));
    }

    #[tokio::test]
    async fn replace_bumps_incarnation_and_resets_runtime() {
        let kit = kit();
        let session = kit.manager.get_or_create("conv-5");
        session.initialize().await.unwrap();
        session.set_reply_message_id(Some("m1".into()));
        let before = session.incarnation();
        session
            .replace(
                Conversation::new("conv-5", "assistant-1"),
                false,
                |_| Ok(()),
            )
            .await
            .unwrap();
        assert_eq!(session.incarnation(), before + 1);
        assert_eq!(session.reply_message_id(), None);
        assert!(!session.exists_in_database());
    }
}
