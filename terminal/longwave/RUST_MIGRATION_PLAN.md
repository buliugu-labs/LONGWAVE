# Longwave 后端 Rust 化迁移计划

日期：2026-11-30 决策人：用户 拍板记录：
1. **自立门户**：磁盘格式不兼容 Android RikkaHub（弃 DataStore protobuf / Room 迁移史），
   Longwave 用干净的 SQLite v1 schema + 单文件 JSON settings；老桌面数据走一次性导入器。
2. **beta 功能裁剪**：只砍 MCP 工具（search / document / memory 保留在路线图上）。
3. **跳过 Tauri 壳先行**：直接干 Rust 后端；壳（Tauri）在 P2 之后接入，sidecar 概念不变
   （届时从 Kotlin 换成 `longwave-server.exe`，`LONGWAVE_PORT=` stdout 握手行已两边一致）。

## 兼容性靶子（重要）

前端仍是现有 web-ui（58 个端点），所以 **HTTP API 的 JSON 契约必须对齐 Kotlin 现网行为**，
即使磁盘格式自立门户。靶子材料：`tests/fixtures/kotlin/`（从真机后端录制的 golden fixture：
SSE events 流、conversations_paged、folders、desktop-state、auth 错误形状）。
开发循环：fixture 对拍测试 → 逐端点收敛。

## 面积盘点（2026-11-30 完成）

- 桌面链 Kotlin ≈ 33.5k 行：web 3.0k（64 端点，薄）+ core 18.8k + ai 11.7k。
- 14 张 Room 表 / ~87 列 / 14 个 JSON-in-TEXT 列；FTS5 trigram 为手写 SQL（可平移）。
- Settings 树 ≈ 150-200 字段（含 Assistant×37 字段、Provider 多态 5 变体）。
- ai：OpenAI(ChatCompletions+Responses)/Google/Claude 三套 SSE 流解码 + UIMessage 合并状态机
  （StreamChunkHandler 431 行，重写难点）+ AgentLoop 工具循环。
- web-ui 不调用的 6 个端点直接不实现。

## 阶段

| 阶段 | 内容 | 验收 |
|---|---|---|
| **M1** ✅ | workspace 骨架：axum + 静态托管 + settings store（Value 透传）+ /api/events + desktop-state + 错误包络 | cargo test 绿 + 手动冒烟 |
| **M2** ✅ | SQLite v1 schema + 老库一次性导入器（Room JSON blobs → Longwave 表）+ conversations/paged、folders | paged 响应与真机 fixture **字节级一致**；导入 17 会话/312 节点 blob 字节级透传测试 |
| **M2.5** ✅ | 老 DataStore pb → API 字段名迁移表（SETTINGS_KEY_MAP）+ settings 树与现网快照恒等测试 | `migrated == settings_snapshot.json`（serde_json::Value 精确相等） |
| **M3** ✅ | providers/assistants 树操作端点全集（16 个）+ SettingsNormalization 移植 + nest(/api) 命名空间隔离 | 10 个对拍测试全绿（真机探针钉死的错误文案/状态码逐字断言）；SSE key 顺序保留待办（语义无差） |
| **M4** | lw-ai：OpenAI 兼容流式 + UIMessage Rust 模型 + StreamChunkHandler 移植 + AgentLoop(无 MCP) + 会话 stream SSE + 消息端点 | 真实 provider 发收消息 |
| **M5** | transformers 核心 / files 上传下载 / JWT auth / title 生成 / memory | web-ui 全功能除 MCP/document |
| **M6** | document 解析、search 服务商（挑常用 3~5 家）、backup zip、LiveSync(WebDAV) | 对齐现桌面版 |
| **M7** | 删 Kotlin sidecar；Tauri 壳接 `longwave-server.exe` | Longwave beta |

## M2/M2.5 踩坑记录（写下来防止复犯）

