package me.rerere.ai.util

import com.drew.imaging.ImageMetadataReader
import com.drew.metadata.exif.ExifIFD0Directory
import me.rerere.ai.ui.UIMessagePart
import java.awt.Color
import java.awt.Graphics2D
import java.awt.RenderingHints
import java.awt.image.BufferedImage
import java.io.ByteArrayOutputStream
import java.io.File
import java.net.URI
import java.util.Base64
import javax.imageio.ImageIO
import javax.imageio.IIOImage
import javax.imageio.ImageWriteParam
import kotlin.math.max
import kotlin.math.min
import kotlin.math.sqrt

private val supportedTypes = setOf(
    "image/jpeg",
    "image/png",
    "image/gif",
    "image/webp",
)

data class EncodedImage(
    val base64: String,
    val mimeType: String
)

internal enum class ExifTransformType {
    NONE,
    FLIP_HORIZONTAL,
    ROTATE_180,
    FLIP_VERTICAL,
    TRANSPOSE,
    ROTATE_90,
    TRANSVERSE,
    ROTATE_270,
}

// EXIF Orientation 标准值（与 Android ExifInterface 常量一致）
private const val EXIF_ORIENTATION_NORMAL = 1
private const val EXIF_ORIENTATION_FLIP_HORIZONTAL = 2
private const val EXIF_ORIENTATION_ROTATE_180 = 3
private const val EXIF_ORIENTATION_FLIP_VERTICAL = 4
private const val EXIF_ORIENTATION_TRANSPOSE = 5
private const val EXIF_ORIENTATION_ROTATE_90 = 6
private const val EXIF_ORIENTATION_TRANSVERSE = 7
private const val EXIF_ORIENTATION_ROTATE_270 = 8

internal fun mapExifOrientationToTransform(orientation: Int): ExifTransformType = when (orientation) {
    EXIF_ORIENTATION_FLIP_HORIZONTAL -> ExifTransformType.FLIP_HORIZONTAL
    EXIF_ORIENTATION_ROTATE_180 -> ExifTransformType.ROTATE_180
    EXIF_ORIENTATION_FLIP_VERTICAL -> ExifTransformType.FLIP_VERTICAL
    EXIF_ORIENTATION_TRANSPOSE -> ExifTransformType.TRANSPOSE
    EXIF_ORIENTATION_ROTATE_90 -> ExifTransformType.ROTATE_90
    EXIF_ORIENTATION_TRANSVERSE -> ExifTransformType.TRANSVERSE
    EXIF_ORIENTATION_ROTATE_270 -> ExifTransformType.ROTATE_270
    EXIF_ORIENTATION_NORMAL -> ExifTransformType.NONE

    else -> ExifTransformType.NONE
}

/** 从 file:// URL 中取出本地文件路径（Windows 移植：替代 androidx.core.net.toUri） */
private fun fileUrlToPath(url: String): String? = runCatching { URI(url).path }.getOrNull()

fun UIMessagePart.Image.encodeBase64(withPrefix: Boolean = true): Result<EncodedImage> = runCatching {
    when {
        this.url.startsWith("file://") -> {
            val filePath =
                fileUrlToPath(this.url) ?: throw IllegalArgumentException("Invalid file URI: ${this.url}")
            val file = File(filePath)
            if (!file.exists()) {
                throw IllegalArgumentException("File does not exist: ${this.url}")
            }
            val mimeType = file.guessMimeType().getOrThrow()
            // 统一进行压缩处理
            val (encoded, outputMimeType) = file.compressAndEncode(mimeType)
            EncodedImage(
                base64 = if (withPrefix) "data:$outputMimeType;base64,$encoded" else encoded,
                mimeType = outputMimeType
            )
        }

        this.url.startsWith("data:") -> {
            // 从 data URL 提取 mime type
            val mimeType = url.substringAfter("data:").substringBefore(";")
            EncodedImage(base64 = url, mimeType = mimeType)
        }
        this.url.startsWith("http") -> {
            // HTTP URL 无法确定 mime type，默认使用 image/png
            EncodedImage(base64 = url, mimeType = "image/png")
        }
        else -> throw IllegalArgumentException("Unsupported URL format: $url")
    }
}

