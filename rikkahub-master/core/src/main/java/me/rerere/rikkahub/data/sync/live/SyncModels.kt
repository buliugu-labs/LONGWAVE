package me.rerere.rikkahub.data.sync.live

import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json

/**
 * 实时同步的对象存储协议（详见 docs/LIVE_SYNC_PROTOCOL.md）。
 * 所有对象都是内容寻址不可行（对象按路径寻址），manifest 是唯一枚举入口：
 * 设备只 GET manifest.json 即可知道云端全集与每个对象的 sha256，再按需拉取差异对象。
 */
@Serializable
data class SyncManifest(
    /** 协议版本，不兼容升级时递增 */
    val version: Int = SyncProtocol.VERSION,
    /** 每次写 manifest 自增，用于冲突复制命名与幂等排查 */
    val revision: Long = 0,
    /** 写 manifest 的墙钟时间（epoch millis） */
    val updatedAt: Long = 0,
    /** 写 manifest 的设备标识（仅诊断用） */
    val writer: String = "",
    /** path -> 对象元数据 */
    val objects: Map<String, SyncObjectMeta> = emptyMap(),
)

@Serializable
data class SyncObjectMeta(
    /** 内容的 sha256（十六进制小写） */
    val hash: String,
    val size: Long,
    /** 对象的本地更新时间（epoch millis），双向同步的冲突仲裁依据 */
    val updatedAt: Long,
)

/** 本地基线（上次同步点的快照），存磁盘以便重启后仍能感知"本地删除" */
@Serializable
data class SyncBaseline(
    val objects: Map<String, SyncObjectMeta> = emptyMap(),
)

enum class SyncPhase {
    /** WebDAV 未配置或开关关闭 */
    Disabled,

    /** 配置了但没连上/还没完成首轮 */
    Unconfigured,
    Idle,
    Syncing,
    Error,
}

data class LiveSyncStatus(
    val phase: SyncPhase = SyncPhase.Disabled,
    val lastSyncAt: Long? = null,
    val lastError: String? = null,
    /** 本轮推上去的对象数（诊断用） */
    val pushedObjects: Int = 0,
    /** 本轮从云端拉回的对象数（诊断用） */
    val pulledObjects: Int = 0,
    val manifestRevision: Long? = null,
    val pendingRemoteChanges: Boolean = false,
)

object SyncProtocol {
    const val VERSION = 1

    /** 对象根目录：<WebDAV 根>/live/（服务端按用户隔离，客户端不再配子目录） */
    const val LIVE_DIR_NAME = "live"

    const val MANIFEST_FILE = "manifest.json"

    /** 双向改动冲突时，输家对象会先被复制到这里再被覆盖 */
    const val CONFLICTS_DIR = "conflicts"

    /** 参与实时同步的附件目录（files/ 下的相对目录），与整包备份的附件范围对齐 */
    val SYNC_FILE_FOLDERS = listOf("upload", "skills", "fonts", "media_creation")

    /** live 根下需要预建的全部集合（MKCOL 幂等） */
    val COLLECTIONS: List<String> = listOf(
        LIVE_DIR_NAME,
        "$LIVE_DIR_NAME/conversations",
        "$LIVE_DIR_NAME/memories",
        "$LIVE_DIR_NAME/files",
        "$LIVE_DIR_NAME/$CONFLICTS_DIR",
    ) + SYNC_FILE_FOLDERS.map { "$LIVE_DIR_NAME/files/$it" }

    object Paths {
        const val SETTINGS = "settings.json"
        const val FOLDERS = "folders.json"
        const val FAVORITES = "favorites.json"
        const val CONVERSATIONS_PREFIX = "conversations/"
        const val MEMORIES_PREFIX = "memories/"
        const val FILES_PREFIX = "files/"

        fun conversation(id: String) = "$CONVERSATIONS_PREFIX$id.json"
        fun memory(id: String) = "$MEMORIES_PREFIX$id.json"
        fun file(relativePath: String) = "$FILES_PREFIX$relativePath"

        fun parseConversationId(path: String): String? =
            path.removePrefix(CONVERSATIONS_PREFIX).removeSuffix(".json")
                .takeIf { it != path && it.isNotEmpty() && '/' !in it }

        fun parseMemoryId(path: String): String? =
            path.removePrefix(MEMORIES_PREFIX).removeSuffix(".json")
                .takeIf { it != path && it.isNotEmpty() && '/' !in it }

        fun parseFilePath(path: String): String? =
            path.removePrefix(FILES_PREFIX).takeIf { it != path && it.isNotEmpty() }
    }

    val json: Json by lazy {
        Json {
            ignoreUnknownKeys = true
            encodeDefaults = true
        }
    }
}