- **DataStore Value oneof 布局 ≠ androidx 文档编号**：真机实测 bool=1, float=2(fixed32), int64=3, double=4, str=5, strings=7, ints=8, longs=9, floats=10。以 legacy_settings.pb 探针为准。
- **API 字段名 ≠ 磁盘 key**：13 个重命名（chat_model→chatModelId、webdav_config→webDavConfig、selected_tts_provider→selectedTTSProviderId 等），含上游自身拼写错误 **translateModeId**（Mode 不是 Model）必须照抄；dataVersion/launchCount 是磁盘内部 key 不进快照。
- **f32→f64 噪音**：0.8f32 直接 as f64 = 0.800000011920929，用 Rust 最短往返显示（`format!("{v:?}"）`）转 JSON Number 消除。
- **kotlinx JsonInstant encodeDefaults=true**：nullable/默认值字段恒输出（nextOffset:null、hasMore:false），Rust DTO 不能用 serde skip。
- **fixture 录制必须原始字节直落盘**（cmd 重定向或 File 流），经 PowerShell 字符串管道会把 UTF-8 中文烤成乱码。
- 待办：SSE settings 快照 key 顺序当前是 BTreeMap 排序，与 kotlinx 声明序不同（JSON 语义无差，web-ui 无感；如需字节级对拍再开 serde preserve_order）。

## M3 踩坑记录（2026-11-30 真机 18100 探针钉死）

- **ktor receive 失败 = 500 不是 400**：非法 JSON、缺字段、类型错、枚举值非法，全部返回 500 `{"error":"Failed to convert request body to class <DTO类FQN>","code":500}`（StatusPages 兜底 Throwable）。唯一例外 `/assistant/save` 的 receive 在 runCatching 内 → 400 `Invalid assistant JSON: Failed to convert request body to class kotlinx.serialization.json.JsonObject`。
- **SettingsNormalization 是隐形契约**：每次 `update{}` 都跑 `normalized()`。删内置 provider 返回 ok 但被按 code 默认逐 id 补回**列表末尾**；删当前助手后 assistantId 回退到 assistants[0]；favoriteModels 过滤不存在的 id；searchServiceSelected 越界被收回。Rust 所有写路径（update/patch/open 加载）必须过同一 normalize，否则写后快照分叉。
- **uuid 宽容收、严格存**：`toUuid` 接受 36 带横线或 32 裸 hex、**大小写均可**（18103 探针证实），但 kotlinx Uuid 序列化恒为小写 canonical —— 存回树里的 id 必须归一，web-ui 回读才稳定。错误文案 `Invalid {name}`，注意 favorite-models 的参数名是**单数** modelId。
- **405 不存在**：Ktor 路由按方法注册，GET 打 POST-only 端点进 StatusPages NotFound → 404 壳。axum 原生 405 要在 /api 子 trie 内改写。
- **matchit 不允许 catch-all 与静态兄弟路由共存**：/api 404 壳必须用 `Router::nest("/api", ...)` 划独立子 trie（子 router 自带 fallback），外层再挂 ServeDir+SPA fallback。
- **DataStore update 有等价检查**：写入归一化后与旧值等价的 assistantId（大写形态）不产生磁盘写，pb mtime 不变——真机复位验证时先看 mtime 再看内容。
- 内置默认 blob（21 providers/2 tts/2 assistants）已导出进 `lw-core/assets/`；**Kotlin 侧改默认值时需重导 fixture 并重新导出**。

## M4 进度与已钉死的契约（2026-12-01 更新，下次开工直接照此续）

### 状态
- **lw-ai 已收口（步 1~4 全完成）**：ui 全套类型 + 金样 blob round-trip（312 blob/329 消息字节级恒等）、StreamChunkHandler、OpenAI 兼容层（请求构造 13 host 方言/SSE 解码状态机/错误递归解析/流式+**非流式 generate_text**/key 轮转/refer 头）、`agent/`（AgentLoop+AgentHooks+withRetry+AgentTool trait+AiProvider 接线）。workspace 全测 74+26 绿。
- 剩余：**lw-core（下一步）** → lw-server → Tauri 壳。

### 依赖方向
- 模仿 Kotlin：**lw-core 依赖 lw-ai**（core→ai），lw-ai 是纯库不依赖 lw-core。MessageNode/Conversation 域模型在 lw-core，UIMessage/parts/provider 在 lw-ai。

