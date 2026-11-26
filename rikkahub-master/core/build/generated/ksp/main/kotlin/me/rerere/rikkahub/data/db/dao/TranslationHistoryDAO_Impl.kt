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
import me.rerere.rikkahub.`data`.db.entity.TranslationHistoryEntity

@Generated(value = ["androidx.room3.RoomProcessor"])
@Suppress(names = ["UNCHECKED_CAST", "DEPRECATION", "REDUNDANT_PROJECTION", "REMOVAL", "MemberExtensionConflict"])
internal class TranslationHistoryDAO_Impl(
  __db: RoomDatabase,
) : TranslationHistoryDAO {
  private val __db: RoomDatabase

  private val __insertAdapterOfTranslationHistoryEntity:
      EntityInsertAdapter<TranslationHistoryEntity>
  init {
    this.__db = __db
    this.__insertAdapterOfTranslationHistoryEntity = object : EntityInsertAdapter<TranslationHistoryEntity>() {
      protected override fun createQuery(): String = "INSERT OR REPLACE INTO `translation_history` (`id`,`source_text`,`translated_text`,`target_language`,`model_id`,`create_at`) VALUES (?,?,?,?,?,?)"

      protected override fun bind(statement: SQLiteStatement, entity: TranslationHistoryEntity) {
        statement.bindText(1, entity.id)
        statement.bindText(2, entity.sourceText)
        statement.bindText(3, entity.translatedText)
        statement.bindText(4, entity.targetLanguage)
        statement.bindText(5, entity.modelId)
        statement.bindLong(6, entity.createAt)
      }
    }
  }

  public override suspend fun insert(entity: TranslationHistoryEntity): Unit = performSuspending(__db, false, true) { _connection ->
    __insertAdapterOfTranslationHistoryEntity.insert(_connection, entity)
  }

  public override suspend fun getAll(): List<TranslationHistoryEntity> {
    val _sql: String = "SELECT * FROM translation_history ORDER BY create_at DESC"
    return performSuspending(__db, true, false) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        val _columnIndexOfId: Int = getColumnIndexOrThrow(_stmt, "id")
        val _columnIndexOfSourceText: Int = getColumnIndexOrThrow(_stmt, "source_text")
        val _columnIndexOfTranslatedText: Int = getColumnIndexOrThrow(_stmt, "translated_text")
        val _columnIndexOfTargetLanguage: Int = getColumnIndexOrThrow(_stmt, "target_language")
        val _columnIndexOfModelId: Int = getColumnIndexOrThrow(_stmt, "model_id")
        val _columnIndexOfCreateAt: Int = getColumnIndexOrThrow(_stmt, "create_at")
        val _result: MutableList<TranslationHistoryEntity> = mutableListOf()
        while (_stmt.step()) {
          val _item: TranslationHistoryEntity
          val _tmpId: String
          _tmpId = _stmt.getText(_columnIndexOfId)
          val _tmpSourceText: String
          _tmpSourceText = _stmt.getText(_columnIndexOfSourceText)
          val _tmpTranslatedText: String
          _tmpTranslatedText = _stmt.getText(_columnIndexOfTranslatedText)
          val _tmpTargetLanguage: String
          _tmpTargetLanguage = _stmt.getText(_columnIndexOfTargetLanguage)
          val _tmpModelId: String
          _tmpModelId = _stmt.getText(_columnIndexOfModelId)
          val _tmpCreateAt: Long
          _tmpCreateAt = _stmt.getLong(_columnIndexOfCreateAt)
          _item = TranslationHistoryEntity(_tmpId,_tmpSourceText,_tmpTranslatedText,_tmpTargetLanguage,_tmpModelId,_tmpCreateAt)
          _result.add(_item)
        }
        _result
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun deleteById(id: String) {
    val _sql: String = "DELETE FROM translation_history WHERE id = ?"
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
    val _sql: String = "DELETE FROM translation_history"
    return performSuspending(__db, false, true) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        _stmt.step()
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun trimTo(keep: Int) {
    val _sql: String = "DELETE FROM translation_history WHERE id NOT IN (SELECT id FROM translation_history ORDER BY create_at DESC LIMIT ?)"
    return performSuspending(__db, false, true) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindLong(_argIndex, keep.toLong())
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