fun UIMessagePart.Video.encodeBase64(withPrefix: Boolean = true): Result<String> = runCatching {
    when {
        this.url.startsWith("file://") -> {
            val filePath =
                fileUrlToPath(this.url) ?: throw IllegalArgumentException("Invalid file URI: ${this.url}")
            val file = File(filePath)
            if (!file.exists()) {
                throw IllegalArgumentException("File does not exist: ${this.url}")
            }
            val encoded = file.encodeToBase64Streaming()
            if (withPrefix) "data:video/mp4;base64,$encoded" else encoded
        }

        else -> throw IllegalArgumentException("Unsupported URL format: $url")
    }
}

fun UIMessagePart.Audio.encodeBase64(withPrefix: Boolean = true): Result<String> = runCatching {
    when {
        this.url.startsWith("file://") -> {
            val filePath =
                fileUrlToPath(this.url) ?: throw IllegalArgumentException("Invalid file URI: ${this.url}")
            val file = File(filePath)
            if (!file.exists()) {
                throw IllegalArgumentException("File does not exist: ${this.url}")
            }
            val encoded = file.encodeToBase64Streaming()
            if (withPrefix) "data:audio/mp3;base64,$encoded" else encoded
        }

        else -> throw IllegalArgumentException("Unsupported URL format: $url")
    }
}

// 主流提供商收到图片后也会缩到 1~2K，再大只会放大请求体：多张原图一起发时 JSON 可达上百 MB 而 OOM (#2365)。
// 只按总像素限制而不限长边，长截图保持原宽度，文字仍然清晰
private const val MAX_IMAGE_PIXELS = 4_000_000L
private const val MAX_IMAGE_DIMENSION = 10_000

private fun File.compressAndEncode(
    mimeType: String,
    maxDimension: Int = MAX_IMAGE_DIMENSION,
    maxPixels: Long = MAX_IMAGE_PIXELS,
    quality: Int = 85
): Pair<String, String> {
    // GIF 保持原样（可能是动图）
    if (mimeType == "image/gif") {
        return Pair(encodeToBase64Streaming(), mimeType)
    }

    // 历史图片每轮请求都会重新编码，命中缓存时跳过解码和 JPEG 重编码
    val cacheKey = "$absolutePath|${lastModified()}|${length()}|$maxDimension|$maxPixels|$quality"
    // 缓存文件可能在命中后、读取前被系统清理，读取失败按未命中处理，继续从原图编码
    ImageEncodeCache.get(cacheKey)
        ?.let { cached -> runCatching { cached.encodeToBase64Streaming() }.getOrNull() }
        ?.let { encoded -> return Pair(encoded, "image/jpeg") }

    val jpegBytes = compressToJpeg(maxDimension = maxDimension, maxPixels = maxPixels, quality = quality)
    ImageEncodeCache.put(cacheKey, jpegBytes)
    return Pair(Base64.getEncoder().encodeToString(jpegBytes), "image/jpeg")
}

private fun File.compressToJpeg(maxDimension: Int, maxPixels: Long, quality: Int): ByteArray {
    val (width, height) = readImageSize() ?: throw IllegalArgumentException("Failed to decode image: $absolutePath")

    val target = calculateImageTargetSize(
        width = width,
        height = height,
        maxDimension = maxDimension,
        maxPixels = maxPixels
    )

    val decoded = ImageIO.read(this)
        ?: throw IllegalArgumentException("Failed to decode image: $absolutePath")

    val scaled = scaleTo(decoded, target.width, target.height)
    val normalized = normalizeByExif(scaled)

    return try {
        val outputStream = ByteArrayOutputStream()
        // 强制使用 JPEG 格式，因为很多提供商不支持 webp
        check(writeJpeg(normalized, quality, outputStream)) {
            "Failed to compress image: $absolutePath"
        }
        outputStream.toByteArray()
    } finally {
        if (normalized !== scaled) normalized.flush()
        if (scaled !== decoded) scaled.flush()
    }
}

/** 只读头部取宽高，避免为拿尺寸整图解码 */
private fun File.readImageSize(): Pair<Int, Int>? = runCatching {
    ImageIO.createImageInputStream(this).use { stream ->
        val readers = ImageIO.getImageReaders(stream)
        if (!readers.hasNext()) return@runCatching null
        val reader = readers.next()
        try {
            reader.setInput(stream)
            reader.getWidth(0) to reader.getHeight(0)
        } finally {
            reader.dispose()
        }
    }
}.getOrNull()

