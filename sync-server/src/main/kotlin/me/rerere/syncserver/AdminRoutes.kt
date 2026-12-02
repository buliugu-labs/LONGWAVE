package me.rerere.syncserver

import io.ktor.http.HttpHeaders
import io.ktor.http.HttpStatusCode
import io.ktor.server.application.ApplicationCall
import io.ktor.server.request.receiveText
import io.ktor.server.response.header
import io.ktor.server.response.respond
import io.ktor.server.response.respondFile
import io.ktor.server.response.respondText
import io.ktor.server.routing.Route
import io.ktor.server.routing.delete
import io.ktor.server.routing.get
import io.ktor.server.routing.post
import io.ktor.server.routing.put
import io.ktor.server.routing.route
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.put
import java.io.File
import java.util.Base64
import java.util.concurrent.ConcurrentHashMap
import kotlin.math.max

/**
 * 管理端（REST + WebUI 后端）：
 *   GET    /admin/api/status                      服务器状态
 *   GET    /admin/api/users                       用户列表（含用量）
 *   POST   /admin/api/users                       {name,password,admin} 建号/重置
 *   DELETE /admin/api/users/{name}                删号（不删数据目录）
 *   PUT    /admin/api/users/{name}/password       改密
 *   GET    /admin/api/config                      可编辑设置（不含敏感引导字段）
 *   PUT    /admin/api/config                      改设置；root 即时生效并自动搬迁数据，其余重启生效
 *   GET    /admin/api/logs?limit=                 最近写操作日志
 *   GET    /admin/api/files?path=                 当前账号 WebDAV 数据文件树（按账号隔离）
 *   GET    /admin/api/files/download?path=        下载其中的文件
 *   GET    /admin/api/browse?path=                服务器磁盘目录浏览（设置页选保存路径用）
 * 鉴权：Basic Auth，且账号必须带 admin 标记。
 */

@Serializable
data class AdminStatusDto(
    val version: String,
    val startedAt: Long,
    val uptimeSeconds: Long,
    val host: String,
    val port: Int,
    val mount: String,
    val root: String,
    val perUserIsolation: Boolean,
    val openAccess: Boolean,
    val userCount: Int,
    val totalBytes: Long,
    val totalObjects: Long,
    val logFile: String,
    /** 其他设备实际会连的地址（RikkaHub 端 URL 候选，供 WebUI 展示） */
    val lanUrls: List<String>,
)

/** WebUI 设置页的可编辑配置（不含 users/adminPassword 等敏感引导字段） */
@Serializable
data class AdminConfigDto(
    val host: String,
    val port: Int,
    val root: String,
    val mount: String,
    val adminMount: String,
    val usersFile: String,
    val logFile: String,
)

@Serializable
data class AdminConfigPutRequest(
    val host: String? = null,
    val port: Int? = null,
    val root: String? = null,
    val mount: String? = null,
    val adminMount: String? = null,
    val usersFile: String? = null,
    val logFile: String? = null,
)

@Serializable
data class AdminConfigResultDto(
    val config: AdminConfigDto,
    val configPath: String,
    /** host/port/mount 等改动需重启；root 是即时生效的，不在此列 */
    val restartRequired: Boolean,
    val rootChanged: Boolean = false,
    val oldRoot: String? = null,
)

@Serializable
data class AdminUserDto(
    val name: String,
    val admin: Boolean,
    val createdAt: Long,
    val objects: Long,
    val bytes: Long,
)

@Serializable
data class AdminUserUpsertRequest(
    val name: String,
    val password: String,
    val admin: Boolean = false,
)

@Serializable
data class AdminPasswordRequest(val password: String)

@Serializable
data class AdminMessageDto(val message: String)

@Serializable
data class AdminLogsDto(val entries: List<LogEntry>)

/** 文件浏览器：某个账号 WebDAV 命名空间下的目录列表（path 为相对该命名空间根的路径） */
@Serializable
data class FilesBrowseDto(
    val path: String,
    val parent: String?,
    val entries: List<FileEntryDto>,
    val truncated: Boolean,
)

@Serializable
data class FileEntryDto(
    val name: String,
    val path: String,
    val dir: Boolean,
    val size: Long,
    val mtime: Long,
)

/** 服务器磁盘目录浏览（只列子目录；path=null 表示列出磁盘/挂载根） */
@Serializable
data class DirBrowseDto(
    val path: String?,
    val parent: String?,
    val entries: List<DirEntryDto>,
    val truncated: Boolean,
)

@Serializable
data class DirEntryDto(val name: String, val path: String)

private class UsageCache {
    private data class Hit(val at: Long, val objects: Long, val bytes: Long)
    private val map = ConcurrentHashMap<String, Hit>()

