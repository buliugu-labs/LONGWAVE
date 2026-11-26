package me.rerere.rikkahub.data.repository

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeoutOrNull
import me.rerere.ai.ui.UIMessage
import me.rerere.ai.ui.UIMessagePart
import me.rerere.rikkahub.data.db.AppDatabaseFactory
import me.rerere.rikkahub.data.db.fts.MessageFtsManager
import me.rerere.rikkahub.data.files.FileFolders
import me.rerere.rikkahub.data.files.FileUtils
import me.rerere.rikkahub.data.files.FilesManager
import me.rerere.rikkahub.data.files.saveUploadText
import me.rerere.rikkahub.data.model.Conversation
import me.rerere.rikkahub.data.model.MessageNode
import me.rerere.rikkahub.data.paths.AppPaths
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import kotlin.uuid.Uuid

/** ConversationRepository + FilesManager + FTS 的端到端集成测试 */
class ConversationRepositoryTest {
    private class TempPaths(root: File) : AppPaths {
        override val dataDir = File(root, "data").apply { mkdirs() }
        override val cacheDir = File(root, "cache").apply { mkdirs() }
        override val filesDir = File(root, "files").apply { mkdirs() }
    }

    @Test
    fun conversationCrudPagingSearchAndFiles() = runBlocking<Unit> {
        val root = File("build/tmp/repo-test").getAbsoluteFile().apply { deleteRecursively(); mkdirs() }
        val paths = TempPaths(root)
        val db = AppDatabaseFactory.create(paths)
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
        try {
            val filesRepository = FilesRepository(db.managedFileDao())
            val filesManager = FilesManager(paths, filesRepository, scope)
            val repo = ConversationRepository(
                conversationDAO = db.conversationDao(),
                messageNodeDAO = db.messageNodeDao(),
                favoriteDAO = db.favoriteDao(),
                database = db,
                filesManager = filesManager,
                messageFtsManager = MessageFtsManager(db),
            )
            val assistantId = Uuid.random()

            // 附件走 FilesManager：saveUploadFromBytes -> tracked entity -> Document part 引用 file URL
            val doc = filesManager.saveUploadBytesHelper("附件内容 测试")
            val conversation = Conversation(
                assistantId = assistantId,
                title = "测试会话",
                messageNodes = listOf(
                    MessageNode.of(
                        UIMessage(
                            role = me.rerere.ai.core.MessageRole.USER,
                            parts = listOf(
                                UIMessagePart.Text("人工智能 附件引用"),
                                UIMessagePart.Document(url = doc.first, fileName = doc.second, mime = "text/plain"),
                            ),
                        )
                    ),
                    MessageNode.of(UIMessage.assistant("回复一")).let {
                        it.copy(messages = it.messages + UIMessage.assistant("回复二"), selectIndex = 1)
                    },
                ),
            )

            repo.insertConversation(conversation)

            // 读回：节点、分支、files 字符串
            val loaded = repo.getConversationById(conversation.id)
            assertNotNull(loaded)
            assertEquals(2, loaded!!.messageNodes.size)
            assertEquals(1, loaded.messageNodes[1].selectIndex)
            assertEquals("回复二", loaded.messageNodes[1].messages[1].toText())
            assertEquals(listOf(doc.first), loaded.files)

            // FTS：保存时自动索引，中文子串可搜
            val hits = repo.searchMessages("人工智能")
            assertEquals(1, hits.size)
            assertEquals(conversation.id.toString(), hits[0].conversationId)

            // hasFileReference 用 JSON 编码后的 URL 做 LIKE
            assertTrue(repo.hasFileReference(doc.first))
            assertFalse(repo.hasFileReference("file:///nope"))

            // updateConversation：替换节点后旧内容从 FTS 消失
            repo.updateConversation(
                conversation.copy(
                    title = "改过的标题",
                    messageNodes = listOf(MessageNode.of(UIMessage.user("量子 新内容"))),
                )
            )
            assertTrue("旧内容应查不到", repo.searchMessages("人工智能").isEmpty())
            assertEquals(1, repo.searchMessages("量子").size)
            assertEquals("改过的标题", repo.getConversationById(conversation.id)!!.title)

            // 分页：再插 5 个会话，共 6 个，按 limit=2 翻完
            repeat(5) { i ->
                repo.insertConversation(
                    Conversation(
                        assistantId = assistantId,
                        title = "会话 $i",
                        messageNodes = listOf(MessageNode.of(UIMessage.user("内容 $i"))),
                    )
                )
            }
            assertEquals(6, repo.countConversations())
            var offset = 0
            var collected = 0
            while (true) {
                val page = repo.getUnfiledConversationsOfAssistantPage(assistantId, offset, 2)
                assertEquals("非最后一页应满 2 条", if (collected + 2 < 6) 2 else page.items.size, page.items.size)
                collected += page.items.size
                offset = page.nextOffset ?: break
            }
            assertEquals("6 条按 2 条/页翻完", 6, collected)

            // 标题搜索分页
            val searchPage = repo.searchConversationsOfAssistantPage(assistantId, "会话 3", 0, 10)
            assertEquals(1, searchPage.items.size)
            assertEquals("会话 3", searchPage.items[0].title)

            // 删除会话：FTS 清理 + 附件文件与登记记录删除
            repo.deleteConversation(loaded)
            assertTrue(repo.searchMessages("量子").isEmpty())
            assertNull(repo.getConversationById(conversation.id))
            val docFile = File(java.net.URI(doc.first))
            assertTrue("附件文件应被删除", !docFile.exists())
            val tracked = withTimeoutOrNull(5_000) {
                while (filesRepository.getByPath("${FileFolders.UPLOAD}/${docFile.name}") != null) delay(20)
                true
            } == true
            assertTrue("附件登记记录应被异步清掉", tracked)
        } finally {
            db.close()
        }
    }

    private var callCounter = 0
    private fun FilesManager.saveUploadBytesHelper(text: String): Pair<String, String> {
        val saved = runBlocking {
            saveUploadText(text = text, displayName = "doc-${callCounter++}.txt")
        }
        val file = getFile(saved)
        return FileUtils.toFileUrl(file) to saved.displayName
    }

    private fun UIMessage.toText(): String =
        parts.filterIsInstance<UIMessagePart.Text>().joinToString("\n") { it.text }
}
