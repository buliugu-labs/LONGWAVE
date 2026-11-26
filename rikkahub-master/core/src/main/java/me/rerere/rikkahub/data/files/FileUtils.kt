package me.rerere.rikkahub.data.files

import java.io.ByteArrayOutputStream
import java.io.File
import java.io.FileInputStream
import kotlin.uuid.Uuid

/**
 * Windows 移植：Android 版里 contentResolver/SAF（getFileNameFromUri/getFileMimeType）
 * 与 Bitmap 压缩（compressBitmapToPng）整套删除——桌面端文件来源都是本地路径或 HTTP 下载，
 * 图片以原始字节保存。MimeTypeMap 换成内置扩展名映射表。
 */
object FileUtils {
    /**
     * 本地文件 → 标准 `file:///` URL（强制绝对路径）。
     * 部分 JDK 对某些路径产出 `file:/D:/` 单斜杠形式，这里统一补齐，
     * 保证与 Android `Uri.fromFile` 及 localFileUrls() 的 `file://` 前缀判断兼容。
     */
    fun toFileUrl(file: File): String {
        val raw = file.absoluteFile.toURI().toString()
        return if (raw.startsWith("file:/") && !raw.startsWith("file://")) "file://" + raw.substring("file:".length) else raw
    }

    fun buildUuidFileName(displayName: String?, mimeType: String?): String {
        val extFromName = displayName
            ?.substringAfterLast('.', "")
            ?.takeIf { it.isNotBlank() && it != displayName }
            ?.lowercase()
        val extFromMime = mimeType?.let { EXTENSION_BY_MIME[it.lowercase().substringBefore(';')] }
            ?.takeIf { it.isNotBlank() }
        val ext = extFromName ?: extFromMime ?: "bin"
        return "${Uuid.random()}.$ext"
    }

    /**
     * 本地 URL（file:///、`/abs`、盘符路径）→ File；http(s)、data: 等非本地 URL 返回 null。
     * Windows 移植：替代 Android 的 `uri.toUri().toFile()`。
     */
    fun urlToFile(url: String): File? = runCatching {
        when {
            // URI.path 会解码 %20 这类转义，URL.path 不会
            url.startsWith("file:") -> File(java.net.URI(url).path)
            url.startsWith("/") || Regex("^[A-Za-z]:[\\\\/]").matches(url) -> File(url)
            else -> null
        }
    }.getOrNull()

    fun buildRelativePath(folder: String, file: File): String =
        "$folder/${file.name}"

    fun getRelativePathInFilesDir(filesDir: File, file: File): String? {
        val canonicalFile = runCatching { file.canonicalFile }.getOrNull() ?: return null
        val canonicalFilesDir = runCatching { filesDir.canonicalFile }.getOrNull() ?: return null
        val basePath = canonicalFilesDir.path
        val filePath = canonicalFile.path
        if (!filePath.startsWith("$basePath${File.separator}")) {
            return null
        }
        return canonicalFile.relativeTo(canonicalFilesDir).path.replace(File.separatorChar, '/')
    }

    /** 桌面版文件名解析：file:/// 或本地路径都取最后一段目录项 */
    fun fileNameFromUrl(url: String): String? = runCatching {
        java.net.URLDecoder.decode(
            url.substringBefore('?').substringBefore('#').substringAfterLast('/'),
            "UTF-8"
        ).takeIf { it.isNotEmpty() }
    }.getOrNull()

    fun guessMimeType(file: File, fileName: String): String {
        val ext = fileName.substringAfterLast('.', "").lowercase()
        if (ext.isNotEmpty()) {
            return MIME_BY_EXTENSION[ext] ?: "application/octet-stream"
        }
        return sniffMimeType(file)
    }

