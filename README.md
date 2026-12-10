# LONGWAVE

极简、本地优先的跨平台 AI 终端。由 Tauri + Rust 驱动，配备自托管的长波电台 (Longwave Station) 实现无缝同步。

官网：<https://longwave.buliugu.cloud> ｜ 源码仓库：<https://github.com/buliugu-labs/LONGWAVE>

## 仓库结构

| 目录 | 内容 |
|---|---|
| `station/` | 长波电台：自建服务端（Rust）。WebDAV `/dav`、管理台 `/admin`、AI 代理 `/v1`、账号引擎 `/api`；见 [station/README.md](station/README.md) 与 [station/STATION_PLAN.md](station/STATION_PLAN.md) |
| `terminal/` | 长波终端：客户端。`longwave/` 为 Rust 工作区（引擎 crates + web-ui + android），`src-tauri/` 为桌面壳，`tools/` 为辅助工具 |

## 许可证

MIT（见 [LICENSE](LICENSE) 与 [NOTICE](NOTICE)）。
