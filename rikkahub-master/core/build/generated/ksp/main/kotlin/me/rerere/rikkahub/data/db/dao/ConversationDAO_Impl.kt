package me.rerere.rikkahub.`data`.db.dao

import androidx.room3.EntityDeleteOrUpdateAdapter
import androidx.room3.EntityInsertAdapter
import androidx.room3.RoomDatabase
import androidx.room3.coroutines.createFlow
import androidx.room3.util.getColumnIndexOrThrow
import androidx.room3.util.performSuspending
import androidx.sqlite.SQLiteStatement
import javax.`annotation`.processing.Generated
import kotlin.Boolean
import kotlin.Int
import kotlin.Long
import kotlin.String
import kotlin.Suppress
import kotlin.Unit
import kotlin.collections.List
import kotlin.collections.MutableList
import kotlin.collections.mutableListOf
import kotlin.reflect.KClass
import kotlinx.coroutines.flow.Flow
import me.rerere.rikkahub.`data`.db.entity.ConversationEntity

@Generated(value = ["androidx.room3.RoomProcessor"])
@Suppress(names = ["UNCHECKED_CAST", "DEPRECATION", "REDUNDANT_PROJECTION", "REMOVAL", "MemberExtensionConflict"])
internal class ConversationDAO_Impl(
  __db: RoomDatabase,
) : ConversationDAO {
  private val __db: RoomDatabase

  private val __insertAdapterOfConversationEntity: EntityInsertAdapter<ConversationEntity>

  private val __deleteAdapterOfConversationEntity: EntityDeleteOrUpdateAdapter<ConversationEntity>

  private val __updateAdapterOfConversationEntity: EntityDeleteOrUpdateAdapter<ConversationEntity>
  init {
    this.__db = __db
    this.__insertAdapterOfConversationEntity = object : EntityInsertAdapter<ConversationEntity>() {
      protected override fun createQuery(): String = "INSERT OR ABORT INTO `ConversationEntity` (`id`,`assistant_id`,`title`,`nodes`,`create_at`,`update_at`,`suggestions`,`is_pinned`,`custom_system_prompt`,`mode_injection_ids`,`lorebook_ids`,`workspace_cwd`,`folder_id`,`config`) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?)"

      protected override fun bind(statement: SQLiteStatement, entity: ConversationEntity) {
        statement.bindText(1, entity.id)
        statement.bindText(2, entity.assistantId)
        statement.bindText(3, entity.title)
        statement.bindText(4, entity.nodes)
        statement.bindLong(5, entity.createAt)
        statement.bindLong(6, entity.updateAt)
        statement.bindText(7, entity.chatSuggestions)
        val _tmp: Int = if (entity.isPinned) 1 else 0
        statement.bindLong(8, _tmp.toLong())
        statement.bindText(9, entity.customSystemPrompt)
        statement.bindText(10, entity.modeInjectionIds)
        statement.bindText(11, entity.lorebookIds)
        statement.bindText(12, entity.workspaceCwd)
        statement.bindText(13, entity.folderId)
        statement.bindText(14, entity.config)
      }
    }
    this.__deleteAdapterOfConversationEntity = object : EntityDeleteOrUpdateAdapter<ConversationEntity>() {
      protected override fun createQuery(): String = "DELETE FROM `ConversationEntity` WHERE `id` = ?"

      protected override fun bind(statement: SQLiteStatement, entity: ConversationEntity) {
        statement.bindText(1, entity.id)
      }
    }
    this.__updateAdapterOfConversationEntity = object : EntityDeleteOrUpdateAdapter<ConversationEntity>() {
      protected override fun createQuery(): String = "UPDATE OR ABORT `ConversationEntity` SET `id` = ?,`assistant_id` = ?,`title` = ?,`nodes` = ?,`create_at` = ?,`update_at` = ?,`suggestions` = ?,`is_pinned` = ?,`custom_system_prompt` = ?,`mode_injection_ids` = ?,`lorebook_ids` = ?,`workspace_cwd` = ?,`folder_id` = ?,`config` = ? WHERE `id` = ?"

      protected override fun bind(statement: SQLiteStatement, entity: ConversationEntity) {
        statement.bindText(1, entity.id)
        statement.bindText(2, entity.assistantId)
        statement.bindText(3, entity.title)
        statement.bindText(4, entity.nodes)
        statement.bindLong(5, entity.createAt)
        statement.bindLong(6, entity.updateAt)
        statement.bindText(7, entity.chatSuggestions)
        val _tmp: Int = if (entity.isPinned) 1 else 0
        statement.bindLong(8, _tmp.toLong())
        statement.bindText(9, entity.customSystemPrompt)
        statement.bindText(10, entity.modeInjectionIds)
        statement.bindText(11, entity.lorebookIds)
        statement.bindText(12, entity.workspaceCwd)
        statement.bindText(13, entity.folderId)
        statement.bindText(14, entity.config)
        statement.bindText(15, entity.id)
      }
    }
  }

  public override suspend fun insert(conversation: ConversationEntity): Unit = performSuspending(__db, false, true) { _connection ->
    __insertAdapterOfConversationEntity.insert(_connection, conversation)
  }

  public override suspend fun delete(conversation: ConversationEntity): Unit = performSuspending(__db, false, true) { _connection ->
    __deleteAdapterOfConversationEntity.handle(_connection, conversation)
  }

  public override suspend fun update(conversation: ConversationEntity): Unit = performSuspending(__db, false, true) { _connection ->
    __updateAdapterOfConversationEntity.handle(_connection, conversation)
  }

  public override fun getAll(): Flow<List<ConversationEntity>> {
    val _sql: String = "SELECT * FROM conversationentity ORDER BY is_pinned DESC, update_at DESC"
    return createFlow(__db, false, arrayOf("conversationentity")) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        val _columnIndexOfId: Int = getColumnIndexOrThrow(_stmt, "id")
        val _columnIndexOfAssistantId: Int = getColumnIndexOrThrow(_stmt, "assistant_id")
        val _columnIndexOfTitle: Int = getColumnIndexOrThrow(_stmt, "title")
        val _columnIndexOfNodes: Int = getColumnIndexOrThrow(_stmt, "nodes")
        val _columnIndexOfCreateAt: Int = getColumnIndexOrThrow(_stmt, "create_at")
        val _columnIndexOfUpdateAt: Int = getColumnIndexOrThrow(_stmt, "update_at")
        val _columnIndexOfChatSuggestions: Int = getColumnIndexOrThrow(_stmt, "suggestions")
        val _columnIndexOfIsPinned: Int = getColumnIndexOrThrow(_stmt, "is_pinned")
        val _columnIndexOfCustomSystemPrompt: Int = getColumnIndexOrThrow(_stmt, "custom_system_prompt")
        val _columnIndexOfModeInjectionIds: Int = getColumnIndexOrThrow(_stmt, "mode_injection_ids")
        val _columnIndexOfLorebookIds: Int = getColumnIndexOrThrow(_stmt, "lorebook_ids")
        val _columnIndexOfWorkspaceCwd: Int = getColumnIndexOrThrow(_stmt, "workspace_cwd")
        val _columnIndexOfFolderId: Int = getColumnIndexOrThrow(_stmt, "folder_id")
        val _columnIndexOfConfig: Int = getColumnIndexOrThrow(_stmt, "config")
        val _result: MutableList<ConversationEntity> = mutableListOf()
        while (_stmt.step()) {
          val _item: ConversationEntity
          val _tmpId: String
          _tmpId = _stmt.getText(_columnIndexOfId)
          val _tmpAssistantId: String
          _tmpAssistantId = _stmt.getText(_columnIndexOfAssistantId)
          val _tmpTitle: String
          _tmpTitle = _stmt.getText(_columnIndexOfTitle)
          val _tmpNodes: String
          _tmpNodes = _stmt.getText(_columnIndexOfNodes)
          val _tmpCreateAt: Long
          _tmpCreateAt = _stmt.getLong(_columnIndexOfCreateAt)
          val _tmpUpdateAt: Long
          _tmpUpdateAt = _stmt.getLong(_columnIndexOfUpdateAt)
          val _tmpChatSuggestions: String
          _tmpChatSuggestions = _stmt.getText(_columnIndexOfChatSuggestions)
          val _tmpIsPinned: Boolean
          val _tmp: Int
          _tmp = _stmt.getLong(_columnIndexOfIsPinned).toInt()
          _tmpIsPinned = _tmp != 0
          val _tmpCustomSystemPrompt: String
          _tmpCustomSystemPrompt = _stmt.getText(_columnIndexOfCustomSystemPrompt)
          val _tmpModeInjectionIds: String
          _tmpModeInjectionIds = _stmt.getText(_columnIndexOfModeInjectionIds)
          val _tmpLorebookIds: String
          _tmpLorebookIds = _stmt.getText(_columnIndexOfLorebookIds)
          val _tmpWorkspaceCwd: String
          _tmpWorkspaceCwd = _stmt.getText(_columnIndexOfWorkspaceCwd)
          val _tmpFolderId: String
          _tmpFolderId = _stmt.getText(_columnIndexOfFolderId)
          val _tmpConfig: String
          _tmpConfig = _stmt.getText(_columnIndexOfConfig)
          _item = ConversationEntity(_tmpId,_tmpAssistantId,_tmpTitle,_tmpNodes,_tmpCreateAt,_tmpUpdateAt,_tmpChatSuggestions,_tmpIsPinned,_tmpCustomSystemPrompt,_tmpModeInjectionIds,_tmpLorebookIds,_tmpWorkspaceCwd,_tmpFolderId,_tmpConfig)
          _result.add(_item)
        }
        _result
      } finally {
        _stmt.close()
      }
    }
  }

  public override fun getConversationsOfAssistant(assistantId: String): Flow<List<ConversationEntity>> {
    val _sql: String = "SELECT * FROM conversationentity WHERE assistant_id = ? ORDER BY is_pinned DESC, update_at DESC"
    return createFlow(__db, false, arrayOf("conversationentity")) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindText(_argIndex, assistantId)
        val _columnIndexOfId: Int = getColumnIndexOrThrow(_stmt, "id")
        val _columnIndexOfAssistantId: Int = getColumnIndexOrThrow(_stmt, "assistant_id")
        val _columnIndexOfTitle: Int = getColumnIndexOrThrow(_stmt, "title")
        val _columnIndexOfNodes: Int = getColumnIndexOrThrow(_stmt, "nodes")
        val _columnIndexOfCreateAt: Int = getColumnIndexOrThrow(_stmt, "create_at")
        val _columnIndexOfUpdateAt: Int = getColumnIndexOrThrow(_stmt, "update_at")
        val _columnIndexOfChatSuggestions: Int = getColumnIndexOrThrow(_stmt, "suggestions")
        val _columnIndexOfIsPinned: Int = getColumnIndexOrThrow(_stmt, "is_pinned")
        val _columnIndexOfCustomSystemPrompt: Int = getColumnIndexOrThrow(_stmt, "custom_system_prompt")
        val _columnIndexOfModeInjectionIds: Int = getColumnIndexOrThrow(_stmt, "mode_injection_ids")
        val _columnIndexOfLorebookIds: Int = getColumnIndexOrThrow(_stmt, "lorebook_ids")
        val _columnIndexOfWorkspaceCwd: Int = getColumnIndexOrThrow(_stmt, "workspace_cwd")
        val _columnIndexOfFolderId: Int = getColumnIndexOrThrow(_stmt, "folder_id")
        val _columnIndexOfConfig: Int = getColumnIndexOrThrow(_stmt, "config")
        val _result: MutableList<ConversationEntity> = mutableListOf()
        while (_stmt.step()) {
          val _item: ConversationEntity
          val _tmpId: String
          _tmpId = _stmt.getText(_columnIndexOfId)
          val _tmpAssistantId: String
          _tmpAssistantId = _stmt.getText(_columnIndexOfAssistantId)
          val _tmpTitle: String
          _tmpTitle = _stmt.getText(_columnIndexOfTitle)
          val _tmpNodes: String
          _tmpNodes = _stmt.getText(_columnIndexOfNodes)
          val _tmpCreateAt: Long
          _tmpCreateAt = _stmt.getLong(_columnIndexOfCreateAt)
          val _tmpUpdateAt: Long
          _tmpUpdateAt = _stmt.getLong(_columnIndexOfUpdateAt)
          val _tmpChatSuggestions: String
          _tmpChatSuggestions = _stmt.getText(_columnIndexOfChatSuggestions)
          val _tmpIsPinned: Boolean
          val _tmp: Int
          _tmp = _stmt.getLong(_columnIndexOfIsPinned).toInt()
          _tmpIsPinned = _tmp != 0
          val _tmpCustomSystemPrompt: String
          _tmpCustomSystemPrompt = _stmt.getText(_columnIndexOfCustomSystemPrompt)
          val _tmpModeInjectionIds: String
          _tmpModeInjectionIds = _stmt.getText(_columnIndexOfModeInjectionIds)
          val _tmpLorebookIds: String
          _tmpLorebookIds = _stmt.getText(_columnIndexOfLorebookIds)
          val _tmpWorkspaceCwd: String
          _tmpWorkspaceCwd = _stmt.getText(_columnIndexOfWorkspaceCwd)
          val _tmpFolderId: String
          _tmpFolderId = _stmt.getText(_columnIndexOfFolderId)
          val _tmpConfig: String
          _tmpConfig = _stmt.getText(_columnIndexOfConfig)
          _item = ConversationEntity(_tmpId,_tmpAssistantId,_tmpTitle,_tmpNodes,_tmpCreateAt,_tmpUpdateAt,_tmpChatSuggestions,_tmpIsPinned,_tmpCustomSystemPrompt,_tmpModeInjectionIds,_tmpLorebookIds,_tmpWorkspaceCwd,_tmpFolderId,_tmpConfig)
          _result.add(_item)
        }
        _result
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun getTitlesOfAssistant(assistantId: String): List<String> {
    val _sql: String = "SELECT title FROM conversationentity WHERE assistant_id = ?"
    return performSuspending(__db, true, false) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindText(_argIndex, assistantId)
        val _result: MutableList<String> = mutableListOf()
        while (_stmt.step()) {
          val _item: String
          _item = _stmt.getText(0)
          _result.add(_item)
        }
        _result
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun getRecentConversationsOfAssistant(assistantId: String, limit: Int): List<ConversationEntity> {
    val _sql: String = "SELECT * FROM conversationentity WHERE assistant_id = ? ORDER BY is_pinned DESC, update_at DESC LIMIT ?"
    return performSuspending(__db, true, false) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindText(_argIndex, assistantId)
        _argIndex = 2
        _stmt.bindLong(_argIndex, limit.toLong())
        val _columnIndexOfId: Int = getColumnIndexOrThrow(_stmt, "id")
        val _columnIndexOfAssistantId: Int = getColumnIndexOrThrow(_stmt, "assistant_id")
        val _columnIndexOfTitle: Int = getColumnIndexOrThrow(_stmt, "title")
        val _columnIndexOfNodes: Int = getColumnIndexOrThrow(_stmt, "nodes")
        val _columnIndexOfCreateAt: Int = getColumnIndexOrThrow(_stmt, "create_at")
        val _columnIndexOfUpdateAt: Int = getColumnIndexOrThrow(_stmt, "update_at")
        val _columnIndexOfChatSuggestions: Int = getColumnIndexOrThrow(_stmt, "suggestions")
        val _columnIndexOfIsPinned: Int = getColumnIndexOrThrow(_stmt, "is_pinned")
        val _columnIndexOfCustomSystemPrompt: Int = getColumnIndexOrThrow(_stmt, "custom_system_prompt")
        val _columnIndexOfModeInjectionIds: Int = getColumnIndexOrThrow(_stmt, "mode_injection_ids")
        val _columnIndexOfLorebookIds: Int = getColumnIndexOrThrow(_stmt, "lorebook_ids")
        val _columnIndexOfWorkspaceCwd: Int = getColumnIndexOrThrow(_stmt, "workspace_cwd")
        val _columnIndexOfFolderId: Int = getColumnIndexOrThrow(_stmt, "folder_id")
        val _columnIndexOfConfig: Int = getColumnIndexOrThrow(_stmt, "config")
        val _result: MutableList<ConversationEntity> = mutableListOf()
        while (_stmt.step()) {
          val _item: ConversationEntity
          val _tmpId: String
          _tmpId = _stmt.getText(_columnIndexOfId)
          val _tmpAssistantId: String
          _tmpAssistantId = _stmt.getText(_columnIndexOfAssistantId)
          val _tmpTitle: String
          _tmpTitle = _stmt.getText(_columnIndexOfTitle)
          val _tmpNodes: String
          _tmpNodes = _stmt.getText(_columnIndexOfNodes)
          val _tmpCreateAt: Long
          _tmpCreateAt = _stmt.getLong(_columnIndexOfCreateAt)
          val _tmpUpdateAt: Long
          _tmpUpdateAt = _stmt.getLong(_columnIndexOfUpdateAt)
          val _tmpChatSuggestions: String
          _tmpChatSuggestions = _stmt.getText(_columnIndexOfChatSuggestions)
          val _tmpIsPinned: Boolean
          val _tmp: Int
          _tmp = _stmt.getLong(_columnIndexOfIsPinned).toInt()
          _tmpIsPinned = _tmp != 0
          val _tmpCustomSystemPrompt: String
          _tmpCustomSystemPrompt = _stmt.getText(_columnIndexOfCustomSystemPrompt)
          val _tmpModeInjectionIds: String
          _tmpModeInjectionIds = _stmt.getText(_columnIndexOfModeInjectionIds)
          val _tmpLorebookIds: String
          _tmpLorebookIds = _stmt.getText(_columnIndexOfLorebookIds)
          val _tmpWorkspaceCwd: String
          _tmpWorkspaceCwd = _stmt.getText(_columnIndexOfWorkspaceCwd)
          val _tmpFolderId: String
          _tmpFolderId = _stmt.getText(_columnIndexOfFolderId)
          val _tmpConfig: String
          _tmpConfig = _stmt.getText(_columnIndexOfConfig)
          _item = ConversationEntity(_tmpId,_tmpAssistantId,_tmpTitle,_tmpNodes,_tmpCreateAt,_tmpUpdateAt,_tmpChatSuggestions,_tmpIsPinned,_tmpCustomSystemPrompt,_tmpModeInjectionIds,_tmpLorebookIds,_tmpWorkspaceCwd,_tmpFolderId,_tmpConfig)
          _result.add(_item)
        }
        _result
      } finally {
        _stmt.close()
      }
    }
  }

  public override fun searchConversations(searchText: String): Flow<List<ConversationEntity>> {
    val _sql: String = "SELECT * FROM conversationentity WHERE title LIKE '%' || ? || '%' ORDER BY is_pinned DESC, update_at DESC"
    return createFlow(__db, false, arrayOf("conversationentity")) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindText(_argIndex, searchText)
        val _columnIndexOfId: Int = getColumnIndexOrThrow(_stmt, "id")
        val _columnIndexOfAssistantId: Int = getColumnIndexOrThrow(_stmt, "assistant_id")
        val _columnIndexOfTitle: Int = getColumnIndexOrThrow(_stmt, "title")
        val _columnIndexOfNodes: Int = getColumnIndexOrThrow(_stmt, "nodes")
        val _columnIndexOfCreateAt: Int = getColumnIndexOrThrow(_stmt, "create_at")
        val _columnIndexOfUpdateAt: Int = getColumnIndexOrThrow(_stmt, "update_at")
        val _columnIndexOfChatSuggestions: Int = getColumnIndexOrThrow(_stmt, "suggestions")
        val _columnIndexOfIsPinned: Int = getColumnIndexOrThrow(_stmt, "is_pinned")
        val _columnIndexOfCustomSystemPrompt: Int = getColumnIndexOrThrow(_stmt, "custom_system_prompt")
        val _columnIndexOfModeInjectionIds: Int = getColumnIndexOrThrow(_stmt, "mode_injection_ids")
        val _columnIndexOfLorebookIds: Int = getColumnIndexOrThrow(_stmt, "lorebook_ids")
        val _columnIndexOfWorkspaceCwd: Int = getColumnIndexOrThrow(_stmt, "workspace_cwd")
        val _columnIndexOfFolderId: Int = getColumnIndexOrThrow(_stmt, "folder_id")
        val _columnIndexOfConfig: Int = getColumnIndexOrThrow(_stmt, "config")
        val _result: MutableList<ConversationEntity> = mutableListOf()
        while (_stmt.step()) {
          val _item: ConversationEntity
          val _tmpId: String
          _tmpId = _stmt.getText(_columnIndexOfId)
          val _tmpAssistantId: String
          _tmpAssistantId = _stmt.getText(_columnIndexOfAssistantId)
          val _tmpTitle: String
          _tmpTitle = _stmt.getText(_columnIndexOfTitle)
          val _tmpNodes: String
          _tmpNodes = _stmt.getText(_columnIndexOfNodes)
          val _tmpCreateAt: Long
          _tmpCreateAt = _stmt.getLong(_columnIndexOfCreateAt)
          val _tmpUpdateAt: Long
          _tmpUpdateAt = _stmt.getLong(_columnIndexOfUpdateAt)
          val _tmpChatSuggestions: String
          _tmpChatSuggestions = _stmt.getText(_columnIndexOfChatSuggestions)
          val _tmpIsPinned: Boolean
          val _tmp: Int
          _tmp = _stmt.getLong(_columnIndexOfIsPinned).toInt()
          _tmpIsPinned = _tmp != 0
          val _tmpCustomSystemPrompt: String
          _tmpCustomSystemPrompt = _stmt.getText(_columnIndexOfCustomSystemPrompt)
          val _tmpModeInjectionIds: String
          _tmpModeInjectionIds = _stmt.getText(_columnIndexOfModeInjectionIds)
          val _tmpLorebookIds: String
          _tmpLorebookIds = _stmt.getText(_columnIndexOfLorebookIds)
          val _tmpWorkspaceCwd: String
          _tmpWorkspaceCwd = _stmt.getText(_columnIndexOfWorkspaceCwd)
          val _tmpFolderId: String
          _tmpFolderId = _stmt.getText(_columnIndexOfFolderId)
          val _tmpConfig: String
          _tmpConfig = _stmt.getText(_columnIndexOfConfig)
          _item = ConversationEntity(_tmpId,_tmpAssistantId,_tmpTitle,_tmpNodes,_tmpCreateAt,_tmpUpdateAt,_tmpChatSuggestions,_tmpIsPinned,_tmpCustomSystemPrompt,_tmpModeInjectionIds,_tmpLorebookIds,_tmpWorkspaceCwd,_tmpFolderId,_tmpConfig)
          _result.add(_item)
        }
        _result
      } finally {
        _stmt.close()
      }
    }
  }

  public override fun searchConversationsOfAssistant(assistantId: String, searchText: String): Flow<List<ConversationEntity>> {
    val _sql: String = "SELECT * FROM conversationentity WHERE assistant_id = ? AND title LIKE '%' || ? || '%' ORDER BY is_pinned DESC, update_at DESC"
    return createFlow(__db, false, arrayOf("conversationentity")) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindText(_argIndex, assistantId)
        _argIndex = 2
        _stmt.bindText(_argIndex, searchText)
        val _columnIndexOfId: Int = getColumnIndexOrThrow(_stmt, "id")
        val _columnIndexOfAssistantId: Int = getColumnIndexOrThrow(_stmt, "assistant_id")
        val _columnIndexOfTitle: Int = getColumnIndexOrThrow(_stmt, "title")
        val _columnIndexOfNodes: Int = getColumnIndexOrThrow(_stmt, "nodes")
        val _columnIndexOfCreateAt: Int = getColumnIndexOrThrow(_stmt, "create_at")
        val _columnIndexOfUpdateAt: Int = getColumnIndexOrThrow(_stmt, "update_at")
        val _columnIndexOfChatSuggestions: Int = getColumnIndexOrThrow(_stmt, "suggestions")
        val _columnIndexOfIsPinned: Int = getColumnIndexOrThrow(_stmt, "is_pinned")
        val _columnIndexOfCustomSystemPrompt: Int = getColumnIndexOrThrow(_stmt, "custom_system_prompt")
        val _columnIndexOfModeInjectionIds: Int = getColumnIndexOrThrow(_stmt, "mode_injection_ids")
        val _columnIndexOfLorebookIds: Int = getColumnIndexOrThrow(_stmt, "lorebook_ids")
        val _columnIndexOfWorkspaceCwd: Int = getColumnIndexOrThrow(_stmt, "workspace_cwd")
        val _columnIndexOfFolderId: Int = getColumnIndexOrThrow(_stmt, "folder_id")
        val _columnIndexOfConfig: Int = getColumnIndexOrThrow(_stmt, "config")
        val _result: MutableList<ConversationEntity> = mutableListOf()
        while (_stmt.step()) {
          val _item: ConversationEntity
          val _tmpId: String
          _tmpId = _stmt.getText(_columnIndexOfId)
          val _tmpAssistantId: String
          _tmpAssistantId = _stmt.getText(_columnIndexOfAssistantId)
          val _tmpTitle: String
          _tmpTitle = _stmt.getText(_columnIndexOfTitle)
          val _tmpNodes: String
          _tmpNodes = _stmt.getText(_columnIndexOfNodes)
          val _tmpCreateAt: Long
          _tmpCreateAt = _stmt.getLong(_columnIndexOfCreateAt)
          val _tmpUpdateAt: Long
          _tmpUpdateAt = _stmt.getLong(_columnIndexOfUpdateAt)
          val _tmpChatSuggestions: String
          _tmpChatSuggestions = _stmt.getText(_columnIndexOfChatSuggestions)
          val _tmpIsPinned: Boolean
          val _tmp: Int
          _tmp = _stmt.getLong(_columnIndexOfIsPinned).toInt()
          _tmpIsPinned = _tmp != 0
          val _tmpCustomSystemPrompt: String
          _tmpCustomSystemPrompt = _stmt.getText(_columnIndexOfCustomSystemPrompt)
          val _tmpModeInjectionIds: String
          _tmpModeInjectionIds = _stmt.getText(_columnIndexOfModeInjectionIds)
          val _tmpLorebookIds: String
          _tmpLorebookIds = _stmt.getText(_columnIndexOfLorebookIds)
          val _tmpWorkspaceCwd: String
          _tmpWorkspaceCwd = _stmt.getText(_columnIndexOfWorkspaceCwd)
          val _tmpFolderId: String
          _tmpFolderId = _stmt.getText(_columnIndexOfFolderId)
          val _tmpConfig: String
          _tmpConfig = _stmt.getText(_columnIndexOfConfig)
          _item = ConversationEntity(_tmpId,_tmpAssistantId,_tmpTitle,_tmpNodes,_tmpCreateAt,_tmpUpdateAt,_tmpChatSuggestions,_tmpIsPinned,_tmpCustomSystemPrompt,_tmpModeInjectionIds,_tmpLorebookIds,_tmpWorkspaceCwd,_tmpFolderId,_tmpConfig)
          _result.add(_item)
        }
        _result
      } finally {
        _stmt.close()
      }
    }
  }

  public override fun getConversationFlowById(id: String): Flow<ConversationEntity?> {
    val _sql: String = "SELECT * FROM conversationentity WHERE id = ?"
    return createFlow(__db, false, arrayOf("conversationentity")) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindText(_argIndex, id)
        val _columnIndexOfId: Int = getColumnIndexOrThrow(_stmt, "id")
        val _columnIndexOfAssistantId: Int = getColumnIndexOrThrow(_stmt, "assistant_id")
        val _columnIndexOfTitle: Int = getColumnIndexOrThrow(_stmt, "title")
        val _columnIndexOfNodes: Int = getColumnIndexOrThrow(_stmt, "nodes")
        val _columnIndexOfCreateAt: Int = getColumnIndexOrThrow(_stmt, "create_at")
        val _columnIndexOfUpdateAt: Int = getColumnIndexOrThrow(_stmt, "update_at")
        val _columnIndexOfChatSuggestions: Int = getColumnIndexOrThrow(_stmt, "suggestions")
        val _columnIndexOfIsPinned: Int = getColumnIndexOrThrow(_stmt, "is_pinned")
        val _columnIndexOfCustomSystemPrompt: Int = getColumnIndexOrThrow(_stmt, "custom_system_prompt")
        val _columnIndexOfModeInjectionIds: Int = getColumnIndexOrThrow(_stmt, "mode_injection_ids")
        val _columnIndexOfLorebookIds: Int = getColumnIndexOrThrow(_stmt, "lorebook_ids")
        val _columnIndexOfWorkspaceCwd: Int = getColumnIndexOrThrow(_stmt, "workspace_cwd")
        val _columnIndexOfFolderId: Int = getColumnIndexOrThrow(_stmt, "folder_id")
        val _columnIndexOfConfig: Int = getColumnIndexOrThrow(_stmt, "config")
        val _result: ConversationEntity?
        if (_stmt.step()) {
          val _tmpId: String
          _tmpId = _stmt.getText(_columnIndexOfId)
          val _tmpAssistantId: String
          _tmpAssistantId = _stmt.getText(_columnIndexOfAssistantId)
          val _tmpTitle: String
          _tmpTitle = _stmt.getText(_columnIndexOfTitle)
          val _tmpNodes: String
          _tmpNodes = _stmt.getText(_columnIndexOfNodes)
          val _tmpCreateAt: Long
          _tmpCreateAt = _stmt.getLong(_columnIndexOfCreateAt)
          val _tmpUpdateAt: Long
          _tmpUpdateAt = _stmt.getLong(_columnIndexOfUpdateAt)
          val _tmpChatSuggestions: String
          _tmpChatSuggestions = _stmt.getText(_columnIndexOfChatSuggestions)
          val _tmpIsPinned: Boolean
          val _tmp: Int
          _tmp = _stmt.getLong(_columnIndexOfIsPinned).toInt()
          _tmpIsPinned = _tmp != 0
          val _tmpCustomSystemPrompt: String
          _tmpCustomSystemPrompt = _stmt.getText(_columnIndexOfCustomSystemPrompt)
          val _tmpModeInjectionIds: String
          _tmpModeInjectionIds = _stmt.getText(_columnIndexOfModeInjectionIds)
          val _tmpLorebookIds: String
          _tmpLorebookIds = _stmt.getText(_columnIndexOfLorebookIds)
          val _tmpWorkspaceCwd: String
          _tmpWorkspaceCwd = _stmt.getText(_columnIndexOfWorkspaceCwd)
          val _tmpFolderId: String
          _tmpFolderId = _stmt.getText(_columnIndexOfFolderId)
          val _tmpConfig: String
          _tmpConfig = _stmt.getText(_columnIndexOfConfig)
          _result = ConversationEntity(_tmpId,_tmpAssistantId,_tmpTitle,_tmpNodes,_tmpCreateAt,_tmpUpdateAt,_tmpChatSuggestions,_tmpIsPinned,_tmpCustomSystemPrompt,_tmpModeInjectionIds,_tmpLorebookIds,_tmpWorkspaceCwd,_tmpFolderId,_tmpConfig)
        } else {
          _result = null
        }
        _result
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun getAllIds(): List<String> {
    val _sql: String = "SELECT id FROM conversationentity"
    return performSuspending(__db, true, false) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        val _result: MutableList<String> = mutableListOf()
        while (_stmt.step()) {
          val _item: String
          _item = _stmt.getText(0)
          _result.add(_item)
        }
        _result
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun getConversationById(id: String): ConversationEntity? {
    val _sql: String = "SELECT * FROM conversationentity WHERE id = ?"
    return performSuspending(__db, true, false) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindText(_argIndex, id)
        val _columnIndexOfId: Int = getColumnIndexOrThrow(_stmt, "id")
        val _columnIndexOfAssistantId: Int = getColumnIndexOrThrow(_stmt, "assistant_id")
        val _columnIndexOfTitle: Int = getColumnIndexOrThrow(_stmt, "title")
        val _columnIndexOfNodes: Int = getColumnIndexOrThrow(_stmt, "nodes")
        val _columnIndexOfCreateAt: Int = getColumnIndexOrThrow(_stmt, "create_at")
        val _columnIndexOfUpdateAt: Int = getColumnIndexOrThrow(_stmt, "update_at")
        val _columnIndexOfChatSuggestions: Int = getColumnIndexOrThrow(_stmt, "suggestions")
        val _columnIndexOfIsPinned: Int = getColumnIndexOrThrow(_stmt, "is_pinned")
        val _columnIndexOfCustomSystemPrompt: Int = getColumnIndexOrThrow(_stmt, "custom_system_prompt")
        val _columnIndexOfModeInjectionIds: Int = getColumnIndexOrThrow(_stmt, "mode_injection_ids")
        val _columnIndexOfLorebookIds: Int = getColumnIndexOrThrow(_stmt, "lorebook_ids")
        val _columnIndexOfWorkspaceCwd: Int = getColumnIndexOrThrow(_stmt, "workspace_cwd")
        val _columnIndexOfFolderId: Int = getColumnIndexOrThrow(_stmt, "folder_id")
        val _columnIndexOfConfig: Int = getColumnIndexOrThrow(_stmt, "config")
        val _result: ConversationEntity?
        if (_stmt.step()) {
          val _tmpId: String
          _tmpId = _stmt.getText(_columnIndexOfId)
          val _tmpAssistantId: String
          _tmpAssistantId = _stmt.getText(_columnIndexOfAssistantId)
          val _tmpTitle: String
          _tmpTitle = _stmt.getText(_columnIndexOfTitle)
          val _tmpNodes: String
          _tmpNodes = _stmt.getText(_columnIndexOfNodes)
          val _tmpCreateAt: Long
          _tmpCreateAt = _stmt.getLong(_columnIndexOfCreateAt)
          val _tmpUpdateAt: Long
          _tmpUpdateAt = _stmt.getLong(_columnIndexOfUpdateAt)
          val _tmpChatSuggestions: String
          _tmpChatSuggestions = _stmt.getText(_columnIndexOfChatSuggestions)
          val _tmpIsPinned: Boolean
          val _tmp: Int
          _tmp = _stmt.getLong(_columnIndexOfIsPinned).toInt()
          _tmpIsPinned = _tmp != 0
          val _tmpCustomSystemPrompt: String
          _tmpCustomSystemPrompt = _stmt.getText(_columnIndexOfCustomSystemPrompt)
          val _tmpModeInjectionIds: String
          _tmpModeInjectionIds = _stmt.getText(_columnIndexOfModeInjectionIds)
          val _tmpLorebookIds: String
          _tmpLorebookIds = _stmt.getText(_columnIndexOfLorebookIds)
          val _tmpWorkspaceCwd: String
          _tmpWorkspaceCwd = _stmt.getText(_columnIndexOfWorkspaceCwd)
          val _tmpFolderId: String
          _tmpFolderId = _stmt.getText(_columnIndexOfFolderId)
          val _tmpConfig: String
          _tmpConfig = _stmt.getText(_columnIndexOfConfig)
          _result = ConversationEntity(_tmpId,_tmpAssistantId,_tmpTitle,_tmpNodes,_tmpCreateAt,_tmpUpdateAt,_tmpChatSuggestions,_tmpIsPinned,_tmpCustomSystemPrompt,_tmpModeInjectionIds,_tmpLorebookIds,_tmpWorkspaceCwd,_tmpFolderId,_tmpConfig)
        } else {
          _result = null
        }
        _result
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun existsById(id: String): Boolean {
    val _sql: String = "SELECT EXISTS(SELECT 1 FROM conversationentity WHERE id = ?)"
    return performSuspending(__db, true, false) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindText(_argIndex, id)
        val _result: Boolean
        if (_stmt.step()) {
          val _tmp: Int
          _tmp = _stmt.getLong(0).toInt()
          _result = _tmp != 0
        } else {
          _result = false
        }
        _result
      } finally {
        _stmt.close()
      }
    }
  }

  public override fun getPinnedConversations(): Flow<List<ConversationEntity>> {
    val _sql: String = "SELECT * FROM conversationentity WHERE is_pinned = 1 ORDER BY update_at DESC"
    return createFlow(__db, false, arrayOf("conversationentity")) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        val _columnIndexOfId: Int = getColumnIndexOrThrow(_stmt, "id")
        val _columnIndexOfAssistantId: Int = getColumnIndexOrThrow(_stmt, "assistant_id")
        val _columnIndexOfTitle: Int = getColumnIndexOrThrow(_stmt, "title")
        val _columnIndexOfNodes: Int = getColumnIndexOrThrow(_stmt, "nodes")
        val _columnIndexOfCreateAt: Int = getColumnIndexOrThrow(_stmt, "create_at")
        val _columnIndexOfUpdateAt: Int = getColumnIndexOrThrow(_stmt, "update_at")
        val _columnIndexOfChatSuggestions: Int = getColumnIndexOrThrow(_stmt, "suggestions")
        val _columnIndexOfIsPinned: Int = getColumnIndexOrThrow(_stmt, "is_pinned")
        val _columnIndexOfCustomSystemPrompt: Int = getColumnIndexOrThrow(_stmt, "custom_system_prompt")
        val _columnIndexOfModeInjectionIds: Int = getColumnIndexOrThrow(_stmt, "mode_injection_ids")
        val _columnIndexOfLorebookIds: Int = getColumnIndexOrThrow(_stmt, "lorebook_ids")
        val _columnIndexOfWorkspaceCwd: Int = getColumnIndexOrThrow(_stmt, "workspace_cwd")
        val _columnIndexOfFolderId: Int = getColumnIndexOrThrow(_stmt, "folder_id")
        val _columnIndexOfConfig: Int = getColumnIndexOrThrow(_stmt, "config")
        val _result: MutableList<ConversationEntity> = mutableListOf()
        while (_stmt.step()) {
          val _item: ConversationEntity
          val _tmpId: String
          _tmpId = _stmt.getText(_columnIndexOfId)
          val _tmpAssistantId: String
          _tmpAssistantId = _stmt.getText(_columnIndexOfAssistantId)
          val _tmpTitle: String
          _tmpTitle = _stmt.getText(_columnIndexOfTitle)
          val _tmpNodes: String
          _tmpNodes = _stmt.getText(_columnIndexOfNodes)
          val _tmpCreateAt: Long
          _tmpCreateAt = _stmt.getLong(_columnIndexOfCreateAt)
          val _tmpUpdateAt: Long
          _tmpUpdateAt = _stmt.getLong(_columnIndexOfUpdateAt)
          val _tmpChatSuggestions: String
          _tmpChatSuggestions = _stmt.getText(_columnIndexOfChatSuggestions)
          val _tmpIsPinned: Boolean
          val _tmp: Int
          _tmp = _stmt.getLong(_columnIndexOfIsPinned).toInt()
          _tmpIsPinned = _tmp != 0
          val _tmpCustomSystemPrompt: String
          _tmpCustomSystemPrompt = _stmt.getText(_columnIndexOfCustomSystemPrompt)
          val _tmpModeInjectionIds: String
          _tmpModeInjectionIds = _stmt.getText(_columnIndexOfModeInjectionIds)
          val _tmpLorebookIds: String
          _tmpLorebookIds = _stmt.getText(_columnIndexOfLorebookIds)
          val _tmpWorkspaceCwd: String
          _tmpWorkspaceCwd = _stmt.getText(_columnIndexOfWorkspaceCwd)
          val _tmpFolderId: String
          _tmpFolderId = _stmt.getText(_columnIndexOfFolderId)
          val _tmpConfig: String
          _tmpConfig = _stmt.getText(_columnIndexOfConfig)
          _item = ConversationEntity(_tmpId,_tmpAssistantId,_tmpTitle,_tmpNodes,_tmpCreateAt,_tmpUpdateAt,_tmpChatSuggestions,_tmpIsPinned,_tmpCustomSystemPrompt,_tmpModeInjectionIds,_tmpLorebookIds,_tmpWorkspaceCwd,_tmpFolderId,_tmpConfig)
          _result.add(_item)
        }
        _result
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun countAll(): Int {
    val _sql: String = "SELECT COUNT(*) FROM conversationentity"
    return performSuspending(__db, true, false) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        val _result: Int
        if (_stmt.step()) {
          val _tmp: Int
          _tmp = _stmt.getLong(0).toInt()
          _result = _tmp
        } else {
          _result = 0
        }
        _result
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun countByAssistant(): List<AssistantConversationCount> {
    val _sql: String = "SELECT assistant_id AS assistantId, COUNT(*) AS count FROM conversationentity GROUP BY assistant_id"
    return performSuspending(__db, true, false) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        val _columnIndexOfAssistantId: Int = 0
        val _columnIndexOfCount: Int = 1
        val _result: MutableList<AssistantConversationCount> = mutableListOf()
        while (_stmt.step()) {
          val _item: AssistantConversationCount
          val _tmpAssistantId: String
          _tmpAssistantId = _stmt.getText(_columnIndexOfAssistantId)
          val _tmpCount: Int
          _tmpCount = _stmt.getLong(_columnIndexOfCount).toInt()
          _item = AssistantConversationCount(_tmpAssistantId,_tmpCount)
          _result.add(_item)
        }
        _result
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun getConversationCountPerDay(startMillis: Long): List<ConversationDayCount> {
    val _sql: String = "SELECT strftime('%Y-%m-%d', create_at/1000, 'unixepoch', 'localtime') AS day, COUNT(*) AS count FROM conversationentity WHERE create_at >= ? GROUP BY day"
    return performSuspending(__db, true, false) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindLong(_argIndex, startMillis)
        val _columnIndexOfDay: Int = 0
        val _columnIndexOfCount: Int = 1
        val _result: MutableList<ConversationDayCount> = mutableListOf()
        while (_stmt.step()) {
          val _item: ConversationDayCount
          val _tmpDay: String
          _tmpDay = _stmt.getText(_columnIndexOfDay)
          val _tmpCount: Int
          _tmpCount = _stmt.getLong(_columnIndexOfCount).toInt()
          _item = ConversationDayCount(_tmpDay,_tmpCount)
          _result.add(_item)
        }
        _result
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun resetConversationNodes(id: String) {
    val _sql: String = "UPDATE conversationentity SET nodes = '[]' WHERE id = ?"
    return performSuspending(__db, false, true) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindText(_argIndex, id)
        _stmt.step()
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun deleteById(id: String) {
    val _sql: String = "DELETE FROM conversationentity WHERE id = ?"
    return performSuspending(__db, false, true) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindText(_argIndex, id)
        _stmt.step()
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun deleteAll() {
    val _sql: String = "DELETE FROM conversationentity"
    return performSuspending(__db, false, true) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        _stmt.step()
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun updatePinStatus(id: String, isPinned: Boolean) {
    val _sql: String = "UPDATE conversationentity SET is_pinned = ? WHERE id = ?"
    return performSuspending(__db, false, true) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        val _tmp: Int = if (isPinned) 1 else 0
        _stmt.bindLong(_argIndex, _tmp.toLong())
        _argIndex = 2
        _stmt.bindText(_argIndex, id)
        _stmt.step()
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun updateAssistantId(id: String, assistantId: String) {
    val _sql: String = "UPDATE conversationentity SET assistant_id = ?, folder_id = '' WHERE id = ?"
    return performSuspending(__db, false, true) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindText(_argIndex, assistantId)
        _argIndex = 2
        _stmt.bindText(_argIndex, id)
        _stmt.step()
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun updateFolderId(id: String, folderId: String) {
    val _sql: String = "UPDATE conversationentity SET folder_id = ? WHERE id = ?"
    return performSuspending(__db, false, true) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindText(_argIndex, folderId)
        _argIndex = 2
        _stmt.bindText(_argIndex, id)
        _stmt.step()
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun updateTitle(id: String, title: String) {
    val _sql: String = "UPDATE conversationentity SET title = ? WHERE id = ?"
    return performSuspending(__db, false, true) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindText(_argIndex, title)
        _argIndex = 2
        _stmt.bindText(_argIndex, id)
        _stmt.step()
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun updateCustomSystemPrompt(id: String, customSystemPrompt: String) {
    val _sql: String = "UPDATE conversationentity SET custom_system_prompt = ? WHERE id = ?"
    return performSuspending(__db, false, true) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindText(_argIndex, customSystemPrompt)
        _argIndex = 2
        _stmt.bindText(_argIndex, id)
        _stmt.step()
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun updateChatSuggestions(id: String, chatSuggestions: String) {
    val _sql: String = "UPDATE conversationentity SET suggestions = ? WHERE id = ?"
    return performSuspending(__db, false, true) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindText(_argIndex, chatSuggestions)
        _argIndex = 2
        _stmt.bindText(_argIndex, id)
        _stmt.step()
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun updateConfig(
    id: String,
    config: String,
    modeInjectionIds: String,
    lorebookIds: String,
    workspaceCwd: String,
  ) {
    val _sql: String = "UPDATE conversationentity SET config = ?, mode_injection_ids = ?, lorebook_ids = ?, workspace_cwd = ? WHERE id = ?"
    return performSuspending(__db, false, true) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindText(_argIndex, config)
        _argIndex = 2
        _stmt.bindText(_argIndex, modeInjectionIds)
        _argIndex = 3
        _stmt.bindText(_argIndex, lorebookIds)
        _argIndex = 4
        _stmt.bindText(_argIndex, workspaceCwd)
        _argIndex = 5
        _stmt.bindText(_argIndex, id)
        _stmt.step()
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun clearFolder(folderId: String) {
    val _sql: String = "UPDATE conversationentity SET folder_id = '' WHERE folder_id = ?"
    return performSuspending(__db, false, true) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindText(_argIndex, folderId)
        _stmt.step()
      } finally {
        _stmt.close()
      }
    }
  }

  public companion object {
    public fun getRequiredColumnConverters(): List<KClass<*>> = emptyList()

    public fun getRequiredDaoReturnTypeConverters(): List<KClass<*>> = emptyList()
  }
}
