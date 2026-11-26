package me.rerere.rikkahub.`data`.db.dao

import androidx.room3.EntityDeleteOrUpdateAdapter
import androidx.room3.EntityInsertAdapter
import androidx.room3.EntityUpsertAdapter
import androidx.room3.RoomDatabase
import androidx.room3.coroutines.createFlow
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
import kotlinx.coroutines.flow.Flow
import me.rerere.rikkahub.`data`.db.entity.MemoryFileEntity

@Generated(value = ["androidx.room3.RoomProcessor"])
@Suppress(names = ["UNCHECKED_CAST", "DEPRECATION", "REDUNDANT_PROJECTION", "REMOVAL", "MemberExtensionConflict"])
internal class MemoryDAO_Impl(
  __db: RoomDatabase,
) : MemoryDAO {
  private val __db: RoomDatabase

  private val __upsertAdapterOfMemoryFileEntity: EntityUpsertAdapter<MemoryFileEntity>
  init {
    this.__db = __db
    this.__upsertAdapterOfMemoryFileEntity = EntityUpsertAdapter<MemoryFileEntity>(object : EntityInsertAdapter<MemoryFileEntity>() {
      protected override fun createQuery(): String = "INSERT INTO `memory_file` (`assistant_id`,`path`,`content`,`updated_at`) VALUES (?,?,?,?)"

      protected override fun bind(statement: SQLiteStatement, entity: MemoryFileEntity) {
        statement.bindText(1, entity.assistantId)
        statement.bindText(2, entity.path)
        statement.bindText(3, entity.content)
        statement.bindLong(4, entity.updatedAt)
      }
    }, object : EntityDeleteOrUpdateAdapter<MemoryFileEntity>() {
      protected override fun createQuery(): String = "UPDATE `memory_file` SET `assistant_id` = ?,`path` = ?,`content` = ?,`updated_at` = ? WHERE `assistant_id` = ? AND `path` = ?"

      protected override fun bind(statement: SQLiteStatement, entity: MemoryFileEntity) {
        statement.bindText(1, entity.assistantId)
        statement.bindText(2, entity.path)
        statement.bindText(3, entity.content)
        statement.bindLong(4, entity.updatedAt)
        statement.bindText(5, entity.assistantId)
        statement.bindText(6, entity.path)
      }
    })
  }

  public override suspend fun upsertFile(`file`: MemoryFileEntity): Unit = performSuspending(__db, false, true) { _connection ->
    __upsertAdapterOfMemoryFileEntity.upsert(_connection, file)
  }

  public override suspend fun upsertFiles(files: List<MemoryFileEntity>): Unit = performSuspending(__db, false, true) { _connection ->
    __upsertAdapterOfMemoryFileEntity.upsert(_connection, files)
  }

  public override fun getFilesOfAssistantFlow(assistantId: String): Flow<List<MemoryFileEntity>> {
    val _sql: String = "SELECT * FROM memory_file WHERE assistant_id = ? ORDER BY path"
    return createFlow(__db, false, arrayOf("memory_file")) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindText(_argIndex, assistantId)
        val _columnIndexOfAssistantId: Int = getColumnIndexOrThrow(_stmt, "assistant_id")
        val _columnIndexOfPath: Int = getColumnIndexOrThrow(_stmt, "path")
        val _columnIndexOfContent: Int = getColumnIndexOrThrow(_stmt, "content")
        val _columnIndexOfUpdatedAt: Int = getColumnIndexOrThrow(_stmt, "updated_at")
        val _result: MutableList<MemoryFileEntity> = mutableListOf()
        while (_stmt.step()) {
          val _item: MemoryFileEntity
          val _tmpAssistantId: String
          _tmpAssistantId = _stmt.getText(_columnIndexOfAssistantId)
          val _tmpPath: String
          _tmpPath = _stmt.getText(_columnIndexOfPath)
          val _tmpContent: String
          _tmpContent = _stmt.getText(_columnIndexOfContent)
          val _tmpUpdatedAt: Long
          _tmpUpdatedAt = _stmt.getLong(_columnIndexOfUpdatedAt)
          _item = MemoryFileEntity(_tmpAssistantId,_tmpPath,_tmpContent,_tmpUpdatedAt)
          _result.add(_item)
        }
        _result
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun getFilesOfAssistant(assistantId: String): List<MemoryFileEntity> {
    val _sql: String = "SELECT * FROM memory_file WHERE assistant_id = ? ORDER BY path"
    return performSuspending(__db, true, false) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindText(_argIndex, assistantId)
        val _columnIndexOfAssistantId: Int = getColumnIndexOrThrow(_stmt, "assistant_id")
        val _columnIndexOfPath: Int = getColumnIndexOrThrow(_stmt, "path")
        val _columnIndexOfContent: Int = getColumnIndexOrThrow(_stmt, "content")
        val _columnIndexOfUpdatedAt: Int = getColumnIndexOrThrow(_stmt, "updated_at")
        val _result: MutableList<MemoryFileEntity> = mutableListOf()
        while (_stmt.step()) {
          val _item: MemoryFileEntity
          val _tmpAssistantId: String
          _tmpAssistantId = _stmt.getText(_columnIndexOfAssistantId)
          val _tmpPath: String
          _tmpPath = _stmt.getText(_columnIndexOfPath)
          val _tmpContent: String
          _tmpContent = _stmt.getText(_columnIndexOfContent)
          val _tmpUpdatedAt: Long
          _tmpUpdatedAt = _stmt.getLong(_columnIndexOfUpdatedAt)
          _item = MemoryFileEntity(_tmpAssistantId,_tmpPath,_tmpContent,_tmpUpdatedAt)
          _result.add(_item)
        }
        _result
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun getFile(assistantId: String, path: String): MemoryFileEntity? {
    val _sql: String = "SELECT * FROM memory_file WHERE assistant_id = ? AND path = ?"
    return performSuspending(__db, true, false) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindText(_argIndex, assistantId)
        _argIndex = 2
        _stmt.bindText(_argIndex, path)
        val _columnIndexOfAssistantId: Int = getColumnIndexOrThrow(_stmt, "assistant_id")
        val _columnIndexOfPath: Int = getColumnIndexOrThrow(_stmt, "path")
        val _columnIndexOfContent: Int = getColumnIndexOrThrow(_stmt, "content")
        val _columnIndexOfUpdatedAt: Int = getColumnIndexOrThrow(_stmt, "updated_at")
        val _result: MemoryFileEntity?
        if (_stmt.step()) {
          val _tmpAssistantId: String
          _tmpAssistantId = _stmt.getText(_columnIndexOfAssistantId)
          val _tmpPath: String
          _tmpPath = _stmt.getText(_columnIndexOfPath)
          val _tmpContent: String
          _tmpContent = _stmt.getText(_columnIndexOfContent)
          val _tmpUpdatedAt: Long
          _tmpUpdatedAt = _stmt.getLong(_columnIndexOfUpdatedAt)
          _result = MemoryFileEntity(_tmpAssistantId,_tmpPath,_tmpContent,_tmpUpdatedAt)
        } else {
          _result = null
        }
        _result
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun deleteFile(assistantId: String, path: String) {
    val _sql: String = "DELETE FROM memory_file WHERE assistant_id = ? AND path = ?"
    return performSuspending(__db, false, true) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindText(_argIndex, assistantId)
        _argIndex = 2
        _stmt.bindText(_argIndex, path)
        _stmt.step()
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun deleteFilesOfAssistant(assistantId: String) {
    val _sql: String = "DELETE FROM memory_file WHERE assistant_id = ?"
    return performSuspending(__db, false, true) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindText(_argIndex, assistantId)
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
