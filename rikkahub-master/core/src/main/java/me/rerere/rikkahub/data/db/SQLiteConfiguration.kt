package me.rerere.rikkahub.data.db

/**
 * Windows 移植：原实现是给 requery sqlite-android 挂 libsimple 扩展
 * （context.applicationInfo.nativeLibraryDir + "/libsimple"），JVM 端用
 * BundledSQLiteDriver + 内置 trigram 分词器，扩展加载整套删除，只保留库名常量。
 * 库名保持与 Android 一致（文件名无 .db 后缀），备份导入时文件名可直接对应。
 */
internal object SQLiteConfiguration {
    const val DATABASE_NAME = "rikka_hub"
}
