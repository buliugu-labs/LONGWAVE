package me.rerere.rikkahub.data.sync.live

import io.ktor.client.HttpClient
import io.ktor.client.engine.okhttp.OkHttp
import io.ktor.client.plugins.HttpTimeout
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import me.rerere.rikkahub.data.datastore.SettingsStore
import me.rerere.rikkahub.data.datastore.WebDavConfig
import me.rerere.rikkahub.data.db.AppDatabase
import me.rerere.rikkahub.data.files.FilesManager
import me.rerere.rikkahub.data.paths.AppPaths
import me.rerere.rikkahub.data.repository.ConversationRepository
import me.rerere.rikkahub.data.repository.MemoryRepository
import me.rerere.rikkahub.utils.Log
import java.io.File
import kotlin.random.Random

private const val TAG = "LiveSyncService"

private const val POLL_INTERVAL_MS = 30_000L
private const val IDLE_INTERVAL_MS = 5_000L
private const val DEBOUNCE_MS = 5_000L

/**
 * 实时同步常驻服务：轮询 + 本地变更防抖触发，驱动 [LiveSyncEngine] 做一轮双向增量同步。
 *
 * 语义（与安卓端将来接入一致）：
 * - WebDAV 未配置 → Unconfigured；liveSyncEnabled=false → Disabled（循环空转等待）
 * - 会话/设置写入处调 markDirty()，5 秒 debounce 后触发一轮推
 * - 每 30 秒固定一轮完整周期（先拉后推），即拉取延迟上限
 */
