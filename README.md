# 长波电台（Longwave Station）

> **仓库现状（2026-12-02）**：本项目已更名为「长波」，与 RikkaHub 无隶属关系（D1）。
> - **产品实现**：Rust 版 `crates/station-server`，按 [STATION_PLAN.md](STATION_PLAN.md) S0–S5 推进；S0/S1 已完成。
> - **参照实现**：Kotlin 版 `sync-server/`，仅作 WebDAV 数据面移植参照与测试来源；S1 黑盒对拍全绿后打 tag 留档并删除（D6）。
> - **共享给终端线**：开发日志 `D:\dev\LONGWAVE_STATION_LOG.md`、接口契约 `D:\dev\LONGWAVE_STATION_API.md`。
>
> 下文为 Kotlin 参照实现的部署文档，用于对照行为；新部署以 Rust 版为准（见下方「Rust 版快速开始」）。

## Rust 版快速开始（S1）

```bat
cargo build --release
target\release\LongwaveStation.exe --admin rikka:your-strong-pass
```

- 配置：`station.json`（不存在则用内置默认值；示例见 `station.example.json`），
  默认端口 `19080`、WebDAV 挂载 `/dav`、管理端挂载 `/admin`。
- 探活：`GET /healthz` → `ok <version>`。
- WebDAV：`http://<host>:19080/dav`，认证二选一：
  - Basic：`--admin name:pass` / `--user name:pass` 建号；
  - Bearer：`--token user:token` 引导（落盘只存 sha256，可吊销）。
- 已实现：OPTIONS / GET / HEAD / PUT / DELETE / MKCOL / PROPFIND / MOVE、
  per-user 隔离、强 ETag + 条件写、单区间 Range、访问日志（JSONL）。
- 管理 WebUI/API 与打包在 S2；AI 代理 `/v1` 在 S3。

## Kotlin 参照实现：RikkaHub Sync Server（rikkahub-sync）

RikkaHub（AI 客户端）多端数据同步的**产品化后端**：为这款软件专门实现的 WebDAV 子集服务，
文件系统即存储，零数据库、单 JVM 进程。RikkaHub 桌面/移动端按
[LIVE_SYNC_PROTOCOL.md](LIVE_SYNC_PROTOCOL.md) 对接，**客户端零改动**。

> 历史背景见 `DEV_ARCHIVE(11-29).md` §8（`:sync-server` 在 rikkahub 主仓库里的测试版归档）。
> 本仓库是其独立化 + 产品化版本：密码哈希、多用户隔离、流式读写、条件写、管理 WebUI、.msi/Docker 打包。

## 部署（多端同步 = 其他设备连过来）

> 默认绑 `::`（双栈：一个 socket 同时监听所有网卡的 IPv4 + IPv6）——多端同步本来就是让 RikkaHub（手机/其他电脑）连过来。
> 服务启动时会自动列出每个网卡对应的 **RikkaHub 端该填的 URL**（含 IPv6，直接照着填即可）。
> 管理 WebUI 的「设置」页也有同样的接入地址清单（可复制）。`127.0.0.1` / `[::1]` 只有服务器自己连得上，仅调试时手动改。

### 场景 A：局域网同步（推荐起步：常驻台式机 / 小主机 / NAS）

```bat
:: 在当服务器的那台机器上（开发调试）
gradlew.bat :sync-server:run --args="--host :: --admin rikka:your-strong-pass"

:: 正式跑（app-image 或 installDist 产物，建议注册为开机自启）
build\dist\RikkaSync\RikkaSync.exe --host :: --root D:\sync-data\webdav --users-file D:\sync-data\users.json --log-file D:\sync-data\access.log
```

Windows 放行防火墙（管理员执行一次）：

```powershell
netsh advfirewall firewall add rule name="RikkaSync" dir=in action=allow protocol=TCP localport=19080
```

启动横幅会列出类似 `http://192.168.1.23:19080/dav`（IPv6 则是 `http://[fd00::xx]:19080/dav`）的地址——**手机/其他电脑的 RikkaHub 就填这个**。
管理 WebUI：`http://<同一地址>/admin/`（admin 账号登录，建普通用户、看用量和同步日志）。
上述 netsh 规则按端口过滤，对 IPv4/IPv6 同时生效。

局域网内不加密也能用，但跨网段/公网之前必须先上 HTTPS（见场景 B）。

### 场景 B：互联网同步（VPS / NAS + 域名 / DDNS）

Docker 跑服务（bind 容器网络，公网入口交给反代）：

```bash
docker compose up -d      # 服务只监听 127.0.0.1:19080，见 docker-compose.yml
```

Caddy 反代自动签发续期 TLS（nginx 同理）：

```caddyfile
sync.example.com {
    reverse_proxy 127.0.0.1:19080
}
```

RikkaHub 端填 `https://sync.example.com/dav`。**不要裸 HTTP 暴露公网**（Basic Auth 密码明文传输）。
NAS 无域名时可用 frp/Tailscale 等组网方案，原理相同：让设备的 URL 指向一个所有端都可达的地址。

### 场景 C：本机自测

```bat
gradlew.bat :sync-server:run --args="--host 127.0.0.1 --admin rikka:your-strong-pass"
```

默认绑 `::`（双栈，其他设备可达）；此场景想只给自己连的话手动 `--host 127.0.0.1`。

### RikkaHub 端配置（设置 → 备份 → WebDAV）

