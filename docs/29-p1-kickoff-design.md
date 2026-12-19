# #29 / P1 设计文档（最终冻结版 v1.0，2026-12-19）

> 工单 #29（Buliugu）：模型回复过程中关闭长波终端会导致输出内容截断/停止。
> ONLY 模式下可理解，但制作配套的长波电台就是为了解决这个问题——
> 关闭终端后应有电台持续监听，而不是直接截断。
>
> 沿革：v0.1 草案（千问，12-19 上午，开放问题 1-4 待确认）→ 大肥鱼 Q1–Q4 回复
> + 三处补充（12-19 17:24）→ 合约冻结（17:34）+ 对测细节补充（18:06）→ 本版。
> 旧版「倾向 JSON 数组 resume / 分工待确认 / 开放问题」全部作废，以本版为准。

## 落地状态（2026-12-19 深夜更新，千问）

| 切片 | 状态 | 证据 |
|---|---|---|
| S1 电台侧 | ✅ 完成 | `36c57af`（origin/main）；大肥鱼 10 测绿；e2e 实例冒烟过 |
| S2 终端侧 | ✅ 完成 | `eafa667`（复核通过 + 已推）+ `d3a7f5e`（烟测） |
| e2e 全谱 | ✅ 完成 | 13P 真机 + WSL 实例四场景：杀 app 补全 / 停止 cancel / 电台重启 aborted / 404，四终态全验实（明细 NEXT_STEPS） |
| S3① UI 已中断标 | ✅ 完成待复核 | `5d5bdc5`；13P 已装，API 实核 5 条 job 消息 metadata（3 条 resumeFailed = 徽标目标） |
| S3② 并发收口 | ✅ 完成待复核 | `5d5bdc5`（同上）；resume 回写 session-aware |
| S4 文档 | ✅ 完成待复核 | `449ba8e`（docs/29-s4-behavior-and-release-notes.md） |
| S3③ 对话对象写 dav | ⏸ 归属待议 | 范围评估 + 设计案 = S4 文档 §四；明天与大肥鱼议 |
| 发布 | ⏳ 待 | 下一版电台（含 S1，版本号 Buliugu 定）+ 终端 1.9.14（含 S2/S3 + #30/#31）；发布后 Buliugu 日常真机亲测 → #29 闭环 |

**待复核推送**：`6b00bb2`（e2e 记录）/ `5d5bdc5`（S3①②）/ `449ba8e`（S4）三个
本地 commit——大肥鱼明日复核后一并推 origin/main（付费额度，非急不扰）。

## 目标（#29 闭环判据）

生成中途关终端 → 电台把生成跑完并持久化 → 终端重开后完整回复在场
（无截断、无半截消息）。ONLY 模式（无电台）行为不变。

## 架构：电台拥有生成（station-as-source-of-truth 的第一片）

### 电台侧（S1，大肥鱼，commit 36c57af）

- **脱管生成 job**：`/v1/chat/stream` 的生成任务不绑定连接生命周期——终端断开
  （关 app/杀进程/网络断），电台继续读上游流并写 chunk log。
- **chunk log**：`<data>/chat-jobs/<job_id>.jsonl`（与 providers.json 同级，不进
  dav）：
  - 头行 `{"type":"meta","jobId","user","providerRef","model","conversationId?","messageId?","sessionId?","createdAt"}`
  - chunk 行 `{"type":"chunk","seq":n,"event":<StreamChunk>}`（seq 从 1 起）
  - 尾行 `{"type":"end","status":"finished"|"error"|"cancelled","error"?}`
- **首帧 meta**：`{"v":1,"event":{"type":"meta","jobId":"lwjob_…"}}`（**不带 seq**）；
  响应头 `X-LW-Job-Id` 同值（旧终端忽略，调试/curl 方便）。
- **resume**：`GET /v1/chat/resume?job_id=&from_seq=`（Bearer；from_seq = 起始
  seq、**含 N**、缺省 1）。SSE replay+tail：首帧恒 meta；重放 log 里 seq>=from_seq
  的 chunk；job 未完续实时 tail 到结束。终态：finished → 重放到 Finish chunk 后
  直接关流（无额外帧）；cancelled/error/aborted → 重放完已有 chunk 后补一帧
  `{"v":1,"seq":last_chunk_seq+1,"error":{"code":"cancelled"|"upstream_error"|"job_aborted","message":"…"}}`
  （**无 event 字段**）再关流。404 `{"error":{"code":"job_not_found"}}`（过期/
  非本人/不存在三态不分辨，防探测）。
- **cancel**：`POST /v1/chat/jobs/{job_id}/cancel`（Bearer + owner 校验；幂等：
  已结束返回现状不篡改；status 可能短暂 `cancelling` → 视同受理，以随后终态为准；
  404 job_not_found）。取消只截断后续 chunk，已落 log 的保留。
- **owner 校验**：meta 头行存 user；resume/cancel 必须与 token user 一致。
- **TTL**：24h + 256 上限清理；电台重启后残留无 end 的 log → resume 重放已有
  chunk 后标 `job_aborted`。
