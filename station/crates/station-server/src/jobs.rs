//! #29 P1：脱管生成任务（chat jobs）——生成与连接生命周期解耦。
//!
//! `POST /v1/chat/stream` 建连成功后把生成交给后台任务跑完并写 chunk log：
//! 终端断开（关 app / 杀进程 / 断网）不影响生成；重开后
//! `GET /v1/chat/resume?job_id=&from_seq=` 重放 + 续流；
//! `POST /v1/chat/jobs/{job_id}/cancel` 显式取消（防止脱管后继续烧上游 token）。
//!
//! 落盘（只存生成事件，**不存请求消息/提示词**）：`<chat-jobs-dir>/<job_id>.jsonl`，
//! 逐行 JSON：
//!
//! ```text
//! {"type":"meta","jobId":"lwjob_…","user":"alice","providerRef":"prov_…","model":"…",
//!  "conversationId":"…"?,"messageId":"…"?,"sessionId":"…","createdAt":1729…}
//! {"type":"chunk","seq":1,"event":<StreamChunk>}
//! {"type":"end","status":"finished"|"error"|"cancelled","error":{"code","message"}?}
//! ```
//!
//! 约束：TTL [`DEFAULT_TTL`]（24h，过期清理；resume/cancel → 404 `job_not_found`）；
//! 文件数上限 [`DEFAULT_MAX_JOBS`]（超限按 createdAt 从旧到新清，不删活跃 job）；
//! 启动时扫描残留无 end 的 log → 补 `status=error, error.code=job_aborted`
//! （电台重启 job 已死，已落盘 chunk 保留）。
//!
//! SSE 重放/续流（[`JobTail`]）：首帧恒为 meta（不带 seq）；chunk 帧
//! `{"v":1,"seq":n,"event":…}`；`end` 非 finished 时在末尾补一帧
//! `{"v":1,"seq":last+1,"error":{"code","message"}}` 再关流。

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use lw_ai::provider::types::ProviderError;
use lw_ai::ui::StreamChunk;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::fs::{File, OpenOptions};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::{Mutex, mpsc, watch};

/// job id 前缀（`lwjob_` + 16 hex）。
pub const JOB_PREFIX: &str = "lwjob_";
/// job log 保留时长（过期清文件，resume/cancel → 404）。
pub const DEFAULT_TTL: Duration = Duration::from_secs(24 * 60 * 60);
/// job log 文件数上限（超限从旧到新清理，活跃 job 不删）。
pub const DEFAULT_MAX_JOBS: usize = 256;
/// 重启残留无 end 的 log 补记的错误码。
pub const ABORTED_CODE: &str = "job_aborted";
/// 重启残留无 end 的 log 补记的错误描述。
pub const ABORTED_MESSAGE: &str = "station restarted before job finished";

const CLEANUP_INTERVAL: Duration = Duration::from_secs(60);
const TAIL_POLL: Duration = Duration::from_millis(500);

/// 默认 chat-jobs 目录：与元数据文件（`providers.json`）同级的 `chat-jobs/`。
pub fn dir_beside(metadata_file: &str) -> PathBuf {
    let path = Path::new(metadata_file);
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    parent.join("chat-jobs")
}

/// log 头行（也用于 resume/cancel 的 owner 校验）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JobMeta {
    pub job_id: String,
    pub user: String,
    pub provider_ref: String,
    pub model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conversation_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message_id: Option<String>,
    pub session_id: String,
    pub created_at: i64,
}

/// log 尾行的终态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobStatus {
    Finished,
    Error,
    Cancelled,
}

impl JobStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            JobStatus::Finished => "finished",
            JobStatus::Error => "error",
            JobStatus::Cancelled => "cancelled",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JobError {
    pub code: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JobEnd {
    pub status: JobStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<JobError>,
}

/// 一行 log 的解析结果。
#[derive(Debug, Clone)]
pub enum LogRecord {
    Meta(JobMeta),
    Chunk { seq: u64, event: Value },
    End(JobEnd),
}

/// `DELETE`/`cancel` 的结果（供 `ai.rs` 映射 HTTP 响应）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CancelResult {
    NotFound,
    /// `cancelled` / `finished` / `error` / `cancelling`
    Status(&'static str),
}

/// resume 获取 tail 的失败原因（统一 404 `job_not_found`，不泄露存在性）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TailError {
    NotFound,
}

