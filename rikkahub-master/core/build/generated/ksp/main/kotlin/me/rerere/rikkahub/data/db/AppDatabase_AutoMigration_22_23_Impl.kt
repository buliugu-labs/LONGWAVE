package me.rerere.rikkahub.`data`.db

import androidx.room3.migration.AutoMigrationSpec
import androidx.room3.migration.Migration
import androidx.sqlite.SQLiteConnection
import androidx.sqlite.execSQL
import javax.`annotation`.processing.Generated
import kotlin.Suppress
import me.rerere.rikkahub.`data`.db.migrations.Migration_22_23

@Generated(value = ["androidx.room3.RoomProcessor"])
@Suppress(names = ["UNCHECKED_CAST", "DEPRECATION", "REDUNDANT_PROJECTION", "REMOVAL", "MemberExtensionConflict"])
internal class AppDatabase_AutoMigration_22_23_Impl : Migration {
  private val callback: AutoMigrationSpec = Migration_22_23()

  public constructor() : super(22, 23)

  public override suspend fun migrate(connection: SQLiteConnection) {
    connection.execSQL("CREATE TABLE IF NOT EXISTS `_new_workspaces` (`id` TEXT NOT NULL, `name` TEXT NOT NULL, `root` TEXT NOT NULL, `shell_status` TEXT NOT NULL, `created_at` INTEGER NOT NULL, `updated_at` INTEGER NOT NULL, `last_access_at` INTEGER, `tool_approvals` TEXT NOT NULL DEFAULT '{}', PRIMARY KEY(`id`))")
    connection.execSQL("INSERT INTO `_new_workspaces` (`id`,`name`,`root`,`shell_status`,`created_at`,`updated_at`,`last_access_at`,`tool_approvals`) SELECT `id`,`name`,`root`,`shell_status`,`created_at`,`updated_at`,`last_access_at`,`tool_approvals` FROM `workspaces`")
    connection.execSQL("DROP TABLE `workspaces`")
    connection.execSQL("ALTER TABLE `_new_workspaces` RENAME TO `workspaces`")
    connection.execSQL("CREATE UNIQUE INDEX IF NOT EXISTS `index_workspaces_root` ON `workspaces` (`root`)")
    connection.execSQL("CREATE INDEX IF NOT EXISTS `index_workspaces_updated_at` ON `workspaces` (`updated_at`)")
    callback.onPostMigrate(connection)
  }
}
