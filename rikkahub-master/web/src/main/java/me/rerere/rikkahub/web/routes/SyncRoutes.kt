package me.rerere.rikkahub.web.routes

import io.ktor.http.HttpStatusCode
import io.ktor.server.application.call
import io.ktor.server.response.respond
import io.ktor.server.routing.Route
import io.ktor.server.routing.get
import io.ktor.server.routing.post
import kotlinx.serialization.Serializable
import me.rerere.rikkahub.data.sync.live.LiveSyncService

/**
 * 实时同步（WebDAV live/ 对象同步）控制路由。
 * 开关本体在 webDavConfig.liveSyncEnabled（走通用 settings PATCH），这里只管运行期操作。
 */
fun Route.syncRoutes(liveSyncService: LiveSyncService) {
    get("/sync/status") {
        call.respond(liveSyncService.statusFlow.value.toDto())
    }

    post("/sync/run") {
        val result = liveSyncService.syncNow()
        if (result == null) {
            // 未启用/未配置/出错：错误详情看 status
            call.respond(
                HttpStatusCode.NotAcceptable,
                SyncRunErrorResponse(liveSyncService.statusFlow.value.lastError ?: "sync not run"),
            )
        } else {
            call.respond(
                SyncRunResultDto(
                    pushed = result.pushed,
                    pulled = result.pulled,
                    deleted = result.deleted,
                    revision = result.revision,
                )
            )
        }
    }

    post("/sync/test") {
        liveSyncService.testConnection()
            .onSuccess { call.respond(mapOf("ok" to true)) }
            .onFailure { call.respond(HttpStatusCode.BadRequest, SyncTestErrorResponse(it.message ?: "connection failed")) }
    }
}

@Serializable
private data class SyncStatusDto(
    val phase: String,
    val lastSyncAt: Long?,
    val lastError: String?,
    val pushedObjects: Int,
    val pulledObjects: Int,
    val manifestRevision: Long?,
)

@Serializable
private data class SyncRunResultDto(
    val pushed: Int,
    val pulled: Int,
    val deleted: Int,
    val revision: Long,
)

@Serializable
private data class SyncRunErrorResponse(val error: String)

@Serializable
private data class SyncTestErrorResponse(val error: String)

private fun me.rerere.rikkahub.data.sync.live.LiveSyncStatus.toDto() = SyncStatusDto(
    phase = phase.name,
    lastSyncAt = lastSyncAt,
    lastError = lastError,
    pushedObjects = pushedObjects,
    pulledObjects = pulledObjects,
    manifestRevision = manifestRevision,
)
