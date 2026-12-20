# #29 S4 文档包：行为矩阵 / 发布描述草稿 / TTL 评估 / S3③ 范围评估

> 2026-12-19 深夜，千问。配套 docs/29-p1-kickoff-design.md（冻结版 v1.0）。
> 措辞纪律：不夸大，测试覆盖边界写明。

## 一、行为矩阵（#29 修复后）

| 场景 | 电台模式（stationConfig 启用） | ONLY 模式（无电台） |
|---|---|---|
| 生成中途关终端/杀进程 | 电台脱管续跑（chunk log 落盘）；重启后启动扫描 resume 补全（from_seq=1 全量重放 + tail 实时续流）；补全后 finishedAt 置位、resumeFailed 清除、全文在场 | 无电台无 job：无 jobId → `resume_flush_job` 恒 None、750ms 检查点 flush 不启动（chat.rs L1048-1061）；杀进程时内存半截回复**不落盘即丢**，db 通常不留本轮 assistant 半段 → **不出现「已中断」标**（徽标前提 = db 有无 finishedAt 的 ASSISTANT），亦无可 resume 的截断（大肥鱼 12-20 复核订正） |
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

## 四、S3③（对话对象写入 dav）范围评估 + 设计案（明天议归属用）

### 现状

LiveSync（SyncEngine）已做终端↔dav 的会话同步（manifest 收敛 + 隔离区，#8 时代
架构）。生成权威仍在终端侧：station 模式下生成请求经电台，但会话对象由终端写
db + LiveSync 推 dav。job log 在电台本地盘（不进 dav）——**原终端永不回来 →
dav 上永远没有那条完整回复**（resume 只救「死掉的那台终端」）。

### 三条路线

**A. 电台直写 dav（完成回复对象）**
- 形态：job finished 后电台把最终助手消息写成 dav 对象（job log 头行已有
  conversationId/messageId——S2 已随请求带上，键现成）。
- 优点：生成权威=dav；原终端不回来其他终端也拿得到全文；与 job log 松耦合。
- 复杂点：① 电台要 dav 写权限（现在只有挂载/读，写是新面）② 对象 schema：
  复用 LiveSync 会话 schema 会碰终端写路径；**新建对象类型**（station-completed
  message）更干净 ③ 双写来源收敛（终端 vs 电台）④ 终端本地编辑冲突。
- 工作量：中大，2-3 天含双端 e2e。

**B. dav 作启动读取源（终端启动拉 dav）**
- 形态：LiveSync 现状已覆盖大半；增量只剩冲突语义细化。
- 缺点：生成权威仍在终端——「关终端电台续跑」场景会话对象还是要等终端回来写
  （resume 补全 = 就是这个，S2 已实现）——S3③ 增量很小，不算 source-of-truth。
- 结论：≈ 现状精修，排除。

**C. 混合「补缺不覆盖」（我的倾向，A-lite 分期）**
- **Phase 1（小步）**：电台**总是**写「station-completed 完成对象」（新对象
  类型，additive）；终端 LiveSync 收敛规则 = **终端写过（本地消息有内容 =
  resume 补全过）→ 忽略 station 对象；本地缺失（终端没回来）→ 采纳**。
  冲突面收敛到「只补缺、不覆盖」一条规则，最简。
- **Phase 2（视需求）**：终端编辑迁移电台 API（电台写一切会话变更）= 真
  source-of-truth——大工程，按需求再议。
- 优点：Phase 1 核心价值立得（原终端不回来全文可达）；收敛语义最简；不动
  现有 LiveSync 写路径。
- 缺点：Phase 1 仍双写来源（补缺语义可控）；电台 dav 写路径仍是新面。
- 工作量：Phase 1 中，1.5-2 天含双端 e2e。

### 开放问题初答（明天议）

| # | 问题 | 初答（C 案下） |
|---|---|---|
| ① | 谁写 | Phase 1 双写来源（终端会话对象 + 电台完成对象），「补缺不覆盖」收敛；Phase 2 视需求迁电台权威 |
| ② | 冲突语义 | 终端编辑只作用本地写的消息；station 完成对象 Phase 1 只读（编辑 = 新分支，复杂不做） |
| ③ | LiveSync 替代/共存 | 共存（LiveSync 管终端写；station 对象新类型 + 新收敛规则） |
| ④ | 离线终端补全 | 正是 Phase 1 核心价值：原终端离线 → 其他终端经 LiveSync 拿 station 完成对象 |

### 归属建议 + 工作量

- 电台侧（完成对象生成 + dav 写）= 大肥鱼（电台地盘）；终端侧收敛（补缺规则）
  = 千问——或反向，明天定。
- Phase 1：1.5-2 天（双端）+ e2e；Phase 2 另评估（大）。
- 前置依赖：无（S2 的 conversationId/messageId 已就位；job log 终态已含全文）。