pub fn valid_job_id(id: &str) -> bool {
    let Some(rest) = id.strip_prefix(JOB_PREFIX) else {
        return false;
    };
    !rest.is_empty()
        && rest.len() <= 64
        && rest
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn encode_record(record: &LogRecord) -> String {
    let mut value = match record {
        LogRecord::Meta(meta) => serde_json::to_value(meta).unwrap_or(Value::Null),
        LogRecord::Chunk { seq, event } => {
            json!({ "type": "chunk", "seq": seq, "event": event })
        }
        LogRecord::End(end) => serde_json::to_value(end).unwrap_or(Value::Null),
    };
    if let Some(obj) = value.as_object_mut() {
        match record {
            LogRecord::Meta(_) => {
                obj.insert("type".into(), Value::String("meta".into()));
            }
            LogRecord::End(_) => {
                obj.insert("type".into(), Value::String("end".into()));
            }
            LogRecord::Chunk { .. } => {}
        }
    }
    value.to_string()
}

fn parse_record(line: &str) -> Option<LogRecord> {
    let value: Value = serde_json::from_str(line.trim()).ok()?;
    match value.get("type").and_then(Value::as_str)? {
        "meta" => serde_json::from_value::<JobMeta>(value)
            .ok()
            .map(LogRecord::Meta),
        "chunk" => {
            let seq = value.get("seq").and_then(Value::as_u64)?;
            let event = value.get("event")?.clone();
            Some(LogRecord::Chunk { seq, event })
        }
        "end" => serde_json::from_value::<JobEnd>(value)
            .ok()
            .map(LogRecord::End),
        _ => None,
    }
}

async fn write_line(writer: &mut File, record: &LogRecord) -> std::io::Result<()> {
    let mut bytes = encode_record(record).into_bytes();
    bytes.push(b'\n');
    writer.write_all(&bytes).await?;
    writer.flush().await
}

fn truncate_text(text: &str, max_chars: usize) -> String {
    let mut out: String = text.chars().take(max_chars).collect();
    if text.chars().count() > max_chars {
        out.push('…');
    }
    out
}

/// 运行中的 job 句柄（resume/cancel 通过它通知/唤醒，不直接依赖磁盘轮询）。
pub struct ActiveJob {
    pub meta: JobMeta,
    cancel: watch::Sender<bool>,
    done: watch::Sender<bool>,
    tick: watch::Sender<u64>,
}

impl ActiveJob {
    fn bump(&self) {
        self.tick.send_modify(|v| *v = v.wrapping_add(1));
    }
}

/// 电台侧 job 管理器（每个 `V1Service` 一个，目录 = `<data>/chat-jobs`）。
pub struct JobManager {
    dir: PathBuf,
    ttl: Duration,
    max_jobs: usize,
    active: Mutex<HashMap<String, Arc<ActiveJob>>>,
    last_cleanup: std::sync::Mutex<Option<Instant>>,
}

impl JobManager {
    /// 创建管理器并扫描目录：残留无 end 的 log 补记 `job_aborted`。
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self::with_limits(dir, DEFAULT_TTL, DEFAULT_MAX_JOBS)
    }

    /// 自定义 TTL / 文件数上限（单测用；同样执行启动扫描）。
    pub fn with_limits(dir: impl Into<PathBuf>, ttl: Duration, max_jobs: usize) -> Self {
        let dir = dir.into();
        sweep_startup(&dir);
        Self {
            dir,
            ttl,
            max_jobs,
            active: Mutex::new(HashMap::new()),
            last_cleanup: std::sync::Mutex::new(None),
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn job_path(&self, job_id: &str) -> Option<PathBuf> {
        valid_job_id(job_id).then(|| self.dir.join(format!("{job_id}.jsonl")))
    }

    fn is_expired(&self, meta: &JobMeta) -> bool {
        let ttl_ms = self.ttl.as_millis().min(i64::MAX as u128) as i64;
        now_ms().saturating_sub(meta.created_at) > ttl_ms
    }

    /// 建立 job：写头行 meta、登记活跃、启动后台写手；返回从头（seq 1）读的 live tail。
    ///
    /// `rx` 是上游归一化 chunk 流；连接断开时 drop 的是 HTTP 响应/tail，不是 `rx`。
    pub async fn start_job(
        self: &Arc<Self>,
        meta: JobMeta,
        rx: mpsc::UnboundedReceiver<Result<StreamChunk, ProviderError>>,
    ) -> std::io::Result<JobTail> {
        self.maybe_cleanup().await;
        tokio::fs::create_dir_all(&self.dir).await?;
        let path = self.dir.join(format!("{}.jsonl", meta.job_id));
        let mut writer = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&path)
            .await?;
        if let Err(err) = write_line(&mut writer, &LogRecord::Meta(meta.clone())).await {
            let _ = tokio::fs::remove_file(&path).await;
            return Err(err);
        }
        let reader = match File::open(&path).await {
            Ok(file) => file,
            Err(err) => {
                let _ = tokio::fs::remove_file(&path).await;
                return Err(err);
            }
        };
        let (cancel_tx, _) = watch::channel(false);
        let (done_tx, _) = watch::channel(false);
        let (tick_tx, tick_rx) = watch::channel(0u64);
        let job = Arc::new(ActiveJob {
            meta: meta.clone(),
            cancel: cancel_tx,
            done: done_tx,
            tick: tick_tx,
        });
        self.active
            .lock()
            .await
            .insert(meta.job_id.clone(), job.clone());
        spawn_runner(Arc::clone(self), job, writer, rx);
        Ok(JobTail::new(meta, reader, 1, Some(tick_rx)))
    }

    /// 打开 resume tail：校验 job 存在 / 未过期 / owner，from_seq 起（含）重放并续流。
    pub async fn resume_tail(
        self: &Arc<Self>,
        job_id: &str,
        user: &str,
        from_seq: u64,
    ) -> Result<JobTail, TailError> {
        let Some(path) = self.job_path(job_id) else {
            return Err(TailError::NotFound);
        };
        let Some(meta) = read_meta(&path).await else {
            return Err(TailError::NotFound);
        };
        if meta.job_id != job_id || meta.user != user {
            return Err(TailError::NotFound);
        }
        if self.is_expired(&meta) {
            if !self.active.lock().await.contains_key(job_id) {
                let _ = tokio::fs::remove_file(&path).await;
            }
            return Err(TailError::NotFound);
        }
        let active = self.active.lock().await.get(job_id).cloned();
        let file = File::open(&path).await.map_err(|_| TailError::NotFound)?;
        let tick = active.map(|job| job.tick.subscribe());
        Ok(JobTail::new(meta, file, from_seq.max(1), tick))
    }

    /// 取消 job（owner 校验、幂等）：信号通知后台任务停上游、写 end=cancelled；
    /// 已结束的 job 返回现有终态，不篡改。
    pub async fn cancel(self: &Arc<Self>, job_id: &str, user: &str) -> CancelResult {
        let Some(path) = self.job_path(job_id) else {
            return CancelResult::NotFound;
        };
        let Some(meta) = read_meta(&path).await else {
            return CancelResult::NotFound;
        };
        if meta.job_id != job_id || meta.user != user || self.is_expired(&meta) {
            return CancelResult::NotFound;
        }
        let active = self.active.lock().await.get(job_id).cloned();
        if let Some(job) = active.as_ref() {
            let mut done = job.done.subscribe();
            let _ = job.cancel.send(true);
            let _ = tokio::time::timeout(Duration::from_secs(5), done.wait_for(|v| *v)).await;
        }
        if let Some(end) = read_end(&path).await {
            return CancelResult::Status(end.status.as_str());
        }
        if active.is_some() {
            return CancelResult::Status("cancelling");
        }
        // 无活跃任务且无 end（启动扫描后理论上不存在）：补记 aborted 防悬挂。
        let aborted = JobEnd {
            status: JobStatus::Error,
            error: Some(JobError {
                code: ABORTED_CODE.into(),
                message: ABORTED_MESSAGE.into(),
            }),
        };
        let _ = append_record_async(&path, &LogRecord::End(aborted)).await;
        CancelResult::Status("error")
    }

    async fn maybe_cleanup(self: &Arc<Self>) {
        {
            let mut last = self
                .last_cleanup
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            if let Some(at) = *last {
                if at.elapsed() < CLEANUP_INTERVAL {
                    return;
                }
            }
            *last = Some(Instant::now());
        }
        let active: HashSet<String> = self.active.lock().await.keys().cloned().collect();
        let dir = self.dir.clone();
        let now = now_ms();
        let ttl_ms = self.ttl.as_millis().min(i64::MAX as u128) as i64;
        let max_jobs = self.max_jobs;
        let _ = tokio::task::spawn_blocking(move || {
            cleanup_dir(&dir, now, ttl_ms, max_jobs, &active);
        })
        .await;
    }
}

fn spawn_runner(
    mgr: Arc<JobManager>,
    job: Arc<ActiveJob>,
    mut writer: File,
    mut rx: mpsc::UnboundedReceiver<Result<StreamChunk, ProviderError>>,
) {
    tokio::spawn(async move {
        let mut cancel_rx = job.cancel.subscribe();
        let mut seq = 0u64;
        let mut saw_finish = false;
        let mut cancel_requested = false;
        let end = loop {
            tokio::select! {
                changed = cancel_rx.changed(), if !cancel_requested => {
                    if changed.is_ok() && *cancel_rx.borrow() {
                        cancel_requested = true;
                        // Finish chunk 已落盘 = 生成已完成；此时取消不再改终态。
                        if !saw_finish {
                            break JobEnd { status: JobStatus::Cancelled, error: None };
                        }
                    }
                }
                item = rx.recv() => {
                    match item {
                        Some(Ok(chunk)) => {
                            if matches!(chunk, StreamChunk::Finish { .. }) {
                                saw_finish = true;
                            }
                            seq += 1;
                            let record = LogRecord::Chunk {
                                seq,
                                event: serde_json::to_value(&chunk).unwrap_or(Value::Null),
                            };
                            if write_line(&mut writer, &record).await.is_err() {
                                tracing::warn!(job = %job.meta.job_id, "chat job log write failed");
                                break JobEnd {
                                    status: JobStatus::Error,
                                    error: Some(JobError {
                                        code: "internal".into(),
                                        message: "failed to persist job log".into(),
                                    }),
                                };
                            }
                            job.bump();
                        }
                        Some(Err(err)) => {
                            // 上游中途错误：已落盘 chunk 保留，end 记 error。
                            tracing::warn!(job = %job.meta.job_id, "chat job upstream stream error");
                            break JobEnd {
                                status: JobStatus::Error,
                                error: Some(JobError {
                                    code: "upstream_error".into(),
                                    message: truncate_text(&err.to_string(), 2000),
                                }),
                            };
                        }
                        None => {
                            let status = if cancel_requested && !saw_finish {
                                JobStatus::Cancelled
                            } else {
                                JobStatus::Finished
                            };
                            break JobEnd { status, error: None };
                        }
                    }
                }
            }
        };
        if write_line(&mut writer, &LogRecord::End(end)).await.is_err() {
            tracing::warn!(job = %job.meta.job_id, "chat job end write failed");
        }
        let _ = writer.flush().await;
        job.bump();
        mgr.active.lock().await.remove(&job.meta.job_id);
        let _ = job.done.send(true);
    });
}

/// 一个 job 的 SSE 帧读取器（live / resume / format=json 共用）。
///
/// 直接 tail 磁盘 log 文件（单一事实源）：live 与 resume 走同一路径，
/// 进程内通知（`tick`）唤醒 + 超时兜底轮询。
pub struct JobTail {
    meta: JobMeta,
    file: File,
    raw: Vec<u8>,
    pending: VecDeque<String>,
    from_seq: u64,
    last_seq: u64,
    finished: bool,
    end_status: Option<JobStatus>,
    tick: Option<watch::Receiver<u64>>,
    idle_polls: u8,
}

impl JobTail {
    fn new(meta: JobMeta, file: File, from_seq: u64, tick: Option<watch::Receiver<u64>>) -> Self {
        let from_seq = from_seq.max(1);
        let mut pending = VecDeque::new();
        // 首帧恒为 meta（不带 seq）：旧终端未知 type 跳过；新终端据此绑定 jobId。
        pending.push_back(
            json!({ "v": 1, "event": { "type": "meta", "jobId": meta.job_id } }).to_string(),
        );
        Self {
            meta,
            file,
            raw: Vec::new(),
            pending,
            from_seq,
            last_seq: from_seq - 1,
            finished: false,
            end_status: None,
            tick,
            idle_polls: 0,
        }
    }

    pub fn job_id(&self) -> &str {
        &self.meta.job_id
    }

    /// 下一帧 SSE data（JSON 字符串）；`None` = job 已结束、关流。
    pub async fn next_frame(&mut self) -> Option<String> {
        loop {
            if let Some(frame) = self.pending.pop_front() {
                return Some(frame);
            }
            if self.finished {
                return None;
            }
            // 先记下已见版本再读文件：读后写入的变更不会丢唤醒。
            if let Some(tick) = self.tick.as_mut() {
                tick.borrow_and_update();
            }
            let progressed = self.pump().await;
            if !self.pending.is_empty() || self.finished {
                continue;
            }
            if progressed {
                continue;
            }
            match self.tick.as_mut() {
                Some(tick) => {
                    let _ = tokio::time::timeout(TAIL_POLL, tick.changed()).await;
                }
                None => {
                    // 非活跃 job 且文件无 end：两次空读仍无果即按中断收尾，避免悬挂。
                    tokio::time::sleep(Duration::from_millis(20)).await;
                    self.idle_polls = self.idle_polls.saturating_add(1);
                    if self.idle_polls >= 2 {
                        self.push_error(ABORTED_CODE, "job is not running and has no end record");
                        self.finished = true;
                    }
                }
            }
        }
    }

    /// 调试 `format=json`：把当前已落盘的帧（含 meta）一次取完，不等运行中的 job。
    /// 返回 `(信封数组, 状态)`；状态为 `running` 或终态字符串。
    pub async fn drain_persisted(mut self) -> (Vec<Value>, &'static str) {
        let _ = self.pump().await;
        let mut frames = Vec::new();
        while let Some(frame) = self.pending.pop_front() {
            if let Ok(value) = serde_json::from_str::<Value>(&frame) {
                frames.push(value);
            }
        }
        let status = self
            .end_status
            .map(JobStatus::as_str)
            .unwrap_or("running");
        (frames, status)
    }

    async fn pump(&mut self) -> bool {
        let mut tmp = [0u8; 16384];
        let mut total = 0usize;
        loop {
            match self.file.read(&mut tmp).await {
                Ok(0) => break,
                Ok(n) => {
                    total += n;
                    self.raw.extend_from_slice(&tmp[..n]);
                }
                Err(err) => {
                    tracing::debug!("chat job tail read error: {err}");
                    self.finished = true;
                    return false;
                }
            }
        }
        if total == 0 {
            return false;
        }
        // 只切以 \n 结尾的完整行；半行留到下次。
        let mut start = 0usize;
        let mut lines: Vec<String> = Vec::new();
        for index in 0..self.raw.len() {
            if self.raw[index] == b'\n' {
                if let Ok(text) = std::str::from_utf8(&self.raw[start..index]) {
                    let trimmed = text.trim();
                    if !trimmed.is_empty() {
                        lines.push(trimmed.to_string());
                    }
                }
                start = index + 1;
            }
        }
        if start > 0 {
            self.raw.drain(..start);
        }
        for line in lines {
            self.handle_line(&line);
            if self.finished {
                break;
            }
        }
        true
    }

    fn handle_line(&mut self, line: &str) {
        match parse_record(line) {
            Some(LogRecord::Meta(_)) => {}
            Some(LogRecord::Chunk { seq, event }) => {
                if seq < self.from_seq {
                    return;
                }
                self.last_seq = self.last_seq.max(seq);
                let frame = json!({ "v": 1, "seq": seq, "event": event });
                self.pending.push_back(frame.to_string());
            }
            Some(LogRecord::End(end)) => {
                self.finished = true;
                self.end_status = Some(end.status);
                match end.status {
                    JobStatus::Finished => {}
                    JobStatus::Cancelled => {
                        self.push_error("cancelled", "generation cancelled by client");
                    }
                    JobStatus::Error => {
                        let (code, message) = match end.error {
                            Some(err) => (err.code, err.message),
                            None => ("upstream_error".to_string(), "generation failed".to_string()),
                        };
                        self.push_error(&code, &message);
                    }
                }
            }
            None => {}
        }
    }

    fn push_error(&mut self, code: &str, message: &str) {
        self.last_seq = self.last_seq.saturating_add(1);
        let frame = json!({
            "v": 1,
            "seq": self.last_seq,
            "error": { "code": code, "message": message },
        });
        self.pending.push_back(frame.to_string());
    }
}

// ---------------------------------------------------------------------------
// 磁盘辅助
// ---------------------------------------------------------------------------

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// 读首条非空行（上限 256 KiB，防畸形大文件）。
async fn read_first_line(path: &Path) -> Option<String> {
    let mut file = File::open(path).await.ok()?;
    let mut buf = Vec::new();
    let mut tmp = [0u8; 2048];
    loop {
        let n = file.read(&mut tmp).await.ok()?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&tmp[..n]);
        if buf.contains(&b'\n') || buf.len() > 256 * 1024 {
            break;
        }
    }
    let text = String::from_utf8_lossy(&buf);
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(str::to_string)
}

