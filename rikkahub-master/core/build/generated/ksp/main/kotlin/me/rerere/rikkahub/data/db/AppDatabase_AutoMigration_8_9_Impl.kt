package me.rerere.rikkahub.`data`.db

import androidx.room3.migration.AutoMigrationSpec
import androidx.room3.migration.Migration
import androidx.sqlite.SQLiteConnection
import androidx.sqlite.execSQL
import javax.`annotation`.processing.Generated
import kotlin.Suppress
import me.rerere.rikkahub.`data`.db.migrations.Migration_8_9

@Generated(value = ["androidx.room3.RoomProcessor"])
@Suppress(names = ["UNCHECKED_CAST", "DEPRECATION", "REDUNDANT_PROJECTION", "REMOVAL", "MemberExtensionConflict"])
internal class AppDatabase_AutoMigration_8_9_Impl : Migration {
  private val callback: AutoMigrationSpec = Migration_8_9()

  public constructor() : super(8, 9)

  public override suspend fun migrate(connection: SQLiteConnection) {
    connection.execSQL("CREATE TABLE IF NOT EXISTS `_new_ConversationEntity` (`id` TEXT NOT NULL, `assistant_id` TEXT NOT NULL DEFAULT '0950e2dc-9bd5-4801-afa3-aa887aa36b4e', `title` TEXT NOT NULL, `nodes` TEXT NOT NULL, `create_at` INTEGER NOT NULL, `update_at` INTEGER NOT NULL, `truncate_index` INTEGER NOT NULL DEFAULT -1, `suggestions` TEXT NOT NULL DEFAULT '[]', PRIMARY KEY(`id`))")
    connection.execSQL("INSERT INTO `_new_ConversationEntity` (`id`,`assistant_id`,`title`,`nodes`,`create_at`,`update_at`,`truncate_index`,`suggestions`) SELECT `id`,`assistant_id`,`title`,`nodes`,`create_at`,`update_at`,`truncate_index`,`suggestions` FROM `ConversationEntity`")
    connection.execSQL("DROP TABLE `ConversationEntity`")
    connection.execSQL("ALTER TABLE `_new_ConversationEntity` RENAME TO `ConversationEntity`")
    callback.onPostMigrate(connection)
  }
}
