package me.rerere.rikkahub.web.routes

import io.ktor.http.ContentDisposition
import io.ktor.http.HttpHeaders
import io.ktor.http.content.PartData
import io.ktor.server.application.call
import io.ktor.server.request.receive
import io.ktor.server.request.receiveMultipart
import io.ktor.server.response.header
import io.ktor.server.response.respond
import io.ktor.server.response.respondFile
import io.ktor.server.routing.Route
import io.ktor.server.routing.get
import io.ktor.server.routing.post
import io.ktor.server.routing.route
import io.ktor.utils.io.readAvailable
import kotlinx.serialization.Serializable
import me.rerere.rikkahub.data.sync.BackupManager
import me.rerere.rikkahub.web.BadRequestException
import java.io.File
import java.io.FileOutputStream
import java.time.LocalDateTime
import java.time.format.DateTimeFormatter

@Serializable
data class BackupExportRequest(
    val includeDatabase: Boolean = true,
    val includeFiles: Boolean = true,
)

private const val MAX_IMPORT_BYTES = 2L * 1024 * 1024 * 1024

fun Route.backupRoutes(backupManager: BackupManager) {
    route("/backup") {
        get("/status") {
            call.respond(mapOf("pendingRestore" to backupManager.hasPendingRestore()))
        }

        post("/export") {
            val request = call.receive<BackupExportRequest>()
            val archive = backupManager.createBackup(
                includeDatabase = request.includeDatabase,
                includeFiles = request.includeFiles,
            )
            val name = "rikkahub-backup-${LocalDateTime.now().format(DateTimeFormatter.ofPattern("yyyyMMdd_HHmmss"))}.zip"
            call.response.header(
                HttpHeaders.ContentDisposition,
                ContentDisposition.Attachment.withParameter(ContentDisposition.Parameters.FileName, name).toString()
            )
            try {
                call.respondFile(archive)
            } finally {
                // zip 是 createBackup 写到 cache 的临时文件，响应发完即删
                runCatching { archive.delete() }
            }
        }

        post("/import") {
            // Ktor 默认二进制 part 限 50MiB，真实备份 zip 可远大于此（formFieldLimit 即边界搜索上限）
            val multipart = call.receiveMultipart(formFieldLimit = MAX_IMPORT_BYTES)
            var includeDatabase = true
            var includeFiles = true
            var uploaded: File? = null
            try {
                while (true) {
                    val part = multipart.readPart() ?: break
                    when (part) {
                        is PartData.FormItem -> when (part.name) {
                            "includeDatabase" -> includeDatabase = part.value.toBoolean()
                            "includeFiles" -> includeFiles = part.value.toBoolean()
                        }
                        is PartData.FileItem -> {
                            if (uploaded != null) throw BadRequestException("Only one backup file is supported")
                            uploaded = saveUploadedArchive(part)
                        }
                        else -> Unit
                    }
                    part.dispose()
                }
                val archive = uploaded ?: throw BadRequestException("No backup file uploaded")
                backupManager.stageRestore(archive, includeDatabase, includeFiles)
                call.respond(mapOf("restartRequired" to true))
            } finally {
                uploaded?.delete()
            }
        }
    }
}

/** 上传的 zip 流式落到临时文件，避免整包进内存 */
private suspend fun saveUploadedArchive(part: PartData.FileItem): File {
    val target = File.createTempFile("rikkahub-import-", ".zip")
    val input = part.provider()
    target.outputStream().use { output ->
        val buffer = ByteArray(DEFAULT_BUFFER_SIZE)
        var total = 0L
        while (true) {
            val read = input.readAvailable(buffer, 0, buffer.size)
            if (read <= 0) break
            total += read
            if (total > MAX_IMPORT_BYTES) {
                target.delete()
                throw BadRequestException("Backup file too large: max ${MAX_IMPORT_BYTES / (1024 * 1024)} MB")
            }
            output.write(buffer, 0, read)
        }
    }
    return target
}
