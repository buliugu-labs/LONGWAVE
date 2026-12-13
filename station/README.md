<p align="center"><img src="crates/station-server/src/webui/assets/logo.png" alt="Longwave Station" width="112"></p>

# 长波电台（Longwave Station）

长波（Longwave）全平台的数据中枢：**电台**是自建服务端，**终端**是客户端 App。
本仓库只包含电台（Rust），与 RikkaHub 无隶属关系（D1）。

> **状态（2026-12-04）**
> - S0 ✅ 仓库骨架 / 配置 / 双栈监听 / CI
> - S1 ✅ WebDAV 数据面（`/dav`）+ users + 终端 Bearer token
> - S2 ✅ 管理 API + WebUI（`/admin`）+ 数据搬迁 + exe/Docker 打包
> - S3 ✅ AI 代理（`/v1`）协议冻结 + lw-ai 接线 + provider/key 存储
> - S4 ✅ 账号引擎（`/api`）：LW 终端模式会话/设置/MCP/记忆/附件在电台执行
> - S5 部署文档；S6 断点续传/推送
> - 许可证：**MIT**（见 [LICENSE](LICENSE) / [NOTICE](NOTICE)；D16，2026-12-08 起）
> - 计划与决策记录：[STATION_PLAN.md](STATION_PLAN.md)（D1–D23）
> - 终端线对接：`D:\LONGWAVE_archive\docs\LONGWAVE_STATION_LOG.md`、`D:\LONGWAVE_archive\docs\LONGWAVE_STATION_API.md`（v0.8）
> - Kotlin 参照实现已打 tag `kotlin-reference-s1` 留档后移除（D6）；协议仍以
>   [LIVE_SYNC_PROTOCOL.md](LIVE_SYNC_PROTOCOL.md) 为准。

## 快速开始

```bat
cargo build --release
target\release\LongwaveStation.exe --admin owner:your-strong-pass
```

- 配置：`station.json`（不存在则用内置默认值；示例见 `station.example.json`）。
  默认端口 `19080`、WebDAV 挂载 `/dav`、管理端挂载 `/admin`。
- TLS（可选）：配置 `tlsCertFile` / `tlsKeyFile`（+ 可选 `tlsPort`，缺省 `19443`）后
  双监听 HTTP `19080` + HTTPS `tlsPort`，见下文「互联网」节。
- 探活：`GET /healthz` → `ok <version>`。
- 管理台：浏览器打开 `http://<host>:19080/admin/`，用管理员账号登录。
- WebDAV：`http://<host>:19080/dav`，认证二选一：
  - **Basic**：`--admin name:pass` / `--user name:pass` 建号；
  - **Bearer**：管理台「终端令牌」页签发，列表里可随时复制到终端「设置 → 账号」页的「访问令牌」；
    令牌可随时吊销，也可用 `--token user:token` 做首次引导。
- 无用户 = 开放模式（仅本机/局域网调试）。生产环境第一步就是建号 + HTTPS。

## 部署

> 默认绑 `::`（双栈：一个 socket 同时监听 IPv4 + IPv6）；无 IPv6 栈时自动降级 `0.0.0.0`。
> 手机/其他电脑要连的是**服务器的局域网 IP**，`127.0.0.1` / `[::1]` 只有服务器自己连得上。

### 局域网（常驻台式机 / 小主机 / NAS）

```bat
LongwaveStation.exe --host :: --root D:\station-data\webdav --users-file D:\station-data\users.json --log-file D:\station-data\access.log
```

Windows 放行防火墙（管理员执行一次）：

```powershell
netsh advfirewall firewall add rule name="LongwaveStation" dir=in action=allow protocol=TCP localport=19080
```

终端里填 `http://<服务器局域网IP>:19080/dav`，用户名/密码用 `--admin` / `--user` 建的那个。
每个用户的数据自动隔离在 `<root>/<username>/`。

### 互联网（VPS / NAS + 域名 / DDNS）

服务原生支持 TLS（无需反代）：在 `station.json` 配 `tlsCertFile` / `tlsKeyFile` 即双监听
HTTP `19080` + HTTPS `tlsPort`（缺省 `19443`）：

```json
{
  "tlsCertFile": "/etc/longwave/tls/fullchain.pem",
  "tlsKeyFile": "/etc/longwave/tls/privkey.pem",
  "tlsPort": 19443
}
```

- 证书须为**域名**签发（如 Let's Encrypt，certbot DNS-01/webroot 均可）；终端填
  `https://<域名>:19443/dav`——**IP 直连无法通过校验**（证书按域名签发）。
- 私钥为 PKCS#8 PEM（certbot `privkey.pem` 原样即可）；证书文件用全链（`fullchain.pem`）。
- 证书续期后：把新证书拷到上述路径并重启服务；或给 certbot 配 `--deploy-hook` 自动完成。
- CLI 等价旗标：`--tls-cert-file` / `--tls-key-file` / `--tls-port`。