    private val MIME_BY_EXTENSION = mapOf(
        "png" to "image/png", "jpg" to "image/jpeg", "jpeg" to "image/jpeg",
        "gif" to "image/gif", "webp" to "image/webp", "bmp" to "image/bmp",
        "svg" to "image/svg+xml", "ico" to "image/x-icon",
        "pdf" to "application/pdf",
        "doc" to "application/msword",
        "docx" to "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xls" to "application/vnd.ms-excel",
        "xlsx" to "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "ppt" to "application/vnd.ms-powerpoint",
        "pptx" to "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        "epub" to "application/epub+zip",
        "zip" to "application/zip", "rar" to "application/vnd.rar", "7z" to "application/x-7z-compressed",
        "gz" to "application/gzip", "tar" to "application/x-tar",
        "mp3" to "audio/mpeg", "wav" to "audio/wav", "ogg" to "audio/ogg",
        "m4a" to "audio/mp4", "flac" to "audio/flac",
        "mp4" to "video/mp4", "webm" to "video/webm", "avi" to "video/x-msvideo",
        "mov" to "video/quicktime", "mkv" to "video/x-matroska",
        "txt" to "text/plain", "md" to "text/markdown", "csv" to "text/csv",
        "json" to "application/json", "html" to "text/html", "htm" to "text/html",
        "xml" to "text/xml", "yaml" to "text/yaml", "yml" to "text/yaml",
        "js" to "text/javascript", "ts" to "text/typescript", "py" to "text/x-python",
        "log" to "text/plain",
    )

    private val EXTENSION_BY_MIME = MIME_BY_EXTENSION.entries
        .groupBy { it.value }
        .mapValues { (_, exts) -> exts.first().value }

    private fun sniffMimeType(file: File): String {
        val header = ByteArray(16)
        val read = runCatching {
            FileInputStream(file).use { input ->
                input.read(header)
            }
        }.getOrDefault(-1)

        if (read <= 0) return "application/octet-stream"

        if (header.startsWithBytes(0x89, 0x50, 0x4E, 0x47)) return "image/png"
        if (header.startsWithBytes(0xFF, 0xD8, 0xFF)) return "image/jpeg"
        if (header.startsWithBytes(0x47, 0x49, 0x46, 0x38)) return "image/gif"
        if (header.startsWithBytes(0x25, 0x50, 0x44, 0x46)) return "application/pdf"
        if (header.startsWithBytes(0x50, 0x4B, 0x03, 0x04)) return "application/zip"
        if (header.startsWithBytes(0x50, 0x4B, 0x05, 0x06)) return "application/zip"
        if (header.startsWithBytes(0x50, 0x4B, 0x07, 0x08)) return "application/zip"
        if (header.startsWithBytes(0x52, 0x49, 0x46, 0x46) && header.sliceArray(8..11)
                .contentEquals(byteArrayOf(0x57, 0x45, 0x42, 0x50))
        ) {
            return "image/webp"
        }
        // HEIF/HEIC/AVIF: ISO-BMFF 容器，"ftyp" box 位于字节 4..8，主品牌码位于 8..12
        if (read >= 12 && header.sliceArray(4..7).toString(Charsets.US_ASCII) == "ftyp") {
            when (header.sliceArray(8..11).toString(Charsets.US_ASCII)) {
                "heic", "heix", "heim", "heis",
                "hevc", "hevx", "hevm", "hevs",
                "mif1", "msf1", "heif",
                    -> return "image/heic"

                "avif", "avis" -> return "image/avif"
            }
        }

        val textSample = runCatching {
            val sample = ByteArray(512)
            FileInputStream(file).use { input ->
                val len = input.read(sample)
                if (len <= 0) return@runCatching null
                sample.copyOf(len)
            }
        }.getOrNull()
        if (textSample != null && isLikelyText(textSample)) {
            return "text/plain"
        }

        return "application/octet-stream"
    }

    private fun isLikelyText(bytes: ByteArray): Boolean {
        var printable = 0
        var total = 0
        bytes.forEach { b ->
            val c = b.toInt() and 0xFF
            total += 1
            if (c == 0x09 || c == 0x0A || c == 0x0D) {
                printable += 1
            } else if (c in 0x20..0x7E) {
                printable += 1
            }
        }
        return total > 0 && printable.toDouble() / total >= 0.8
    }

    private fun ByteArray.startsWithBytes(vararg values: Int): Boolean {
        if (this.size < values.size) return false
        for (i in values.indices) {
            if ((this[i].toInt() and 0xFF) != values[i]) return false
        }
        return true
    }
}
