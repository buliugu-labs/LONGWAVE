package me.rerere.rikkahub.data.sync.live

import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import me.rerere.rikkahub.utils.Log
import java.io.File
import java.security.MessageDigest
import java.util.concurrent.atomic.AtomicLong

private const val TAG = "LiveSyncEngine"

/**
 * 双向增量同步引擎：每轮以「拉 manifest → 本地 diff → 先拉后推 → 原子写 manifest」为一个事务单元。
 * 三方合并（本地/远端/基线）按对象粒度 last-writer-wins，输家文本对象复制到 conflicts/ 再覆盖。
 *
 * 引擎不感知对象语义（全在 SyncObjectSource），WebDAV/S3/本地盘都可换 SyncStorage 对接。
 */
class LiveSyncEngine(
    private val storage: SyncStorage,
    private val source: SyncObjectSource,
    private val stateFile: File,
    private val deviceId: String,
) {
    private val mutex = Mutex()

    /** path -> 上轮 enumerate 的 marker（廉价变化检测） */
    private val markers = HashMap<String, String>()

    /** path -> 上轮算出的本地内容 hash（与 marker 一起失效） */
    private val localHashes = HashMap<String, String>()

    /** 上次同步点的远端元数据，磁盘持久化，重启后仍能感知"本地删除" */
    private var baseline: MutableMap<String, SyncObjectMeta> = loadBaseline()

    private var lastManifestRevision: Long? = null

    private var firstSyncDone = false

    /**
     * 执行一轮完整同步。返回本轮统计；未配置/探测失败时抛异常由调用方落 Error 状态。
     */
    suspend fun syncOnce(): SyncCycleResult = mutex.withLock {
        storage.ensureRoot()

        val manifestBytes = storage.get(SyncProtocol.MANIFEST_FILE)
        var manifestValid = manifestBytes != null
        val manifest = manifestBytes?.let { raw ->
            runCatching { SyncProtocol.json.decodeFromString<SyncManifest>(raw.decodeToString()) }
                .getOrElse {
                    Log.w(TAG, "manifest parse failed, treating as empty: ${it.message}")
                    manifestValid = false
                    SyncManifest()
                }
        } ?: SyncManifest(writer = deviceId)
        lastManifestRevision = manifest.revision

        // ---- 本地快照：只对有变化的 marker 重新序列化 ----
        val enumerate = source.enumerateLocal()
        val currentHashes = HashMap<String, String>()
        val deletedPaths = ArrayList<String>()
        for ((path, marker) in enumerate) {
            if (markers[path] == marker) {
                localHashes[path]?.let { currentHashes[path] = it }
                continue
            }
            val bytes = source.readLocal(path)
            if (bytes == null) {
                // 枚举后又消失了（会话被删），下轮 marker 自然消失
                continue
            }
            val hash = sha256Hex(bytes)
            markers[path] = marker
            localHashes[path] = hash
            currentHashes[path] = hash
        }
        val removedPaths = (localHashes.keys.toSet() - enumerate.keys)
        for (path in removedPaths) {
            markers.remove(path)
            localHashes.remove(path)
        }
        deletedPaths += removedPaths

        val objects = manifest.objects.toMutableMap()
        // 基线里有、本轮 manifest 已没有 → 其他设备删除了它。
        // push 循环必须跳过这些路径，否则本地会把已删对象复活推回云端。
        // 护栏：manifest 文件整个不存在（服务端被清空/迁移）视为远端重置，不传播删除，只把本地全量推回去
        val remoteDeletedPaths =
            if (manifestBytes == null) emptySet()
            else (baseline.keys - objects.keys).toSet()
        var pulled = 0
        var pushed = 0
        var deleted = 0

        // ---- 拉：远端对象逐个与本地 hash / 基线比对 ----
        for ((path, remote) in objects.toList()) {
            val localHash = currentHashes[path]
            val baseHash = baseline[path]?.hash
            if (localHash == remote.hash) continue // 已一致

            if (localHash == baseHash) {
                // 本地没动过 → 直接应用远端
                if (applyRemoteObject(path, remote)) pulled++
                continue
            }

            // 本地存在且改动过（或本地新增）→ 按时间戳仲裁
            val remoteChanged = remote.hash != baseHash
            if (!remoteChanged) continue // 远端就是基线（上轮推完的），无需动作

            val localTs = if (localHash != null) source.localUpdatedAt(path) else 0L
            if (remote.updatedAt > localTs || localHash == null) {
                // 远端赢：本地对象先做冲突复制
                if (localHash != null && isTextObject(path)) {
                    source.readLocal(path)?.let { saveConflict(path, it, manifest.revision) }
                }
                if (applyRemoteObject(path, remote, force = true)) pulled++
            } else {
                // 本地赢：远端旧版本做冲突复制，下面 push 时覆盖远端
                if (isTextObject(path)) {
                    storage.get(path)?.let { saveConflict(path, it, manifest.revision) }
                }
            }
        }

        // ---- 推：本地 hash 与远端不一致的对象 ----
        for ((path, hash) in currentHashes) {
            if (path in remoteDeletedPaths) continue // 远端已删除，不复活；下面走本地删除传播
            if (objects[path]?.hash == hash) continue
            val bytes = source.readLocal(path) ?: continue
            putWithRetry(path, bytes)
            objects[path] = SyncObjectMeta(
                hash = hash,
                size = bytes.size.toLong(),
                updatedAt = source.localUpdatedAt(path),
            )
            pushed++
        }

        // ---- 删除传播 ----
        for ((path, _) in objects.toList()) {
            if (currentHashes.containsKey(path)) continue
            if (baseline.containsKey(path)) {
                // 本地删除了（基线里有过、远端还在）→ 删远端
                storage.delete(path)
                objects.remove(path)
                baseline.remove(path)
                deleted++
            } else {
                // 远端新增但本地拉取失败/被拒绝，且本地没有 → 不动，等下轮；本地基线里没有它
            }
        }
        // 本地删除过但远端已不存在（另一设备先删了）→ 只清基线
        for (path in deletedPaths) {
            if (path !in objects) baseline.remove(path)
        }
        // ---- 远端删除传播：基线里有、本轮 manifest 已没有 → 其他设备删了，本地跟着删 ----
        for (path in remoteDeletedPaths) {
            runCatching { source.deleteLocal(path) }
                .onFailure { Log.w(TAG, "deleteLocal $path failed", it) }
            objects.remove(path)
            deleted++
        }

        // ---- 写 manifest（仅当有变更，或需要初始化/修复远端 manifest 时）----
        // 无变更时跳过可避免每轮都对 WebDAV 写一次（坚果云等限速服务器致命）
        val manifestNeedsRepair = !manifestValid || manifest.writer == null
        if (pulled == 0 && pushed == 0 && deleted == 0 && !manifestNeedsRepair) {
            return@withLock SyncCycleResult(pulled = 0, pushed = 0, deleted = 0, revision = manifest.revision)
        }
        val newManifest = manifest.copy(
            revision = manifest.revision + 1,
            updatedAt = System.currentTimeMillis(),
            writer = deviceId,
            objects = objects,
        )
        writeManifest(newManifest)

        // ---- 基线 = 本轮结束后的全量一致态 ----
        baseline = objects.toMutableMap()
        saveBaseline()
        firstSyncDone = true

        SyncCycleResult(pulled = pulled, pushed = pushed, deleted = deleted, revision = newManifest.revision)
    }

    private suspend fun applyRemoteObject(
        path: String,
        remote: SyncObjectMeta,
        force: Boolean = false,
    ): Boolean {
        val bytes = storage.get(path) ?: return false // 竞态：远端已被删
        val applied = source.applyRemote(path, bytes, if (force) null else baseline[path])
        if (applied) {
            markers.remove(path) // 本地数据变了，marker 失效
            localHashes[path] = remote.hash
            baseline[path] = remote
            Log.d(TAG, "applyRemote: $path (hash=${remote.hash.take(8)})")
        }
        return applied
    }

    private suspend fun putWithRetry(path: String, bytes: ByteArray) {
        try {
            storage.put(path, bytes)
        } catch (e: Exception) {
            // 常见原因：服务端目录被外部删除/迁移导致父集合缺失 → 重建目录后重试一次
            Log.w(TAG, "put $path failed, re-ensuring collections and retrying: ${e.message}")
            storage.ensureRoot(force = true)
            storage.put(path, bytes)
        }
    }

    private suspend fun writeManifest(manifest: SyncManifest) {
        val bytes = SyncProtocol.json.encodeToString(SyncManifest.serializer(), manifest).encodeToByteArray()
        val tmp = "manifest.json.tmp-$deviceId-${ATOMIC_SEQ.incrementAndGet()}"
        putWithRetry(tmp, bytes)
        val moved = try {
            storage.move(tmp, SyncProtocol.MANIFEST_FILE)
        } catch (e: Exception) {
            Log.w(TAG, "manifest move failed, fallback to direct put", e)
            false
        }
        if (!moved) {
            putWithRetry(SyncProtocol.MANIFEST_FILE, bytes)
            runCatching { storage.delete(tmp) }
        }
    }

    /** 输家副本：conflicts/<path 里的 / 换成 _>@<rev> */
    private suspend fun saveConflict(path: String, bytes: ByteArray, revision: Long) {
        val conflictPath = "${SyncProtocol.CONFLICTS_DIR}/${path.replace('/', '_')}@$revision"
        runCatching { putWithRetry(conflictPath, bytes) }
            .onFailure { Log.w(TAG, "saveConflict $conflictPath failed", it) }
    }

    private fun isTextObject(path: String): Boolean = !path.startsWith(SyncProtocol.Paths.FILES_PREFIX)

    fun lastRevision(): Long? = lastManifestRevision

    fun hasFirstSyncDone(): Boolean = firstSyncDone

    private fun loadBaseline(): MutableMap<String, SyncObjectMeta> {
        val file = stateFile
        if (!file.isFile) return HashMap()
        return runCatching {
            SyncProtocol.json.decodeFromString<SyncBaseline>(file.readText()).objects.toMutableMap()
        }.getOrElse {
            Log.w(TAG, "baseline state corrupt, starting fresh", it)
            HashMap()
        }
    }

    private fun saveBaseline() {
        val payload = SyncProtocol.json.encodeToString(
            SyncBaseline.serializer(),
            SyncBaseline(objects = baseline.toMap()),
        )
        runCatching {
            val tmp = File(stateFile.parentFile, stateFile.name + ".tmp")
            tmp.writeText(payload)
            if (!tmp.renameTo(stateFile)) {
                stateFile.delete()
                if (!tmp.renameTo(stateFile)) {
                    tmp.copyTo(stateFile, overwrite = true)
                }
            }
        }.onFailure { Log.e(TAG, "saveBaseline failed", it) }
    }

    companion object {
        private val ATOMIC_SEQ = AtomicLong()

        fun sha256Hex(bytes: ByteArray): String =
            MessageDigest.getInstance("SHA-256").digest(bytes)
                .joinToString("") { "%02x".format(it) }
    }
}

data class SyncCycleResult(
    val pulled: Int,
    val pushed: Int,
    val deleted: Int,
    val revision: Long,
) {
    val changed: Boolean get() = pulled > 0 || pushed > 0 || deleted > 0
}
