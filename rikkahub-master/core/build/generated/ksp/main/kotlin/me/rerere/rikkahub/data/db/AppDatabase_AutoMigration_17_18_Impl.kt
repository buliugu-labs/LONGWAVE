package me.rerere.rikkahub.`data`.db

import androidx.room3.migration.Migration
import androidx.sqlite.SQLiteConnection
import androidx.sqlite.execSQL
import javax.`annotation`.processing.Generated
import kotlin.Suppress

@Generated(value = ["androidx.room3.RoomProcessor"])
@Suppress(names = ["UNCHECKED_CAST", "DEPRECATION", "REDUNDANT_PROJECTION", "REMOVAL", "MemberExtensionConflict"])
internal class AppDatabase_AutoMigration_17_18_Impl : Migration {
  public constructor() : super(17, 18)

  public override suspend fun migrate(connection: SQLiteConnection) {
    connection.execSQL("ALTER TABLE `GenMediaEntity` ADD COLUMN `type` TEXT NOT NULL DEFAULT 'image_generation'")
    connection.execSQL("ALTER TABLE `GenMediaEntity` ADD COLUMN `source_paths` TEXT DEFAULT NULL")
  }
}
