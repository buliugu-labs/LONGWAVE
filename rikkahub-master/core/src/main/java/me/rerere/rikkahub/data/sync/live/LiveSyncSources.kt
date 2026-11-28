package me.rerere.rikkahub.data.sync.live

import kotlinx.serialization.Serializable
import me.rerere.rikkahub.data.datastore.Settings
import me.rerere.rikkahub.data.datastore.SettingsStore
import me.rerere.rikkahub.data.db.dao.ConversationDAO
import me.rerere.rikkahub.data.db.dao.FavoriteDAO
import me.rerere.rikkahub.data.db.dao.FolderDAO
import me.rerere.rikkahub.data.db.dao.MemoryDAO
import me.rerere.rikkahub.data.files.FilesManager
import me.rerere.rikkahub.data.model.Conversation
import me.rerere.rikkahub.data.paths.AppPaths
import me.rerere.rikkahub.data.repository.ConversationRepository
import me.rerere.rikkahub.data.repository.MemoryRepository
import me.rerere.rikkahub.utils.Log
import kotlin.uuid.Uuid
import java.io.File

private const val TAG = "LiveSyncSources"

/**
 * RikkaHub 本地数据面的 SyncObjectSource 实现（组合六个子源）。
 *
 * 平台无关：只依赖 :core 的 Repository/DAO/FilesManager，
 * 移动端按同样方式把自己的同名组件传进来即可复用整个引擎。
 */
class LiveSyncSource(
    paths: AppPaths,
    settingsStore: SettingsStore,
    conversationRepo: ConversationRepository,
    conversationDAO: ConversationDAO,
    memoryRepo: MemoryRepository,
    memoryDAO: MemoryDAO,
    folderDAO: FolderDAO,
    favoriteDAO: FavoriteDAO,
    filesManager: FilesManager,
) : SyncObjectSource {
    private val settings = SettingsObjectSource(settingsStore)
    private val conversations = ConversationObjectSource(conversationRepo, conversationDAO)
    private val memories = MemoryObjectSource(memoryRepo, memoryDAO)
    private val folders = FolderObjectSource(folderDAO, conversationDAO)
    private val favorites = FavoriteObjectSource(favoriteDAO)
    private val files = FileObjectSource(paths, filesManager)

    private val domainSources: List<SyncObjectSource> = listOf(
        settings, conversations, memories, folders, favorites, files,
    )

    override suspend fun enumerateLocal(): Map<String, String> {
        val result = HashMap<String, String>()
        for (s in domainSources) {
            try {
                result.putAll(s.enumerateLocal())
            } catch (e: Exception) {
                Log.e(TAG, "enumerateLocal failed for one domain", e)
            }
        }
        return result
    }

    override suspend fun readLocal(path: String): ByteArray? = sourceOf(path).readLocal(path)

    override suspend fun localUpdatedAt(path: String): Long = sourceOf(path).localUpdatedAt(path)

    override suspend fun applyRemote(path: String, bytes: ByteArray, baseline: SyncObjectMeta?): Boolean =
        sourceOf(path).applyRemote(path, bytes, baseline)

    override suspend fun deleteLocal(path: String) {
        try {
            sourceOf(path).deleteLocal(path)
        } catch (e: Exception) {
            Log.e(TAG, "deleteLocal $path failed", e)
        }
    }

    private fun sourceOf(path: String): SyncObjectSource = when {
        path == SyncProtocol.Paths.SETTINGS -> settings
        path == SyncProtocol.Paths.FOLDERS -> folders
        path == SyncProtocol.Paths.FAVORITES -> favorites
        path.startsWith(SyncProtocol.Paths.CONVERSATIONS_PREFIX) -> conversations
        path.startsWith(SyncProtocol.Paths.MEMORIES_PREFIX) -> memories
        path.startsWith(SyncProtocol.Paths.FILES_PREFIX) -> files
        else -> NoopSource
    }

    private object NoopSource : SyncObjectSource {
        override suspend fun enumerateLocal(): Map<String, String> = emptyMap()
        override suspend fun readLocal(path: String): ByteArray? = null
        override suspend fun localUpdatedAt(path: String): Long = 0
        override suspend fun applyRemote(path: String, bytes: ByteArray, baseline: SyncObjectMeta?) = false
        override suspend fun deleteLocal(path: String) = Unit
    }
}