也可沿用传统反向代理方案（Caddy/nginx，TLS 交给反代、电台保持纯 HTTP）：

```caddyfile
station.example.com {
    reverse_proxy 127.0.0.1:19080
}
```

终端填 `https://station.example.com/dav`。**不要裸 HTTP 暴露公网**（Basic 密码会明文传输）。
NAS 无域名时可用 frp/Tailscale 等组网方案，原理相同。

### 本机自测

```bat
LongwaveStation.exe --host 127.0.0.1 --admin owner:your-strong-pass
```

### Docker（NAS / VPS）

```bash
docker compose up -d --build
# 数据（配置/用户/令牌/日志/WebDAV 内容）都在 ./station-data
```

镜像内固定 `--host 0.0.0.0`，端口 `19080`；`docker-compose.yml` 默认把端口映射到宿主机。
公网部署：要么启用原生 TLS（见「互联网」节，compose 里再映射 `tlsPort`），
要么把端口改成 `127.0.0.1:19080:19080` 并前置 HTTPS 反代。

### Windows 免安装包

```powershell
powershell -ExecutionPolicy Bypass -File scripts\package-windows.ps1
# 产物：dist\longwave-station-<version>-windows-x64.zip
```

## 管理面（`/admin`）

浏览器打开 `/admin/`，用带 admin 标记的账号登录（Basic）。所有 `/admin/api/*` 都要求管理员身份；
WebUI 静态页本身公开，敏感数据只在 API 侧。

**首次启动**：电台还没有任何账号时，打开 `/admin/` 会直接进入注册页，创建第一个管理员并自动登录；
注册成功后该入口永久关闭。也可以继续用 `--admin name:pass` 在启动时引导建号。

界面沿用终端参考的视觉语言：oklch 明暗主题（跟随系统，可手动切换）、无边框列表与
下划线输入、Geist Mono + HarmonyOS Sans SC 字体。logo 与字体随二进制内嵌：
`/admin/assets/logo.png`、`/admin/assets/geist-mono-latin.woff2` 与
`geist-mono-latin-ext.woff2`、`/admin/assets/harmonyos-sans-sc-{regular,medium,bold}.woff2`。
这些资源免鉴权、可缓存，自定义 `adminMount` 时用相对路径自动跟随。

| 端点 | 作用 |
|---|---|
| `POST /admin/api/setup` | 首次启动注册第一个管理员（仅无账号时可用；已初始化返回 409） |
| `GET /admin/api/status` | 版本、运行时长、存储占用、终端接入地址 |
| `GET/PUT /admin/api/config` | 读写设置；改 `root` 立即切换并搬迁数据，其余重启生效 |
| `GET/POST /admin/api/users` | 用户列表（含用量）/ 建号、重置密码 |
| `PUT /admin/api/users/{name}/password` | 改密 |
| `DELETE /admin/api/users/{name}` | 删号（保留数据目录；连带吊销其令牌） |
| `GET/POST /admin/api/tokens` | 终端令牌列表（含明文，供复制）/ 签发 |
| `DELETE /admin/api/tokens/{id}` | 吊销令牌 |
| `GET /admin/api/logs?limit=` | 最近写操作日志 |
| `GET /admin/api/files?path=` | 当前账号 WebDAV 命名空间文件树 |
| `GET /admin/api/files/download?path=` | 下载文件 |
| `GET /admin/api/browse?path=` | 服务器磁盘目录浏览（设置页选保存路径） |
| `GET/POST /admin/api/ai/providers?user=` | AI 引擎页：账号 provider 列表 / 新增（不含明文 key） |
| `PUT/DELETE /admin/api/ai/providers/{id}?user=` | 修改 / 删除 provider |
| `POST /admin/api/ai/providers/{id}/fetch-models?user=` | 拉取上游 `/models` 候选（不落盘） |
| `GET/PUT /admin/api/ai/settings?user=` | 默认模型 / 提示词白名单读写 |

「AI 引擎」页对应终端「模型与服务」（不含语音服务）：按账号管理 provider、模型与默认模型；
key 只回 `hasKey`，`settings.json` 里的 `apiKey` 恒为空，明文只用于电台调用上游前注入。

安全约束：文件页只能看**当前登录账号**的命名空间，越界（`..`、绝对路径、符号链接逃逸）一律 403；
配置端点不返回 `users` / `adminPassword` 等敏感引导字段。

## 配置

优先级：CLI 参数 > `station.json`（`--config` 指定）> 内置默认。见 `station.example.json`。