private fun scaleTo(image: BufferedImage, width: Int, height: Int): BufferedImage {
    if (image.width == width && image.height == height) return image

    var current = image
    // 逐步减半缩放，双线性下更接近高质量缩小
    while (current.width / 2 >= width && current.height / 2 >= height) {
        current = drawScaled(current, max(current.width / 2, width), max(current.height / 2, height))
    }
    if (current.width == width && current.height == height) return current
    return drawScaled(current, width, height)
}

private fun drawScaled(src: BufferedImage, width: Int, height: Int): BufferedImage {
    val target = BufferedImage(width, height, BufferedImage.TYPE_INT_RGB)
    val g: Graphics2D = target.createGraphics()
    try {
        g.setRenderingHint(RenderingHints.KEY_INTERPOLATION, RenderingHints.VALUE_INTERPOLATION_BILINEAR)
        g.setRenderingHint(RenderingHints.KEY_RENDERING, RenderingHints.VALUE_RENDER_QUALITY)
        g.color = Color.WHITE
        g.fillRect(0, 0, width, height)
        g.drawImage(src, 0, 0, width, height, null)
    } finally {
        g.dispose()
    }
    return target
}

private fun File.normalizeByExif(image: BufferedImage): BufferedImage {
    val orientation = runCatching {
        ImageMetadataReader.readMetadata(this)
            .getFirstDirectoryOfType(ExifIFD0Directory::class.java)
            ?.getInt(ExifIFD0Directory.TAG_ORIENTATION)
    }.getOrNull() ?: EXIF_ORIENTATION_NORMAL
    val transform = mapExifOrientationToTransform(orientation)
    return applyExifTransform(image, transform)
}

private fun applyExifTransform(image: BufferedImage, transform: ExifTransformType): BufferedImage {
    if (transform == ExifTransformType.NONE) return image

    val w = image.width
    val h = image.height
    val swap = transform == ExifTransformType.TRANSPOSE || transform == ExifTransformType.TRANSVERSE ||
        transform == ExifTransformType.ROTATE_90 || transform == ExifTransformType.ROTATE_270
    val target = BufferedImage(
        if (swap) h else w,
        if (swap) w else h,
        BufferedImage.TYPE_INT_RGB,
    )
    val g: Graphics2D = target.createGraphics()
    try {
        // 通过 AffineTransform 的矩阵分量表达 8 种 EXIF 变换
        val at = java.awt.geom.AffineTransform()
        when (transform) {
            ExifTransformType.NONE -> Unit
            ExifTransformType.FLIP_HORIZONTAL -> {
                at.scale(-1.0, 1.0)
                at.translate(-w.toDouble(), 0.0)
            }
            ExifTransformType.ROTATE_180 -> {
                at.rotate(Math.PI)
                at.translate(-w.toDouble(), -h.toDouble())
            }
            ExifTransformType.FLIP_VERTICAL -> {
                at.scale(1.0, -1.0)
                at.translate(0.0, -h.toDouble())
            }
            ExifTransformType.TRANSPOSE -> {
                at.rotate(Math.PI / 2)
                at.scale(1.0, -1.0)
            }
            ExifTransformType.ROTATE_90 -> {
                at.rotate(Math.PI / 2)
                at.translate(0.0, -w.toDouble())
            }
            ExifTransformType.TRANSVERSE -> {
                at.rotate(-Math.PI / 2)
                at.scale(-1.0, 1.0)
                at.translate(-h.toDouble(), 0.0)
            }
            ExifTransformType.ROTATE_270 -> {
                at.rotate(-Math.PI / 2)
                at.translate(-h.toDouble(), 0.0)
            }
        }
        g.setRenderingHint(RenderingHints.KEY_INTERPOLATION, RenderingHints.VALUE_INTERPOLATION_BILINEAR)
        g.color = Color.WHITE
        g.fillRect(0, 0, target.width, target.height)
        g.drawImage(image, at, null)
    } finally {
        g.dispose()
    }
    return target
}

private fun writeJpeg(image: BufferedImage, quality: Int, out: ByteArrayOutputStream): Boolean {
    val iter = ImageIO.getImageWritersByFormatName("jpeg")
    if (!iter.hasNext()) return false
    val writer = iter.next()
    try {
        ImageIO.createImageOutputStream(out).use { ios ->
            writer.output = ios
            // JPEGImageWriteParam 构造时已是 MODE_EXPLICIT，无需再 setMode
            val param: ImageWriteParam = writer.defaultWriteParam
            param.compressionQuality = (quality / 100f).coerceIn(0f, 1f)
            writer.write(null, IIOImage(image, null, null), param)
        }
    } finally {
        writer.dispose()
    }
    return out.size() > 0
}