// ---- DTOs（实体类不带 @Serializable，这里做薄镜像；字段名稳定即是协议一部分） ----

@Serializable
private data class SyncFolderDto(
    val id: String,
    val assistantId: String,
    val name: String,
    val sortIndex: Int = 0,
    val createAt: Long,
)

@Serializable
private data class SyncFavoriteDto(
    val id: String,
    val type: String,
    val refKey: String,
    val refJson: String,
    val snapshotJson: String,
    val metaJson: String? = null,
    val createdAt: Long,
    val updatedAt: Long,
)

@Serializable
private data class SyncMemoryFileDto(
    val path: String,
    val content: String,
    val updatedAt: Long,
)

@Serializable
private data class SyncMemorySetDto(
    val files: List<SyncMemoryFileDto> = emptyList(),
)

// ---- 各子源 ----

/**
 * settings.json：整包 Settings 快照。
 * applyRemote 时保留本机 webDavConfig（不同设备的 WebDAV 端点/凭据不应互相覆盖）。
 */
private class SettingsObjectSource(
    private val settingsStore: SettingsStore,
) : SyncObjectSource {
    @Volatile
    private var cachedJson: String = ""
    @Volatile
    private var cachedTs: Long = 0

    private val json = SyncProtocol.json

    override suspend fun enumerateLocal(): Map<String, String> {
        val settings = settingsStore.settingsFlow.value
        // dummy（未加载完成）绝不能参与同步，否则会把默认值推上云端覆盖真实数据
        if (settings.init) return emptyMap()
        val encoded = json.encodeToString(Settings.serializer(), settings)
        if (encoded != cachedJson) {
            cachedJson = encoded
            cachedTs = System.currentTimeMillis()
        }
        return mapOf(SyncProtocol.Paths.SETTINGS to "h:" + encoded.hashCode())
    }

    override suspend fun readLocal(path: String): ByteArray? = cachedJson.encodeToByteArray().takeIf { it.isNotEmpty() }

    override suspend fun localUpdatedAt(path: String): Long = cachedTs

    override suspend fun applyRemote(path: String, bytes: ByteArray, baseline: SyncObjectMeta?): Boolean {
        val decoded = json.decodeFromString(Settings.serializer(), bytes.decodeToString())
        settingsStore.update { current ->
            decoded.copy(webDavConfig = current.webDavConfig)
        }
        cachedTs = System.currentTimeMillis()
        // 强制刷新缓存，避免下一轮又把自己的旧快照推回去
        cachedJson = json.encodeToString(
            Settings.serializer(),
            settingsStore.settingsFlow.value,
        )
        return true
    }

    override suspend fun deleteLocal(path: String) = Unit // settings 永远存在
}

