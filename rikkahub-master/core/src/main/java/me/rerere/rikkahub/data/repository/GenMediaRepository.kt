package me.rerere.rikkahub.data.repository

import me.rerere.rikkahub.data.db.dao.GenMediaDAO
import me.rerere.rikkahub.data.db.entity.GenMediaEntity

// Windows 移植：getAllMedia 原返回 PagingSource（room3-paging 无 JVM 变体），改 suspend 全量查询
class GenMediaRepository(private val dao: GenMediaDAO) {
    suspend fun getAllMedia(): List<GenMediaEntity> = dao.getAllMedia()

    suspend fun insertMedia(media: GenMediaEntity) = dao.insert(media)

    suspend fun deleteMedia(id: Int) = dao.delete(id)
}
