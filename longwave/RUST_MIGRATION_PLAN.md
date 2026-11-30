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
| **M2** | SQLite v1 schema + 老库一次性导入器（Room JSON blobs → Longwave 表）+ conversations/paged、folders、search | fixture 对拍 |
| **M3** | Settings typed 化（对拍 events fixture）+ providers/assistants CRUD 端点 | web-ui 设置页可用 |
| **M4** | lw-ai：OpenAI 兼容流式 + UIMessage Rust 模型 + StreamChunkHandler 移植 + AgentLoop(无 MCP) + 会话 stream SSE + 消息端点 | 真实 provider 发收消息 |
| **M5** | transformers 核心 / files 上传下载 / JWT auth / title 生成 / memory | web-ui 全功能除 MCP/document |
| **M6** | document 解析、search 服务商（挑常用 3~5 家）、backup zip、LiveSync(WebDAV) | 对齐现桌面版 |
| **M7** | 删 Kotlin sidecar；Tauri 壳接 `longwave-server.exe` | Longwave beta |

## 工程铁律（从 Kotlin 时代带过来的教训）

- 零变更周期绝不写 manifest（LiveSync 协议不变）。
- 迁移/落盘操作先写临时文件再 rename。
- 每个端点实现必须带 fixture 对拍测试，禁止「看着 Kotlin 写的」。
