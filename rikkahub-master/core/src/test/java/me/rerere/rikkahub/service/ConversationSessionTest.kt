package me.rerere.rikkahub.service

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import me.rerere.ai.ui.UIMessage
import me.rerere.ai.ui.UIMessagePart
import me.rerere.rikkahub.data.model.Conversation
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import kotlin.uuid.Uuid

/** ConversationSession / ConversationInbox / ConversationSessionManager 的内存态与落库语义 */
class ConversationSessionTest {

    private class RecordingStore : ConversationStore {
        val writes = mutableListOf<Pair<Conversation?, Conversation>>()
        var prepareCalls = 0

        /** 落库前把标题补上，用来验证 prepareWrite 的结果会写回内存 */
        override suspend fun prepareWrite(): (Conversation) -> Conversation {
            prepareCalls += 1
            return { c -> if (c.title == "待补全") c.copy(title = "已补全") else c }
        }

        override suspend fun write(previous: Conversation?, current: Conversation) {
            writes += previous to current
        }
    }

    private fun conversation(title: String = "") = Conversation(
        assistantId = Uuid.random(),
        title = title,
        messageNodes = emptyList(),
    )

    private fun session(store: RecordingStore, initial: Conversation = conversation()) =
        ConversationSession(
            id = initial.id,
            initial = initial,
            scope = CoroutineScope(SupervisorJob() + Dispatchers.Default),
            store = store,
            onIdle = {},
        )

    @Test
    fun flushWritesOnceAndSkipsCleanDrafts() = runBlocking<Unit> {
        val store = RecordingStore()
        val initial = conversation()
        val session = session(store, initial)
        session.initialize(load = { null }, create = { initial })

        // 没内容的新会话不落库，也不提前固定配置
        session.flush()
        assertTrue(store.writes.isEmpty())
        assertFalse(session.existsInDatabase)

        session.update { it.copy(messageNodes = it.messageNodes + me.rerere.rikkahub.data.model.MessageNode.of(UIMessage.user("你好"))) }
        session.flush()
        assertEquals(1, store.writes.size)
        assertTrue(session.existsInDatabase)
        assertNull("首次落库时 previous 应为 null", store.writes.single().first)

        // 状态没变，不再重复写
        session.flush()
        assertEquals(1, store.writes.size)

        // prepareWrite 的补全结果写回内存
        session.update { it.copy(title = "待补全") }
        val flushed = session.flush()
        assertEquals("已补全", flushed.title)
        assertEquals("已补全", session.state.value.title)
        assertEquals(2, store.writes.size)
        // 第二次落库的 previous 应当是第一次落库的那份状态
        assertEquals(store.writes[0].second, store.writes[1].first)
    }

    @Test
    fun draftUpdateOnlyForUnpersistedAndMetadataPersistsColumns() = runBlocking<Unit> {
        val store = RecordingStore()
        val initial = conversation()
        val session = session(store, initial)
        session.initialize(load = { null }, create = { initial })

        assertTrue(session.updateDraft { it.copy(title = "草稿") })
        assertEquals("草稿", session.state.value.title)
        assertTrue("草稿只改内存", store.writes.isEmpty())

        session.flush()
        assertTrue(session.updateDraft { it.copy(title = "不该生效") } == false)
        assertEquals("草稿", session.state.value.title)

        // 元数据：改内存 + 按列落库，不整份重写
        var persistedTitle: String? = null
        val beforeWrites = store.writes.size
        val ok = session.updateMetadata(
            transform = { it.copy(title = "改过的标题") },
            persist = { c -> persistedTitle = c.title },
        )
        assertTrue(ok)
        assertEquals("改过的标题", persistedTitle)
        assertEquals("不该多写一份 nodes", beforeWrites, store.writes.size)

        // incarnation 变了（模拟会话被整条替换）时拒写
        val staleIncarnation = session.incarnation + 10
        assertFalse(
            session.updateMetadata(
                transform = { it.copy(title = "不应写入") },
                persist = { error("不应落库") },
                expectedIncarnation = staleIncarnation,
            )
        )
    }

    @Test
    fun replaceSwapsStateAndRejectsStaleWrites() = runBlocking<Unit> {
        val store = RecordingStore()
        val initial = conversation("旧标题")
        val session = session(store, initial)
        session.initialize(load = { initial })

        val incarnation = session.incarnation
        val replacement = initial.copy(title = "新标题")
        var wrotePrevious: Conversation? = null
        session.replace(
            conversation = replacement,
            existsInDatabase = true,
            write = { previous -> wrotePrevious = previous },
        )
        assertEquals("新标题", session.state.value.title)
        assertTrue(session.incarnation > incarnation)
        assertEquals("replace 前应把内存状态交出去", initial.id, wrotePrevious?.id)

        // 跨挂起点的旧操作不再写入
        assertFalse(
            session.updateMetadata(
                transform = { it.copy(title = "旧轮回写") },
                persist = { error("不应落库") },
                expectedIncarnation = incarnation,
            )
        )
    }

