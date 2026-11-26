package me.rerere.rikkahub.data.ai.transformers

import io.pebbletemplates.pebble.PebbleEngine
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.runBlocking
import me.rerere.ai.core.MessageRole
import me.rerere.ai.ui.UIMessage
import me.rerere.ai.ui.UIMessagePart
import me.rerere.rikkahub.data.db.AppDatabaseFactory
import me.rerere.rikkahub.data.datastore.Settings
import me.rerere.rikkahub.data.datastore.SettingsStore
import me.rerere.rikkahub.data.files.FileUtils
import me.rerere.rikkahub.data.files.FilesManager
import me.rerere.rikkahub.data.files.saveUploadText
import me.rerere.rikkahub.data.model.Assistant
import me.rerere.rikkahub.data.model.AssistantAffectScope
import me.rerere.rikkahub.data.model.AssistantRegex
import me.rerere.rikkahub.data.model.InjectionPosition
import me.rerere.rikkahub.data.model.PromptInjection
import me.rerere.rikkahub.data.paths.AppPaths
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import kotlin.uuid.Uuid

/** Windows 移植后转换器管线的行为：占位符、时间提醒、提示注入、think 标签、正则、模板、附件转文本、base64 落盘 */
class TransformersTest {

    private class TempPaths(root: File) : AppPaths {
        override val dataDir = File(root, "data").apply { mkdirs() }
        override val cacheDir = File(root, "cache").apply { mkdirs() }
        override val filesDir = File(root, "files").apply { mkdirs() }
    }