### message_node.messages blob 序列化契约（fixture 探针 3 轮钉死，round-trip 测试即以此为准）
- 形态 = `List<UIMessage>` JSON，kotlinx **explicitNulls=true + encodeDefaults**（每 part `"metadata":null`、消息层 `"usage":null` 等全输出），Rust serde 默认行为恰好一致，不能用 skip。
- 字段按 Kotlin 声明序：UIMessage = id,role,parts,annotations,createdAt,finishedAt,modelId,modelSnapshot,usage,generationTimeMs,lastUsage,stepCount,translation,isContextCheckpoint（isSynthetic 是 @Transient 不落盘）。
- role 落盘**小写**（`@SerialName("assistant")`）；web API DTO 层转 `role.name` **大写**（WebDto.kt:393）——两形态都对，别改。
- 时间戳异质：消息 createdAt/finishedAt = LocalDateTime **无 Z**；part（reasoning/tool）= Instant **带 Z**。小数秒按 kotlinx trim 规则（6 位微秒/9 位纳秒均有，尾零按 3 位组裁剪，整秒无小数点）。Rust 侧**存 raw String 透传**，新生成值要复刻 kotlinx toString。
- 探针确认计数：message.finishedAt:null=172（全是 user 消息）、reasoning part finishedAt:null=0、approvalState 全 `{"type":"auto"}`（sealed object 带 discriminator 输出，serde internally-tagged unit variant 一致）、本库无 annotations/server_tool/tool_call/search 形态但 serde 仍需支持读取。
- tool part 序：toolCallId,toolName,input,output,approvalState,metadata,startedAt,finishedAt；reasoning part 序：reasoning,createdAt,finishedAt,metadata,reasoningType。

### 会话端点/SSE 契约（源码+探针钉死）
- SSE 帧 = `event: xxx\r\ndata: <json>\r\n\r\n`（⚠️ 冒号后**有**空格，conv_recordings 字节实录推翻旧断言，2026-12-03 修正）。
- `/api/conversations/{id}/stream`：心跳 **1s** `: heartbeat\r\n\r\n` 且 **t=0 先一拍**；事件 snapshot(seq)/node_update(仅单节点 diff 时)/error(不占 seq)，**无 done 事件**；坏 uuid → **200 空流**；合法 uuid 不存在 → 合成空会话 snapshot。
- POST /messages 等 9 个动作端点 **202** `{"status":"accepted"}`（fire-and-forget）；pin/title/move 200；fork **201** `{"conversationId"}`；DELETE /{id} **204 空**；DELETE message **200** `{"status":"deleted"}`。
- 生命周期：内存 session 权威；DB flush = 整棵 node 列表 delete+reinsert；SSE 连接引用计数，refcount 0 后 5s idle 驱逐才 flush；每会话单生成 Job；stop = pause inbox + cancel + NonCancellable finishGeneration（已收内容保留）。
- 流式语义：StreamChunkHandler 把 chunk 折成**完整 UIMessage 快照**推前端（非 delta）。
- OpenAI 兼容：URL = baseUrl + chatCompletionsPath（默认 /chat/completions）；`Authorization: Bearer <轮转key>`（apiKey 按 `[\s,]+` 拆分轮转）；`stream_options.include_usage=true`（mistral 除外）；reasoning 参数按 host 方言；o系/GPT-5/Kimi 屏蔽温度。
- beta 裁剪：agent 循环保留 tool_calls 结构（未知工具回 error notice），但 ToolRegistry 不注册任何真实工具；MCP/压缩/memory/模板引擎推 M5。buildStep 只挂 PlaceholderTransformer（`{{char}}`=assistant.name）+ expandNotices。

### Tauri 壳（M4 完成后直接接，用户明示不停顿）—— ✅ 已完成（2026-12-03，`cece539`）
- 现壳只是 ProcessBuilder 拉 `msedge.exe --app=`，web-ui **零宿主桥**（window.webkit|postMessage|__TAURI 全 0 命中），前端一行不改。
- 落地形态：`src-tauri/`（独立 workspace，crate `lw-shell`）= sidecar 启动器 + 握手 + 看门狗 + 托盘 + 关窗分派 + Job Object 防孤儿 + 单实例。
  关窗行为实际取值 = `ASK/QUIT/TRAY`（web-ui types/settings.ts:267 为准，此前 ASK/MINIMIZE/EXIT 写法是笔误）。
- 已验证：握手/路径、GET / 200、desktop-state、真实数据导入起壳后 SPA 全页渲染（含富会话详情）、单实例、强杀连坐。
- 遗留：图标是占位（等用户设计）；`<a download>` 在 WebView2 未实测（被拦才动 web-ui saveBlob() 封装）；`/api/ai-icon` 未移植（小补丁）。

