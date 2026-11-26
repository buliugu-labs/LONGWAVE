package me.rerere.rikkahub.data.db.migrations

import androidx.room3.migration.Migration
import androidx.sqlite.SQLiteConnection
import me.rerere.rikkahub.utils.Log
import me.rerere.rikkahub.data.db.DatabaseMigrationTracker

private const val TAG = "Migration_13_14"

val Migration_13_14 = object : Migration(13, 14) {
    override suspend fun migrate(db: SQLiteConnection) {
        Log.i(TAG, "migrate: start migrate from 13 to 14 (UIMessagePart type -> @SerialName)")
        DatabaseMigrationTracker.onMigrationStart(13, 14)
        try {
            val rows = db.queryRows("SELECT id, messages FROM message_node") { c ->
                c.getText(0) to c.getText(1)
            }
            var updatedCount = 0
            for ((id, messagesJson) in rows) {
                val migratedJson = migrateMessagesJson(messagesJson)
                if (migratedJson != messagesJson) {
                    db.execSQL(
                        "UPDATE message_node SET messages = ? WHERE id = ?",
                        migratedJson, id
                    )
                    updatedCount++
                }
            }
            Log.i(TAG, "migrate: migrate from 13 to 14 success ($updatedCount nodes updated)")
        } finally {
            DatabaseMigrationTracker.onMigrationEnd()
        }
    }
}
