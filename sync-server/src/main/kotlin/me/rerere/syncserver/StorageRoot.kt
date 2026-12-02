package me.rerere.syncserver

import java.io.IOException
import java.nio.file.AtomicMoveNotSupportedException
import java.nio.file.Files
import java.nio.file.StandardCopyOption
import java.io.File as JFile

/**
 * WebDAV 数据根目录的运行时可变持有者。
 *
 * 设计要点：
 *  - `current` 是 @Volatile，WebDAV 每个请求认证时取一次快照（Principal.root），
 *    切换后新请求立即走新路径；正在传输中的请求仍落在旧路径（管理员维护操作，可接受）。
 *  - [switchTo] 在锁内做"迁移 + 换指针"：先搬数据，全部成功后才切换；
 *    任何一步失败 → 尽力回滚已搬的部分、保持旧根不变、返回错误原因。绝不会出现半新半旧。
 *  - 迁移策略：顶层逐个条目 move（同盘瞬移）；跨盘/跨卷 EXDEV → copy+delete 降级。
 *  - 拒绝新根与旧根互相包含（搬起来会自嵌套递归，语义混乱）。
 */
class StorageRoot(initial: String) {
    @Volatile
    var current: JFile = JFile(initial).absoluteFile.normalize()
        private set

    private val lock = Any()

    /**
     * 切换存储根并把现有数据搬过去。
     * @return null = 成功（含"目标与当前相同"的 no-op）；非 null = 失败原因（此时 current 保持不变）
     */
    fun switchTo(newPathRaw: String): String? = synchronized(lock) {
        val old = current
        val new = runCatching { JFile(newPathRaw).absoluteFile.normalize() }
            .getOrElse { return "invalid path: $newPathRaw" }
        if (new == old) return null

        val oldPath = old.toPath()
        val newPath = new.toPath()
        if (newPath.startsWith(oldPath)) return "new root cannot be inside current root ($oldPath)"
        if (oldPath.startsWith(newPath)) return "new root cannot contain current root ($oldPath)"

        val failure = runCatching {
            Files.createDirectories(newPath.parent ?: newPath)
            if (Files.isDirectory(newPath) && newPath.toFile().listFiles().orEmpty().isNotEmpty()) {
                throw IOException("target directory not empty: $new")
            }
            Files.createDirectories(newPath)

            // 顶层逐个搬；记录搬过的目标，失败时反向搬回
            val moved = mutableListOf<Pair<JFile, JFile>>() // dst -> src
            try {
                for (child in old.listFiles().orEmpty()) {
                    val dst = JFile(new, child.name)
                    moveRecursively(child, dst)
                    moved += dst to child
                }
            } catch (e: IOException) {
                // 回滚：已搬走的按原样搬回去
                moved.forEach { (dst, src) -> runCatching { moveRecursively(dst, src) } }
                throw e
            }
        }.exceptionOrNull()?.let { it.message ?: "failed to migrate $oldPath -> $newPath" }
        if (failure != null) return failure

        current = new
        null
    }

    private fun moveRecursively(from: JFile, to: JFile) {
        try {
            Files.move(from.toPath(), to.toPath(), StandardCopyOption.ATOMIC_MOVE)
        } catch (e: AtomicMoveNotSupportedException) {
            Files.move(from.toPath(), to.toPath())
        } catch (e: IOException) {
            // 跨卷（EXDEV）等场景降级 copy+delete
            runCatching {
                if (from.isDirectory) {
                    from.copyRecursively(to, overwrite = false)
                    from.deleteRecursively()
                } else {
                    from.copyTo(to, overwrite = false)
                    from.delete()
                }
            }.onFailure { throw IOException("move failed: ${from.name} -> ${to.name}: ${it.message}", it) }
        }
    }
}