### 下次开工顺序（照做即可）
1. ~~lw-ai/src/ui/~~ ✅
2. ~~ui/chunk.rs + ui/handler.rs~~ ✅
3. ~~provider/openai/（含非流式 generateText + AiProvider 接线）~~ ✅
4. ~~agent/（AgentLoop/AgentHooks/withRetry/AgentTool）~~ ✅ 要点：finishGeneration 语义=Finished 事件恒最后发；StreamChunkHandlingException 等价 = AgentError::Handling 永不重试；每步 withStepStats 从本步清零重累加；审批 Pending 保序去重；Denied 输出 `{"error":"Tool execution denied by user. Reason: ..."}`；空输出 → `(no output)`；finishedAt=LocalDateTime、tool startedAt/finishedAt=Instant。
5. lw-core：schema v1 扩列（suggestions/custom_system_prompt/mode_injection_ids/lorebook_ids/workspace_cwd，v1 未发布直接改 DDL）+ Conversation 域模型（upsertMessage/selectBranch/fork）+ session 管理器 + ChatService 最小集 + ChatRequestFactory（Placeholder+expandNotices）+ title 生成。
   - **已开工（2026-12-01）**：db.rs 已加 `ConversationFull{base,config}`/`NodeRow` + 会话 CRUD（get/insert/update_meta(partial)/update_config/delete）+ `load_nodes`（node_index 升序）+ `save_nodes`（整棵 delete+reinsert）+ folder CRUD（删 folder 只把会话置回未归档）。DDL 暂不扩列：导入器确认 Room 把这些字段全塞在 `conversation.config` blob，等 ConversationConfig 规格定 blob 形状即可。
   - 规格提取靠直接读 Kotlin 源（上次派的两个 explore 子代理被中断取消，下次自己读：Conversation.kt / ConversationConfig.kt / ConversationFork.kt / ConversationDiff.kt / ConversationSession.kt / ChatService.kt / ChatRequestFactory.kt）。
6. lw-server：ConversationRoutes 20 端点 + /stream SSE + 对拍测试。
7. ~~冒烟 → commit → **不停顿，直接 src-tauri 净新建**~~ ✅（壳 `cece539`，见上节；下一刀 = M5）

## 工程铁律（从 Kotlin 时代带过来的教训）

- 零变更周期绝不写 manifest（LiveSync 协议不变）。
- 迁移/落盘操作先写临时文件再 rename。
- 每个端点实现必须带 fixture 对拍测试，禁止「看着 Kotlin 写的」。

## M4 chat.rs 断点存档（2026-12-02 深夜，下次开工直接照此续）

工作树状态：`chat.rs` 新文件未 commit（编译未过），支撑改动（settings std Mutex / session Job done 信号 / request preset+regex / db save_conversation+in_memory / Cargo.toml regex 依赖 / lw-server snapshot 去 await）都已完成且 session.rs 已验证语法干净。

明天清错误（全在 chat.rs，都是机械修）：（已全部解决，见 commit `ce1a6f8`；留档防再踩）
1. `dispatch_inbox` 改 `self: &Arc<Self>` 后，12 个 `&self` 方法里的 `self.dispatch_inbox(...)` 调用要经 `self.clone()` 或把调用方方法改 `self: &Arc<Self>`（这些入口本来就是 `&self` 收 Arc 的 ChatServiceRef，直接 `self: Arc<Self>` 最顺）。new() 里 on_slot_cleared 回调是 `&Session`，要 upgrade 出 session Arc（`manager.get(&session.id)` 比对 ptr）。
2. `spawn_background` 闭包第二参 `&mut this` → `this.clone()`（Fut 的 this 需 ChatServiceRef）。
3. `regenerate_at_message`/`handle_tool_approval` 里 `self.spawn_job(session, ...)`：session 被 move 进 body，前面调用要 `&session` 或 clone 一份进去。
4. `run_turn` 事件循环里 `run_result` 被 `drop(run_result)`/后续 `.err()` 双重使用 → 一次性取出 error 文本再 drop。
5. `update_title`：`title.clone()` 已 move 后 persist 又用 `title` → persist 用 `updated.title`。
6. `delete_conversations_of_assistant`：`list_conversations` 返回 `Vec<ConversationRow>`（无 .base 包装，`.base.id` → `.id`）；`for id in ids` 的 `ids: Vec<String>` 报错说明上面 map 返回类型被推坏，先修 .base。
7. `update_chat_config`：`next.config.insert()` 可变借用与随后 `&next` 不可变借用冲突 → config 先 clone 出 `mut config`，apply 完 `next.config = Some(config)`，builtInSearch 重算用 clone 前的 next。