class LiveSyncService(
    private val paths: AppPaths,
    private val db: AppDatabase,
    private val settingsStore: SettingsStore,
    private val conversationRepo: ConversationRepository,
    private val memoryRepo: MemoryRepository,
    private val filesManager: FilesManager,
    private val scope: CoroutineScope,
) {
    val statusFlow = MutableStateFlow(LiveSyncStatus())

    private val engineMutex = Mutex()
    private var engine: LiveSyncEngine? = null
    private var engineConfigHash: Int = 0

    /** 0 = 无待办；>now 表示到点后跑一轮 */
    @Volatile
    private var nextRunAt: Long = 0

    val deviceId: String by lazy { loadOrCreateDeviceId() }

    private val httpClient by lazy {
        HttpClient(OkHttp) {
            install(HttpTimeout) {
                connectTimeoutMillis = 10_000
                requestTimeoutMillis = 600_000
                socketTimeoutMillis = 120_000
            }
            expectSuccess = false
        }
    }

    // ---- public API ----

    /** 本地数据变了（会话保存/设置写入等）：防抖一轮 */
    fun markDirty() {
        nextRunAt = System.currentTimeMillis() + DEBOUNCE_MS
    }

    /** 立即同步一轮（UI 上的"同步"按钮）；未启用返回 null */
    suspend fun syncNow(): SyncCycleResult? = runCycleOnce(force = true)

    /** 仅探活 + 建目录，不动数据 */
    suspend fun testConnection(): Result<Unit> {
        val config = settingsStore.awaitLoaded().webDavConfig
        if (config.url.isBlank()) return Result.failure(IllegalStateException("WebDAV url not configured"))
        return runCatching {
            val storage = WebDavSyncStorage(config, httpClient)
            storage.probe()
            storage.ensureRoot(force = true)
        }
    }

    fun start() {
        // 反应式触发：任何会话表变化（新消息 flush、改名、删除都会走 DAO 写）
        scope.launch {
            db.conversationDao().getAll().collect { markDirty() }
        }
        // 设置变化：重建引擎（配置可能改了）+ 防抖一轮
        scope.launch {
            settingsStore.settingsFlow.collect { settings ->
                if (settings.webDavConfig.hashCode() != engineConfigHash) {
                    engineMutex.withLock { engine = null }
                }
                markDirty()
            }
        }
        // 主循环
        scope.launch {
            while (isActive) {
                val now = System.currentTimeMillis()
                val runDue = nextRunAt in 1..now
                val pollDue = now - (statusFlow.value.lastSyncAt ?: 0L) >= POLL_INTERVAL_MS
                if (runDue || pollDue) {
                    if (nextRunAt != 0L) nextRunAt = 0
                    runCycleOnce()
                }
                delay(idleInterval())
            }
        }
        Log.i(TAG, "live sync service started, device=$deviceId")
    }

    fun stop() {
        runCatching { httpClient.close() }
    }

    // ---- internals ----

    private fun idleInterval(): Long {
        val status = statusFlow.value
        return if (status.phase == SyncPhase.Disabled || status.phase == SyncPhase.Unconfigured) {
            IDLE_INTERVAL_MS
        } else {
            POLL_INTERVAL_MS
        }
    }

    private suspend fun runCycleOnce(force: Boolean = false): SyncCycleResult? = engineMutex.withLock {
        val settings = settingsStore.awaitLoaded()
        val config = settings.webDavConfig
        when {
            config.url.isBlank() -> {
                statusFlow.value = statusFlow.value.copy(phase = SyncPhase.Unconfigured)
                return null
            }

            !config.liveSyncEnabled && !force -> {
                statusFlow.value = statusFlow.value.copy(phase = SyncPhase.Disabled)
                return null
            }

            !config.liveSyncEnabled -> {
                // syncNow() 手动触发也要求开关打开，否则明确失败
                statusFlow.value = statusFlow.value.copy(phase = SyncPhase.Disabled, lastError = "live sync disabled")
                return null
            }
        }

        val engine = ensureEngineLocked(config)
        statusFlow.value = statusFlow.value.copy(phase = SyncPhase.Syncing, lastError = null)
        try {
            val result = engine.syncOnce()
            statusFlow.value = LiveSyncStatus(
                phase = SyncPhase.Idle,
                lastSyncAt = System.currentTimeMillis(),
                pushedObjects = result.pushed,
                pulledObjects = result.pulled,
                manifestRevision = engine.lastRevision(),
            )
            if (result.changed) {
                Log.i(TAG, "sync cycle: +${result.pushed}pushed -${result.deleted}deleted <-${result.pulled}pulled rev=${result.revision}")
            }
            result
        } catch (e: Exception) {
            Log.e(TAG, "sync cycle failed", e)
            statusFlow.value = statusFlow.value.copy(phase = SyncPhase.Error, lastError = e.message ?: e.toString())
            null
        }
    }

    /** 必须在持有 [engineMutex] 时调用 */
    private fun ensureEngineLocked(config: WebDavConfig): LiveSyncEngine {
        engine?.let { return it }
        val storage = WebDavSyncStorage(config, httpClient)
        val source = LiveSyncSource(
            paths = paths,
            settingsStore = settingsStore,
            conversationRepo = conversationRepo,
            conversationDAO = db.conversationDao(),
            memoryRepo = memoryRepo,
            memoryDAO = db.memoryDao(),
            folderDAO = db.folderDao(),
            favoriteDAO = db.favoriteDao(),
            filesManager = filesManager,
        )
        val stateFile = File(paths.dataDir, "live-sync").apply { mkdirs() }.resolve("baseline-$deviceId.json")
        return LiveSyncEngine(
            storage = storage,
            source = source,
            stateFile = stateFile,
            deviceId = deviceId,
        ).also {
            engine = it
            engineConfigHash = config.hashCode()
        }
    }

    private fun loadOrCreateDeviceId(): String {
        val file = File(paths.dataDir, "sync-device-id")
        file.takeIf { it.isFile }?.readText()?.trim().takeUnless { it.isNullOrEmpty() }?.let { return it }
        val id = Random.Default.nextBytes(6).joinToString("") { "%02x".format(it) }
        runCatching { file.parentFile?.mkdirs(); file.writeText(id) }
        return id
    }
}
