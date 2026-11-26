package me.rerere.rikkahub.data.db.migrations

import androidx.room3.migration.AutoMigrationSpec
import androidx.sqlite.SQLiteConnection

/** 新增 memory_consolidation 表 */
class Migration_28_29 : AutoMigrationSpec {
    override suspend fun onPostMigrate(db: SQLiteConnection) {
        // 所有旧的对话都视为已整合过，避免升级后第一次会话被拿去重复审历史喂给模型
        db.execSQL(
            "INSERT OR IGNORE INTO memory_consolidation (conversation_id, consolidated_at) " +
                "SELECT id, update_at FROM ConversationEntity"
        )
    }
}
