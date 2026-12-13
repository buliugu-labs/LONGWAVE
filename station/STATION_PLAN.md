# Longwave Station 计划（Rust 电台服务端）

日期：2026-12-02 ｜ 状态：S0–S4 已落地；终端 UI 由用户另行设计
仓库：`D:\dev\LONGWAVE`（monorepo：`station/` + `terminal/`）｜ 早期姊妹线工作区 `D:\dev\rikkahub_windows\longwave` 已退役（2026-12-13 清理）

## 0. 双线并行关系

| | longwave（终端） | longwave_station（电台） |
|---|---|---|
| 角色 | LW only：lw-core 引擎 + lw-server HTTP 端点面 + web-ui；LW 终端：只保留 UI + Station 客户端 | 用户自建的常驻服务器（NAS/VPS/小主机） |
| 现在 | M4/M5（lw-core 会话域、MCP/记忆）进行中 | S0–S4 已完成；S5 部署文档待开工 |
| 交汇点 | M6：LiveSync 客户端 + Station 客户端（对话/设置/工具全部走 `/api`） | S4：账号引擎面 `/api`（复用 lw-core + lw-server） |
| 依赖方向 | station 依赖 lw-ai/lw-core/lw-server（vendor 快照）；**lw 绝不依赖 station** | 单方向 |

两边可以完全独立推进：station 的 S1/S2（同步面移植）不依赖 longwave 任何新代码。

## 0.5 决策记录（2026-12-02 起，持续追加）

| # | 决定 | 说明 |
|---|---|---|
| D1 | **长波与 RikkaHub 无关联，不做 drop-in 兼容承诺** | 仅按开源协议复用其部分代码，目前占长波代码 <20% 且语言不同；仓库保留 LICENSE/NOTICE 归属。协议与存储布局保留是**技术选择**（LiveSync v1 是长波自有的同步格式），不对外承诺兼容 rikkahub 客户端 |
| D2 | **LW only 形态不提供 WebDAV** | 云同步为电台专属；接收器"数据备份"在 LW only 下只有本地 + 提醒 |
| D3 | **provider/key 双侧可配** | 接收器内可增删改（新增 /v1/providers CRUD，key 上传后仅存电台），电台 WebUI 亦有"AI 账号"页 |
| D4 | **账号仅管理员建号** | 无开放注册；`--admin` 引导 / WebUI 建号，与 Kotlin 版一致 |
| D5 | **联网搜索代理进 v1（S3）** | 接收器首发即含联网搜索，与 chat 共用 key 注入与转发通道 |
| D6 | **Kotlin 版 S1 后删除** | 黑盒测试全绿、打 tag 留档后删代码，仓库只留 Rust |
| D7 | **AI 代理用 A 归一化 chunk 转发** | 电台持上游连接生命周期：终端掉线可继续生成并缓存 ChunkEvent，配合 S5 断点续传避免 token 白烧；ChunkEvent 成为 /v1 正式协议（版本化 + 每事件 seq） |
| D8 | **lw-ai 依赖：开发期 path，发布切 git tag** | 开发期 path 依赖（早期路径 `../rikkahub_windows/longwave/crates/lw-ai` 已退役，现由 `vendor/lw-*` 快照提供）；发布前在 lw-ai 打 tag，station 锁 tag 版本 |
| D9 | **/dav 认证 = Basic + Bearer** | Basic 保留给兼容客户端/测试夹具；终端同步用可吊销 Bearer token，不必存密码（配合"备份页无账密选项"） |
| D10 | **baseline 按"电台身份+账号"保留** | 切回 LW only 只停同步不清基线，再切回来续用；避免误判"本地删除" |
| D11 | **术语：电台 / 终端** | 服务端 = 电台（station），客户端 App = 终端；文档与 UI 统一，不再用"接收器" |
| D12 | **单电台、可切换** | 同一时间只连一个电台；切换时旧电台基线按 D10 保留 |
| D13 | **备份内容默认全选** | 设置树 + 会话/消息 + 附件默认全同步，用户可取消（如只同步设置） |
| D14 | **全新命名，不做旧名回退** | 二进制 `LongwaveStation(.exe)`、配置 `station.json`；`users.json`/数据布局沿用（迁移便利，见 D1） |
| D15 | **默认端口保留 19080** | 现有文档/防火墙说明/测试全基于此，无常见服务冲突 |
| D16 | **许可证 MIT**（2026-12-08，替代原 AGPL-3.0 决策） | 仓库根 `LICENSE` 换为 MIT；`NOTICE` 保留 RikkaHub/引擎快照/字体署名；`vendor/lw-*` 快照本身即 MIT；仓库上线 GitHub `buliugu-labs/LONGWAVE`，官网 `longwave.buliugu.cloud` |
| D17 | **LW 终端模式：引擎整体在电台（覆盖 D7/D10 的旧红线）** | 账号登录电台后，会话树/存储、agent loop、MCP 工具、记忆、附件全部在电台执行。终端只保留 UI 与 `/api` 客户端；`/v1` 仍作为无状态代理保留给其他用途。LW only 形态仍用终端本地引擎 |
| D18 | **引擎 API 复用 lw-server 端点层** | station 不重写 `/api/*` 契约：每账号一份 `lw_core::ChatService` + 独立 SQLite/settings/files，`lw-server` 路由经 Bearer 鉴权后按账号分发；终端两种形态看到同一套 `/api` 契约 |
| D19 | **provider 单一真源仍在 `/v1/providers`** | 引擎 settings 里的 `providers` 是只读投影，`apiKey` 恒为空；`/api/settings/provider*` 返回 403；真正的 key 仅由 station 的 `AiProvider` 包装在调用上游前注入 |
| D20 | **管理界面视觉语言与终端参考统一** | 放弃黑底白字 + 橙色的“路由器后台”观感；沿用终端参考的 oklch 明暗 token、无边框列表、下划线输入、Geist Mono + HarmonyOS Sans SC 三档字重；保留电台 logo 与品牌字标，功能与端点不变 |
| D21 | **首次启动在 WebUI 注册管理员** | 无任何账号时 `/admin/` 直接显示注册页，创建第一个管理员并自动登录；`POST /admin/api/setup` 仅在用户表为空时可用（已初始化 409），与 `--admin` 引导并存，不开放自由注册（仍守 D4） |
| D22 | **管理端复刻「模型与服务」为「AI 引擎」页** | `/admin/api/ai/**` 按账号读写 provider/模型/默认模型与提示词；语音服务不做；key 仍只存 `provider-secrets.json`，管理端只回 `hasKey`，settings 投影 `apiKey` 恒空（延续 D19） |
| D23 | **终端令牌可再次展示** | `tokens.json` 同时保存 sha256（鉴权）与明文（管理端再次复制），文件按私密文件权限写入；`GET /admin/api/tokens` 返回 `token`，列表可直接复制到终端「设置 → 账号」页；旧版仅 hash 的记录提示重新签发。登录页移除 `--admin` 建号提示 |

