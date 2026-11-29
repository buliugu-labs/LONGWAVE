# RikkaHub Windows 移植 —— 开发归档文档（V1.1 基线）

> 更新：2026-11-29。这是移植线 V1.0→V1.1 的**完整改动归档 + 后端全景**，供新坑（新项目）直接引用已知信息。
> 阅读顺序建议：§1 速览 → §4 后端 → §5 同步 → §10 构建/环境 → §13 给新坑的交接。

---

## 1. 仓库与版本基线

- **仓库**：单 git 仓库 `D:\dev\rikkahub`（`rikkahub-master/` 是代码目录，**不是独立仓库**；文档在仓库根）。
- **基线**：`8e68337` 之前 = 上游 RikkaHub Android master 快照（2026-11 中旬，数据库 schema v34）。全部移植改动共 **49 个提交**，`git log --oneline --reverse` 即完整开发史（batch1→16 + sync + memory + V1.0/V1.1）。
- **当前版本**：`V1.1.0`（`desktop/build.gradle.kts project.version`）。
- **发布布局**（平行目录，可回滚）：
  - `D:\RikkaHub\Rikkahub 1.0` = V1.0（`6754167` 镜像）
  - `D:\RikkaHub\Rikkahub 1.1` = V1.1（`b9dcec0` 镜像，运行中）
  - 两者共享 `%APPDATA%\RikkaHub\data` 数据目录，实时同步 revision 连续。
- 文档索引：
  - `MIGRATION_PROGRESS(11-26-0009).md` —— 逐 batch 流水账（含每批踩坑）
  - `WINDOWS_PORT_INTEGRATION_REPORT.md` —— 移动端对接报告（协议摘要 + Android 适配清单 + 坑清单）
  - `rikkahub-master/docs/LIVE_SYNC_PROTOCOL.md` —— **同步协议规范（单一事实来源）**
  - `rikkahub-master/sync-server/README.md` —— 同步服务端用法/产品化路线

## 2. 模块地图（相对上游）

| 模块 | 状态 | 说明 |
|---|---|---|
| `:common` `:document` `:mediagen` `:oauth` `:ai` `:search` | 转为纯 JVM | slf4j shim 替代 android.util.Log；aliyun+tencent 镜像 |
| `:core` | **新建（内容自 app 模块拆出）** | 实体/DAO/DB/datastore/repos/会话/工具/ChatService/MCP/记忆 |
| `:web` | 改造 | 承载 app 内嵌 WebApi 的全部 Ktor 路由 + 静态 web-ui 资源 |
| `:desktop` | **新建** | JVM 桌面壳（Edge app 窗口 + 托盘 + jpackage） |
| `:sync-server` | **新建** | 自研 WebDAV 子集后端（测试用，可产品化） |
| `:app` `:speech` `:material3` `:ui` `:workspace` `:terminal` | settings.gradle.kts 注释停用 | Android 侧代码原样保留，未动 |
| `web-ui/` | React 应用（上游即有） | 页面大举重建（见 §9） |

## 3. :core JVM 移植细节（batch 1–10，全部有回归测试）

1. **DB**：Room 3.0.3 + `BundledSQLiteDriver`（`room3-probe` 工具先验证过 FTS5+trigram 中文子串）。AppDatabase v34，25 auto + 8 manual 迁移照搬；`ColumnTypeConverters`；suspend `SQLiteConnection` API；PagingSource 延后（JVM 用 LIMIT/OFFSET）。
2. **AppPaths**（`data/paths/`）：`defaultAppRootDir()` = `%APPDATA%\RikkaHub`（Windows）；`DesktopAppPaths` 实现；DB 文件 `data/rikka_hub`，附件 `data/files/`。
3. **FTS**：`MessageFtsManager` 重写为 trigram——≥3 字用 `MATCH`+`snippet()`，短词回退 `LIKE`。安卓备份里的 `simple` 虚表导入前 `repairFtsTokenizer` DROP + onOpen 重建 + 启动后 `rebuildAllIndexes()`。
4. **data/model**：Conversation/Assistant/ConversationConfig 等；`files: Uri`→`List<String>` 路径；`fillModelSnapshots` 与 Settings 解耦；`DEFAULT_ASSISTANT_ID` 内联。
5. **datastore**：Settings/SettingsFields/Ext/Normalization + `PreferencesStore` JVM 化（datastore-preferences 1.3.0 JVM），V1–V5 迁移，McpServerConfig/S3Config 等。
6. **repos/FilesManager**、**ConversationSession/inbox**、**transformer 管线**、**skills 层**（snakeyaml frontmatter）。
7. **MCP 运行时**：McpManager/SessionRegistry/OAuthCoordinator（MCP SDK 有 JVM 变体）。
8. **工具层**：chat/memory/search/skills/conversation tools + 桌面安全 local tools（AWT 剪贴板；quickjs-kt-jvm Windows 验证）。
9. **ChatRequestFactory + MemoryConsolidator**；ConversationConfig resolver 函数补全。
10. **ChatService** 生成主编排（无前台服务/shell）；ApiException 归入 core；fake-provider 端到端 smoke test。
- **DI**：全程无 Koin，手工构造注入。安卓代码的 Compose-only 描述元数据在移植处剥离。

