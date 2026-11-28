package me.rerere.rikkahub.web.routes

import io.ktor.http.HttpStatusCode
import io.ktor.server.application.call
import io.ktor.server.request.receive
import io.ktor.server.response.respond
import io.ktor.server.routing.Route
import io.ktor.server.routing.delete
import io.ktor.server.routing.get
import io.ktor.server.routing.post
import kotlinx.coroutines.flow.first
import kotlinx.serialization.Serializable
import me.rerere.rikkahub.data.ai.MemoryConsolidationScheduler
import me.rerere.rikkahub.data.ai.MemoryConsolidationStatus
import me.rerere.rikkahub.data.datastore.SettingsStore
import me.rerere.rikkahub.data.model.MemoryFile
import me.rerere.rikkahub.data.repository.MemoryRepository
import me.rerere.rikkahub.data.repository.MemoryWriteResult
import me.rerere.rikkahub.data.repository.memoryId
import me.rerere.rikkahub.web.dto.ErrorResponse

/**
 * 助手记忆库（Markdown 文件）管理接口，对齐安卓端 AssistantMemoryPage / MemoryFilePage：
 * 列表直接返回（前端按目录分组展示），写接口走 MemoryFile.contentWith 拼 frontmatter，
 * 整理（auto dream）触发 [MemoryConsolidationScheduler.organize] 后由前端轮询状态。
 */
fun Route.memoryRoutes(
    memoryRepository: MemoryRepository,
    consolidationScheduler: MemoryConsolidationScheduler,
    settingsStore: SettingsStore,
) {
    // assistantId -> memoryId（开全局记忆时所有助手共用一份）
    fun memoryIdOf(assistantId: String?): String? {
        if (assistantId == null) return null
        val assistant = settingsStore.settingsFlow.value.assistants.find { it.id.toString() == assistantId }
            ?: return null
        return assistant.memoryId
    }

    get("/memory/files") {
        val memoryId = memoryIdOf(call.parameters["assistantId"])
            ?: return@get call.respond(HttpStatusCode.NotFound, ErrorResponse("assistant not found", 404))
        val files = memoryRepository.getFiles(memoryId).map { it.toSummary() }
        val status = consolidationScheduler.statusOf(memoryId).first()
        call.respond(MemoryFilesResponse(files = files, consolidation = status.toDto()))
    }

    get("/memory/file") {
        val memoryId = memoryIdOf(call.parameters["assistantId"])
            ?: return@get call.respond(HttpStatusCode.NotFound, ErrorResponse("assistant not found", 404))
        val path = call.parameters["path"]
            ?: return@get call.respond(HttpStatusCode.BadRequest, ErrorResponse("path required", 400))
        val file = memoryRepository.getFile(memoryId, path)
            ?: return@get call.respond(HttpStatusCode.NotFound, ErrorResponse("memory file not found", 404))
        call.respond(file.toDetail())
    }

    post("/memory/file") {
        val request = call.receive<MemoryFileWriteRequest>()
        val memoryId = memoryIdOf(request.assistantId)
            ?: return@post call.respond(HttpStatusCode.NotFound, ErrorResponse("assistant not found", 404))
        val normalized = MemoryFile.normalizePath(request.path)
            ?: return@post call.respond(
                HttpStatusCode.BadRequest,
                ErrorResponse("invalid path: use an absolute path ending in .md", 400),
            )
        val current = memoryRepository.getFile(memoryId, normalized)
        val content = request.body?.let { body ->
            // 与安卓端编辑页一致：由结构化字段拼回 frontmatter + 正文
            (current ?: MemoryFile(path = normalized, content = "", updatedAt = 0))
                .contentWith(
                    title = request.title.orEmpty(),
                    description = request.description.orEmpty(),
                    aliases = request.aliases.orEmpty(),
                    body = body,
                )
        } ?: current?.content
            ?: return@post call.respond(
                HttpStatusCode.BadRequest,
                ErrorResponse("body required", 400),
            )
        when (
            val result = memoryRepository.writeFile(
                assistantId = memoryId,
                path = normalized,
                content = content,
                ifVersion = request.version,
            )
        ) {
            is MemoryWriteResult.Success -> call.respond(result.file!!.toDetail())
            is MemoryWriteResult.Conflict -> call.respond(
                HttpStatusCode.Conflict,
                ErrorResponse("version conflict, reload the file", 409),
            )
            is MemoryWriteResult.Rejected -> call.respond(
                HttpStatusCode.BadRequest,
                ErrorResponse(result.reason, 400),
            )
        }
    }

    delete("/memory/file") {
        val memoryId = memoryIdOf(call.parameters["assistantId"])
            ?: return@delete call.respond(HttpStatusCode.NotFound, ErrorResponse("assistant not found", 404))
        val path = call.parameters["path"]
            ?: return@delete call.respond(HttpStatusCode.BadRequest, ErrorResponse("path required", 400))
        when (val result = memoryRepository.deleteFile(memoryId, path)) {
            is MemoryWriteResult.Success -> call.respond(mapOf("ok" to true))
            // 文件本来就不存在也算删除成功（前端列表可能过期）
            is MemoryWriteResult.Conflict -> call.respond(mapOf("ok" to true))
            is MemoryWriteResult.Rejected -> call.respond(
                HttpStatusCode.BadRequest,
                ErrorResponse(result.reason, 400),
            )
        }
    }

    get("/memory/consolidation") {
        val memoryId = memoryIdOf(call.parameters["assistantId"])
            ?: return@get call.respond(HttpStatusCode.NotFound, ErrorResponse("assistant not found", 404))
        call.respond(consolidationScheduler.statusOf(memoryId).first().toDto())
    }

    post("/memory/organize") {
        val memoryId = memoryIdOf(call.parameters["assistantId"])
            ?: return@post call.respond(HttpStatusCode.NotFound, ErrorResponse("assistant not found", 404))
        // 调度器内部有 running 防抖，重复调用直接返回
        consolidationScheduler.organize(memoryId)
        call.respond(mapOf("ok" to true))
    }
}

