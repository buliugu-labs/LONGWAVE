package me.rerere.rikkahub.`data`.db.dao

import androidx.room3.EntityInsertAdapter
import androidx.room3.RoomDatabase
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
import me.rerere.rikkahub.`data`.db.entity.GenMediaEntity

@Generated(value = ["androidx.room3.RoomProcessor"])
@Suppress(names = ["UNCHECKED_CAST", "DEPRECATION", "REDUNDANT_PROJECTION", "REMOVAL", "MemberExtensionConflict"])
internal class GenMediaDAO_Impl(
  __db: RoomDatabase,
) : GenMediaDAO {
  private val __db: RoomDatabase

  private val __insertAdapterOfGenMediaEntity: EntityInsertAdapter<GenMediaEntity>
  init {
    this.__db = __db
    this.__insertAdapterOfGenMediaEntity = object : EntityInsertAdapter<GenMediaEntity>() {
      protected override fun createQuery(): String = "INSERT OR ABORT INTO `GenMediaEntity` (`id`,`path`,`model_id`,`prompt`,`create_at`,`type`,`source_paths`) VALUES (nullif(?, 0),?,?,?,?,?,?)"

      protected override fun bind(statement: SQLiteStatement, entity: GenMediaEntity) {
        statement.bindLong(1, entity.id.toLong())
        statement.bindText(2, entity.path)
        statement.bindText(3, entity.modelId)
        statement.bindText(4, entity.prompt)
        statement.bindLong(5, entity.createAt)
        statement.bindText(6, entity.type)
        val _tmpSourcePaths: String? = entity.sourcePaths
        if (_tmpSourcePaths == null) {
          statement.bindNull(7)
        } else {
          statement.bindText(7, _tmpSourcePaths)
        }
      }
    }
  }

  public override suspend fun insert(media: GenMediaEntity): Unit = performSuspending(__db, false, true) { _connection ->
    __insertAdapterOfGenMediaEntity.insert(_connection, media)
  }

  public override suspend fun getAllMedia(): List<GenMediaEntity> {
    val _sql: String = "SELECT * FROM genmediaentity ORDER BY create_at DESC"
    return performSuspending(__db, true, false) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        val _columnIndexOfId: Int = getColumnIndexOrThrow(_stmt, "id")
        val _columnIndexOfPath: Int = getColumnIndexOrThrow(_stmt, "path")
        val _columnIndexOfModelId: Int = getColumnIndexOrThrow(_stmt, "model_id")
        val _columnIndexOfPrompt: Int = getColumnIndexOrThrow(_stmt, "prompt")
        val _columnIndexOfCreateAt: Int = getColumnIndexOrThrow(_stmt, "create_at")
        val _columnIndexOfType: Int = getColumnIndexOrThrow(_stmt, "type")
        val _columnIndexOfSourcePaths: Int = getColumnIndexOrThrow(_stmt, "source_paths")
        val _result: MutableList<GenMediaEntity> = mutableListOf()
        while (_stmt.step()) {
          val _item: GenMediaEntity
          val _tmpId: Int
          _tmpId = _stmt.getLong(_columnIndexOfId).toInt()
          val _tmpPath: String
          _tmpPath = _stmt.getText(_columnIndexOfPath)
          val _tmpModelId: String
          _tmpModelId = _stmt.getText(_columnIndexOfModelId)
          val _tmpPrompt: String
          _tmpPrompt = _stmt.getText(_columnIndexOfPrompt)
          val _tmpCreateAt: Long
          _tmpCreateAt = _stmt.getLong(_columnIndexOfCreateAt)
          val _tmpType: String
          _tmpType = _stmt.getText(_columnIndexOfType)
          val _tmpSourcePaths: String?
          if (_stmt.isNull(_columnIndexOfSourcePaths)) {
            _tmpSourcePaths = null
          } else {
            _tmpSourcePaths = _stmt.getText(_columnIndexOfSourcePaths)
          }
          _item = GenMediaEntity(_tmpId,_tmpPath,_tmpModelId,_tmpPrompt,_tmpCreateAt,_tmpType,_tmpSourcePaths)
          _result.add(_item)
        }
        _result
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun delete(id: Int) {
    val _sql: String = "DELETE FROM genmediaentity WHERE id = ?"
    return performSuspending(__db, false, true) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindLong(_argIndex, id.toLong())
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
