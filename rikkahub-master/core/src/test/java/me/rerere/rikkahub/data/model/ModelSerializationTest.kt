package me.rerere.rikkahub.data.model

import kotlinx.serialization.decodeFromString
import kotlinx.serialization.encodeToString
import me.rerere.ai.ui.UIMessage
import me.rerere.ai.ui.UIMessagePart
import me.rerere.rikkahub.utils.JsonInstant
import org.junit.Assert.assertEquals
import org.junit.Test
import kotlin.uuid.Uuid

/** 数据层持久化就靠这些 @Serializable 的 JSON 往返（nodes 列等），先做冒烟锁住行为 */
class ModelSerializationTest {

    @Test
    fun messageNodeRoundTrip() {
        val nodes = listOf(
            MessageNode.of(UIMessage.user("你好 世界")),
            MessageNode.of(UIMessage.assistant("回复")).let {
                it.copy(messages = it.messages + UIMessage.assistant("分支2"), selectIndex = 1)
            },
        )
        val json = JsonInstant.encodeToString(nodes)
        val decoded = JsonInstant.decodeFromString<List<MessageNode>>(json)
        assertEquals(nodes, decoded)
        assertEquals("分支2", decoded[1].currentMessage.toText())
    }

    @Test
    fun conversationRoundTripAndFilesAsStrings() {
        val conversation = Conversation(
            assistantId = Uuid.random(),
            messageNodes = listOf(
                MessageNode.of(
                    UIMessage(
                        role = me.rerere.ai.core.MessageRole.USER,
                        parts = listOf(
                            UIMessagePart.Text("带附件"),
                            UIMessagePart.Document(url = "file:///c:/data/a.pdf", fileName = "a.pdf"),
                        ),
                    )
                )
            ),
        )
        val json = JsonInstant.encodeToString(conversation)
        val decoded = JsonInstant.decodeFromString<Conversation>(json)
        assertEquals(conversation, decoded)
        // Windows 移植：files 从 List<Uri> 改为 file:// URL 字符串列表
        assertEquals(listOf("file:///c:/data/a.pdf"), conversation.files)
    }

    @Test
    fun assistantRoundTrip() {
        val assistant = Assistant(name = "默认助手")
        val json = JsonInstant.encodeToString(assistant)
        val decoded = JsonInstant.decodeFromString<Assistant>(json)
        assertEquals(assistant, decoded)
    }

    @Test
    fun profilePathMatchesMigrationConstant() {
        // Migration_27_28 内联的 PROFILE_PATH 必须与这里一致
        assertEquals("/profile.md", MemoryFile.PROFILE_PATH)
    }
}

private fun UIMessage.toText(): String =
    parts.filterIsInstance<UIMessagePart.Text>().joinToString("\n") { it.text }