## 1. 定位与边界（2026-12-04 更新：D17）

station 按形态做两件事：

1. **LW 终端模式：账号引擎宿主**。终端的会话树、消息、agent loop、MCP 工具、记忆、
   附件全部在电台执行；终端只发请求、渲染流。provider 元数据/key 仍由 `/v1/providers`
   管理，引擎 settings 只拿无 key 投影。
2. **数据同步面 + 身份/账号**：LiveSync v1 的服务器端（WebDAV 子集）+ 每用户隔离存储、
   鉴权、管理 WebUI。`/v1` 无状态代理继续保留（供不启用账号引擎的客户端/调试）。

边界：

- LW only 形态完全不连电台，使用终端本地引擎；电台不可用时终端不"偷偷"降级，
  由用户显式切换形态（D12）。
- 电台仍是**单进程多账号**：每个账号物理隔离在 `<engineDir>/<user>/`，
  对话数据只属于该账号，管理员也不通过 `/api` 跨账号读取。
- 旧 D7/D10 的"station 不写对话数据、不碰会话树"红线**仅适用于 `/v1` 代理**；
  `/api` 引擎面以 D17 为准。

## 2. 现有资产（本仓库里的 Kotlin 版 = 移植参照物）

- `sync-server/` = RikkaSync：WebDAV 子集 + bcrypt 多用户（users.json）+ 条件写/强 ETag +
  MOVE 原子 manifest + 管理 API/WebUI + exe/msi/Docker 打包 + 三套测试
  （WebDavProtocolTest / AdminApiTest / UserStoreTest）。
- `LIVE_SYNC_PROTOCOL.md` = 平台无关协议规范（对象布局/manifest/三方合并/冲突语义/
  服务器最低要求）——Rust 版逐条照此实现；长波接收器按同协议实现客户端。
- 决策（见 D1）：**不做 RikkaSync 的 drop-in 兼容承诺**；Kotlin 版仅作移植参照与测试来源，
  Rust 版协议黑盒测试全绿后删除（S1 结束时打 tag 留档）。

