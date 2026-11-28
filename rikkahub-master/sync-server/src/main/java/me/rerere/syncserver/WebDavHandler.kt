package me.rerere.syncserver

import io.ktor.http.ContentType
import io.ktor.http.HttpHeaders
import io.ktor.http.HttpStatusCode
import io.ktor.server.application.ApplicationCall
import io.ktor.server.request.path
import io.ktor.server.request.receiveChannel
import io.ktor.server.response.header
import io.ktor.server.response.respondBytes
import io.ktor.server.response.respondText
import io.ktor.utils.io.jvm.javaio.toInputStream
import java.io.File
import java.net.URI
import java.net.URLEncoder
import java.nio.charset.StandardCharsets
import java.time.Instant
import java.time.ZoneOffset
import java.time.format.DateTimeFormatter
import java.util.Base64

/**
 * 文件系统支撑的 WebDAV 子集处理器（RikkaHub 实时同步所需）：
 * OPTIONS / GET / HEAD / PUT / DELETE / MKCOL / PROPFIND / MOVE + Basic Auth。
 *
 * 不支持：锁、PROPFIND infinity（按 depth 1 处理）。RikkaHub 客户端与主流 WebDAV 客户端
 * （坚果云/Nextcloud 对接逻辑同套）用到的能力都在这八法之内。
 */