@Serializable
data class MemoryFileSummaryDto(
    val path: String,
    val title: String,
    val description: String,
    val directory: String,
    val updatedAt: Long,
)

@Serializable
data class MemoryFileDetailDto(
    val path: String,
    val title: String,
    val description: String,
    val aliases: List<String>,
    val body: String,
    val updatedAt: Long,
    val version: String,
)

@Serializable
data class MemoryFilesResponse(
    val files: List<MemoryFileSummaryDto>,
    val consolidation: MemoryConsolidationStatusDto,
)

@Serializable
data class MemoryConsolidationStatusDto(
    val pendingTurns: Int,
    val running: Boolean,
    val lastRun: MemoryConsolidationRunDto? = null,
)

@Serializable
data class MemoryConsolidationRunDto(
    val finishedAt: Long,
    val fullReview: Boolean,
    val changedPaths: List<String>,
    val deletedPaths: List<String>,
    val durationMillis: Long,
    val error: String? = null,
)

@Serializable
data class MemoryFileWriteRequest(
    val assistantId: String,
    val path: String,
    val title: String? = null,
    val description: String? = null,
    val aliases: List<String>? = null,
    val body: String? = null,
    val version: String? = null,
)

private fun MemoryFile.toSummary() = MemoryFileSummaryDto(
    path = path,
    title = title,
    description = description,
    directory = directory,
    updatedAt = updatedAt,
)

private fun MemoryFile.toDetail() = MemoryFileDetailDto(
    path = path,
    title = title,
    description = description,
    aliases = aliases,
    body = editableBody,
    updatedAt = updatedAt,
    version = version,
)

private fun MemoryConsolidationStatus.toDto() = MemoryConsolidationStatusDto(
    pendingTurns = pendingTurns,
    running = running,
    lastRun = lastRun?.let {
        MemoryConsolidationRunDto(
            finishedAt = it.finishedAt,
            fullReview = it.fullReview,
            changedPaths = it.changedPaths,
            deletedPaths = it.deletedPaths,
            durationMillis = it.duration.inWholeMilliseconds,
            error = it.error,
        )
    },
)
