package me.rerere.rikkahub.`data`.db.dao

import androidx.room3.EntityInsertAdapter
import androidx.room3.RoomDatabase
import androidx.room3.coroutines.createFlow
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
import kotlinx.coroutines.flow.Flow
import me.rerere.rikkahub.`data`.db.entity.WorkspaceEntity

@Generated(value = ["androidx.room3.RoomProcessor"])
@Suppress(names = ["UNCHECKED_CAST", "DEPRECATION", "REDUNDANT_PROJECTION", "REMOVAL", "MemberExtensionConflict"])
internal class WorkspaceDAO_Impl(
  __db: RoomDatabase,
) : WorkspaceDAO {
  private val __db: RoomDatabase

  private val __insertAdapterOfWorkspaceEntity: EntityInsertAdapter<WorkspaceEntity>
  init {
    this.__db = __db
    this.__insertAdapterOfWorkspaceEntity = object : EntityInsertAdapter<WorkspaceEntity>() {
      protected override fun createQuery(): String = "INSERT OR REPLACE INTO `workspaces` (`id`,`name`,`root`,`shell_status`,`created_at`,`updated_at`,`last_access_at`,`tool_approvals`,`shell_compatibility_mode`,`type`,`ssh_config`,`storage_mounts`) VALUES (?,?,?,?,?,?,?,?,?,?,?,?)"

      protected override fun bind(statement: SQLiteStatement, entity: WorkspaceEntity) {
        statement.bindText(1, entity.id)
        statement.bindText(2, entity.name)
        statement.bindText(3, entity.root)
        statement.bindText(4, entity.shellStatus)
        statement.bindLong(5, entity.createdAt)
        statement.bindLong(6, entity.updatedAt)
        val _tmpLastAccessAt: Long? = entity.lastAccessAt
        if (_tmpLastAccessAt == null) {
          statement.bindNull(7)
        } else {
          statement.bindLong(7, _tmpLastAccessAt)
        }
        statement.bindText(8, entity.toolApprovals)
        val _tmp: Int = if (entity.shellCompatibilityMode) 1 else 0
        statement.bindLong(9, _tmp.toLong())
        statement.bindText(10, entity.type)
        val _tmpSshConfig: String? = entity.sshConfig
        if (_tmpSshConfig == null) {
          statement.bindNull(11)
        } else {
          statement.bindText(11, _tmpSshConfig)
        }
        statement.bindText(12, entity.storageMounts)
      }
    }
  }

  public override suspend fun upsert(workspace: WorkspaceEntity): Unit = performSuspending(__db, false, true) { _connection ->
    __insertAdapterOfWorkspaceEntity.insert(_connection, workspace)
  }

  public override fun listFlow(): Flow<List<WorkspaceEntity>> {
    val _sql: String = "SELECT * FROM workspaces ORDER BY updated_at DESC"
    return createFlow(__db, false, arrayOf("workspaces")) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        val _columnIndexOfId: Int = getColumnIndexOrThrow(_stmt, "id")
        val _columnIndexOfName: Int = getColumnIndexOrThrow(_stmt, "name")
        val _columnIndexOfRoot: Int = getColumnIndexOrThrow(_stmt, "root")
        val _columnIndexOfShellStatus: Int = getColumnIndexOrThrow(_stmt, "shell_status")
        val _columnIndexOfCreatedAt: Int = getColumnIndexOrThrow(_stmt, "created_at")
        val _columnIndexOfUpdatedAt: Int = getColumnIndexOrThrow(_stmt, "updated_at")
        val _columnIndexOfLastAccessAt: Int = getColumnIndexOrThrow(_stmt, "last_access_at")
        val _columnIndexOfToolApprovals: Int = getColumnIndexOrThrow(_stmt, "tool_approvals")
        val _columnIndexOfShellCompatibilityMode: Int = getColumnIndexOrThrow(_stmt, "shell_compatibility_mode")
        val _columnIndexOfType: Int = getColumnIndexOrThrow(_stmt, "type")
        val _columnIndexOfSshConfig: Int = getColumnIndexOrThrow(_stmt, "ssh_config")
        val _columnIndexOfStorageMounts: Int = getColumnIndexOrThrow(_stmt, "storage_mounts")
        val _result: MutableList<WorkspaceEntity> = mutableListOf()
        while (_stmt.step()) {
          val _item: WorkspaceEntity
          val _tmpId: String
          _tmpId = _stmt.getText(_columnIndexOfId)
          val _tmpName: String
          _tmpName = _stmt.getText(_columnIndexOfName)
          val _tmpRoot: String
          _tmpRoot = _stmt.getText(_columnIndexOfRoot)
          val _tmpShellStatus: String
          _tmpShellStatus = _stmt.getText(_columnIndexOfShellStatus)
          val _tmpCreatedAt: Long
          _tmpCreatedAt = _stmt.getLong(_columnIndexOfCreatedAt)
          val _tmpUpdatedAt: Long
          _tmpUpdatedAt = _stmt.getLong(_columnIndexOfUpdatedAt)
          val _tmpLastAccessAt: Long?
          if (_stmt.isNull(_columnIndexOfLastAccessAt)) {
            _tmpLastAccessAt = null
          } else {
            _tmpLastAccessAt = _stmt.getLong(_columnIndexOfLastAccessAt)
          }
          val _tmpToolApprovals: String
          _tmpToolApprovals = _stmt.getText(_columnIndexOfToolApprovals)
          val _tmpShellCompatibilityMode: Boolean
          val _tmp: Int
          _tmp = _stmt.getLong(_columnIndexOfShellCompatibilityMode).toInt()
          _tmpShellCompatibilityMode = _tmp != 0
          val _tmpType: String
          _tmpType = _stmt.getText(_columnIndexOfType)
          val _tmpSshConfig: String?
          if (_stmt.isNull(_columnIndexOfSshConfig)) {
            _tmpSshConfig = null
          } else {
            _tmpSshConfig = _stmt.getText(_columnIndexOfSshConfig)
          }
          val _tmpStorageMounts: String
          _tmpStorageMounts = _stmt.getText(_columnIndexOfStorageMounts)
          _item = WorkspaceEntity(_tmpId,_tmpName,_tmpRoot,_tmpShellStatus,_tmpCreatedAt,_tmpUpdatedAt,_tmpLastAccessAt,_tmpToolApprovals,_tmpShellCompatibilityMode,_tmpType,_tmpSshConfig,_tmpStorageMounts)
          _result.add(_item)
        }
        _result
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun getById(id: String): WorkspaceEntity? {
    val _sql: String = "SELECT * FROM workspaces WHERE id = ?"
    return performSuspending(__db, true, false) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindText(_argIndex, id)
        val _columnIndexOfId: Int = getColumnIndexOrThrow(_stmt, "id")
        val _columnIndexOfName: Int = getColumnIndexOrThrow(_stmt, "name")
        val _columnIndexOfRoot: Int = getColumnIndexOrThrow(_stmt, "root")
        val _columnIndexOfShellStatus: Int = getColumnIndexOrThrow(_stmt, "shell_status")
        val _columnIndexOfCreatedAt: Int = getColumnIndexOrThrow(_stmt, "created_at")
        val _columnIndexOfUpdatedAt: Int = getColumnIndexOrThrow(_stmt, "updated_at")
        val _columnIndexOfLastAccessAt: Int = getColumnIndexOrThrow(_stmt, "last_access_at")
        val _columnIndexOfToolApprovals: Int = getColumnIndexOrThrow(_stmt, "tool_approvals")
        val _columnIndexOfShellCompatibilityMode: Int = getColumnIndexOrThrow(_stmt, "shell_compatibility_mode")
        val _columnIndexOfType: Int = getColumnIndexOrThrow(_stmt, "type")
        val _columnIndexOfSshConfig: Int = getColumnIndexOrThrow(_stmt, "ssh_config")
        val _columnIndexOfStorageMounts: Int = getColumnIndexOrThrow(_stmt, "storage_mounts")
        val _result: WorkspaceEntity?
        if (_stmt.step()) {
          val _tmpId: String
          _tmpId = _stmt.getText(_columnIndexOfId)
          val _tmpName: String
          _tmpName = _stmt.getText(_columnIndexOfName)
          val _tmpRoot: String
          _tmpRoot = _stmt.getText(_columnIndexOfRoot)
          val _tmpShellStatus: String
          _tmpShellStatus = _stmt.getText(_columnIndexOfShellStatus)
          val _tmpCreatedAt: Long
          _tmpCreatedAt = _stmt.getLong(_columnIndexOfCreatedAt)
          val _tmpUpdatedAt: Long
          _tmpUpdatedAt = _stmt.getLong(_columnIndexOfUpdatedAt)
          val _tmpLastAccessAt: Long?
          if (_stmt.isNull(_columnIndexOfLastAccessAt)) {
            _tmpLastAccessAt = null
          } else {
            _tmpLastAccessAt = _stmt.getLong(_columnIndexOfLastAccessAt)
          }
          val _tmpToolApprovals: String
          _tmpToolApprovals = _stmt.getText(_columnIndexOfToolApprovals)
          val _tmpShellCompatibilityMode: Boolean
          val _tmp: Int
          _tmp = _stmt.getLong(_columnIndexOfShellCompatibilityMode).toInt()
          _tmpShellCompatibilityMode = _tmp != 0
          val _tmpType: String
          _tmpType = _stmt.getText(_columnIndexOfType)
          val _tmpSshConfig: String?
          if (_stmt.isNull(_columnIndexOfSshConfig)) {
            _tmpSshConfig = null
          } else {
            _tmpSshConfig = _stmt.getText(_columnIndexOfSshConfig)
          }
          val _tmpStorageMounts: String
          _tmpStorageMounts = _stmt.getText(_columnIndexOfStorageMounts)
          _result = WorkspaceEntity(_tmpId,_tmpName,_tmpRoot,_tmpShellStatus,_tmpCreatedAt,_tmpUpdatedAt,_tmpLastAccessAt,_tmpToolApprovals,_tmpShellCompatibilityMode,_tmpType,_tmpSshConfig,_tmpStorageMounts)
        } else {
          _result = null
        }
        _result
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun getAll(): List<WorkspaceEntity> {
    val _sql: String = "SELECT * FROM workspaces"
    return performSuspending(__db, true, false) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        val _columnIndexOfId: Int = getColumnIndexOrThrow(_stmt, "id")
        val _columnIndexOfName: Int = getColumnIndexOrThrow(_stmt, "name")
        val _columnIndexOfRoot: Int = getColumnIndexOrThrow(_stmt, "root")
        val _columnIndexOfShellStatus: Int = getColumnIndexOrThrow(_stmt, "shell_status")
        val _columnIndexOfCreatedAt: Int = getColumnIndexOrThrow(_stmt, "created_at")
        val _columnIndexOfUpdatedAt: Int = getColumnIndexOrThrow(_stmt, "updated_at")
        val _columnIndexOfLastAccessAt: Int = getColumnIndexOrThrow(_stmt, "last_access_at")
        val _columnIndexOfToolApprovals: Int = getColumnIndexOrThrow(_stmt, "tool_approvals")
        val _columnIndexOfShellCompatibilityMode: Int = getColumnIndexOrThrow(_stmt, "shell_compatibility_mode")
        val _columnIndexOfType: Int = getColumnIndexOrThrow(_stmt, "type")
        val _columnIndexOfSshConfig: Int = getColumnIndexOrThrow(_stmt, "ssh_config")
        val _columnIndexOfStorageMounts: Int = getColumnIndexOrThrow(_stmt, "storage_mounts")
        val _result: MutableList<WorkspaceEntity> = mutableListOf()
        while (_stmt.step()) {
          val _item: WorkspaceEntity
          val _tmpId: String
          _tmpId = _stmt.getText(_columnIndexOfId)
          val _tmpName: String
          _tmpName = _stmt.getText(_columnIndexOfName)
          val _tmpRoot: String
          _tmpRoot = _stmt.getText(_columnIndexOfRoot)
          val _tmpShellStatus: String
          _tmpShellStatus = _stmt.getText(_columnIndexOfShellStatus)
          val _tmpCreatedAt: Long
          _tmpCreatedAt = _stmt.getLong(_columnIndexOfCreatedAt)
          val _tmpUpdatedAt: Long
          _tmpUpdatedAt = _stmt.getLong(_columnIndexOfUpdatedAt)
          val _tmpLastAccessAt: Long?
          if (_stmt.isNull(_columnIndexOfLastAccessAt)) {
            _tmpLastAccessAt = null
          } else {
            _tmpLastAccessAt = _stmt.getLong(_columnIndexOfLastAccessAt)
          }
          val _tmpToolApprovals: String
          _tmpToolApprovals = _stmt.getText(_columnIndexOfToolApprovals)
          val _tmpShellCompatibilityMode: Boolean
          val _tmp: Int
          _tmp = _stmt.getLong(_columnIndexOfShellCompatibilityMode).toInt()
          _tmpShellCompatibilityMode = _tmp != 0
          val _tmpType: String
          _tmpType = _stmt.getText(_columnIndexOfType)
          val _tmpSshConfig: String?
          if (_stmt.isNull(_columnIndexOfSshConfig)) {
            _tmpSshConfig = null
          } else {
            _tmpSshConfig = _stmt.getText(_columnIndexOfSshConfig)
          }
          val _tmpStorageMounts: String
          _tmpStorageMounts = _stmt.getText(_columnIndexOfStorageMounts)
          _item = WorkspaceEntity(_tmpId,_tmpName,_tmpRoot,_tmpShellStatus,_tmpCreatedAt,_tmpUpdatedAt,_tmpLastAccessAt,_tmpToolApprovals,_tmpShellCompatibilityMode,_tmpType,_tmpSshConfig,_tmpStorageMounts)
          _result.add(_item)
        }
        _result
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun updateShellStatus(
    id: String,
    shellStatus: String,
    updatedAt: Long,
  ): Int {
    val _sql: String = "UPDATE workspaces SET shell_status = ?, updated_at = ? WHERE id = ?"
    return performSuspending(__db, false, true) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        _stmt.bindText(_argIndex, shellStatus)
        _argIndex = 2
        _stmt.bindLong(_argIndex, updatedAt)
        _argIndex = 3
        _stmt.bindText(_argIndex, id)
        _stmt.step()
        getTotalChangedRows(_connection)
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun setShellCompatibilityMode(
    id: String,
    enabled: Boolean,
    updatedAt: Long,
  ): Int {
    val _sql: String = "UPDATE workspaces SET shell_compatibility_mode = ?, updated_at = ? WHERE id = ?"
    return performSuspending(__db, false, true) { _connection ->
      val _stmt: SQLiteStatement = _connection.prepare(_sql)
      try {
        var _argIndex: Int = 1
        val _tmp: Int = if (enabled) 1 else 0
        _stmt.bindLong(_argIndex, _tmp.toLong())
        _argIndex = 2
        _stmt.bindLong(_argIndex, updatedAt)
        _argIndex = 3
        _stmt.bindText(_argIndex, id)
        _stmt.step()
        getTotalChangedRows(_connection)
      } finally {
        _stmt.close()
      }
    }
  }

  public override suspend fun deleteById(id: String): Int {
    val _sql: String = "DELETE FROM workspaces WHERE id = ?"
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
