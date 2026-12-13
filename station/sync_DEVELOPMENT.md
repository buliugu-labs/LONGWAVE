# RikkaSync 开发文档（历史参照）

> **状态（2026-12-02）**：Kotlin 参照实现已在 S1 黑盒对拍全绿后打 tag `kotlin-reference-s1`
> 留档并移除（D6）。本文保留为 **WebDAV 语义与安卓接入的历史参照**；
> 现行实现见 `crates/station-server/`，行为以 Rust 版测试与 `LIVE_SYNC_PROTOCOL.md` 为准。
>
> 面向对象：① 维护本后端的人 ② **正在做 RikkaHub Android fork、需要客户端完美适配本后端的人**。
> 数据面协议规范以 [`LIVE_SYNC_PROTOCOL.md`](LIVE_SYNC_PROTOCOL.md) 为准（本文第 4 节不重复其内容），
> 本文侧重：**后端实现细节、WebDAV 语义的逐方法约定、安卓端接入指南**。
> 普通用户向部署说明见 [`README.md`](README.md)。

---

## 1. 仓库结构与技术栈

以下为早期 Kotlin 参照实现的结构（该工作区已退役，仅作 WebDAV 语义与移植参照）：

```
D:\dev\rikkahub_sync\
├── sync-server/                          # Gradle 模块（Kotlin 2.4.21 / Ktor 3.6.1 CIO / kotlinx.serialization）
│   ├── build.gradle.kts                  # 含 jpackageImage / jpackageMsi 任务（Windows 绿色包 / MSI）
│   └── src/main/kotlin/me/rerere/syncserver/
│       ├── Main.kt                       # 入口、CLI 解析、启动横幅、clientUrls() 地址清单
│       ├── SyncServerConfig.kt           # sync-server.json 数据类 + 默认值
│       ├── WebDavHandler.kt              # 数据面：WebDAV 子集（本文第 3 节的实现即此处）
│       ├── AdminRoutes.kt                # 管理面：/admin/api/* REST
│       ├── UserStore.kt                  # 用户/密码（bcrypt，jbcrypt 0.4）落盘 users.json
│       ├── StorageRoot.kt                # 数据根目录热切换 + 自动搬迁
│       ├── SyncAccessLog.kt              # 写操作日志（内存环形 500 条 + 可选 JSONL）
│       └── resources/webui/index.html    # 管理 WebUI（单文件 vanilla JS，Claude 配色）
├── LIVE_SYNC_PROTOCOL.md                 # 同步协议规范（平台无关，安卓必须遵守）
├── README.md / Dockerfile / docker-compose.yml
└── DEVELOPMENT.md                        # 本文
```

构建（Windows，仓库路径保持 ASCII）：

```bat
gradlew.bat :sync-server:test        :: 26 个测试，覆盖协议+管理 API
gradlew.bat :sync-server:installDist :: build\install\rikka-sync\ 脱管运行包
gradlew.bat :sync-server:jpackageImage  :: build\dist\RikkaSync\RikkaSync.exe（自带 JRE）
```

---

## 2. 后端运行形态

### 2.1 配置优先级

`内置默认值 < sync-server.json（--config 可改路径） < 命令行参数`。

| CLI | 对应字段 | 默认 | 说明 |
|---|---|---|---|
| `--host` | host | `::` | 双栈单 socket（IPv4+IPv6 一起收）；无 v6 栈自动降级 `0.0.0.0`。**多设备场景绝不能绑 127.0.0.1** |
| `--port` | port | `19080` | |
| `--root` | root | `webdav-data` | WebDAV 存储根；可经管理 API **热切换**（自动搬迁，见 2.4） |
| `--mount` | mount | `/dav` | WebDAV 挂载前缀，客户端 URL = `http://host:port` + mount |
| `--admin-mount` | adminMount | `/admin` | 管理台前缀；必须 ≠ mount，mount 不能为空 |
| `--users-file` | usersFile | `users.json` | bcrypt 哈希落盘位置（相对工作目录） |
| `--log-file` | logFile | 空 | 空 = 只进内存环形缓冲（WebUI 可查最近 500 条） |
| `--admin name:pass` | — | | 引导管理员，幂等（已存在不覆盖） |
| `--user name:pass` | — | | 引导普通用户，可重复多次 |

