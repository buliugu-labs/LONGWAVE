package me.rerere.rikkahub.data.db.fts

import androidx.room3.RoomDatabase
import androidx.room3.Transactor
import androidx.room3.useReaderConnection
import androidx.room3.useWriterConnection
import androidx.sqlite.SQLiteConnection
import me.rerere.ai.ui.UIMessage
import me.rerere.ai.ui.UIMessagePart
import me.rerere.rikkahub.data.db.AppDatabase
import me.rerere.rikkahub.data.db.migrations.execSQL
import me.rerere.rikkahub.data.db.migrations.queryRows
import java.time.Instant

data class MessageSearchResult(
    val nodeId: String,
    val messageId: String,
    val conversationId: String,
    val title: String,
    val updateAt: Instant,
    val snippet: String,
)

enum class MessageSearchSort(val orderBy: String) {
    RELEVANCE("message_fts.rank, conversation.update_at DESC"),
    NEWEST_FIRST("conversation.update_at DESC, message_fts.rank"),
    OLDEST_FIRST("conversation.update_at ASC, message_fts.rank"),
}

/**
 * Windows 移植：FTS5 虚表改用 SQLite 内置 `trigram` 分词器（原 Android 端靠 libsimple 扩展的
 * `simple`，JVM 无扩展加载能力）。trigram 按 3 字符滑窗建 token，天然支持子串匹配，
 * 中文子串查询直接命中（探针见 tools/room3-probe）；ASCII 查询默认大小写不敏感。
 *
 * 注意：如果以后导入 Android 备份的 .db，其 message_fts 是用 `simple` 建的，
 * 打开时会报 "no such tokenizer"，导入流程需要重建 FTS 表（见进展文档待办）。
 */
internal fun createMessageFtsTables(db: SQLiteConnection) {
    db.execSQL(
        """
        CREATE VIRTUAL TABLE IF NOT EXISTS message_fts USING fts5(
            text,
            node_id UNINDEXED,
            message_id UNINDEXED,
            conversation_id UNINDEXED,
            title UNINDEXED,
            update_at UNINDEXED,
            tokenize = 'trigram'
        )
        """.trimIndent()
    )
    val hasRowidTable = db.queryRows(
        "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'message_fts_rowid'"
    ) { it.getInt(0) }.isNotEmpty()
    if (hasRowidTable) return
    db.execSQL("BEGIN IMMEDIATE")
    try {
        db.execSQL("CREATE TABLE message_fts_rowid(fts_rowid INTEGER PRIMARY KEY, conversation_id TEXT NOT NULL)")
        db.execSQL("CREATE INDEX index_message_fts_rowid_conversation_id ON message_fts_rowid(conversation_id)")
        // 旧版本建好的索引只需补上对应关系，读一遍 message_fts 的内容表，不用重新分词
        db.execSQL(
            "INSERT INTO message_fts_rowid(fts_rowid, conversation_id) SELECT rowid, conversation_id FROM message_fts"
        )
        db.execSQL("COMMIT")
    } catch (e: Exception) {
        db.execSQL("ROLLBACK")
        throw e
    }
}

/** 一条要建索引的消息（core 尚无 data.model.Conversation，用 DTO 解耦，调用方负责映射） */
data class FtsIndexedMessage(
    val nodeId: String,
    val messageId: String,
    /** 索引文本，调用方应先经 [ftsTextOf] 提取 */
    val text: String,
)

/** 只索引正文，截断防止超长消息把索引撑大（语义同上游 extractFtsText） */
fun ftsTextOf(message: UIMessage): String =
    message.parts.filterIsInstance<UIMessagePart.Text>()
        .joinToString("\n") { it.text }
        .take(10_000)

class MessageFtsManager(private val database: AppDatabase) {

