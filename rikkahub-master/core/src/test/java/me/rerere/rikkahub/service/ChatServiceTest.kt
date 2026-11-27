package me.rerere.rikkahub.service

import io.pebbletemplates.pebble.PebbleEngine
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import me.rerere.ai.provider.TextGenerationResult
import me.rerere.ai.core.MessageRole
import me.rerere.ai.provider.AccountCredentialProvider
import me.rerere.ai.provider.EmbeddingGenerationParams
import me.rerere.ai.provider.EmbeddingGenerationResult
import me.rerere.ai.provider.Model
import me.rerere.ai.provider.Provider
import me.rerere.ai.provider.ProviderManager
import me.rerere.ai.provider.ProviderSetting
import me.rerere.ai.provider.TextGenerationParams
import me.rerere.ai.ui.StreamChunk
import me.rerere.ai.ui.UIMessage
import me.rerere.ai.ui.UIMessagePart
import me.rerere.rikkahub.data.ai.UsageRecorder
import me.rerere.rikkahub.data.ai.ChatRequestFactory
import me.rerere.rikkahub.data.ai.MemoryConsolidator
import me.rerere.rikkahub.data.ai.MemoryConsolidationScheduler
import me.rerere.rikkahub.data.ai.ConversationMetaGenerator
import me.rerere.rikkahub.data.ai.TranslationHandler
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
import me.rerere.rikkahub.data.model.Assistant
import me.rerere.rikkahub.data.paths.AppPaths
import me.rerere.rikkahub.data.repository.ConversationRepository
import me.rerere.rikkahub.data.repository.FilesRepository
import me.rerere.rikkahub.data.repository.FolderRepository
import me.rerere.rikkahub.data.repository.MemoryRepository
import me.rerere.rikkahub.data.skills.SkillManager
import okhttp3.OkHttpClient
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import kotlin.time.Duration.Companion.seconds
import kotlin.uuid.Uuid

/** ChatService 端到端冒烟：fake provider 走一遍 sendMessage → 流式回复落库 */
class ChatServiceTest {

    private class TempPaths(root: File) : AppPaths {
        override val dataDir = File(root, "data").apply { mkdirs() }
        override val cacheDir = File(root, "cache").apply { mkdirs() }
        override val filesDir = File(root, "files").apply { mkdirs() }
    }

    /** 流式回一段固定文本的假 OpenAI provider */
    private class EchoProvider : Provider<ProviderSetting.OpenAI> {
        override suspend fun listModels(providerSetting: ProviderSetting.OpenAI): List<Model> = emptyList()

        override suspend fun generateText(
            providerSetting: ProviderSetting.OpenAI,
            messages: List<UIMessage>,
            params: TextGenerationParams,
        ): TextGenerationResult {
            val lastUser = messages.lastOrNull { it.role == MessageRole.USER }?.toText().orEmpty()
            return TextGenerationResult(
                id = "resp-1",
                model = "gpt-test",
                message = UIMessage(role = MessageRole.ASSISTANT, parts = listOf(UIMessagePart.Text("echo: $lastUser"))),
            )
        }

        override suspend fun streamText(
            providerSetting: ProviderSetting.OpenAI,
            messages: List<UIMessage>,
            params: TextGenerationParams,
        ) = flow {
            emit(StreamChunk.TextStart("part-1"))
            emit(StreamChunk.TextDelta("part-1", "echo"))
            emit(StreamChunk.TextDelta("part-1", ": hello world"))
            emit(StreamChunk.TextEnd("part-1"))
        }

        override suspend fun generateEmbedding(
            providerSetting: ProviderSetting.OpenAI,
            params: EmbeddingGenerationParams,
        ): EmbeddingGenerationResult = error("not supported")
    }

