package me.rerere.rikkahub.`data`.db

import androidx.room3.InvalidationTracker
import androidx.room3.RoomOpenDelegate
import androidx.room3.migration.AutoMigrationSpec
import androidx.room3.migration.Migration
import androidx.room3.util.TableInfo
import androidx.room3.util.TableInfo.Companion.read
import androidx.room3.util.dropFtsSyncTriggers
import androidx.room3.util.performClear
import androidx.sqlite.SQLiteConnection
import androidx.sqlite.execSQL
import javax.`annotation`.processing.Generated
import kotlin.Lazy
import kotlin.String
import kotlin.Suppress
import kotlin.collections.List
import kotlin.collections.Map
import kotlin.collections.MutableList
import kotlin.collections.MutableMap
import kotlin.collections.MutableSet
import kotlin.collections.Set
import kotlin.collections.mutableListOf
import kotlin.collections.mutableMapOf
import kotlin.collections.mutableSetOf
import kotlin.reflect.KClass
import me.rerere.rikkahub.`data`.db.dao.ConversationDAO
import me.rerere.rikkahub.`data`.db.dao.ConversationDAO_Impl
import me.rerere.rikkahub.`data`.db.dao.FavoriteDAO
import me.rerere.rikkahub.`data`.db.dao.FavoriteDAO_Impl
import me.rerere.rikkahub.`data`.db.dao.FolderDAO
import me.rerere.rikkahub.`data`.db.dao.FolderDAO_Impl
import me.rerere.rikkahub.`data`.db.dao.GenMediaDAO
import me.rerere.rikkahub.`data`.db.dao.GenMediaDAO_Impl
import me.rerere.rikkahub.`data`.db.dao.ManagedFileDAO
import me.rerere.rikkahub.`data`.db.dao.ManagedFileDAO_Impl
import me.rerere.rikkahub.`data`.db.dao.MediaCreationDAO
import me.rerere.rikkahub.`data`.db.dao.MediaCreationDAO_Impl
import me.rerere.rikkahub.`data`.db.dao.MemoryConsolidationDAO
import me.rerere.rikkahub.`data`.db.dao.MemoryConsolidationDAO_Impl
import me.rerere.rikkahub.`data`.db.dao.MemoryDAO
import me.rerere.rikkahub.`data`.db.dao.MemoryDAO_Impl
import me.rerere.rikkahub.`data`.db.dao.MessageNodeDAO
import me.rerere.rikkahub.`data`.db.dao.MessageNodeDAO_Impl
import me.rerere.rikkahub.`data`.db.dao.TranslationHistoryDAO
import me.rerere.rikkahub.`data`.db.dao.TranslationHistoryDAO_Impl
import me.rerere.rikkahub.`data`.db.dao.UsageRecordDAO
import me.rerere.rikkahub.`data`.db.dao.UsageRecordDAO_Impl
import me.rerere.rikkahub.`data`.db.dao.WorkspaceDAO
import me.rerere.rikkahub.`data`.db.dao.WorkspaceDAO_Impl

@Generated(value = ["androidx.room3.RoomProcessor"])
@Suppress(names = ["UNCHECKED_CAST", "DEPRECATION", "REDUNDANT_PROJECTION", "REMOVAL", "MemberExtensionConflict"])
internal class AppDatabase_Impl : AppDatabase() {
  private val _conversationDAO: Lazy<ConversationDAO> = lazy {
    ConversationDAO_Impl(this)
  }

  private val _memoryDAO: Lazy<MemoryDAO> = lazy {
    MemoryDAO_Impl(this)
  }

  private val _memoryConsolidationDAO: Lazy<MemoryConsolidationDAO> = lazy {
    MemoryConsolidationDAO_Impl(this)
  }

  private val _genMediaDAO: Lazy<GenMediaDAO> = lazy {
    GenMediaDAO_Impl(this)
  }

  private val _messageNodeDAO: Lazy<MessageNodeDAO> = lazy {
    MessageNodeDAO_Impl(this)
  }

  private val _managedFileDAO: Lazy<ManagedFileDAO> = lazy {
    ManagedFileDAO_Impl(this)
  }

  private val _favoriteDAO: Lazy<FavoriteDAO> = lazy {
    FavoriteDAO_Impl(this)
  }

  private val _workspaceDAO: Lazy<WorkspaceDAO> = lazy {
    WorkspaceDAO_Impl(this)
  }

  private val _folderDAO: Lazy<FolderDAO> = lazy {
    FolderDAO_Impl(this)
  }

  private val _mediaCreationDAO: Lazy<MediaCreationDAO> = lazy {
    MediaCreationDAO_Impl(this)
  }

  private val _translationHistoryDAO: Lazy<TranslationHistoryDAO> = lazy {
    TranslationHistoryDAO_Impl(this)
  }

  private val _usageRecordDAO: Lazy<UsageRecordDAO> = lazy {
    UsageRecordDAO_Impl(this)
  }