    private val root = File("build/tmp/transformers-test").getAbsoluteFile().apply { deleteRecursively(); mkdirs() }
    private val paths = TempPaths(root)
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)

    private fun newStore(): SettingsStore = SettingsStore(paths, scope)

    private fun ctx(
        settings: Settings = Settings(),
        assistant: Assistant = Assistant(),
    ) = TransformerContext(paths = paths, model = me.rerere.ai.provider.Model(), assistant = assistant, settings = settings)

    private fun UIMessage.text() = parts.filterIsInstance<UIMessagePart.Text>().joinToString("\n") { it.text }

    @Test
    fun placeholderTransformerReplacesBuiltinKeys() = runBlocking<Unit> {
        val store = newStore()
        store.awaitLoaded()
        store.update { it.copy(displaySetting = it.displaySetting.copy(userNickname = "小明")) }
        val transformer = PlaceholderTransformer(store)
        val assistant = Assistant(name = "卡芙卡")
        val model = me.rerere.ai.provider.Model(modelId = "gpt-4o", displayName = "GPT-4o")

        val (result) = transformer.transform(
            TransformerContext(paths = paths, model = model, assistant = assistant, settings = Settings()),
            listOf(UIMessage.user("你是{{char}}，我是{{nickname}}，模型 {{model_id}}/{{model_name}}，时区 {{timezone}}"))
        )
        val text = result.text()
        assertTrue(text, text.contains("你是卡芙卡，我是小明，模型 gpt-4o/GPT-4o"))
        assertTrue(text, !text.contains("{{"))
        assertTrue(text, !text.contains("}}"))
        // 双花括号也要能替换（新版模板写法）
        val (double) = transformer.transform(
            TransformerContext(paths = paths, model = model, assistant = assistant, settings = Settings()),
            listOf(UIMessage.user("{{cur_date}} 和 {{model_id}}"))
        )
        assertTrue(double.text(), !double.text().contains("cur_date"))
        assertTrue(double.text(), double.text().contains("gpt-4o"))
    }

    @Test
    fun timeReminderInjectsOnGap() = runBlocking<Unit> {
        val assistant = Assistant(enableTimeReminder = true, timeReminderIntervalMinutes = 1)
        val older = UIMessage.user("很久以前").copy(createdAt = kotlinx.datetime.LocalDateTime(2020, 1, 1, 0, 0))
        val now = UIMessage.user("现在").copy(createdAt = kotlinx.datetime.LocalDateTime(2020, 1, 2, 0, 0))

        // 关闭时原样返回
        val off = TimeReminderTransformer.transform(ctx(assistant = Assistant()), listOf(older, now))
        assertEquals(2, off.size)

        val result = TimeReminderTransformer.transform(ctx(assistant = assistant), listOf(older, now))
        // 第一条用户消息前注入开场提醒，第二条与上一条间隔超过 1 分钟再注入一条带 gap 的
        assertEquals(4, result.size)
        val reminder = result.first()
        assertTrue(reminder.isSynthetic)
        assertEquals(MessageRole.USER, reminder.role)
        assertTrue(reminder.text(), reminder.text().startsWith("<time_reminder>"))
        assertTrue("开场提醒不带 gap 文案", !reminder.text().contains("since last message"))
        val gapReminder = result[2]
        assertTrue(gapReminder.text(), gapReminder.text().contains("since last message"))
        assertEquals("很久以前", result[1].text())
        assertEquals("现在", result[3].text())

        // 间隔不足时只注入开场提醒
        val close = UIMessage.user("马上又发").copy(createdAt = kotlinx.datetime.LocalDateTime(2020, 1, 1, 0, 0, 30))
        val result2 = TimeReminderTransformer.transform(ctx(assistant = assistant), listOf(older, close))
        assertEquals(3, result2.size)
        assertEquals("马上又发", result2.last().text())
    }

    @Test
    fun promptInjectionAppliesByPosition() = runBlocking<Unit> {
        val injectionId = Uuid.random()
        val settings = Settings(
            modeInjections = listOf(
                PromptInjection.ModeInjection(
                    id = injectionId,
                    name = "系统后缀",
                    enabled = true,
                    position = InjectionPosition.AFTER_SYSTEM_PROMPT,
                    content = "注入到系统提示词之后",
                ),
                PromptInjection.ModeInjection(
                    id = Uuid.random(),
                    name = "未启用的",
                    enabled = false,
                    position = InjectionPosition.TOP_OF_CHAT,
                    content = "不该出现",
                ),
            ),
        )
        val assistant = Assistant(modeInjectionIds = setOf(injectionId))
        val messages = listOf(
            UIMessage.system("原始系统提示词"),
            UIMessage.user("你好"),
        )

        val result = PromptInjectionTransformer.transform(ctx(settings = settings, assistant = assistant), messages)
        assertEquals(2, result.size)
        assertEquals(MessageRole.SYSTEM, result.first().role)
        assertTrue(result.first().text(), result.first().text() == "原始系统提示词\n注入到系统提示词之后")
        assertTrue(result.none { it.text().contains("不该出现") })

        // 没有系统消息时注入会新建一条
        val noSystem = PromptInjectionTransformer.transform(
            ctx(settings = settings, assistant = assistant),
            listOf(UIMessage.user("你好")),
        )
        assertEquals(MessageRole.SYSTEM, noSystem.first().role)
        assertTrue(noSystem.first().isSynthetic)
    }

    @Test
    fun thinkTagTransformerExtractsReasoning() = runBlocking<Unit> {
        val streaming = listOf(UIMessage.assistant("<think>正在思考"))
        val visual = ThinkTagTransformer.visualTransform(ctx(), streaming)
        val reasoning = visual.single().parts.filterIsInstance<UIMessagePart.Reasoning>().single()
        assertEquals("正在思考", reasoning.reasoning)
        assertNull("流式未结束不该标记 finishedAt", reasoning.finishedAt)
        assertEquals("", visual.single().text())

        val finished = ThinkTagTransformer.onGenerationFinish(
            ctx(),
            listOf(UIMessage.assistant("<think>推导过程</think>最终答案")),
        )
        val msg = finished.single()
        assertEquals("推导过程", msg.parts.filterIsInstance<UIMessagePart.Reasoning>().single().reasoning)
        assertNotNull(msg.parts.filterIsInstance<UIMessagePart.Reasoning>().single().finishedAt)
        assertEquals("最终答案", msg.text())

        // 已有 reasoning part 的模型不重复处理
        val withReasoning = listOf(
            UIMessage(role = MessageRole.ASSISTANT, parts = listOf(UIMessagePart.Reasoning("原生思考"), UIMessagePart.Text("答案")))
        )
        val untouched = ThinkTagTransformer.onGenerationFinish(ctx(), withReasoning)
        assertEquals(withReasoning.single().parts.size, untouched.single().parts.size)
    }

    @Test
    fun regexOutputTransformerAppliesAssistantRegexes() = runBlocking<Unit> {
        val assistant = Assistant(
            regexes = listOf(
                AssistantRegex(
                    id = Uuid.random(),
                    findRegex = "喵",
                    replaceString = "meow",
                    affectingScope = setOf(AssistantAffectScope.ASSISTANT),
                )
            )
        )
        val result = RegexOutputTransformer.visualTransform(
            ctx(assistant = assistant),
            listOf(UIMessage.assistant("你好喵"), UIMessage.user("用户说喵")),
        )
        assertEquals("你好meow", result[0].text())
        assertEquals("用户说喵", result[1].text())
    }

    @Test
    fun templateTransformerRendersAssistantTemplate() = runBlocking<Unit> {
        val store = newStore()
        store.awaitLoaded()
        val assistant = Assistant(messageTemplate = "今天{{ date }}，问题是：{{ message }}")
        store.update { s -> s.copy(assistants = listOf(assistant)) }

        val engine = PebbleEngine.Builder()
            .loader(AssistantTemplateLoader(store))
            .autoEscaping(false)
            .build()
        val transformer = TemplateTransformer(engine, store)
        val result = transformer.transform(
            TransformerContext(paths, me.rerere.ai.provider.Model(), assistant, Settings()),
            listOf(UIMessage.user("你好")),
        )
        val text = result.single().text()
        assertTrue(text, text.startsWith("今天"))
        assertTrue(text, text.endsWith("问题是：你好"))

        // 合成消息不套模板
        val synthetic = transformer.transform(
            TransformerContext(paths, me.rerere.ai.provider.Model(), assistant, Settings()),
            listOf(UIMessage.user("你好").copy(isSynthetic = true)),
        )
        assertEquals("你好", synthetic.single().text())
    }

    @Test
    fun documentAsPromptTransformerReadsLocalFiles() = runBlocking<Unit> {
        val dir = File(paths.filesDir, "upload").apply { mkdirs() }
        val md = File(dir, "note.md").apply { writeText("# 标题\n正文内容") }
        val missing = UIMessagePart.Document(url = FileUtils.toFileUrl(File(dir, "nope.pdf")), fileName = "nope.pdf", mime = "application/pdf")

        val messages = listOf(
            UIMessage(role = MessageRole.USER, parts = listOf(UIMessagePart.Text("看一下"), UIMessagePart.Document(url = FileUtils.toFileUrl(md), fileName = "note.md", mime = "text/markdown"), missing))
        )
        val result = DocumentAsPromptTransformer.transform(ctx(), messages)
        val parts = result.single().parts.filterIsInstance<UIMessagePart.Text>().map { it.text }
        val attached = parts.first { it.contains("name=\"note.md\"") }
        assertTrue(attached, attached.contains("# 标题"))
        assertTrue(attached, attached.contains(md.absolutePath))
        // 读不到的附件不给路径，只报错
        val missingBlock = parts.first { it.contains("name=\"nope.pdf\"") }
        assertTrue(missingBlock, missingBlock.contains("[ERROR, file not found: nope.pdf]"))
        assertFalse("不该给不存在的路径", missingBlock.contains("path="))
        // 原文本部分仍保留
        assertTrue(parts.any { it == "看一下" })
    }

    @Test
    fun base64ImageToLocalFileWritesManagedFile() = runBlocking<Unit> {
        val db = AppDatabaseFactory.create(paths)
        try {
            val filesManager = FilesManager(paths, me.rerere.rikkahub.data.repository.FilesRepository(db.managedFileDao()), scope)
            val transformer = Base64ImageToLocalFileTransformer(filesManager)
            // 1x1 PNG
            val png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg=="
            val input = UIMessage.assistant("图").copy(parts = listOf(UIMessagePart.Text("图"), UIMessagePart.Image("data:image/png;base64,$png")))
            val result = transformer.onGenerationFinish(ctx(), listOf(input)).single()
            val image = result.parts.filterIsInstance<UIMessagePart.Image>().single()
            assertTrue(image.url, image.url.startsWith("file:///"))
            val file = FileUtils.urlToFile(image.url)!!
            assertTrue("文件应落盘: ${file.absolutePath}", file.isFile)
            assertEquals(png, java.util.Base64.getEncoder().encodeToString(file.readBytes()))
            assertEquals(1, filesManager.list().size)
        } finally {
            db.close()
        }
    }
}