## 3. 架构（Rust workspace 在仓库根，与 gradle 文件共存到 Kotlin 退役）

```
Cargo.toml                 # workspace（station-server 一个 bin crate + vendor/lw-* 快照）
crates/station-server/
  main.rs                  # axum + tokio；CLI 参数沿用（--host --port --root --mount
                           #   --admin-mount --users-file --log-file --engine-dir --admin --user）；
                           #   配置文件 station.json（D14，全新命名不做旧名回退）
  dav.rs                   # WebDAV 子集：OPTIONS/GET/HEAD/PUT/DELETE/MKCOL/PROPFIND/MOVE
                           #   语义细节对齐 Kotlin：流式读写、tmp+rename、If-Match/If-None-Match→412、
                           #   自动建父目录、缺目录 404 幂等、单 Range、getetag
  users.rs                 # bcrypt + users.json（同格式读写）+ 开放模式（无用户=无鉴权）
  admin.rs                 # 管理 API + 静态 WebUI（可先原样搬 webui/index.html）+ 数据搬迁
  ai.rs                    # S3：AI 代理（依赖 lw-ai）；S4：EngineHub 入口
  engine.rs                # S4：每账号 UserEngine（Db/SettingsStore/ChatService/MCP）+ /api 分发
  providers.rs             # S3：provider 元数据 + key 独立 secrets 文件
  auth.rs                  # Basic + Bearer token（终端登录态）
tests/                     # 黑盒协议测试集（见 S1/S4）
vendor/lw-ai| lw-core|lw-server  # 只读快照，scripts/sync-engine.ps1 同步
```

**核心复用决策**：Rust 化的最大红利 = station 直接编译 `lw-ai`/`lw-core`/`lw-server`。
- `/v1` 代理直接复用 lw-ai 的 provider 方言、SSE 解码与 StreamChunk；
- LW 终端模式的 `/api` 直接复用 lw-core 的会话/工具/记忆引擎与 lw-server 的 axum 端点层，
  station 只补"按账号装配 + 鉴权 + key 注入"。
OpenAI/Google/Claude 三套方言、会话树、MCP、记忆都不在 station 重写。

## 4. AI 代理协议（S3 已冻结，权威契约见 `LONGWAVE_STATION_API.md` v0.4 §1）

终端 ↔ 电台（每用户鉴权，前缀 `/v1`）：

```
POST /v1/chat/stream
  body: { providerRef, model?, messages(UIMessage[]), sessionId?, options? }
  resp: SSE，事件 = {"v":1,"seq":n,"event":<ChunkEvent>}；错误 {"v":1,"seq":n,"error":{...}}
GET  /v1/providers                      # 账号内 provider 列表（终端下拉用，不含 key）
POST /v1/providers                      # 新增（含 key，key 落盘仅电台）
PUT  /v1/providers/{id}                 # 修改（key 字段缺省 = 保留旧 key）
DELETE /v1/providers/{id}               # 删除
POST /v1/search                         # 联网搜索代理（providerRef + query；D5：v1 范围）
```

- `kind`：`openai`（chat）、`tavily`/`brave`/`serpapi`（search）；`anthropic`/`google` 保留拒绝。
- 认证：`Authorization: Bearer lw_...`（与 `/dav` 同 token）；`X-LW-Protocol: 1` 可选、响应恒带。
- 每个事件带 `seq`（从 1 递增），为 S5 断点续传预留；S3 本身不做续传。

- **归一化在 station 发生（D7）**：station 用 lw-ai 消费上游 raw SSE → 产出 ChunkEvent →
  转发。终端侧 StationProvider = lw-ai 新增一个 transport impl（读 station SSE 喂
  StreamChunkHandler 的同一管道），agent loop/合并逻辑恒在终端。
  - 选 A 的理由：终端掉线时 station 可**继续生成并缓存** ChunkEvent，配合 S5 断点续传，
    避免上游 token 白烧；ChunkEvent 同时成为 /v1 的正式协议（需版本化，事件带 seq）。
  - 代价：station 与 lw-ai 版本强耦合，发布需同步（依赖方式见 §8）。
- provider 配置存 station 侧（账号内），终端登录后可见可用 provider 列表但不含 key；
  接收器内可增删改（D3），key 上传后仅存电台；兼容模式：终端直连 provider 配置照常保留
  （LW only 形态不受影响）。
