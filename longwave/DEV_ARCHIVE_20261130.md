# Longwave Rust 重写进度归档（2026-11-30 夜）

> 本篇是会话归档。项目决策/阶段/踩坑的权威文档是 `RUST_MIGRATION_PLAN.md`，这里是叙事版快照。

## 背景一句话

用户拍板：桌面后端从 Kotlin 整体重写为 Rust（自立门户，不兼容 Android 磁盘格式；beta 只砍 MCP；跳过 Tauri 壳先行，先干后端）。web-ui 不改，**58 个 HTTP 端点的 JSON 契约是 Rust 的兼容性靶子**，打法为「Kotlin 真机 fixture 录制 → Rust golden 对拍逐端点收敛」。

## 仓库

- Rust 工作区：`D:\dev\rikkahub_windows\longwave`（独立 git repo，master 分支）
- 靶子 fixture：`longwave/tests/fixtures/kotlin/`（legacy.db / legacy_settings.pb / conversations_paged.json / folders.json / desktop_state.json / auth_token.json / events_raw.sse / settings_snapshot.json）
- 老后端（Kotlin）：`rikkahub-master`，其 `desktop:installDist` 产物是 fixture 录制源

## 已完成（git 链）

| commit | 内容 |
|---|---|
| `c813da5` (rikkahub-master) | web-ui 品牌改名 RikkaHub→Longwave |
| `0ed61ea` | **M1** 骨架：axum + SPA 静态托管 + SettingsStore（顶层浅合并 patch、保留键 providers/assistants、临时文件+rename 原子落盘、SSE 广播）+ `/api/events`（手写 SSE wire format，axum 0.8 无内置 sse）+ `/settings/desktop-state` + 错误包络 `{error,code}` + Kotlin fixtures + 迁移计划 |
| `6212fae` | **M2** SQLite v1 schema（conversation/message_node/folder，user_version 版本控制）+ Room 老库一次性导入器 + `/api/conversations/paged`、`/api/folders`。验收硬指标达成：**paged 响应与 Kotlin 真机 fixture 字节级一致**；17 会话/312 节点导入测试，`config`/`messages` JSON blob **字节级透传**；分页公式 `nextOffset=size<limit?null:offset+limit`、DAO 四分支排序语义逐 SQL 对齐 |
| `671a49f` | **M2.5** 老 DataStore pb 手撸解析器 + `SETTINGS_KEY_MAP` 字段迁移表。验收：**`migrate_legacy_settings(pb) == settings_snapshot.json`（serde_json::Value 精确相等）**——即 Rust 推给 web-ui 的 settings 树与 Kotlin 现网快照语义恒等 |
| `2f9c929` | M3 前置：`SettingsStore::update` 读-改-写原语（树操作端点的地基，失败不落盘） |

cargo test 全绿（lw-core 4 测试 + settings 1 测试）。

## M2.5 对拍出的关键事实（已固化进 import.rs，此处复述）

- DataStore `Value` oneof 实测布局 ≠ androidx 文档编号：**bool=1, float=2(fixed32), int64=3, double=4, str=5, strings=7, ints=8, longs=9, floats=10**
- 13 个磁盘 key→API 字段重命名（`chat_model→chatModelId`、`webdav_config→webDavConfig`、`selected_tts_provider→selectedTTSProviderId`…），含上游自身拼写错误 `translateModeId`（Mode 非 Model）必须照抄；`dataVersion`/`launchCount` 是磁盘内部 key 不进快照
- 推理等级 pb 里大写 `"AUTO"` → API 契约小写 `"auto"`；`memoryModelId`/`selectedASRProviderId` 需补 null（DataStore 不存 null）
- f32→f64 噪音用 Rust 最短往返显示消除（0.8 不再是 0.800000011920929）
- kotlinx `JsonInstant encodeDefaults=true`：nullable/默认值字段恒输出，Rust DTO 禁用 serde skip
- fixture 录制**必须原始字节直落盘**（cmd 重定向），PowerShell 字符串管道会把 UTF-8 中文烤糊（此坑烧了两次）

