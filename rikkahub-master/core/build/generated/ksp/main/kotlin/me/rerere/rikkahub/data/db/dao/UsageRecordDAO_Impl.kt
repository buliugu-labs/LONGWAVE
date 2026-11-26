package me.rerere.rikkahub.`data`.db.dao

import androidx.room3.EntityInsertAdapter
import androidx.room3.RoomDatabase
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
import me.rerere.rikkahub.`data`.db.entity.UsageRecordEntity

@Generated(value = ["androidx.room3.RoomProcessor"])
@Suppress(names = ["UNCHECKED_CAST", "DEPRECATION", "REDUNDANT_PROJECTION", "REMOVAL", "MemberExtensionConflict"])
internal class UsageRecordDAO_Impl(
  __db: RoomDatabase,
) : UsageRecordDAO {
  private val __db: RoomDatabase

  private val __insertAdapterOfUsageRecordEntity: EntityInsertAdapter<UsageRecordEntity>
  init {
    this.__db = __db
    this.__insertAdapterOfUsageRecordEntity = object : EntityInsertAdapter<UsageRecordEntity>() {
      protected override fun createQuery(): String = "INSERT OR ABORT INTO `usage_record` (`id`,`created_at`,`source`,`provider_id`,`model_id`,`model_name`,`assistant_id`,`conversation_id`,`prompt_tokens`,`completion_tokens`,`cached_tokens`) VALUES (nullif(?, 0),?,?,?,?,?,?,?,?,?,?)"

      protected override fun bind(statement: SQLiteStatement, entity: UsageRecordEntity) {
        statement.bindLong(1, entity.id)
        statement.bindLong(2, entity.createdAt)
        statement.bindText(3, entity.source)
        val _tmpProviderId: String? = entity.providerId
        if (_tmpProviderId == null) {
          statement.bindNull(4)
        } else {
          statement.bindText(4, _tmpProviderId)
        }
        val _tmpModelId: String? = entity.modelId
        if (_tmpModelId == null) {
          statement.bindNull(5)
        } else {
          statement.bindText(5, _tmpModelId)
        }
        val _tmpModelName: String? = entity.modelName
        if (_tmpModelName == null) {
          statement.bindNull(6)
        } else {
          statement.bindText(6, _tmpModelName)
        }
        val _tmpAssistantId: String? = entity.assistantId
        if (_tmpAssistantId == null) {
          statement.bindNull(7)
        } else {
          statement.bindText(7, _tmpAssistantId)
        }
        val _tmpConversationId: String? = entity.conversationId
        if (_tmpConversationId == null) {
          statement.bindNull(8)
        } else {
          statement.bindText(8, _tmpConversationId)
        }
        statement.bindLong(9, entity.promptTokens.toLong())
        statement.bindLong(10, entity.completionTokens.toLong())
        statement.bindLong(11, entity.cachedTokens.toLong())
      }
    }
  }

  public override suspend fun insert(record: UsageRecordEntity): Unit = performSuspending(__db, false, true) { _connection ->
    __insertAdapterOfUsageRecordEntity.insert(_connection, record)
  }

  public override suspend fun getTotals(since: Long): UsageTotals {
    val _sql: String = "SELECT COALESCE(SUM(prompt_tokens), 0) AS promptTokens, COALESCE(SUM(completion_tokens), 0) AS completionTokens, COALESCE(SUM(cached_tokens), 0) AS cachedTokens FROM usage_record WHERE created_at >= ?"
    return performSuspending(__db, true, false) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindLong(_argIndex, since)
        val _columnIndexOfPromptTokens: Int = 0
        val _columnIndexOfCompletionTokens: Int = 1
        val _columnIndexOfCachedTokens: Int = 2
        val _result: UsageTotals
        if (_stmt.step()) {
          val _tmpPromptTokens: Long
          _tmpPromptTokens = _stmt.getLong(_columnIndexOfPromptTokens)
          val _tmpCompletionTokens: Long
          _tmpCompletionTokens = _stmt.getLong(_columnIndexOfCompletionTokens)
          val _tmpCachedTokens: Long
          _tmpCachedTokens = _stmt.getLong(_columnIndexOfCachedTokens)
          _result = UsageTotals(_tmpPromptTokens,_tmpCompletionTokens,_tmpCachedTokens)
        } else {
          error("The query result was empty, but expected a single row to return a NON-NULL object of type 'me.rerere.rikkahub.`data`.db.dao.UsageTotals'.")
        }
        _result
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun getTotalsByBucket(format: String, since: Long): List<UsageBucket> {
    val _sql: String = "SELECT strftime(?, created_at / 1000, 'unixepoch', 'localtime') AS bucket, SUM(prompt_tokens) AS promptTokens, SUM(completion_tokens) AS completionTokens, SUM(cached_tokens) AS cachedTokens FROM usage_record WHERE created_at >= ? GROUP BY bucket ORDER BY bucket"
    return performSuspending(__db, true, false) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindText(_argIndex, format)
        _argIndex = 2
        _stmt.bindLong(_argIndex, since)
        val _columnIndexOfBucket: Int = 0
        val _columnIndexOfPromptTokens: Int = 1
        val _columnIndexOfCompletionTokens: Int = 2
        val _columnIndexOfCachedTokens: Int = 3
        val _result: MutableList<UsageBucket> = mutableListOf()
        while (_stmt.step()) {
          val _item: UsageBucket
          val _tmpBucket: String
          _tmpBucket = _stmt.getText(_columnIndexOfBucket)
          val _tmpPromptTokens: Long
          _tmpPromptTokens = _stmt.getLong(_columnIndexOfPromptTokens)
          val _tmpCompletionTokens: Long
          _tmpCompletionTokens = _stmt.getLong(_columnIndexOfCompletionTokens)
          val _tmpCachedTokens: Long
          _tmpCachedTokens = _stmt.getLong(_columnIndexOfCachedTokens)
          _item = UsageBucket(_tmpBucket,_tmpPromptTokens,_tmpCompletionTokens,_tmpCachedTokens)
          _result.add(_item)
        }
        _result
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun getRequestCountPerDay(source: String, since: Long): List<DayCount> {
    val _sql: String = "SELECT strftime('%Y-%m-%d', created_at / 1000, 'unixepoch', 'localtime') AS day, COUNT(*) AS count FROM usage_record WHERE source = ? AND created_at >= ? GROUP BY day"
    return performSuspending(__db, true, false) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindText(_argIndex, source)
        _argIndex = 2
        _stmt.bindLong(_argIndex, since)
        val _columnIndexOfDay: Int = 0
        val _columnIndexOfCount: Int = 1
        val _result: MutableList<DayCount> = mutableListOf()
        while (_stmt.step()) {
          val _item: DayCount
          val _tmpDay: String
          _tmpDay = _stmt.getText(_columnIndexOfDay)
          val _tmpCount: Int
          _tmpCount = _stmt.getLong(_columnIndexOfCount).toInt()
          _item = DayCount(_tmpDay,_tmpCount)
          _result.add(_item)
        }
        _result
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun getTotalsByModel(since: Long): List<ModelUsage> {
    val _sql: String = "SELECT model_id AS modelId, MAX(model_name) AS modelName, SUM(prompt_tokens) AS promptTokens, SUM(completion_tokens) AS completionTokens, SUM(cached_tokens) AS cachedTokens FROM usage_record WHERE created_at >= ? GROUP BY COALESCE(model_id, model_name) ORDER BY SUM(prompt_tokens + completion_tokens) DESC"
    return performSuspending(__db, true, false) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindLong(_argIndex, since)
        val _columnIndexOfModelId: Int = 0
        val _columnIndexOfModelName: Int = 1
        val _columnIndexOfPromptTokens: Int = 2
        val _columnIndexOfCompletionTokens: Int = 3
        val _columnIndexOfCachedTokens: Int = 4
        val _result: MutableList<ModelUsage> = mutableListOf()
        while (_stmt.step()) {
          val _item: ModelUsage
          val _tmpModelId: String?
          if (_stmt.isNull(_columnIndexOfModelId)) {
            _tmpModelId = null
          } else {
            _tmpModelId = _stmt.getText(_columnIndexOfModelId)
          }
          val _tmpModelName: String?
          if (_stmt.isNull(_columnIndexOfModelName)) {
            _tmpModelName = null
          } else {
            _tmpModelName = _stmt.getText(_columnIndexOfModelName)
          }
          val _tmpPromptTokens: Long
          _tmpPromptTokens = _stmt.getLong(_columnIndexOfPromptTokens)
          val _tmpCompletionTokens: Long
          _tmpCompletionTokens = _stmt.getLong(_columnIndexOfCompletionTokens)
          val _tmpCachedTokens: Long
          _tmpCachedTokens = _stmt.getLong(_columnIndexOfCachedTokens)
          _item = ModelUsage(_tmpModelId,_tmpModelName,_tmpPromptTokens,_tmpCompletionTokens,_tmpCachedTokens)
          _result.add(_item)
        }
        _result
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun getTotalsBySource(since: Long): List<SourceUsage> {
    val _sql: String = "SELECT source, SUM(prompt_tokens) AS promptTokens, SUM(completion_tokens) AS completionTokens, SUM(cached_tokens) AS cachedTokens FROM usage_record WHERE created_at >= ? GROUP BY source ORDER BY SUM(prompt_tokens + completion_tokens) DESC"
    return performSuspending(__db, true, false) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindLong(_argIndex, since)
        val _columnIndexOfSource: Int = 0
        val _columnIndexOfPromptTokens: Int = 1
        val _columnIndexOfCompletionTokens: Int = 2
        val _columnIndexOfCachedTokens: Int = 3
        val _result: MutableList<SourceUsage> = mutableListOf()
        while (_stmt.step()) {
          val _item: SourceUsage
          val _tmpSource: String
          _tmpSource = _stmt.getText(_columnIndexOfSource)
          val _tmpPromptTokens: Long
          _tmpPromptTokens = _stmt.getLong(_columnIndexOfPromptTokens)
          val _tmpCompletionTokens: Long
          _tmpCompletionTokens = _stmt.getLong(_columnIndexOfCompletionTokens)
          val _tmpCachedTokens: Long
          _tmpCachedTokens = _stmt.getLong(_columnIndexOfCachedTokens)
          _item = SourceUsage(_tmpSource,_tmpPromptTokens,_tmpCompletionTokens,_tmpCachedTokens)
          _result.add(_item)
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