private fun File.encodeToBase64Streaming(): String {
    val byteArrayOutputStream = ByteArrayOutputStream()
    Base64.getEncoder().wrap(byteArrayOutputStream).use { base64Stream ->
        inputStream().use { input ->
            input.copyTo(base64Stream, bufferSize = 8 * 1024)
        }
    }
    return byteArrayOutputStream.toString(Charsets.ISO_8859_1.name())
}

internal data class ImageSize(val width: Int, val height: Int)

/** 等比缩放到长边不超过 [maxDimension]、总像素不超过 [maxPixels]，已在限制内时保持原尺寸 */
internal fun calculateImageTargetSize(
    width: Int,
    height: Int,
    maxDimension: Int,
    maxPixels: Long
): ImageSize {
    if (width <= 0 || height <= 0) return ImageSize(width, height)

    val pixelScale = sqrt(maxPixels.toDouble() / (width.toLong() * height))
    val dimensionScale = maxDimension.toDouble() / max(width, height)
    val scale = minOf(1.0, pixelScale, dimensionScale)
    if (scale >= 1.0) return ImageSize(width, height)

    return ImageSize(
        width = (width * scale).toInt().coerceAtLeast(1),
        height = (height * scale).toInt().coerceAtLeast(1)
    )
}

/** 不让采样后的尺寸小于目标尺寸的最大 2 的幂次采样率 */
internal fun calculateImageInSampleSize(
    width: Int,
    height: Int,
    targetWidth: Int,
    targetHeight: Int
): Int {
    if (width <= 0 || height <= 0) return 1

    var inSampleSize = 1
    while (width / (inSampleSize * 2) >= targetWidth && height / (inSampleSize * 2) >= targetHeight) {
        inSampleSize *= 2
    }
    return inSampleSize
}

private fun File.guessMimeType(): Result<String> = runCatching {
    inputStream().use { input ->
        val bytes = ByteArray(16)
        val read = input.read(bytes)
        if (read < 12) error("File too short to determine MIME type")

        // 判断 HEIF/HEIC/AVIF 格式：ISO-BMFF 容器，"ftyp" box 位于字节 4..8，主品牌码位于 8..12
        // 新手机的 HDR HEIF 照片常用 heix/hevc/mif1/msf1 等品牌码，而非仅 heic，需全部识别
        if (bytes.copyOfRange(4, 8).toString(Charsets.US_ASCII) == "ftyp") {
            when (bytes.copyOfRange(8, 12).toString(Charsets.US_ASCII)) {
                "heic", "heix", "heim", "heis",
                "hevc", "hevx", "hevm", "hevs",
                "mif1", "msf1", "heif",
                -> return@runCatching "image/heic"

                "avif", "avis" -> return@runCatching "image/avif"
            }
        }

        // 判断 JPEG 格式：开头为 0xFF 0xD8
        if (bytes[0] == 0xFF.toByte() && bytes[1] == 0xD8.toByte()) {
            return@runCatching "image/jpeg"
        }

        // 判断 PNG 格式：开头为 89 50 4E 47 0D 0A 1A 0A
        if (bytes.copyOfRange(0, 8).contentEquals(
                byteArrayOf(0x89.toByte(), 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A)
            )
        ) {
            return@runCatching "image/png"
        }

        // 判断WebP格式：开头为 "RIFF" + 4字节长度 + "WEBP"
        if (bytes.copyOfRange(0, 4).toString(Charsets.US_ASCII) == "RIFF" && bytes.copyOfRange(8, 12)
                .toString(Charsets.US_ASCII) == "WEBP"
        ) {
            return@runCatching "image/webp"
        }

        // 判断 GIF 格式：开头为 "GIF89a" 或 "GIF87a"
        val header = bytes.copyOfRange(0, 6).toString(Charsets.US_ASCII)
        if (header == "GIF89a" || header == "GIF87a") {
            return@runCatching "image/gif"
        }

        error(
            "Failed to guess MIME type: $header, ${
                bytes.joinToString(",") {
                    it.toUByte().toString()
                }
            }"
        )
    }
}