## 4. Web 后端全景（`:web`）

- Ktor 3.6.1 **CIO**，桌面形态绑 `127.0.0.1:8080`（`--port` 可改）。静态 web-ui 从 classpath `/static` 服务（`web/src/main/resources/static`，由 `:web:buildWebUi` 产出复制进去）。
- **JWT 可选**：`webServerJwtEnabled` 设置 + `WebJwt.kt`（默认关，桌面单用户假设）。
- **组装**：`Application.configureWebApi(chatService, conversationRepo, folderRepo, settingsStore, filesManager, providerManager, filesDir, assetsDir?, backupManager?, liveSyncService?, memoryRepository?, memoryConsolidationScheduler?)` —— 功能路由全部**可选参数挂载**，`WebServerManager` 透传。挂新路由 = 加可选参数 + route 函数，两处装配点（configureWebApi / WebServerManager）同步。
- **硬规矩**：响应必须 `@Serializable` DTO（kotlinx 拒收混型 Map，会崩 "Serializing collections of different element types"）。
- **multipart 上限已提到 2GB**（备份导入，Ktor 默认 50MiB 不够）。

### 路由表（`web/.../routes/`）

| 文件 | 端点要点 |
|---|---|
| SettingsRoutes | `/settings/assistant`（选助手）、`/assistant/model`、providers CRUD、模型拉取、全局默认模型、`/settings/patch`（整 Settings 局部 patch） |
| ConversationRoutes | 列表（`GET /conversations?limit=` **直接返回数组**）、单条、`{id}/title`（**不推进 updateAt**！）、messages、regenerate 等 |
| FolderRoutes / FilesRoutes | 文件夹 CRUD；文件上传下载（Context→File dirs） |
| EventsRoutes | SSE 事件流（设置变更/生成进度） |
| AIIconRoutes | 图标生成（classpath /icons） |
| BackupRoutes | `POST /backup/export`（zip 附件）、`POST /backup/import`（multipart）、`GET /backup/status` |
| SyncRoutes | `GET /sync/status`、`POST /sync/run`、`POST /sync/test` |
| MemoryRoutes | 见 §7 |

## 5. 实时同步（Live Sync v1）★核心资产

规范：`docs/LIVE_SYNC_PROTOCOL.md`；引擎代码全部平台无关（`core/.../data/sync/live/`：SyncStorage/WebDavSyncStorage、SyncModels(SyncProtocol)、SyncObjectSource、LiveSyncSources（6 源）、LiveSyncEngine、LiveSyncService）。

- 布局：`<WebDavConfig.path>/live/`，`manifest.json` 唯一枚举入口（sha256/size/updatedAt/…），`conflicts/<path>@<rev>` 存输家副本。
- 粒度：会话/记忆/附件文件=每实体一对象；settings/folders/favorites=整对象 LWW。
- 每轮：拉 manifest → 本地 marker diff → 先拉后推 → 远端删除传播 → 条件写 manifest（tmp+MOVE，不支持 MOVE 降级直写）。
- marker 语义（**易错点**）：会话 marker = `u:{updateAt};t:{title};p:{isPinned}`（标题/置顶不推进 updateAt，必须拼进 marker）。
- 基线/身份：`dataDir/live-sync/baseline-<deviceId>.json` + `dataDir/sync-device-id`；`webDavConfig.liveSyncEnabled` 开关；UI 在 WebDAV 备份 tab（开关/状态/测试/立即同步）。
- **不变式**：零变更周期绝不重写 manifest/baseline（限速服务器必须）；manifest 缺失或 writer 为空时强制重写（修复路径）；manifest 整个不存在 = 视为远端重置（只重推，**不**传播删除）。
- 已修的两个真 bug：push 循环会复活远端已删对象（push 前快照 remoteDeletedPaths 跳过）；marker 盲区。
- 已验证场景（全绿）：首推 91 对象 / 零变更静默 / 远端改→拉取 / 双改→冲突副本+LWW / 远端删→本地删 / 收敛。
- v1 已知取舍：**无墓碑**（离线设备的过期编辑会被 LWW 覆盖）；历史只留最新。