/** conversations/<id>.json：整棵会话树（Conversation @Serializable，节点内联） */
private class ConversationObjectSource(
    private val conversationRepo: ConversationRepository,
    private val conversationDAO: ConversationDAO,
) : SyncObjectSource {
    override suspend fun enumerateLocal(): Map<String, String> {
        return conversationDAO.getAllLight().associate {
            // updateAt 不覆盖标题/置顶这类元数据编辑（updateTitle/updatePin 不推进时间戳），marker 必须带上它们
            SyncProtocol.Paths.conversation(it.id) to "u:${it.updateAt};t:${it.title};p:${it.isPinned}"
        }
    }

    override suspend fun readLocal(path: String): ByteArray? {
        val id = SyncProtocol.Paths.parseConversationId(path) ?: return null
        val conversation = conversationRepo.getConversationById(Uuid.parse(id)) ?: return null
        return SyncProtocol.json.encodeToString(Conversation.serializer(), conversation).encodeToByteArray()
    }

    override suspend fun localUpdatedAt(path: String): Long {
        val id = SyncProtocol.Paths.parseConversationId(path) ?: return 0
        return conversationDAO.getConversationById(id)?.updateAt ?: 0L
    }

    override suspend fun applyRemote(path: String, bytes: ByteArray, baseline: SyncObjectMeta?): Boolean {
        val id = SyncProtocol.Paths.parseConversationId(path) ?: return false
        val remote = SyncProtocol.json.decodeFromString(Conversation.serializer(), bytes.decodeToString())

        // 引擎非 force 场景（本地 == 基线）baseline != null；force 场景直接应用
        if (baseline != null) {
            val local = conversationDAO.getConversationById(id)
            if (local != null && local.updateAt >= remote.updateAt.toEpochMilli()) {
                return false // 本地更新，交给冲突仲裁路径
            }
        }

        val exists = conversationRepo.existsConversationById(Uuid.parse(id))
        if (exists) {
            conversationRepo.updateConversation(remote)
        } else {
            conversationRepo.insertConversation(remote)
        }
        Log.d(TAG, "applyRemote conversation ${remote.title.ifEmpty { id }} (updateAt=${remote.updateAt})")
        return true
    }

    override suspend fun deleteLocal(path: String) {
        val id = SyncProtocol.Paths.parseConversationId(path) ?: return
        val conversation = conversationRepo.getConversationById(Uuid.parse(id)) ?: return
        conversationRepo.deleteConversation(conversation)
    }
}

/** memories/<memoryId>.json：单助手（或 __global__）的全部记忆文件 */
private class MemoryObjectSource(
    private val memoryRepo: MemoryRepository,
    private val memoryDAO: MemoryDAO,
) : SyncObjectSource {
    override suspend fun enumerateLocal(): Map<String, String> {
        val grouped = memoryDAO.getAllFiles().groupBy { it.assistantId }
        return buildMap {
            grouped.forEach { (assistantId, files) ->
                put(
                    SyncProtocol.Paths.memory(assistantId),
                    "n:${files.size};u:${files.maxOf { it.updatedAt }}",
                )
            }
        }
    }

    override suspend fun readLocal(path: String): ByteArray? {
        val memoryId = SyncProtocol.Paths.parseMemoryId(path) ?: return null
        val files = memoryDAO.getAllFiles().filter { it.assistantId == memoryId }
        if (files.isEmpty()) return null
        val dto = SyncMemorySetDto(
            files = files.map { SyncMemoryFileDto(it.path, it.content, it.updatedAt) },
        )
        return SyncProtocol.json.encodeToString(SyncMemorySetDto.serializer(), dto).encodeToByteArray()
    }

    override suspend fun localUpdatedAt(path: String): Long {
        val memoryId = SyncProtocol.Paths.parseMemoryId(path) ?: return 0
        return memoryDAO.getAllFiles().filter { it.assistantId == memoryId }.maxOfOrNull { it.updatedAt } ?: 0L
    }

    override suspend fun applyRemote(path: String, bytes: ByteArray, baseline: SyncObjectMeta?): Boolean {
        val memoryId = SyncProtocol.Paths.parseMemoryId(path) ?: return false
        val dto = SyncProtocol.json.decodeFromString(SyncMemorySetDto.serializer(), bytes.decodeToString())
        val remotePaths = dto.files.map { it.path }.toSet()

        // 远端删掉的文件本地也删
        memoryRepo.getFiles(memoryId)
            .filter { it.path !in remotePaths }
            .forEach { memoryRepo.deleteFile(memoryId, it.path) }
        // 写入/覆盖（ifVersion=null：不做乐观锁，同步器就是权威）
        dto.files.forEach {
            memoryRepo.writeFile(memoryId, it.path, it.content)
        }
        return true
    }

    override suspend fun deleteLocal(path: String) {
        val memoryId = SyncProtocol.Paths.parseMemoryId(path) ?: return
        memoryRepo.deleteFilesOfAssistant(memoryId)
    }
}

