package me.rerere.rikkahub.`data`.db.dao

import androidx.room3.EntityDeleteOrUpdateAdapter
import androidx.room3.EntityInsertAdapter
import androidx.room3.RoomDatabase
import androidx.room3.coroutines.createFlow
import androidx.room3.util.getColumnIndexOrThrow
import androidx.room3.util.getTotalChangedRows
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
import me.rerere.rikkahub.`data`.db.entity.ManagedFileEntity

@Generated(value = ["androidx.room3.RoomProcessor"])
@Suppress(names = ["UNCHECKED_CAST", "DEPRECATION", "REDUNDANT_PROJECTION", "REMOVAL", "MemberExtensionConflict"])
internal class ManagedFileDAO_Impl(
  __db: RoomDatabase,
) : ManagedFileDAO {
  private val __db: RoomDatabase

  private val __insertAdapterOfManagedFileEntity: EntityInsertAdapter<ManagedFileEntity>

  private val __updateAdapterOfManagedFileEntity: EntityDeleteOrUpdateAdapter<ManagedFileEntity>
  init {
    this.__db = __db
    this.__insertAdapterOfManagedFileEntity = object : EntityInsertAdapter<ManagedFileEntity>() {
      protected override fun createQuery(): String = "INSERT OR REPLACE INTO `managed_files` (`id`,`folder`,`relative_path`,`display_name`,`mime_type`,`size_bytes`,`created_at`,`updated_at`) VALUES (nullif(?, 0),?,?,?,?,?,?,?)"

      protected override fun bind(statement: SQLiteStatement, entity: ManagedFileEntity) {
        statement.bindLong(1, entity.id)
        statement.bindText(2, entity.folder)
        statement.bindText(3, entity.relativePath)
        statement.bindText(4, entity.displayName)
        statement.bindText(5, entity.mimeType)
        statement.bindLong(6, entity.sizeBytes)
        statement.bindLong(7, entity.createdAt)
        statement.bindLong(8, entity.updatedAt)
      }
    }
    this.__updateAdapterOfManagedFileEntity = object : EntityDeleteOrUpdateAdapter<ManagedFileEntity>() {
      protected override fun createQuery(): String = "UPDATE OR ABORT `managed_files` SET `id` = ?,`folder` = ?,`relative_path` = ?,`display_name` = ?,`mime_type` = ?,`size_bytes` = ?,`created_at` = ?,`updated_at` = ? WHERE `id` = ?"

      protected override fun bind(statement: SQLiteStatement, entity: ManagedFileEntity) {
        statement.bindLong(1, entity.id)
        statement.bindText(2, entity.folder)
        statement.bindText(3, entity.relativePath)
        statement.bindText(4, entity.displayName)
        statement.bindText(5, entity.mimeType)
        statement.bindLong(6, entity.sizeBytes)
        statement.bindLong(7, entity.createdAt)
        statement.bindLong(8, entity.updatedAt)
        statement.bindLong(9, entity.id)
      }
    }
  }

  public override suspend fun insert(`file`: ManagedFileEntity): Long = performSuspending(__db, false, true) { _connection ->
    val _result: Long = __insertAdapterOfManagedFileEntity.insertAndReturnId(_connection, file)
    _result
  }

  public override suspend fun update(`file`: ManagedFileEntity): Unit = performSuspending(__db, false, true) { _connection ->
    __updateAdapterOfManagedFileEntity.handle(_connection, file)
  }

  public override suspend fun getById(id: Long): ManagedFileEntity? {
    val _sql: String = "SELECT * FROM managed_files WHERE id = ?"
    return performSuspending(__db, true, false) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindLong(_argIndex, id)
        val _columnIndexOfId: Int = getColumnIndexOrThrow(_stmt, "id")
        val _columnIndexOfFolder: Int = getColumnIndexOrThrow(_stmt, "folder")
        val _columnIndexOfRelativePath: Int = getColumnIndexOrThrow(_stmt, "relative_path")
        val _columnIndexOfDisplayName: Int = getColumnIndexOrThrow(_stmt, "display_name")
        val _columnIndexOfMimeType: Int = getColumnIndexOrThrow(_stmt, "mime_type")
        val _columnIndexOfSizeBytes: Int = getColumnIndexOrThrow(_stmt, "size_bytes")
        val _columnIndexOfCreatedAt: Int = getColumnIndexOrThrow(_stmt, "created_at")
        val _columnIndexOfUpdatedAt: Int = getColumnIndexOrThrow(_stmt, "updated_at")
        val _result: ManagedFileEntity?
        if (_stmt.step()) {
          val _tmpId: Long
          _tmpId = _stmt.getLong(_columnIndexOfId)
          val _tmpFolder: String
          _tmpFolder = _stmt.getText(_columnIndexOfFolder)
          val _tmpRelativePath: String
          _tmpRelativePath = _stmt.getText(_columnIndexOfRelativePath)
          val _tmpDisplayName: String
          _tmpDisplayName = _stmt.getText(_columnIndexOfDisplayName)
          val _tmpMimeType: String
          _tmpMimeType = _stmt.getText(_columnIndexOfMimeType)
          val _tmpSizeBytes: Long
          _tmpSizeBytes = _stmt.getLong(_columnIndexOfSizeBytes)
          val _tmpCreatedAt: Long
          _tmpCreatedAt = _stmt.getLong(_columnIndexOfCreatedAt)
          val _tmpUpdatedAt: Long
          _tmpUpdatedAt = _stmt.getLong(_columnIndexOfUpdatedAt)
          _result = ManagedFileEntity(_tmpId,_tmpFolder,_tmpRelativePath,_tmpDisplayName,_tmpMimeType,_tmpSizeBytes,_tmpCreatedAt,_tmpUpdatedAt)
        } else {
          _result = null
        }
        _result
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun getByPath(relativePath: String): ManagedFileEntity? {
    val _sql: String = "SELECT * FROM managed_files WHERE relative_path = ?"
    return performSuspending(__db, true, false) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindText(_argIndex, relativePath)
        val _columnIndexOfId: Int = getColumnIndexOrThrow(_stmt, "id")
        val _columnIndexOfFolder: Int = getColumnIndexOrThrow(_stmt, "folder")
        val _columnIndexOfRelativePath: Int = getColumnIndexOrThrow(_stmt, "relative_path")
        val _columnIndexOfDisplayName: Int = getColumnIndexOrThrow(_stmt, "display_name")
        val _columnIndexOfMimeType: Int = getColumnIndexOrThrow(_stmt, "mime_type")
        val _columnIndexOfSizeBytes: Int = getColumnIndexOrThrow(_stmt, "size_bytes")
        val _columnIndexOfCreatedAt: Int = getColumnIndexOrThrow(_stmt, "created_at")
        val _columnIndexOfUpdatedAt: Int = getColumnIndexOrThrow(_stmt, "updated_at")
        val _result: ManagedFileEntity?
        if (_stmt.step()) {
          val _tmpId: Long
          _tmpId = _stmt.getLong(_columnIndexOfId)
          val _tmpFolder: String
          _tmpFolder = _stmt.getText(_columnIndexOfFolder)
          val _tmpRelativePath: String
          _tmpRelativePath = _stmt.getText(_columnIndexOfRelativePath)
          val _tmpDisplayName: String
          _tmpDisplayName = _stmt.getText(_columnIndexOfDisplayName)
          val _tmpMimeType: String
          _tmpMimeType = _stmt.getText(_columnIndexOfMimeType)
          val _tmpSizeBytes: Long
          _tmpSizeBytes = _stmt.getLong(_columnIndexOfSizeBytes)
          val _tmpCreatedAt: Long
          _tmpCreatedAt = _stmt.getLong(_columnIndexOfCreatedAt)
          val _tmpUpdatedAt: Long
          _tmpUpdatedAt = _stmt.getLong(_columnIndexOfUpdatedAt)
          _result = ManagedFileEntity(_tmpId,_tmpFolder,_tmpRelativePath,_tmpDisplayName,_tmpMimeType,_tmpSizeBytes,_tmpCreatedAt,_tmpUpdatedAt)
        } else {
          _result = null
        }
        _result
      } finally {
        _stmt.close()
      }
    }
  }

  public override fun listByFolder(folder: String): Flow<List<ManagedFileEntity>> {
    val _sql: String = "SELECT * FROM managed_files WHERE folder = ? ORDER BY created_at DESC"
    return createFlow(__db, false, arrayOf("managed_files")) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindText(_argIndex, folder)
        val _columnIndexOfId: Int = getColumnIndexOrThrow(_stmt, "id")
        val _columnIndexOfFolder: Int = getColumnIndexOrThrow(_stmt, "folder")
        val _columnIndexOfRelativePath: Int = getColumnIndexOrThrow(_stmt, "relative_path")
        val _columnIndexOfDisplayName: Int = getColumnIndexOrThrow(_stmt, "display_name")
        val _columnIndexOfMimeType: Int = getColumnIndexOrThrow(_stmt, "mime_type")
        val _columnIndexOfSizeBytes: Int = getColumnIndexOrThrow(_stmt, "size_bytes")
        val _columnIndexOfCreatedAt: Int = getColumnIndexOrThrow(_stmt, "created_at")
        val _columnIndexOfUpdatedAt: Int = getColumnIndexOrThrow(_stmt, "updated_at")
        val _result: MutableList<ManagedFileEntity> = mutableListOf()
        while (_stmt.step()) {
          val _item: ManagedFileEntity
          val _tmpId: Long
          _tmpId = _stmt.getLong(_columnIndexOfId)
          val _tmpFolder: String
          _tmpFolder = _stmt.getText(_columnIndexOfFolder)
          val _tmpRelativePath: String
          _tmpRelativePath = _stmt.getText(_columnIndexOfRelativePath)
          val _tmpDisplayName: String
          _tmpDisplayName = _stmt.getText(_columnIndexOfDisplayName)
          val _tmpMimeType: String
          _tmpMimeType = _stmt.getText(_columnIndexOfMimeType)
          val _tmpSizeBytes: Long
          _tmpSizeBytes = _stmt.getLong(_columnIndexOfSizeBytes)
          val _tmpCreatedAt: Long
          _tmpCreatedAt = _stmt.getLong(_columnIndexOfCreatedAt)
          val _tmpUpdatedAt: Long
          _tmpUpdatedAt = _stmt.getLong(_columnIndexOfUpdatedAt)
          _item = ManagedFileEntity(_tmpId,_tmpFolder,_tmpRelativePath,_tmpDisplayName,_tmpMimeType,_tmpSizeBytes,_tmpCreatedAt,_tmpUpdatedAt)
          _result.add(_item)
        }
        _result
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun deleteById(id: Long): Int {
    val _sql: String = "DELETE FROM managed_files WHERE id = ?"
    return performSuspending(__db, false, true) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindLong(_argIndex, id)
        _stmt.step()
        getTotalChangedRows(_connection)
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun deleteByPath(relativePath: String): Int {
    val _sql: String = "DELETE FROM managed_files WHERE relative_path = ?"
    return performSuspending(__db, false, true) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindText(_argIndex, relativePath)
        _stmt.step()
        getTotalChangedRows(_connection)
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun deleteByFolder(folder: String): Int {
    val _sql: String = "DELETE FROM managed_files WHERE folder = ?"
    return performSuspending(__db, false, true) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindText(_argIndex, folder)
        _stmt.step()
        getTotalChangedRows(_connection)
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
