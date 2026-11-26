package probe

import androidx.room3.useWriterConnection
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Test
import java.io.File

class ProbeTest {
    private suspend fun ftsProbe(
        db: probe.ProbeDb,
        table: String,
        tokenizer: String,
        needle: String,
    ): String? = db.useWriterConnection { tx ->
        tx.usePrepared("CREATE VIRTUAL TABLE IF NOT EXISTS $table USING fts5(t, tokenize='$tokenizer')") {
            it.step()
        }
        tx.usePrepared("INSERT INTO $table(t) VALUES (?)") { s ->
            s.bindText(1, "人工智能 测试数据库")
            s.step()
        }
        tx.usePrepared("SELECT t FROM $table WHERE $table MATCH ?") { s ->
            s.bindText(1, needle)
            if (s.step()) s.getText(0) else null
        }
    }

    @Test
    fun crudAndFts5() = runBlocking<Unit> {
        val dbFile = File("build/tmp/probe.db").apply {
            parentFile!!.mkdirs()
            delete()
        }
        val db = DbProvider.create(dbFile.absolutePath)
        try {
            db.dao().upsert(Item("1", "你好世界 hello"))
            assertEquals("你好世界 hello", db.dao().text("1"))

            // unicode61：CJK 整段成 token，精确短语可中，子串不行
            val u61Exact = ftsProbe(db, "ft_u61", "unicode61", "\"人工智能\"")
            assertNotNull("unicode61 exact-phrase should match", u61Exact)
            val u61Partial = ftsProbe(db, "ft_u61b", "unicode61", "人工智")
            println("u61 partial '人工智' -> $u61Partial")

            // trigram：子串匹配，CJK 友好（SQLite >= 3.34 内置）
            val triPartial = ftsProbe(db, "ft_tri", "trigram", "人工智")
            println("tri partial '人工智' -> $triPartial")
            assertNotNull("trigram substring should match", triPartial)

            val triCnEn = ftsProbe(db, "ft_tri", "trigram", "数据")
            println("tri 2-char '数据' -> $triCnEn")
        } finally {
            db.close()
        }
    }
}