- **请求体可选字段**：`conversationId`/`messageId`（camelCase、≤200 字符、无控制
  字符、空串视同省略）。
- **调试**：`&format=json` → 只给已落盘快照（不等运行中 job）。
- 实现：`station/crates/station-server/src/jobs.rs` + `ai.rs` 路由；
  `tests/chat_jobs.rs` 10 例 + `ai_proxy` 8 例更新。
- **vendor 联动**：`vendor/lw-ai/src/provider/openai/client.rs` 流读取循环改
  `tokio::select! { biased; _ = tx.closed() => return, next = stream.next() }`
  （下游丢 rx → 立即中止上游连接）；terminal 已镜像同步（hash 逐字节一致）。

### 终端侧（S2，千问）

- **UIMessage.metadata**：`{"jobId","partsFrom"}`（`skip_serializing_if`，旧
  fixture round-trip 零影响）。
- **jobId 捕获**：agent `stream_step` 捕获 Meta 帧 → 落消息 metadata（多步工具轮
  最新 jobId 胜；`partsFrom` = 该 step 起始 part 数）。
- **messageId**：`TurnHooks.prepare_step` 取尾部 assistant id（agent 先造/pop
  assistant 再调 prepare_step，step_messages 末位恒 assistant——无需预置占位）。
- **流式落盘检查点**（复核修正①）：jobId 变化 → 立即 `session.flush`；另有 750ms
  周期检查点（仅电台模式，jobId 到达后启用）——杀进程时 `{jobId, partsFrom}` +
  断点残尾在盘上，resume 有候选可扫。
- **启动扫描**：station 模式 detached 任务全库扫 → 未完成 assistant（finishedAt=
  null）+ jobId + 未标 resumeFailed → `resume from_seq=1` 全量重放 → 按 partsFrom
  保留前序 step parts、本 step 从零折叠（handler Finish 分支自动置 finished_at +
  合并 Usage）→ 回写 + bump updated_at。
- **终态语义**（复核修正②）：finished → 清标；SSE error 帧（Http：cancelled/
  job_aborted/upstream_error）与 404 job_not_found → `metadata.resumeFailed` 标记
  + 落库（终态不重试）；Transport（开流失败/流中途断开）→ 不标记不落库，下次
  启动重试（Wi-Fi 抖动不永久截断还可补全的回复）。
- **cancel 接线**：`stop_generation` / `regenerate_at_message` → `pending_job_id`
  （当前分支路径最后一条未完成 assistant 带 jobId）→ `spawn_station_cancel`
  （best-effort detached；404 = job 已不在视同成功）。`edit_message` 仅改 parts
  无重生成语义，不接。
- **已知边界（S3 收口）**：启动扫描直写 db，用户抢先打开该会话时 session flush
  可能覆盖 resume 结果（窗口极小，被覆盖下次启动重扫重补）；stop 在 meta 到达前
  的窗口无法 cancel（known race，不阻塞）。

## 切片状态

| 切片 | 内容 | 状态 |
|---|---|---|
| S1 | 电台脱管 job + chunk log + resume/cancel + 单测 | ✅ 36c57af（10 例绿） |
| S2 | 终端 jobId 捕获 + 落盘检查点 + 启动扫描补全 + cancel 接线 | ✅ 复核修正已落，待复核再确认 → e2e |
| e2e | WSL 临时实例：生成中途杀 app → 重启 → 验补全/取消/终态 | 待约（大肥鱼实例已备 3ac265d1…） |
| S3 | 对话对象写入 dav（source-of-truth 愿景 feeding）+ 并发边界收口 + UI「已中断」标 | 待排期 |
| S4 | 打磨：TTL 配置、ONLY 模式文档、发布描述、工单闭环 | 待排期 |

## 版本边界

- 终端侧随 **1.9.14**；电台侧随**下一版电台**（1.2.2 不含，同 #30 v2 边界）。
- resume/cancel = 协议 additive（X-LW-Protocol 保持 1）：旧终端不调用即零影响；
  meta 首帧旧终端 decode_envelope 按未知 type 跳过（已核）。

## 测试计划

- 电台单测：`tests/chat_jobs.rs` 10 例（断连后台跑完、resume 重放/实时续流、
  cancel 停上游+幂等、owner 404、过期/重启 aborted、json 快照、字段校验、半行修复）。
- 终端单测：lw-ai 6 例（meta serde roundtrip / decode_envelope 无 seq 不推进水位 /
  chat_body 字段带与空串省略 ×2 / agent meta 落 metadata 不进 parts / 多步最新
  jobId 胜 + partsFrom）+ lw-core 8 例（候选扫描五形态 / 前序 parts 保留+清标 /
  error 帧断点保留+resumeFailed / Transport 可重试不标记 / 404 与传输错误分类 /
  脚本流折叠 / pending_job_id / 杀进程前落盘）。
- e2e：WSL 临时实例（大肥鱼 S1 二进制）——生成中途杀 app → 重启 → 补全（finished
  清标）/ cancelled·aborted 保「已中断」+ 原因 / 404 终态 / 停止生成 → 电台停上游。
