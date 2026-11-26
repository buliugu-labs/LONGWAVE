package me.rerere.rikkahub.`data`.db.dao

import androidx.room3.EntityDeleteOrUpdateAdapter
import androidx.room3.EntityInsertAdapter
import androidx.room3.RoomDatabase
import androidx.room3.coroutines.createFlow
import androidx.room3.util.appendPlaceholders
import androidx.room3.util.getColumnIndexOrThrow
import androidx.room3.util.performSuspending
import androidx.sqlite.SQLiteStatement
import javax.`annotation`.processing.Generated
import kotlin.Int
import kotlin.Long
import kotlin.String
import kotlin.Suppress
import kotlin.Unit
import kotlin.collections.List
import kotlin.collections.MutableList
import kotlin.collections.mutableListOf
import kotlin.reflect.KClass
import kotlin.text.StringBuilder
import kotlinx.coroutines.flow.Flow
import me.rerere.rikkahub.`data`.db.entity.MediaCreationNodeEntity
import me.rerere.rikkahub.`data`.db.entity.MediaCreationRecordEntity
import me.rerere.rikkahub.`data`.db.entity.MediaCreationRecordWithVersion
import me.rerere.rikkahub.`data`.db.entity.MediaCreationSessionEntity
import me.rerere.rikkahub.`data`.db.entity.MediaCreationSessionWithStats