    /**
     * 增量更新会话的索引：只重写新增或内容变了的消息，删掉已不存在的消息。
     * 每次保存会话都会调用，长会话里大部分消息没变，不必整份删掉重新分词。
     */
    suspend fun indexMessages(conversationId: String, messages: List<FtsIndexedMessage>) {
        data class Indexed(val rowid: Long, val nodeId: String, val text: String)
        database.useWriterConnection { tx ->
            tx.withTransaction(Transactor.SQLiteTransactionType.IMMEDIATE) {
                val indexed = HashMap<String, Indexed>()
                val stale = mutableListOf<Long>()
                usePrepared(
                    """
                    SELECT f.rowid, f.node_id, f.message_id, f.text
                    FROM message_fts_rowid AS r JOIN message_fts AS f ON f.rowid = r.fts_rowid
                    WHERE r.conversation_id = ?
                    """.trimIndent()
                ) { stmt ->
                    stmt.bindText(1, conversationId)
                    while (stmt.step()) {
                        val row = Indexed(stmt.getLong(0), stmt.getText(1), stmt.getText(3))
                        if (indexed.putIfAbsent(stmt.getText(2), row) != null) stale.add(row.rowid)
                    }
                }
                messages.forEach { message ->
                    val text = message.text
                    val existing = indexed.remove(message.messageId)
                    if (existing != null && existing.nodeId == message.nodeId && existing.text == text) return@forEach
                    existing?.let { stale.add(it.rowid) }
                    if (text.isNotBlank()) {
                        usePrepared(
                            "INSERT INTO message_fts(text, node_id, message_id, conversation_id) VALUES (?, ?, ?, ?)"
                        ) { stmt ->
                            stmt.bindText(1, text)
                            stmt.bindText(2, message.nodeId)
                            stmt.bindText(3, message.messageId)
                            stmt.bindText(4, conversationId)
                            stmt.step()
                        }
                        usePrepared(
                            "INSERT OR REPLACE INTO message_fts_rowid(fts_rowid, conversation_id) VALUES (last_insert_rowid(), ?)"
                        ) { stmt ->
                            stmt.bindText(1, conversationId)
                            stmt.step()
                        }
                    }
                }
                indexed.values.forEach { stale.add(it.rowid) }
                stale.forEach { rowid ->
                    usePrepared("DELETE FROM message_fts WHERE rowid = ?") { stmt ->
                        stmt.bindLong(1, rowid)
                        stmt.step()
                    }
                    usePrepared("DELETE FROM message_fts_rowid WHERE fts_rowid = ?") { stmt ->
                        stmt.bindLong(1, rowid)
                        stmt.step()
                    }
                }
            }
        }
    }

    suspend fun deleteConversation(conversationId: String) {
        database.useWriterConnection { tx ->
            tx.withTransaction(Transactor.SQLiteTransactionType.IMMEDIATE) {
                usePrepared(
                    "DELETE FROM message_fts WHERE rowid IN (SELECT fts_rowid FROM message_fts_rowid WHERE conversation_id = ?)"
                ) { stmt ->
                    stmt.bindText(1, conversationId)
                    stmt.step()
                }
                usePrepared("DELETE FROM message_fts_rowid WHERE conversation_id = ?") { stmt ->
                    stmt.bindText(1, conversationId)
                    stmt.step()
                }
            }
        }
    }

    suspend fun deleteAll() {
        database.useWriterConnection { tx ->
            tx.withTransaction(Transactor.SQLiteTransactionType.IMMEDIATE) {
                usePrepared("DELETE FROM message_fts") { it.step() }
                usePrepared("DELETE FROM message_fts_rowid") { it.step() }
            }
        }
    }

