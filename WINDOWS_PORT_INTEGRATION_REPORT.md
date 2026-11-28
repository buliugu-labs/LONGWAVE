# RikkaHub Windows 移植 & 移动端实时同步对接报告

> 生成日期：2026-11-28。对应代码仓库 `rikkahub-master`（master 分支），提交链末端 `9c68af5`。
> 本文是移植工作总结 + **移动端接入实时同步的对接指南**。协议细节的单一事实来源是 `rikkahub-master/docs/LIVE_SYNC_PROTOCOL.md`，本文只给摘要与实现注记，不重复其规范内容。

---

## 一、目标与完成范围（Route A）

把 RikkaHub（Android Kotlin/Compose LLM 客户端）跑上 Windows，路线为**原地移植**：

```
Android :app (Compose UI + Koin)          ——  保持原样，另起项目对接实时同步
Windows :core (JVM, 原地改造)
      :web   —— Ktor 后端，承载全部 REST/SSE API
      :desktop —— JVM 桌面壳（Edge --app 窗口 + jlink/jpackage app-image）
      :sync-server —— 自研 WebDAV 子集后端（联调用，含产品化路线）
```

已完成（各阶段验证均为 编译 + typecheck + 真机 E2E 全绿）：

| 阶段 | 内容 |
|---|---|
| 1–14 | :core JVM 化（Room3 + sqlite-bundled-jvm、无 Koin 手工 DI）、ChatService 生成主流程、工具层、MCP 运行时、MemoryConsolidator（auto-dream） |
| 15 | web-ui（React）全部设置页/助手详情页，移动端二级菜单风格 |
| 16 | 本地备份导出/导入（与安卓 v34 zip 契约互通，FTS trigram 自动重建） |
| 17 | WebDAV **实时同步**数据面 + 引擎 + 服务 + Web API + UI 开关 |
| 18 | 助手**记忆文件** Web 化（CRUD + 整理入口，对齐安卓 AssistantMemoryPage） |

---

## 二、JVM 移植要点（给任何后续平台移植者）

- **Room 3 + `BundledSQLiteDriver`**：无需系统 sqlite；`message_fts` 虚表用 `trigram` 分词器替代安卓侧 libsimple `simple`，导入安卓备份时 `repairFtsTokenizer` 先 DROP 旧虚表、Room onOpen 重建、启动后 `rebuildAllIndexes()` 重灌。
- **无 Koin**：`:web`/`:desktop` 用手工构造注入（`WebApiModule.configureWebApi(...)` 可选参数逐个挂载依赖），依赖关系全部显式。
- **纯 java.io 的部分可逐行照搬**：PendingRestore（三段式原子恢复）、zip 备份契约、VACUUM INTO 快照。
- **锁文件坑**：Windows 上重编 `:core/:web/:desktop` 前必须杀掉所有在跑的 RikkaHub JVM 进程，否则类文件锁导致编译失败。

## 三、Web API 面（`:web`，监听 127.0.0.1:8080）

路由文件在 `web/src/main/java/me/rerere/rikkahub/web/routes/`：

`/api/{settings, conversations, folders, files, backup, sync, memory, ai-icon, events}` + 静态 web-ui。

- **约定**：所有响应必须用 `@Serializable` DTO。Ktor kotlinx-serialization 拒绝混型 `Map<String, Any>`（报 "Serializing collections of different element types"），这是踩过的坑。
- **鉴权**：桌面形态仅绑 127.0.0.1、无鉴权（本机单用户假设）。若要暴露局域网，需自行加 token 中间件，路由层无此逻辑。
- **事件**：`/api/events` SSE 推送设置变更/同步状态等。
- **同步 API**：`GET /api/sync/status`、`POST /api/sync/run`（立即跑一轮）、`POST /api/sync/test`（连通性）。
- **记忆 API**：`GET /api/memory/files?assistantId=`、`GET|POST|DELETE /api/memory/file`（写带 version 乐观锁 → 409、非法路径 → 400）、`GET /api/memory/consolidation`、`POST /api/memory/organize`（fire-and-forget，前端轮询 running）。assistantId 由后端解析为 memoryId（开全局记忆时归并 `__global__`）。

## 四、实时同步（协议摘要 + 引擎实现注记）