- 断线语义 v1 = 简单失败重试（agent loop 的 withRetry 兜底）；
  "续传已生成部分"列入 S5 增强（chunk 序号化后终端可断点续合并）——**seq 从 v1 起就带**，S5 直接可用。
- **依赖方式（D8）**：开发期 path 依赖 lw-ai，发布前切 git tag 并锁版本。

## 4.5 账号引擎面（/api，S4）

权威契约见 `D:\LONGWAVE_archive\docs\LONGWAVE_STATION_API.md` v0.4 §2。要点：

- `Authorization: Bearer lw_...`（与 `/v1`、`/dav` 同 token，D9）；未启用引擎时 404。
- 每账号一份 `UserEngine`，按需创建并缓存：
  `<engineDir>/<user>/conversations.db`、`settings.json`、`files/`。
- 路由 = `lw-server` 的 `/conversations/*`、`/events`、`/settings/*`、`/memory/*`、
  `/files/*`（含 SSE），外加 `GET /api/settings` 全树读取。
- provider 投影：`/v1/providers` 是唯一真源；`providers` 数组热投射进 settings，
  `apiKey` 恒空；`/api/settings/provider*` 返回 403。
- key 注入：`StationAiProvider` 在调用上游前按 provider id 从 `provider-secrets.json`
  取 key；settings 落盘与终端读取都永远看不到 key。
- 工具执行：MCP 在电台运行；settings 变更触发 `McpManager::reconcile()`。
- 终端只保留 UI：在 LW 终端形态下不再本地跑 agent loop。

## 5. 同步面（对齐 LIVE_SYNC_PROTOCOL.md，longwave 侧接口）

- station = 协议里的"服务器"角色（最低要求见协议 §6）；合并引擎在**客户端**（终端 LW 模式）。
- longwave M6 客户端要点：
  - `conversations/<id>.json` 对象 = lw-core blob 透传（Room config blob 本就是 kotlinx
    Conversation JSON，**格式兼容是白送的**），保持与 LiveSync v1 同 schema（D1：不对
    rikkahub 客户端做兼容承诺，但格式本身沿用，避免协议分叉）。
  - manifest/baseline/三方合并/conflicts/ 全套照协议实现（Rust）。
  - station 身份（URL/用户/token）**不进同步的 settings 树**（防凭据跨设备泄漏），存本地。
  - baseline 按 `stationId + account` 存本地；切回 LW only 只停同步、不清基线（D10）。
- 同步面认证：`/dav` 同时接受 Basic（兼容/测试夹具）与 Bearer（终端，可吊销），见 D9。
- 单电台、可切换（D12）；备份内容默认全选、可取消（D13）——过滤只在终端 push/pull 侧生效，
  manifest 仍是账号级全集，电台不感知"这台设备只同步了什么"。
  - "电台不可达 → 自动降级 LW 模式"、"登录即切形态"：在 lw-core 的 SettingsStore/Store
    接缝处做（M4 已刻意保持干净）。

## 6. 安全红线（公网暴露场景）

- 仅 Basic 密码：bcrypt 已够，但**公网必须强制走反代 TLS**（README 已有 Caddy 方案，照抄）。
- API key 恒不下发终端；key 只存 station（users.json 旁的独立 secrets 文件，0600）。
- 引擎 settings 落盘同样不含 key：`/api/settings` 投影的 `apiKey` 恒为空，
  `/api/settings/patch` 入口还会再清洗一次，防止绕过。
- 账号引擎数据物理隔离（`<engineDir>/<user>/`）；无跨账号读接口。
- 终端登录 token = 可吊销（区别于 Basic 密码改动影响面）；`/dav`、`/v1`、`/api` 同 token（D9）。
- 速率限制（每用户）；管理端点与用户端点权限严格分离（Kotlin 版已有分层，照搬）。
- 开放模式（users 空=无鉴权）在 station 形态下**警告级禁用**（README 已有措辞，保留）。

## 7. 里程碑

