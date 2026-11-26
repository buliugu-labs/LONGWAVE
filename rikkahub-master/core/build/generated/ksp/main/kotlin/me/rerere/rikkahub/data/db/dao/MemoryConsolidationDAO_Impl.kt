package me.rerere.rikkahub.`data`.db.dao

import androidx.room3.EntityDeleteOrUpdateAdapter
import androidx.room3.EntityInsertAdapter
import androidx.room3.EntityUpsertAdapter
import androidx.room3.RoomDatabase
import androidx.room3.util.appendPlaceholders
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
import me.rerere.rikkahub.`data`.db.entity.MemoryConsolidationEntity

@Generated(value = ["androidx.room3.RoomProcessor"])
@Suppress(names = ["UNCHECKED_CAST", "DEPRECATION", "REDUNDANT_PROJECTION", "REMOVAL", "MemberExtensionConflict"])
internal class MemoryConsolidationDAO_Impl(
  __db: RoomDatabase,
) : MemoryConsolidationDAO {
  private val __db: RoomDatabase

  private val __upsertAdapterOfMemoryConsolidationEntity:
      EntityUpsertAdapter<MemoryConsolidationEntity>
  init {
    this.__db = __db
    this.__upsertAdapterOfMemoryConsolidationEntity = EntityUpsertAdapter<MemoryConsolidationEntity>(object : EntityInsertAdapter<MemoryConsolidationEntity>() {
      protected override fun createQuery(): String = "INSERT INTO `memory_consolidation` (`conversation_id`,`consolidated_at`) VALUES (?,?)"

      protected override fun bind(statement: SQLiteStatement, entity: MemoryConsolidationEntity) {
        statement.bindText(1, entity.conversationId)
        statement.bindLong(2, entity.consolidatedAt)
      }
    }, object : EntityDeleteOrUpdateAdapter<MemoryConsolidationEntity>() {
      protected override fun createQuery(): String = "UPDATE `memory_consolidation` SET `conversation_id` = ?,`consolidated_at` = ? WHERE `conversation_id` = ?"

      protected override fun bind(statement: SQLiteStatement, entity: MemoryConsolidationEntity) {
        statement.bindText(1, entity.conversationId)
        statement.bindLong(2, entity.consolidatedAt)
        statement.bindText(3, entity.conversationId)
      }
    })
  }

  public override suspend fun upsert(entity: MemoryConsolidationEntity): Unit = performSuspending(__db, false, true) { _connection ->
    __upsertAdapterOfMemoryConsolidationEntity.upsert(_connection, entity)
  }

  public override suspend fun getConsolidatedAt(conversationId: String): Long? {
    val _sql: String = "SELECT consolidated_at FROM memory_consolidation WHERE conversation_id = ?"
    return performSuspending(__db, true, false) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindText(_argIndex, conversationId)
        val _result: Long?
        if (_stmt.step()) {
          if (_stmt.isNull(0)) {
            _result = null
          } else {
            _result = _stmt.getLong(0)
          }
        } else {
          _result = null
        }
        _result
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun getUpdatedConversationIds(
    assistantIds: List<String>,
    since: Long,
    limit: Int,
  ): List<String> {
    val _stringBuilder: StringBuilder = StringBuilder()
    _stringBuilder.append("SELECT c.id FROM conversationentity AS c LEFT JOIN memory_consolidation AS m ON m.conversation_id = c.id WHERE c.assistant_id IN (")
    val _inputSize: Int = assistantIds.size
    appendPlaceholders(_stringBuilder, _inputSize)
    _stringBuilder.append(") AND c.update_at >= ")
    _stringBuilder.append("?")
    _stringBuilder.append(" AND c.update_at > COALESCE(m.consolidated_at, 0) ORDER BY c.update_at DESC LIMIT ")
    _stringBuilder.append("?")
    val _sql: String = _stringBuilder.toString()
    return performSuspending(__db, true, false) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        for (_item: String in assistantIds) {
          _stmt.bindText(_argIndex, _item)
          _argIndex++
        }
        _argIndex = 1 + _inputSize
        _stmt.bindLong(_argIndex, since)
        _argIndex = 2 + _inputSize
        _stmt.bindLong(_argIndex, limit.toLong())
        val _result: MutableList<String> = mutableListOf()
        while (_stmt.step()) {
          val _item_1: String
          _item_1 = _stmt.getText(0)
          _result.add(_item_1)
        }
        _result
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun getAssistantIdsWithUpdatedConversations(assistantIds: List<String>, since: Long): List<String> {
    val _stringBuilder: StringBuilder = StringBuilder()
    _stringBuilder.append("SELECT DISTINCT c.assistant_id FROM conversationentity AS c LEFT JOIN memory_consolidation AS m ON m.conversation_id = c.id WHERE c.assistant_id IN (")
    val _inputSize: Int = assistantIds.size
    appendPlaceholders(_stringBuilder, _inputSize)
    _stringBuilder.append(") AND c.update_at >= ")
    _stringBuilder.append("?")
    _stringBuilder.append(" AND c.update_at > COALESCE(m.consolidated_at, 0)")
    val _sql: String = _stringBuilder.toString()
    return performSuspending(__db, true, false) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        for (_item: String in assistantIds) {
          _stmt.bindText(_argIndex, _item)
          _argIndex++
        }
        _argIndex = 1 + _inputSize
        _stmt.bindLong(_argIndex, since)
        val _result: MutableList<String> = mutableListOf()
        while (_stmt.step()) {
          val _item_1: String
          _item_1 = _stmt.getText(0)
          _result.add(_item_1)
        }
        _result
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
