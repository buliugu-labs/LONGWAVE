package me.rerere.rikkahub.`data`.db.dao

import androidx.room3.EntityInsertAdapter
import androidx.room3.RoomDatabase
import androidx.room3.coroutines.createFlow
import androidx.room3.util.appendPlaceholders
import androidx.room3.util.getColumnIndexOrThrow
import androidx.room3.util.getTotalChangedRows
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
import kotlin.text.StringBuilder
import kotlinx.coroutines.flow.Flow
import me.rerere.rikkahub.`data`.db.entity.FavoriteEntity

@Generated(value = ["androidx.room3.RoomProcessor"])
@Suppress(names = ["UNCHECKED_CAST", "DEPRECATION", "REDUNDANT_PROJECTION", "REMOVAL", "MemberExtensionConflict"])
internal class FavoriteDAO_Impl(
  __db: RoomDatabase,
) : FavoriteDAO {
  private val __db: RoomDatabase

  private val __insertAdapterOfFavoriteEntity: EntityInsertAdapter<FavoriteEntity>
  init {
    this.__db = __db
    this.__insertAdapterOfFavoriteEntity = object : EntityInsertAdapter<FavoriteEntity>() {
      protected override fun createQuery(): String = "INSERT OR REPLACE INTO `favorites` (`id`,`type`,`ref_key`,`ref_json`,`snapshot_json`,`meta_json`,`created_at`,`updated_at`) VALUES (?,?,?,?,?,?,?,?)"

      protected override fun bind(statement: SQLiteStatement, entity: FavoriteEntity) {
        statement.bindText(1, entity.id)
        statement.bindText(2, entity.type)
        statement.bindText(3, entity.refKey)
        statement.bindText(4, entity.refJson)
        statement.bindText(5, entity.snapshotJson)
        val _tmpMetaJson: String? = entity.metaJson
        if (_tmpMetaJson == null) {
          statement.bindNull(6)
        } else {
          statement.bindText(6, _tmpMetaJson)
        }
        statement.bindLong(7, entity.createdAt)
        statement.bindLong(8, entity.updatedAt)
      }
    }
  }

  public override suspend fun upsert(favorite: FavoriteEntity): Unit = performSuspending(__db, false, true) { _connection ->
    __insertAdapterOfFavoriteEntity.insert(_connection, favorite)
  }

  public override fun listAll(): Flow<List<FavoriteEntity>> {
    val _sql: String = "SELECT * FROM favorites ORDER BY created_at DESC"
    return createFlow(__db, false, arrayOf("favorites")) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        val _columnIndexOfId: Int = getColumnIndexOrThrow(_stmt, "id")
        val _columnIndexOfType: Int = getColumnIndexOrThrow(_stmt, "type")
        val _columnIndexOfRefKey: Int = getColumnIndexOrThrow(_stmt, "ref_key")
        val _columnIndexOfRefJson: Int = getColumnIndexOrThrow(_stmt, "ref_json")
        val _columnIndexOfSnapshotJson: Int = getColumnIndexOrThrow(_stmt, "snapshot_json")
        val _columnIndexOfMetaJson: Int = getColumnIndexOrThrow(_stmt, "meta_json")
        val _columnIndexOfCreatedAt: Int = getColumnIndexOrThrow(_stmt, "created_at")
        val _columnIndexOfUpdatedAt: Int = getColumnIndexOrThrow(_stmt, "updated_at")
        val _result: MutableList<FavoriteEntity> = mutableListOf()
        while (_stmt.step()) {
          val _item: FavoriteEntity
          val _tmpId: String
          _tmpId = _stmt.getText(_columnIndexOfId)
          val _tmpType: String
          _tmpType = _stmt.getText(_columnIndexOfType)
          val _tmpRefKey: String
          _tmpRefKey = _stmt.getText(_columnIndexOfRefKey)
          val _tmpRefJson: String
          _tmpRefJson = _stmt.getText(_columnIndexOfRefJson)
          val _tmpSnapshotJson: String
          _tmpSnapshotJson = _stmt.getText(_columnIndexOfSnapshotJson)
          val _tmpMetaJson: String?
          if (_stmt.isNull(_columnIndexOfMetaJson)) {
            _tmpMetaJson = null
          } else {
            _tmpMetaJson = _stmt.getText(_columnIndexOfMetaJson)
          }
          val _tmpCreatedAt: Long
          _tmpCreatedAt = _stmt.getLong(_columnIndexOfCreatedAt)
          val _tmpUpdatedAt: Long
          _tmpUpdatedAt = _stmt.getLong(_columnIndexOfUpdatedAt)
          _item = FavoriteEntity(_tmpId,_tmpType,_tmpRefKey,_tmpRefJson,_tmpSnapshotJson,_tmpMetaJson,_tmpCreatedAt,_tmpUpdatedAt)
          _result.add(_item)
        }
        _result
      } finally {
        _stmt.close()
      }
    }
  }

  public override fun listByType(type: String): Flow<List<FavoriteEntity>> {
    val _sql: String = "SELECT * FROM favorites WHERE type = ? ORDER BY created_at DESC"
    return createFlow(__db, false, arrayOf("favorites")) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindText(_argIndex, type)
        val _columnIndexOfId: Int = getColumnIndexOrThrow(_stmt, "id")
        val _columnIndexOfType: Int = getColumnIndexOrThrow(_stmt, "type")
        val _columnIndexOfRefKey: Int = getColumnIndexOrThrow(_stmt, "ref_key")
        val _columnIndexOfRefJson: Int = getColumnIndexOrThrow(_stmt, "ref_json")
        val _columnIndexOfSnapshotJson: Int = getColumnIndexOrThrow(_stmt, "snapshot_json")
        val _columnIndexOfMetaJson: Int = getColumnIndexOrThrow(_stmt, "meta_json")
        val _columnIndexOfCreatedAt: Int = getColumnIndexOrThrow(_stmt, "created_at")
        val _columnIndexOfUpdatedAt: Int = getColumnIndexOrThrow(_stmt, "updated_at")
        val _result: MutableList<FavoriteEntity> = mutableListOf()
        while (_stmt.step()) {
          val _item: FavoriteEntity
          val _tmpId: String
          _tmpId = _stmt.getText(_columnIndexOfId)
          val _tmpType: String
          _tmpType = _stmt.getText(_columnIndexOfType)
          val _tmpRefKey: String
          _tmpRefKey = _stmt.getText(_columnIndexOfRefKey)
          val _tmpRefJson: String
          _tmpRefJson = _stmt.getText(_columnIndexOfRefJson)
          val _tmpSnapshotJson: String
          _tmpSnapshotJson = _stmt.getText(_columnIndexOfSnapshotJson)
          val _tmpMetaJson: String?
          if (_stmt.isNull(_columnIndexOfMetaJson)) {
            _tmpMetaJson = null
          } else {
            _tmpMetaJson = _stmt.getText(_columnIndexOfMetaJson)
          }
          val _tmpCreatedAt: Long
          _tmpCreatedAt = _stmt.getLong(_columnIndexOfCreatedAt)
          val _tmpUpdatedAt: Long
          _tmpUpdatedAt = _stmt.getLong(_columnIndexOfUpdatedAt)
          _item = FavoriteEntity(_tmpId,_tmpType,_tmpRefKey,_tmpRefJson,_tmpSnapshotJson,_tmpMetaJson,_tmpCreatedAt,_tmpUpdatedAt)
          _result.add(_item)
        }
        _result
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun getRefKeysByType(type: String): List<String> {
    val _sql: String = "SELECT ref_key FROM favorites WHERE type = ?"
    return performSuspending(__db, true, false) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindText(_argIndex, type)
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

  public override suspend fun getFavoriteNodeIdsOfConversation(conversationId: String): List<String> {
    val _sql: String = "SELECT substr(ref_key, length('node:' || ? || ':') + 1) FROM favorites WHERE ref_key LIKE 'node:' || ? || ':%'"
    return performSuspending(__db, true, false) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindText(_argIndex, conversationId)
        _argIndex = 2
        _stmt.bindText(_argIndex, conversationId)
        val _result: MutableList<String> = mutableListOf()
        while (_stmt.step()) {
          val _item: String
          val _tmp: String
          _tmp = _stmt.getText(0)
          _item = _tmp
          _result.add(_item)
        }
        _result
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun getByRefKey(refKey: String): FavoriteEntity? {
    val _sql: String = "SELECT * FROM favorites WHERE ref_key = ? LIMIT 1"
    return performSuspending(__db, true, false) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindText(_argIndex, refKey)
        val _columnIndexOfId: Int = getColumnIndexOrThrow(_stmt, "id")
        val _columnIndexOfType: Int = getColumnIndexOrThrow(_stmt, "type")
        val _columnIndexOfRefKey: Int = getColumnIndexOrThrow(_stmt, "ref_key")
        val _columnIndexOfRefJson: Int = getColumnIndexOrThrow(_stmt, "ref_json")
        val _columnIndexOfSnapshotJson: Int = getColumnIndexOrThrow(_stmt, "snapshot_json")
        val _columnIndexOfMetaJson: Int = getColumnIndexOrThrow(_stmt, "meta_json")
        val _columnIndexOfCreatedAt: Int = getColumnIndexOrThrow(_stmt, "created_at")
        val _columnIndexOfUpdatedAt: Int = getColumnIndexOrThrow(_stmt, "updated_at")
        val _result: FavoriteEntity?
        if (_stmt.step()) {
          val _tmpId: String
          _tmpId = _stmt.getText(_columnIndexOfId)
          val _tmpType: String
          _tmpType = _stmt.getText(_columnIndexOfType)
          val _tmpRefKey: String
          _tmpRefKey = _stmt.getText(_columnIndexOfRefKey)
          val _tmpRefJson: String
          _tmpRefJson = _stmt.getText(_columnIndexOfRefJson)
          val _tmpSnapshotJson: String
          _tmpSnapshotJson = _stmt.getText(_columnIndexOfSnapshotJson)
          val _tmpMetaJson: String?
          if (_stmt.isNull(_columnIndexOfMetaJson)) {
            _tmpMetaJson = null
          } else {
            _tmpMetaJson = _stmt.getText(_columnIndexOfMetaJson)
          }
          val _tmpCreatedAt: Long
          _tmpCreatedAt = _stmt.getLong(_columnIndexOfCreatedAt)
          val _tmpUpdatedAt: Long
          _tmpUpdatedAt = _stmt.getLong(_columnIndexOfUpdatedAt)
          _result = FavoriteEntity(_tmpId,_tmpType,_tmpRefKey,_tmpRefJson,_tmpSnapshotJson,_tmpMetaJson,_tmpCreatedAt,_tmpUpdatedAt)
        } else {
          _result = null
        }
        _result
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun existsByRefKey(refKey: String): Boolean {
    val _sql: String = "SELECT EXISTS(SELECT 1 FROM favorites WHERE ref_key = ?)"
    return performSuspending(__db, true, false) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindText(_argIndex, refKey)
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

  public override suspend fun deleteNodeFavoritesOfConversation(conversationId: String): Int {
    val _sql: String = "DELETE FROM favorites WHERE ref_key LIKE 'node:' || ? || ':%'"
    return performSuspending(__db, false, true) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindText(_argIndex, conversationId)
        _stmt.step()
        getTotalChangedRows(_connection)
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun deleteByRefKeys(refKeys: List<String>): Int {
    val _stringBuilder: StringBuilder = StringBuilder()
    _stringBuilder.append("DELETE FROM favorites WHERE ref_key IN (")
    val _inputSize: Int = refKeys.size
    appendPlaceholders(_stringBuilder, _inputSize)
    _stringBuilder.append(")")
    val _sql: String = _stringBuilder.toString()
    return performSuspending(__db, false, true) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        for (_item: String in refKeys) {
          _stmt.bindText(_argIndex, _item)
          _argIndex++
        }
        _stmt.step()
        getTotalChangedRows(_connection)
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun deleteByRefKey(refKey: String): Int {
    val _sql: String = "DELETE FROM favorites WHERE ref_key = ?"
    return performSuspending(__db, false, true) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindText(_argIndex, refKey)
        _stmt.step()
        getTotalChangedRows(_connection)
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun deleteById(id: String): Int {
    val _sql: String = "DELETE FROM favorites WHERE id = ?"
    return performSuspending(__db, false, true) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindText(_argIndex, id)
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