    fun usage(dir: File, ttlMs: Long = 15_000): Pair<Long, Long> {
        val key = dir.path
        map[key]?.takeIf { System.currentTimeMillis() - it.at < ttlMs }?.let { return it.objects to it.bytes }
        if (!dir.isDirectory) return 0L to 0L
        var objects = 0L
        var bytes = 0L
        dir.walkTopDown().filter { it.isFile }.forEach {
            objects++
            bytes += it.length()
        }
        map[key] = Hit(System.currentTimeMillis(), objects, bytes)
        return objects to bytes
    }

    fun invalidate(name: String, root: File) {
        map.remove(File(root, name).path)
    }
}

private fun normalizeMount(value: String?, current: String): String {
    if (value == null) return current
    val trimmed = value.trim()
    return if (trimmed.startsWith("/")) trimmed else "/$trimmed"
}

/** 其他设备实际可达的 WebDAV 地址（绑 '::'/0.0.0.0 时枚举网卡并含 v6，否则就一个） */
private fun lanUrls(cfg: SyncServerConfig): List<String> = clientUrls(cfg)

private fun basicCredential(call: ApplicationCall): Pair<String, String>? {
    val header = call.request.headers[HttpHeaders.Authorization] ?: return null
    if (!header.startsWith("Basic ", ignoreCase = true)) return null
    val decoded = runCatching {
        String(Base64.getDecoder().decode(header.substring(6).trim()), Charsets.UTF_8)
    }.getOrNull() ?: return null
    return decoded.substringBefore(':') to decoded.substringAfter(':', "")
}

private suspend fun requireAdmin(call: ApplicationCall, store: UserStore): UserStore.UserEntry? {
    if (store.isEmpty()) {
        // 开放模式（无任何用户配置）视为本机调试，管理端直接放行
        return UserStore.UserEntry(name = "open", hash = "", admin = true)
    }
    val cred = basicCredential(call)
    val user = cred?.let { store.verify(it.first, it.second) }
    if (user == null || !user.admin) {
        // 故意不发 WWW-Authenticate：WebUI 用自带表单 + 手动 Basic 头，
        // 若带此头浏览器会对失败的 fetch 弹原生认证框，和页面登录表单叠成两层（#易用性）
        call.respond(HttpStatusCode.Unauthorized, AdminMessageDto("admin credentials required"))
        return null
    }
    return user
}