## 6. 备份体系

- zip 契约与安卓 v34 一致：`settings.json` + `launchCount` + `rikka_hub.db` + upload/skills/fonts/media_creation（跳 `.part`）。
- 快照 `VACUUM main INTO`（writer connection），`wal_checkpoint(TRUNCATE)` + `integrity_check`。
- **PendingRestore 三段式**（journal/原子 move/可续跑/失败隔离），启动时最先 `applyPendingRestore`。
- 跨端回归验证过：手机备份 → 桌面 16 会话/73 文件/中文 FTS trigram 检索全绿。
- WebDAV 手动备份（上游功能）保留；与 live 同步互不冲突（live 走 `/live/` 子目录）。

## 7. 记忆（助手记忆库）

- core 语义：`MemoryRepository`（乐观锁写，version=内容 hash）、`MemoryFile.contentWith` 拼 frontmatter、`MemoryTools` 6 工具已接 ChatService、`MemoryConsolidator + MemoryConsolidationScheduler`（auto-dream，按 pending turns 阈值整理）。
- Web API（`MemoryRoutes.kt`）：`GET /memory/files`（列表+整理状态）、`GET/POST/DELETE /memory/file`（写带 version → 409；非法路径 → 400）、`GET /memory/consolidation`、`POST /memory/organize`（fire-and-forget，前端 3s 轮询 running）。assistantId→memoryId：`useGlobalMemory` 归并 `__global__`。
- web-ui：助手详情→记忆 tab = 文件列表（复刻 core `groupByDirectory`：固定文件置顶+目录序）+ 编辑对话框（标题/别名/描述/正文）+ 删除确认 + 整理状态行/立即整理。

## 8. `:sync-server`（自研 WebDAV 后端）—— 架构归档

**定位**：给实时同步当对端的 WebDAV 服务框架。纯 Ktor 3.6 CIO + java.io 文件系统即存储，零外部依赖、零数据库。当前定位开发联调，但架构即产品雏形。

### 8.1 源码结构（`sync-server/src/main/java/me/rerere/syncserver/`）

| 文件 | 行数 | 职责 |
|---|---|---|
| `Main.kt` | ~90 | 入口：`parseArgs`（`sync-server.json` 先行、CLI 覆盖）→ `embeddedServer(CIO)` → 路由注册 |
| `SyncServerConfig.kt` | 20 | `@Serializable`：host(默认 127.0.0.1)/port(19080)/root(“webdav-data”)/mount(“/dav”)/users(map)；**users 空 = 不鉴权** |
| `WebDavHandler.kt` | 273 | 全部 WebDAV 语义：认证、路径防护、八方法处理、PROPFIND XML 手写 |

### 8.2 路由注册的坑

Ktor 的 `route(path, method)` 只分发**注册过的** HttpMethod，PROPFIND/MOVE/MKCOL 这类自定义方法不注册就直接 405。所以 `Main.kt` 对 8 个方法逐个注册 `route(mountPath, m)` + `route("{tail...}", m)` 两层（挂载点本身 + 子路径都进同一 handler）。`mount` 必须非空（启动即校验）。

### 8.3 请求管线（`WebDavHandler.handle`）

```
method ∈ 白名单? ─否→ 405
OPTIONS 允许匿名（能力探测无泄露）；其余 → Basic Auth（users 空则放行；失败 401 + WWW-Authenticate）
relativePath：ktor path()（已 URL 解码）→ 剥 mount 前缀 → 分段滤 . 与 ..（含 .. 直接 403）
safeFile：相对路径 → canonicalFile 后校验仍在 root 内（双保险防符号链接/编码越界）
→ 按方法分发
```

### 8.4 方法语义细节（客户端兼容性都藏在这里）

