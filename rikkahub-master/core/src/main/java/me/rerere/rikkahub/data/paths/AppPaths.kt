package me.rerere.rikkahub.data.paths

import java.io.File

/**
 * Windows 移植：替代 Android `Context` 的文件目录三件套。
 * 桌面壳（:desktop）负责决定根目录并注入，核心库不感知平台。
 */
interface AppPaths {
    val dataDir: File
    val cacheDir: File
    val filesDir: File
}

/** 桌面默认布局：rootDir 下的 data/cache/files 三个子目录，首次使用时创建 */
class DesktopAppPaths(rootDir: File) : AppPaths {
    override val dataDir: File = File(rootDir, "data").apply { mkdirs() }
    override val cacheDir: File = File(rootDir, "cache").apply { mkdirs() }
    override val filesDir: File = File(rootDir, "files").apply { mkdirs() }
}

/**
 * 桌面端默认根目录：优先 %APPDATA%/RikkaHub（Windows），
 * 否则回落到 ~/.rikkahub，保证非 Windows 调试也能跑。
 */
fun defaultAppRootDir(): File {
    val appData = System.getenv("APPDATA")
    return if (appData != null) {
        File(appData, "RikkaHub")
    } else {
        File(System.getProperty("user.home"), ".rikkahub")
    }.apply { mkdirs() }
}
