package me.rerere.syncserver

import io.ktor.http.ContentType
import io.ktor.http.HttpHeaders
import io.ktor.http.HttpMethod
import io.ktor.http.HttpStatusCode
import io.ktor.server.application.Application
import io.ktor.server.application.ApplicationCall
import io.ktor.server.application.install
import io.ktor.server.cio.CIO
import io.ktor.server.engine.embeddedServer
import io.ktor.server.plugins.compression.Compression
import io.ktor.server.plugins.compression.gzip
import io.ktor.server.plugins.compression.minimumSize
import io.ktor.server.plugins.contentnegotiation.ContentNegotiation
import io.ktor.serialization.kotlinx.json.json
import io.ktor.server.request.path
import io.ktor.server.response.header
import io.ktor.server.response.respondRedirect
import io.ktor.server.response.respondText
import io.ktor.server.routing.get
import io.ktor.server.routing.route
import io.ktor.server.routing.routing
import kotlinx.serialization.json.Json
import java.io.File
import java.net.Inet4Address
import java.net.Inet6Address
import java.net.NetworkInterface
import kotlin.system.exitProcess

/**
 * RikkaSync Server：RikkaHub 实时同步的产品化 WebDAV 对端。
 *
 * 用法：
 *   开发    gradlew :sync-server:run --args="--port 19080 --admin rikka:secret123"
 *   脱管    build/install/rikka-sync/bin/rikka-sync(.bat) --config sync-server.json
 *   Docker  见仓库根 Dockerfile（数据卷挂 /data）
 * RikkaHub 端（设置→备份→WebDAV）：
 *   url = http://<host>:<port>/dav   用户名/密码 = 建的用户   路径留默认
 * 管理 WebUI：http://<host>:<port>/admin/
 */

const val SERVER_VERSION = "1.0.0"

val adminJson = Json { ignoreUnknownKeys = true; encodeDefaults = true }

fun main(args: Array<String>) {
    val parse = parseArgs(args)
    var cfg = parse.first
    val configFile = parse.second

    // '::' = 双栈单监听（一个 socket 同时收 IPv4+IPv6，JDK/Windows 默认开启 dual-stack）；
    // 本机没有 IPv6 栈时自动降级为 0.0.0.0（仅 IPv4），避免直接起不来
    if (cfg.host == "::" && !canBind(cfg.host, cfg.port)) {
        System.err.println("[rikka-sync] WARNING: cannot bind '::' (IPv6 disabled on this host?), falling back to 0.0.0.0 (IPv4-only)")
        cfg = cfg.copy(host = "0.0.0.0")
    }

    File(cfg.root).mkdirs()
    val store = UserStore(cfg.usersFile)
    if (store.importPlaintext(cfg.users)) {
        println("[rikka-sync] migrated plaintext users from config into ${File(cfg.usersFile).absolutePath} (bcrypt)")
    }
    if (cfg.adminUser.isNotBlank() && cfg.adminPassword.isNotBlank() && store.get(cfg.adminUser) == null) {
        store.upsert(cfg.adminUser, cfg.adminPassword, admin = true)
        println("[rikka-sync] bootstrapped admin user '${cfg.adminUser}'")
    }
    val accessLog = SyncAccessLog(cfg.logFile)

    println("[rikka-sync] version      : $SERVER_VERSION")
    println("[rikka-sync] WebDAV root  : ${File(cfg.root).absolutePath}")
    println("[rikka-sync] users        : ${if (store.isEmpty()) "<NONE - open access, LAN debug only!>" else store.list().joinToString { "${it.name}${if (it.admin) "(admin)" else ""}" }}")
    if (store.isEmpty()) {
        System.err.println("[rikka-sync] WARNING: no users configured. Use --admin name:pass or sync-server.json adminUser/adminPassword.")
    }

    // 多端同步的关键就是"手机/别的电脑连过来"，把客户端该填的地址直接算出来打给用户
    val bindAll = cfg.host == "0.0.0.0" || cfg.host == "::"
    val clientUrlList = clientUrls(cfg)
    if (bindAll) {
        val stack = if (cfg.host == "::") "'::' dual-stack (IPv4 + IPv6)" else "0.0.0.0 (IPv4 only)"
        println("[rikka-sync] listening    : $stack :${cfg.port} (all interfaces)")
        if (clientUrlList.isEmpty()) {
            println("[rikka-sync] RikkaHub URL : <服务器对外 IP>:${cfg.port}${cfg.mount}  (no usable non-loopback address found!)")
        } else {
            clientUrlList.forEach { println("[rikka-sync] RikkaHub URL : $it   <- LAN 设备（手机/其他电脑）填这个") }
            println("[rikka-sync] Admin UI     : ${clientAdminUrl(cfg)}")
        }
        println("[rikka-sync] NOTE         : 公网/跨网段部署务必套 HTTPS 反代（见 README），并确保防火墙放行 ${cfg.port}")
    } else {
        println("[rikka-sync] listening    : http://${cfg.host}:${cfg.port}${cfg.mount}")
        println("[rikka-sync] Admin UI     : ${clientAdminUrl(cfg)}")
        if (!cfg.host.startsWith("127.") && !cfg.host.startsWith("::1")) {
            println("[rikka-sync] NOTE         : bound to a single address; use --host '::' (dual-stack) or '0.0.0.0' to listen on all interfaces")
        } else {
            println("[rikka-sync] WARNING      : bound to loopback only - other devices CANNOT reach it.")
            println("[rikka-sync]              : multi-device sync needs --host '::' (IPv4+IPv6) or '0.0.0.0', then fill a LAN address below:")
            lanIPv4Addresses().forEach { println("[rikka-sync]              :   http://$it:${cfg.port}${cfg.mount}") }
        }
    }

    embeddedServer(CIO, port = cfg.port, host = cfg.host) {
        syncServerModule(cfg, store, accessLog, configFile)
    }.start(wait = true)
}