- **OPTIONS**：回 `DAV: 1` + `MS-Author-Via` + `Allow` 头（RikkaHub 探活用）。
- **GET/HEAD**：整个 `readBytes` 响应（开发量级够用；产品化要换流式）；目录 GET → 405（提示用 PROPFIND）；带 `Last-Modified`。
- **PUT**：**自动 mkdirs 父目录**（偏离严格 WebDAV，为坚果云式客户端容错；这也是 RikkaHub 引擎敢直接 PUT 深层路径的原因）；新建 201 / 覆盖 204；流式落盘（`receiveChannel().toInputStream()`，不整读内存）。
- **DELETE**：目录 `deleteRecursively`；不存在 404（**幂等靠客户端侧吞 404**，见 SyncStorage）。
- **MKCOL**：已存在 405 / 名字被文件占 409 / 父目录缺 409；客户端 `ensureRoot` 对 405/403 都容错（不同服务器行为不一）。
- **MOVE**：`Destination` 支持绝对 URL 和相对路径（RikkaHub 发绝对 URL）；`Overwrite: F` 且目标存在 → 405；同名直接 204；`renameTo` 失败降级 copy+delete（跨卷）。manifest 原子写（tmp+MOVE）依赖此方法。
- **PROPFIND**：Depth 0/1（infinity 按 1 处理）；multistatus XML 手写字符串拼接（`xmlEscape` 防注入）；属性只回 displayname/resourcetype/getcontentlength/getcontenttype/getlastmodified，够 RikkaHub 枚举与 mtime 调试用。**207 Multi-Status**。
- **不支持**：锁（PROPATCH/LOCK 全套）、etag/If-* 条件请求、Range。对当前协议足够（manifest 并发正确性靠客户端 tmp+MOVE 单写者）。

### 8.5 安全边界（重要）

Basic Auth 明文密码、无 TLS、users 存明文 json——**设计前提就是本机/局域网联调**。产品化三件事里 HTTPS 排第一；users 建议改 bcrypt。路径防护（`..` 过滤 + canonical 校验 + mount 剥离）已完备，这部分可直接复用。

### 8.6 启动与用法

```bat
gradlew :sync-server:run --args="--port 19080 --root ./webdav-data --user rikka:secret"
:: 或脱管后台（重启机器后要再起）：scripts/run-syncserver.cmd
:: 客户端 WebDavConfig 填：url=http://127.0.0.1:19080/dav  path 留空
```

配置优先级：CLI 参数 > `sync-server.json`（`--config` 指定路径）> 内置默认。

### 8.7 产品化缺口清单（新坑如果接手）

1. HTTPS（Caddy 反代说明 / 内建自签引导）；2. 管理 WebUI（用户/配额/同步日志诊断）；3. 打包 .msi（jpackage）+ Docker/systemd；4. per-user root 隔离 + 密码哈希；5. 流式 GET + 大文件 Range；6. etag/If-Unmodified-Since 条件写（给 manifest 上双保险）；7. 可选：WebDAV 锁子集（防多客户端同写 manifest）。

- 协议是标准 WebDAV 子集，**客户端零改动**即可换真实服务器（坚果云等已兼容 MOVE 降级路径）。

## 9. web-ui（`rikkahub-master/web-ui/`）

- 栈：React 19.2.4 + React Router 7.13（框架模式）+ Tailwind 4 + Vite 7 + TS 5.9 + react-i18next 16.5。
- 构建产物由 `:web:buildWebUi` 复制进 `:web` resources；桌面 exe 打包依赖该任务（改了前端务必重跑 build 再 jpackage，否则镜像里还是旧资源——buildWebUi 有输入追踪，正常会重跑）。
- 已建页面：聊天主界面、设置（移动端二级菜单风格：模型与服务/助手/数据与设置）、**助手详情六分节**（基础/提示词/扩展/记忆/本地工具）、WebDAV tab 的 LiveSyncPanel、记忆文件 CRUD、关于（V1.1）。
- 约定：API 走 `services/api.ts`（get/post/patch/delete）；DTO 同步维护在 `types/dto.ts`；i18n 键在 `app/locales/{en-US,zh-CN}/common.json`——**无顶层通用键**，用 `settings_page.save/cancel`、`assistant_page.delete` 这类段内键；页面组件带注释对齐安卓语义。
- 小怪癖：助手子页**直接深链**偶尔重定向回 /settings（首屏数据竞态），点击导航正常。

## 10. 环境与构建配方

| 项 | 值 |
|---|---|
| JDK | 21（`C:\Program Files\Java\jdk-21.0.11`） |
| Gradle | 9.6.0（腾讯镜像 wrapper）；`org.gradle.jvmargs=-Xmx8g -Dfile.encoding=UTF-8` |
| Kotlin | 2.4.21；coroutines 1.11.0；serialization-json 1.12.0；ktor 3.6.1；Room3 3.0.3 |
| 前端 | pnpm（web-ui），`pnpm exec tsc --noEmit` 做 typecheck |
| 测试端点 | LAN OpenAI 兼容 `http://192.168.1.21:8080/v1`（无 key）；`SeedTool`/`seedArgs` 默认写它 |

常用命令（均在 `rikkahub-master/` 下）：

```bat
gradlew.bat :desktop:run                        -- 开发起桌面（Web API 127.0.0.1:8080）
gradlew.bat :search:test --tests <X>            -- 单模块测试
gradlew.bat :web:buildWebUi                     -- 前端构建并注入 :web resources
gradlew.bat :desktop:jpackageImage --no-configuration-cache   -- 打 app-image（依赖 installDist+jlinkRuntime+buildWebUi）
```

