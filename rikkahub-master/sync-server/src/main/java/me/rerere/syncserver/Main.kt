package me.rerere.syncserver

import io.ktor.http.HttpMethod
import io.ktor.server.application.Application
import io.ktor.server.cio.CIO
import io.ktor.server.engine.embeddedServer
import io.ktor.server.routing.route
import io.ktor.server.routing.routing
import kotlinx.serialization.json.Json
import java.io.File
import kotlin.system.exitProcess

/**
 * RikkaSync Server：给 RikkaHub 实时同步当对端的 WebDAV 服务框架。
 *
 * 用法（开发期）：
 *   gradlew :sync-server:run --args="--port 19080 --root ./webdav-data --user rikka:secret"
 * 然后在 RikkaHub WebDAV 配置里填：
 *   url=http://127.0.0.1:19080/dav  username/password 同上  path 留空
 */
fun main(args: Array<String>) {
    val cfg = parseArgs(args)
    println("[rikka-sync] WebDAV root : ${File(cfg.root).absolutePath}")
    println("[rikka-sync] mount        : http://${cfg.host}:${cfg.port}${cfg.mount}")
    println("[rikka-sync] users        : ${if (cfg.users.isEmpty()) "<NONE - open access!>" else cfg.users.keys.joinToString()}")

    embeddedServer(CIO, port = cfg.port, host = cfg.host) {
        syncServerModule(cfg)
    }.start(wait = true)
}

fun Application.syncServerModule(cfg: SyncServerConfig) {
    val handler = WebDavHandler(cfg)
    routing {
        // Ktor 的 route 只按注册过的 HttpMethod 分发，自定义方法（PROPFIND/MOVE/MKCOL）逐个注册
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

private fun parseArgs(args: Array<String>): SyncServerConfig {
    var cfg = SyncServerConfig()

    // --config file first, then CLI flags override
    val configPath = arg(args, "--config") ?: "sync-server.json"
    val configFile = File(configPath)
    if (configFile.isFile) {
        cfg = Json { ignoreUnknownKeys = true }.decodeFromString(SyncServerConfig.serializer(), configFile.readText())
    } else if (configPath != "sync-server.json") {
        System.err.println("[rikka-sync] config file not found: $configPath")
        exitProcess(2)
    }

    arg(args, "--host")?.let { cfg = cfg.copy(host = it) }
    arg(args, "--port")?.toIntOrNull()?.let { cfg = cfg.copy(port = it) }
    arg(args, "--root")?.let { cfg = cfg.copy(root = it) }
    arg(args, "--mount")?.let { cfg = cfg.copy(mount = if (it.startsWith("/")) it else "/$it") }
    for (i in args.indices) {
        if (args[i] == "--user" && i + 1 < args.size) {
            val pair = args[i + 1].split(':', limit = 2)
            if (pair.size == 2) {
                cfg = cfg.copy(users = cfg.users + (pair[0] to pair[1]))
            } else {
                System.err.println("[rikka-sync] bad --user value: ${args[i + 1]} (want name:pass)")
                exitProcess(2)
            }
        }
    }
    return cfg
}

private fun arg(args: Array<String>, name: String): String? {
    val i = args.indexOf(name)
    return if (i >= 0 && i + 1 < args.size) args[i + 1] else null
}
