package me.rerere.rikkahub.`data`.db.dao

import androidx.room3.EntityDeleteOrUpdateAdapter
import androidx.room3.EntityInsertAdapter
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
import me.rerere.rikkahub.`data`.db.entity.FolderEntity

@Generated(value = ["androidx.room3.RoomProcessor"])
@Suppress(names = ["UNCHECKED_CAST", "DEPRECATION", "REDUNDANT_PROJECTION", "REMOVAL", "MemberExtensionConflict"])
internal class FolderDAO_Impl(
  __db: RoomDatabase,
) : FolderDAO {
  private val __db: RoomDatabase

  private val __insertAdapterOfFolderEntity: EntityInsertAdapter<FolderEntity>

  private val __deleteAdapterOfFolderEntity: EntityDeleteOrUpdateAdapter<FolderEntity>

  private val __updateAdapterOfFolderEntity: EntityDeleteOrUpdateAdapter<FolderEntity>
  init {
    this.__db = __db
    this.__insertAdapterOfFolderEntity = object : EntityInsertAdapter<FolderEntity>() {
      protected override fun createQuery(): String = "INSERT OR REPLACE INTO `conversation_folder` (`id`,`assistant_id`,`name`,`sort_index`,`create_at`) VALUES (?,?,?,?,?)"

      protected override fun bind(statement: SQLiteStatement, entity: FolderEntity) {
        statement.bindText(1, entity.id)
        statement.bindText(2, entity.assistantId)
        statement.bindText(3, entity.name)
        statement.bindLong(4, entity.sortIndex.toLong())
        statement.bindLong(5, entity.createAt)
      }
    }
    this.__deleteAdapterOfFolderEntity = object : EntityDeleteOrUpdateAdapter<FolderEntity>() {
      protected override fun createQuery(): String = "DELETE FROM `conversation_folder` WHERE `id` = ?"

      protected override fun bind(statement: SQLiteStatement, entity: FolderEntity) {
        statement.bindText(1, entity.id)
      }
    }
    this.__updateAdapterOfFolderEntity = object : EntityDeleteOrUpdateAdapter<FolderEntity>() {
      protected override fun createQuery(): String = "UPDATE OR ABORT `conversation_folder` SET `id` = ?,`assistant_id` = ?,`name` = ?,`sort_index` = ?,`create_at` = ? WHERE `id` = ?"

      protected override fun bind(statement: SQLiteStatement, entity: FolderEntity) {
        statement.bindText(1, entity.id)
        statement.bindText(2, entity.assistantId)
        statement.bindText(3, entity.name)
        statement.bindLong(4, entity.sortIndex.toLong())
        statement.bindLong(5, entity.createAt)
        statement.bindText(6, entity.id)
      }
    }
  }

  public override suspend fun insert(folder: FolderEntity): Unit = performSuspending(__db, false, true) { _connection ->
    __insertAdapterOfFolderEntity.insert(_connection, folder)
  }

  public override suspend fun delete(folder: FolderEntity): Unit = performSuspending(__db, false, true) { _connection ->
    __deleteAdapterOfFolderEntity.handle(_connection, folder)
  }

  public override suspend fun update(folder: FolderEntity): Unit = performSuspending(__db, false, true) { _connection ->
    __updateAdapterOfFolderEntity.handle(_connection, folder)
  }

  public override fun getFoldersOfAssistant(assistantId: String): Flow<List<FolderEntity>> {
    val _sql: String = "SELECT * FROM conversation_folder WHERE assistant_id = ? ORDER BY sort_index ASC, create_at ASC"
    return createFlow(__db, false, arrayOf("conversation_folder")) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindText(_argIndex, assistantId)
        val _columnIndexOfId: Int = getColumnIndexOrThrow(_stmt, "id")
        val _columnIndexOfAssistantId: Int = getColumnIndexOrThrow(_stmt, "assistant_id")
        val _columnIndexOfName: Int = getColumnIndexOrThrow(_stmt, "name")
        val _columnIndexOfSortIndex: Int = getColumnIndexOrThrow(_stmt, "sort_index")
        val _columnIndexOfCreateAt: Int = getColumnIndexOrThrow(_stmt, "create_at")
        val _result: MutableList<FolderEntity> = mutableListOf()
        while (_stmt.step()) {
          val _item: FolderEntity
          val _tmpId: String
          _tmpId = _stmt.getText(_columnIndexOfId)
          val _tmpAssistantId: String
          _tmpAssistantId = _stmt.getText(_columnIndexOfAssistantId)
          val _tmpName: String
          _tmpName = _stmt.getText(_columnIndexOfName)
          val _tmpSortIndex: Int
          _tmpSortIndex = _stmt.getLong(_columnIndexOfSortIndex).toInt()
          val _tmpCreateAt: Long
          _tmpCreateAt = _stmt.getLong(_columnIndexOfCreateAt)
          _item = FolderEntity(_tmpId,_tmpAssistantId,_tmpName,_tmpSortIndex,_tmpCreateAt)
          _result.add(_item)
        }
        _result
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun getFolderById(id: String): FolderEntity? {
    val _sql: String = "SELECT * FROM conversation_folder WHERE id = ?"
    return performSuspending(__db, true, false) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindText(_argIndex, id)
        val _columnIndexOfId: Int = getColumnIndexOrThrow(_stmt, "id")
        val _columnIndexOfAssistantId: Int = getColumnIndexOrThrow(_stmt, "assistant_id")
        val _columnIndexOfName: Int = getColumnIndexOrThrow(_stmt, "name")
        val _columnIndexOfSortIndex: Int = getColumnIndexOrThrow(_stmt, "sort_index")
        val _columnIndexOfCreateAt: Int = getColumnIndexOrThrow(_stmt, "create_at")
        val _result: FolderEntity?
        if (_stmt.step()) {
          val _tmpId: String
          _tmpId = _stmt.getText(_columnIndexOfId)
          val _tmpAssistantId: String
          _tmpAssistantId = _stmt.getText(_columnIndexOfAssistantId)
          val _tmpName: String
          _tmpName = _stmt.getText(_columnIndexOfName)
          val _tmpSortIndex: Int
          _tmpSortIndex = _stmt.getLong(_columnIndexOfSortIndex).toInt()
          val _tmpCreateAt: Long
          _tmpCreateAt = _stmt.getLong(_columnIndexOfCreateAt)
          _result = FolderEntity(_tmpId,_tmpAssistantId,_tmpName,_tmpSortIndex,_tmpCreateAt)
        } else {
          _result = null
        }
        _result
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun rename(id: String, name: String) {
    val _sql: String = "UPDATE conversation_folder SET name = ? WHERE id = ?"
    return performSuspending(__db, false, true) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindText(_argIndex, name)
        _argIndex = 2
        _stmt.bindText(_argIndex, id)
        _stmt.step()
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun deleteById(id: String) {
    val _sql: String = "DELETE FROM conversation_folder WHERE id = ?"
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
