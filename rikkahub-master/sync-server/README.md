# RikkaSync Server（:sync-server）

RikkaHub 实时同步的 WebDAV 对端服务框架：**为这款软件专门实现的 WebDAV 子集**，
文件系统即存储，无外部依赖（Ktor CIO 纯 JVM）。

当前定位是**开发联调用的测试后端**；产品化路线：

1. ✅ WebDAV 子集 + Basic Auth（RikkaHub 实时同步/备份所需全部能力）
2. ⬜ 管理 WebUI（用户管理、用量统计、同步诊断）
3. ⬜ 打包：Windows .msi（jpackage）、Linux 容器（Dockerfile + systemd unit）
4. ⬜ HTTPS（Caddy 反代说明 / 内建自签引导）

## 运行

```bash
# 开发（gradle）
gradlew :sync-server:run --args="--port 19080 --root ./webdav-data --user rikka:secret"

# 产品形态（将来）
rikka-sync.exe --config sync-server.json
```

`sync-server.json`（可缺省，字段见 `SyncServerConfig`）：

```jsonc
{
  "host": "0.0.0.0",
  "port": 19080,
  "root": "webdav-data",
  "mount": "/dav",
  "users": { "rikka": "secret" }   // 留空 = 无鉴权（仅本机调试！）
}
```

## RikkaHub 端配置

设置 → 备份 → WebDAV：

- URL：`http://<host>:<port>/dav`
- 用户名 / 密码：与 `--user` 一致
- 路径：`rikkahub_backups`（默认即可，live 同步自动挂在其下 `live/` 子目录）

## 实现的 WebDAV 面

| 方法 | 语义 |
|---|---|
| OPTIONS | `DAV: 1`，Allow 列表 |
| GET/HEAD | 文件；目录回 405（应走 PROPFIND） |
| PUT | 流式写，自动建父目录；新建 201 / 覆盖 204 |
| MKCOL | 201；已存在 405；父缺失 409 |
| DELETE | 递归删除；缺失 404 |
| PROPFIND | depth 0/1（infinity 按 1），207 Multistatus |
| MOVE | Destination 支持绝对 URL/相对路径；Overwrite:F→405 |

明确不做：锁（II/RFC4918 locking）、Range 之外的 advanced feature。

## 已知限制（测试框架阶段）

- GET 整文件入堆再响应（附件一般 < 几十 MB，暂够；产品化改流式响应）
- 无配额/审计日志
- users 为明文 JSON（产品化改哈希）