协议全文见 `docs/LIVE_SYNC_PROTOCOL.md`。要点：

- 布局：`<WebDavConfig.path>/live/`，**`manifest.json` 是唯一枚举入口**，每对象记录 `sha256/size/updatedAt`；`conflicts/` 存冲突输家副本。
- 粒度：conversations/memories/files 每实体一对象；settings/folders/favorites 整对象 LWW。历史只保留最新（无版本链）。
- 每轮流程：拉 manifest → 本地 marker diff → 先拉后推 → 远端删除传播 → 条件写 manifest（tmp+MOVE 原子写，不支持 MOVE 的服务器降级直写）。
- 冲突：本地与远端都相对 baseline 变化 → LWW（updatedAt），输家先复制进 `conflicts/<path>@<rev>` 再覆盖。
- 基线：`dataDir/live-sync/baseline-<deviceId>.json`；设备身份 `dataDir/sync-device-id`。

引擎（`core/.../data/sync/live/`，**平台无关**）：

| 文件 | 职责 |
|---|---|
| `SyncStorage.kt` | 存储最小抽象（probe/ensureRoot/get/put/delete/move）+ `WebDavSyncStorage` 实现（复用 `data/sync/webdav/WebDavClient`，同样平台无关） |
| `SyncModels.kt` | manifest/对象 DTO、`SyncProtocol`（路径约定、json 实例） |
| `SyncObjectSource.kt` | 实体源接口：`enumerateLocal/readLocal/writeLocal/deleteLocal/localUpdatedAt` |
| `LiveSyncSources.kt` | 6 个源（会话/消息文件/记忆/设置/文件夹/收藏）+ applyRemote 落库 |
| `LiveSyncEngine.kt` | 一轮同步的完整编排（三方合并、冲突副本、删除传播） |
| `LiveSyncService.kt` | 30s 轮询 + 5s debounce + 状态流（UI 直接 collect） |

### 已验证场景（桌面 ↔ :sync-server 全绿）

1. 首推 91 对象（16 会话 + 72 附件 + 设置 + 11 记忆文件）。
2. **无变更轮零写入**（不白写 manifest——限速服务器如坚果云的硬要求）。
3. 远端改 → 本地拉取生效。
4. 双端同改 → `conflicts/` 副本保留输家 + LWW 赢家落本地。
5. 远端删 → 本地删（引擎修复见坑 ⑤）。
6. 删除传播后继续零变更静默收敛。

## 五、移动端对接指南（Android 项目要做什么）

`sync/live` 与 `sync/webdav` 包是**平台无关 Kotlin**（ktor HttpClient + coroutines + Room DAO），理论上可整包回迁安卓工程。Android 侧增量工作：

1. **回迁代码**：把上述包合入安卓的 :core（或保持共享 :core 模块）。依赖只有 ktor-client、DataStore、Room——安卓工程已有。
2. **DataStore 字段**：`WebDavConfig` 增加 `liveSyncEnabled`（默认 false，兼容旧数据）。
3. **DI 注册**：安卓用 Koin——注册 `WebDavSyncStorage/LiveSyncEngine/LiveSyncService` 单例，`LiveSyncService` 依赖的 `ConversationDAO`、各 Repository、`SettingsStore` 在安卓全部现成。
4. **生命周期（Android 独有差异，最重要）**：
   - 前台：与桌面一致跑 30s 轮询（`LiveSyncService` 内建）。
   - 后台：**不能**指望进程存活。建议进 `LiveSyncService` 加 `scope`，App 进后台时由 WorkManager 周期任务（≥15min）或聊天完成事件触发 `syncNow()`；5s debounce 已保证对话结束时不会与生成流量抢带宽。
   - 可选加前台服务通知保持常驻（同 chat generation 的做法）。
5. **冲突/删除语义**：与桌面一致，无平台分支；墓碑（软删）v1 未做——多设备删除靠 baseline∖manifest 推断，**离线超过一轮的其他设备其本地编辑会被 LWW 覆盖**，这是 v1 已知取舍，报告在此处标注，移动端 UI 可在 `conflicts/` 出现后提示用户。
6. **UI**：安卓 WebDAV 设置页加同款开关 + 状态行（轮询 `LiveSyncService.status`），可参考 web-ui `settings/webdav-tab.tsx` 的 LiveSyncPanel。
7. **记忆**：安卓 AssistantMemoryPage 已完整，无需改动；只要 :core 合入了本次的乐观锁写路径（`MemoryFile.contentWith`），双端行为一致。