@Generated(value = ["androidx.room3.RoomProcessor"])
@Suppress(names = ["UNCHECKED_CAST", "DEPRECATION", "REDUNDANT_PROJECTION", "REMOVAL", "MemberExtensionConflict"])
internal class MediaCreationDAO_Impl(
  __db: RoomDatabase,
) : MediaCreationDAO {
  private val __db: RoomDatabase

  private val __insertAdapterOfMediaCreationSessionEntity:
      EntityInsertAdapter<MediaCreationSessionEntity>

  private val __insertAdapterOfMediaCreationNodeEntity: EntityInsertAdapter<MediaCreationNodeEntity>

  private val __insertAdapterOfMediaCreationRecordEntity:
      EntityInsertAdapter<MediaCreationRecordEntity>

  private val __updateAdapterOfMediaCreationSessionEntity:
      EntityDeleteOrUpdateAdapter<MediaCreationSessionEntity>

  private val __updateAdapterOfMediaCreationRecordEntity:
      EntityDeleteOrUpdateAdapter<MediaCreationRecordEntity>
  init {
    this.__db = __db
    this.__insertAdapterOfMediaCreationSessionEntity = object : EntityInsertAdapter<MediaCreationSessionEntity>() {
      protected override fun createQuery(): String = "INSERT OR ABORT INTO `media_creation_session` (`id`,`title`,`draft`,`create_at`,`update_at`) VALUES (?,?,?,?,?)"

      protected override fun bind(statement: SQLiteStatement, entity: MediaCreationSessionEntity) {
        statement.bindText(1, entity.id)
        statement.bindText(2, entity.title)
        statement.bindText(3, entity.draft)
        statement.bindLong(4, entity.createAt)
        statement.bindLong(5, entity.updateAt)
      }
    }
    this.__insertAdapterOfMediaCreationNodeEntity = object : EntityInsertAdapter<MediaCreationNodeEntity>() {
      protected override fun createQuery(): String = "INSERT OR ABORT INTO `media_creation_node` (`id`,`session_id`,`selected_record_id`,`create_at`) VALUES (?,?,?,?)"

      protected override fun bind(statement: SQLiteStatement, entity: MediaCreationNodeEntity) {
        statement.bindText(1, entity.id)
        statement.bindText(2, entity.sessionId)
        statement.bindText(3, entity.selectedRecordId)
        statement.bindLong(4, entity.createAt)
      }
    }
    this.__insertAdapterOfMediaCreationRecordEntity = object : EntityInsertAdapter<MediaCreationRecordEntity>() {
      protected override fun createQuery(): String = "INSERT OR ABORT INTO `media_creation_record` (`id`,`session_id`,`node_id`,`provider_id`,`provider_name`,`model_id`,`kind`,`prompt`,`params`,`inputs`,`status`,`task_id`,`error`,`outputs`,`create_at`,`update_at`) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)"

      protected override fun bind(statement: SQLiteStatement, entity: MediaCreationRecordEntity) {
        statement.bindText(1, entity.id)
        statement.bindText(2, entity.sessionId)
        statement.bindText(3, entity.nodeId)
        statement.bindText(4, entity.providerId)
        statement.bindText(5, entity.providerName)
        statement.bindText(6, entity.modelId)
        statement.bindText(7, entity.kind)
        statement.bindText(8, entity.prompt)
        statement.bindText(9, entity.params)
        statement.bindText(10, entity.inputs)
        statement.bindText(11, entity.status)
        val _tmpTaskId: String? = entity.taskId
        if (_tmpTaskId == null) {
          statement.bindNull(12)
        } else {
          statement.bindText(12, _tmpTaskId)
        }
        val _tmpError: String? = entity.error
        if (_tmpError == null) {
          statement.bindNull(13)
        } else {
          statement.bindText(13, _tmpError)
        }
        statement.bindText(14, entity.outputs)
        statement.bindLong(15, entity.createAt)
        statement.bindLong(16, entity.updateAt)
      }
    }
    this.__updateAdapterOfMediaCreationSessionEntity = object : EntityDeleteOrUpdateAdapter<MediaCreationSessionEntity>() {
      protected override fun createQuery(): String = "UPDATE OR ABORT `media_creation_session` SET `id` = ?,`title` = ?,`draft` = ?,`create_at` = ?,`update_at` = ? WHERE `id` = ?"

      protected override fun bind(statement: SQLiteStatement, entity: MediaCreationSessionEntity) {
        statement.bindText(1, entity.id)
        statement.bindText(2, entity.title)
        statement.bindText(3, entity.draft)
        statement.bindLong(4, entity.createAt)
        statement.bindLong(5, entity.updateAt)
        statement.bindText(6, entity.id)
      }
    }
    this.__updateAdapterOfMediaCreationRecordEntity = object : EntityDeleteOrUpdateAdapter<MediaCreationRecordEntity>() {
      protected override fun createQuery(): String = "UPDATE OR ABORT `media_creation_record` SET `id` = ?,`session_id` = ?,`node_id` = ?,`provider_id` = ?,`provider_name` = ?,`model_id` = ?,`kind` = ?,`prompt` = ?,`params` = ?,`inputs` = ?,`status` = ?,`task_id` = ?,`error` = ?,`outputs` = ?,`create_at` = ?,`update_at` = ? WHERE `id` = ?"

      protected override fun bind(statement: SQLiteStatement, entity: MediaCreationRecordEntity) {
        statement.bindText(1, entity.id)
        statement.bindText(2, entity.sessionId)
        statement.bindText(3, entity.nodeId)
        statement.bindText(4, entity.providerId)
        statement.bindText(5, entity.providerName)
        statement.bindText(6, entity.modelId)
        statement.bindText(7, entity.kind)
        statement.bindText(8, entity.prompt)
        statement.bindText(9, entity.params)
        statement.bindText(10, entity.inputs)
        statement.bindText(11, entity.status)
        val _tmpTaskId: String? = entity.taskId
        if (_tmpTaskId == null) {
          statement.bindNull(12)
        } else {
          statement.bindText(12, _tmpTaskId)
        }
        val _tmpError: String? = entity.error
        if (_tmpError == null) {
          statement.bindNull(13)
        } else {
          statement.bindText(13, _tmpError)
        }
        statement.bindText(14, entity.outputs)
        statement.bindLong(15, entity.createAt)
        statement.bindLong(16, entity.updateAt)
        statement.bindText(17, entity.id)
      }
    }
  }

  public override suspend fun insertSession(session: MediaCreationSessionEntity): Unit = performSuspending(__db, false, true) { _connection ->
    __insertAdapterOfMediaCreationSessionEntity.insert(_connection, session)
  }

  public override suspend fun insertNode(node: MediaCreationNodeEntity): Unit = performSuspending(__db, false, true) { _connection ->
    __insertAdapterOfMediaCreationNodeEntity.insert(_connection, node)
  }

  public override suspend fun insertRecord(record: MediaCreationRecordEntity): Unit = performSuspending(__db, false, true) { _connection ->
    __insertAdapterOfMediaCreationRecordEntity.insert(_connection, record)
  }

  public override suspend fun updateSession(session: MediaCreationSessionEntity): Unit = performSuspending(__db, false, true) { _connection ->
    __updateAdapterOfMediaCreationSessionEntity.handle(_connection, session)
  }

  public override suspend fun updateRecord(record: MediaCreationRecordEntity): Unit = performSuspending(__db, false, true) { _connection ->
    __updateAdapterOfMediaCreationRecordEntity.handle(_connection, record)
  }

  public override fun observeSessions(activeStatuses: List<String>, succeededStatus: String): Flow<List<MediaCreationSessionWithStats>> {
    val _stringBuilder: StringBuilder = StringBuilder()
    _stringBuilder.append("""
        |
        |""".trimMargin())
    _stringBuilder.append("        SELECT s.*,")
    _stringBuilder.append("""
        |
        |""".trimMargin())
    _stringBuilder.append("            (SELECT COUNT(*) FROM media_creation_node n WHERE n.session_id = s.id) AS node_count,")
    _stringBuilder.append("""
        |
        |""".trimMargin())
    _stringBuilder.append("            (SELECT COUNT(*) FROM media_creation_record r")
    _stringBuilder.append("""
        |
        |""".trimMargin())
    _stringBuilder.append("                WHERE r.session_id = s.id AND r.status IN (")
    val _inputSize: Int = activeStatuses.size
    appendPlaceholders(_stringBuilder, _inputSize)
    _stringBuilder.append(")) AS active_count,")
    _stringBuilder.append("""
        |
        |""".trimMargin())
    _stringBuilder.append("            (SELECT r.outputs FROM media_creation_node n")
    _stringBuilder.append("""
        |
        |""".trimMargin())
    _stringBuilder.append("                JOIN media_creation_record r ON r.id = n.selected_record_id")
    _stringBuilder.append("""
        |
        |""".trimMargin())
    _stringBuilder.append("                WHERE n.session_id = s.id AND r.status = ")
    _stringBuilder.append("?")
    _stringBuilder.append("""
        |
        |""".trimMargin())
    _stringBuilder.append("                ORDER BY n.create_at DESC, n.rowid DESC LIMIT 1) AS cover_outputs")
    _stringBuilder.append("""
        |
        |""".trimMargin())
    _stringBuilder.append("        FROM media_creation_session s")
    _stringBuilder.append("""
        |
        |""".trimMargin())
    _stringBuilder.append("        ORDER BY s.update_at DESC")
    _stringBuilder.append("""
        |
        |""".trimMargin())
    _stringBuilder.append("        ")
    val _sql: String = _stringBuilder.toString()
    return createFlow(__db, false, arrayOf("media_creation_node", "media_creation_record", "media_creation_session")) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        for (_item: String in activeStatuses) {
          _stmt.bindText(_argIndex, _item)
          _argIndex++
        }
        _argIndex = 1 + _inputSize
        _stmt.bindText(_argIndex, succeededStatus)
        val _columnIndexOfId: Int = getColumnIndexOrThrow(_stmt, "id")
        val _columnIndexOfTitle: Int = getColumnIndexOrThrow(_stmt, "title")
        val _columnIndexOfDraft: Int = getColumnIndexOrThrow(_stmt, "draft")
        val _columnIndexOfCreateAt: Int = getColumnIndexOrThrow(_stmt, "create_at")
        val _columnIndexOfUpdateAt: Int = getColumnIndexOrThrow(_stmt, "update_at")
        val _columnIndexOfNodeCount: Int = getColumnIndexOrThrow(_stmt, "node_count")
        val _columnIndexOfActiveCount: Int = getColumnIndexOrThrow(_stmt, "active_count")
        val _columnIndexOfCoverOutputs: Int = getColumnIndexOrThrow(_stmt, "cover_outputs")
        val _result: MutableList<MediaCreationSessionWithStats> = mutableListOf()
        while (_stmt.step()) {
          val _item_1: MediaCreationSessionWithStats
          val _tmpNodeCount: Int
          _tmpNodeCount = _stmt.getLong(_columnIndexOfNodeCount).toInt()
          val _tmpActiveCount: Int
          _tmpActiveCount = _stmt.getLong(_columnIndexOfActiveCount).toInt()
          val _tmpCoverOutputs: String?
          if (_stmt.isNull(_columnIndexOfCoverOutputs)) {
            _tmpCoverOutputs = null
          } else {
            _tmpCoverOutputs = _stmt.getText(_columnIndexOfCoverOutputs)
          }
          val _tmpSession: MediaCreationSessionEntity
          val _tmpId: String
          _tmpId = _stmt.getText(_columnIndexOfId)
          val _tmpTitle: String
          _tmpTitle = _stmt.getText(_columnIndexOfTitle)
          val _tmpDraft: String
          _tmpDraft = _stmt.getText(_columnIndexOfDraft)
          val _tmpCreateAt: Long
          _tmpCreateAt = _stmt.getLong(_columnIndexOfCreateAt)
          val _tmpUpdateAt: Long
          _tmpUpdateAt = _stmt.getLong(_columnIndexOfUpdateAt)
          _tmpSession = MediaCreationSessionEntity(_tmpId,_tmpTitle,_tmpDraft,_tmpCreateAt,_tmpUpdateAt)
          _item_1 = MediaCreationSessionWithStats(_tmpSession,_tmpNodeCount,_tmpActiveCount,_tmpCoverOutputs)
          _result.add(_item_1)
        }
        _result
      } finally {
        _stmt.close()
      }
    }
  }

  public override fun observeSession(id: String): Flow<MediaCreationSessionEntity?> {
    val _sql: String = "SELECT * FROM media_creation_session WHERE id = ?"
    return createFlow(__db, false, arrayOf("media_creation_session")) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindText(_argIndex, id)
        val _columnIndexOfId: Int = getColumnIndexOrThrow(_stmt, "id")
        val _columnIndexOfTitle: Int = getColumnIndexOrThrow(_stmt, "title")
        val _columnIndexOfDraft: Int = getColumnIndexOrThrow(_stmt, "draft")
        val _columnIndexOfCreateAt: Int = getColumnIndexOrThrow(_stmt, "create_at")
        val _columnIndexOfUpdateAt: Int = getColumnIndexOrThrow(_stmt, "update_at")
        val _result: MediaCreationSessionEntity?
        if (_stmt.step()) {
          val _tmpId: String
          _tmpId = _stmt.getText(_columnIndexOfId)
          val _tmpTitle: String
          _tmpTitle = _stmt.getText(_columnIndexOfTitle)
          val _tmpDraft: String
          _tmpDraft = _stmt.getText(_columnIndexOfDraft)
          val _tmpCreateAt: Long
          _tmpCreateAt = _stmt.getLong(_columnIndexOfCreateAt)
          val _tmpUpdateAt: Long
          _tmpUpdateAt = _stmt.getLong(_columnIndexOfUpdateAt)
          _result = MediaCreationSessionEntity(_tmpId,_tmpTitle,_tmpDraft,_tmpCreateAt,_tmpUpdateAt)
        } else {
          _result = null
        }
        _result
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun getSession(id: String): MediaCreationSessionEntity? {
    val _sql: String = "SELECT * FROM media_creation_session WHERE id = ?"
    return performSuspending(__db, true, false) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindText(_argIndex, id)
        val _columnIndexOfId: Int = getColumnIndexOrThrow(_stmt, "id")
        val _columnIndexOfTitle: Int = getColumnIndexOrThrow(_stmt, "title")
        val _columnIndexOfDraft: Int = getColumnIndexOrThrow(_stmt, "draft")
        val _columnIndexOfCreateAt: Int = getColumnIndexOrThrow(_stmt, "create_at")
        val _columnIndexOfUpdateAt: Int = getColumnIndexOrThrow(_stmt, "update_at")
        val _result: MediaCreationSessionEntity?
        if (_stmt.step()) {
          val _tmpId: String
          _tmpId = _stmt.getText(_columnIndexOfId)
          val _tmpTitle: String
          _tmpTitle = _stmt.getText(_columnIndexOfTitle)
          val _tmpDraft: String
          _tmpDraft = _stmt.getText(_columnIndexOfDraft)
          val _tmpCreateAt: Long
          _tmpCreateAt = _stmt.getLong(_columnIndexOfCreateAt)
          val _tmpUpdateAt: Long
          _tmpUpdateAt = _stmt.getLong(_columnIndexOfUpdateAt)
          _result = MediaCreationSessionEntity(_tmpId,_tmpTitle,_tmpDraft,_tmpCreateAt,_tmpUpdateAt)
        } else {
          _result = null
        }
        _result
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun getLatestSession(): MediaCreationSessionEntity? {
    val _sql: String = "SELECT * FROM media_creation_session ORDER BY update_at DESC LIMIT 1"
    return performSuspending(__db, true, false) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        val _columnIndexOfId: Int = getColumnIndexOrThrow(_stmt, "id")
        val _columnIndexOfTitle: Int = getColumnIndexOrThrow(_stmt, "title")
        val _columnIndexOfDraft: Int = getColumnIndexOrThrow(_stmt, "draft")
        val _columnIndexOfCreateAt: Int = getColumnIndexOrThrow(_stmt, "create_at")
        val _columnIndexOfUpdateAt: Int = getColumnIndexOrThrow(_stmt, "update_at")
        val _result: MediaCreationSessionEntity?
        if (_stmt.step()) {
          val _tmpId: String
          _tmpId = _stmt.getText(_columnIndexOfId)
          val _tmpTitle: String
          _tmpTitle = _stmt.getText(_columnIndexOfTitle)
          val _tmpDraft: String
          _tmpDraft = _stmt.getText(_columnIndexOfDraft)
          val _tmpCreateAt: Long
          _tmpCreateAt = _stmt.getLong(_columnIndexOfCreateAt)
          val _tmpUpdateAt: Long
          _tmpUpdateAt = _stmt.getLong(_columnIndexOfUpdateAt)
          _result = MediaCreationSessionEntity(_tmpId,_tmpTitle,_tmpDraft,_tmpCreateAt,_tmpUpdateAt)
        } else {
          _result = null
        }
        _result
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun getEmptySession(): MediaCreationSessionEntity? {
    val _sql: String = """
        |
        |        SELECT s.* FROM media_creation_session s
        |        WHERE NOT EXISTS (SELECT 1 FROM media_creation_record r WHERE r.session_id = s.id)
        |        ORDER BY s.update_at DESC LIMIT 1
        |        
        """.trimMargin()
    return performSuspending(__db, true, false) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        val _columnIndexOfId: Int = getColumnIndexOrThrow(_stmt, "id")
        val _columnIndexOfTitle: Int = getColumnIndexOrThrow(_stmt, "title")
        val _columnIndexOfDraft: Int = getColumnIndexOrThrow(_stmt, "draft")
        val _columnIndexOfCreateAt: Int = getColumnIndexOrThrow(_stmt, "create_at")
        val _columnIndexOfUpdateAt: Int = getColumnIndexOrThrow(_stmt, "update_at")
        val _result: MediaCreationSessionEntity?
        if (_stmt.step()) {
          val _tmpId: String
          _tmpId = _stmt.getText(_columnIndexOfId)
          val _tmpTitle: String
          _tmpTitle = _stmt.getText(_columnIndexOfTitle)
          val _tmpDraft: String
          _tmpDraft = _stmt.getText(_columnIndexOfDraft)
          val _tmpCreateAt: Long
          _tmpCreateAt = _stmt.getLong(_columnIndexOfCreateAt)
          val _tmpUpdateAt: Long
          _tmpUpdateAt = _stmt.getLong(_columnIndexOfUpdateAt)
          _result = MediaCreationSessionEntity(_tmpId,_tmpTitle,_tmpDraft,_tmpCreateAt,_tmpUpdateAt)
        } else {
          _result = null
        }
        _result
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun getNodes(
    sessionId: String,
    limit: Int,
    offset: Int,
  ): List<MediaCreationRecordWithVersion> {
    val _sql: String = """
        |
        |        SELECT r.*,
        |            (SELECT COUNT(*) FROM media_creation_record v
        |                WHERE v.node_id = n.id
        |                AND (v.create_at < r.create_at OR (v.create_at = r.create_at AND v.rowid < r.rowid))) AS version_index,
        |            (SELECT COUNT(*) FROM media_creation_record v WHERE v.node_id = n.id) AS version_count
        |        FROM media_creation_node n
        |        JOIN media_creation_record r ON r.id = n.selected_record_id
        |        WHERE n.session_id = ?
        |        ORDER BY n.create_at DESC, n.rowid DESC
        |        LIMIT ? OFFSET ?
        |        
        """.trimMargin()
    return performSuspending(__db, true, false) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindText(_argIndex, sessionId)
        _argIndex = 2
        _stmt.bindLong(_argIndex, limit.toLong())
        _argIndex = 3
        _stmt.bindLong(_argIndex, offset.toLong())
        val _columnIndexOfId: Int = getColumnIndexOrThrow(_stmt, "id")
        val _columnIndexOfSessionId: Int = getColumnIndexOrThrow(_stmt, "session_id")
        val _columnIndexOfNodeId: Int = getColumnIndexOrThrow(_stmt, "node_id")
        val _columnIndexOfProviderId: Int = getColumnIndexOrThrow(_stmt, "provider_id")
        val _columnIndexOfProviderName: Int = getColumnIndexOrThrow(_stmt, "provider_name")
        val _columnIndexOfModelId: Int = getColumnIndexOrThrow(_stmt, "model_id")
        val _columnIndexOfKind: Int = getColumnIndexOrThrow(_stmt, "kind")
        val _columnIndexOfPrompt: Int = getColumnIndexOrThrow(_stmt, "prompt")
        val _columnIndexOfParams: Int = getColumnIndexOrThrow(_stmt, "params")
        val _columnIndexOfInputs: Int = getColumnIndexOrThrow(_stmt, "inputs")
        val _columnIndexOfStatus: Int = getColumnIndexOrThrow(_stmt, "status")
        val _columnIndexOfTaskId: Int = getColumnIndexOrThrow(_stmt, "task_id")
        val _columnIndexOfError: Int = getColumnIndexOrThrow(_stmt, "error")
        val _columnIndexOfOutputs: Int = getColumnIndexOrThrow(_stmt, "outputs")
        val _columnIndexOfCreateAt: Int = getColumnIndexOrThrow(_stmt, "create_at")
        val _columnIndexOfUpdateAt: Int = getColumnIndexOrThrow(_stmt, "update_at")
        val _columnIndexOfVersionIndex: Int = getColumnIndexOrThrow(_stmt, "version_index")
        val _columnIndexOfVersionCount: Int = getColumnIndexOrThrow(_stmt, "version_count")
        val _result: MutableList<MediaCreationRecordWithVersion> = mutableListOf()
        while (_stmt.step()) {
          val _item: MediaCreationRecordWithVersion
          val _tmpVersionIndex: Int
          _tmpVersionIndex = _stmt.getLong(_columnIndexOfVersionIndex).toInt()
          val _tmpVersionCount: Int
          _tmpVersionCount = _stmt.getLong(_columnIndexOfVersionCount).toInt()
          val _tmpRecord: MediaCreationRecordEntity
          val _tmpId: String
          _tmpId = _stmt.getText(_columnIndexOfId)
          val _tmpSessionId: String
          _tmpSessionId = _stmt.getText(_columnIndexOfSessionId)
          val _tmpNodeId: String
          _tmpNodeId = _stmt.getText(_columnIndexOfNodeId)
          val _tmpProviderId: String
          _tmpProviderId = _stmt.getText(_columnIndexOfProviderId)
          val _tmpProviderName: String
          _tmpProviderName = _stmt.getText(_columnIndexOfProviderName)
          val _tmpModelId: String
          _tmpModelId = _stmt.getText(_columnIndexOfModelId)
          val _tmpKind: String
          _tmpKind = _stmt.getText(_columnIndexOfKind)
          val _tmpPrompt: String
          _tmpPrompt = _stmt.getText(_columnIndexOfPrompt)
          val _tmpParams: String
          _tmpParams = _stmt.getText(_columnIndexOfParams)
          val _tmpInputs: String
          _tmpInputs = _stmt.getText(_columnIndexOfInputs)
          val _tmpStatus: String
          _tmpStatus = _stmt.getText(_columnIndexOfStatus)
          val _tmpTaskId: String?
          if (_stmt.isNull(_columnIndexOfTaskId)) {
            _tmpTaskId = null
          } else {
            _tmpTaskId = _stmt.getText(_columnIndexOfTaskId)
          }
          val _tmpError: String?
          if (_stmt.isNull(_columnIndexOfError)) {
            _tmpError = null
          } else {
            _tmpError = _stmt.getText(_columnIndexOfError)
          }
          val _tmpOutputs: String
          _tmpOutputs = _stmt.getText(_columnIndexOfOutputs)
          val _tmpCreateAt: Long
          _tmpCreateAt = _stmt.getLong(_columnIndexOfCreateAt)
          val _tmpUpdateAt: Long
          _tmpUpdateAt = _stmt.getLong(_columnIndexOfUpdateAt)
          _tmpRecord = MediaCreationRecordEntity(_tmpId,_tmpSessionId,_tmpNodeId,_tmpProviderId,_tmpProviderName,_tmpModelId,_tmpKind,_tmpPrompt,_tmpParams,_tmpInputs,_tmpStatus,_tmpTaskId,_tmpError,_tmpOutputs,_tmpCreateAt,_tmpUpdateAt)
          _item = MediaCreationRecordWithVersion(_tmpRecord,_tmpVersionIndex,_tmpVersionCount)
          _result.add(_item)
        }
        _result
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun getNodePosition(id: String): Int {
    val _sql: String = """
        |
        |        SELECT COUNT(*) FROM media_creation_node n
        |        JOIN media_creation_node target ON target.id = ? AND n.session_id = target.session_id
        |        WHERE n.create_at > target.create_at OR (n.create_at = target.create_at AND n.rowid > target.rowid)
        |        
        """.trimMargin()
    return performSuspending(__db, true, false) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindText(_argIndex, id)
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

  public override suspend fun getSelectedRecordsOfSession(sessionId: String): List<MediaCreationRecordEntity> {
    val _sql: String = """
        |
        |        SELECT r.* FROM media_creation_node n
        |        JOIN media_creation_record r ON r.id = n.selected_record_id
        |        WHERE n.session_id = ?
        |        ORDER BY n.create_at, n.rowid
        |        
        """.trimMargin()
    return performSuspending(__db, true, false) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindText(_argIndex, sessionId)
        val _columnIndexOfId: Int = getColumnIndexOrThrow(_stmt, "id")
        val _columnIndexOfSessionId: Int = getColumnIndexOrThrow(_stmt, "session_id")
        val _columnIndexOfNodeId: Int = getColumnIndexOrThrow(_stmt, "node_id")
        val _columnIndexOfProviderId: Int = getColumnIndexOrThrow(_stmt, "provider_id")
        val _columnIndexOfProviderName: Int = getColumnIndexOrThrow(_stmt, "provider_name")
        val _columnIndexOfModelId: Int = getColumnIndexOrThrow(_stmt, "model_id")
        val _columnIndexOfKind: Int = getColumnIndexOrThrow(_stmt, "kind")
        val _columnIndexOfPrompt: Int = getColumnIndexOrThrow(_stmt, "prompt")
        val _columnIndexOfParams: Int = getColumnIndexOrThrow(_stmt, "params")
        val _columnIndexOfInputs: Int = getColumnIndexOrThrow(_stmt, "inputs")
        val _columnIndexOfStatus: Int = getColumnIndexOrThrow(_stmt, "status")
        val _columnIndexOfTaskId: Int = getColumnIndexOrThrow(_stmt, "task_id")
        val _columnIndexOfError: Int = getColumnIndexOrThrow(_stmt, "error")
        val _columnIndexOfOutputs: Int = getColumnIndexOrThrow(_stmt, "outputs")
        val _columnIndexOfCreateAt: Int = getColumnIndexOrThrow(_stmt, "create_at")
        val _columnIndexOfUpdateAt: Int = getColumnIndexOrThrow(_stmt, "update_at")
        val _result: MutableList<MediaCreationRecordEntity> = mutableListOf()
        while (_stmt.step()) {
          val _item: MediaCreationRecordEntity
          val _tmpId: String
          _tmpId = _stmt.getText(_columnIndexOfId)
          val _tmpSessionId: String
          _tmpSessionId = _stmt.getText(_columnIndexOfSessionId)
          val _tmpNodeId: String
          _tmpNodeId = _stmt.getText(_columnIndexOfNodeId)
          val _tmpProviderId: String
          _tmpProviderId = _stmt.getText(_columnIndexOfProviderId)
          val _tmpProviderName: String
          _tmpProviderName = _stmt.getText(_columnIndexOfProviderName)
          val _tmpModelId: String
          _tmpModelId = _stmt.getText(_columnIndexOfModelId)
          val _tmpKind: String
          _tmpKind = _stmt.getText(_columnIndexOfKind)
          val _tmpPrompt: String
          _tmpPrompt = _stmt.getText(_columnIndexOfPrompt)
          val _tmpParams: String
          _tmpParams = _stmt.getText(_columnIndexOfParams)
          val _tmpInputs: String
          _tmpInputs = _stmt.getText(_columnIndexOfInputs)
          val _tmpStatus: String
          _tmpStatus = _stmt.getText(_columnIndexOfStatus)
          val _tmpTaskId: String?
          if (_stmt.isNull(_columnIndexOfTaskId)) {
            _tmpTaskId = null
          } else {
            _tmpTaskId = _stmt.getText(_columnIndexOfTaskId)
          }
          val _tmpError: String?
          if (_stmt.isNull(_columnIndexOfError)) {
            _tmpError = null
          } else {
            _tmpError = _stmt.getText(_columnIndexOfError)
          }
          val _tmpOutputs: String
          _tmpOutputs = _stmt.getText(_columnIndexOfOutputs)
          val _tmpCreateAt: Long
          _tmpCreateAt = _stmt.getLong(_columnIndexOfCreateAt)
          val _tmpUpdateAt: Long
          _tmpUpdateAt = _stmt.getLong(_columnIndexOfUpdateAt)
          _item = MediaCreationRecordEntity(_tmpId,_tmpSessionId,_tmpNodeId,_tmpProviderId,_tmpProviderName,_tmpModelId,_tmpKind,_tmpPrompt,_tmpParams,_tmpInputs,_tmpStatus,_tmpTaskId,_tmpError,_tmpOutputs,_tmpCreateAt,_tmpUpdateAt)
          _result.add(_item)
        }
        _result
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun getNode(id: String): MediaCreationNodeEntity? {
    val _sql: String = "SELECT * FROM media_creation_node WHERE id = ?"
    return performSuspending(__db, true, false) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindText(_argIndex, id)
        val _columnIndexOfId: Int = getColumnIndexOrThrow(_stmt, "id")
        val _columnIndexOfSessionId: Int = getColumnIndexOrThrow(_stmt, "session_id")
        val _columnIndexOfSelectedRecordId: Int = getColumnIndexOrThrow(_stmt, "selected_record_id")
        val _columnIndexOfCreateAt: Int = getColumnIndexOrThrow(_stmt, "create_at")
        val _result: MediaCreationNodeEntity?
        if (_stmt.step()) {
          val _tmpId: String
          _tmpId = _stmt.getText(_columnIndexOfId)
          val _tmpSessionId: String
          _tmpSessionId = _stmt.getText(_columnIndexOfSessionId)
          val _tmpSelectedRecordId: String
          _tmpSelectedRecordId = _stmt.getText(_columnIndexOfSelectedRecordId)
          val _tmpCreateAt: Long
          _tmpCreateAt = _stmt.getLong(_columnIndexOfCreateAt)
          _result = MediaCreationNodeEntity(_tmpId,_tmpSessionId,_tmpSelectedRecordId,_tmpCreateAt)
        } else {
          _result = null
        }
        _result
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun getVersionIds(nodeId: String): List<String> {
    val _sql: String = "SELECT id FROM media_creation_record WHERE node_id = ? ORDER BY create_at, rowid"
    return performSuspending(__db, true, false) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindText(_argIndex, nodeId)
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

  public override suspend fun getRecord(id: String): MediaCreationRecordEntity? {
    val _sql: String = "SELECT * FROM media_creation_record WHERE id = ?"
    return performSuspending(__db, true, false) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindText(_argIndex, id)
        val _columnIndexOfId: Int = getColumnIndexOrThrow(_stmt, "id")
        val _columnIndexOfSessionId: Int = getColumnIndexOrThrow(_stmt, "session_id")
        val _columnIndexOfNodeId: Int = getColumnIndexOrThrow(_stmt, "node_id")
        val _columnIndexOfProviderId: Int = getColumnIndexOrThrow(_stmt, "provider_id")
        val _columnIndexOfProviderName: Int = getColumnIndexOrThrow(_stmt, "provider_name")
        val _columnIndexOfModelId: Int = getColumnIndexOrThrow(_stmt, "model_id")
        val _columnIndexOfKind: Int = getColumnIndexOrThrow(_stmt, "kind")
        val _columnIndexOfPrompt: Int = getColumnIndexOrThrow(_stmt, "prompt")
        val _columnIndexOfParams: Int = getColumnIndexOrThrow(_stmt, "params")
        val _columnIndexOfInputs: Int = getColumnIndexOrThrow(_stmt, "inputs")
        val _columnIndexOfStatus: Int = getColumnIndexOrThrow(_stmt, "status")
        val _columnIndexOfTaskId: Int = getColumnIndexOrThrow(_stmt, "task_id")
        val _columnIndexOfError: Int = getColumnIndexOrThrow(_stmt, "error")
        val _columnIndexOfOutputs: Int = getColumnIndexOrThrow(_stmt, "outputs")
        val _columnIndexOfCreateAt: Int = getColumnIndexOrThrow(_stmt, "create_at")
        val _columnIndexOfUpdateAt: Int = getColumnIndexOrThrow(_stmt, "update_at")
        val _result: MediaCreationRecordEntity?
        if (_stmt.step()) {
          val _tmpId: String
          _tmpId = _stmt.getText(_columnIndexOfId)
          val _tmpSessionId: String
          _tmpSessionId = _stmt.getText(_columnIndexOfSessionId)
          val _tmpNodeId: String
          _tmpNodeId = _stmt.getText(_columnIndexOfNodeId)
          val _tmpProviderId: String
          _tmpProviderId = _stmt.getText(_columnIndexOfProviderId)
          val _tmpProviderName: String
          _tmpProviderName = _stmt.getText(_columnIndexOfProviderName)
          val _tmpModelId: String
          _tmpModelId = _stmt.getText(_columnIndexOfModelId)
          val _tmpKind: String
          _tmpKind = _stmt.getText(_columnIndexOfKind)
          val _tmpPrompt: String
          _tmpPrompt = _stmt.getText(_columnIndexOfPrompt)
          val _tmpParams: String
          _tmpParams = _stmt.getText(_columnIndexOfParams)
          val _tmpInputs: String
          _tmpInputs = _stmt.getText(_columnIndexOfInputs)
          val _tmpStatus: String
          _tmpStatus = _stmt.getText(_columnIndexOfStatus)
          val _tmpTaskId: String?
          if (_stmt.isNull(_columnIndexOfTaskId)) {
            _tmpTaskId = null
          } else {
            _tmpTaskId = _stmt.getText(_columnIndexOfTaskId)
          }
          val _tmpError: String?
          if (_stmt.isNull(_columnIndexOfError)) {
            _tmpError = null
          } else {
            _tmpError = _stmt.getText(_columnIndexOfError)
          }
          val _tmpOutputs: String
          _tmpOutputs = _stmt.getText(_columnIndexOfOutputs)
          val _tmpCreateAt: Long
          _tmpCreateAt = _stmt.getLong(_columnIndexOfCreateAt)
          val _tmpUpdateAt: Long
          _tmpUpdateAt = _stmt.getLong(_columnIndexOfUpdateAt)
          _result = MediaCreationRecordEntity(_tmpId,_tmpSessionId,_tmpNodeId,_tmpProviderId,_tmpProviderName,_tmpModelId,_tmpKind,_tmpPrompt,_tmpParams,_tmpInputs,_tmpStatus,_tmpTaskId,_tmpError,_tmpOutputs,_tmpCreateAt,_tmpUpdateAt)
        } else {
          _result = null
        }
        _result
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun getRecordsOfSession(sessionId: String): List<MediaCreationRecordEntity> {
    val _sql: String = "SELECT * FROM media_creation_record WHERE session_id = ?"
    return performSuspending(__db, true, false) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindText(_argIndex, sessionId)
        val _columnIndexOfId: Int = getColumnIndexOrThrow(_stmt, "id")
        val _columnIndexOfSessionId: Int = getColumnIndexOrThrow(_stmt, "session_id")
        val _columnIndexOfNodeId: Int = getColumnIndexOrThrow(_stmt, "node_id")
        val _columnIndexOfProviderId: Int = getColumnIndexOrThrow(_stmt, "provider_id")
        val _columnIndexOfProviderName: Int = getColumnIndexOrThrow(_stmt, "provider_name")
        val _columnIndexOfModelId: Int = getColumnIndexOrThrow(_stmt, "model_id")
        val _columnIndexOfKind: Int = getColumnIndexOrThrow(_stmt, "kind")
        val _columnIndexOfPrompt: Int = getColumnIndexOrThrow(_stmt, "prompt")
        val _columnIndexOfParams: Int = getColumnIndexOrThrow(_stmt, "params")
        val _columnIndexOfInputs: Int = getColumnIndexOrThrow(_stmt, "inputs")
        val _columnIndexOfStatus: Int = getColumnIndexOrThrow(_stmt, "status")
        val _columnIndexOfTaskId: Int = getColumnIndexOrThrow(_stmt, "task_id")
        val _columnIndexOfError: Int = getColumnIndexOrThrow(_stmt, "error")
        val _columnIndexOfOutputs: Int = getColumnIndexOrThrow(_stmt, "outputs")
        val _columnIndexOfCreateAt: Int = getColumnIndexOrThrow(_stmt, "create_at")
        val _columnIndexOfUpdateAt: Int = getColumnIndexOrThrow(_stmt, "update_at")
        val _result: MutableList<MediaCreationRecordEntity> = mutableListOf()
        while (_stmt.step()) {
          val _item: MediaCreationRecordEntity
          val _tmpId: String
          _tmpId = _stmt.getText(_columnIndexOfId)
          val _tmpSessionId: String
          _tmpSessionId = _stmt.getText(_columnIndexOfSessionId)
          val _tmpNodeId: String
          _tmpNodeId = _stmt.getText(_columnIndexOfNodeId)
          val _tmpProviderId: String
          _tmpProviderId = _stmt.getText(_columnIndexOfProviderId)
          val _tmpProviderName: String
          _tmpProviderName = _stmt.getText(_columnIndexOfProviderName)
          val _tmpModelId: String
          _tmpModelId = _stmt.getText(_columnIndexOfModelId)
          val _tmpKind: String
          _tmpKind = _stmt.getText(_columnIndexOfKind)
          val _tmpPrompt: String
          _tmpPrompt = _stmt.getText(_columnIndexOfPrompt)
          val _tmpParams: String
          _tmpParams = _stmt.getText(_columnIndexOfParams)
          val _tmpInputs: String
          _tmpInputs = _stmt.getText(_columnIndexOfInputs)
          val _tmpStatus: String
          _tmpStatus = _stmt.getText(_columnIndexOfStatus)
          val _tmpTaskId: String?
          if (_stmt.isNull(_columnIndexOfTaskId)) {
            _tmpTaskId = null
          } else {
            _tmpTaskId = _stmt.getText(_columnIndexOfTaskId)
          }
          val _tmpError: String?
          if (_stmt.isNull(_columnIndexOfError)) {
            _tmpError = null
          } else {
            _tmpError = _stmt.getText(_columnIndexOfError)
          }
          val _tmpOutputs: String
          _tmpOutputs = _stmt.getText(_columnIndexOfOutputs)
          val _tmpCreateAt: Long
          _tmpCreateAt = _stmt.getLong(_columnIndexOfCreateAt)
          val _tmpUpdateAt: Long
          _tmpUpdateAt = _stmt.getLong(_columnIndexOfUpdateAt)
          _item = MediaCreationRecordEntity(_tmpId,_tmpSessionId,_tmpNodeId,_tmpProviderId,_tmpProviderName,_tmpModelId,_tmpKind,_tmpPrompt,_tmpParams,_tmpInputs,_tmpStatus,_tmpTaskId,_tmpError,_tmpOutputs,_tmpCreateAt,_tmpUpdateAt)
          _result.add(_item)
        }
        _result
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun getRecordsByStatus(statuses: List<String>): List<MediaCreationRecordEntity> {
    val _stringBuilder: StringBuilder = StringBuilder()
    _stringBuilder.append("SELECT * FROM media_creation_record WHERE status IN (")
    val _inputSize: Int = statuses.size
    appendPlaceholders(_stringBuilder, _inputSize)
    _stringBuilder.append(")")
    val _sql: String = _stringBuilder.toString()
    return performSuspending(__db, true, false) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        for (_item: String in statuses) {
          _stmt.bindText(_argIndex, _item)
          _argIndex++
        }
        val _columnIndexOfId: Int = getColumnIndexOrThrow(_stmt, "id")
        val _columnIndexOfSessionId: Int = getColumnIndexOrThrow(_stmt, "session_id")
        val _columnIndexOfNodeId: Int = getColumnIndexOrThrow(_stmt, "node_id")
        val _columnIndexOfProviderId: Int = getColumnIndexOrThrow(_stmt, "provider_id")
        val _columnIndexOfProviderName: Int = getColumnIndexOrThrow(_stmt, "provider_name")
        val _columnIndexOfModelId: Int = getColumnIndexOrThrow(_stmt, "model_id")
        val _columnIndexOfKind: Int = getColumnIndexOrThrow(_stmt, "kind")
        val _columnIndexOfPrompt: Int = getColumnIndexOrThrow(_stmt, "prompt")
        val _columnIndexOfParams: Int = getColumnIndexOrThrow(_stmt, "params")
        val _columnIndexOfInputs: Int = getColumnIndexOrThrow(_stmt, "inputs")
        val _columnIndexOfStatus: Int = getColumnIndexOrThrow(_stmt, "status")
        val _columnIndexOfTaskId: Int = getColumnIndexOrThrow(_stmt, "task_id")
        val _columnIndexOfError: Int = getColumnIndexOrThrow(_stmt, "error")
        val _columnIndexOfOutputs: Int = getColumnIndexOrThrow(_stmt, "outputs")
        val _columnIndexOfCreateAt: Int = getColumnIndexOrThrow(_stmt, "create_at")
        val _columnIndexOfUpdateAt: Int = getColumnIndexOrThrow(_stmt, "update_at")
        val _result: MutableList<MediaCreationRecordEntity> = mutableListOf()
        while (_stmt.step()) {
          val _item_1: MediaCreationRecordEntity
          val _tmpId: String
          _tmpId = _stmt.getText(_columnIndexOfId)
          val _tmpSessionId: String
          _tmpSessionId = _stmt.getText(_columnIndexOfSessionId)
          val _tmpNodeId: String
          _tmpNodeId = _stmt.getText(_columnIndexOfNodeId)
          val _tmpProviderId: String
          _tmpProviderId = _stmt.getText(_columnIndexOfProviderId)
          val _tmpProviderName: String
          _tmpProviderName = _stmt.getText(_columnIndexOfProviderName)
          val _tmpModelId: String
          _tmpModelId = _stmt.getText(_columnIndexOfModelId)
          val _tmpKind: String
          _tmpKind = _stmt.getText(_columnIndexOfKind)
          val _tmpPrompt: String
          _tmpPrompt = _stmt.getText(_columnIndexOfPrompt)
          val _tmpParams: String
          _tmpParams = _stmt.getText(_columnIndexOfParams)
          val _tmpInputs: String
          _tmpInputs = _stmt.getText(_columnIndexOfInputs)
          val _tmpStatus: String
          _tmpStatus = _stmt.getText(_columnIndexOfStatus)
          val _tmpTaskId: String?
          if (_stmt.isNull(_columnIndexOfTaskId)) {
            _tmpTaskId = null
          } else {
            _tmpTaskId = _stmt.getText(_columnIndexOfTaskId)
          }
          val _tmpError: String?
          if (_stmt.isNull(_columnIndexOfError)) {
            _tmpError = null
          } else {
            _tmpError = _stmt.getText(_columnIndexOfError)
          }
          val _tmpOutputs: String
          _tmpOutputs = _stmt.getText(_columnIndexOfOutputs)
          val _tmpCreateAt: Long
          _tmpCreateAt = _stmt.getLong(_columnIndexOfCreateAt)
          val _tmpUpdateAt: Long
          _tmpUpdateAt = _stmt.getLong(_columnIndexOfUpdateAt)
          _item_1 = MediaCreationRecordEntity(_tmpId,_tmpSessionId,_tmpNodeId,_tmpProviderId,_tmpProviderName,_tmpModelId,_tmpKind,_tmpPrompt,_tmpParams,_tmpInputs,_tmpStatus,_tmpTaskId,_tmpError,_tmpOutputs,_tmpCreateAt,_tmpUpdateAt)
          _result.add(_item_1)
        }
        _result
      } finally {
        _stmt.close()
      }
    }
  }

  public override fun observeRecentRecords(status: String, limit: Int): Flow<List<MediaCreationRecordEntity>> {
    val _sql: String = "SELECT * FROM media_creation_record WHERE status = ? ORDER BY create_at DESC LIMIT ?"
    return createFlow(__db, false, arrayOf("media_creation_record")) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindText(_argIndex, status)
        _argIndex = 2
        _stmt.bindLong(_argIndex, limit.toLong())
        val _columnIndexOfId: Int = getColumnIndexOrThrow(_stmt, "id")
        val _columnIndexOfSessionId: Int = getColumnIndexOrThrow(_stmt, "session_id")
        val _columnIndexOfNodeId: Int = getColumnIndexOrThrow(_stmt, "node_id")
        val _columnIndexOfProviderId: Int = getColumnIndexOrThrow(_stmt, "provider_id")
        val _columnIndexOfProviderName: Int = getColumnIndexOrThrow(_stmt, "provider_name")
        val _columnIndexOfModelId: Int = getColumnIndexOrThrow(_stmt, "model_id")
        val _columnIndexOfKind: Int = getColumnIndexOrThrow(_stmt, "kind")
        val _columnIndexOfPrompt: Int = getColumnIndexOrThrow(_stmt, "prompt")
        val _columnIndexOfParams: Int = getColumnIndexOrThrow(_stmt, "params")
        val _columnIndexOfInputs: Int = getColumnIndexOrThrow(_stmt, "inputs")
        val _columnIndexOfStatus: Int = getColumnIndexOrThrow(_stmt, "status")
        val _columnIndexOfTaskId: Int = getColumnIndexOrThrow(_stmt, "task_id")
        val _columnIndexOfError: Int = getColumnIndexOrThrow(_stmt, "error")
        val _columnIndexOfOutputs: Int = getColumnIndexOrThrow(_stmt, "outputs")
        val _columnIndexOfCreateAt: Int = getColumnIndexOrThrow(_stmt, "create_at")
        val _columnIndexOfUpdateAt: Int = getColumnIndexOrThrow(_stmt, "update_at")
        val _result: MutableList<MediaCreationRecordEntity> = mutableListOf()
        while (_stmt.step()) {
          val _item: MediaCreationRecordEntity
          val _tmpId: String
          _tmpId = _stmt.getText(_columnIndexOfId)
          val _tmpSessionId: String
          _tmpSessionId = _stmt.getText(_columnIndexOfSessionId)
          val _tmpNodeId: String
          _tmpNodeId = _stmt.getText(_columnIndexOfNodeId)
          val _tmpProviderId: String
          _tmpProviderId = _stmt.getText(_columnIndexOfProviderId)
          val _tmpProviderName: String
          _tmpProviderName = _stmt.getText(_columnIndexOfProviderName)
          val _tmpModelId: String
          _tmpModelId = _stmt.getText(_columnIndexOfModelId)
          val _tmpKind: String
          _tmpKind = _stmt.getText(_columnIndexOfKind)
          val _tmpPrompt: String
          _tmpPrompt = _stmt.getText(_columnIndexOfPrompt)
          val _tmpParams: String
          _tmpParams = _stmt.getText(_columnIndexOfParams)
          val _tmpInputs: String
          _tmpInputs = _stmt.getText(_columnIndexOfInputs)
          val _tmpStatus: String
          _tmpStatus = _stmt.getText(_columnIndexOfStatus)
          val _tmpTaskId: String?
          if (_stmt.isNull(_columnIndexOfTaskId)) {
            _tmpTaskId = null
          } else {
            _tmpTaskId = _stmt.getText(_columnIndexOfTaskId)
          }
          val _tmpError: String?
          if (_stmt.isNull(_columnIndexOfError)) {
            _tmpError = null
          } else {
            _tmpError = _stmt.getText(_columnIndexOfError)
          }
          val _tmpOutputs: String
          _tmpOutputs = _stmt.getText(_columnIndexOfOutputs)
          val _tmpCreateAt: Long
          _tmpCreateAt = _stmt.getLong(_columnIndexOfCreateAt)
          val _tmpUpdateAt: Long
          _tmpUpdateAt = _stmt.getLong(_columnIndexOfUpdateAt)
          _item = MediaCreationRecordEntity(_tmpId,_tmpSessionId,_tmpNodeId,_tmpProviderId,_tmpProviderName,_tmpModelId,_tmpKind,_tmpPrompt,_tmpParams,_tmpInputs,_tmpStatus,_tmpTaskId,_tmpError,_tmpOutputs,_tmpCreateAt,_tmpUpdateAt)
          _result.add(_item)
        }
        _result
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun getLatestRecordOfKind(kind: String): MediaCreationRecordEntity? {
    val _sql: String = "SELECT * FROM media_creation_record WHERE kind = ? ORDER BY create_at DESC LIMIT 1"
    return performSuspending(__db, true, false) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindText(_argIndex, kind)
        val _columnIndexOfId: Int = getColumnIndexOrThrow(_stmt, "id")
        val _columnIndexOfSessionId: Int = getColumnIndexOrThrow(_stmt, "session_id")
        val _columnIndexOfNodeId: Int = getColumnIndexOrThrow(_stmt, "node_id")
        val _columnIndexOfProviderId: Int = getColumnIndexOrThrow(_stmt, "provider_id")
        val _columnIndexOfProviderName: Int = getColumnIndexOrThrow(_stmt, "provider_name")
        val _columnIndexOfModelId: Int = getColumnIndexOrThrow(_stmt, "model_id")
        val _columnIndexOfKind: Int = getColumnIndexOrThrow(_stmt, "kind")
        val _columnIndexOfPrompt: Int = getColumnIndexOrThrow(_stmt, "prompt")
        val _columnIndexOfParams: Int = getColumnIndexOrThrow(_stmt, "params")
        val _columnIndexOfInputs: Int = getColumnIndexOrThrow(_stmt, "inputs")
        val _columnIndexOfStatus: Int = getColumnIndexOrThrow(_stmt, "status")
        val _columnIndexOfTaskId: Int = getColumnIndexOrThrow(_stmt, "task_id")
        val _columnIndexOfError: Int = getColumnIndexOrThrow(_stmt, "error")
        val _columnIndexOfOutputs: Int = getColumnIndexOrThrow(_stmt, "outputs")
        val _columnIndexOfCreateAt: Int = getColumnIndexOrThrow(_stmt, "create_at")
        val _columnIndexOfUpdateAt: Int = getColumnIndexOrThrow(_stmt, "update_at")
        val _result: MediaCreationRecordEntity?
        if (_stmt.step()) {
          val _tmpId: String
          _tmpId = _stmt.getText(_columnIndexOfId)
          val _tmpSessionId: String
          _tmpSessionId = _stmt.getText(_columnIndexOfSessionId)
          val _tmpNodeId: String
          _tmpNodeId = _stmt.getText(_columnIndexOfNodeId)
          val _tmpProviderId: String
          _tmpProviderId = _stmt.getText(_columnIndexOfProviderId)
          val _tmpProviderName: String
          _tmpProviderName = _stmt.getText(_columnIndexOfProviderName)
          val _tmpModelId: String
          _tmpModelId = _stmt.getText(_columnIndexOfModelId)
          val _tmpKind: String
          _tmpKind = _stmt.getText(_columnIndexOfKind)
          val _tmpPrompt: String
          _tmpPrompt = _stmt.getText(_columnIndexOfPrompt)
          val _tmpParams: String
          _tmpParams = _stmt.getText(_columnIndexOfParams)
          val _tmpInputs: String
          _tmpInputs = _stmt.getText(_columnIndexOfInputs)
          val _tmpStatus: String
          _tmpStatus = _stmt.getText(_columnIndexOfStatus)
          val _tmpTaskId: String?
          if (_stmt.isNull(_columnIndexOfTaskId)) {
            _tmpTaskId = null
          } else {
            _tmpTaskId = _stmt.getText(_columnIndexOfTaskId)
          }
          val _tmpError: String?
          if (_stmt.isNull(_columnIndexOfError)) {
            _tmpError = null
          } else {
            _tmpError = _stmt.getText(_columnIndexOfError)
          }
          val _tmpOutputs: String
          _tmpOutputs = _stmt.getText(_columnIndexOfOutputs)
          val _tmpCreateAt: Long
          _tmpCreateAt = _stmt.getLong(_columnIndexOfCreateAt)
          val _tmpUpdateAt: Long
          _tmpUpdateAt = _stmt.getLong(_columnIndexOfUpdateAt)
          _result = MediaCreationRecordEntity(_tmpId,_tmpSessionId,_tmpNodeId,_tmpProviderId,_tmpProviderName,_tmpModelId,_tmpKind,_tmpPrompt,_tmpParams,_tmpInputs,_tmpStatus,_tmpTaskId,_tmpError,_tmpOutputs,_tmpCreateAt,_tmpUpdateAt)
        } else {
          _result = null
        }
        _result
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun renameSession(id: String, title: String) {
    val _sql: String = "UPDATE media_creation_session SET title = ? WHERE id = ?"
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

  public override suspend fun updateDraft(id: String, draft: String) {
    val _sql: String = "UPDATE media_creation_session SET draft = ? WHERE id = ?"
    return performSuspending(__db, false, true) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindText(_argIndex, draft)
        _argIndex = 2
        _stmt.bindText(_argIndex, id)
        _stmt.step()
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun deleteSession(id: String) {
    val _sql: String = "DELETE FROM media_creation_session WHERE id = ?"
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

  public override suspend fun selectRecord(id: String, recordId: String) {
    val _sql: String = "UPDATE media_creation_node SET selected_record_id = ? WHERE id = ?"
    return performSuspending(__db, false, true) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindText(_argIndex, recordId)
        _argIndex = 2
        _stmt.bindText(_argIndex, id)
        _stmt.step()
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun deleteNode(id: String) {
    val _sql: String = "DELETE FROM media_creation_node WHERE id = ?"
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

  public override suspend fun deleteRecord(id: String) {
    val _sql: String = "DELETE FROM media_creation_record WHERE id = ?"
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

  public companion object {
    public fun getRequiredColumnConverters(): List<KClass<*>> = emptyList()

    public fun getRequiredDaoReturnTypeConverters(): List<KClass<*>> = emptyList()
  }
}
