package me.rerere.rikkahub.data.db.dao

import androidx.room3.Dao
import androidx.room3.Insert
import androidx.room3.Query
import me.rerere.rikkahub.data.db.entity.GenMediaEntity

@Dao
interface GenMediaDAO {
    // Windows 移植一期：PagingSource 版本暂不迁移（room3-paging 无 JVM 变体）
    @Query("SELECT * FROM genmediaentity ORDER BY create_at DESC")
    suspend fun getAllMedia(): List<GenMediaEntity>

    @Insert
    suspend fun insert(media: GenMediaEntity)

    @Query("DELETE FROM genmediaentity WHERE id = :id")
    suspend fun delete(id: Int)
}
