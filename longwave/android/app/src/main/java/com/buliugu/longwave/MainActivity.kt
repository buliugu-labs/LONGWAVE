package com.buliugu.longwave

import android.annotation.SuppressLint
import android.app.Activity
import android.graphics.Color
import android.os.Bundle
import android.util.Log
import android.webkit.ConsoleMessage
import android.webkit.WebChromeClient
import android.webkit.WebSettings
import android.webkit.WebView
import android.webkit.WebViewClient

/**
 * 单 Activity + WebView 壳。业务全在 web-ui（React SPA）与 lw-server（Rust），
 * 这里只做：加载回环地址、控制台转发、debug 远程调试开关。
 */
class MainActivity : Activity() {
    private lateinit var web: WebView

    @SuppressLint("SetJavaScriptEnabled")
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        if (BuildConfig.DEBUG) {
            // chrome://inspect 远程调试 web-ui
            WebView.setWebContentsDebuggingEnabled(true)
        }

        web = WebView(this)
        web.setBackgroundColor(Color.WHITE)
        web.settings.apply {
            javaScriptEnabled = true
            domStorageEnabled = true
            mediaPlaybackRequiresUserGesture = false
            // 壳只服务回环内容，禁文件访问收安全面
            allowFileAccess = false
            cacheMode = WebSettings.LOAD_DEFAULT
        }
        web.webChromeClient = object : WebChromeClient() {
            override fun onConsoleMessage(msg: ConsoleMessage): Boolean {
                Log.d(WEB_TAG, "${msg.message()} (-- ${msg.sourceId()}:${msg.lineNumber()})")
                return true
            }
        }
        // 所有导航留在 WebView 内（SPA 路由 + 回环 API）
        web.webViewClient = WebViewClient()

        setContentView(web)

        val port = LongwaveApp.PORT
        if (port <= 0) {
            // Application 起服失败会直接崩，走不到这；兜底防白屏
            Log.e(TAG, "no server port, finishing")
            finish()
            return
        }
        web.loadUrl("http://127.0.0.1:$port/")
    }

    override fun onDestroy() {
        web.destroy()
        super.onDestroy()
    }

    companion object {
        private const val TAG = "Longwave"
        private const val WEB_TAG = "LongwaveWeb"
    }
}
