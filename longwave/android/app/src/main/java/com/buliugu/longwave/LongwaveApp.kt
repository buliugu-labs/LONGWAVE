package com.buliugu.longwave

import android.app.Application
import android.util.Log

/**
 * 服务器随进程生灭：Application 阶段起服（MainActivity 重建/旋转都不影响），
 * WebView 只负责加载 http://127.0.0.1:<port>。
 */
class LongwaveApp : Application() {
    override fun onCreate() {
        super.onCreate()
        val staticDir = Assets.ensureExtracted(this)
        val port = try {
            NativeBridge.nativeStart(filesDir.absolutePath, staticDir.absolutePath)
        } catch (e: RuntimeException) {
            Log.e(TAG, "nativeStart failed", e)
            throw e // debug 阶段直接崩给用户看，别留白屏迷惑排查
        }
        require(port > 0) { "nativeStart returned non-positive port: $port" }
        PORT = port
        Log.i(TAG, "lw-server up on port $port")
    }

    companion object {
        private const val TAG = "Longwave"

        @Volatile
        var PORT: Int = -1
    }
}