/** 试探式绑定（在 ktor 启动前验证地址族是否可用，用于 :: → 0.0.0.0 降级决策） */
private fun canBind(host: String, port: Int): Boolean = runCatching {
    java.net.ServerSocket().use { it.bind(java.net.InetSocketAddress(host, port)) }
}.isSuccess

/**
 * 客户端实际会连的地址清单（横幅与 WebUI 共用）：
 *  - '::'  → 双栈：全部非回环 IPv4 + 全局/ULA IPv6（v6 按 URL 规范加方括号）
 *  - 单地址 → 就一个；IPv6 字面量自动包方括号
 * fe80: link-local 需要区域 ID（%wlan 之类）才能连，RikkaHub 端支持未知，故不进清单。
 */
internal fun clientUrls(cfg: SyncServerConfig): List<String> {
    val mount = cfg.mount.trimEnd('/')
    val hostPart: List<String> = when {
        cfg.host == "::" -> lanIPv4Addresses() + lanIPv6Addresses().map { "[$it]" }
        cfg.host == "0.0.0.0" -> lanIPv4Addresses()
        cfg.host.contains(':') -> listOf("[${cfg.host}]")
        else -> listOf(cfg.host)
    }
    return hostPart.map { "http://$it:${cfg.port}$mount" }
}

/** 从 clientUrls 取第一个主机部分拼管理端地址（横幅展示用） */
internal fun clientAdminUrl(cfg: SyncServerConfig): String {
    val first = clientUrls(cfg).firstOrNull() ?: return "http://<服务器 IP>:${cfg.port}${cfg.adminMount}/"
    val host = first.removePrefix("http://").substringBeforeLast(':')
    return "http://$host:${cfg.port}${cfg.adminMount}/"
}

/** 本机所有非回环 IPv4（手机/其他设备实际会连这些地址） */
internal fun lanIPv4Addresses(): List<String> =
    runCatching {
        NetworkInterface.getNetworkInterfaces().asSequence()
            .filter { it.isUp && !it.isLoopback }
            .flatMap { it.inetAddresses.asSequence() }
            .filterIsInstance<Inet4Address>()
            .map { it.hostAddress }
            .filter { !it.startsWith("169.254.") } // 排除 APIPA 自动私址
            .toList()
    }.getOrDefault(emptyList())

/** 本机全局/ULA IPv6（排除 link-local fe80::/10 与废弃的 site-local fec0::/10） */
internal fun lanIPv6Addresses(): List<String> =
    runCatching {
        NetworkInterface.getNetworkInterfaces().asSequence()
            .filter { it.isUp && !it.isLoopback }
            .flatMap { it.inetAddresses.asSequence() }
            .filterIsInstance<Inet6Address>()
            .filter { !it.isLinkLocalAddress && !it.isSiteLocalAddress }
            .map { it.hostAddress.substringBefore('%') } // 去区域 ID 尾巴
            .toList()
    }.getOrDefault(emptyList())