async fn read_meta(path: &Path) -> Option<JobMeta> {
    let line = read_first_line(path).await?;
    match parse_record(&line) {
        Some(LogRecord::Meta(meta)) => Some(meta),
        _ => None,
    }
}

/// 扫描整份 log，返回最后一个 End 记录。
async fn read_end(path: &Path) -> Option<JobEnd> {
    let file = File::open(path).await.ok()?;
    let mut reader = tokio::io::BufReader::new(file);
    let mut line = String::new();
    let mut last = None;
    loop {
        line.clear();
        match tokio::io::AsyncBufReadExt::read_line(&mut reader, &mut line).await {
            Ok(0) | Err(_) => break,
            Ok(_) => {
                if let Some(LogRecord::End(end)) = parse_record(line.trim()) {
                    last = Some(end);
                }
            }
        }
    }
    last
}

/// 追加前确保旧文件以换行收尾（崩溃可能留下半行，避免把新记录粘到半行上）。
async fn ensure_newline_async(file: &mut File) -> std::io::Result<()> {
    use tokio::io::AsyncSeekExt;
    let len = file.metadata().await?.len();
    if len == 0 {
        return Ok(());
    }
    file.seek(std::io::SeekFrom::Start(len - 1)).await?;
    let mut last = [0u8; 1];
    file.read_exact(&mut last).await?;
    if last[0] != b'\n' {
        file.seek(std::io::SeekFrom::End(0)).await?;
        file.write_all(b"\n").await?;
    }
    Ok(())
}

