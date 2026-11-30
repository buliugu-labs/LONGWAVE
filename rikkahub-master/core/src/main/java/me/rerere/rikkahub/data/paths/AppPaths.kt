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
 * 桌面端默认根目录：优先 %APPDATA%/Longwave（Windows），
 * 否则回落到 ~/.longwave，保证非 Windows 调试也能跑。
 */
fun defaultAppRootDir(): File {
    val appData = System.getenv("APPDATA")
    return if (appData != null) {
        File(appData, "Longwave")
    } else {
        File(System.getProperty("user.home"), ".longwave")
    }.apply { mkdirs() }
}

/**
 * Longwave 更名迁移：老 RikkaHub Windows 数据一次性整份拷贝到 Longwave 目录。
 * 只拷不移不删——旧安装随时可回退；拷贝失败不阻塞启动（宁可起空库也别锁死用户）。
 */
fun migrateLegacyAppRootDir() {
    val appData = System.getenv("APPDATA") ?: return
    val legacy = File(appData, "RikkaHub")
    val target = defaultAppRootDir()
    if (legacy == target || !legacy.isDirectory()) return
    if (File(target, "data").exists()) return // 已经迁过 / 新装用户
    runCatching {
        legacy.copyRecursively(target, overwrite = false)
    }
}