```jsonc
{
  "host": "::",             // 默认双栈；0.0.0.0=仅 IPv4，127.0.0.1=仅本机
  "port": 19080,
  "root": "webdav-data",    // 每用户数据在 <root>/<username>/
  "mount": "/dav",
  "adminMount": "/admin",
  "usersFile": "users.json",   // bcrypt 哈希，自动维护
  "tokensFile": "tokens.json", // Bearer token，落盘 sha256 + 明文（Unix 0600）
  "providersFile": "providers.json",             // AI provider 元数据（不含 key）
  "providerSecretsFile": "provider-secrets.json", // AI key，Unix 0600
  "logFile": "",               // JSONL 写操作审计；留空 = 仅内存
  "users": {}, "tokens": {},   // 明文引导（迁移/首次启动）；用户落盘即 bcrypt，令牌存哈希+明文
  "adminUser": "", "adminPassword": "" // 首次启动引导管理员（幂等）
}
```

CLI：`--host --port --root --mount --admin-mount --users-file --tokens-file
--providers-file --provider-secrets-file --engine-dir --log-file
--admin name:pass --user name:pass --token user:token`
（均可多次；已存在的用户再次 `--admin`/`--user` = 重置密码）。

## AI 代理（`/v1`，S3）

终端不直接持有 provider key：key 只存电台，终端用同一枚 Bearer token 调 `/v1`。
完整契约（含全量 JSON/SSE 样例与错误码）见 `D:\LONGWAVE_archive\docs\LONGWAVE_STATION_API.md` v0.4。

| 端点 | 作用 |
|---|---|
| `GET /v1/providers` | 当前账号 provider 列表（不含 key） |
| `GET/POST /v1/providers` | 查看 / 新建（`openai` chat，`tavily`/`brave`/`serpapi` search） |
| `GET/PUT/DELETE /v1/providers/{id}` | 查看 / 局部改 / 删（key 同时删除） |
| `POST /v1/chat/stream` | UIMessage[] → SSE，`{v:1,seq,event}` 信封 |
| `POST /v1/search` | 联网搜索并按统一结构返回 |

```bash
# 用管理员签发的终端 token
curl -H "Authorization: Bearer lw_..." http://127.0.0.1:19080/v1/providers
```

- `Authorization: Bearer lw_...`（与 `/dav` 同一 token，D9）；`X-LW-Protocol: 1` 可选。
- 流事件：`data: {"v":1,"seq":1,"event":{"type":"text_delta","id":"t1","text":"…","metadata":null}}`；
  错误事件 `{"v":1,"seq":n,"error":{"code":"upstream_error","message":"…"}}`。
- provider key 落 `providerSecretsFile`（Unix 0600），`providers.json` 永不含 key；
  `GET /v1/providers` 只返回 `hasKey` 布尔。
- 电台 `/v1` 代理不落盘对话内容，日志只记账号/provider/model。
- `lw-ai` 以只读快照 `vendor/lw-ai/` 引入（CI 自包含）；本地升级用
  `pwsh scripts/sync-engine.ps1` 从姊妹仓库同步（lw-ai + lw-core + lw-server）。
  上游不强制 rustfmt，脚本同步后会跑 `cargo fmt --all` 让 CI 的格式检查保持绿色。

## 账号引擎（`/api`，S4）

LW 终端模式（账号登录电台）下，**会话树、消息、agent loop、MCP 工具、记忆、附件全部在电台执行**，
终端只保留 UI。LW only 形态仍用终端本地引擎，两种形态共用同一套 `/api` 契约。

| 端点 | 作用 |
|---|---|
| `GET /conversations`、`/conversations/paged`、`/conversations/search` | 会话列表 / 分页 / 搜索 |
| `GET/DELETE /conversations/{id}` | 会话详情 / 删除 |
| `POST /conversations/{id}/messages`、`GET /conversations/{id}/stream` | 发消息 / SSE 流 |
| `POST /conversations/{id}/{edit,fork,regenerate,stop,title,config,pin,move,folder,...}` | 会话树操作 |
| `GET /events` | 生成错误/状态 SSE |
| `GET /api/settings`、`POST /api/settings/patch`、`/settings/assistant/*` | 设置整树读取与写入 |
| `/memory/*`、`/files/*` | 助手记忆库 / 附件 |
| `GET /folders`、`GET /ai-icon` | 文件夹 / provider 图标 |

- 认证：`Authorization: Bearer lw_...`（与 `/v1`、`/dav` 同 token）。
- 数据：`<engineDir>/<user>/conversations.db`、`settings.json`、`files/`；账号间物理隔离。
- provider：`/v1/providers` 仍是唯一真源；`/api/settings` 里的 `providers` 是**无 key 投影**，
  `apiKey` 恒为空；`/api/settings/provider*` 返回 403。
- key 注入：调用上游前由电台 `AiProvider` 从 secrets 文件取 key；settings 落盘永不含明文。
- 引擎未启用或路径不匹配：`404`。

## WebDAV 面（LiveSync v1 所需）