    /**
     * trigram 索引下的搜索：≥3 字符的片段走 MATCH（子串匹配 + bm25 排序 + snippet() 高亮），
     * 1-2 字符的短片段 trigram 建不出 token，退化成 LIKE 扫描。
     */
    suspend fun search(
        keyword: String,
        sort: MessageSearchSort = MessageSearchSort.RELEVANCE,
        // 只搜这些助手的对话，null 表示不限
        assistantIds: Collection<String>? = null,
    ): List<MessageSearchResult> {
        if (assistantIds != null && assistantIds.isEmpty()) return emptyList()
        val query = buildFtsQuery(keyword) ?: return emptyList()

        val where = mutableListOf<String>()
        val args = mutableListOf<Any?>()
        if (query.match != null) {
            where += "message_fts.text MATCH ?"
            args += query.match
        }
        query.likeTerms.forEach {
            where += "message_fts.text LIKE ? ESCAPE '\\'"
            args += "%" + it.replace("\\", "\\\\").replace("%", "\\%").replace("_", "\\_") + "%"
        }
        val assistantFilter = if (assistantIds != null) {
            "AND conversation.assistant_id IN (${assistantIds.joinToString { "?" }})"
        } else {
            ""
        }
        args.addAll(assistantIds.orEmpty())

        // 没有 MATCH 条件时 rank()/snippet() 都不可用，改用时间和截断文本
        val snippetExpr = if (query.match != null) {
            "snippet(message_fts, 0, '[', ']', '...', 30)"
        } else {
            "substr(message_fts.text, 1, 120)"
        }
        val orderExpr = if (query.match != null) {
            sort.orderBy
        } else {
            sort.orderBy.replace(", message_fts.rank", "").replace("message_fts.rank, ", "")
        }

        return database.useReaderConnection { tx ->
            tx.usePrepared(
                """
                SELECT message_fts.node_id, message_fts.message_id, message_fts.conversation_id,
                       conversation.title, conversation.update_at,
                       $snippetExpr AS snippet
                FROM message_fts
                JOIN conversationentity AS conversation ON conversation.id = message_fts.conversation_id
                WHERE ${where.joinToString(" AND ")}
                $assistantFilter
                ORDER BY $orderExpr
                LIMIT 50
                """.trimIndent()
            ) { stmt ->
                args.forEachIndexed { i, arg -> stmt.bindText(i + 1, arg.toString()) }
                val results = mutableListOf<MessageSearchResult>()
                while (stmt.step()) {
                    results.add(
                        MessageSearchResult(
                            nodeId = stmt.getText(0),
                            messageId = stmt.getText(1),
                            conversationId = stmt.getText(2),
                            title = stmt.getText(3),
                            updateAt = Instant.ofEpochMilli(stmt.getLong(4)),
                            snippet = stmt.getText(5),
                        )
                    )
                }
                results
            }
        }
    }
}

private val QUERY_RUN = Regex("[A-Za-z0-9]+|[^\\sA-Za-z0-9]+")

/** trigram 建不出 token、需要退化 LIKE 的最短片段长度 */
private const val TRIGRAM_MIN = 3

/**
 * 把搜索词拼成 trigram 查询：按 [QUERY_RUN] 切成 ASCII/CJK 片段后，
 * ≥3 字符的片段各自包成 FTS5 字符串字面量（转义双引号），用 AND 连接做子串匹配；
 * 短于 3 字符的片段进 [FtsQuery.likeTerms] 由调用方转 LIKE。
 * 没有任何可搜内容时返回 null。
 */
internal data class FtsQuery(val match: String?, val likeTerms: List<String>)

internal fun buildFtsQuery(keyword: String): FtsQuery? {
    val matchParts = mutableListOf<String>()
    val likeTerms = mutableListOf<String>()
    QUERY_RUN.findAll(keyword).forEach { match ->
        val text = match.value
        if (text.codePointCount(0, text.length) >= TRIGRAM_MIN) {
            matchParts += "\"" + text.replace("\"", "\"\"") + "\""
        } else {
            likeTerms += text
        }
    }
    if (matchParts.isEmpty() && likeTerms.isEmpty()) return null
    return FtsQuery(matchParts.joinToString(" AND ").takeIf { matchParts.isNotEmpty() }, likeTerms)
}