async fn append_record_async(path: &Path, record: &LogRecord) -> std::io::Result<()> {
    let mut file = OpenOptions::new()
        .append(true)
        .read(true)
        .open(path)
        .await?;
    ensure_newline_async(&mut file).await?;
    write_line(&mut file, record).await
}

fn read_meta_sync(path: &Path) -> Option<JobMeta> {
    use std::io::BufRead;
    let file = std::fs::File::open(path).ok()?;
    let mut reader = std::io::BufReader::new(file);
    let mut line = String::new();
    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => return None,
            Ok(_) => {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                return match parse_record(trimmed) {
                    Some(LogRecord::Meta(meta)) => Some(meta),
                    _ => None,
                };
            }
        }
    }
}

fn mtime_ms(path: &Path) -> i64 {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_millis() as i64)
}

fn last_record_sync(path: &Path) -> Option<LogRecord> {
    use std::io::BufRead;
    let file = std::fs::File::open(path).ok()?;
    let reader = std::io::BufReader::new(file);
    let mut last = None;
    for line in reader.lines().map_while(Result::ok) {
        if let Some(record) = parse_record(line.trim()) {
            last = Some(record);
        }
    }
    last
}

fn ensure_newline_sync(file: &mut std::fs::File) -> std::io::Result<()> {
    use std::io::{Read, Seek, SeekFrom, Write};
    let len = file.metadata()?.len();
    if len == 0 {
        return Ok(());
    }
    file.seek(SeekFrom::Start(len - 1))?;
    let mut last = [0u8; 1];
    file.read_exact(&mut last)?;
    if last[0] != b'\n' {
        file.seek(SeekFrom::End(0))?;
        file.write_all(b"\n")?;
    }
    Ok(())
}

