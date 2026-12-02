package me.rerere.syncserver

import kotlinx.serialization.Serializable

/**
 * 服务端配置（sync-server.json，可缺省；CLI 参数覆盖本文件）。
 *
 * 密码不直接存这里：`users` 里允许写明文（仅用于首次迁移），启动时会 bcrypt 后
 * 落盘到 [usersFile]（users.json），之后一律以 users.json 为准。
 * 推荐用 `--admin name:pass` / WebUI 管理页建用户。
 */
@Serializable
data class SyncServerConfig(
    /** 默认 '::' 双栈监听（一个 socket 同时收 IPv4+IPv6）；无 IPv6 栈的机器会自动降级 0.0.0.0 */
    val host: String = "::",
    val port: Int = 19080,
    /** WebDAV 存储根目录；启用用户隔离后每个用户的数据在 <root>/<username>/ 下 */
    val root: String = "webdav-data",
    /** WebDAV 挂载前缀，客户端 WebDavConfig.url 填 http://host:port + 该前缀 */
    val mount: String = "/dav",
    /** 管理端（API + WebUI）挂载前缀 */
    val adminMount: String = "/admin",
    /** 用户密码哈希落盘位置 */
    val usersFile: String = "users.json",
    /** 访问日志（JSON lines）路径，留空 = 只保留内存环形缓冲（WebUI 可查最近 500 条） */
    val logFile: String = "",
    /** 用户名 -> 密码（明文仅作迁移引导；推荐留空，改用 --admin/--user 建号） */
    val users: Map<String, String> = emptyMap(),
    /** 首次启动引导管理员：两者都非空时创建（幂等，已存在不覆盖） */
    val adminUser: String = "",
    val adminPassword: String = "",
)