## 正在进行（明早从这里接）

**M3：providers/assistants CRUD 端点**。SettingsRoutes.kt 全文已读透，语义清单已确认，下一步动作 = 新建 `crates/lw-server/src/api/settings_tree.rs` 实现（全部 POST，成功响应恒 `{status:"ok"}`）：

1. `/assistant`（切当前助手 = 写 assistantId）
2. `/assistant/model`（助手存在? 404"Assistant not found" → 模型存在? 404"Model not found" → type=="CHAT"? 400"modelId must be a chat model" → 写 chatModelId）
3. `/assistant/thinking-budget`、`/assistant/mcp`（校验 id 全部 ∈ tree.mcpServers）、`/assistant/injections`（三列表各自校验，错误文案见 Kotlin:154-172）
4. `/search/enabled`、`/search/service`（空列表 400"No search services configured"、越界 400"search service index out of range"）
5. `/model/built-in-tool`（tool 别名三写法归一；models 存在所有 provider 里按 id 替换，tools 是**对象数组** `{"type":"search"}` 不是裸字符串）
6. `/favorite-models`、`/provider`（多态透传 upsert，name 空 400"provider name is required"）、`/provider/toggle`、`/provider/delete`（404"Provider not found"）
7. `/assistant/save`（整 Assistant JSON 透传 upsert）、`/assistant/delete`（最后一个 400"Cannot delete the last assistant"）
8. `/provider/models` = M4 再做（需 reqwest 出网拉模型），现在留桩
- uuid 校验文案：`toUuid` → 缺失 `"Missing {name}"` / 非法 `"Invalid {name}"`（400）
- 请求体解析失败也要走 `{error,code:400}` 包络 → 需写 `AppJson<T>` extractor 包装 axum Json（settings_patch 目前裸用 Json<Map>，一并换掉）
- ModelType 序列化是**大写枚举名**（"CHAT"），与 ReasoningLevel 小写不同
- 路由注册进 main.rs，每个端点带对拍测试（可直接用 seed 后的真 settings.json 当初始树）

## 后续队列

- M4：lw-ai（OpenAI 兼容流式 + UIMessage + StreamChunkHandler 移植 + AgentLoop 无 MCP + 会话 stream SSE + 消息端点）——最难的一块在 StreamChunkHandler(431 行)合并状态机
- M5：transformers/files/JWT(自签 HMAC，secret=访问密码，30 天，header+query 双通道)/title 生成/memory
- M6：document 解析、search 挑 3~5 家常用、backup zip、LiveSync(WebDAV 协议铁律不变：零变更周期绝不写 manifest)
- M7：删 Kotlin sidecar → Tauri 壳接 `longwave-server.exe`（`LONGWAVE_PORT=` stdout 握手行两边已一致）→ Longwave beta
- 遗留：8080 生产 Kotlin 实例已停；`D:\RikkaHub\Rikkahub 1.2.1` 可回退；SSE settings key 顺序是 BTreeMap 排序（语义无差，要字节级再开 serde preserve_order）

## 环境备忘

- cargo：`$env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"` 后 `cargo test`（exit code 偶发 1 是 PowerShell 管道假象，看 test result 行）
- 起 Rust 服务冒烟：`longwave-server.exe --static-root <web静态> --settings <json> --db <sqlite> --import-legacy-settings <pb> --import-legacy-db <db> --port=N`；静态目录 = `rikkahub-master\web\src\main\resources\static`
- 起 Kotlin 靶子：`java -cp "rikkahub-master\desktop\build\install\desktop\lib\*" me.rerere.rikkahub.desktop.MainKt --serve-only --port=N`，stdout 等 `LONGWAVE_PORT=`
- node 对拍工具（会话期临时件，可重写）：pbprobe.js（pb wire dump）、settings_diff.js（两棵 settings 树三路 diff）、sse_extract.js（SSE 字节流提取 settings 事件）