/** folders.json：全部会话文件夹（小对象整包 LWW；apply 是合并式 upsert + 补缺删） */
private class FolderObjectSource(
    private val folderDAO: FolderDAO,
    private val conversationDAO: ConversationDAO,
) : SyncObjectSource {
    private val listSerializer = kotlinx.serialization.builtins.ListSerializer(SyncFolderDto.serializer())
    @Volatile
    private var cachedJson: String = ""
    @Volatile
    private var cachedTs: Long = 0

    private suspend fun encodeLocalFolders(): String? {
        val folders = folderDAO.getAllFolders()
        if (folders.isEmpty()) return null
        return SyncProtocol.json.encodeToString(
            listSerializer,
            folders.map { SyncFolderDto(it.id, it.assistantId, it.name, it.sortIndex, it.createAt) },
        )
    }

    override suspend fun enumerateLocal(): Map<String, String> {
        val encoded = encodeLocalFolders() ?: return emptyMap()
        if (encoded != cachedJson) {
            cachedJson = encoded
            cachedTs = System.currentTimeMillis()
        }
        return mapOf(SyncProtocol.Paths.FOLDERS to "h:" + encoded.hashCode())
    }

    override suspend fun readLocal(path: String): ByteArray? = cachedJson.encodeToByteArray().takeIf { it.isNotEmpty() }

    override suspend fun localUpdatedAt(path: String): Long = cachedTs

    override suspend fun applyRemote(path: String, bytes: ByteArray, baseline: SyncObjectMeta?): Boolean {
        val remote = SyncProtocol.json.decodeFromString(listSerializer, bytes.decodeToString())
        val remoteIds = remote.map { it.id }.toSet()
        // 本地独有的文件夹 = 远端删掉的 → 删本地并清会话引用
        folderDAO.getAllFolders()
            .filter { it.id !in remoteIds }
            .forEach {
                conversationDAO.clearFolder(it.id)
                folderDAO.deleteById(it.id)
            }
        remote.forEach {
            folderDAO.insert(
                me.rerere.rikkahub.data.db.entity.FolderEntity(
                    id = it.id,
                    assistantId = it.assistantId,
                    name = it.name,
                    sortIndex = it.sortIndex,
                    createAt = it.createAt,
                )
            )
        }
        cachedTs = System.currentTimeMillis()
        cachedJson = encodeLocalFolders().orEmpty()
        return true
    }

    override suspend fun deleteLocal(path: String) {
        folderDAO.getAllFolders().forEach {
            conversationDAO.clearFolder(it.id)
            folderDAO.deleteById(it.id)
        }
        cachedJson = ""
    }
}

