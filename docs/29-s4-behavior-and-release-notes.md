# #29 S4 文档包：行为矩阵 / 发布描述草稿 / TTL 评估 / S3③ 范围评估

> 2026-12-19 深夜，千问。配套 docs/29-p1-kickoff-design.md（冻结版 v1.0）。
> 措辞纪律：不夸大，测试覆盖边界写明。

## 一、行为矩阵（#29 修复后）

| 场景 | 电台模式（stationConfig 启用） | ONLY 模式（无电台） |
|---|---|---|
| 生成中途关终端/杀进程 | 电台脱管续跑（chunk log 落盘）；重启后启动扫描 resume 补全（from_seq=1 全量重放 + tail 实时续流）；补全后 finishedAt 置位、resumeFailed 清除、全文在场 | 无电台无 job：回复保持截断（finishedAt=null、无 jobId）；界面显示「已中断」标（无原因——直连中断无终态查询渠道） |
| app 活着网络断/电台重启 | agent 自动重试（with_retry）：电台恢复 → 新 job 跑完回复救回；重试耗尽 → fail_turn，消息保持中断（有 jobId）→ 下次启动 resume 补终态 | 自动重试：成功或 fail_turn 截断（无 jobId，「已中断」标无原因） |
| 用户点停止 | stop_generation → cancel 端点 → 电台立刻停上游；纯文本生成消息不 wrap（finishedAt=null + jobId）→ 重启 resume 到 cancelled 帧 → resumeFailed=cancelled「已中断」标；带 pending 工具的消息被 wrap（finishedAt 置位，无标） | 仅本地取消（无电台可取消）；消息同上两种形态 |
| 电台重启（job 在跑） | 启动 sweep 标 job_aborted；app 重启 resume → job_aborted 帧 → resumeFailed=job_aborted 标 | 不适用 |
| job log 被删/过期（TTL 24h/256 上限） | resume → 404 job_not_found（三态不分辨防探测）→ resumeFailed=job_not_found 标 | 不适用 |

**徽标显示规则**（web-ui ChatMessageInterruptedRow）：ASSISTANT + 无 finishedAt +
非流式中 → 「已中断」（CircleAlert 琥珀）+ resumeFailed 原因（有则显示，无则仅标）。
生成中（loading）不显示；补全成功（有 finishedAt）不显示。android 走 WebView 自动覆盖。

**终态语义**（合约，大肥鱼冻结）：finished → 清标补全；cancelled / job_aborted /
upstream_error / job_not_found → 保持「已中断」+ metadata.resumeFailed 原因（终态
不重试）；Transport（开流失败/流中途断）→ 不标记不落库，下次启动重试。

## 二、发布描述草稿

### 电台（下一版；版本号 Buliugu 定；⚠️ 1.2.2 不含）
- 生成脱管 job：终端断连后生成继续跑完并持久化（chunk log，TTL 24h/256 上限）
- resume 端点：SSE replay+tail 全量/增量重放（首帧 meta jobId）
- cancel 端点：立刻中止上游（停止烧 token），幂等
- owner 校验 + 启动 sweep（重启残留 job 标 job_aborted）

### 终端 1.9.14（预计；含 #30/#31 修复）
- 中断回复补全：生成中途关终端 → 重开时完整回复在场（启动扫描 + resume 重放折叠）
- 「已中断+原因」徽标：补全失败/取消/中止/过期的消息明示终态原因
- 停止生成/重新生成联动电台 cancel（止住脱管烧 token）
- 流式落盘检查点（jobId 即时 + 750ms 周期）：杀进程不丢断点
- 与自动重试互补：app 死 → resume 补全；app 活网络断 → 自动重试救回

### 测试覆盖边界（照实写）
- e2e：WSL 临时实例（S1 二进制 3ac265d1…）+ 13P 真机四场景全谱验实
  （杀 app 补全 / 停止 cancel / 电台重启 aborted / 404）
- NAS 生产环境：待下一版电台部署后日常真机复验（#29 工单届时闭环）

## 三、TTL 配置评估（S4 项）

- 现状：TTL 24h + 256 条上限，硬编码在 station jobs.rs（S1，大肥鱼）。
- 建议：station.json 加可选字段 `jobTtlHours`（默认 24）/ `jobMaxEntries`
  （默认 256），启动读取；终端零感知（resume 404 处理已覆盖过期场景）。
- 归属：电台侧 → 大肥鱼（下一版电台顺带）；不进 1.9.14。
- 优先级：低——单用户 NAS 场景 24h/256 合理；多用户/大流量需求出现再做。

## 四、S3③（对话对象写入 dav）范围评估

- 现状：LiveSync 已做终端↔dav 的会话同步（SyncEngine，conversations + files）。
- S3③ 增量（待议）：电台把已完成生成**直接**写 dav（source-of-truth 愿景——
  生成权威在电台侧，终端只是视图），或 dav 作为启动读取源/多终端一致性源。
- 开放问题：① 谁写（电台写 vs 终端写电台仍走 LiveSync）② 冲突合并语义
  （终端本地编辑 vs 电台权威）③ 与 LiveSync 是替代还是共存 ④ 离线终端的
  补全路径。
- 工作量：大（设计文档 + 实现 + 双端 e2e，估 1-2 天起）——**明天与大肥鱼
  议归属后再动**（千问评估，大肥鱼领设计或共设）。