### 2.2 用户与命名空间（安卓重点）

- 用户名正则 `[A-Za-z0-9_-]{2,64}`（建号时校验，因此可安全用作目录名）。
- **per-user 隔离**：认证通过后，客户端所有路径都相对 `<root>/<username>/` 解析。
  客户端**不需要也不应该**把用户名拼进 URL 路径——同一个配置 `url = http://host:19080/dav`，
  换个账号密码就是另一片私有空间。
- **开放模式**：`users.json` 不存在且未建任何用户时，`/dav` 无鉴权、全设备共享 `<root>`。
  仅作本机调试语义，产品部署务必建号（横幅会警告）。
- 删用户（管理 API `DELETE /users/{name}`）**不会**删除其数据目录。

### 2.3 鉴权语义

| 路由 | 401 响应带 `WWW-Authenticate: Basic`? | 原因 |
|---|---|---|
| `/dav/**` | **带**（realm `rikka-sync`） | WebDAV 客户端标准挑战流程；OPTIONS 例外，允许匿名能力探测 |
| `/admin/api/**` | **不带**（纯 JSON 401） | WebUI 自绘登录框 + 手动带 `Authorization` 头；若带此头浏览器会对失败 fetch 弹原生认证框，造成双弹窗 |

安卓侧用 OkHttp 时**建议 preemptive Basic**（拦截器直接加头），避免每个请求先吃一次 401 再重试：

```kotlin
val client = OkHttpClient().newBuilder()
  .addInterceptor { chain ->
    val req = chain.request().newBuilder()
      .header("Authorization", "Basic " + Credentials.basic(user, pass))
      .build()
    chain.proceed(req)
  }.build()
// 不要用 Authenticator：它会先让服务器回 401 再补头，流量翻倍
```

### 2.4 数据根目录热切换（StorageRoot）

`PUT /admin/api/config {root: "新路径"}` → 服务器先搬迁后写配置，无需重启：

- 校验：新路径不能非空、不能与旧根互为子目录；失败返回 400 且不迁移不写配置。
- 搬迁：逐顶层条目 `ATOMIC_MOVE`，跨卷降级"复制+删除"；任一条目失败则**回滚已移动的**，整体失败。
- 全部成功才切换 `@Volatile current`，此后新请求立刻落到新根。
- 响应含 `rootChanged`/`oldRoot`/`restartRequired`（restartRequired 只反映 host/port/mount 等非 root 字段变化）。

### 2.5 客户端地址清单（横幅 / WebUI / API 三处同源）

`Main.kt::clientUrls()`：v4 原样；v6 按 URL 规范包方括号（`http://[2409:8a5c::1]:19080/dav`）；
剔除 `169.254.*`（APIPA）与 `fe80::`（link-local 需区域 ID，RikkaHub 端不支持）。
管理 API `GET /admin/api/status` 的 `lanUrls` 字段即此清单。**给安卓用户展示"该填什么地址"时应照抄这个规则。**

### 2.6 管理 API 一览（仅 admin 标记账号可用）

| 方法/路径 | 说明 |
|---|---|
| `GET /admin/api/status` | 版本、运行时长、绑定、root、`lanUrls`、用量汇总 |
| `GET /admin/api/users` | 用户列表（含每人对象数/字节数） |
| `POST /admin/api/users` | `{name,password,admin}` 建号或重置 |
| `DELETE /admin/api/users/{name}` / `PUT /users/{name}/password` | 删号 / 改密 |
| `GET/PUT /admin/api/config` | 可编辑设置；root 即时生效，其余 restartRequired |
| `GET /admin/api/logs?limit=` | 最近写操作日志（`{time,user,method,path,status,bytes}`） |
| `GET /admin/api/files?path=` | **当前登录账号**命名空间的文件树（面包屑式，1000 条截断） |
| `GET /admin/api/files/download?path=` | 下载其中文件；`..` 越界一律 403（canonical path 校验） |
| `GET /admin/api/browse?path=` | 服务器磁盘目录浏览（WebUI"选保存路径"用；空 path = 磁盘根列表） |

