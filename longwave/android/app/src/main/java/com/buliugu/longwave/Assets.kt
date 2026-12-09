package com.buliugu.longwave

import android.content.Context
import android.util.Log
import java.io.File

/**
 * 首启把 APK assets/static 解压到 filesDir/static（lw-server 的 --static-root）。
 * 指纹不一致时整目录重拷，避免旧文件残留。
 *
 * 指纹 = assets/static/index.html 的 SHA-256：前端任何构建产物变化都会体现在
 * index.html（引用哈希文件名），比版本号可靠——同版本号覆盖安装也能触发重解压
 * （旧实现用 versionName+Code，开发期同号覆盖装机跑的还是旧前端，实测踩过）。
 */
object Assets {
    private const val TAG = "Longwave"
    private const val ASSET_ROOT = "static"
    private const val MARKER_NAME = ".lw-static-version"

    fun ensureExtracted(ctx: Context): File {
        val dest = File(ctx.filesDir, ASSET_ROOT)
        val marker = File(ctx.filesDir, MARKER_NAME)
        val expect = indexFingerprint(ctx)
        if (dest.isDirectory && marker.isFile && marker.readText() == expect) {
            return dest
        }
        if (dest.exists()) dest.deleteRecursively()
        dest.mkdirs()
        copyAssetTree(ctx, ASSET_ROOT, dest)
        marker.writeText(expect)
        Log.i(TAG, "static assets extracted to ${dest.absolutePath}")
        return dest
    }

    private fun indexFingerprint(ctx: Context): String {
        val bytes = ctx.assets.open("$ASSET_ROOT/index.html").use { it.readBytes() }
        return java.security.MessageDigest.getInstance("SHA-256")
            .digest(bytes)
            .joinToString("") { "%02x".format(it) }
    }

    private fun copyAssetTree(ctx: Context, assetPath: String, out: File) {
        val am = ctx.assets
        val children = am.list(assetPath)
        // 注意：新版 Android 对"文件"路径 list() 返回空数组而非 null，
        // 只判 null 会把文件建成空目录（小米 HyperOS 实测踩坑）。
        if (children.isNullOrEmpty()) {
            out.parentFile?.mkdirs()
            am.open(assetPath).use { input ->
                out.outputStream().use { output -> input.copyTo(output) }
            }
        } else {
            out.mkdirs()
            for (child in children) {
                copyAssetTree(ctx, "$assetPath/$child", File(out, child))
            }
        }
    }
}
