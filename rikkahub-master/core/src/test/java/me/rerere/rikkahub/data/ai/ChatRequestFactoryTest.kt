package me.rerere.rikkahub.data.ai

import io.pebbletemplates.pebble.PebbleEngine
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.runBlocking
import kotlinx.datetime.LocalDateTime
import me.rerere.ai.core.MessageRole
import me.rerere.ai.provider.AccountCredentialProvider
import me.rerere.ai.provider.Model
import me.rerere.ai.provider.ProviderManager
import me.rerere.ai.provider.ProviderSetting
import me.rerere.ai.ui.UIMessage
import me.rerere.ai.ui.UIMessagePart
import me.rerere.rikkahub.data.ai.mcp.McpManager
import me.rerere.rikkahub.data.ai.tools.ChatToolFactory
import me.rerere.rikkahub.data.ai.tools.local.LocalTools
import me.rerere.rikkahub.data.ai.transformers.Base64ImageToLocalFileTransformer
import me.rerere.rikkahub.data.ai.transformers.OcrTransformer
import me.rerere.rikkahub.data.ai.transformers.PlaceholderTransformer
import me.rerere.rikkahub.data.ai.transformers.TemplateTransformer
import me.rerere.rikkahub.data.datastore.SettingsStore
import me.rerere.rikkahub.data.db.AppDatabaseFactory
import me.rerere.rikkahub.data.db.fts.MessageFtsManager
import me.rerere.rikkahub.data.files.FilesManager
import me.rerere.rikkahub.data.model.Assistant
import me.rerere.rikkahub.data.model.Conversation
import me.rerere.rikkahub.data.paths.AppPaths
import me.rerere.rikkahub.data.repository.ConversationRepository
import me.rerere.rikkahub.data.repository.FilesRepository
import me.rerere.rikkahub.data.repository.MemoryRepository
import me.rerere.rikkahub.data.skills.SkillManager
import okhttp3.OkHttpClient
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import kotlin.uuid.Uuid

class ChatRequestFactoryTest {

    private class TempPaths(root: File) : AppPaths {
        override val dataDir = File(root, "data").apply { mkdirs() }
        override val cacheDir = File(root, "cache").apply { mkdirs() }
        override val filesDir = File(root, "files").apply { mkdirs() }
    }

    private fun msg(role: MessageRole, text: String, at: LocalDateTime? = null, checkpoint: Boolean = false): UIMessage =
        UIMessage(
            role = role,
            parts = listOf(UIMessagePart.Text(text)),
            createdAt = at ?: LocalDateTime(2026, 11, 1, 12, 0),
            isContextCheckpoint = checkpoint,
        )

    @Test
    fun continuationHintOnlyWhenCheckpointNotFollowedByUser() {
        val checkpoint = msg(MessageRole.ASSISTANT, "summary", checkpoint = true)

        // 检查点后面不是用户消息 → 追加提示
        val withAssistant = listOf(msg(MessageRole.USER, "hi"), checkpoint, msg(MessageRole.ASSISTANT, "done"))
        val hinted = withAssistant.withContinuationHint()
        assertEquals(3, hinted.size)
        assertTrue(
            hinted[1].parts.any { it is UIMessagePart.Text && it.text.contains("continue it from where it left off") },
        )

        // 检查点后面是用户消息 → 原样返回
        val withUser = listOf(checkpoint, msg(MessageRole.USER, "next"))
        assertSame(withUser, withUser.withContinuationHint())

        // 没有检查点 → 原样返回
        val plain = listOf(msg(MessageRole.USER, "hi"))
        assertSame(plain, plain.withContinuationHint())
    }

    @Test
    fun compressionSummaryStripsThinkTagsAndRejectsToolCalls() {
        val summary = msg(MessageRole.ASSISTANT, "<think>let me think\nhmm</think>the answer").compressionSummaryOrNull()
        assertEquals("the answer", summary)

        val blank = msg(MessageRole.ASSISTANT, "<think>only thinking</think>").compressionSummaryOrNull()
        assertEquals("", blank)

        val withTool = UIMessage(
            role = MessageRole.ASSISTANT,
            parts = listOf(
                UIMessagePart.Text("let me check"),
                UIMessagePart.Tool(toolCallId = "t1", toolName = "memory_read", input = "{}"),
            ),
        )
        assertNull(withTool.compressionSummaryOrNull())
    }

    @Test
    fun createContextResolvesAssistantModelAndTools() = runBlocking<Unit> {
        val root = File("build/tmp/request-factory-test").getAbsoluteFile().apply { deleteRecursively(); mkdirs() }
        val paths = TempPaths(root)
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
        val db = AppDatabaseFactory.create(paths)
        val store = SettingsStore(paths, scope)
        store.awaitLoaded()

        val model = Model(modelId = "gpt-test", displayName = "Test", abilities = listOf(me.rerere.ai.provider.ModelAbility.TOOL))
        val provider = ProviderSetting.OpenAI(models = listOf(model))
        val assistant = Assistant(name = "test")
        store.update {
            it.copy(
                assistants = listOf(assistant),
                providers = listOf(provider),
                chatModelId = model.id,
            )
        }

        val filesManager = FilesManager(paths, FilesRepository(db.managedFileDao()), scope)
        val usageRecorder = UsageRecorder(db.usageRecordDao(), scope)
        val providerManager = ProviderManager(OkHttpClient(), paths.cacheDir, AccountCredentialProvider { _, _ -> error("not used") })
        val factory = ChatRequestFactory(
            paths = paths,
            providerManager = providerManager,
            usageRecorder = usageRecorder,
            chatToolFactory = ChatToolFactory(
                memoryRepository = MemoryRepository(db.memoryDao()),
                conversationRepository = ConversationRepository(
                    conversationDAO = db.conversationDao(),
                    messageNodeDAO = db.messageNodeDao(),
                    favoriteDAO = db.favoriteDao(),
                    database = db,
                    filesManager = filesManager,
                    messageFtsManager = MessageFtsManager(db),
                ),
                localTools = LocalTools(),
                mcpManager = McpManager(store, scope, filesManager),
                skillManager = SkillManager(paths, store),
            ),
            memoryRepository = MemoryRepository(db.memoryDao()),
            templateTransformer = TemplateTransformer(PebbleEngine.Builder().build(), store),
            ocrTransformer = OcrTransformer(store, usageRecorder, providerManager, paths),
            base64ImageTransformer = Base64ImageToLocalFileTransformer(filesManager),
            placeholderTransformer = PlaceholderTransformer(store),
        )

        val conversation = Conversation(assistantId = assistant.id, messageNodes = emptyList())
        val turn = factory.createContext(store.settingsFlow.value, conversation)
        assertEquals(assistant.id, turn.assistant.id)
        assertEquals(model.id, turn.model.id)
        // DataStore 序列化往返后不是同一实例，只能比值
        assertEquals(provider, turn.providerSetting)
        // 默认助手只开了 TimeInfo 本地工具
        assertEquals(listOf("get_time_info"), turn.tools.map { it.name })
        assertNotNull(turn.memories)
    }
}