| 阶段 | 内容 | 验收 | 依赖 |
|---|---|---|---|
| **S0** ✅ | 立仓库：git init + 现状提交 + Cargo workspace + CI(cargo test) + .gitignore | 骨架编译过（2026-12-02 完成：fmt/clippy/test 全绿，v4/v6 冒烟通过） | 无 |
| **S1** ✅ | WebDAV 子集 + users + 开放模式（RikkaSync 数据面移植） | **黑盒对拍**：同一套协议测试集（从 Kotlin 测试移植）打 Kotlin/Rust 两个实现，输出语义一致；用 rikkahub/curl 作**测试夹具**跑 LiveSync 全循环（不是兼容承诺，真机验收等长波接收器 M6；2026-12-07 已用 M6-b 真实客户端跑通闭环） | 无 |
| **S2** ✅ | 管理 API + WebUI + 数据搬迁 + 打包（exe/Docker）；沿用 users.json/存储布局（迁移便利，非兼容承诺） | 存量 users.json/数据目录直接启动（2026-12-02 完成：11 项管理面黑盒 + exe/Docker 产物） | S1 |
| **S3** ✅ | AI 代理：/v1 协议冻结（chat + providers CRUD + search）+ lw-ai 接线 + station 侧 provider/key 存储 | longwave 侧 StationProvider e2e：真 key 经电台对话成功；无 key 终端可用（2026-12-03 完成：/v1 冻结 + provider/key 落盘 + 61 项测试 + mock 上游真 TCP 冒烟；真 key e2e 等终端接入验收） | S0（可与 S1/S2 并行，longwave M6 前置） |
| **S4** ✅ | 账号引擎面 `/api`：复用 lw-core/lw-server，每账号会话库/settings/MCP/记忆/附件；provider 投影与 key 注入 | 终端在 LW 终端模式下走 `/api` 完成对话（2026-12-04 完成：6 项引擎黑盒 + 全量 70 项测试 + 真 TCP 冒烟；真实模型 e2e 等终端接入） | S0–S3 |
| **S5** | 部署文档（NAS/VPS/frp 场景）+ 管理界面"AI 账号"页 | 新手照文档 30 分钟自建电台 | S1–S4 |
| **S6** | 增强：流断点续传、（可选）WebPush 通知下行、引擎空闲回收（当前每账号引擎常驻） | 按需 | longwave M6 |

工期感觉：S1 最重（WebDAV 语义边角多，但有 Kotlin 参照+测试可抄）；S3/S4 较轻（引擎现成）。
双线节奏建议：终端 UI 由用户并行设计；M6 的 Station 客户端按 `/api` 契约接入。

进度：**S0–S4 已完成（2026-12-04）**；S5/S6 待开工。开发日志见 `D:\LONGWAVE_archive\docs\LONGWAVE_STATION_LOG.md`，
接口契约见 `D:\LONGWAVE_archive\docs\LONGWAVE_STATION_API.md`（v0.7，共享给终端线）。

S4 实现备注（2026-12-04）：
- `engine.rs`：`EngineHub`（Bearer → 账号 → 懒建 `UserEngine`）；每账号独立
  `conversations.db` / `settings.json` / `files/`，互不可见。
- 路由：直接 merge `lw-server` 的 `api_routes`、`chat_api_routes`、`files_routes`、
  `memory_routes`，另加 `GET /api/settings` 全树读取；SSE 原样透传。
  `/api/{*path}` 的外层通配符参数会在进入引擎路由前清空 request extensions，
  避免内层 `{id}` 路径参数与 `Path` 提取器冲突（500）。
- provider：`/v1/providers` 仍是唯一真源；settings 投影 `apiKey` 恒空；
  `StationAiProvider` 调用前从 secrets 注入 key；`/api/settings/provider*` → 403。
- MCP：每账号 `McpManager` 随 settings 变更 reconcile；工具在电台执行。
- 依赖：`vendor/lw-core`、`vendor/lw-server` 与 `vendor/lw-ai` 同为只读快照，
  `scripts/sync-engine.ps1` 一次同步三个 crate。
- 测试：73 项全绿（28 单元 + 12 管理面 + 8 AI 代理 + 16 WebDAV + 7 引擎 + 2 兼容）；
  新增 mock 上游的端到端 chat 用例，验证 key 只在电台注入、终端拿不到明文；
  真 TCP 冒烟覆盖 `/api/settings`、`/api/conversations`、provider 投影与 key 落盘边界。
- 管理界面（2026-12-06，D20）：单文件 WebUI 按终端参考重做视觉（oklch 明暗主题、
  无边框列表/统计、下划线输入、Geist Mono + HarmonyOS Sans SC 三档字重），
  端点与交互不变；顺带修复“账号尚无同步数据时文件页 403”的空列表行为。
- 首次启动注册（2026-12-06，D21）：无账号时 `/admin/` 直接进入注册页，`POST /admin/api/setup`
  原子创建第一个管理员并自动登录；已初始化后返回 409，入口永久关闭。