**硬性注意**（全部踩过）：
1. 重编 `:core/:web/:desktop` 前杀光所有跑着的 RikkaHub/sync-server JVM（Windows 类文件锁）。
2. jpackage 与 configuration cache 不兼容（任务 `notCompatibleWithConfigurationCache`）。
3. 仓库路径必须是纯 ASCII（Gradle worker argfile 在中文路径下被按 GBK 解码炸）。
4. PowerShell 处理含中文的 UTF-8 文件禁用 `-replace`+`Set-Content`（无 BOM 按 GBK 读→mojibake），用显式 `[System.IO.File]::WriteAllText(..., UTF8Encoding($false))`。
5. jsoup 1.23 签名带 jspecify `@Nullable`：JVM 模块需 `compileOnly("org.jspecify:jspecify:1.0.0")`（:search 已加）。

## 11. :search / 联网搜索现状

- **V1.0 修复**：删 Bing 的 `Connection: keep-alive` 头（JDK `HttpURLConnection` 底层 java.net.http 抛 restricted header；安卓 OkHttp 无此限制）。
- **V1.1 强化**（仅 BingSearchService）：广告块过滤（b_ad/data-bing-ad/「广告」徽标）、`ck/a` 跳转 base64url 还原真实 URL、www/cn 双节点轮换、空结果/异常退避重试×3、captcha 页检测（报「临时限流」）、主机+路径去重、snippet 多级选择器。三查询冒烟各 10 条干净结果。
- 免费 Bing 抓取的高频限流墙无法根除——限流时现在是**明确报错**而不是脏数据。其他源（Exa/Tavily/SearXNG…）未动。

## 12. 桌面壳（`:desktop`）

- `Main.kt`：解析 `--data-dir --port --plain-browser`；`applyPendingRestore` → `DesktopApp(paths)` 手工 DI → 起 `WebServerManager`(127.0.0.1) → 找 Edge 装 `--app=` 独立窗口（`--user-data-dir` 独立）→ AWT 托盘。
- 端口冲突处理：`ServerSocket` 探活。slf4j-simple runtime 让 Ktor 异常可见。
- `DesktopApp` 持有 `memoryConsolidationScheduler` 等成员，供 `configureWebApi` 透传。
- 打包：`jlinkRuntime`（最小 JRE，含 java.desktop 等）→ `jpackageImage`（`--app-version` 已参数化）。装到平行目录即多版本共存。

## 13. 给新坑的交接 ★

- **可直接复用**：`core/data/sync/**`（同步引擎+WebDAV 客户端，平台无关）、`docs/LIVE_SYNC_PROTOCOL.md`、`sync-server`、web 路由的 DTO/可选参数挂载模式、web-ui 组件与 i18n 约定、备份 PendingRestore。
- **对接报告**先读 `WINDOWS_PORT_INTEGRATION_REPORT.md` §五（移动端 7 步清单，含 Android 生命周期差异）。
- **测试脚本资产**（已固化进 `rikkahub-master/scripts/`）：`run-syncserver.cmd`（起 sync-server）、`e2e-pull.ps1`（拉取/零变更）、`e2e-conflict-delete.ps1`（冲突副本/删除传播/收敛）、`e2e-memory.ps1`（记忆 API 全链路）、`CloneConv.java`（sqlite 建测试会话探针，androidx.sqlite JVM API：`bindLong`/`step`）。路径内嵌本机临时目录，换机器时按需改头部的 `$base`/api 常量。
- **遗留 TODO / 建议**：
  1. 墓碑机制（软删 + tombstone 对象）解决离线覆盖。
  2. 同步改 push 通知（SSE/WebSocket 唤醒）替代 30s 轮询。
  3. sync-server 产品化三步（WebUI/.msi/HTTPS）。
  4. 附件大文件：分块或 S3 型 `SyncStorage` 实现（接口已留好）。
  5. 深链竞态小修（路由 loader）。
  6. `:speech`/`:workspace`/`:terminal` 尚未 JVM 化（桌面版没做语音和本地 shell 终端）。
  7. Bing 之外的免费源（如 SearXNG 自建）接入引导。
  8. e2e 脚本入仓库 + CI（现在在 Temp 目录）。
- **数据现场**：桌面 17 会话（含 11 个真实记忆文件导入自手机备份）；live 云端对象 ~91+；sync-server 数据 `%TEMP%\opencode\webdav-data`（重启机器会清，可先备份该目录）。
