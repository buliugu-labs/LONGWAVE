package me.rerere.rikkahub.data.db.fts

import kotlinx.coroutines.runBlocking
import me.rerere.rikkahub.data.db.AppDatabaseFactory
import me.rerere.rikkahub.data.db.entity.ConversationEntity
import me.rerere.rikkahub.data.paths.AppPaths
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

class MessageFtsManagerTest {
    private class TempPaths(root: File) : AppPaths {
        override val dataDir = File(root, "data").apply { mkdirs() }
        override val cacheDir = File(root, "cache").apply { mkdirs() }
        override val filesDir = File(root, "files").apply { mkdirs() }
    }

    @Test
    fun indexSearchAndDelete() = runBlocking<Unit> {
        val root = File("build/tmp/fts-test").apply { deleteRecursively(); mkdirs() }
        val db = AppDatabaseFactory.create(TempPaths(root))
        try {
            val fts = MessageFtsManager(db)

            // 搜索结果 JOIN conversationentity，先插会话提供标题/更新时间
            db.conversationDao().insert(
                ConversationEntity(
                    id = "c1", assistantId = "a1", title = "测试会话", nodes = "[]",
                    createAt = 1000L, updateAt = 2000L, chatSuggestions = "[]", isPinned = false,
                )
            )
            db.conversationDao().insert(
                ConversationEntity(
                    id = "c2", assistantId = "a2", title = "另一个会话", nodes = "[]",
                    createAt = 1000L, updateAt = 3000L, chatSuggestions = "[]", isPinned = false,
                )
            )

            fts.indexMessages(
                "c1",
                listOf(
                    FtsIndexedMessage("n1", "m1", "人工智能 简介，测试数据库。Hello World"),
                    FtsIndexedMessage("n1", "m2", "第二条消息，与 trigram 索引无关"),
                )
            )
            fts.indexMessages(
                "c2",
                listOf(FtsIndexedMessage("n2", "m3", "人工智能也在别的会话里出现")),
            )

            // 中文子串（≥3 字走 MATCH + snippet 高亮）
            val hits = fts.search("人工智")
            assertEquals("两个会话都该命中", 2, hits.size)
            val c1hit = hits.first { it.conversationId == "c1" }
            assertEquals("m1", c1hit.messageId)
            assertEquals("测试会话", c1hit.title)
            assertEquals(2000L, c1hit.updateAt.toEpochMilli())
            assertTrue("snippet 应带高亮: ${c1hit.snippet}", c1hit.snippet.contains("[人工智]"))

            // 2 字短词退化为 LIKE
            val short = fts.search("数据")
            assertEquals(1, short.size)
            assertEquals("m1", short.first().messageId)

            // ASCII 大小写不敏感
            val ascii = fts.search("HELLO")
            assertEquals(1, ascii.size)
            assertEquals("m1", ascii.first().messageId)

            // 助手过滤
            val filtered = fts.search("人工智", assistantIds = listOf("a2"))
            assertEquals(1, filtered.size)
            assertEquals("c2", filtered.first().conversationId)

            // 增量更新：m1 内容变了要重索引，m2 被删
            fts.indexMessages("c1", listOf(FtsIndexedMessage("n1", "m1", "改过的内容 quantum")))
            assertTrue("旧内容应查不到", fts.search("测试数据库").isEmpty())
            assertEquals(1, fts.search("quantum").size)
            assertTrue("已删除消息不应残留", fts.search("trigram").isEmpty())
            // c2 不受影响
            assertEquals(1, fts.search("也在别的").size)

            // 按会话删除
            fts.deleteConversation("c2")
            assertEquals(0, fts.search("也在别的").size)
            assertEquals(1, fts.search("quantum").size)

            fts.deleteAll()
            assertTrue(fts.search("quantum").isEmpty())
        } finally {
            db.close()
        }
    }
}
