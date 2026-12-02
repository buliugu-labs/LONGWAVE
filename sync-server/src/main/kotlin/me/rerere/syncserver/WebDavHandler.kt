package me.rerere.syncserver

import io.ktor.http.ContentType
import io.ktor.http.HttpHeaders
import io.ktor.http.HttpStatusCode
import io.ktor.server.application.ApplicationCall
import io.ktor.server.request.header
import io.ktor.server.request.path
import io.ktor.server.request.receiveChannel
import io.ktor.server.response.header
import io.ktor.server.response.respondBytes
import io.ktor.server.response.respondBytesWriter
import io.ktor.server.response.respondText
import io.ktor.utils.io.ByteWriteChannel
import io.ktor.utils.io.jvm.javaio.toInputStream
import io.ktor.utils.io.writeFully
import java.io.File
import java.io.RandomAccessFile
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
 * 相对测试版的产品化增强（协议语义保持 RikkaHub 客户端零改动）：
 *  - per-user 隔离：认证通过后命名空间自动映射到 <root>/<username>/
 *  - GET/HEAD 流式响应（含 Range 单区间），不再整文件入堆
 *  - 强 ETag + If-Match/If-None-Match 条件写（manifest 单写者模型的服务器侧双保险）
 *  - 写操作与鉴权失败进访问日志
 *
 * 不支持：锁、PROPFIND infinity（按 depth 1 处理）。
 */