WebUI（`/admin/`，单文件 HTML）五个页签：状态 / 用户 / 文件 / 同步日志 / 设置。
页面每 10s 轮询当前页签；服务器重启期间显示错误横幅、恢复后自动重灌数据。

---

## 3. 数据面：WebDAV 子集的逐方法语义

> 这是安卓 fork 必须逐条对齐的服务器行为。全部有测试覆盖（`AdminApiTest.kt` + `WebDavProtocolTest.kt`）。

### 3.0 通用

- 方法白名单：`OPTIONS GET HEAD PUT DELETE MKCOL PROPFIND MOVE`，其余 405。
- 路径解析：URL 解码后按 `/` 分段，去掉空段与 `.`，出现 `..` → 403；再做一次 canonical 前缀校验。
- 错误体统一 XML：`<?xml version="1.0"?><error>…</error>`，Content-Type `application/xml`。
- **gzip 已启用**（≥1024 字节自动压），manifest/settings 这类 JSON 收益明显；OkHttp 默认发
  `Accept-Encoding: gzip` 并自动解压，无需处理。
- Ktor 3 不做尾斜杠归一：`/dav/live` 与 `/dav/live/` 都能路由；但**语义上目录集合在 PROPFIND href 里带尾斜杠**。

### 3.1 OPTIONS

匿名可调（探测专用）。响应 `DAV: 1`、`MS-Author-Via: DAV`、
`Allow: OPTIONS, GET, HEAD, PUT, DELETE, MKCOL, PROPFIND, MOVE`。
协议规定 HEAD 或 PROPFIND 用于探活，OPTIONS 可用作"服务器是否支持 MOVE"的预判（Allow 里有 MOVE）。

### 3.2 GET / HEAD

- 目标不存在 → 404；是目录 → **405**（`Collection requires PROPFIND`）。
- 响应头：`ETag`（强 ETag，`"<sizeHex>-<mtimeHex>"`）、`Last-Modified`（RFC1123 UTC）、`Accept-Ranges: bytes`。
- 条件读：`If-None-Match` 命中 → 304 空体；仅 `If-Modified-Since` 且未变 → 304。
- `Range: bytes=…` 单区间（含 `500-`、`-500` 后缀式；终点超界按 RFC 7233 钳制）→ 206 + `Content-Range`；
  起点越界/多区间 → 416 + `Content-Range: bytes */size`。**当前 RikkaHub 不发 Range，安卓 fork 也不必发**，附件断点续传想加再开。
- 大文件流式传输（64KB 缓冲），不整文件入堆。

### 3.3 PUT

- 根路径 PUT → 405；目标已存在且是目录 → 405。
- **父目录自动创建**（`parent.mkdirs()`）：客户端可以跳过逐层 MKCOL。
- 原子落盘：写 `<name>.syncsrv-tmp` → 删旧 → rename。中途失败清理 tmp，旧内容不动。
- 状态码：**新建 201 / 覆盖 204**（RikkaHub 两者都接受）。
- 条件写预留（客户端目前不发，行为与无头时一致）：
  - `If-Match` 与当前 ETag 不符 → 412；
  - `If-None-Match: *` 且目标已存在 → 412。
  - 未来若做"manifest 乐观并发"可直接用；现阶段单写者模型靠 tmp+MOVE 即可。

### 3.4 DELETE

目录递归删（协议明确不需要服务端确认）；不存在 → 404；成功 204。根路径 → 405。

### 3.5 MKCOL