    @Test
    fun inboxQueuesEditsNoticesAndPause() = runBlocking<Unit> {
        val inbox = ConversationInbox()
        inbox.enqueue(listOf(UIMessagePart.Text("第一条")))
        inbox.enqueue(listOf(UIMessagePart.Text("第二条")))
        assertEquals(2, inbox.state.value.messages.size)

        assertEquals("第一条", (inbox.takeNext() as InboxTurn.Message).message.parts
            .filterIsInstance<UIMessagePart.Text>().single().text)
        assertEquals(1, inbox.state.value.messages.size)

        // 编辑中的队首挡住新一轮；此时也没有通知，所以什么都不派发
        val head = inbox.state.value.messages.first()
        inbox.beginEdit(head.id)
        assertNull("编辑中且无通知时不派发", inbox.takeNext())
        inbox.post("mcp", UIMessagePart.Notice(title = "MCP", text = "先有个通知"))
        assertTrue(inbox.takeNext() is InboxTurn.Notices)
        inbox.finishEdit(head.id, listOf(UIMessagePart.Text("改过的内容")))
        assertEquals("改过的内容", (inbox.takeNext() as InboxTurn.Message).message.parts
            .filterIsInstance<UIMessagePart.Text>().single().text)

        // 同 key 的通知替换，withdraw 撤走
        inbox.post("mcp", UIMessagePart.Notice(title = "MCP", text = "服务器连上了"))
        inbox.post("mcp", UIMessagePart.Notice(title = "MCP", text = "服务器掉线了"))
        assertEquals(1, inbox.state.value.notices.size)
        inbox.withdraw("mcp")
        assertTrue(inbox.state.value.notices.isEmpty())

        // 暂停只挡住新一轮开始
        inbox.enqueue(listOf(UIMessagePart.Text("暂停期间不该发")))
        inbox.pause()
        assertNull(inbox.takeNext())
        inbox.resume()
        assertNotNull(inbox.takeNext())
    }

    @Test
    fun sessionManagerRegistryAndIdleEviction() = runBlocking<Unit> {
        val store = RecordingStore()
        val removed = mutableListOf<Uuid>()
        val manager = ConversationSessionManager(
            scope = CoroutineScope(SupervisorJob() + Dispatchers.Default),
            store = store,
            createInitialConversation = { id -> conversation().copy(id = id) },
            onGenerationFinished = { _, _ -> },
            onSessionRemoved = { removed += it },
        )
        val id = Uuid.random()
        val session = manager.acquire(id)
        assertTrue(manager.get(id) === session)
        assertEquals(id, session.id)

        // 会话流按 id 发布，且引用的会话就是同一个对象
        val flowConversation = manager.getConversationFlow(id).value
        assertTrue(flowConversation === session.state.value)

        // 释放后手动回收（不等待 5 秒空闲计时器）
        session.initialize(load = { null }, create = { conversation().copy(id = id) })
        manager.release(id)
        manager.removeIfIdle(session)
        assertNull(manager.get(id))
        assertEquals(listOf(id), removed)

        // 生成中不回收
        val busy = manager.acquire(Uuid.random())
        busy.initialize(load = { null }, create = { conversation().copy(id = busy.id) })
        busy.setJob(CoroutineScope(Dispatchers.Default).launch(start = CoroutineStart.LAZY) { })
        manager.release(busy.id)
        manager.removeIfIdle(busy)
        assertNotNull(manager.get(busy.id))
        busy.cleanup()
        manager.cleanup()
    }

    @Test
    fun unreferencedQueuedAttachmentsAreReleased() {
        val attachment = "file:///upload/a.png"
        val queued = QueuedMessage(parts = listOf(UIMessagePart.Image(attachment)))
        val kept = QueuedMessage(parts = listOf(UIMessagePart.Image("file:///upload/b.png")))

        assertTrue(
            unreferencedQueuedAttachmentUrls(queued, conversations = emptyList(), pendingMessages = emptyList())
                .contains(attachment)
        )
        assertTrue(
            unreferencedQueuedAttachmentUrls(queued, emptyList(), pendingMessages = listOf(queued)).isEmpty()
        )

        val holding = conversation().copy(
            messageNodes = listOf(
                me.rerere.rikkahub.data.model.MessageNode.of(
                    UIMessage.user("看图").copy(
                        parts = listOf(UIMessagePart.Text("看图"), UIMessagePart.Image(attachment))
                    )
                )
            )
        )
        assertTrue(
            unreferencedQueuedAttachmentUrls(kept, conversations = listOf(holding), pendingMessages = listOf(kept))
                .isEmpty()
        )
        // kept 引用 b.png，会话历史里的 a.png 与它无关：b 仍在待发送队列里，不该被回收
        assertEquals(
            setOf("file:///upload/b.png"),
            unreferencedQueuedAttachmentUrls(kept, conversations = listOf(holding), pendingMessages = emptyList())
        )
    }
}
