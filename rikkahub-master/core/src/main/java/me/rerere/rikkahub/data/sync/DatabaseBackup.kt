package me.rerere.rikkahub.data.sync

import androidx.sqlite.SQLiteConnection
import me.rerere.rikkahub.data.db.migrations.execSQL
import me.rerere.rikkahub.data.db.migrations.queryRows
import java.io.File

/**
 * Windows 移植：安卓版走 requery SQLiteDatabase，这里全部换成 androidx.sqlite.SQLiteConnection
 * 样板（VACUUM INTO 语义不变：包含已提交 WAL、产出独立一致的快照文件）。
 */
internal object DatabaseBackup {
    const val ARCHIVE_DATABASE = "rikka_hub.db"
    const val WAL = "rikka_hub-wal"
    const val SHM = "rikka_hub-shm"

    /** VACUUM INTO includes committed WAL contents in a consistent, standalone snapshot. */
    fun createSnapshot(connection: SQLiteConnection, destination: File) {
        check(!destination.exists()) { "Backup snapshot already exists" }
        connection.execSQL("VACUUM main INTO ?", destination.absolutePath)
    }

    fun checkpoint(connection: SQLiteConnection) {
        connection.prepare("PRAGMA wal_checkpoint(TRUNCATE)").use { stmt ->
            check(stmt.step() && stmt.getLong(0) == 0L) {
                "Could not checkpoint the backup database"
            }
        }
    }

    private fun integrityCheck(connection: SQLiteConnection) {
        val results = connection.queryRows("PRAGMA integrity_check") { it.getText(0) }
        check(results.size == 1 && results[0] == "ok") {
            "Backup database failed its integrity check: ${results.joinToString()}"
        }
    }

    /**
     * 安卓备份的 message_fts 用 libsimple 的 `simple` 分词器建的，JVM 端没有这个扩展，
     * 表现为该虚表进入 error 状态。error 状态的虚表 DROP 不需要模块指针，直接删掉即可，
     * 之后 Room onOpen 回调会重建 trigram 表，索引由调用方 rebuildAllIndexes 重灌。
     */
    fun repairFtsTokenizer(connection: SQLiteConnection) {
        for (name in listOf("message_fts", "message_fts_rowid")) {
            runCatching { connection.execSQL("DROP TABLE IF EXISTS \"$name\"") }
        }
    }

    /** 打开拍快照用的独立连接（只读需求用不到，normalize 需要写权限） */
    fun openRaw(path: String): SQLiteConnection =
        androidx.sqlite.driver.bundled.BundledSQLiteDriver().open(path)

    /** Only opens the staged copy; validates it can carry the current schema. */
    fun normalize(databaseFile: File) {
        require(databaseFile.isFile && databaseFile.length() > 0) { "Backup database is missing or empty" }
        val connection = openRaw(databaseFile.absolutePath)
        try {
            // 快照文件可能不是 WAL 模式；Room 之后一定以 WAL 打开，这里对齐并检查完整性
            connection.prepare("PRAGMA journal_mode=WAL").use { it.step() }
            checkpoint(connection)
            repairFtsTokenizer(connection)
            integrityCheck(connection)
        } finally {
            connection.close()
        }
        removeSidecars(databaseFile)
    }

    fun removeSidecars(databaseFile: File) {
        // All connections must be closed and committed WAL data checkpointed before removal.
        check(File(databaseFile.path + "-wal").length() == 0L) { "Backup WAL was not fully checkpointed" }
        for (suffix in listOf("-wal", "-shm")) {
            val sidecar = File(databaseFile.path + suffix)
            check(!sidecar.exists() || sidecar.delete()) { "Could not remove staged database sidecar" }
        }
    }
}
