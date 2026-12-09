package com.buliugu.longwave

import android.content.Context
import android.util.Log
import java.io.File

/**
 * 首启把 APK assets/static 解压到 filesDir/static（lw-server 的 --static-root）。
 * 版本标记不一致时整目录重拷，避免旧版本残留文件。
 */
object Assets {
    private const val TAG = "Longwave"
    private const val ASSET_ROOT = "static"
    private const val MARKER_NAME = ".lw-static-version"

    fun ensureExtracted(ctx: Context): File {
        val dest = File(ctx.filesDir, ASSET_ROOT)
        val marker = File(ctx.filesDir, MARKER_NAME)
        val expect = "${BuildConfig.VERSION_NAME}+${BuildConfig.VERSION_CODE}"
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
