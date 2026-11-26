package me.rerere.rikkahub.data.db.fts

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/** 上游 FtsMatchQueryTest（simple_query/NEAR 版）的 trigram 等价替代 */
class FtsQueryTest {

    @Test
    fun `segments of three or more codepoints go to MATCH`() {
        val q = buildFtsQuery("人工智能")!!
        assertEquals("\"人工智能\"", q.match)
        assertEquals(emptyList<String>(), q.likeTerms)
    }

    @Test
    fun `short segments fall back to LIKE terms`() {
        val q = buildFtsQuery("数据")!!
        assertNull(q.match)
        assertEquals(listOf("数据"), q.likeTerms)

        val mixed = buildFtsQuery("GPT4大模型 ai")!!
        assertEquals("\"GPT4\" AND \"大模型\"", mixed.match)
        assertEquals(listOf("ai"), mixed.likeTerms)
    }

    @Test
    fun `segments are joined with AND and quotes are escaped`() {
        assertEquals("\"abc\" AND \"人工智\"", buildFtsQuery("abc 人工智")!!.match)
        // 引号夹在 CJK 中间时属于同一个非 ASCII 片段，转义为 FTS5 的 ""
        assertEquals("\"人\"\"工智\"", buildFtsQuery("人\"工智")!!.match)
    }

    @Test
    fun `surrogate pairs are counted as single codepoints`() {
        // 3 个 emoji（代理对）刚好够 trigram 建 token
        val q = buildFtsQuery("🙂🙂🙂")!!
        assertEquals("\"🙂🙂🙂\"", q.match)
        // 2 个 emoji 不够，退 LIKE
        assertEquals(listOf("🙂🙂"), buildFtsQuery("🙂🙂")!!.likeTerms)
    }

    @Test
    fun `returns null for blank keywords`() {
        assertNull(buildFtsQuery("   "))
        assertNull(buildFtsQuery(""))
    }
}
