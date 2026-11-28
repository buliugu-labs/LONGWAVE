package me.rerere.rikkahub.desktop

import io.pebbletemplates.pebble.PebbleEngine
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.runBlocking
import me.rerere.ai.provider.AccountCredentialProvider
import me.rerere.ai.provider.ProviderManager
import me.rerere.rikkahub.data.ai.ChatRequestFactory
import me.rerere.rikkahub.data.ai.ConversationMetaGenerator
import me.rerere.rikkahub.data.ai.MemoryConsolidationScheduler
import me.rerere.rikkahub.data.ai.MemoryConsolidator
import me.rerere.rikkahub.data.ai.TranslationHandler
import me.rerere.rikkahub.data.ai.UsageRecorder
import me.rerere.rikkahub.data.ai.mcp.McpManager
import me.rerere.rikkahub.data.ai.tools.ChatToolFactory
import me.rerere.rikkahub.data.ai.tools.local.LocalTools
import me.rerere.rikkahub.data.ai.transformers.AssistantTemplateLoader
import me.rerere.rikkahub.data.ai.transformers.Base64ImageToLocalFileTransformer
import me.rerere.rikkahub.data.ai.transformers.OcrTransformer
import me.rerere.rikkahub.data.ai.transformers.PlaceholderTransformer
import me.rerere.rikkahub.data.ai.transformers.TemplateTransformer
import me.rerere.rikkahub.data.datastore.SettingsStore
import me.rerere.rikkahub.data.db.AppDatabaseFactory
import me.rerere.rikkahub.data.db.fts.MessageFtsManager
import me.rerere.rikkahub.data.event.AppEventBus
import me.rerere.rikkahub.data.files.FilesManager
import me.rerere.rikkahub.data.paths.AppPaths
import me.rerere.rikkahub.data.repository.ConversationRepository
import me.rerere.rikkahub.data.repository.FilesRepository
import me.rerere.rikkahub.data.repository.FolderRepository
import me.rerere.rikkahub.data.repository.MemoryRepository
import me.rerere.rikkahub.data.skills.SkillManager
import me.rerere.rikkahub.data.sync.BackupManager
import me.rerere.rikkahub.data.sync.live.LiveSyncService
import me.rerere.rikkahub.service.ChatService
import me.rerere.rikkahub.utils.JsonInstant
import me.rerere.rikkahub.web.WebServerManager
import okhttp3.OkHttpClient

/**
 * 桌面壳的依赖装配（替代 Android 侧 Koin 的 DataSourceModule/AppModule）。
 * 全部构造注入，生命周期 = 进程生命周期。
 */
class DesktopApp(
    val paths: AppPaths,
    val scope: CoroutineScope = CoroutineScope(SupervisorJob() + Dispatchers.Default),
) {
    private val db = AppDatabaseFactory.create(paths)
    val settingsStore = SettingsStore(paths, scope)
    val backupManager = BackupManager(paths, db, settingsStore, JsonInstant)

    private val filesManager = FilesManager(paths, FilesRepository(db.managedFileDao()), scope)
    private val usageRecorder = UsageRecorder(db.usageRecordDao(), scope)
    private val memoryRepository = MemoryRepository(db.memoryDao())

    val conversationRepo = ConversationRepository(
        conversationDAO = db.conversationDao(),
        messageNodeDAO = db.messageNodeDao(),
        favoriteDAO = db.favoriteDao(),
        database = db,
        filesManager = filesManager,
        messageFtsManager = MessageFtsManager(db),
    )
    private val folderRepo = FolderRepository(db.folderDao(), db.conversationDao())

    // 实时同步：WebDAV live/ 对象级双向同步（开关在 settings.webDavConfig.liveSyncEnabled）
    val liveSyncService = LiveSyncService(
        paths = paths,
        db = db,
        settingsStore = settingsStore,
        conversationRepo = conversationRepo,
        memoryRepo = memoryRepository,
        filesManager = filesManager,
        scope = scope,
    )

    private val providerManager = ProviderManager(
        client = OkHttpClient(),
        cacheDir = paths.cacheDir,
        accountCredentials = AccountCredentialProvider { _, _ ->
            // chatgpt/grok 这类账号登录型 provider 的 token 刷新在 app 的 ProviderAccountManager，
            // 桌面一期未迁移；用到时再搬（oauth 模块的 SystemBrowserOAuthAuthorizationLauncher 已就绪）
            error("Account-based providers are not supported on desktop yet")
        },
    )

    private val mcpManager = McpManager(settingsStore, scope, filesManager)

    private val requestFactory = ChatRequestFactory(
        paths = paths,
        providerManager = providerManager,
        usageRecorder = usageRecorder,
        chatToolFactory = ChatToolFactory(
            memoryRepository = memoryRepository,
            conversationRepository = conversationRepo,
            localTools = LocalTools(),
            mcpManager = mcpManager,
            skillManager = SkillManager(paths, settingsStore),
        ),
        memoryRepository = memoryRepository,
        templateTransformer = TemplateTransformer(
            engine = PebbleEngine.Builder()
                .loader(AssistantTemplateLoader(settingsStore))
                .autoEscaping(false)
                .build(),
            settingsStore = settingsStore,
        ),
        ocrTransformer = OcrTransformer(settingsStore, usageRecorder, providerManager, paths),
        base64ImageTransformer = Base64ImageToLocalFileTransformer(filesManager),
        placeholderTransformer = PlaceholderTransformer(settingsStore),
    )

    // 记忆自动整理（auto dream）：/api/memory/organize 与状态查询也走这个调度器
    val memoryConsolidationScheduler = MemoryConsolidationScheduler(
        scope = scope,
        worker = MemoryConsolidator(
            providerManager = providerManager,
            usageRecorder = usageRecorder,
            memoryRepository = memoryRepository,
            conversationRepo = conversationRepo,
            consolidationDao = db.memoryConsolidationDao(),
            settingsStore = settingsStore,
        ),
    )

    private val chatService = ChatService(
        appScope = scope,
        appEventBus = AppEventBus(),
        settingsStore = settingsStore,
        conversationRepo = conversationRepo,
        requestFactory = requestFactory,
        memoryConsolidationScheduler = memoryConsolidationScheduler,
        translationHandler = TranslationHandler(providerManager, usageRecorder),
        metaGenerator = ConversationMetaGenerator(providerManager, usageRecorder),
        mcpManager = mcpManager,
        filesManager = filesManager,
        folderRepository = folderRepo,
    )

    val webServerManager = WebServerManager(
        appScope = scope,
        chatService = chatService,
        conversationRepo = conversationRepo,
        folderRepo = folderRepo,
        settingsStore = settingsStore,
        filesManager = filesManager,
        providerManager = providerManager,
        filesDir = paths.filesDir,
        backupManager = backupManager,
        liveSyncService = liveSyncService,
        memoryRepository = memoryRepository,
        memoryConsolidationScheduler = memoryConsolidationScheduler,
    )

    init {
        liveSyncService.start()
    }

    fun shutdown() {
        chatService.cleanup()
        liveSyncService.stop()
        runBlocking {
            scope.coroutineContext[Job]?.cancelAndJoin()
        }
        db.close()
    }
}
