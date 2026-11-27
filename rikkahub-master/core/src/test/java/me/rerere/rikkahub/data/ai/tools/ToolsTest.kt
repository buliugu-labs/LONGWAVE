package me.rerere.rikkahub.data.ai.tools

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.runBlocking
import me.rerere.ai.provider.Model
import me.rerere.rikkahub.data.ai.mcp.McpManager
import me.rerere.rikkahub.data.ai.tools.local.LocalTools
import me.rerere.rikkahub.data.ai.tools.local.evaluateJavascript
import me.rerere.rikkahub.data.datastore.SettingsStore
import me.rerere.rikkahub.data.db.AppDatabaseFactory
import me.rerere.rikkahub.data.files.FilesManager
import me.rerere.rikkahub.data.repository.FilesRepository
import me.rerere.rikkahub.data.model.Assistant
import me.rerere.rikkahub.data.db.fts.MessageFtsManager
import me.rerere.rikkahub.data.paths.AppPaths
import me.rerere.rikkahub.data.repository.ConversationRepository
import me.rerere.rikkahub.data.repository.MemoryRepository
import me.rerere.rikkahub.data.repository.MemoryWriteResult
import me.rerere.rikkahub.data.skills.SkillManager
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import kotlin.uuid.Uuid

/** Windows 移植后的工具层：记忆防护、文本替换、QuickJS、ChatToolFactory 组装 */
class ToolsTest {

    private class TempPaths(root: File) : AppPaths {
        override val dataDir = File(root, "data").apply { mkdirs() }
        override val cacheDir = File(root, "cache").apply { mkdirs() }
        override val filesDir = File(root, "files").apply { mkdirs() }
    }

    @Test
    fun memoryContentGuardBlocksSensitiveNumbers() {
        // 11010519491231002X 是文档示例号段，校验位为 X
        assertNotNull(findForbiddenMemoryContent("我的身份证是 11010519491231002X 请记下"))
        assertEquals("a social security number", findForbiddenMemoryContent("SSN 123-45-6789"))
        // 4111 1111 1111 1111 通过 Luhn
        assertEquals("a bank card number", findForbiddenMemoryContent("card: 4111 1111 1111 1111"))
        assertNull(findForbiddenMemoryContent("用户喜欢猫，生日是 3 月 5 日"))
        // 15 位以内随机数字不该误伤
        assertNull(findForbiddenMemoryContent("订单号 123456789012345"))
    }

    @Test
    fun replaceTextFallsBackThroughStrategies() {
        val content = "fun main() {\n    println(\"a\")\n}\n"
        // exact
        val exact = replaceText(content, "println(\"a\")", "println(\"b\")", replaceAll = false)
        assertEquals("exact", exact.strategy)
        assertTrue("println(\"b\")" in exact.updated)

        // line_trimmed: 逐行 trim 才命中（非子串关系），new_text 以 old 缩进开头则按匹配处缩进重排
        val indented = "zero\n    one\n    two\n"
        val trimmed = replaceText(indented, "  one\n  two", "  c\n  d", replaceAll = false)
        assertEquals("line_trimmed", trimmed.strategy)
        assertTrue(trimmed.updated, "    c\n    d" in trimmed.updated)

        // block_anchor: 中间行有差异时靠首尾行锚定
        val blocky = "alpha\nbeta\ngamma\n"
        val anchored = replaceText(blocky, "alpha\nBETA\ngamma", "replaced", replaceAll = false)
        assertEquals("block_anchor", anchored.strategy)
        assertEquals("replaced", anchored.updated.trim())

        // 多匹配且不 replaceAll 时必须报错而不是猜
        val dup = "x\ny\nx\n"
        val error = runCatching { replaceText(dup, "x", "z", replaceAll = false) }.exceptionOrNull()
        assertTrue(error is IllegalArgumentException)
        val all = replaceText(dup, "x", "z", replaceAll = true)
        assertEquals(2, all.replacements)
        assertEquals("z\ny\nz\n", all.updated)
    }