| 项 | 值 |
|---|---|
| URL | `http://<服务器局域网IP>:19080/dav` 或 `https://sync.example.com/dav` |
| 用户名 / 密码 | 服务端建的用户（每人/每台设备一个，数据自动隔离） |
| 路径 | `rikkahub_backups`（默认即可，live 同步自动挂 `live/` 子目录） |

## 配置

优先级：CLI 参数 > `sync-server.json`（`--config` 指定）> 内置默认。见 `sync-server.example.json`。

```jsonc
{
  "host": "::",             // 默认双栈（IPv4+IPv6 全监听）；0.0.0.0=仅IPv4，127.0.0.1=仅本机
  "port": 19080,
  "root": "webdav-data",   // 每用户数据在 <root>/<username>/；可在 WebUI/管理 API 运行时修改（自动搬迁数据）
  "mount": "/dav",
  "adminMount": "/admin",
  "usersFile": "users.json",   // bcrypt 哈希，自动维护
  "logFile": "sync-access.log", // JSONL 写操作审计，留空 = 仅内存
  "adminUser": "", "adminPassword": "" // 首次启动引导管理员（幂等）
}
```

CLI：`--host --port --root --mount --admin-mount --users-file --log-file --admin name:pass --user name:pass`
（`--admin`/`--user` 可多次；已存在则重置密码）。

也可以直接在**管理 WebUI 的「设置」页**改这些字段（写回 sync-server.json）。其中**数据根目录（保存路径）
是即时生效的**：保存时服务器会把全部用户数据自动搬到新路径（同盘瞬移、跨盘复制，目标目录须为空，
失败自动回滚不丢数据），搬完立即切换，无需重启；host/port/挂载点等其他字段改完仍需重启。
设置页顶部同时列出各网卡的 RikkaHub 接入地址（IPv4 + IPv6，可复制）。

**注意**：`users` 全空时服务无鉴权（开放模式）——而默认绑所有网卡，等于整个局域网可匿名读写，
**多端部署第一步就是 `--admin` 建号**；只要有任一用户，
WebDAV 命名空间自动按用户隔离（`<root>/<user>/`），互不可见。

## 实现的 WebDAV 面（RikkaHub 所需全集）

| 方法 | 语义要点 |
|---|---|
| OPTIONS | 匿名可探活；`DAV: 1` + Allow |
| GET/HEAD | 流式响应（不进堆）；强 ETag；If-None-Match/If-Modified-Since → 304；单区间 Range |
| PUT | 流式落盘（tmp+rename 防半写）；自动建父目录（为 RikkaHub 深层 PUT 容错）；新建 201 / 覆盖 204；If-Match/If-None-Match → 412 |
| MKCOL | 201；已存在 405；父缺失 409 |
| DELETE | 递归；缺失 404（客户端吞 404 保幂等） |
| PROPFIND | depth 0/1（infinity 按 1）；207；带 getetag |
| MOVE | Destination 绝对 URL/相对路径；`Overwrite: F` → 405；跨卷降级 copy+delete；manifest 原子写（tmp+MOVE）依赖此方法 |

明确不做：WebDAV 锁、多区间 Range、PROPFIND infinity。RikkaHub 协议不需要；
manifest 并发正确性靠客户端 tmp+MOVE 单写者 + 服务端条件写双保险。

## 开机自启（Windows 常驻）

```powershell
# 任务计划：登录时静默启动（管理员 PowerShell）
schtasks /create /tn RikkaSync /tr "D:\rikka-sync\RikkaSync.exe --host 0.0.0.0 --root D:\sync-data\webdav --users-file D:\sync-data\users.json" /sc ONLOGON /rl HIGHEST
```

Linux/NAS 用 `docker compose` 或 systemd 直接跑 `installDist` 产物（Dockerfile 的启动命令可抄）。

## 打包

```bat
:: Windows app-image（免安装目录，可直接拷走）
gradlew.bat :sync-server:jpackageImage   --  产物 build\dist\RikkaSync\

:: Windows .msi（需先装 WiX Toolset v3 并把 wix 加进 PATH；本机暂未装，产物名 RikkaSync-1.0.0.msi）
gradlew.bat :sync-server:jpackageMsi     --  产物 build\dist\RikkaSync-1.0.0.msi

:: Docker
docker build -t rikka-sync .
docker compose up -d          -- 见 docker-compose.yml，数据卷 ./sync-data:/data
```

## 测试

```bat
gradlew.bat :sync-server:test
```

覆盖：Basic 鉴权、路径越界 403、manifest tmp+MOVE 原子写、per-user 隔离、
条件读 304 / 条件写 412、PROPFIND、深层 PUT 自动建目录、HEAD、管理 API 全生命周期。

## 与 rikkahub 主仓库的关系

- 协议单一事实来源：`LIVE_SYNC_PROTOCOL.md`（本仓库副本）；客户端引擎在
  rikkahub `core/.../data/sync/live/`，对服务器只要求上表的方法面 → **换任何标准 WebDAV 服务也能用**
  （坚果云走 MOVE 降级路径；NAS/Nextcloud/群晖均可）。
- 主仓库 `:sync-server` 模块可退役，以本仓库为准。

## 已知限制 / 后续

- ETag 基于 mtime+size（同秒同长度覆盖会撞 etag，病态场景可接受；将来可换内容 sha256）。
- 无配额与限速；`conflicts/` 只存不清（协议如此，清理策略属客户端侧 TODO）。
- 开放模式（无用户）保持旧联调语义，但生产务必建号 + HTTPS。
- 服务不含 TLS（反代最省心）；公网裸 HTTP 会明文传 Basic Auth 密码，严禁。
