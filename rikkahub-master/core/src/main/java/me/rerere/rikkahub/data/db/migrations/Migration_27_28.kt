package me.rerere.rikkahub.data.db.migrations

import androidx.room3.migration.Migration
import androidx.sqlite.SQLiteConnection
import me.rerere.rikkahub.utils.Log
import me.rerere.rikkahub.data.db.DatabaseMigrationTracker

private const val TAG = "Migration_27_28"

// Windows 移植：原引用 data.model.MemoryFile.PROFILE_PATH（尚未迁入 core），
// 值必须与该常量保持一致
private const val PROFILE_PATH = "/profile.md"

val Migration_27_28 = object : Migration(27, 28) {
    override suspend fun migrate(db: SQLiteConnection) {
        Log.i(TAG, "migrate: start migrate from 27 to 28 (memory records -> memory files)")
        DatabaseMigrationTracker.onMigrationStart(27, 28)
        try {
            db.execSQL(
                "CREATE TABLE IF NOT EXISTS `memory_file` (`assistant_id` TEXT NOT NULL, `path` TEXT NOT NULL, " +
                    "`content` TEXT NOT NULL, `updated_at` INTEGER NOT NULL, PRIMARY KEY(`assistant_id`, `path`))"
            )

            val memories = linkedMapOf<String, MutableList<String>>()
            db.queryRows("SELECT assistant_id, content FROM MemoryEntity ORDER BY id") { c ->
                memories.getOrPut(c.getText(0)) { mutableListOf() }.add(c.getText(1))
            }

            // 旧记忆每次都会完整注入，迁到同样会完整注入的 profile 里，升级后模型看到的内容不变
            val now = System.currentTimeMillis()
            var migratedCount = 0
            memories.forEach { (assistantId, contents) ->
                val profile = legacyMemoriesToProfile(contents) ?: return@forEach
                db.execSQL(
                    "INSERT INTO memory_file (assistant_id, path, content, updated_at) VALUES (?, ?, ?, ?)",
                    assistantId, PROFILE_PATH, profile, now
                )
                migratedCount++
            }

            db.execSQL("DROP TABLE IF EXISTS MemoryEntity")
            Log.i(TAG, "migrate: migrate from 27 to 28 success ($migratedCount memory stores migrated)")
        } finally {
            DatabaseMigrationTracker.onMigrationEnd()
        }
    }
}

/** 把旧的逐条记忆拼成一份 profile 文件，没有有效内容时返回 null */
internal fun legacyMemoriesToProfile(contents: List<String>): String? {
    val lines = contents
        .map { it.lines().joinToString(" ") { line -> line.trim() }.trim() }
        .filter { it.isNotEmpty() }
    if (lines.isEmpty()) return null
    return buildString {
        appendLine("---")
        appendLine("name: profile")
        appendLine("description: Who the user is")
        appendLine("---")
        appendLine()
        lines.forEach { appendLine("- [stated] $it") }
    }
}
