package me.rerere.syncserver

import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import java.io.File
import java.io.FileWriter
import java.io.PrintWriter
import java.util.ArrayDeque
import java.util.concurrent.locks.ReentrantLock
import kotlin.concurrent.withLock

/**
 * 同步访问日志：内存环形缓冲（WebUI 实时查）+ 可选 JSONL 落盘（重启不丢、可审计）。
 * 只记录会改动数据面的请求（PUT/DELETE/MOVE/MKCOL）+ 鉴权失败，读请求不进日志防爆量。
 */
@Serializable
data class LogEntry(
    val ts: Long,
    val user: String,
    val method: String,
    val path: String,
    val status: Int,
    val bytes: Long = 0,
)

class SyncAccessLog(logFilePath: String, private val memoryCapacity: Int = 500) {
    private val lock = ReentrantLock()
    private val ring = ArrayDeque<LogEntry>()
    private val logFile: File? = logFilePath.ifBlank { null }?.let { File(it).apply { parentFile?.mkdirs() } }
    private var writer: PrintWriter? = null
    private var linesSinceRotate = 0

    init {
        // 重启后把落盘日志的尾部装回内存，WebUI 立刻有上下文
        logFile?.takeIf { it.isFile }?.let { f ->
            lock.withLock {
                f.readLines(Charsets.UTF_8).takeLast(memoryCapacity).forEach { line ->
                    runCatching { json.decodeFromString<LogEntry>(line) }.getOrNull()?.let { ring.addLast(it) }
                }
            }
        }
    }

    private val json = Json { ignoreUnknownKeys = true }

    fun record(entry: LogEntry) {
        lock.withLock {
            ring.addLast(entry)
            while (ring.size > memoryCapacity) ring.removeFirst()
            logFile?.let { f ->
                try {
                    if (writer == null || linesSinceRotate > MAX_LINES_PER_FILE || f.length() > MAX_BYTES) {
                        writer?.close()
                        if (linesSinceRotate > MAX_LINES_PER_FILE && f.isFile) {
                            // 简单轮换：当前文件改名 .1，新起一个
                            f.renameTo(File(f.parentFile, f.name + ".1"))
                        }
                        writer = PrintWriter(FileWriter(f, true))
                        linesSinceRotate = 0
                    }
                    writer?.println(json.encodeToString(LogEntry.serializer(), entry))
                    linesSinceRotate++
                } catch (_: Exception) {
                    // 日志失败绝不影响同步主流程
                }
            }
        }
    }

    fun recent(limit: Int): List<LogEntry> = lock.withLock {
        ring.toList().asReversed().take(limit.coerceIn(1, memoryCapacity))
    }

    companion object {
        private const val MAX_LINES_PER_FILE = 50_000
        private const val MAX_BYTES = 8L * 1024 * 1024
    }
}