    @Test
    fun quickJsEvaluatesAndCapturesLogs() = runBlocking {
        val payload = evaluateJavascript("console.log('hello'); const x = 5; x * 2")
        assertTrue(payload, "hello" in payload)
        assertTrue(payload, "10" in payload)
        val timeout = evaluateJavascript("while (true) {}", timeoutMillis = 1_000)
        assertTrue(timeout, "timed out" in timeout)
    }

    @Test
    fun memoryToolsRoundTripWithGuardAndConflict() = runBlocking<Unit> {
        val root = File("build/tmp/tools-test").getAbsoluteFile().apply { deleteRecursively(); mkdirs() }
        val paths = TempPaths(root)
        val db = AppDatabaseFactory.create(paths)
        val repository = MemoryRepository(db.memoryDao())
        val assistantId = "mem-1"

        val write = repository.writeFile(assistantId, "/topics/food.md", "likes ramen", MemoryRepository.NEW_FILE_VERSION)
        val success = write as MemoryWriteResult.Success
        val file = requireNotNull(success.file)
        val version = file.version

        val read = requireNotNull(repository.getFile(assistantId, "/topics/food.md"))
        assertEquals("likes ramen", read.content)

        // 版本冲突带当前内容
        val conflict = repository.writeFile(assistantId, "/topics/food.md", "stale", "wrong-version")
        assertTrue(conflict is MemoryWriteResult.Conflict)
        requireNotNull((conflict as MemoryWriteResult.Conflict).current)

        // 刷新后成功覆写
        val fresh = repository.writeFile(assistantId, "/topics/food.md", "likes ramen and sushi", version)
        assertTrue(fresh is MemoryWriteResult.Success)

        // 敏感内容被 Luhn 校验拦住（卡号 4111 1111 1111 1111）
        val rejected = repository.writeFile(
            assistantId, "/topics/card.md",
            "my card 4111 1111 1111 1111",
            MemoryRepository.NEW_FILE_VERSION,
        )
        // repository 本身不拦截，拦截发生在工具层 guarded()，这里验证 guard 命中
        assertTrue(rejected is MemoryWriteResult.Success)
        assertEquals(
            "a bank card number",
            findForbiddenMemoryContent("my card 4111 1111 1111 1111"),
        )
    }

    @Test
    fun chatToolFactoryAssemblesEnabledTools() = runBlocking<Unit> {
        val root = File("build/tmp/factory-test").getAbsoluteFile().apply { deleteRecursively(); mkdirs() }
        val paths = TempPaths(root)
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
        val db = AppDatabaseFactory.create(paths)
        val store = SettingsStore(paths, scope)
        store.awaitLoaded()
        val filesManager = FilesManager(paths, FilesRepository(db.managedFileDao()), scope)
        val conversationRepo = ConversationRepository(
            conversationDAO = db.conversationDao(),
            messageNodeDAO = db.messageNodeDao(),
            favoriteDAO = db.favoriteDao(),
            database = db,
            filesManager = filesManager,
            messageFtsManager = MessageFtsManager(db),
        )
        val factory = ChatToolFactory(
            memoryRepository = MemoryRepository(db.memoryDao()),
            conversationRepository = conversationRepo,
            localTools = LocalTools(),
            mcpManager = McpManager(store, scope, filesManager),
            skillManager = SkillManager(paths, store),
        )

        val assistant = Assistant(
            enableMemory = true,
            enableRecentChatsReference = true,
            localTools = listOf(
                me.rerere.rikkahub.data.ai.tools.local.LocalToolOption.TimeInfo,
                me.rerere.rikkahub.data.ai.tools.local.LocalToolOption.AskUser,
                me.rerere.rikkahub.data.ai.tools.local.LocalToolOption.ChartDisplay,
            ),
        )
        val tools = factory.createTools(
            settings = store.settingsFlow.value,
            assistant = assistant,
            model = Model(),
            conversationId = Uuid.random(),
        )
        val names = tools.map { it.name }
        assertEquals(
            listOf(
                MemoryToolNames.READ, MemoryToolNames.WRITE, MemoryToolNames.STR_REPLACE,
                MemoryToolNames.APPEND, MemoryToolNames.DELETE, MemoryToolNames.LIST,
                "get_time_info", "chart_display", "ask_user",
                "recent_chats", "conversation_search",
            ).sorted(),
            names.sorted(),
        )
    }
}
