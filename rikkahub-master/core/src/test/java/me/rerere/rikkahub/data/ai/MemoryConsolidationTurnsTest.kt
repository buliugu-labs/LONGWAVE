package me.rerere.rikkahub.data.ai

import kotlinx.datetime.LocalDateTime
import kotlinx.datetime.toInstant
import kotlinx.coroutines.runBlocking
import me.rerere.ai.core.MessageRole
import me.rerere.ai.ui.UIMessage
import me.rerere.ai.ui.UIMessagePart
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import kotlin.uuid.Uuid

/** MemoryConsolidator 的纯函数部分：切轮、进度推进、候选收集 */
class MemoryConsolidationTurnsTest {

    private fun user(text: String, minute: Int): UIMessage =
        UIMessage(role = MessageRole.USER, parts = listOf(UIMessagePart.Text(text)), createdAt = LocalDateTime(2026, 11, 1, 0, minute))

    private fun assistant(text: String, minute: Int): UIMessage =
        UIMessage(role = MessageRole.ASSISTANT, parts = listOf(UIMessagePart.Text(text)), createdAt = LocalDateTime(2026, 11, 1, 0, minute))

    private fun ms(minute: Int): Long = LocalDateTime(2026, 11, 1, 0, minute).toInstant(kotlinx.datetime.TimeZone.currentSystemDefault()).toEpochMilliseconds()

    @Test
    fun initialProgressOnlyLooksBackLastTurns() {
        // 20 轮，只回看最近 12 轮：起点是第 9 轮（下标 8）的用户消息时间减 1
        val messages = (0 until 20).flatMap { i -> listOf(user("q$i", i * 2), assistant("a$i", i * 2 + 1)) }
        assertEquals(ms(16) - 1, initialMemoryProgress(messages))

        // 空历史 → 0
        assertEquals(0, initialMemoryProgress(emptyList()))
    }

    @Test
    fun pendingTurnsSkipsUnfinishedLastTurnAndStaleOnes() {
        val messages = listOf(
            user("q1", 0), assistant("a1", 0),
            user("q2", 1), assistant("a2", 1),
            user("q3", 2), // 最后一轮没有回复，不算结束
        )
        val pending = pendingMemoryTurns(
            messages = messages,
            updatedAt = ms(3),
            consolidatedAt = ms(0) - 1, // q1 之后都待整理
        )
        assertEquals(2, pending.totalTurns)
        assertEquals(listOf("q1", "q2"), pending.turns.map { it.userMessage.toText() })
        // 进度停在未结束的最后一轮之前
        assertEquals(ms(2) - 1, pending.consolidatedThrough)

        // 全部整理过了：没有待整理轮次，但进度仍然推进到对话末尾
        val done = pendingMemoryTurns(messages, updatedAt = ms(5), consolidatedAt = ms(5))
        assertTrue(done.turns.isEmpty())
        assertEquals(0, done.totalTurns)
        assertNull(done.consolidatedThrough)
    }

    @Test
    fun pendingTurnsBatchKeepsProgressBehindUnsentTurns() {
        // 14 轮全在新进度之后：一次只交给模型 12 轮，进度停在第 13 轮之前
        val messages = (0 until 14).flatMap { i -> listOf(user("q$i", i), assistant("a$i", i)) }
        val pending = pendingMemoryTurns(messages, updatedAt = ms(14), consolidatedAt = -1)
        assertEquals(14, pending.totalTurns)
        assertEquals(12, pending.turns.size)
        assertEquals(ms(12) - 1, pending.consolidatedThrough)
    }

    @Test
    fun turnsWithoutUserTextAndCheckpointsAreIgnored() {
        val imageOnly = UIMessage(
            role = MessageRole.USER,
            parts = listOf(UIMessagePart.Image(url = "file:///x.png")),
            createdAt = LocalDateTime(2026, 11, 1, 0, 5),
        )
        val messages = listOf(
            user("q1", 0),
            assistant("summary", 1).copy(isContextCheckpoint = true),
            imageOnly,
            assistant("seen", 1),
            user("q2", 2), assistant("a2", 2),
        )
        // q1 已整理过：检查点不成轮，纯图片轮没有用户文字不进 pending
        val pending = pendingMemoryTurns(messages, updatedAt = ms(6), consolidatedAt = ms(1))
        assertEquals(1, pending.totalTurns)
        assertEquals("q2", pending.turns.single().userMessage.toText())
    }

    @Test
    fun collectPendingCountsOnlyConfirmed() = runBlocking {
        // a 无待整理、d 排在截断之后：只有 b、c 进结果
        val found = collectPending(listOf("a", "b", "c", "d"), limit = 2) { id ->
            if (id == "a" || id == "d") null
            else PendingMemoryConversation(conversationId = Uuid.random(), memoryId = "m", turns = 1, automatic = true)
        }
        assertEquals(2, found.size)
    }
}
