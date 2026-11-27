package me.rerere.rikkahub.web.routes

import io.ktor.http.ContentType
import io.ktor.http.HttpHeaders
import io.ktor.server.response.header
import io.ktor.server.response.respondBytes
import io.ktor.server.response.respondText
import io.ktor.server.routing.Route
import io.ktor.server.routing.get
import io.ktor.server.routing.route
import me.rerere.rikkahub.utils.computeAIIconByName
import me.rerere.rikkahub.web.BadRequestException

/**
 * Windows 移植：图标从 Android assets 改为 classpath 资源 `/icons/`
 * （app/src/main/assets/icons 已拷入 web/src/main/resources/icons）。
 */
fun Route.aiIconRoutes() {
    route("/ai-icon") {
        get {
            val name = call.request.queryParameters["name"]?.trim()
                ?: throw BadRequestException("Missing name")
            if (name.isEmpty()) {
                throw BadRequestException("Missing name")
            }

            val iconPath = computeAIIconByName(name)
            if (iconPath != null) {
                val resourcePath = "/icons/$iconPath"
                // 资源整个读进内存再回：避免 respondOutputStream 的流在 use 关闭后还没写完
                val bytes = runCatching {
                    Icons.open(resourcePath)?.use { it.readBytes() }
                }.getOrNull()
                if (bytes != null && bytes.isNotEmpty()) {
                    call.response.header(HttpHeaders.CacheControl, "public, max-age=86400")
                    call.respondBytes(bytes, resolveContentType(iconPath))
                    return@get
                }
            }

            call.response.header(HttpHeaders.CacheControl, "public, max-age=3600")
            call.respondText(
                text = buildFallbackSvg(name),
                contentType = ContentType.Image.SVG,
            )
        }
    }
}

private object Icons {
    fun open(resourcePath: String): java.io.InputStream? =
        Icons::class.java.getResourceAsStream(resourcePath)
}

private fun resolveContentType(path: String): ContentType {
    return when (path.substringAfterLast('.').lowercase()) {
        "svg" -> ContentType.Image.SVG
        "png" -> ContentType.Image.PNG
        "jpg", "jpeg" -> ContentType.Image.JPEG
        "webp" -> ContentType("image", "webp")
        else -> ContentType.Application.OctetStream
    }
}

private fun buildFallbackSvg(name: String): String {
    val text = name.trim().firstOrNull()?.uppercaseChar()?.toString() ?: "A"
    val escapedText = text
        .replace("&", "&amp;")
        .replace("<", "&lt;")
        .replace(">", "&gt;")
        .replace("\"", "&quot;")
        .replace("'", "&apos;")

    return """
        <svg xmlns="http://www.w3.org/2000/svg" width="64" height="64" viewBox="0 0 64 64">
          <rect x="0" y="0" width="64" height="64" rx="32" fill="#E9EAEE"/>
          <text x="32" y="36" font-family="system-ui, sans-serif" font-size="24" font-weight="600" text-anchor="middle" fill="#4E5969">$escapedText</text>
        </svg>
    """.trimIndent()
}