## 六、:sync-server 产品化路线

现状：Ktor CIO 纯 JVM，WebDAV 子集（OPTIONS/GET/HEAD/PUT 自动建父目录/DELETE recursive/MKCOL 幂等 405-ok/PROPFIND 0-1/MOVE）+ Basic Auth + 文件系统存储，`--port --root --user` 起服务。

路线（见 `sync-server/README.md`）：① 管理 WebUI（用户/用量/同步诊断）→ ② 打包 Windows .msi（jpackage）+ Docker/systemd → ③ HTTPS（Caddy 反代或内建自签）。协议本身是标准 WebDAV 子集，产品化仅影响服务端，**客户端零改动**；坚果云等第三方服务器也已兼容（MOVE 不支持时自动降级）。

## 七、踩坑清单（跨平台移植/同步通用）

1. **kotlinx-serialization 拒绝混型 Map** → 路由响应一律 typed DTO。
2. **会话改标题/置顶不推进 `updateAt`**（`updateTitle/updatePin` 语义如此）→ 同步 marker 必须拼上 `title/isPinned`（`9c68af5`），否则是永久盲区；安卓回迁时同样适用。
3. **push 循环会复活远端已删对象** → push 前先快照 `baseline - manifest` 为 remoteDeleted 集并跳过（`e26e697`）。
4. **manifest 整个缺失 ≠ 全部远端删除**（服务器清空/迁移场景）→ 护栏：此时只重推、不传播删除。
5. **无变更周期必须跳过 manifest 重写与 baseline 落盘**（限速服务器 30s 一轮白写不可接受）；manifest 缺失/损坏/无 writer 时仍强制重写作为修复路径。
6. **模拟对端编辑要把对象内 `updateAt` 一起推到未来**，否则引擎按 updatedAt 仲裁会正确拒绝"过期"版本——测试脚本要模拟真实客户端行为。
7. **Windows 文件锁**：重编前杀进程；`gradlew :desktop:run` 后台任务要等应用退出才结束，**探测 8080 端口即可确认就绪**，不要等任务完成通知。
8. PowerShell 对含中文的 UTF-8 文件做 `-replace`+`Set-Content` 会产生 mojibake（无 BOM 被按 GBK 读），跨平台脚本一律用显式 UTF8Encoding 或别的编辑方式。
9. **Jsoup 在 JVM 上走 JDK `HttpURLConnection`（底层 java.net.http）**：设置 `Connection` 等受限头会直接抛 `IllegalArgumentException: restricted header name`（OkHttp 无此限制，安卓端不报错）。移植后联网搜索全挂就是这个（`6754167`，删掉 Bing 的 keep-alive 头即可）。

## 八、测试资产

- `docs/LIVE_SYNC_PROTOCOL.md` — 协议规范（单一事实来源）
- `sync-server/README.md` — 服务端用法与路线
- E2E 脚本（本机 `%TEMP%\opencode\`）：`e2e-pull.ps1`（拉取/零变更）、`e2e-conflict-delete.ps1`（冲突副本/删除传播/收敛）、`e2e-memory.ps1`（记忆 API 全链路：建→读→版本覆盖→409→400→删）
- 进度分节记录：外层仓库 `MIGRATION_PROGRESS(11-26-0009).md`（四之七之十二、十三两节为同步与记忆）

## 九、已知边界（v1 明确不做）

- 无墓碑：跨设备删除靠基线推断（见 §5.5 的离线覆盖风险）。
- 附件（files）同步对象级 LWW，无分块/断点续传；大附件建议服务器侧开 HTTP/2 或换 S3 型 SyncStorage 实现。
- 设置整对象 LWW：两端同时改设置 = 后写者全赢（UI 已提示"多设备同时改设置请以最近使用时间为准"）。
- 桌面端 Web API 无鉴权（绑 127.0.0.1 前提成立）。
- web-ui 助手子页的**直接深链进入**偶尔被重定向回设置首页（首屏数据竞态，与移植无关的既有行为）；正常点击导航不受影响，后续可查路由 loader。
