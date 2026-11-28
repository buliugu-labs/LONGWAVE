package me.rerere.syncserver

import kotlinx.serialization.Serializable

/**
 * 服务端配置（sync-server.json，缺省自动生成）。
 * users 为空时服务不做鉴权（仅局域网/本机调试建议）。
 */
@Serializable
data class SyncServerConfig(
    val host: String = "127.0.0.1",
    val port: Int = 19080,
    /** WebDAV 存储根目录 */
    val root: String = "webdav-data",
    /** 挂载前缀，客户端 WebDavConfig.url 填 http://host:port + 该前缀 */
    val mount: String = "/dav",
    /** 用户名 -> 密码 */
    val users: Map<String, String> = emptyMap(),
)
