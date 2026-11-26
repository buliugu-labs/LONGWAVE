package me.rerere.rikkahub.data.skills

import java.io.File
import java.net.JarURLConnection
import java.net.URL
import java.util.jar.JarFile

/**
 * 内置技能：随程序打包的技能目录（SKILL.md + 附属文件），结构与用户技能相同。
 *
 * Windows 移植：Android 版从 `assets/builtin_skills/` 解到 filesDir，用 packageManager.lastUpdateTime
 * 作为版本戳。桌面版改从 classpath 资源 `builtin_skills/` 读取（exploded classes 与 jar 两种形态都支持），
 * 版本戳取资源根 URL：换一次安装/打包就自然失效重解。
 */
internal object BuiltinSkills {
    private const val RESOURCE_ROOT = "builtin_skills"
    private const val VERSION_FILE = ".version"

    fun extractIfNeeded(classLoader: ClassLoader, targetDir: File) {
        val root = classLoader.getResource(RESOURCE_ROOT) ?: return
        val stamp = root.toString()
        val versionFile = targetDir.resolve(VERSION_FILE)
        if (versionFile.exists() && versionFile.readText() == stamp) return

        // 先解到临时目录再替换，避免中途失败留下半套内容或新版缺文件
        val staging = targetDir.resolveSibling(".${targetDir.name}.staging")
        staging.deleteRecursively()
        staging.mkdirs()
        when (root.protocol) {
            "file" -> copyDirectory(File(root.toURI()), staging)
            "jar" -> copyJarEntries(root, staging)
            else -> error("Unsupported builtin skills resource: $root")
        }
        staging.resolve(VERSION_FILE).writeText(stamp)

        targetDir.deleteRecursively()
        if (!staging.renameTo(targetDir)) {
            staging.deleteRecursively()
            error("Failed to move builtin skills into ${targetDir.absolutePath}")
        }
    }

    private fun copyDirectory(source: File, target: File) {
        source.listFiles().orEmpty().forEach { entry ->
            val dest = target.resolve(entry.name)
            if (entry.isDirectory) copyDirectory(entry, dest) else entry.copyTo(dest)
        }
    }

    private fun copyJarEntries(root: URL, target: File) {
        val connection = root.openConnection() as JarURLConnection
        // JarFile 由连接持有并负责关闭，勿在此 close()
        val jar = connection.jarFile
        val parentPrefix = connection.entryName.let { if (it.endsWith("/")) it else "$it/" }
        // Windows 移植：Android 版解压后给 shebang 脚本 setExecutable，桌面端 workspace 未接，先不处理权限
        jar.entries().asSequence()
            .filter { !it.isDirectory && it.name.startsWith(parentPrefix) }
            .forEach { entry ->
                val relative = entry.name.removePrefix(parentPrefix)
                val dest = target.resolve(relative)
                if (!dest.canonicalFile.toPath().startsWith(target.canonicalFile.toPath())) return@forEach
                jar.getInputStream(entry).use { input ->
                    dest.parentFile?.mkdirs()
                    dest.outputStream().use { input.copyTo(it) }
                }
            }
    }
}

/**
 * 合并用户技能与内置技能，用户技能优先：与用户技能同名时内置技能会被覆盖。
 */
internal fun mergeWithBuiltinSkills(
    local: List<SkillMetadata>,
    builtin: List<SkillMetadata>,
): List<SkillMetadata> {
    val localNames = local.mapTo(HashSet()) { it.name }
    return local + builtin.filter { it.name !in localNames }
}