  protected override fun createOpenDelegate(): RoomOpenDelegate {
    val _openDelegate: RoomOpenDelegate = object : RoomOpenDelegate(34, "4c94f9b43fb6614c97afcc5e53648650", "6459ff6c23b46928783cb9aeff919cd9") {
      public override suspend fun createAllTables(connection: SQLiteConnection) {
        connection.execSQL("CREATE TABLE IF NOT EXISTS `ConversationEntity` (`id` TEXT NOT NULL, `assistant_id` TEXT NOT NULL DEFAULT '0950e2dc-9bd5-4801-afa3-aa887aa36b4e', `title` TEXT NOT NULL, `nodes` TEXT NOT NULL, `create_at` INTEGER NOT NULL, `update_at` INTEGER NOT NULL, `suggestions` TEXT NOT NULL DEFAULT '[]', `is_pinned` INTEGER NOT NULL DEFAULT 0, `custom_system_prompt` TEXT NOT NULL DEFAULT '', `mode_injection_ids` TEXT NOT NULL DEFAULT '[]', `lorebook_ids` TEXT NOT NULL DEFAULT '[]', `workspace_cwd` TEXT NOT NULL DEFAULT '', `folder_id` TEXT NOT NULL DEFAULT '', `config` TEXT NOT NULL DEFAULT '', PRIMARY KEY(`id`))")
        connection.execSQL("CREATE TABLE IF NOT EXISTS `memory_file` (`assistant_id` TEXT NOT NULL, `path` TEXT NOT NULL, `content` TEXT NOT NULL, `updated_at` INTEGER NOT NULL, PRIMARY KEY(`assistant_id`, `path`))")
        connection.execSQL("CREATE TABLE IF NOT EXISTS `memory_consolidation` (`conversation_id` TEXT NOT NULL, `consolidated_at` INTEGER NOT NULL, PRIMARY KEY(`conversation_id`), FOREIGN KEY(`conversation_id`) REFERENCES `ConversationEntity`(`id`) ON UPDATE NO ACTION ON DELETE CASCADE )")
        connection.execSQL("CREATE TABLE IF NOT EXISTS `GenMediaEntity` (`id` INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL, `path` TEXT NOT NULL, `model_id` TEXT NOT NULL, `prompt` TEXT NOT NULL, `create_at` INTEGER NOT NULL, `type` TEXT NOT NULL DEFAULT 'image_generation', `source_paths` TEXT)")
        connection.execSQL("CREATE TABLE IF NOT EXISTS `message_node` (`id` TEXT NOT NULL, `conversation_id` TEXT NOT NULL, `node_index` INTEGER NOT NULL, `messages` TEXT NOT NULL, `select_index` INTEGER NOT NULL, PRIMARY KEY(`id`), FOREIGN KEY(`conversation_id`) REFERENCES `ConversationEntity`(`id`) ON UPDATE NO ACTION ON DELETE CASCADE )")
        connection.execSQL("CREATE INDEX IF NOT EXISTS `index_message_node_conversation_id_node_index` ON `message_node` (`conversation_id`, `node_index`)")
        connection.execSQL("CREATE TABLE IF NOT EXISTS `managed_files` (`id` INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL, `folder` TEXT NOT NULL, `relative_path` TEXT NOT NULL, `display_name` TEXT NOT NULL, `mime_type` TEXT NOT NULL, `size_bytes` INTEGER NOT NULL, `created_at` INTEGER NOT NULL, `updated_at` INTEGER NOT NULL)")
        connection.execSQL("CREATE UNIQUE INDEX IF NOT EXISTS `index_managed_files_relative_path` ON `managed_files` (`relative_path`)")
        connection.execSQL("CREATE INDEX IF NOT EXISTS `index_managed_files_folder` ON `managed_files` (`folder`)")
        connection.execSQL("CREATE TABLE IF NOT EXISTS `favorites` (`id` TEXT NOT NULL, `type` TEXT NOT NULL, `ref_key` TEXT NOT NULL, `ref_json` TEXT NOT NULL, `snapshot_json` TEXT NOT NULL, `meta_json` TEXT, `created_at` INTEGER NOT NULL, `updated_at` INTEGER NOT NULL, PRIMARY KEY(`id`))")
        connection.execSQL("CREATE UNIQUE INDEX IF NOT EXISTS `index_favorites_ref_key` ON `favorites` (`ref_key`)")
        connection.execSQL("CREATE INDEX IF NOT EXISTS `index_favorites_type` ON `favorites` (`type`)")
        connection.execSQL("CREATE INDEX IF NOT EXISTS `index_favorites_created_at` ON `favorites` (`created_at`)")
        connection.execSQL("CREATE TABLE IF NOT EXISTS `workspaces` (`id` TEXT NOT NULL, `name` TEXT NOT NULL, `root` TEXT NOT NULL, `shell_status` TEXT NOT NULL, `created_at` INTEGER NOT NULL, `updated_at` INTEGER NOT NULL, `last_access_at` INTEGER, `tool_approvals` TEXT NOT NULL DEFAULT '{}', `shell_compatibility_mode` INTEGER NOT NULL DEFAULT 0, `type` TEXT NOT NULL DEFAULT 'LOCAL', `ssh_config` TEXT, `storage_mounts` TEXT NOT NULL DEFAULT '[]', PRIMARY KEY(`id`))")
        connection.execSQL("CREATE UNIQUE INDEX IF NOT EXISTS `index_workspaces_root` ON `workspaces` (`root`)")
        connection.execSQL("CREATE INDEX IF NOT EXISTS `index_workspaces_updated_at` ON `workspaces` (`updated_at`)")
        connection.execSQL("CREATE TABLE IF NOT EXISTS `conversation_folder` (`id` TEXT NOT NULL, `assistant_id` TEXT NOT NULL, `name` TEXT NOT NULL, `sort_index` INTEGER NOT NULL DEFAULT 0, `create_at` INTEGER NOT NULL, PRIMARY KEY(`id`))")
        connection.execSQL("CREATE INDEX IF NOT EXISTS `index_conversation_folder_assistant_id` ON `conversation_folder` (`assistant_id`)")
        connection.execSQL("CREATE TABLE IF NOT EXISTS `media_creation_session` (`id` TEXT NOT NULL, `title` TEXT NOT NULL, `draft` TEXT NOT NULL, `create_at` INTEGER NOT NULL, `update_at` INTEGER NOT NULL, PRIMARY KEY(`id`))")
        connection.execSQL("CREATE TABLE IF NOT EXISTS `media_creation_node` (`id` TEXT NOT NULL, `session_id` TEXT NOT NULL, `selected_record_id` TEXT NOT NULL, `create_at` INTEGER NOT NULL, PRIMARY KEY(`id`), FOREIGN KEY(`session_id`) REFERENCES `media_creation_session`(`id`) ON UPDATE NO ACTION ON DELETE CASCADE )")
        connection.execSQL("CREATE INDEX IF NOT EXISTS `index_media_creation_node_session_id` ON `media_creation_node` (`session_id`)")
        connection.execSQL("CREATE TABLE IF NOT EXISTS `media_creation_record` (`id` TEXT NOT NULL, `session_id` TEXT NOT NULL, `node_id` TEXT NOT NULL, `provider_id` TEXT NOT NULL, `provider_name` TEXT NOT NULL, `model_id` TEXT NOT NULL, `kind` TEXT NOT NULL, `prompt` TEXT NOT NULL, `params` TEXT NOT NULL, `inputs` TEXT NOT NULL, `status` TEXT NOT NULL, `task_id` TEXT, `error` TEXT, `outputs` TEXT NOT NULL, `create_at` INTEGER NOT NULL, `update_at` INTEGER NOT NULL, PRIMARY KEY(`id`), FOREIGN KEY(`session_id`) REFERENCES `media_creation_session`(`id`) ON UPDATE NO ACTION ON DELETE CASCADE , FOREIGN KEY(`node_id`) REFERENCES `media_creation_node`(`id`) ON UPDATE NO ACTION ON DELETE CASCADE )")
        connection.execSQL("CREATE INDEX IF NOT EXISTS `index_media_creation_record_session_id` ON `media_creation_record` (`session_id`)")
        connection.execSQL("CREATE INDEX IF NOT EXISTS `index_media_creation_record_node_id` ON `media_creation_record` (`node_id`)")
        connection.execSQL("CREATE TABLE IF NOT EXISTS `translation_history` (`id` TEXT NOT NULL, `source_text` TEXT NOT NULL, `translated_text` TEXT NOT NULL, `target_language` TEXT NOT NULL, `model_id` TEXT NOT NULL, `create_at` INTEGER NOT NULL, PRIMARY KEY(`id`))")
        connection.execSQL("CREATE INDEX IF NOT EXISTS `index_translation_history_create_at` ON `translation_history` (`create_at`)")
        connection.execSQL("CREATE TABLE IF NOT EXISTS `usage_record` (`id` INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL, `created_at` INTEGER NOT NULL, `source` TEXT NOT NULL, `provider_id` TEXT, `model_id` TEXT, `model_name` TEXT, `assistant_id` TEXT, `conversation_id` TEXT, `prompt_tokens` INTEGER NOT NULL, `completion_tokens` INTEGER NOT NULL, `cached_tokens` INTEGER NOT NULL)")
        connection.execSQL("CREATE INDEX IF NOT EXISTS `index_usage_record_created_at` ON `usage_record` (`created_at`)")
        connection.execSQL("CREATE TABLE IF NOT EXISTS room_master_table (id INTEGER PRIMARY KEY,identity_hash TEXT)")
        connection.execSQL("INSERT OR REPLACE INTO room_master_table (id,identity_hash) VALUES(42, '4c94f9b43fb6614c97afcc5e53648650')")
      }

      public override suspend fun dropAllTables(connection: SQLiteConnection) {
        connection.execSQL("DROP TABLE IF EXISTS `ConversationEntity`")
        connection.execSQL("DROP TABLE IF EXISTS `memory_file`")
        connection.execSQL("DROP TABLE IF EXISTS `memory_consolidation`")
        connection.execSQL("DROP TABLE IF EXISTS `GenMediaEntity`")
        connection.execSQL("DROP TABLE IF EXISTS `message_node`")
        connection.execSQL("DROP TABLE IF EXISTS `managed_files`")
        connection.execSQL("DROP TABLE IF EXISTS `favorites`")
        connection.execSQL("DROP TABLE IF EXISTS `workspaces`")
        connection.execSQL("DROP TABLE IF EXISTS `conversation_folder`")
        connection.execSQL("DROP TABLE IF EXISTS `media_creation_session`")
        connection.execSQL("DROP TABLE IF EXISTS `media_creation_node`")
        connection.execSQL("DROP TABLE IF EXISTS `media_creation_record`")
        connection.execSQL("DROP TABLE IF EXISTS `translation_history`")
        connection.execSQL("DROP TABLE IF EXISTS `usage_record`")
      }

      public override suspend fun onCreate(connection: SQLiteConnection) {
      }

      public override suspend fun onOpen(connection: SQLiteConnection) {
        connection.execSQL("PRAGMA foreign_keys = ON")
        internalInitInvalidationTracker(connection)
      }

      public override suspend fun onPreMigrate(connection: SQLiteConnection) {
        dropFtsSyncTriggers(connection)
      }

      public override suspend fun onPostMigrate(connection: SQLiteConnection) {
      }

      public override suspend fun onValidateSchema(connection: SQLiteConnection): RoomOpenDelegate.ValidationResult {
        val _columnsConversationEntity: MutableMap<String, TableInfo.Column> = mutableMapOf()
        _columnsConversationEntity.put("id", TableInfo.Column("id", "TEXT", true, 1, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsConversationEntity.put("assistant_id", TableInfo.Column("assistant_id", "TEXT", true, 0, "'0950e2dc-9bd5-4801-afa3-aa887aa36b4e'", TableInfo.CREATED_FROM_ENTITY))
        _columnsConversationEntity.put("title", TableInfo.Column("title", "TEXT", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsConversationEntity.put("nodes", TableInfo.Column("nodes", "TEXT", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsConversationEntity.put("create_at", TableInfo.Column("create_at", "INTEGER", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsConversationEntity.put("update_at", TableInfo.Column("update_at", "INTEGER", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsConversationEntity.put("suggestions", TableInfo.Column("suggestions", "TEXT", true, 0, "'[]'", TableInfo.CREATED_FROM_ENTITY))
        _columnsConversationEntity.put("is_pinned", TableInfo.Column("is_pinned", "INTEGER", true, 0, "0", TableInfo.CREATED_FROM_ENTITY))
        _columnsConversationEntity.put("custom_system_prompt", TableInfo.Column("custom_system_prompt", "TEXT", true, 0, "''", TableInfo.CREATED_FROM_ENTITY))
        _columnsConversationEntity.put("mode_injection_ids", TableInfo.Column("mode_injection_ids", "TEXT", true, 0, "'[]'", TableInfo.CREATED_FROM_ENTITY))
        _columnsConversationEntity.put("lorebook_ids", TableInfo.Column("lorebook_ids", "TEXT", true, 0, "'[]'", TableInfo.CREATED_FROM_ENTITY))
        _columnsConversationEntity.put("workspace_cwd", TableInfo.Column("workspace_cwd", "TEXT", true, 0, "''", TableInfo.CREATED_FROM_ENTITY))
        _columnsConversationEntity.put("folder_id", TableInfo.Column("folder_id", "TEXT", true, 0, "''", TableInfo.CREATED_FROM_ENTITY))
        _columnsConversationEntity.put("config", TableInfo.Column("config", "TEXT", true, 0, "''", TableInfo.CREATED_FROM_ENTITY))
        val _foreignKeysConversationEntity: MutableSet<TableInfo.ForeignKey> = mutableSetOf()
        val _indicesConversationEntity: MutableSet<TableInfo.Index> = mutableSetOf()
        val _infoConversationEntity: TableInfo = TableInfo("ConversationEntity", _columnsConversationEntity, _foreignKeysConversationEntity, _indicesConversationEntity)
        val _existingConversationEntity: TableInfo = read(connection, "ConversationEntity")
        if (!_infoConversationEntity.equals(_existingConversationEntity)) {
          return RoomOpenDelegate.ValidationResult(false, """
              |ConversationEntity(me.rerere.rikkahub.data.db.entity.ConversationEntity).
              | Expected:
              |""".trimMargin() + _infoConversationEntity + """
              |
              | Found:
              |""".trimMargin() + _existingConversationEntity)
        }
        val _columnsMemoryFile: MutableMap<String, TableInfo.Column> = mutableMapOf()
        _columnsMemoryFile.put("assistant_id", TableInfo.Column("assistant_id", "TEXT", true, 1, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsMemoryFile.put("path", TableInfo.Column("path", "TEXT", true, 2, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsMemoryFile.put("content", TableInfo.Column("content", "TEXT", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsMemoryFile.put("updated_at", TableInfo.Column("updated_at", "INTEGER", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        val _foreignKeysMemoryFile: MutableSet<TableInfo.ForeignKey> = mutableSetOf()
        val _indicesMemoryFile: MutableSet<TableInfo.Index> = mutableSetOf()
        val _infoMemoryFile: TableInfo = TableInfo("memory_file", _columnsMemoryFile, _foreignKeysMemoryFile, _indicesMemoryFile)
        val _existingMemoryFile: TableInfo = read(connection, "memory_file")
        if (!_infoMemoryFile.equals(_existingMemoryFile)) {
          return RoomOpenDelegate.ValidationResult(false, """
              |memory_file(me.rerere.rikkahub.data.db.entity.MemoryFileEntity).
              | Expected:
              |""".trimMargin() + _infoMemoryFile + """
              |
              | Found:
              |""".trimMargin() + _existingMemoryFile)
        }
        val _columnsMemoryConsolidation: MutableMap<String, TableInfo.Column> = mutableMapOf()
        _columnsMemoryConsolidation.put("conversation_id", TableInfo.Column("conversation_id", "TEXT", true, 1, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsMemoryConsolidation.put("consolidated_at", TableInfo.Column("consolidated_at", "INTEGER", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        val _foreignKeysMemoryConsolidation: MutableSet<TableInfo.ForeignKey> = mutableSetOf()
        _foreignKeysMemoryConsolidation.add(TableInfo.ForeignKey("ConversationEntity", "CASCADE", "NO ACTION", listOf("conversation_id"), listOf("id")))
        val _indicesMemoryConsolidation: MutableSet<TableInfo.Index> = mutableSetOf()
        val _infoMemoryConsolidation: TableInfo = TableInfo("memory_consolidation", _columnsMemoryConsolidation, _foreignKeysMemoryConsolidation, _indicesMemoryConsolidation)
        val _existingMemoryConsolidation: TableInfo = read(connection, "memory_consolidation")
        if (!_infoMemoryConsolidation.equals(_existingMemoryConsolidation)) {
          return RoomOpenDelegate.ValidationResult(false, """
              |memory_consolidation(me.rerere.rikkahub.data.db.entity.MemoryConsolidationEntity).
              | Expected:
              |""".trimMargin() + _infoMemoryConsolidation + """
              |
              | Found:
              |""".trimMargin() + _existingMemoryConsolidation)
        }
        val _columnsGenMediaEntity: MutableMap<String, TableInfo.Column> = mutableMapOf()
        _columnsGenMediaEntity.put("id", TableInfo.Column("id", "INTEGER", true, 1, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsGenMediaEntity.put("path", TableInfo.Column("path", "TEXT", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsGenMediaEntity.put("model_id", TableInfo.Column("model_id", "TEXT", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsGenMediaEntity.put("prompt", TableInfo.Column("prompt", "TEXT", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsGenMediaEntity.put("create_at", TableInfo.Column("create_at", "INTEGER", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsGenMediaEntity.put("type", TableInfo.Column("type", "TEXT", true, 0, "'image_generation'", TableInfo.CREATED_FROM_ENTITY))
        _columnsGenMediaEntity.put("source_paths", TableInfo.Column("source_paths", "TEXT", false, 0, null, TableInfo.CREATED_FROM_ENTITY))
        val _foreignKeysGenMediaEntity: MutableSet<TableInfo.ForeignKey> = mutableSetOf()
        val _indicesGenMediaEntity: MutableSet<TableInfo.Index> = mutableSetOf()
        val _infoGenMediaEntity: TableInfo = TableInfo("GenMediaEntity", _columnsGenMediaEntity, _foreignKeysGenMediaEntity, _indicesGenMediaEntity)
        val _existingGenMediaEntity: TableInfo = read(connection, "GenMediaEntity")
        if (!_infoGenMediaEntity.equals(_existingGenMediaEntity)) {
          return RoomOpenDelegate.ValidationResult(false, """
              |GenMediaEntity(me.rerere.rikkahub.data.db.entity.GenMediaEntity).
              | Expected:
              |""".trimMargin() + _infoGenMediaEntity + """
              |
              | Found:
              |""".trimMargin() + _existingGenMediaEntity)
        }
        val _columnsMessageNode: MutableMap<String, TableInfo.Column> = mutableMapOf()
        _columnsMessageNode.put("id", TableInfo.Column("id", "TEXT", true, 1, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsMessageNode.put("conversation_id", TableInfo.Column("conversation_id", "TEXT", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsMessageNode.put("node_index", TableInfo.Column("node_index", "INTEGER", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsMessageNode.put("messages", TableInfo.Column("messages", "TEXT", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsMessageNode.put("select_index", TableInfo.Column("select_index", "INTEGER", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        val _foreignKeysMessageNode: MutableSet<TableInfo.ForeignKey> = mutableSetOf()
        _foreignKeysMessageNode.add(TableInfo.ForeignKey("ConversationEntity", "CASCADE", "NO ACTION", listOf("conversation_id"), listOf("id")))
        val _indicesMessageNode: MutableSet<TableInfo.Index> = mutableSetOf()
        _indicesMessageNode.add(TableInfo.Index("index_message_node_conversation_id_node_index", false, listOf("conversation_id", "node_index"), listOf("ASC", "ASC")))
        val _infoMessageNode: TableInfo = TableInfo("message_node", _columnsMessageNode, _foreignKeysMessageNode, _indicesMessageNode)
        val _existingMessageNode: TableInfo = read(connection, "message_node")
        if (!_infoMessageNode.equals(_existingMessageNode)) {
          return RoomOpenDelegate.ValidationResult(false, """
              |message_node(me.rerere.rikkahub.data.db.entity.MessageNodeEntity).
              | Expected:
              |""".trimMargin() + _infoMessageNode + """
              |
              | Found:
              |""".trimMargin() + _existingMessageNode)
        }
        val _columnsManagedFiles: MutableMap<String, TableInfo.Column> = mutableMapOf()
        _columnsManagedFiles.put("id", TableInfo.Column("id", "INTEGER", true, 1, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsManagedFiles.put("folder", TableInfo.Column("folder", "TEXT", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsManagedFiles.put("relative_path", TableInfo.Column("relative_path", "TEXT", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsManagedFiles.put("display_name", TableInfo.Column("display_name", "TEXT", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsManagedFiles.put("mime_type", TableInfo.Column("mime_type", "TEXT", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsManagedFiles.put("size_bytes", TableInfo.Column("size_bytes", "INTEGER", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsManagedFiles.put("created_at", TableInfo.Column("created_at", "INTEGER", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsManagedFiles.put("updated_at", TableInfo.Column("updated_at", "INTEGER", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        val _foreignKeysManagedFiles: MutableSet<TableInfo.ForeignKey> = mutableSetOf()
        val _indicesManagedFiles: MutableSet<TableInfo.Index> = mutableSetOf()
        _indicesManagedFiles.add(TableInfo.Index("index_managed_files_relative_path", true, listOf("relative_path"), listOf("ASC")))
        _indicesManagedFiles.add(TableInfo.Index("index_managed_files_folder", false, listOf("folder"), listOf("ASC")))
        val _infoManagedFiles: TableInfo = TableInfo("managed_files", _columnsManagedFiles, _foreignKeysManagedFiles, _indicesManagedFiles)
        val _existingManagedFiles: TableInfo = read(connection, "managed_files")
        if (!_infoManagedFiles.equals(_existingManagedFiles)) {
          return RoomOpenDelegate.ValidationResult(false, """
              |managed_files(me.rerere.rikkahub.data.db.entity.ManagedFileEntity).
              | Expected:
              |""".trimMargin() + _infoManagedFiles + """
              |
              | Found:
              |""".trimMargin() + _existingManagedFiles)
        }
        val _columnsFavorites: MutableMap<String, TableInfo.Column> = mutableMapOf()
        _columnsFavorites.put("id", TableInfo.Column("id", "TEXT", true, 1, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsFavorites.put("type", TableInfo.Column("type", "TEXT", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsFavorites.put("ref_key", TableInfo.Column("ref_key", "TEXT", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsFavorites.put("ref_json", TableInfo.Column("ref_json", "TEXT", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsFavorites.put("snapshot_json", TableInfo.Column("snapshot_json", "TEXT", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsFavorites.put("meta_json", TableInfo.Column("meta_json", "TEXT", false, 0, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsFavorites.put("created_at", TableInfo.Column("created_at", "INTEGER", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsFavorites.put("updated_at", TableInfo.Column("updated_at", "INTEGER", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        val _foreignKeysFavorites: MutableSet<TableInfo.ForeignKey> = mutableSetOf()
        val _indicesFavorites: MutableSet<TableInfo.Index> = mutableSetOf()
        _indicesFavorites.add(TableInfo.Index("index_favorites_ref_key", true, listOf("ref_key"), listOf("ASC")))
        _indicesFavorites.add(TableInfo.Index("index_favorites_type", false, listOf("type"), listOf("ASC")))
        _indicesFavorites.add(TableInfo.Index("index_favorites_created_at", false, listOf("created_at"), listOf("ASC")))
        val _infoFavorites: TableInfo = TableInfo("favorites", _columnsFavorites, _foreignKeysFavorites, _indicesFavorites)
        val _existingFavorites: TableInfo = read(connection, "favorites")
        if (!_infoFavorites.equals(_existingFavorites)) {
          return RoomOpenDelegate.ValidationResult(false, """
              |favorites(me.rerere.rikkahub.data.db.entity.FavoriteEntity).
              | Expected:
              |""".trimMargin() + _infoFavorites + """
              |
              | Found:
              |""".trimMargin() + _existingFavorites)
        }
        val _columnsWorkspaces: MutableMap<String, TableInfo.Column> = mutableMapOf()
        _columnsWorkspaces.put("id", TableInfo.Column("id", "TEXT", true, 1, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsWorkspaces.put("name", TableInfo.Column("name", "TEXT", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsWorkspaces.put("root", TableInfo.Column("root", "TEXT", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsWorkspaces.put("shell_status", TableInfo.Column("shell_status", "TEXT", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsWorkspaces.put("created_at", TableInfo.Column("created_at", "INTEGER", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsWorkspaces.put("updated_at", TableInfo.Column("updated_at", "INTEGER", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsWorkspaces.put("last_access_at", TableInfo.Column("last_access_at", "INTEGER", false, 0, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsWorkspaces.put("tool_approvals", TableInfo.Column("tool_approvals", "TEXT", true, 0, "'{}'", TableInfo.CREATED_FROM_ENTITY))
        _columnsWorkspaces.put("shell_compatibility_mode", TableInfo.Column("shell_compatibility_mode", "INTEGER", true, 0, "0", TableInfo.CREATED_FROM_ENTITY))
        _columnsWorkspaces.put("type", TableInfo.Column("type", "TEXT", true, 0, "'LOCAL'", TableInfo.CREATED_FROM_ENTITY))
        _columnsWorkspaces.put("ssh_config", TableInfo.Column("ssh_config", "TEXT", false, 0, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsWorkspaces.put("storage_mounts", TableInfo.Column("storage_mounts", "TEXT", true, 0, "'[]'", TableInfo.CREATED_FROM_ENTITY))
        val _foreignKeysWorkspaces: MutableSet<TableInfo.ForeignKey> = mutableSetOf()
        val _indicesWorkspaces: MutableSet<TableInfo.Index> = mutableSetOf()
        _indicesWorkspaces.add(TableInfo.Index("index_workspaces_root", true, listOf("root"), listOf("ASC")))
        _indicesWorkspaces.add(TableInfo.Index("index_workspaces_updated_at", false, listOf("updated_at"), listOf("ASC")))
        val _infoWorkspaces: TableInfo = TableInfo("workspaces", _columnsWorkspaces, _foreignKeysWorkspaces, _indicesWorkspaces)
        val _existingWorkspaces: TableInfo = read(connection, "workspaces")
        if (!_infoWorkspaces.equals(_existingWorkspaces)) {
          return RoomOpenDelegate.ValidationResult(false, """
              |workspaces(me.rerere.rikkahub.data.db.entity.WorkspaceEntity).
              | Expected:
              |""".trimMargin() + _infoWorkspaces + """
              |
              | Found:
              |""".trimMargin() + _existingWorkspaces)
        }
        val _columnsConversationFolder: MutableMap<String, TableInfo.Column> = mutableMapOf()
        _columnsConversationFolder.put("id", TableInfo.Column("id", "TEXT", true, 1, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsConversationFolder.put("assistant_id", TableInfo.Column("assistant_id", "TEXT", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsConversationFolder.put("name", TableInfo.Column("name", "TEXT", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsConversationFolder.put("sort_index", TableInfo.Column("sort_index", "INTEGER", true, 0, "0", TableInfo.CREATED_FROM_ENTITY))
        _columnsConversationFolder.put("create_at", TableInfo.Column("create_at", "INTEGER", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        val _foreignKeysConversationFolder: MutableSet<TableInfo.ForeignKey> = mutableSetOf()
        val _indicesConversationFolder: MutableSet<TableInfo.Index> = mutableSetOf()
        _indicesConversationFolder.add(TableInfo.Index("index_conversation_folder_assistant_id", false, listOf("assistant_id"), listOf("ASC")))
        val _infoConversationFolder: TableInfo = TableInfo("conversation_folder", _columnsConversationFolder, _foreignKeysConversationFolder, _indicesConversationFolder)
        val _existingConversationFolder: TableInfo = read(connection, "conversation_folder")
        if (!_infoConversationFolder.equals(_existingConversationFolder)) {
          return RoomOpenDelegate.ValidationResult(false, """
              |conversation_folder(me.rerere.rikkahub.data.db.entity.FolderEntity).
              | Expected:
              |""".trimMargin() + _infoConversationFolder + """
              |
              | Found:
              |""".trimMargin() + _existingConversationFolder)
        }
        val _columnsMediaCreationSession: MutableMap<String, TableInfo.Column> = mutableMapOf()
        _columnsMediaCreationSession.put("id", TableInfo.Column("id", "TEXT", true, 1, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsMediaCreationSession.put("title", TableInfo.Column("title", "TEXT", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsMediaCreationSession.put("draft", TableInfo.Column("draft", "TEXT", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsMediaCreationSession.put("create_at", TableInfo.Column("create_at", "INTEGER", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsMediaCreationSession.put("update_at", TableInfo.Column("update_at", "INTEGER", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        val _foreignKeysMediaCreationSession: MutableSet<TableInfo.ForeignKey> = mutableSetOf()
        val _indicesMediaCreationSession: MutableSet<TableInfo.Index> = mutableSetOf()
        val _infoMediaCreationSession: TableInfo = TableInfo("media_creation_session", _columnsMediaCreationSession, _foreignKeysMediaCreationSession, _indicesMediaCreationSession)
        val _existingMediaCreationSession: TableInfo = read(connection, "media_creation_session")
        if (!_infoMediaCreationSession.equals(_existingMediaCreationSession)) {
          return RoomOpenDelegate.ValidationResult(false, """
              |media_creation_session(me.rerere.rikkahub.data.db.entity.MediaCreationSessionEntity).
              | Expected:
              |""".trimMargin() + _infoMediaCreationSession + """
              |
              | Found:
              |""".trimMargin() + _existingMediaCreationSession)
        }
        val _columnsMediaCreationNode: MutableMap<String, TableInfo.Column> = mutableMapOf()
        _columnsMediaCreationNode.put("id", TableInfo.Column("id", "TEXT", true, 1, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsMediaCreationNode.put("session_id", TableInfo.Column("session_id", "TEXT", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsMediaCreationNode.put("selected_record_id", TableInfo.Column("selected_record_id", "TEXT", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsMediaCreationNode.put("create_at", TableInfo.Column("create_at", "INTEGER", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        val _foreignKeysMediaCreationNode: MutableSet<TableInfo.ForeignKey> = mutableSetOf()
        _foreignKeysMediaCreationNode.add(TableInfo.ForeignKey("media_creation_session", "CASCADE", "NO ACTION", listOf("session_id"), listOf("id")))
        val _indicesMediaCreationNode: MutableSet<TableInfo.Index> = mutableSetOf()
        _indicesMediaCreationNode.add(TableInfo.Index("index_media_creation_node_session_id", false, listOf("session_id"), listOf("ASC")))
        val _infoMediaCreationNode: TableInfo = TableInfo("media_creation_node", _columnsMediaCreationNode, _foreignKeysMediaCreationNode, _indicesMediaCreationNode)
        val _existingMediaCreationNode: TableInfo = read(connection, "media_creation_node")
        if (!_infoMediaCreationNode.equals(_existingMediaCreationNode)) {
          return RoomOpenDelegate.ValidationResult(false, """
              |media_creation_node(me.rerere.rikkahub.data.db.entity.MediaCreationNodeEntity).
              | Expected:
              |""".trimMargin() + _infoMediaCreationNode + """
              |
              | Found:
              |""".trimMargin() + _existingMediaCreationNode)
        }
        val _columnsMediaCreationRecord: MutableMap<String, TableInfo.Column> = mutableMapOf()
        _columnsMediaCreationRecord.put("id", TableInfo.Column("id", "TEXT", true, 1, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsMediaCreationRecord.put("session_id", TableInfo.Column("session_id", "TEXT", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsMediaCreationRecord.put("node_id", TableInfo.Column("node_id", "TEXT", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsMediaCreationRecord.put("provider_id", TableInfo.Column("provider_id", "TEXT", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsMediaCreationRecord.put("provider_name", TableInfo.Column("provider_name", "TEXT", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsMediaCreationRecord.put("model_id", TableInfo.Column("model_id", "TEXT", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsMediaCreationRecord.put("kind", TableInfo.Column("kind", "TEXT", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsMediaCreationRecord.put("prompt", TableInfo.Column("prompt", "TEXT", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsMediaCreationRecord.put("params", TableInfo.Column("params", "TEXT", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsMediaCreationRecord.put("inputs", TableInfo.Column("inputs", "TEXT", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsMediaCreationRecord.put("status", TableInfo.Column("status", "TEXT", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsMediaCreationRecord.put("task_id", TableInfo.Column("task_id", "TEXT", false, 0, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsMediaCreationRecord.put("error", TableInfo.Column("error", "TEXT", false, 0, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsMediaCreationRecord.put("outputs", TableInfo.Column("outputs", "TEXT", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsMediaCreationRecord.put("create_at", TableInfo.Column("create_at", "INTEGER", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsMediaCreationRecord.put("update_at", TableInfo.Column("update_at", "INTEGER", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        val _foreignKeysMediaCreationRecord: MutableSet<TableInfo.ForeignKey> = mutableSetOf()
        _foreignKeysMediaCreationRecord.add(TableInfo.ForeignKey("media_creation_session", "CASCADE", "NO ACTION", listOf("session_id"), listOf("id")))
        _foreignKeysMediaCreationRecord.add(TableInfo.ForeignKey("media_creation_node", "CASCADE", "NO ACTION", listOf("node_id"), listOf("id")))
        val _indicesMediaCreationRecord: MutableSet<TableInfo.Index> = mutableSetOf()
        _indicesMediaCreationRecord.add(TableInfo.Index("index_media_creation_record_session_id", false, listOf("session_id"), listOf("ASC")))
        _indicesMediaCreationRecord.add(TableInfo.Index("index_media_creation_record_node_id", false, listOf("node_id"), listOf("ASC")))
        val _infoMediaCreationRecord: TableInfo = TableInfo("media_creation_record", _columnsMediaCreationRecord, _foreignKeysMediaCreationRecord, _indicesMediaCreationRecord)
        val _existingMediaCreationRecord: TableInfo = read(connection, "media_creation_record")
        if (!_infoMediaCreationRecord.equals(_existingMediaCreationRecord)) {
          return RoomOpenDelegate.ValidationResult(false, """
              |media_creation_record(me.rerere.rikkahub.data.db.entity.MediaCreationRecordEntity).
              | Expected:
              |""".trimMargin() + _infoMediaCreationRecord + """
              |
              | Found:
              |""".trimMargin() + _existingMediaCreationRecord)
        }
        val _columnsTranslationHistory: MutableMap<String, TableInfo.Column> = mutableMapOf()
        _columnsTranslationHistory.put("id", TableInfo.Column("id", "TEXT", true, 1, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsTranslationHistory.put("source_text", TableInfo.Column("source_text", "TEXT", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsTranslationHistory.put("translated_text", TableInfo.Column("translated_text", "TEXT", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsTranslationHistory.put("target_language", TableInfo.Column("target_language", "TEXT", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsTranslationHistory.put("model_id", TableInfo.Column("model_id", "TEXT", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsTranslationHistory.put("create_at", TableInfo.Column("create_at", "INTEGER", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        val _foreignKeysTranslationHistory: MutableSet<TableInfo.ForeignKey> = mutableSetOf()
        val _indicesTranslationHistory: MutableSet<TableInfo.Index> = mutableSetOf()
        _indicesTranslationHistory.add(TableInfo.Index("index_translation_history_create_at", false, listOf("create_at"), listOf("ASC")))
        val _infoTranslationHistory: TableInfo = TableInfo("translation_history", _columnsTranslationHistory, _foreignKeysTranslationHistory, _indicesTranslationHistory)
        val _existingTranslationHistory: TableInfo = read(connection, "translation_history")
        if (!_infoTranslationHistory.equals(_existingTranslationHistory)) {
          return RoomOpenDelegate.ValidationResult(false, """
              |translation_history(me.rerere.rikkahub.data.db.entity.TranslationHistoryEntity).
              | Expected:
              |""".trimMargin() + _infoTranslationHistory + """
              |
              | Found:
              |""".trimMargin() + _existingTranslationHistory)
        }
        val _columnsUsageRecord: MutableMap<String, TableInfo.Column> = mutableMapOf()
        _columnsUsageRecord.put("id", TableInfo.Column("id", "INTEGER", true, 1, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsUsageRecord.put("created_at", TableInfo.Column("created_at", "INTEGER", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsUsageRecord.put("source", TableInfo.Column("source", "TEXT", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsUsageRecord.put("provider_id", TableInfo.Column("provider_id", "TEXT", false, 0, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsUsageRecord.put("model_id", TableInfo.Column("model_id", "TEXT", false, 0, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsUsageRecord.put("model_name", TableInfo.Column("model_name", "TEXT", false, 0, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsUsageRecord.put("assistant_id", TableInfo.Column("assistant_id", "TEXT", false, 0, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsUsageRecord.put("conversation_id", TableInfo.Column("conversation_id", "TEXT", false, 0, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsUsageRecord.put("prompt_tokens", TableInfo.Column("prompt_tokens", "INTEGER", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsUsageRecord.put("completion_tokens", TableInfo.Column("completion_tokens", "INTEGER", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        _columnsUsageRecord.put("cached_tokens", TableInfo.Column("cached_tokens", "INTEGER", true, 0, null, TableInfo.CREATED_FROM_ENTITY))
        val _foreignKeysUsageRecord: MutableSet<TableInfo.ForeignKey> = mutableSetOf()
        val _indicesUsageRecord: MutableSet<TableInfo.Index> = mutableSetOf()
        _indicesUsageRecord.add(TableInfo.Index("index_usage_record_created_at", false, listOf("created_at"), listOf("ASC")))
        val _infoUsageRecord: TableInfo = TableInfo("usage_record", _columnsUsageRecord, _foreignKeysUsageRecord, _indicesUsageRecord)
        val _existingUsageRecord: TableInfo = read(connection, "usage_record")
        if (!_infoUsageRecord.equals(_existingUsageRecord)) {
          return RoomOpenDelegate.ValidationResult(false, """
              |usage_record(me.rerere.rikkahub.data.db.entity.UsageRecordEntity).
              | Expected:
              |""".trimMargin() + _infoUsageRecord + """
              |
              | Found:
              |""".trimMargin() + _existingUsageRecord)
        }
        return RoomOpenDelegate.ValidationResult(true, null)
      }
    }
    return _openDelegate
  }

  protected override fun createInvalidationTracker(): InvalidationTracker {
    val _shadowTablesMap: MutableMap<String, String> = mutableMapOf()
    val _viewTables: MutableMap<String, Set<String>> = mutableMapOf()
    return InvalidationTracker(this, _shadowTablesMap, _viewTables, "ConversationEntity", "memory_file", "memory_consolidation", "GenMediaEntity", "message_node", "managed_files", "favorites", "workspaces", "conversation_folder", "media_creation_session", "media_creation_node", "media_creation_record", "translation_history", "usage_record")
  }

  public override suspend fun clearAllTables() {
    performClear(this, true, "ConversationEntity", "memory_file", "memory_consolidation", "GenMediaEntity", "message_node", "managed_files", "favorites", "workspaces", "conversation_folder", "media_creation_session", "media_creation_node", "media_creation_record", "translation_history", "usage_record")
  }

  protected override fun getRequiredColumnTypeConverterClasses(): Map<KClass<*>, List<KClass<*>>> {
    val _columnTypeConvertersMap: MutableMap<KClass<*>, List<KClass<*>>> = mutableMapOf()
    _columnTypeConvertersMap.put(ConversationDAO::class, ConversationDAO_Impl.getRequiredColumnConverters())
    _columnTypeConvertersMap.put(MemoryDAO::class, MemoryDAO_Impl.getRequiredColumnConverters())
    _columnTypeConvertersMap.put(MemoryConsolidationDAO::class, MemoryConsolidationDAO_Impl.getRequiredColumnConverters())
    _columnTypeConvertersMap.put(GenMediaDAO::class, GenMediaDAO_Impl.getRequiredColumnConverters())
    _columnTypeConvertersMap.put(MessageNodeDAO::class, MessageNodeDAO_Impl.getRequiredColumnConverters())
    _columnTypeConvertersMap.put(ManagedFileDAO::class, ManagedFileDAO_Impl.getRequiredColumnConverters())
    _columnTypeConvertersMap.put(FavoriteDAO::class, FavoriteDAO_Impl.getRequiredColumnConverters())
    _columnTypeConvertersMap.put(WorkspaceDAO::class, WorkspaceDAO_Impl.getRequiredColumnConverters())
    _columnTypeConvertersMap.put(FolderDAO::class, FolderDAO_Impl.getRequiredColumnConverters())
    _columnTypeConvertersMap.put(MediaCreationDAO::class, MediaCreationDAO_Impl.getRequiredColumnConverters())
    _columnTypeConvertersMap.put(TranslationHistoryDAO::class, TranslationHistoryDAO_Impl.getRequiredColumnConverters())
    _columnTypeConvertersMap.put(UsageRecordDAO::class, UsageRecordDAO_Impl.getRequiredColumnConverters())
    return _columnTypeConvertersMap
  }

  protected override fun getRequiredDaoReturnTypeConverterClasses(): Map<KClass<*>, List<KClass<*>>> {
    val _daoReturnTypeConvertersMap: MutableMap<KClass<*>, List<KClass<*>>> = mutableMapOf()
    _daoReturnTypeConvertersMap.put(ConversationDAO::class, ConversationDAO_Impl.getRequiredDaoReturnTypeConverters())
    _daoReturnTypeConvertersMap.put(MemoryDAO::class, MemoryDAO_Impl.getRequiredDaoReturnTypeConverters())
    _daoReturnTypeConvertersMap.put(MemoryConsolidationDAO::class, MemoryConsolidationDAO_Impl.getRequiredDaoReturnTypeConverters())
    _daoReturnTypeConvertersMap.put(GenMediaDAO::class, GenMediaDAO_Impl.getRequiredDaoReturnTypeConverters())
    _daoReturnTypeConvertersMap.put(MessageNodeDAO::class, MessageNodeDAO_Impl.getRequiredDaoReturnTypeConverters())
    _daoReturnTypeConvertersMap.put(ManagedFileDAO::class, ManagedFileDAO_Impl.getRequiredDaoReturnTypeConverters())
    _daoReturnTypeConvertersMap.put(FavoriteDAO::class, FavoriteDAO_Impl.getRequiredDaoReturnTypeConverters())
    _daoReturnTypeConvertersMap.put(WorkspaceDAO::class, WorkspaceDAO_Impl.getRequiredDaoReturnTypeConverters())
    _daoReturnTypeConvertersMap.put(FolderDAO::class, FolderDAO_Impl.getRequiredDaoReturnTypeConverters())
    _daoReturnTypeConvertersMap.put(MediaCreationDAO::class, MediaCreationDAO_Impl.getRequiredDaoReturnTypeConverters())
    _daoReturnTypeConvertersMap.put(TranslationHistoryDAO::class, TranslationHistoryDAO_Impl.getRequiredDaoReturnTypeConverters())
    _daoReturnTypeConvertersMap.put(UsageRecordDAO::class, UsageRecordDAO_Impl.getRequiredDaoReturnTypeConverters())
    return _daoReturnTypeConvertersMap
  }

  public override fun getRequiredAutoMigrationSpecClasses(): Set<KClass<out AutoMigrationSpec>> {
    val _autoMigrationSpecsSet: MutableSet<KClass<out AutoMigrationSpec>> = mutableSetOf()
    return _autoMigrationSpecsSet
  }

  public override fun createAutoMigrations(autoMigrationSpecs: Map<KClass<out AutoMigrationSpec>, AutoMigrationSpec>): List<Migration> {
    val _autoMigrations: MutableList<Migration> = mutableListOf()
    _autoMigrations.add(AppDatabase_AutoMigration_1_2_Impl())
    _autoMigrations.add(AppDatabase_AutoMigration_2_3_Impl())
    _autoMigrations.add(AppDatabase_AutoMigration_3_4_Impl())
    _autoMigrations.add(AppDatabase_AutoMigration_4_5_Impl())
    _autoMigrations.add(AppDatabase_AutoMigration_5_6_Impl())
    _autoMigrations.add(AppDatabase_AutoMigration_7_8_Impl())
    _autoMigrations.add(AppDatabase_AutoMigration_8_9_Impl())
    _autoMigrations.add(AppDatabase_AutoMigration_9_10_Impl())
    _autoMigrations.add(AppDatabase_AutoMigration_10_11_Impl())
    _autoMigrations.add(AppDatabase_AutoMigration_12_13_Impl())
    _autoMigrations.add(AppDatabase_AutoMigration_16_17_Impl())
    _autoMigrations.add(AppDatabase_AutoMigration_17_18_Impl())
    _autoMigrations.add(AppDatabase_AutoMigration_18_19_Impl())
    _autoMigrations.add(AppDatabase_AutoMigration_19_20_Impl())
    _autoMigrations.add(AppDatabase_AutoMigration_20_21_Impl())
    _autoMigrations.add(AppDatabase_AutoMigration_21_22_Impl())
    _autoMigrations.add(AppDatabase_AutoMigration_22_23_Impl())
    _autoMigrations.add(AppDatabase_AutoMigration_23_24_Impl())
    _autoMigrations.add(AppDatabase_AutoMigration_24_25_Impl())
    _autoMigrations.add(AppDatabase_AutoMigration_25_26_Impl())
    _autoMigrations.add(AppDatabase_AutoMigration_26_27_Impl())
    _autoMigrations.add(AppDatabase_AutoMigration_28_29_Impl())
    _autoMigrations.add(AppDatabase_AutoMigration_29_30_Impl())
    _autoMigrations.add(AppDatabase_AutoMigration_31_32_Impl())
    _autoMigrations.add(AppDatabase_AutoMigration_33_34_Impl())
    return _autoMigrations
  }

  public override fun conversationDao(): ConversationDAO = _conversationDAO.value

  public override fun memoryDao(): MemoryDAO = _memoryDAO.value

  public override fun memoryConsolidationDao(): MemoryConsolidationDAO = _memoryConsolidationDAO.value

  public override fun genMediaDao(): GenMediaDAO = _genMediaDAO.value

  public override fun messageNodeDao(): MessageNodeDAO = _messageNodeDAO.value

  public override fun managedFileDao(): ManagedFileDAO = _managedFileDAO.value

  public override fun favoriteDao(): FavoriteDAO = _favoriteDAO.value

  public override fun workspaceDao(): WorkspaceDAO = _workspaceDAO.value

  public override fun folderDao(): FolderDAO = _folderDAO.value

  public override fun mediaCreationDao(): MediaCreationDAO = _mediaCreationDAO.value

  public override fun translationHistoryDao(): TranslationHistoryDAO = _translationHistoryDAO.value

  public override fun usageRecordDao(): UsageRecordDAO = _usageRecordDAO.value
}