class WebDavHandler(
    private val cfg: SyncServerConfig,
    private val store: UserStore,
    private val accessLog: SyncAccessLog,
    private val storage: StorageRoot,
) {
    private val mount = cfg.mount.trimEnd('/')

    /** 认证成功后的请求上下文：用户名（匿名为 null）+ 该请求的存储根 */
    private class Principal(val name: String?, val root: File)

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
        val principal = if (method == "OPTIONS") null else authenticate(call)
        if (method != "OPTIONS" && principal == null) return

        val rel = relativePath(call)
        if (rel == null) {
            accessLog.record(LogEntry(System.currentTimeMillis(), principal?.name ?: "-", method, call.request.path(), 403))
            return call.respondError(HttpStatusCode.Forbidden, "Path escapes storage root")
        }

        when (method) {
            "OPTIONS" -> handleOptions(call)
            "GET", "HEAD" -> handleGet(call, principal!!, rel)
            "PUT" -> handlePut(call, principal!!, rel)
            "DELETE" -> handleDelete(call, principal!!, rel, accessLogBytes = false)
            "MKCOL" -> handleMkcol(call, principal!!, rel)
            "PROPFIND" -> handlePropfind(call, principal!!, rel)
            "MOVE" -> handleMove(call, principal!!, rel)
        }
    }

    // ---- auth ----

    private suspend fun authenticate(call: ApplicationCall): Principal? {
        if (store.isEmpty()) {
            // 无用户配置 = 开放模式（仅本机/局域网调试语义，与旧版一致），命名空间不隔离
            return Principal(null, storage.current.apply { mkdirs() })
        }
        val header = call.request.headers[HttpHeaders.Authorization]
        val credential = header
            ?.takeIf { it.startsWith("Basic ", ignoreCase = true) }
            ?.let { runCatching { String(Base64.getDecoder().decode(it.substring(6).trim()), StandardCharsets.UTF_8) }.getOrNull() }
        if (credential != null) {
            val user = credential.substringBefore(':')
            val pass = credential.substringAfter(':', "")
            store.verify(user, pass)?.let { entry ->
                // 用户名已在建号时校验过字符集，可安全做目录名（per-user 隔离）
                val userRoot = File(storage.current, entry.name).apply { mkdirs() }
                return Principal(entry.name, userRoot)
            }
        }
        accessLog.record(LogEntry(System.currentTimeMillis(), credential?.substringBefore(':').orEmpty().ifBlank { "-" }, call.request.local.method.value.uppercase(), call.request.path(), 401))
        call.response.header(HttpHeaders.WWWAuthenticate, "Basic realm=\"rikka-sync\"")
        call.respondError(HttpStatusCode.Unauthorized, "Invalid credentials")
        return null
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

    /** 相对路径 -> 规范绝对路径（限定在该 principal 的存储根内），越界返回 null */
    private fun safeFile(principal: Principal, rel: String): File? {
        val rootCanonical = principal.root.canonicalFile
        val f = if (rel.isEmpty()) rootCanonical else File(rootCanonical, rel).canonicalFile
        return if (f.path == rootCanonical.path || f.path.startsWith(rootCanonical.path + File.separator)) f else null
    }

    private fun href(rel: String): String {
        val encoded = rel.split('/').joinToString("/") {
            URLEncoder.encode(it, StandardCharsets.UTF_8).replace("+", "%20")
        }
        return if (mount.isEmpty()) "/$encoded" else "$mount/$encoded"
    }

    /** 强 ETag：mtime+size，足以覆盖条件写场景（同秒同长度改名覆盖是病态场景） */
    private fun etagOf(file: File): String = "\"${file.length().toString(16)}-${file.lastModified().toString(16)}\""

    private fun etagMatches(header: String?, etag: String): Boolean {
        if (header.isNullOrBlank()) return false
        if (header.trim() == "*") return true
        // 宽容比较：去 W/ 前缀与两侧引号（部分客户端/工具链会吞掉 ETag 的双引号）
        val norm = { s: String -> s.trim().removePrefix("W/").trim('"') }
        return header.split(',').any { norm(it) == norm(etag) }
    }

    // ---- methods ----

    private suspend fun handleOptions(call: ApplicationCall) {
        call.response.header("DAV", "1")
        call.response.header("MS-Author-Via", "DAV")
        call.response.header(HttpHeaders.Allow, "OPTIONS, GET, HEAD, PUT, DELETE, MKCOL, PROPFIND, MOVE")
        call.respondBytes(byteArrayOf(), status = HttpStatusCode.OK)
    }

    private suspend fun handleGet(call: ApplicationCall, principal: Principal, rel: String) {
        val file = safeFile(principal, rel) ?: return call.respondError(HttpStatusCode.Forbidden, "Bad path")
        if (file.isDirectory) {
            // 目录不提供服务端渲染，客户端应使用 PROPFIND
            return call.respondError(HttpStatusCode.MethodNotAllowed, "Collection requires PROPFIND")
        }
        if (!file.isFile) {
            return call.respondError(HttpStatusCode.NotFound, "Not found")
        }

        val lastModified = file.lastModified()
        val etag = etagOf(file)
        call.response.header(HttpHeaders.ETag, etag)
        call.response.header(HttpHeaders.LastModified, RFC1123.format(Instant.ofEpochMilli(lastModified)))
        call.response.header(HttpHeaders.AcceptRanges, "bytes")

        // 条件读：命中回 304
        val ifNoneMatch = call.request.headers[HttpHeaders.IfNoneMatch]
        if (!ifNoneMatch.isNullOrBlank() && etagMatches(ifNoneMatch, etag)) {
            return call.respondBytes(byteArrayOf(), status = HttpStatusCode.NotModified)
        }
        val ifModifiedSince = call.request.headers[HttpHeaders.IfModifiedSince]?.let {
            runCatching { java.time.ZonedDateTime.parse(it, DateTimeFormatter.RFC_1123_DATE_TIME).toInstant().toEpochMilli() }.getOrNull()
        }
        if (ifModifiedSince != null && lastModified / 1000 * 1000 <= ifModifiedSince && (ifNoneMatch.isNullOrBlank())) {
            return call.respondBytes(byteArrayOf(), status = HttpStatusCode.NotModified)
        }

        if (call.request.local.method == io.ktor.http.HttpMethod.Head) {
            call.response.header(HttpHeaders.ContentLength, file.length().toString())
            return call.respondBytes(byteArrayOf(), status = HttpStatusCode.OK)
        }

        // Range（客户端当前不发，产品化预留；单区间）
        val rangeHeader = call.request.headers[HttpHeaders.Range]
        if (!rangeHeader.isNullOrBlank()) {
            val range = parseSingleRange(rangeHeader, file.length())
            if (range == null) {
                call.response.header(HttpHeaders.ContentRange, "bytes */${file.length()}")
                return call.respondError(HttpStatusCode.RequestedRangeNotSatisfiable, "Unsatisfiable range")
            }
            call.response.header(HttpHeaders.ContentRange, "bytes ${range.first}-${range.second}/${file.length()}")
            call.respondBytesWriter(contentType = guessContentType(file), status = HttpStatusCode.PartialContent) {
                RandomAccessFile(file, "r").use { raf ->
                    raf.seek(range.first)
                    writeFullyStreaming(raf, this, range.second - range.first + 1)
                }
            }
            return
        }

        call.respondBytesWriter(contentType = guessContentType(file)) {
            RandomAccessFile(file, "r").use { raf ->
                writeFullyStreaming(raf, this, file.length())
            }
        }
    }

    private suspend fun writeFullyStreaming(raf: RandomAccessFile, writer: io.ktor.utils.io.ByteWriteChannel, length: Long) {
        val buf = ByteArray(64 * 1024)
        var remaining = length
        while (remaining > 0) {
            val n = raf.read(buf, 0, minOf(buf.size.toLong(), remaining).toInt())
            if (n <= 0) break
            writer.writeFully(buf, 0, n)
            remaining -= n
        }
    }

    private fun parseSingleRange(header: String, size: Long): Pair<Long, Long>? {
        if (!header.startsWith("bytes=")) return null
        val spec = header.removePrefix("bytes=").trim()
        if (spec.contains(',')) return null // 多区间不处理，退回整文件语义由调用方决定（当前直接 416 也可，这里取保守整文件？——保持单区间 API，多区间降级整文件更简单）
        val parts = spec.split('-', limit = 2)
        val (from, to) = when {
            parts[0].isBlank() -> { // suffix range: -500
                val len = parts.getOrNull(1)?.toLongOrNull() ?: return null
                val start = (size - len).coerceAtLeast(0)
                start to (size - 1)
            }
            parts.getOrNull(1).isNullOrBlank() -> // open-ended: 500-
                (parts[0].toLongOrNull() ?: return null) to (size - 1)
            else ->
                (parts[0].toLongOrNull() ?: return null) to (parts[1].toLongOrNull() ?: return null)
        }
        if (from < 0 || from >= size) return null // 起点越界才 unsatisfiable
        val end = to.coerceAtMost(size - 1)        // 终点超界按 RFC 7233 钳制
        if (end < from) return null
        return from to end
    }

    private suspend fun handlePut(call: ApplicationCall, principal: Principal, rel: String) {
        if (rel.isEmpty()) return call.respondError(HttpStatusCode.MethodNotAllowed, "Cannot PUT root")
        val file = safeFile(principal, rel) ?: return call.respondError(HttpStatusCode.Forbidden, "Bad path")
        if (file.isDirectory) return call.respondError(HttpStatusCode.MethodNotAllowed, "Target is collection")

        // 条件写（RikkaHub 客户端不发送这两个头，行为与旧版一致；给未来的双保险协议用）
        if (file.isFile) {
            val ifMatch = call.request.headers[HttpHeaders.IfMatch]
            if (!ifMatch.isNullOrBlank() && !etagMatches(ifMatch, etagOf(file))) {
                return call.respondError(HttpStatusCode.PreconditionFailed, "If-Match failed")
            }
            if (call.request.headers[HttpHeaders.IfNoneMatch]?.trim() == "*") {
                return call.respondError(HttpStatusCode.PreconditionFailed, "If-None-Match: * but target exists")
            }
        }

        val existed = file.exists()
        file.parentFile?.mkdirs()
        val tmp = File(file.parentFile, file.name + ".syncsrv-tmp")
        var bytes = 0L
        val body = call.receiveChannel().toInputStream() // suspend 调用必须在协程体内，先取流
        try {
            tmp.outputStream().use { out ->
                val counting = object : java.io.FilterInputStream(body) {
                    override fun read(): Int {
                        val r = super.read()
                        if (r >= 0) bytes++
                        return r
                    }

                    override fun read(b: ByteArray, off: Int, len: Int): Int {
                        val r = super.read(b, off, len)
                        if (r > 0) bytes += r
                        return r
                    }
                }
                counting.copyTo(out)
            }
            if (file.exists() && !file.delete()) {
                throw java.io.IOException("cannot replace target: ${file.name}")
            }
            if (!tmp.renameTo(file)) {
                // 同目录内 rename 理论上不会失败；兜底复制
                tmp.copyTo(file, overwrite = true)
                tmp.delete()
            }
        } catch (e: Exception) {
            tmp.delete()
            return call.respondError(HttpStatusCode.InternalServerError, "PUT failed: ${e.message}")
        }
        accessLog.record(LogEntry(System.currentTimeMillis(), principal.name ?: "-", "PUT", rel, if (existed) 204 else 201, bytes))
        call.respondBytes(byteArrayOf(), status = if (existed) HttpStatusCode.NoContent else HttpStatusCode.Created)
    }

    private suspend fun handleDelete(call: ApplicationCall, principal: Principal, rel: String, accessLogBytes: Boolean) {
        if (rel.isEmpty()) return call.respondError(HttpStatusCode.MethodNotAllowed, "Cannot DELETE root")
        val file = safeFile(principal, rel) ?: return call.respondError(HttpStatusCode.Forbidden, "Bad path")
        if (!file.exists()) return call.respondError(HttpStatusCode.NotFound, "Not found")
        if (file.isDirectory) file.deleteRecursively() else file.delete()
        accessLog.record(LogEntry(System.currentTimeMillis(), principal.name ?: "-", "DELETE", rel, 204))
        call.respondBytes(byteArrayOf(), status = HttpStatusCode.NoContent)
    }

    private suspend fun handleMkcol(call: ApplicationCall, principal: Principal, rel: String) {
        if (rel.isEmpty()) return call.respondError(HttpStatusCode.MethodNotAllowed, "Cannot MKCOL root")
        val file = safeFile(principal, rel) ?: return call.respondError(HttpStatusCode.Forbidden, "Bad path")
        if (file.isDirectory) return call.respondError(HttpStatusCode.MethodNotAllowed, "Collection exists")
        if (file.exists()) return call.respondError(HttpStatusCode.Conflict, "Name conflict")
        val parent = file.parentFile
        if (parent == null || !parent.isDirectory) {
            return call.respondError(HttpStatusCode.Conflict, "Parent collection missing")
        }
        if (!file.mkdirs()) return call.respondError(HttpStatusCode.InternalServerError, "mkdir failed")
        accessLog.record(LogEntry(System.currentTimeMillis(), principal.name ?: "-", "MKCOL", rel, 201))
        call.respondBytes(byteArrayOf(), status = HttpStatusCode.Created)
    }

    private suspend fun handleMove(call: ApplicationCall, principal: Principal, rel: String) {
        if (rel.isEmpty()) return call.respondError(HttpStatusCode.MethodNotAllowed, "Cannot MOVE root")
        val source = safeFile(principal, rel) ?: return call.respondError(HttpStatusCode.Forbidden, "Bad path")
        if (!source.exists()) return call.respondError(HttpStatusCode.NotFound, "Source not found")

        val destinationHeader = call.request.headers[HttpHeaders.Destination]
            ?: return call.respondError(HttpStatusCode.BadRequest, "Missing Destination")
        // Destination 可能是绝对 URL（本客户端就是），也可能是本站点相对路径
        val destPath = runCatching { URI(destinationHeader).path }
            .getOrNull()
            ?: destinationHeader.substringBefore('?')
        val destRel = if (mount.isEmpty()) destPath else destPath.removePrefix(mount)
        if (destRel.split('/').any { it == ".." }) {
            return call.respondError(HttpStatusCode.Forbidden, "Destination escapes root")
        }
        val dest = safeFile(principal, destRel.trimStart('/'))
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
        accessLog.record(LogEntry(System.currentTimeMillis(), principal.name ?: "-", "MOVE", "$rel -> $destRel", 201))
        call.respondBytes(byteArrayOf(), status = HttpStatusCode.Created)
    }

    private suspend fun handlePropfind(call: ApplicationCall, principal: Principal, rel: String) {
        val depth = call.request.headers["Depth"]?.trim() ?: "infinity"
        val file = safeFile(principal, rel) ?: return call.respondError(HttpStatusCode.Forbidden, "Bad path")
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
                    append("<D:getetag>${xmlEscape(etagOf(entryFile))}</D:getetag>")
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
        "db" -> ContentType("application", "vnd.sqlite3")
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