fn append_record_sync(path: &Path, record: &LogRecord) -> std::io::Result<()> {
    use std::io::Write;
    let mut bytes = encode_record(record).into_bytes();
    bytes.push(b'\n');
    let mut file = std::fs::OpenOptions::new()
        .append(true)
        .read(true)
        .open(path)?;
    ensure_newline_sync(&mut file)?;
    file.write_all(&bytes)?;
    file.flush()
}

/// 启动扫描：残留无 end 的 job log 补记 `status=error, error.code=job_aborted`。
fn sweep_startup(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut marked = 0usize;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("jsonl") {
            continue;
        }
        let Some(job_id) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if !valid_job_id(job_id) || read_meta_sync(&path).is_none() {
            continue;
        }
        if matches!(last_record_sync(&path), Some(LogRecord::End(_))) {
            continue;
        }
        let end = JobEnd {
            status: JobStatus::Error,
            error: Some(JobError {
                code: ABORTED_CODE.into(),
                message: ABORTED_MESSAGE.into(),
            }),
        };
        if append_record_sync(&path, &LogRecord::End(end)).is_ok() {
            marked += 1;
        }
    }
    if marked > 0 {
        tracing::info!("chat jobs sweep: marked {marked} unfinished job(s) as aborted");
    }
}

/// 清理过期文件 + 文件数超限时从旧到新删（活跃 job 不删）。
fn cleanup_dir(
    dir: &Path,
    now_ms: i64,
    ttl_ms: i64,
    max_jobs: usize,
    active: &HashSet<String>,
) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut kept: Vec<(i64, String)> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("jsonl") {
            continue;
        }
        let Some(job_id) = path
            .file_stem()
            .and_then(|s| s.to_str())
            .map(str::to_string)
        else {
            continue;
        };
        if !valid_job_id(&job_id) {
            continue;
        }
        if active.contains(&job_id) {
            kept.push((i64::MAX, job_id));
            continue;
        }
        let created = read_meta_sync(&path)
            .map(|meta| meta.created_at)
            .unwrap_or_else(|| mtime_ms(&path));
        if now_ms.saturating_sub(created) > ttl_ms {
            let _ = std::fs::remove_file(&path);
            continue;
        }
        kept.push((created, job_id));
    }
    if kept.len() <= max_jobs {
        return;
    }
    kept.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    let mut excess = kept.len() - max_jobs;
    for (created, job_id) in kept {
        if excess == 0 {
            break;
        }
        if created == i64::MAX || active.contains(&job_id) {
            continue;
        }
        if std::fs::remove_file(dir.join(format!("{job_id}.jsonl"))).is_ok() {
            excess -= 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn job_id_and_dir_helpers() {
        assert!(valid_job_id("lwjob_0123456789abcdef"));
        assert!(valid_job_id("lwjob_a-b_C"));
        assert!(!valid_job_id("lwjob_"));
        assert!(!valid_job_id("job_123"));
        assert!(!valid_job_id("lwjob_../etc"));
        assert!(!valid_job_id("lwjob_a/b"));
        assert_eq!(dir_beside("providers.json"), PathBuf::from("./chat-jobs"));
        assert_eq!(
            dir_beside("/var/lib/longwave-station/providers.json"),
            PathBuf::from("/var/lib/longwave-station/chat-jobs")
        );
    }

    #[test]
    fn record_roundtrip() {
        let meta = JobMeta {
            job_id: "lwjob_0123456789abcdef".into(),
            user: "alice".into(),
            provider_ref: "prov_1".into(),
            model: "mock-model".into(),
            conversation_id: Some("conv-1".into()),
            message_id: None,
            session_id: "sess-1".into(),
            created_at: 1_700_000_000_000,
        };
        let line = encode_record(&LogRecord::Meta(meta.clone()));
        assert!(line.contains("\"type\":\"meta\""));
        assert!(!line.contains("messageId"));
        match parse_record(&line) {
            Some(LogRecord::Meta(parsed)) => {
                assert_eq!(parsed.job_id, meta.job_id);
                assert_eq!(parsed.conversation_id.as_deref(), Some("conv-1"));
                assert_eq!(parsed.message_id, None);
                assert_eq!(parsed.created_at, meta.created_at);
            }
            other => panic!("unexpected {other:?}"),
        }

        let chunk = LogRecord::Chunk {
            seq: 3,
            event: json!({"type": "text_delta", "id": "t1", "text": "hi", "metadata": null}),
        };
        match parse_record(&encode_record(&chunk)) {
            Some(LogRecord::Chunk { seq, event }) => {
                assert_eq!(seq, 3);
                assert_eq!(event["type"], "text_delta");
                assert_eq!(event["text"], "hi");
            }
            other => panic!("unexpected {other:?}"),
        }

        for (status, text) in [
            (JobStatus::Finished, "finished"),
            (JobStatus::Error, "error"),
            (JobStatus::Cancelled, "cancelled"),
        ] {
            let end = JobEnd {
                status,
                error: None,
            };
            let line = encode_record(&LogRecord::End(end));
            assert!(line.contains(text), "{line}");
            match parse_record(&line) {
                Some(LogRecord::End(parsed)) => assert_eq!(parsed.status, status),
                other => panic!("unexpected {other:?}"),
            }
        }
        let with_err = LogRecord::End(JobEnd {
            status: JobStatus::Error,
            error: Some(JobError {
                code: "job_aborted".into(),
                message: "boo".into(),
            }),
        });
        match parse_record(&encode_record(&with_err)) {
            Some(LogRecord::End(parsed)) => {
                assert_eq!(parsed.error.unwrap().code, "job_aborted");
            }
            other => panic!("unexpected {other:?}"),
        }
        assert!(parse_record("not json").is_none());
        assert!(parse_record(r#"{"type":"weird"}"#).is_none());
    }

    #[test]
    fn cleanup_removes_expired_and_oldest_but_keeps_active() {
        let dir = tempfile::tempdir().unwrap();
        let write_job = |id: &str, created: i64| {
            let meta = JobMeta {
                job_id: id.into(),
                user: "alice".into(),
                provider_ref: "prov_1".into(),
                model: "m".into(),
                conversation_id: None,
                message_id: None,
                session_id: "s".into(),
                created_at: created,
            };
            std::fs::write(
                dir.path().join(format!("{id}.jsonl")),
                encode_record(&LogRecord::Meta(meta)) + "\n",
            )
            .unwrap();
        };
        let now = 1_800_000_000_000i64;
        let ttl = 60_000i64;
        write_job("lwjob_expired000000001", now - ttl - 1);
        write_job("lwjob_old0000000000002", now - 50_000);
        write_job("lwjob_mid0000000000003", now - 40_000);
        write_job("lwjob_new0000000000004", now - 30_000);
        write_job("lwjob_active000000005", now - 90_000);
        let mut active = HashSet::new();
        active.insert("lwjob_active000000005".to_string());

        cleanup_dir(dir.path(), now, ttl, 3, &active);

        assert!(!dir.path().join("lwjob_expired000000001.jsonl").exists());
        // 上限 3：expired 已删后剩 4 条（含 active），删最旧的 old，保留 mid/new/active
        assert!(!dir.path().join("lwjob_old0000000000002.jsonl").exists());
        assert!(dir.path().join("lwjob_mid0000000000003.jsonl").exists());
        assert!(dir.path().join("lwjob_new0000000000004.jsonl").exists());
        assert!(dir.path().join("lwjob_active000000005.jsonl").exists());
    }
}