    @Test
    fun sendMessageStreamsAssistantReplyAndPersists() = runBlocking<Unit> {
        val root = File("build/tmp/chat-service-test").getAbsoluteFile().apply { deleteRecursively(); mkdirs() }
        val paths = TempPaths(root)
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
        val db = AppDatabaseFactory.create(paths)
        val store = SettingsStore(paths, scope)
        store.awaitLoaded()

        val providerSetting = ProviderSetting.OpenAI(models = listOf(Model(modelId = "gpt-test", displayName = "Test")))
        val assistant = Assistant(name = "test")
        store.update {
            it.copy(
                assistants = listOf(assistant),
                providers = listOf(providerSetting),
                chatModelId = providerSetting.models.single().id,
                // 标题/建议要额外的模型，这里只测主链路
                enableAutoTitle = false,
                enableSuggestion = false,
            )
        }

        val filesManager = FilesManager(paths, FilesRepository(db.managedFileDao()), scope)
        val usageRecorder = UsageRecorder(db.usageRecordDao(), scope)
        val memoryRepository = MemoryRepository(db.memoryDao())
        val conversationRepo = ConversationRepository(
            conversationDAO = db.conversationDao(),
            messageNodeDAO = db.messageNodeDao(),
            favoriteDAO = db.favoriteDao(),
            database = db,
            filesManager = filesManager,
            messageFtsManager = MessageFtsManager(db),
        )
        val providerManager = ProviderManager(OkHttpClient(), paths.cacheDir, AccountCredentialProvider { _, _ -> error("not used") })
        providerManager.registerProvider("openai", EchoProvider())

        val requestFactory = ChatRequestFactory(
            paths = paths,
            providerManager = providerManager,
            usageRecorder = usageRecorder,
            chatToolFactory = ChatToolFactory(
                memoryRepository = memoryRepository,
                conversationRepository = conversationRepo,
                localTools = LocalTools(),
                mcpManager = McpManager(store, scope, filesManager),
                skillManager = SkillManager(paths, store),
            ),
            memoryRepository = memoryRepository,
            templateTransformer = TemplateTransformer(
                engine = PebbleEngine.Builder()
                    .loader(AssistantTemplateLoader(store))
                    .autoEscaping(false)
                    .build(),
                settingsStore = store,
            ),
            ocrTransformer = OcrTransformer(store, usageRecorder, providerManager, paths),
            base64ImageTransformer = Base64ImageToLocalFileTransformer(filesManager),
            placeholderTransformer = PlaceholderTransformer(store),
        )
        val memoryConsolidationScheduler = MemoryConsolidationScheduler(
            scope = scope,
            worker = MemoryConsolidator(
                providerManager = providerManager,
                usageRecorder = usageRecorder,
                memoryRepository = memoryRepository,
                conversationRepo = conversationRepo,
                consolidationDao = db.memoryConsolidationDao(),
                settingsStore = store,
            ),
        )
        val service = ChatService(
            appScope = scope,
            appEventBus = AppEventBus(),
            settingsStore = store,
            conversationRepo = conversationRepo,
            requestFactory = requestFactory,
            memoryConsolidationScheduler = memoryConsolidationScheduler,
            translationHandler = TranslationHandler(providerManager, usageRecorder),
            metaGenerator = ConversationMetaGenerator(providerManager, usageRecorder),
            mcpManager = McpManager(store, scope, filesManager),
            filesManager = filesManager,
            folderRepository = FolderRepository(db.folderDao(), db.conversationDao()),
        )

        val conversationId = Uuid.random()
        val done = CompletableDeferred<Uuid>()
        val collector = scope.launch {
            service.generationDoneFlow.collect { id ->
                if (id == conversationId && !done.isCompleted) done.complete(id)
            }
        }
        service.addConversationReference(conversationId)
        service.sendMessage(conversationId, listOf(UIMessagePart.Text("hi")))

        withTimeout(30.seconds) { done.await() }
        service.errors.value.forEach { throw AssertionError("generation failed: ${it.title} / ${it.error}", it.error) }

        // 内存里先看到完整的一轮
        val live = checkNotNull(service.getConversation(conversationId))
        val liveMessages = live.currentMessages
        assertEquals(2, liveMessages.size)
        assertEquals(MessageRole.USER, liveMessages[0].role)
        assertEquals(MessageRole.ASSISTANT, liveMessages[1].role)
        assertEquals("echo: hello world", liveMessages[1].toText())

        // 落库的整份会话（flush 可能稍晚）
        val persisted = withTimeout(10.seconds) {
            var result: me.rerere.rikkahub.data.model.Conversation? = null
            repeat(100) {
                result = conversationRepo.getConversationById(conversationId)
                if (result?.messageNodes?.size == 2) return@repeat
                kotlinx.coroutines.delay(100)
            }
            checkNotNull(result)
        }
        val messages = persisted.currentMessages
        assertEquals(2, messages.size)
        assertEquals(MessageRole.USER, messages[0].role)
        assertEquals(MessageRole.ASSISTANT, messages[1].role)
        assertEquals("echo: hello world", messages[1].toText())
        // 队列结束、不在生成（Flow<Job?> 取一帧）
        val jobState = service.getGenerationJobStateFlow(conversationId)
        assertEquals(null, withTimeout(5.seconds) { jobState.first() })

        collector.cancelAndJoin()
        assertNotNull(service.getConversation(conversationId))
        service.cleanup()
        scope.coroutineContext[Job]!!.cancelAndJoin()
        db.close()
        assertTrue(persisted.id == conversationId)
    }
}