已存在目录 → 405（协议要求客户端容 405 当幂等成功处理）；同名文件 → 409；父目录缺失 → 409；成功 201。

### 3.6 PROPFIND

- `Depth: 0` 只返回自身；**其他一切 depth（含 infinity/缺省）按 1 处理**（不递归）。
- 返回 207 Multi-Status，每个 `<D:response>` 含：
  - `D:href`：`<mount>/<urlencoded 相对路径>`，目录带尾斜杠；
  - 目录：`resourcetype/collection`；文件：`getcontentlength`、`getcontenttype`、`getetag`；
  - 全部含 `getlastmodified`（RFC1123 UTC）。
- 安卓若只想枚举，直接按 manifest 走更省（见协议 §1）；PROPFIND 主要留给标准 WebDAV 工具/调试。

### 3.7 MOVE

- `Destination` 头同时接受**绝对 URL**（RikkaHub 桌面端发的就是 `http://host:19080/dav/live/manifest.json`）
  和本站点绝对路径；取 URI path 部分、剥 mount 前缀、再走同样的越界校验。
- `Overwrite: F` 且目标存在 → 405；否则覆盖目标（目录递归删）→ 201。
- 同路径 MOVE → 204 no-op；rename 失败（跨卷）降级复制+删除。
- **manifest 原子写（tmp PUT → MOVE）依赖此方法，安卓端必须实现 MOVE 能力**（协议 §2 的降级路径也要保留：服务器不支持 MOVE 时覆盖 PUT——本后端一定支持，但别写死）。

---

## 4. 与 LIVE_SYNC_PROTOCOL 的对接检查表（安卓侧）

协议本身读 `LIVE_SYNC_PROTOCOL.md`。后端已验证兼容的点：

| 协议要求 | 本后端 | 备注 |
|---|---|---|
| Basic Auth | ✅ | preemptive 省一个 RTT（§2.3） |
| GET/PUT/DELETE | ✅ | 含条件写/Range 超集 |
| MKCOL 幂等容 405 | ✅ | 或直接利用 PUT 自动建父目录 |
| HEAD/PROPFIND 探活 | ✅ | `/healthz` 也可匿名探活（非协议内，运维用） |
| MOVE（manifest tmp+覆盖） | ✅ | Destination 绝对 URL 已支持 |
| manifest 大 JSON | ✅ | gzip |
| 坚果云式写频限制 | 不适用 | 自建无限制，放心 30s 轮询 |

安卓 fork 数据面要做的事（engine 平台无关，桌面已实现的直接移植）：

1. 同一套 `@Serializable` 模型类（Conversation/Assistant/MemoryFile…）**必须同源**——fork 从 RikkaHub 仓库切出天然满足。
2. `manifest.json` 读写、三方合并、baseline 持久化、conflicts/ 副本 → 语义逐字照抄协议 §3/§4，任何"优化"都会破坏与桌面端互通。
3. 对象路径大小写：服务器不区分但**原样保留**（Windows NTFS 上 `Conversations/x.json` 与 `conversations/x.json` 可能同文件）——统一全小写目录名（协议布局已是小写，别改）。

## 5. 安卓端适配要点

### 5.1 配置页（对照桌面 WebDavConfig）

- URL 输入：引导用户填 `http://<服务器局域网IP>:19080/dav`；
  **v6 必须带方括号**；提示服务器 WebUI"状态"页有现成可复制的 `lanUrls`。
- `path` 字段保持默认（空/根）：**用户名的空间隔离是服务端做的**，安卓不要在 path 里再拼用户名，否则变成双层目录、与桌面端对不上。
- 保存前用 `OPTIONS`（或 GET manifest）+ 凭据做一次连通性/401 校验，分别提示"网络不通 / 认证失败"。

### 5.2 后台同步与电池