- 管理端 AI 引擎（2026-12-07，D22）：`admin_ai.rs` 提供 `/admin/api/ai/providers*` 与
  `/admin/api/ai/settings`，按 `?user=` 隔离并复用 `ProviderStore`；key 只回 `hasKey`，
  settings 仅开放默认模型/提示词白名单，写 provider 后同步该账号引擎投影；语音服务不做。
  同批用 `scripts/sync-engine.ps1` 刷新 lw-ai/lw-core/lw-server 快照。
- M6-b 联调（2026-12-07）：终端 `lw_core::sync::SyncEngine` 直接打真实电台 `/dav`
  （TCP + Bearer + 真实磁盘）跑全闭环测试；`/dav` PUT 改唯一临时名、PUT/MOVE 文件→文件
  原子 rename，协议语义不变。结论：电台数据面满足 M6-b，终端 LW only 可直接开同步；
  电台 `/api` 不挂终端本地控制面 `/api/sync/*`、`/api/backup/*`。

S3 实现备注（2026-12-03）：
- `providers.rs`：按账号隔离的 provider 元数据（`providers.json`）+ key 独立文件
  （`provider-secrets.json`，Unix 0600）；kind 支持 openai/tavily/brave/serpapi。
- `ai.rs`：`/v1` Bearer 鉴权、providers CRUD、chat SSE 信封 `{v,seq,event}`、search 归一化。
- lw-ai：仓库内 `vendor/lw-ai/` 只读快照（CI 自包含），`scripts/sync-lw-ai.ps1` 从姊妹仓库同步；
  发布前按 D8 切 git tag。
- 测试：61 项全绿（24 单元 + 11 管理面 + 8 AI 代理 + 16 WebDAV + 2 存量兼容）；
  真 TCP 冒烟覆盖建 provider、mock 上游 chat SSE、search、key 落盘、吊销后 401。

S2 实现备注（2026-12-02）：
- `admin.rs`：状态/配置/用户/token/日志/文件/磁盘浏览；Basic 或管理员 Bearer 鉴权。
- WebUI：内嵌单文件（`src/webui/index.html`），状态/用户/终端令牌/文件/日志/设置六页；
  2026-12-06 按 D20 重做视觉。
- 数据搬迁：`storage.rs` 热切换 + 失败回滚；配置合并写回保留 `adminUser` 等未知字段。
- token：管理端签发 / 吊销；删除用户连带吊销其 token（D9）。2026-12-08 起明文与哈希一并保存，管理端可再次展示/复制（D23）。
- 打包：多阶段 `Dockerfile` + `docker-compose.yml`；`scripts/package-windows.ps1` 出 zip。
- 许可证：MIT（`LICENSE` + `NOTICE`；D16，2026-12-08 起由 AGPL-3.0 改挂）。
- 测试：45 项全绿（16 单元 + 11 管理面 + 16 WebDAV + 2 存量兼容）。

S1 实现备注（2026-12-02）：
- Rust 模块：`users.rs`（bcrypt + users.json 兼容）、`tokens.rs`（sha256 + 明文 Bearer，可吊销）、
  `storage.rs`（可切换数据根 + 迁移/回滚）、`access_log.rs`（环形缓冲 + JSONL）、`dav.rs`（八方法）。
- 测试：Rust 30 项（12 单元 + 16 DAV 黑盒 + 2 存量兼容）全绿；Kotlin 参照 26 项 `--rerun-tasks` 全绿。
- 真机冒烟：Basic/Bearer、MKCOL/PUT/MOVE/PROPFIND、401、bcrypt 落盘；token 鉴权字段为 sha256（D23 后另存明文供管理端展示）。
- 提前落地 D9 的 Bearer 存储（`tokens.json`，`--token user:token` 引导），管理端签发/吊销留 S2；D23 起明文与哈希一并保存，便于管理端复制到终端。
- 真机 e2e 等长波接收器 M6；S1 后按 D6 打 tag `kotlin-reference-s1` 留档，Kotlin 代码已移除。

## 8. 决策状态

拍板点已全部确认，见 §0.5 决策记录（D1–D23）。后续新决策继续追加到该表。

## 9. 随开工落实的细节（已定，无需再议）

- 主题配色：默认本地、可选同步（统一表格两处口径）。
- 表格《Longwave全平台功能.xlsx》待修正：「关于」行的"账号内全设备同步"是填充笔误；
  「LW终端」页与主表对主题配色的口径统一为"本地，可选同步"；术语统一为"电台/终端"。
