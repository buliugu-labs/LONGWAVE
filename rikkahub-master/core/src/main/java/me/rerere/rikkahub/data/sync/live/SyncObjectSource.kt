package me.rerere.rikkahub.data.sync.live

/**
 * 同步引擎与本地数据面的唯一接口（平台无关，移动端按同语义实现即可对接同一云端布局）。
 *
 * 设计要点：enumerateLocal 必须便宜（只查索引/文件元数据，不序列化正文），
 * 引擎按 marker 变化决定是否 readLocal，避免每轮全量序列化。
 */
interface SyncObjectSource {
    /**
     * 枚举本地可同步对象：path -> 廉价 marker（如 "update_at:1699999"、"10:1699999"、"size:1234;mtime:99"）。
     * marker 未变则引擎认为内容未变，沿用上轮 hash。
     */
    suspend fun enumerateLocal(): Map<String, String>

    /** 序列化单个对象正文；对象已消失返回 null */
    suspend fun readLocal(path: String): ByteArray?

    /** 对象的本地更新时间（epoch millis，供 manifest 记录与冲突仲裁） */
    suspend fun localUpdatedAt(path: String): Long

    /**
     * 应用远端对象。source 自己做粒度冲突判断：本地更新则返回 false（引擎会走冲突复制+本地覆盖远端）。
     * baseline 是上次三方同步点的远端元数据，可为 null（本地对象不存在过）。
     */
    suspend fun applyRemote(path: String, bytes: ByteArray, baseline: SyncObjectMeta?): Boolean

    /** 远端对象被其他设备删除后，本地删除对应数据 */
    suspend fun deleteLocal(path: String)
}