class WebDavHandler(
    private val cfg: SyncServerConfig,
) {
    private val root: File = File(cfg.root).apply { mkdirs() }
    private val mount = cfg.mount.trimEnd('/')

    companion object {
        private val RFC1123: DateTimeFormatter =
            DateTimeFormatter.RFC_1123_DATE_TIME.withZone(ZoneOffset.UTC)

        private val SUPPORTED_METHODS = setOf(
            "OPTIONS", "GET", "HEAD", "PUT", "DELETE", "MKCOL", "PROPFIND", "MOVE",
        )
    }

    suspend fun handle(call: ApplicationCall) {
        val method = call.request.local.method.value.uppercase()
        if (method !in SUPPORTED_METHODS) {
            return call.respondError(HttpStatusCode.MethodNotAllowed, "Unsupported method: $method")
        }

        // OPTIONS 允许匿名（能力探测是只读且无信息泄露的）
        if (method != "OPTIONS" && !checkAuth(call)) return

        val rel = relativePath(call)
        if (rel == null) {
            return call.respondError(HttpStatusCode.Forbidden, "Path escapes storage root")
        }

        when (method) {
            "OPTIONS" -> handleOptions(call)
            "GET" -> handleGet(call, rel)
            "HEAD" -> handleGet(call, rel)
            "PUT" -> handlePut(call, rel)
            "DELETE" -> handleDelete(call, rel)
            "MKCOL" -> handleMkcol(call, rel)
            "PROPFIND" -> handlePropfind(call, rel)
            "MOVE" -> handleMove(call, rel)
        }
    }

    // ---- auth ----

    private suspend fun checkAuth(call: ApplicationCall): Boolean {
        if (cfg.users.isEmpty()) return true
        val header = call.request.headers[HttpHeaders.Authorization]
        val credential = header
            ?.takeIf { it.startsWith("Basic ", ignoreCase = true) }
            ?.let { String(Base64.getDecoder().decode(it.substring(6).trim()), StandardCharsets.UTF_8) }
        if (credential != null) {
            val user = credential.substringBefore(':')
            val pass = credential.substringAfter(':', "")
            if (cfg.users[user] == pass) return true
        }
        call.response.header(HttpHeaders.WWWAuthenticate, "Basic realm=\"rikka-sync\"")
        call.respondError(HttpStatusCode.Unauthorized, "Invalid credentials")
        return false
    }

    // ---- path helpers ----

    /** 取挂载点下的相对路径（ktor path() 已 URL 解码）；越界返回 null */
    private fun relativePath(call: ApplicationCall): String? {
        val path = call.request.path()
        if (mount.isNotEmpty() && !path.startsWith(mount)) return null
        val tail = if (mount.isEmpty()) path else path.substring(mount.length)
        val segments = tail.split('/').filter { it.isNotEmpty() && it != "." }
        if (segments.any { it == ".." }) return null
        return segments.joinToString("/")
    }

    /** 相对路径 -> 规范绝对路径，越出 root 返回 null */
    private fun safeFile(rel: String): File? {
        val rootCanonical = root.canonicalFile
        val f = if (rel.isEmpty()) rootCanonical else File(rootCanonical, rel).canonicalFile
        return if (f.path == rootCanonical.path || f.path.startsWith(rootCanonical.path + File.separator)) f else null
    }

    private fun href(rel: String): String {
        val encoded = rel.split('/').joinToString("/") {
            URLEncoder.encode(it, StandardCharsets.UTF_8).replace("+", "%20")
        }
        return if (mount.isEmpty()) "/$encoded" else "$mount/$encoded"
    }

    // ---- methods ----

    private suspend fun handleOptions(call: ApplicationCall) {
        call.response.header("DAV", "1")
        call.response.header("MS-Author-Via", "DAV")
        call.response.header(HttpHeaders.Allow, "OPTIONS, GET, HEAD, PUT, DELETE, MKCOL, PROPFIND, MOVE")
        call.respondBytes(byteArrayOf(), status = HttpStatusCode.OK)
    }

    private suspend fun handleGet(call: ApplicationCall, rel: String) {
        val file = safeFile(rel) ?: return call.respondError(HttpStatusCode.Forbidden, "Bad path")
        if (file.isDirectory) {
            // 目录不提供服务端渲染，客户端应使用 PROPFIND
            return call.respondError(HttpStatusCode.MethodNotAllowed, "Collection requires PROPFIND")
        }
        if (!file.isFile) {
            return call.respondError(HttpStatusCode.NotFound, "Not found")
        }
        call.response.header(HttpHeaders.LastModified, RFC1123.format(Instant.ofEpochMilli(file.lastModified())))
        // Ktor 对 HEAD 自动剥离 body，这里统一按整个文件响应
        call.respondBytes(file.readBytes(), guessContentType(file))
    }

    private suspend fun handlePut(call: ApplicationCall, rel: String) {
        if (rel.isEmpty()) return call.respondError(HttpStatusCode.MethodNotAllowed, "Cannot PUT root")
        val file = safeFile(rel) ?: return call.respondError(HttpStatusCode.Forbidden, "Bad path")
        if (file.isDirectory) return call.respondError(HttpStatusCode.MethodNotAllowed, "Target is collection")
        val existed = file.exists()
        file.parentFile?.mkdirs()
        file.outputStream().use { out ->
            call.receiveChannel().toInputStream().use { it.copyTo(out) }
        }
        call.respondBytes(byteArrayOf(), status = if (existed) HttpStatusCode.NoContent else HttpStatusCode.Created)
    }

    private suspend fun handleDelete(call: ApplicationCall, rel: String) {
        if (rel.isEmpty()) return call.respondError(HttpStatusCode.MethodNotAllowed, "Cannot DELETE root")
        val file = safeFile(rel) ?: return call.respondError(HttpStatusCode.Forbidden, "Bad path")
        if (!file.exists()) return call.respondError(HttpStatusCode.NotFound, "Not found")
        if (file.isDirectory) file.deleteRecursively() else file.delete()
        call.respondBytes(byteArrayOf(), status = HttpStatusCode.NoContent)
    }

    private suspend fun handleMkcol(call: ApplicationCall, rel: String) {
        if (rel.isEmpty()) return call.respondError(HttpStatusCode.MethodNotAllowed, "Cannot MKCOL root")
        val file = safeFile(rel) ?: return call.respondError(HttpStatusCode.Forbidden, "Bad path")
        if (file.isDirectory) return call.respondError(HttpStatusCode.MethodNotAllowed, "Collection exists")
        if (file.exists()) return call.respondError(HttpStatusCode.Conflict, "Name conflict")
        val parent = file.parentFile
        if (parent == null || !parent.isDirectory) {
            return call.respondError(HttpStatusCode.Conflict, "Parent collection missing")
        }
        if (!file.mkdirs()) return call.respondError(HttpStatusCode.InternalServerError, "mkdir failed")
        call.respondBytes(byteArrayOf(), status = HttpStatusCode.Created)
    }

    private suspend fun handleMove(call: ApplicationCall, rel: String) {
        if (rel.isEmpty()) return call.respondError(HttpStatusCode.MethodNotAllowed, "Cannot MOVE root")
        val source = safeFile(rel) ?: return call.respondError(HttpStatusCode.Forbidden, "Bad path")
        if (!source.exists()) return call.respondError(HttpStatusCode.NotFound, "Source not found")

        val destinationHeader = call.request.headers[HttpHeaders.Destination]
            ?: return call.respondError(HttpStatusCode.BadRequest, "Missing Destination")
        // Destination 可能是绝对 URL（本客户端就是），也可能是本站点相对路径
        val destPath = runCatching { URI(destinationHeader).path }
            .getOrNull()
            ?: destinationHeader.substringBefore('?')
        val destRel = if (mount.isEmpty()) destPath else destPath.removePrefix(mount)
        val dest = safeFile(destRel.trimStart('/'))
            ?: return call.respondError(HttpStatusCode.Forbidden, "Destination escapes root")
        if (dest.path == source.canonicalFile.path) {
            return call.respondBytes(byteArrayOf(), status = HttpStatusCode.NoContent)
        }

        if (dest.exists()) {
            val overwrite = call.request.headers["Overwrite"]?.equals("F", ignoreCase = true) == true
            if (overwrite) return call.respondError(HttpStatusCode.MethodNotAllowed, "Destination exists")
            if (dest.isDirectory) dest.deleteRecursively() else dest.delete()
        }
        dest.parentFile?.mkdirs()
        if (!source.renameTo(dest)) {
            // 跨卷等情况：复制后删除
            if (source.isDirectory) {
                source.copyRecursively(dest, overwrite = true)
                source.deleteRecursively()
            } else {
                source.copyTo(dest, overwrite = true)
                source.delete()
            }
        }
        call.respondBytes(byteArrayOf(), status = HttpStatusCode.Created)
    }

    private suspend fun handlePropfind(call: ApplicationCall, rel: String) {
        val depth = call.request.headers["Depth"]?.trim() ?: "infinity"
        val file = safeFile(rel) ?: return call.respondError(HttpStatusCode.Forbidden, "Bad path")
        if (!file.exists()) return call.respondError(HttpStatusCode.NotFound, "Not found")

        val entries = mutableListOf<Pair<String, File>>()
        entries += rel to file
        if (depth != "0" && file.isDirectory) {
            file.listFiles()?.sortedBy { it.name }?.forEach { child ->
                entries += (if (rel.isEmpty()) child.name else "$rel/${child.name}") to child
            }
        }

        val xml = buildString {
            append("<?xml version=\"1.0\" encoding=\"utf-8\"?>")
            append("<D:multistatus xmlns:D=\"DAV:\">")
            for ((entryRel, entryFile) in entries) {
                append("<D:response>")
                val hrefBase = href(entryRel)
                append("<D:href>")
                append(xmlEscape(if (entryFile.isDirectory && !hrefBase.endsWith("/")) "$hrefBase/" else hrefBase))
                append("</D:href>")
                append("<D:propstat><D:prop>")
                val display = entryFile.name.ifEmpty { entryRel.ifEmpty { "root" } }
                append("<D:displayname>${xmlEscape(display)}</D:displayname>")
                if (entryFile.isDirectory) {
                    append("<D:resourcetype><D:collection/></D:resourcetype>")
                } else {
                    append("<D:resourcetype/>")
                    append("<D:getcontentlength>${entryFile.length()}</D:getcontentlength>")
                    append("<D:getcontenttype>${xmlEscape(guessContentType(entryFile).toString())}</D:getcontenttype>")
                }
                append("<D:getlastmodified>${RFC1123.format(Instant.ofEpochMilli(entryFile.lastModified()))}</D:getlastmodified>")
                append("</D:prop><D:status>HTTP/1.1 200 OK</D:status></D:propstat>")
                append("</D:response>")
            }
            append("</D:multistatus>")
        }
        call.respondText(xml, ContentType.parse("application/xml; charset=utf-8"), HttpStatusCode.MultiStatus)
    }

    // ---- misc ----

    private fun guessContentType(file: File): ContentType = when (file.extension.lowercase()) {
        "json" -> ContentType.Application.Json
        "xml" -> ContentType.Application.Xml
        "txt", "md" -> ContentType.Text.Plain
        "png" -> ContentType.Image.PNG
        "jpg", "jpeg" -> ContentType.Image.JPEG
        "gif" -> ContentType.Image.GIF
        "webp" -> ContentType("image", "webp")
        "zip" -> ContentType("application", "zip")
        "pdf" -> ContentType("application", "pdf")
        else -> ContentType.Application.OctetStream
    }

    private fun xmlEscape(s: String): String = s
        .replace("&", "&amp;")
        .replace("<", "&lt;")
        .replace(">", "&gt;")
        .replace("\"", "&quot;")

    private suspend fun ApplicationCall.respondError(status: HttpStatusCode, message: String) {
        val body = "<?xml version=\"1.0\"?><error>${this@WebDavHandler.xmlEscape(message)}</error>"
        respondText(body, ContentType.parse("application/xml"), status)
    }
}