/** favorites.json：全部收藏（同 folders 的小对象整包策略，按 ref_key 合并） */
private class FavoriteObjectSource(
    private val favoriteDAO: FavoriteDAO,
) : SyncObjectSource {
    private val listSerializer = kotlinx.serialization.builtins.ListSerializer(SyncFavoriteDto.serializer())
    @Volatile
    private var cachedJson: String = ""
    @Volatile
    private var cachedTs: Long = 0

    private suspend fun encodeLocalFavorites(): String? {
        val favorites = favoriteDAO.getAllEntities()
        if (favorites.isEmpty()) return null
        return SyncProtocol.json.encodeToString(
            listSerializer,
            favorites.map {
                SyncFavoriteDto(
                    id = it.id, type = it.type, refKey = it.refKey, refJson = it.refJson,
                    snapshotJson = it.snapshotJson, metaJson = it.metaJson,
                    createdAt = it.createdAt, updatedAt = it.updatedAt,
                )
            },
        )
    }

    override suspend fun enumerateLocal(): Map<String, String> {
        val encoded = encodeLocalFavorites() ?: return emptyMap()
        if (encoded != cachedJson) {
            cachedJson = encoded
            cachedTs = System.currentTimeMillis()
        }
        return mapOf(SyncProtocol.Paths.FAVORITES to "h:" + encoded.hashCode())
    }

    override suspend fun readLocal(path: String): ByteArray? = cachedJson.encodeToByteArray().takeIf { it.isNotEmpty() }

    override suspend fun localUpdatedAt(path: String): Long = cachedTs

    override suspend fun applyRemote(path: String, bytes: ByteArray, baseline: SyncObjectMeta?): Boolean {
        val remote = SyncProtocol.json.decodeFromString(listSerializer, bytes.decodeToString())
        val remoteRefKeys = remote.map { it.refKey }.toSet()
        favoriteDAO.getAllEntities()
            .filter { it.refKey !in remoteRefKeys }
            .forEach { favoriteDAO.deleteByRefKey(it.refKey) }
        favoriteDAO.upsertAll(
            remote.map {
                me.rerere.rikkahub.data.db.entity.FavoriteEntity(
                    id = it.id, type = it.type, refKey = it.refKey, refJson = it.refJson,
                    snapshotJson = it.snapshotJson, metaJson = it.metaJson,
                    createdAt = it.createdAt, updatedAt = it.updatedAt,
                )
            }
        )
        cachedTs = System.currentTimeMillis()
        cachedJson = encodeLocalFavorites().orEmpty()
        return true
    }

    override suspend fun deleteLocal(path: String) {
        favoriteDAO.getAllEntities().forEach { favoriteDAO.deleteByRefKey(it.refKey) }
        cachedJson = ""
    }
}

/** files/<rel>：聊天附件，直接对 filesDir 下的文件读写；DB 索引靠 syncFolder 追平 */
private class FileObjectSource(
    private val paths: AppPaths,
    private val filesManager: FilesManager,
) : SyncObjectSource {
    override suspend fun enumerateLocal(): Map<String, String> {
        val result = HashMap<String, String>()
        for (folder in SyncProtocol.SYNC_FILE_FOLDERS) {
            val entities = runCatching { filesManager.list(folder) }.getOrElse {
                Log.e(TAG, "list($folder) failed", it)
                continue
            }
            for (entity in entities) {
                val file = File(paths.filesDir, entity.relativePath)
                if (!file.isFile) continue
                result[SyncProtocol.Paths.file(entity.relativePath)] = "s:${file.length()};m:${file.lastModified()}"
            }
        }
        return result
    }

    override suspend fun readLocal(path: String): ByteArray? {
        val rel = safeRel(path) ?: return null
        val file = File(paths.filesDir, rel)
        if (!file.isFile) return null
        return file.readBytes()
    }

    override suspend fun localUpdatedAt(path: String): Long {
        val rel = safeRel(path) ?: return 0
        return File(paths.filesDir, rel).lastModified()
    }

    override suspend fun applyRemote(path: String, bytes: ByteArray, baseline: SyncObjectMeta?): Boolean {
        val rel = safeRel(path) ?: return false
        val file = File(paths.filesDir, rel)
        file.parentFile?.mkdirs()
        file.writeBytes(bytes)
        runCatching { filesManager.syncFolder(topFolder(rel)) }
            .onFailure { Log.w(TAG, "syncFolder after apply ${rel} failed", it) }
        return true
    }

    override suspend fun deleteLocal(path: String) {
        val rel = safeRel(path) ?: return
        File(paths.filesDir, rel).delete()
        runCatching { filesManager.syncFolder(topFolder(rel)) }
    }

    private fun safeRel(path: String): String? {
        val rel = SyncProtocol.Paths.parseFilePath(path) ?: return null
        // 防穿越：rel 必须是干净的相对路径
        if (rel.contains("..") || rel.startsWith("/") || Regex("^[A-Za-z]:").containsMatchIn(rel)) return null
        return rel
    }

    private fun topFolder(rel: String): String = rel.substringBefore('/')
}