fun Application.syncServerModule(
    cfg: SyncServerConfig,
    store: UserStore,
    accessLog: SyncAccessLog,
    configFile: File = File("sync-server.json"),
) {
    if (cfg.adminMount.trim('/') == cfg.mount.trimStart('/').trimEnd('/')) {
        System.err.println("[rikka-sync] adminMount must differ from mount")
        exitProcess(2)
    }
    install(Compression) {
        gzip { minimumSize(1024) } // manifest/settings JSON 高压缩比
    }
    install(ContentNegotiation) {
        json(adminJson) // 管理 API 的 @Serializable DTO 出入参
    }
    val storage = StorageRoot(cfg.root)
    val handler = WebDavHandler(cfg, store, accessLog, storage)
    val adminMount = cfg.adminMount.trim('/')
    routing {
        // "/" 跳管理台，方便裸端口访问
        get("/") { call.respondRedirect("/$adminMount/") }
        // 健康检查（探活/反代用，无需鉴权）
        get("/healthz") { call.respondText("ok ${SERVER_VERSION}", status = HttpStatusCode.OK) }

        // ---- 管理 WebUI + API ----
        route(adminMount) {
            // Ktor 3 不归一化尾斜杠，两种写法都要接住
            get { call.respondAdminUi() }
            get("/") { call.respondAdminUi() }
            route("api") {
                adminApi(cfg, store, accessLog, SERVER_VERSION, System.currentTimeMillis(), configFile, storage)
            }
        }

        // ---- WebDAV：Ktor route 只分发注册过的 HttpMethod，PROPFIND/MOVE/MKCOL 逐个注册 ----
        val methods = listOf(
            HttpMethod.Get, HttpMethod.Head, HttpMethod.Put, HttpMethod.Delete,
            HttpMethod.Options, HttpMethod("PROPFIND"), HttpMethod("MOVE"), HttpMethod("MKCOL"),
        )
        val mountPath = cfg.mount.trimStart('/').trimEnd('/')
        if (mountPath.isEmpty()) {
            System.err.println("[rikka-sync] mount must be non-empty (e.g. /dav)")
            exitProcess(2)
        }
        for (m in methods) {
            route(mountPath, m) {
                handle { handler.handle(call) }
                route("{tail...}", m) {
                    handle { handler.handle(call) }
                }
            }
        }
    }
}

private suspend fun ApplicationCall.respondAdminUi() {
    response.header(HttpHeaders.CacheControl, "no-store")
    respondText(readClasspath("webui/index.html"), ContentType.Text.Html)
}

private fun readClasspath(path: String): String =
    WebDavHandler::class.java.getResourceAsStream("/$path")?.readBytes()?.decodeToString()
        ?: error("missing classpath resource: $path")

private fun parseArgs(args: Array<String>): Pair<SyncServerConfig, File> {
    var cfg = SyncServerConfig()

    // --config file first, then CLI flags override
    val configPath = arg(args, "--config") ?: "sync-server.json"
    val configFile = File(configPath)
    if (configFile.isFile) {
        cfg = adminJson.decodeFromString(SyncServerConfig.serializer(), configFile.readText())
    } else if (configPath != "sync-server.json") {
        System.err.println("[rikka-sync] config file not found: $configPath")
        exitProcess(2)
    }

    arg(args, "--host")?.let { cfg = cfg.copy(host = it) }
    arg(args, "--port")?.toIntOrNull()?.let { cfg = cfg.copy(port = it) }
    arg(args, "--root")?.let { cfg = cfg.copy(root = it) }
    arg(args, "--mount")?.let { cfg = cfg.copy(mount = if (it.startsWith("/")) it else "/$it") }
    arg(args, "--admin-mount")?.let { cfg = cfg.copy(adminMount = if (it.startsWith("/")) it else "/$it") }
    arg(args, "--users-file")?.let { cfg = cfg.copy(usersFile = it) }
    arg(args, "--log-file")?.let { cfg = cfg.copy(logFile = it) }
    // --admin name:pass 引导管理员；--user name:pass 普通用户（均幂等，改密即再跑一次）
    argsValue(args, "--admin").forEach { spec ->
        val pair = spec.split(':', limit = 2)
        if (pair.size == 2) {
            cfg = cfg.copy(adminUser = pair[0], adminPassword = pair[1])
        } else {
            System.err.println("[rikka-sync] bad --admin value: $spec (want name:pass)")
            exitProcess(2)
        }
    }
    argsValue(args, "--user").forEach { spec ->
        val pair = spec.split(':', limit = 2)
        if (pair.size == 2) {
            cfg = cfg.copy(users = cfg.users + (pair[0] to pair[1]))
        } else {
            System.err.println("[rikka-sync] bad --user value: $spec (want name:pass)")
            exitProcess(2)
        }
    }
    return cfg to configFile
}

private fun argsValue(args: Array<String>, name: String): List<String> =
    args.withIndex().filter { it.value == name }.mapNotNull { args.getOrNull(it.index + 1) }

private fun arg(args: Array<String>, name: String): String? {
    val i = args.indexOf(name)
    return if (i >= 0 && i + 1 < args.size) args[i + 1] else null
}