## M4 step7 进度（2026-12-03 深夜存档，下次开工直接照此续）

### part1 已完成（commit `cfa867c`）：lw-core FTS5 全文检索
- 新文件 `crates/lw-core/src/fts.rs` = MessageFtsManager.kt（core 版）逐条移植：trigram 虚表 +
  `message_fts_rowid` 辅助表 + 增量 diff 索引（粒度 conversation_id+message_id）+ buildFtsQuery +
  search（MATCH/LIKE 退化、snippet 高亮、LIMIT 50）。schema v1→**v2** 迁移在 `from_conn`（幂等
  DDL + `rebuild_fts` 回填）。钩子：`save_conversation` 同事务索引、`delete_conversation` 同事务清索引。
- 移植时钉死的坑（下次别再踩）：
  1. 我们 schema 的列名是 `updated_at`，Kotlin Room 是 `update_at` —— ORDER BY/SELECT 必须用我们的；
  2. Kotlin 正则 `[A-Za-z0-9]+|[^\sA-Za-z0-9]+` 是"连串"匹配：`a"b"cd` 切成 `a " b " cd` 五段（全短段
     → 纯 LIKE AND），空白根本不产生片段；片段长度按 UTF-16 code unit（`世界`=2 → LIKE）；
  3. bundled rusqlite 0.32 有 FTS5+trigram（实测过），不用加 feature；
  4. `text` 恒不填 title/update_at 两列（Kotlin 就只 INSERT 4 列），别"顺手补全"。
- 待办接线：lw-server 的 GET /conversations/search 直接调 `Db::search_messages`（已完成）。

### part2 完成（端点 + SSE）：
- dto.rs（全部请求/响应 DTO）+ conversation_routes.rs（20 端点 + /stream pump）+ lib.rs ChatState
  （`{app, chat}` Deref→AppState，保既有 `AppState` 字面量测试编译）+ api/mod.rs `chat_api_routes()`
  merge 装配 + main.rs ChatService/OpenAiChatClient 构造。
- `tests/conversation_api.rs` 19 个行为测试（线形、校验分支、SSE 帧、Echo/Fail provider）。

### part3 完成（字节级对拍）：`tests/conversation_wire_contract.rs` 6 测全绿
- fixture = `tests/fixtures/kotlin/conv_recordings/`（Kotlin 靶子 `--data-dir=` 沙箱实录，21 分支 +
  流 3 录 + `conv_db_snapshot.sqlite(+wal)` + `conv_settings.pb`）。回放 = 导入快照库 + migrate pb
  设置 → 逐用例字节对拍（含键序/转义）。
- 录制铁律（踩过的坑）：动作端点里 **pin 是 toggle 不可幂等重放**、含完整 DTO 的响应（config_noop）
  必须排在一切破坏性动作前；流 fixture 用限时+限长抓包，171KB snapshot 帧截断 → 帧内容改从
  detail_rich.bin 重建，stream fixture 只验帧序。
- 字节级才暴露的三个契约事实（此前 parsed 比较全漏）：
  1. **错误包络键序 = `{"error":..,"code":..}`**（json! BTreeMap 会排反）→ error.rs 改 struct 输出；
  2. **serde_json 必须开 `preserve_order`**（workspace Cargo.toml）：modelSnapshot/usage/config 等
     Value 透传字段的 Kotlin blob 键序是声明序，BTreeMap 会重排；
  3. Kotlin **/stream t=0 先 `: heartbeat\r\n\r\n` 再 snapshot**（Ktor ticker 首拍即时）→ stream_pump
     已对齐；`initialize_conversation` 对 DB 不存在的合法 uuid 会**合成空会话**并推 snapshot
     （config=null），坏 uuid 才 200 空流 —— 均已钉死。
- 附带修：`import_legacy_db` 裸 SQL 导入绕开 FTS 增量钩子 → 尾部 `Db::rebuild_fts()` 回填
  （否则 search_hit fixture 对不上）。
- smoke：`--import-legacy-*` 起真二进制，list 3933B / detail 逐字节 = Kotlin fixture ✓。