| 方法 | 语义要点 |
|---|---|
| OPTIONS | 匿名可探活；`DAV: 1` + Allow |
| GET/HEAD | 流式响应；强 ETag；If-None-Match/If-Modified-Since → 304；单区间 Range |
| PUT | 流式落盘（tmp+rename 防半写）；自动建父目录；新建 201 / 覆盖 204；If-Match/If-None-Match → 412 |
| MKCOL | 201；已存在 405；父缺失 409 |
| DELETE | 递归；缺失 404（客户端吞 404 保幂等） |
| PROPFIND | depth 0/1（infinity 按 1）；207；带 getetag |
| MOVE | Destination 绝对 URL/相对路径；`Overwrite: F` → 405；跨卷降级 copy+delete；manifest 原子写（tmp+MOVE）依赖此方法 |

明确不做：WebDAV 锁、多区间 Range、PROPFIND infinity。manifest 并发正确性靠客户端
tmp+MOVE 单写者 + 服务端条件写双保险。
2026-12-07：终端 M6-b 的真实 `lw_core::sync::SyncEngine` 已直接打电台 `/dav`
跑通完整闭环（推送/拉取/冲突/零变更/删除）；PUT 临时名唯一、PUT/MOVE 文件原子替换。

## 测试

```bat
cargo test --workspace
```

覆盖：Basic/Bearer 鉴权与吊销、路径越界、manifest tmp+MOVE 原子写、per-user 隔离、
条件读 304 / 条件写 412、PROPFIND、深层 PUT、HEAD、Range、MOVE 覆盖语义、
存量 `users.json` 兼容；管理面：管理员鉴权、用户 CRUD、配置合并写回、
存储根热切换与搬迁回滚、文件浏览器越界防护、磁盘浏览、同步日志、令牌签发/吊销；
AI 代理：Bearer/协议版本、provider CRUD 与账号隔离、key 不落元数据、chat SSE
归一化（seq/事件形状/上游 header）、上游错误、Tavily/Brave/SerpAPI 搜索归一化；
账号引擎：Bearer 鉴权、每账号独立会话库/settings、provider 无 key 投影与热刷新、
settings 账号隔离、provider 写端点 403；
LiveSync：真实终端客户端 ↔ 电台 `/dav` 首推/全量拉/冲突/零变更/删除闭环。

当前 **76 项全绿**（28 单元 + 13 管理面黑盒 + 8 AI 代理黑盒 + 16 WebDAV 黑盒 + 7 引擎黑盒 +
2 LiveSync 客户端集成 + 2 存量兼容）。
`cargo fmt --check` / `cargo clippy --workspace --all-targets -- -D warnings` 同样全绿。

## 开机自启（Windows 常驻）

```powershell
schtasks /create /tn LongwaveStation /tr "D:\station\LongwaveStation.exe --host 0.0.0.0 --root D:\station-data\webdav --users-file D:\station-data\users.json" /sc ONLOGON /rl HIGHEST
```

Linux/NAS 用 systemd 或容器直接跑二进制（容器镜像见上）。

## 已知限制 / 后续

- ETag 基于 mtime+size（同秒同长度覆盖会撞 etag，病态场景可接受；将来可换内容 sha256）。
- 无配额与限速；`conflicts/` 只存不清（协议如此，清理策略属客户端侧）。
- 开放模式（无用户）仅调试；生产务必建号 + HTTPS。
- 服务不含 TLS（反代最省心）；公网裸 HTTP 会明文传 Basic 密码，严禁。
- `/v1` 当前只做 `openai` chat 方言；`anthropic`/`google` 保留拒绝。断点续传/WebPush 在 S6。
- provider 的 `lastUsedAt` 未记录（与 token 相同，避免每请求写盘）。

## 历史与归属

- 早期 Kotlin 参照实现（RikkaSync）在 tag `kotlin-reference-s1` 中留档，
  仅用于 WebDAV 语义对拍与移植参照，不再维护。
- `vendor/lw-ai/`、`vendor/lw-core/`、`vendor/lw-server/` 是长波引擎的 MIT 快照
  （源自早期开发工作区 `rikkahub_windows/longwave/crates/`，该工作区已退役），
  分别用于 `/v1` 的 SSE 归一化与
  `/api` 的会话/工具/记忆引擎；署名见各目录 `LICENSE`。
- 本项目以 **MIT** 发布（D16，2026-12-08 起，替代原 AGPL-3.0）；开发参考了
  RikkaHub 的部分实现思路与代码，署名与许可声明见 [NOTICE](NOTICE)
  与 STATION_PLAN D1/D16。
- WebUI 内嵌字体：HarmonyOS Sans SC Bold（Huawei，HarmonyOS Sans 字体许可，未修改）与
  Geist（SIL OFL 1.1）；许可全文在 `crates/station-server/src/webui/assets/`。
