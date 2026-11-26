package me.rerere.rikkahub.data.db

import androidx.room3.Room
import androidx.room3.RoomDatabase
import androidx.sqlite.driver.bundled.BundledSQLiteDriver
import me.rerere.rikkahub.data.db.fts.createMessageFtsTables
import me.rerere.rikkahub.data.db.migrations.Migration_11_12
import me.rerere.rikkahub.data.db.migrations.Migration_13_14
import me.rerere.rikkahub.data.db.migrations.Migration_14_15
import me.rerere.rikkahub.data.db.migrations.Migration_15_16
import me.rerere.rikkahub.data.db.migrations.Migration_27_28
import me.rerere.rikkahub.data.db.migrations.Migration_30_31
import me.rerere.rikkahub.data.db.migrations.Migration_32_33
import me.rerere.rikkahub.data.db.migrations.Migration_6_7
import me.rerere.rikkahub.data.paths.AppPaths
import java.io.File

/** Shared schema, migrations and extensions for the app and staged backup validation. */
object AppDatabaseFactory {
    private const val TAG = "AppDatabaseFactory"

    /**
     * Windows 移植：Room3 无 Context 版 builder（见 tools/room3-probe README）。
     * 驱动换 BundledSQLiteDriver（自带 windows_x64 dll、支持 FTS5+trigram），
     * 原 requery openHelperFactory（libsimple 扩展）删除。
     */
    fun create(paths: AppPaths, name: String = SQLiteConfiguration.DATABASE_NAME): AppDatabase =
        Room.databaseBuilder<AppDatabase>(File(paths.dataDir, name).absolutePath)
            .setDriver(BundledSQLiteDriver())
            .setJournalMode(RoomDatabase.JournalMode.WRITE_AHEAD_LOGGING)
            .addMigrations(
                Migration_6_7,
                Migration_11_12,
                Migration_13_14,
                Migration_14_15,
                Migration_15_16,
                Migration_27_28,
                Migration_30_31,
                Migration_32_33,
            )
            .addCallback(object : RoomDatabase.Callback() {
                override suspend fun onOpen(db: androidx.sqlite.SQLiteConnection) {
                    // 旧版本搜索用 jieba 分词，会把词典解压到这里（约 14MB），现在不再需要
                    File(paths.filesDir, "simple_dict").takeIf { it.exists() }?.deleteRecursively()
                    createMessageFtsTables(db)
                }
            })
            .build()
}