### 测试规矩（用户指令，长期有效）
电台线仓（longwave_station）与其测试只读；本项目既有测试文件只读，新对拍测试开新文件，
新 fixture 只增不改（源文件可改）。靶子起法：
`java -cp "rikkahub-master\desktop\build\install\desktop\lib\*" me.rerere.rikkahub.desktop.MainKt --serve-only --port=N --data-dir=<沙箱>`。
PS5 坑：非 2xx 用 HttpWebRequest.GetResponseStream（Invoke-WebRequest 给 0B）；含中文的 .ps1
必须 ASCII-only（无 BOM UTF-8 被当 GBK 吃引号）；限时抓流要用截止 time 兜底（心跳喂 Read 不超时）。

## 去向：Longwave Station 架构决策（2026-12-02 与用户对齐，M6+ 重定义的依据）

两种产品形态：**LW only**（纯本地，无账号）/ **LW 终端**（连用户自建的 Longwave Station）。

- **Station = 用户自建**（NAS/家里 PC 跑一个 longwave-server 实例），不是官方云。
- **对话与联网搜索 = station 纯代理**：终端把生成/搜索请求发给 station，station 用账号内保存的 provider 配置调上游并转发流。终端形态下可以不持有 API key。
- **同步范围 = 设置树 + 会话/消息**（账号内全设备）。设置类里主题配色特殊：本地默认、可选择同步。语音识别恒终端本地运行。
- **备份**：LW only 只有本地备份+提醒（WebDAV 不可用）；LW 终端的 WebDAV **路径仅限 station**，可手动关闭，无账密选项（账号体系自带认证），有"备份内容"（=《LW终端》表列的功能项）与"同步间隔"选项。
- **模式切换**：only → 终端要填 station 账密并自动同步；终端 → only 后不再同步，本地留一份。

对代码的预测影响（明天再细推）：
- lw-ai `AiProvider` 加一个 station 代理实现即可（走 HTTP 转发，agent 循环不动）；search 同理走代理。
- 新层大概率独立 crate（身份/发现/路由代理/设备同步），不塞 lw-core；M6 原 LiveSync(WebDAV) 定义按上表重写。
- settings 树整包快照+广播、conversation blob 存盘——这两个 M1~M4 的决定正好是同步的 source of truth，不用返工。

### 2026-12-03 定盘（形态终版，覆盖此前所有形态猜测）

**电台 = 可续传 AI 网关（durable-stream gateway），Do one thing**：
- 职责只有：①对话+联网搜索的路由代理（持 key、调上游）②持久流：按
  `conversationId+messageId` 级 key 缓冲**合并后的完整 UIMessage 快照序列（带 seq）**，
  可断线续传（resume from seq）、可多订阅者广播（B 设备可实时看 A 设备发起的生成）。
- **不做**：不跑 ChatService/Session/Inbox/Job，不理解对话树，不做任何合并。
  会话智能 100% 在终端引擎。
- 治愈的旧病：网络抖动/移动后台被杀 → 不再重新生成白烧 token（电台侧生成不死）。
- 多设备并发发送 = 各设备并行拿流 → 落地兄弟分支（分支模型，无需电台仲裁）。
- T2 关闭（纯代理）。**T1 升为 M6 核心题**：会话真源在终端多份 → 必须做
  按 node id 的会话结构 merge（兄弟分支并集），LWW 仅用于 merge 后的整包对象。
- 电台技术栈**定 Rust**：独立仓库 `D:\dev\longwave_station`（2026-12-02 建），
  计划见该仓 `STATION_PLAN.md`（S0-S5 里程碑 + 拍板点）。仓库现状含 Kotlin 版
  RikkaSync（WebDAV 子集 + LiveSync v1 + 多用户/管理台，参照实现移植后可退役）。
  复用决策：**station 直接编译 lw-ai**（三套方言/ChunkHandler 白送，AI 代理 =
  无头 lw-ai 执行器 + 账号 key 库），lw 侧绝不反向依赖。
  longwave 侧对应物 = lw-ai `StationProxyProvider`（impl AiProvider，消费侧与
  本地 /stream 的快照+seq 形状同构）。"登录即切形态" = 切 Provider 数据源，
  引擎/端点面完全不变。
- 协议资产：`longwave_station/LIVE_SYNC_PROTOCOL.md`（LiveSync v1，对象布局/manifest/
  三方合并/LWW 冲突）= M6 终端侧客户端的权威规范；station 服务器端只做它要求的
  WebDAV 子集。注意：会话整包对象 LWW 会吞并发兄弟分支 → M6 客户端必须做
  按 node id 的结构级 merge（§2026-12-02 深夜 T1 结论），LWW 仅管 merge 后的整包。

