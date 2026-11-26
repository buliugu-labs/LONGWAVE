package me.rerere.rikkahub.data.db.dao

import androidx.room3.Dao
import androidx.room3.Insert
import androidx.room3.OnConflictStrategy
import androidx.room3.Query
import me.rerere.rikkahub.data.db.entity.TranslationHistoryEntity

@Dao
interface TranslationHistoryDAO {
    // Windows 移植一期：原 pagingAll(PagingSource) 暂不迁移，改为 suspend 全量查询
    @Query("SELECT * FROM translation_history ORDER BY create_at DESC")
    suspend fun getAll(): List<TranslationHistoryEntity>

    @Insert(onConflict = OnConflictStrategy.REPLACE)
    suspend fun insert(entity: TranslationHistoryEntity)

    @Query("DELETE FROM translation_history WHERE id = :id")
    suspend fun deleteById(id: String)

    @Query("DELETE FROM translation_history")
    suspend fun deleteAll()

    // 只留最新的 keep 条
    @Query("DELETE FROM translation_history WHERE id NOT IN (SELECT id FROM translation_history ORDER BY create_at DESC LIMIT :keep)")
    suspend fun trimTo(keep: Int)
}
