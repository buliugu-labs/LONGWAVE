package me.rerere.rikkahub.data.db

import androidx.room3.Room
import androidx.room3.useWriterConnection
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import me.rerere.rikkahub.data.db.entity.ConversationEntity
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

class AppDatabaseSmokeTest {
    @Test
    fun createAndUseDatabase() = runBlocking<Unit> {
        val dbFile = File("build/tmp/smoke.db").apply {
            parentFile!!.mkdirs()
            delete()
        }
        val db = Room.databaseBuilder<AppDatabase>(dbFile.absolutePath)
            .setDriver(androidx.sqlite.driver.bundled.BundledSQLiteDriver())
            .setJournalMode(androidx.room3.RoomDatabase.JournalMode.WRITE_AHEAD_LOGGING)
            .build()
        try {
            val dao = db.conversationDao()
            dao.insert(
                ConversationEntity(
                    id = "c1",
                    assistantId = "a1",
                    title = "你好",
                    nodes = "[]",
                    createAt = 1L,
                    updateAt = 1L,
                    chatSuggestions = "[]",
                    isPinned = false,
                )
            )
            val list = dao.getAll().first()
            assertEquals(1, list.size)
            assertEquals("你好", list[0].title)

            // FTS5 + trigram（二期 MessageFtsManager 的运行时前提）
            db.useWriterConnection { tx ->
                tx.usePrepared("CREATE VIRTUAL TABLE IF NOT EXISTS ft_probe USING fts5(t, tokenize='trigram')") {
                    it.step()
                }
                tx.usePrepared("INSERT INTO ft_probe(t) VALUES (?)") { s ->
                    s.bindText(1, "人工智能 测试数据库")
                    s.step()
                }
                val hit = tx.usePrepared("SELECT t FROM ft_probe WHERE ft_probe MATCH ?") { s ->
                    s.bindText(1, "人工智")
                    if (s.step()) s.getText(0) else null
                }
                assertTrue("trigram FTS5 should match", hit != null)
            }
        } finally {
            db.close()
        }
    }
}