### 2026-12-02 深夜二轮（读完 D:\dev\longwave_station 实况后）

**station 现状**（与前述讨论有出入，以本节为准存档）：
- `D:\dev\longwave_station` = Kotlin/Gradle `sync-server`（RikkaSync）：**WebDAV 子集服务 + LiveSync v1 协议**（`LIVE_SYNC_PROTOCOL.md`）+ 多用户隔离（bcrypt/users.json/admin WebUI）+ exe/msi/Docker 打包。无对话代理、无账号登录体系（是 per-user WebDAV 凭据）。
- LiveSync 现状 = **对等同步**：manifest 枚举、对象粒度三方合并、**会话整包对象 `conversations/<id>.json` LWW**、输家进 conflicts/ 不自动应用、files/ 附件对象、30s 轮询+推脏。

**用户拍板的两条**：
1. 同一套代码，登录即切形态（lw-core 的 Store/SettingsStore 数据源接缝必须干净）。
2. 电台不可达 → 终端**降级成 LW only 全功能**（双引擎并存，重连需合并）。

**两个待解决的张力（明天讨论的主菜，别急着写代码）**：
- **T1 对等 LWW vs 分支模型**：会话是整包对象 + LWW ⇒ 两台设备各 append 一个兄弟分支，输家分支在活跃数据里丢失（conflicts/ 只是死档）。要兑现"并发=分支"必须在引擎里做**会话结构级 merge**（按 node id 的追加可交换并集——longwave 的树形 blob 恰好好写）；或者走"电台=会话真源"（形态 B）绕开合并。二选一或分层组合。
- **T2 "对话由 station 路由"**：电台现在不跑业务。纯代理（电台持 key 转发上游、终端持会话跑引擎）对电台改动最小；形态 B（电台=无头长波/会话真源，终端=遥控器）改动最大但同步语义最干净。用户提过"plus 版/遥控器"倾向，与 T1 的答案强耦合，需一次定盘。
- 顺带：files 附件在电台上的存储增长与配额；电台 Rust 化（并入 longwave-server --headless + dav 模块）vs 维持 JVM 双进程，影响"登录即切形态"的部署体验。

**已确立、不会错的设计结论**（代码上无脑执行）：
- 分支树即合并策略：一切并发/离线重放归化为"节点下追加"，追加可交换 ⇒ 结构级 merge 不需要 CRDT。
- AiProvider trait 已是正确接缝（代理形态=多一个 StationProxyProvider 实现）。
- lw-server 端点 = 将来的电台 API 面雏形：禁止绕过 Session/SettingsStore 裸操作状态。

## M5 进度（2026-12-03）

排期 = files 补丁 → 模板 → 压缩 → 记忆 → MCP → StationProvider（S3 已冻结可排后段）。

- **M5-1 files ✅（`b23066d`）**：4 端点 + assets 恒 404 + schema v3 `managed_files` + importer 搬行。
  对拍 = `tests/fixtures/kotlin/files_recordings/` + `tests/files_wire_contract.rs`（5 测）。
  新 state 层 `FilesState{db, files_root}`（ChatState 同款套路，不动 AppState 字面量装配的存量测试）。
- **M5-2 模板 ✅（`f0aec4b`）**：lw-core `template.rs`（minijinja）。语义要点：默认模板
  `{{ message }}` 恒等（钉死零漂移）；time/date 用消息自身 createdAt；系统提示词 synthetic 跳过；
  模板出错打断生成（build_step → Result）。已知面：Pebble 特有语法不兼容、CLDR 只实现 zh/en。
- **M5-3 压缩 ✅（`e843122`）**：无 HTTP 端点（仅轮中自动+手动）；checkpoint 落库
  （`insert_compression_checkpoint`）、`context_length`、自动阈值、should_pause 轮中打断、
  Paused 分支、后台压缩作业。对拍 = 1 e2e + 单元。
- **M5-4 记忆 ✅（`87bcee6`）**：**文件式**（memory_file 表 schema v4 + `/api/memory/*` 6 端点
  + 6 工具进 agent 循环 + buildMemoryPrompt 拼 system）。乐观锁/48KB 上限/内容安检
  （身份证·SSN·银行卡 Luhn）齐。已知出入：整理调度器是桩（`{pendingTurns:0,running:false}`，
  organize 空操作），嵌套 frontmatter map 退化为行内 JSON。
