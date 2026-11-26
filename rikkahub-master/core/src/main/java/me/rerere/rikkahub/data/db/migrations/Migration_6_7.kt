package me.rerere.rikkahub.data.db.migrations

import androidx.room3.migration.Migration
import androidx.sqlite.SQLiteConnection
import kotlinx.serialization.Serializable
import me.rerere.ai.ui.UIMessage
import me.rerere.rikkahub.utils.Log
import me.rerere.rikkahub.data.db.DatabaseMigrationTracker
import me.rerere.rikkahub.utils.JsonInstant
import kotlin.uuid.Uuid

private const val TAG = "Migration_6_7"

// Windows 移植：原实现依赖 data.model.MessageNode（Conversation.kt，尚未迁入 core）。
// 这里用字段名/顺序一致的等价类，序列化 JSON 与 MessageNode 相同，迁移结果不变。
@Serializable
private data class LegacyMessageNode(
    val id: Uuid = Uuid.random(),
    val messages: List<UIMessage>,
    val selectIndex: Int = 0,
)

private class LegacyConversationRow(
    val id: String,
    val assistantId: String,
    val title: String,
    val messagesJson: String,
    val usage: String?,
    val createAt: Long,
    val updateAt: Long,
    val truncateIndex: Int,
)

val Migration_6_7 = object : Migration(6, 7) {
    override suspend fun migrate(db: SQLiteConnection) {
        Log.i(TAG, "migrate: start migrate from 6 to 7")
        DatabaseMigrationTracker.onMigrationStart(6, 7)
        try {
            // 创建新表结构（不包含messages列）
            db.execSQL(
                """
                CREATE TABLE ConversationEntity_new (
                    id TEXT NOT NULL PRIMARY KEY,
                    assistant_id TEXT NOT NULL DEFAULT '0950e2dc-9bd5-4801-afa3-aa887aa36b4e',
                    title TEXT NOT NULL,
                    nodes TEXT NOT NULL,
                    usage TEXT,
                    create_at INTEGER NOT NULL,
                    update_at INTEGER NOT NULL,
                    truncate_index INTEGER NOT NULL DEFAULT -1
                )
            """.trimIndent()
            )

            // 获取所有对话记录并转换数据
            val updates = db.queryRows(
                "SELECT id, assistant_id, title, messages, usage, create_at, update_at, truncate_index FROM ConversationEntity"
            ) { c ->
                LegacyConversationRow(
                    id = c.getText(0),
                    assistantId = c.getText(1),
                    title = c.getText(2),
                    messagesJson = c.getText(3),
                    usage = if (c.isNull(4)) null else c.getText(4),
                    createAt = c.getLong(5),
                    updateAt = c.getLong(6),
                    truncateIndex = c.getInt(7),
                )
            }

            val rows = updates.map { row ->
                // 尝试解析旧格式的消息列表 List<UIMessage>
                val oldMessages = try {
                    JsonInstant.decodeFromString<List<UIMessage>>(row.messagesJson)
                } catch (e: Exception) {
                    // 如果解析失败，可能已经是新格式或者数据损坏，跳过
                    error("Failed to migrate messages for conversation ${row.id}: ${e.message}")
                }
                // 转换为新格式 List<MessageNode> 并序列化
                val newMessagesJson = JsonInstant.encodeToString<List<LegacyMessageNode>>(
                    oldMessages.map { LegacyMessageNode(messages = listOf(it)) }
                )
                arrayOf<Any?>(
                    row.id,
                    row.assistantId,
                    row.title,
                    newMessagesJson,
                    row.usage,
                    row.createAt,
                    row.updateAt,
                    row.truncateIndex,
                )
            }

            // 批量插入数据到新表
            rows.forEach { values ->
                db.execSQL(
                    "INSERT INTO ConversationEntity_new (id, assistant_id, title, nodes, usage, create_at, update_at, truncate_index) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
                    *values
                )
            }

            // 删除旧表
            db.execSQL("DROP TABLE ConversationEntity")

            // 重命名新表
            db.execSQL("ALTER TABLE ConversationEntity_new RENAME TO ConversationEntity")

            Log.i(TAG, "migrate: migrate from 6 to 7 success (${rows.size} conversations updated)")
        } finally {
            DatabaseMigrationTracker.onMigrationEnd()
        }
    }
}
