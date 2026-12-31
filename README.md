# LONGWAVE

*[English](README.en.md) | 中文*

**极简、本地优先的跨平台 AI 终端。** 由 Tauri + Rust 驱动，配备自托管的「长波电台」（Longwave Station），实现多设备无缝同步。

> 官网：<https://longwave.buliugu.asia>（IPv6 备用站：<https://longwave.buliugu.cloud:8080>）· 源码：<https://github.com/buliugu-labs/LONGWAVE>

## 版本号约定

版本号遵循 `X.Y.Z`：

- **X 升**：协议更改
- **Y 升**：新增大功能、严重 bug
- **Z 升**：新增小功能、轻到中度 bug

三位数字只升不降、只做累积：X/Y 升位时低位不归零，原样保留继续累积（例：1.6.13 之后若 Y 升，下一版是 1.7.13，而非 1.7.0）。

版本增量可连续累加：多次改动的版本增量可累积进下一次发布，中间版本允许不逐一发布（跳发先例：1.0.0→1.2.4→1.6.12→1.8.14→1.9.14→1.9.18）。

## 两条主线

| 主线 | 是什么 | 目录 |
|---|---|---|
| **长波终端** Longwave Terminal | 跨平台 AI 客户端：Windows 桌面（Tauri + Rust）、Android。两种模式：**终端模式**（主推，连接长波电台，实时同步、多设备共享）与 **ONLY 模式**（完全独立运行，除接电台与实时同步外功能齐全，数据只在本机） | `terminal/` |
| **长波电台** Longwave Station | 自托管数据中枢（Rust）：WebDAV 同步 / 管理台 / AI 代理 / 账号引擎。一台小主机或 NAS 就够了 | `station/` |

## 能力一览

- **多设备同步**：终端 ↔ 电台 LiveSync（WebDAV 面），推送 / 拉取 / 冲突处理开箱即用
- **本地优先，数据自持**：会话、设置、附件都在你自己的服务器上，按账号物理隔离
- **AI 代理**：provider key 只存电台，终端不持有密钥；`/v1` 统一 OpenAI chat 方言 + SSE 流
- **管理台**：`/admin` 用户 / 令牌 / 文件 / 日志 / AI 引擎管理；首次启动网页注册首个管理员
- **账号引擎**：终端模式下会话树、MCP 工具、记忆、附件全部在电台执行，终端只保留 UI
- **双模式**：终端模式连接电台（实时同步、多设备共享、引擎在电台执行）；ONLY 模式完全独立运行，数据只在本机
- **一键部署**：Windows MSI、Debian 包、Docker 镜像三种形态，产物即装即用

## 快速开始

**终端**：从 [Releases](https://github.com/buliugu-labs/LONGWAVE/releases) 下载对应平台包（Windows / Android）。没有电台也能用——ONLY 模式独立运行；需要多设备同步时，在「设置 → 账号」填入电台地址与访问令牌切到终端模式。

**电台**：

```bash
# Debian / Ubuntu
sudo dpkg -i longwave-station_<version>_amd64.deb
```

Docker（NAS / VPS）部署与详细配置（反向代理 HTTPS、开机自启）见 [station/README.md](station/README.md)。

## 仓库结构

| 目录 | 内容 |
|---|---|
| `station/` | 长波电台服务端（Rust）：WebDAV `/dav`、管理台 `/admin`、AI 代理 `/v1`、账号引擎 `/api`；打包脚本在 `station/scripts/` |
| `terminal/` | 长波终端客户端：`longwave/` 为 Rust 工作区（引擎 crates + web-ui + android），`src-tauri/` 为桌面壳，`tools/` 为辅助工具 |

## 文档

- [station/README.md](station/README.md) — 电台部署、配置、管理面 / AI 代理 / 引擎 / WebDAV 接口
- [station/STATION_PLAN.md](station/STATION_PLAN.md) — 电台规划与决策记录（D1–D23）
- [station/LIVE_SYNC_PROTOCOL.md](station/LIVE_SYNC_PROTOCOL.md) — LiveSync 同步协议

## 许可证

MIT（见 [LICENSE](LICENSE) / [NOTICE](NOTICE)）。引擎快照（`station/vendor/lw-*`）为 MIT 授权的上游快照，各自署名见对应目录。