- **拉轮询 30s**（协议 §3）：Android 后台 15 分钟 WorkManager 下限、Doze 不可控，30s 轮询只能靠**前台服务**（常驻通知）。
  建议默认 WorkManager 低频 + 用户开"快速同步"时切前台服务，参照 RikkaHub 桌面 debounce 5s 的**推触发**（数据变更本地打脏标记 → 立即触发一轮）：
  安卓上脏标记触发同样能在前台使用期间做到秒级扩散，弱化后台轮询频率问题。
- 网络错误退避：指数 2s→4s→…→5min；服务器重启后首次连上，把本地基线视为有效直接续跑（对象存在性以 apply 为准，协议天然自愈）。
- 401 唯一合法处理：弹重输凭据 UI，**不要**静默重试（密码错会白耗流量）。

### 5.3 多设备首轮（协议 §5 的 UI 化）

首轮检测到"云端空 / 本地空 / 两边非空"三态时按协议走，但 UI 要确认：
本地全新且云端非空 → 询问是否拉取；本地非空且云端非空 → 直接双向合并（时间戳仲裁），完成后在通知里报告 conflicts/ 新增数。

### 5.4 已知不需要

WebDAV 锁（PROPFIND LockDiscovery 不返回）、ACL、递归列表需求（manifest 即全集）、深 PROPFIND。

---

## 6. 部署形态速查

| 形态 | 命令 | 注意 |
|---|---|---|
| 开发 | `gradlew.bat :sync-server:run --args="--admin u:p"` | 数据在 gradle cwd |
| 绿色包 | `RikkaSync.exe --admin u:p` 或双击 | jpackageImage 产物整个目录拷贝部署；实测：`sync-server.json`/`users.json`/`webdav-data` 等相对路径一律解析自**进程工作目录**（Explorer 双击 = exe 所在目录；快捷方式可另设"起始位置"把数据放到别处） |
| 脚本 | `build/install/rikka-sync/bin/rikka-sync.bat` | installDist 产物 |
| Docker | `docker compose up -d` | 容器无 v6，Dockerfile 故意 `--host 0.0.0.0` |
| 自启 | README：`schtasks` / 防火墙 `netsh advfirewall` | |

公网/跨网段**必须** HTTPS 反代（协议和 Basic 明文密码都不能裸奔），README 有 nginx/caddy 样例。

## 7. 回归测试

```bat
gradlew.bat :sync-server:test
```

26 项覆盖：WebDAV 全方法状态码矩阵、条件写 412、Range 206/416、
per-user 隔离与 `..` 越界 403、管理 API 全路由、root 热切换生命周期（成功/非空目标/嵌套/回滚）、
`clientUrls` v6 方括号、文件浏览器命名空间隔离。

手工冒烟（PowerShell）：

```powershell
$b = [Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes('user:pass'))
curl.exe -X PUT -H "Authorization: Basic $b" -d hello http://127.0.0.1:19080/dav/t.txt   # 201
curl.exe -H "Authorization: Basic $b" http://127.0.0.1:19080/dav/t.txt                    # hello
curl.exe -X MOVE -H "Authorization: Basic $b" -H "Destination: http://127.0.0.1:19080/dav/t2.txt" http://127.0.0.1:19080/dav/t.txt  # 201
```

安卓端联调最直观的观察面：WebUI「同步日志」页应出现 `PUT live/manifest.json.tmp-*` → `MOVE …/manifest.json` 成对记录。

## 8. 刻意不做 / 已知限制

- 无 WebDAV 锁、ACL、版本、`PROPFIND infinity`（按 depth 1）。
- PROPFIND 无分页（文件浏览器有 1000 条截断，数据面无此需求）。
- ETag 用 mtime+size 而非内容哈希——同秒同长覆盖是病态场景，协议 diff 靠 manifest 内 sha256，不受影响。
- 开放模式（无用户）保留是给本机调试的，**不保证**多设备语义正确。
- 测试/生产 Windows 机器上重编译前先杀占用 JVM（文件锁）；jpackage 任务在 CI 上仅 Windows runner 可用。