fun Route.adminApi(
    cfg: SyncServerConfig,
    store: UserStore,
    accessLog: SyncAccessLog,
    version: String,
    startedAt: Long,
    configFile: File,
    storage: StorageRoot,
) {
    val usage = UsageCache()

    route("status") {
        get {
            requireAdmin(call, store) ?: return@get
            val rootDir = storage.current
            // 直接统计当前 root（含 per-user 子目录）= 真实磁盘占用
            val (totalObjects, totalBytes) = usage.usage(rootDir)
            val now = System.currentTimeMillis()
            call.respond(
                AdminStatusDto(
                    version = version,
                    startedAt = startedAt,
                    uptimeSeconds = max(0, (now - startedAt) / 1000),
                    host = cfg.host,
                    port = cfg.port,
                    mount = cfg.mount,
                    root = rootDir.absolutePath,
                    perUserIsolation = !store.isEmpty(),
                    openAccess = store.isEmpty(),
                    userCount = store.list().size,
                    totalBytes = totalBytes,
                    totalObjects = totalObjects,
                    logFile = cfg.logFile,
                    lanUrls = lanUrls(cfg),
                )
            )
        }
    }

    route("config") {
        get {
            requireAdmin(call, store) ?: return@get
            call.respond(
                AdminConfigDto(
                    host = cfg.host, port = cfg.port, root = storage.current.path,
                    mount = cfg.mount, adminMount = cfg.adminMount,
                    usersFile = cfg.usersFile, logFile = cfg.logFile,
                )
            )
        }
        put {
            requireAdmin(call, store) ?: return@put
            val req = runCatching {
                adminJson.decodeFromString(AdminConfigPutRequest.serializer(), call.receiveText())
            }.getOrNull() ?: return@put call.respond(HttpStatusCode.BadRequest, AdminMessageDto("invalid json body"))

            // 校验后才落盘；全部字段可缺省（缺省 = 保持原值）
            val host = req.host?.trim().orEmpty().ifBlank { cfg.host }
            val port = req.port ?: cfg.port
            val oldRoot = storage.current
            val root = req.root?.trim().orEmpty().ifBlank { oldRoot.path }
            val mount = normalizeMount(req.mount, cfg.mount)
            val adminMount = normalizeMount(req.adminMount, cfg.adminMount)
            val usersFile = req.usersFile?.trim().orEmpty().ifBlank { cfg.usersFile }
            val logFile = req.logFile?.trim().orEmpty().ifBlank { cfg.logFile }

            val err = when {
                host.isBlank() -> "host must not be blank"
                port !in 1..65535 -> "port out of range (1-65535)"
                root.isBlank() -> "root must not be blank"
                usersFile.isBlank() -> "usersFile must not be blank"
                mount.trimStart('/').isEmpty() -> "mount must be non-empty (e.g. /dav)"
                adminMount.trimStart('/').isEmpty() -> "adminMount must be non-empty (e.g. /admin)"
                // 若请求同时给了两个挂载点，先自查它们不相等（否则会和内存旧值比出错）
                req.mount != null && req.adminMount != null && normalizeMount(req.mount, "") == normalizeMount(req.adminMount, "") ->
                    "adminMount must differ from mount"
                else -> null
            }
            if (err != null) return@put call.respond(HttpStatusCode.BadRequest, AdminMessageDto(err))

            // 保存路径：先热切换（搬数据），成功才落盘配置；失败原样返回、什么都不动
            val rootChanged = File(root).absoluteFile.normalize() != oldRoot
            if (rootChanged) {
                storage.switchTo(root)?.let { reason ->
                    return@put call.respond(HttpStatusCode.BadRequest, AdminMessageDto("cannot switch root: $reason"))
                }
            }

            // 合并写回原配置文件（保留 users/adminUser 等本 API 不展示的字段），原子 tmp+rename
            val merged = buildJsonObject {
                runCatching {
                    if (configFile.isFile) adminJson.parseToJsonElement(configFile.readText()).jsonObject.forEach { (k, v) -> put(k, v) }
                }
                put("host", host); put("port", port); put("root", root); put("mount", mount)
                put("adminMount", adminMount); put("usersFile", usersFile); put("logFile", logFile)
            }
            val tmp = File(configFile.parentFile ?: File("."), configFile.name + ".tmp")
            tmp.parentFile?.mkdirs()
            tmp.writeText(adminJson.encodeToString(merged), Charsets.UTF_8)
            if (!tmp.renameTo(configFile)) {
                configFile.delete()
                if (!tmp.renameTo(configFile)) {
                    tmp.delete()
                    return@put call.respond(HttpStatusCode.InternalServerError, AdminMessageDto("failed to write ${configFile.absolutePath}"))
                }
            }
            call.respond(
                AdminConfigResultDto(
                    config = AdminConfigDto(host, port, storage.current.path, mount, adminMount, usersFile, logFile),
                    configPath = configFile.absolutePath,
                    // root 即时生效；监听/端口/挂载点/用户文件/日志文件要重启才生效
                    restartRequired = host != cfg.host || port != cfg.port || mount != cfg.mount ||
                        adminMount != cfg.adminMount || usersFile != cfg.usersFile || logFile != cfg.logFile,
                    rootChanged = rootChanged,
                    oldRoot = if (rootChanged) oldRoot.path else null,
                )
            )
        }
    }

    route("users") {
        get {
            requireAdmin(call, store) ?: return@get
            val rootDir = storage.current
            call.respond(
                store.list().map { u ->
                    val (o, b) = usage.usage(File(rootDir, u.name))
                    AdminUserDto(u.name, u.admin, u.createdAt, o, b)
                }
            )
        }
        post {
            requireAdmin(call, store) ?: return@post
            val req = runCatching {
                Json.decodeFromString(AdminUserUpsertRequest.serializer(), call.receiveText())
            }.getOrNull() ?: return@post call.respond(HttpStatusCode.BadRequest, AdminMessageDto("invalid json body"))
            if (req.password.length < 6) {
                return@post call.respond(HttpStatusCode.BadRequest, AdminMessageDto("password too short (>=6)"))
            }
            val entry = try {
                store.upsert(req.name, req.password, req.admin)
            } catch (e: IllegalArgumentException) {
                return@post call.respond(HttpStatusCode.BadRequest, AdminMessageDto(e.message ?: "invalid username"))
            }
            usage.invalidate(entry.name, storage.current)
            call.respond(HttpStatusCode.Created, AdminUserDto(entry.name, entry.admin, entry.createdAt, 0, 0))
        }
        put("{name}/password") {
            requireAdmin(call, store) ?: return@put
            val name = call.parameters["name"] ?: return@put call.respond(HttpStatusCode.BadRequest, AdminMessageDto("missing name"))
            val req = runCatching {
                Json.decodeFromString(AdminPasswordRequest.serializer(), call.receiveText())
            }.getOrNull() ?: return@put call.respond(HttpStatusCode.BadRequest, AdminMessageDto("invalid json body"))
            if (req.password.length < 6) {
                return@put call.respond(HttpStatusCode.BadRequest, AdminMessageDto("password too short (>=6)"))
            }
            if (store.get(name) == null) return@put call.respond(HttpStatusCode.NotFound, AdminMessageDto("no such user"))
            store.upsert(name, req.password, admin = store.get(name)!!.admin)
            call.respond(AdminMessageDto("password updated"))
        }
        delete("{name}") {
            val caller = requireAdmin(call, store) ?: return@delete
            val name = call.parameters["name"] ?: return@delete call.respond(HttpStatusCode.BadRequest, AdminMessageDto("missing name"))
            if (name == caller.name) {
                return@delete call.respond(HttpStatusCode.BadRequest, AdminMessageDto("cannot delete yourself"))
            }
            if (!store.remove(name)) return@delete call.respond(HttpStatusCode.NotFound, AdminMessageDto("no such user"))
            usage.invalidate(name, storage.current)
            call.respond(AdminMessageDto("user removed (data directory kept)"))
        }
    }

    route("logs") {
        get {
            requireAdmin(call, store) ?: return@get
            val limit = call.parameters["limit"]?.toIntOrNull() ?: 100
            call.respond(AdminLogsDto(accessLog.recent(limit)))
        }
    }

    // ---- 文件浏览器：当前登录账号自己的 WebDAV 命名空间（开放模式=共享根） ----
    route("files") {
        get {
            val caller = requireAdmin(call, store) ?: return@get
            val base = if (store.isEmpty()) storage.current else File(storage.current, caller.name)
            val rel = call.request.queryParameters["path"].orEmpty()
            val dir = safeUnder(base, rel)
                ?: return@get call.respond(HttpStatusCode.Forbidden, AdminMessageDto("path escapes namespace"))
            if (!dir.exists()) return@get call.respond(HttpStatusCode.NotFound, AdminMessageDto("no such directory"))
            if (!dir.isDirectory) return@get call.respond(HttpStatusCode.BadRequest, AdminMessageDto("not a directory"))
            val sorted = dir.listFiles().orEmpty()
                .sortedWith(compareBy({ !it.isDirectory }, { it.name.lowercase() }))
            val page = sorted.take(1000)
            // rel 的上一级（"a/b" -> "a"，"a" -> null）
            val parentRel = rel.trimEnd('/').substringBeforeLast('/', "").ifEmpty { null }
            call.respond(
                FilesBrowseDto(
                    path = rel, parent = parentRel, truncated = sorted.size > page.size,
                    entries = page.map { f ->
                        FileEntryDto(
                            name = f.name,
                            path = if (rel.isEmpty()) f.name else "${rel.trimEnd('/')}/${f.name}",
                            dir = f.isDirectory,
                            size = if (f.isDirectory) 0L else f.length(),
                            mtime = f.lastModified(),
                        )
                    },
                )
            )
        }
        get("download") {
            val caller = requireAdmin(call, store) ?: return@get
            val base = if (store.isEmpty()) storage.current else File(storage.current, caller.name)
            val rel = call.request.queryParameters["path"].orEmpty()
            val f = safeUnder(base, rel)
                ?: return@get call.respond(HttpStatusCode.Forbidden, AdminMessageDto("path escapes namespace"))
            if (!f.isFile) return@get call.respond(HttpStatusCode.NotFound, AdminMessageDto("not a file"))
            call.respondFile(f)
        }
    }

    // ---- 服务器磁盘目录浏览（设置页选保存路径；管理端可信账号，可看整台机器） ----
    route("browse") {
        get {
            requireAdmin(call, store) ?: return@get
            val q = call.request.queryParameters["path"]?.ifBlank { null }
            if (q == null) {
                val roots = runCatching { File.listRoots() }.getOrDefault(emptyArray())
                return@get call.respond(DirBrowseDto(null, null, roots.map { DirEntryDto(it.absolutePath, it.absolutePath) }, false))
            }
            val dir = runCatching { File(q).canonicalFile }.getOrNull()
            if (dir == null || !dir.isDirectory) {
                return@get call.respond(HttpStatusCode.NotFound, AdminMessageDto("directory not found"))
            }
            val kids = dir.listFiles { f: File -> f.isDirectory }.orEmpty().sortedBy { it.name.lowercase() }
            val page = kids.take(300)
            call.respond(
                DirBrowseDto(
                    path = dir.path,
                    parent = dir.parentFile?.absolutePath,
                    entries = page.map { DirEntryDto(it.name, it.absolutePath) },
                    truncated = kids.size > page.size,
                )
            )
        }
    }
}

/** rel 解析到 base 命名空间内的规范路径；任何越界（..、绝对路径出逃）返回 null */
private fun safeUnder(base: File, rel: String): File? {
    val rootC = runCatching { base.canonicalFile }.getOrNull() ?: return null
    val f = runCatching { if (rel.isBlank()) rootC else File(rootC, rel).canonicalFile }.getOrNull() ?: return null
    return if (f.path == rootC.path || f.path.startsWith(rootC.path + File.separator)) f else null
}