- **M5-5 MCP ✅（`5d36f4b`）**：手写最小 JSON-RPC 双 transport 客户端（`mcp/client.rs`：
  streamable_http 2025-03-26 含 SSE 响应体解析 + mcp-session-id 回传；经典 sse 2024-11-05
  endpoint/message 事件）+ `mcp/mod.rs`（McpServerView 解析、resolvedHeaders+OAuth Bearer 注入、
  连接键、$ref 内联器、mergeTools 持久化回 blob、McpManager reconcile/惰性重建、
  `mcp__<server>__<tool>` 前缀 + `[A-Za-z0-9]+` 名字校验进 run_turn）。
  tool_prompts = agent_tools.len()（memory 6 + MCP N），压缩路径同数保缓存字节一致。
  对拍 = 7 单元 + `tests/mcp_e2e.rs` 打本地 axum 假服务器（session 头回传/blob 落库/data-URI 图）。
  已声明出入：不自动重连（惰性）、status 不落 HTTP、交互式 OAuth 流跳过、image 走 data-URI、
  未知 transport 宽容跳过。踩坑：SSE 事件只在**空行**处分派，假服务器裸发 data 行会死等到超时。
- **M5-6 StationProvider ✅（`3cd32d7` + `f2bec67`）**：lw-ai `provider/station.rs`
  `StationProxyProvider` impl AiProvider，消费已冻结 /v1（STATION_API v0.3）：
  - `stream_text`：POST {base}/v1/chat/stream（Bearer + X-LW-Protocol:1 + X-Session-ID），
    信封 `{v,seq,event}` 解码成 `Vec<StreamChunk>`；未知 event.type 按契约跳过；
    流中 `error` 信封 → 通道发 Err 后关；建连前非 2xx `{"error":{code,message}}` →
    ProviderError::Http(status)；EOF 无 finish → Transport("closed before finish")。
  - `generate_text`：电台无流式端点 ⇒ 拉流后用 `StreamChunkHandler` 折叠成 `TextGenerationResult`。
  - 参数通道：`config.id`→providerRef、`params.model.model_id`→model、options 全量映射；
    电台地址/token 构造期注入（settings 顶层 `stationConfig {enabled,baseUrl,token}`），
    lw-server main 装配 `stationConfig.enabled → StationProxyProvider else OpenAi`（重启生效；
    登录即热切归 M6 同步体系）。providerRef 镜像同名 id = S4 的事。
  - 对拍 = `lw-ai/tests/station_e2e.rs`（6 测，打假电台）+
    `tests/real_station_smoke.rs`（#[ignore] 真机：起真 LongwaveStation 0.1.0 exe + 假 OpenAI 上游，
    端到端全通：流式/折叠/404 provider_not_found 文案映射）。
- 小尾巴：`/api/ai-icon` ✅（`de2cbe4`）；`<a download>` WebView2 未实测。

**M5 收官（2026-12-04）**：files/模板/压缩/记忆/MCP/StationProvider 六块全部合入。
跨线文档 `D:\LONGWAVE_archive\docs\LONGWAVE_AI_ENGINE.md`（引擎资产清单，供电台线复用）。

**⚠️ M6 开工前必读：两种工作形态的现状边界**（用户 2026-12-04 提醒，别再当"已做完"）：
- Longwave = **LW only**（纯本地）/ **LW 终端**（连自建 station）两形态（§去向 2026-12-02 定盘）。
- ✅ 已有：StationProxyProvider（AI 流量代理）+ settings `stationConfig {enabled,baseUrl,token}`
  → 重启时 main.rs 选 provider。**仅此而已**。
- ❌ 未做（= M6 主体）：only→终端「填账密 + 自动同步」流程、终端→only「断同步留本地」、
  station 不可达降级 only 全功能 + 重连合并、LiveSync 客户端（照 station 仓
  LIVE_SYNC_PROTOCOL.md）、会话结构级 merge（T1：按 node id 兄弟分支并集，LWW 仅管整包）、
  设置树同步（主题配色可选同步）、WebDAV 备份路径限 station、语音恒本地。
- UI 侧（用户本人 2026-12-04 起开工）若需「测试连接」：后端补一个探测端点
  （GET station /v1/providers 代理回状态区分 401/404/open），十几分钟活，待用户开需求。


