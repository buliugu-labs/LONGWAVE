package me.rerere.rikkahub.web.routes

import io.ktor.http.HttpStatusCode
import io.ktor.server.application.call
import io.ktor.server.response.respond
import io.ktor.server.routing.Route
import io.ktor.server.routing.get
import io.ktor.server.routing.post
import me.rerere.rikkahub.data.sync.live.LiveSyncService

/**
 * 实时同步（WebDAV live/ 对象同步）控制路由。
 * 开关本体在 webDavConfig.liveSyncEnabled（走通用 settings PATCH），这里只管运行期操作。
 */
fun Route.syncRoutes(liveSyncService: LiveSyncService) {
    get("/sync/status") {
        val status = liveSyncService.statusFlow.value
        call.respond(
            mapOf(
                "phase" to status.phase.name,
                "lastSyncAt" to status.lastSyncAt,
                "lastError" to status.lastError,
                "pushedObjects" to status.pushedObjects,
                "pulledObjects" to status.pulledObjects,
                "manifestRevision" to status.manifestRevision,
            )
        )
    }

    post("/sync/run") {
        val result = liveSyncService.syncNow()
        if (result == null) {
            // 未启用/未配置/出错：错误详情看 status
            call.respond(
                HttpStatusCode.NotAcceptable,
                mapOf("error" to (liveSyncService.statusFlow.value.lastError ?: "sync not run"))
            )
        } else {
            call.respond(
                mapOf(
                    "pushed" to result.pushed,
                    "pulled" to result.pulled,
                    "deleted" to result.deleted,
                    "revision" to result.revision,
                )
            )
        }
    }

    post("/sync/test") {
        liveSyncService.testConnection()
            .onSuccess { call.respond(mapOf("ok" to true)) }
            .onFailure { call.respond(HttpStatusCode.BadRequest, mapOf("error" to (it.message ?: "connection failed"))) }
    }
}
