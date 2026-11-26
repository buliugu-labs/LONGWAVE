package me.rerere.rikkahub.`data`.db.dao

import androidx.room3.EntityDeleteOrUpdateAdapter
import androidx.room3.EntityInsertAdapter
import androidx.room3.RoomDatabase
import androidx.room3.util.getColumnIndexOrThrow
import androidx.room3.util.performSuspending
import androidx.sqlite.SQLiteStatement
import javax.`annotation`.processing.Generated
import kotlin.Boolean
import kotlin.Int
import kotlin.String
import kotlin.Suppress
import kotlin.Unit
import kotlin.collections.List
import kotlin.collections.MutableList
import kotlin.collections.mutableListOf
import kotlin.reflect.KClass
import me.rerere.rikkahub.`data`.db.entity.MessageNodeEntity

@Generated(value = ["androidx.room3.RoomProcessor"])
@Suppress(names = ["UNCHECKED_CAST", "DEPRECATION", "REDUNDANT_PROJECTION", "REMOVAL", "MemberExtensionConflict"])
internal class MessageNodeDAO_Impl(
  __db: RoomDatabase,
) : MessageNodeDAO {
  private val __db: RoomDatabase

  private val __insertAdapterOfMessageNodeEntity: EntityInsertAdapter<MessageNodeEntity>

  private val __updateAdapterOfMessageNodeEntity: EntityDeleteOrUpdateAdapter<MessageNodeEntity>
  init {
    this.__db = __db
    this.__insertAdapterOfMessageNodeEntity = object : EntityInsertAdapter<MessageNodeEntity>() {
      protected override fun createQuery(): String = "INSERT OR REPLACE INTO `message_node` (`id`,`conversation_id`,`node_index`,`messages`,`select_index`) VALUES (?,?,?,?,?)"

      protected override fun bind(statement: SQLiteStatement, entity: MessageNodeEntity) {
        statement.bindText(1, entity.id)
        statement.bindText(2, entity.conversationId)
        statement.bindLong(3, entity.nodeIndex.toLong())
        statement.bindText(4, entity.messages)
        statement.bindLong(5, entity.selectIndex.toLong())
      }
    }
    this.__updateAdapterOfMessageNodeEntity = object : EntityDeleteOrUpdateAdapter<MessageNodeEntity>() {
      protected override fun createQuery(): String = "UPDATE OR ABORT `message_node` SET `id` = ?,`conversation_id` = ?,`node_index` = ?,`messages` = ?,`select_index` = ? WHERE `id` = ?"

      protected override fun bind(statement: SQLiteStatement, entity: MessageNodeEntity) {
        statement.bindText(1, entity.id)
        statement.bindText(2, entity.conversationId)
        statement.bindLong(3, entity.nodeIndex.toLong())
        statement.bindText(4, entity.messages)
        statement.bindLong(5, entity.selectIndex.toLong())
        statement.bindText(6, entity.id)
      }
    }
  }

  public override suspend fun insertAll(nodes: List<MessageNodeEntity>): Unit = performSuspending(__db, false, true) { _connection ->
    __insertAdapterOfMessageNodeEntity.insert(_connection, nodes)
  }

  public override suspend fun insert(node: MessageNodeEntity): Unit = performSuspending(__db, false, true) { _connection ->
    __insertAdapterOfMessageNodeEntity.insert(_connection, node)
  }

  public override suspend fun update(node: MessageNodeEntity): Unit = performSuspending(__db, false, true) { _connection ->
    __updateAdapterOfMessageNodeEntity.handle(_connection, node)
  }

  public override suspend fun hasFileReference(encodedFileUrl: String): Boolean {
    val _sql: String = "SELECT EXISTS(SELECT 1 FROM message_node WHERE instr(messages, ?) > 0)"
    return performSuspending(__db, true, false) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindText(_argIndex, encodedFileUrl)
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

  public override suspend fun getNodesOfConversation(conversationId: String): List<MessageNodeEntity> {
    val _sql: String = "SELECT * FROM message_node WHERE conversation_id = ? ORDER BY node_index ASC"
    return performSuspending(__db, true, false) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindText(_argIndex, conversationId)
        val _columnIndexOfId: Int = getColumnIndexOrThrow(_stmt, "id")
        val _columnIndexOfConversationId: Int = getColumnIndexOrThrow(_stmt, "conversation_id")
        val _columnIndexOfNodeIndex: Int = getColumnIndexOrThrow(_stmt, "node_index")
        val _columnIndexOfMessages: Int = getColumnIndexOrThrow(_stmt, "messages")
        val _columnIndexOfSelectIndex: Int = getColumnIndexOrThrow(_stmt, "select_index")
        val _result: MutableList<MessageNodeEntity> = mutableListOf()
        while (_stmt.step()) {
          val _item: MessageNodeEntity
          val _tmpId: String
          _tmpId = _stmt.getText(_columnIndexOfId)
          val _tmpConversationId: String
          _tmpConversationId = _stmt.getText(_columnIndexOfConversationId)
          val _tmpNodeIndex: Int
          _tmpNodeIndex = _stmt.getLong(_columnIndexOfNodeIndex).toInt()
          val _tmpMessages: String
          _tmpMessages = _stmt.getText(_columnIndexOfMessages)
          val _tmpSelectIndex: Int
          _tmpSelectIndex = _stmt.getLong(_columnIndexOfSelectIndex).toInt()
          _item = MessageNodeEntity(_tmpId,_tmpConversationId,_tmpNodeIndex,_tmpMessages,_tmpSelectIndex)
          _result.add(_item)
        }
        _result
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun getNodesOfConversationPaged(
    conversationId: String,
    limit: Int,
    offset: Int,
  ): List<MessageNodeEntity> {
    val _sql: String = "SELECT * FROM message_node WHERE conversation_id = ? ORDER BY node_index ASC LIMIT ? OFFSET ?"
    return performSuspending(__db, true, false) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindText(_argIndex, conversationId)
        _argIndex = 2
        _stmt.bindLong(_argIndex, limit.toLong())
        _argIndex = 3
        _stmt.bindLong(_argIndex, offset.toLong())
        val _columnIndexOfId: Int = getColumnIndexOrThrow(_stmt, "id")
        val _columnIndexOfConversationId: Int = getColumnIndexOrThrow(_stmt, "conversation_id")
        val _columnIndexOfNodeIndex: Int = getColumnIndexOrThrow(_stmt, "node_index")
        val _columnIndexOfMessages: Int = getColumnIndexOrThrow(_stmt, "messages")
        val _columnIndexOfSelectIndex: Int = getColumnIndexOrThrow(_stmt, "select_index")
        val _result: MutableList<MessageNodeEntity> = mutableListOf()
        while (_stmt.step()) {
          val _item: MessageNodeEntity
          val _tmpId: String
          _tmpId = _stmt.getText(_columnIndexOfId)
          val _tmpConversationId: String
          _tmpConversationId = _stmt.getText(_columnIndexOfConversationId)
          val _tmpNodeIndex: Int
          _tmpNodeIndex = _stmt.getLong(_columnIndexOfNodeIndex).toInt()
          val _tmpMessages: String
          _tmpMessages = _stmt.getText(_columnIndexOfMessages)
          val _tmpSelectIndex: Int
          _tmpSelectIndex = _stmt.getLong(_columnIndexOfSelectIndex).toInt()
          _item = MessageNodeEntity(_tmpId,_tmpConversationId,_tmpNodeIndex,_tmpMessages,_tmpSelectIndex)
          _result.add(_item)
        }
        _result
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun countAll(): Int {
    val _sql: String = "SELECT COUNT(*) FROM message_node"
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

  public override suspend fun deleteByConversation(conversationId: String) {
    val _sql: String = "DELETE FROM message_node WHERE conversation_id = ?"
    return performSuspending(__db, false, true) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindText(_argIndex, conversationId)
        _stmt.step()
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun deleteById(nodeId: String) {
    val _sql: String = "DELETE FROM message_node WHERE id = ?"
    return performSuspending(__db, false, true) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindText(_argIndex, nodeId)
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
