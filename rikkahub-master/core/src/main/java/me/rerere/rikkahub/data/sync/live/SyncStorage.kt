package me.rerere.rikkahub.data.sync.live

import io.ktor.client.HttpClient
import me.rerere.rikkahub.data.datastore.WebDavConfig
import me.rerere.rikkahub.data.sync.webdav.WebDavClient
import me.rerere.rikkahub.data.sync.webdav.WebDavException

/**
 * 同步引擎对远端存储的最小抽象：只有 KV（get/put/delete）+ 目录/探活/可选原子改名。
 * WebDAV 之外将来接 S3/本地共享盘也只需再实现一个本接口（见报告给移动端的对接部分）。
 * path 都是相对 live 根的 POSIX 风格路径（如 conversations/xxx.json）。
 */
interface SyncStorage {
    /** 连通性 + 认证探测，失败抛异常 */
    suspend fun probe()

    /** 确保 live 根目录存在（幂等） */
    suspend fun ensureRoot()

    /** 不存在返回 null；其他错误抛异常 */
    suspend fun get(path: String): ByteArray?

    suspend fun put(path: String, bytes: ByteArray)

    /** 幂等删除（不存在不报错） */
    suspend fun delete(path: String)

    /**
     * 服务端内原子改名（manifest 的 tmp+move 用）。
     * 返回 false 表示服务器不支持 MOVE（如部分坚果云网关），调用方降级为直接覆盖写。
     */
    suspend fun move(fromPath: String, toPath: String): Boolean = false
}

class WebDavSyncStorage(
    private val config: WebDavConfig,
    httpClient: HttpClient,
) : SyncStorage {
    private val client = WebDavClient(config, httpClient)

    private fun fullPath(path: String) = "${SyncProtocol.LIVE_DIR_NAME}/$path"

    override suspend fun probe() {
        client.propfind(depth = 0).getOrThrow()
    }

    override suspend fun ensureRoot() {
        client.mkcol(SyncProtocol.LIVE_DIR_NAME).getOrThrow()
        // 部分服务器对已存在的目录回 405，mkcol 内部已视为成功
    }

    override suspend fun get(path: String): ByteArray? {
        return try {
            client.get(fullPath(path)).getOrThrow()
        } catch (e: WebDavException) {
            if (e.statusCode == 404) null else throw e
        }
    }

    override suspend fun put(path: String, bytes: ByteArray) {
        client.put(fullPath(path), bytes, "application/octet-stream").getOrThrow()
    }

    override suspend fun delete(path: String) {
        try {
            client.delete(fullPath(path)).getOrThrow()
        } catch (e: WebDavException) {
            // 幂等删除：已不存在视为成功
            if (e.statusCode != 404) throw e
        }
    }

    override suspend fun move(fromPath: String, toPath: String): Boolean {
        return try {
            client.move(fullPath(fromPath), fullPath(toPath)).getOrThrow()
            true
        } catch (e: WebDavException) {
            // 405/501 = 不支持 MOVE；404 = 源文件已不在（并发场景），交给调用方重试
            if (e.statusCode == 405 || e.statusCode == 501) false else throw e
        }
    }
}
