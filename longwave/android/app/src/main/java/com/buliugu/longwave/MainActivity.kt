package com.buliugu.longwave

import android.annotation.SuppressLint
import android.app.Activity
import android.graphics.Color
import android.os.Bundle
import android.util.Log
import android.view.WindowInsets
import android.widget.FrameLayout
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

    /** 返回桥问答代际：连按返回时旧问答作废，防双导航 */
    private var backToken = 0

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

        // targetSdk 35+ 强制 edge-to-edge：内容默认延伸到状态栏/手势条底下，
        // web-ui 顶栏按钮（侧边栏开关）会被状态栏时钟压住点不到。
        // 用窗口 insets 把内容顶下去（桌面 Tauri 有原生标题栏，无此问题）。
        // 注意：WebView 自身无视 View padding（内容画满全视图），
        // 必须包一层 FrameLayout、insets padding 加在容器上。
        val root = FrameLayout(this)
        root.addView(web, FrameLayout.LayoutParams(
            FrameLayout.LayoutParams.MATCH_PARENT,
            FrameLayout.LayoutParams.MATCH_PARENT,
        ))
        root.setOnApplyWindowInsetsListener { v, insets ->
            val bars = insets.getInsets(WindowInsets.Type.systemBars())
            v.setPadding(bars.left, bars.top, bars.right, bars.bottom)
            insets
        }

        setContentView(root)

        val port = LongwaveApp.PORT
        if (port <= 0) {
            // Application 起服失败会直接崩，走不到这；兜底防白屏
            Log.e(TAG, "no server port, finishing")
            finish()
            return
        }
        web.loadUrl("http://127.0.0.1:$port/")
    }

    // 系统返回（手势/按键）：先问 web 能否消化这条返回（转场反放动画/关抽屉，见 native-back.ts）；
    // web 认领（返回 true）就自己导航，native 什么都不做；不认领才回退到
    // WebView history 后退（子页→宫格→主页），栈底才真正退出。
    // manifest 未开 enableOnBackInvokedCallback，targetSdk 37 也仍走这条传统分发。
    @Suppress("DEPRECATION")
    override fun onBackPressed() {
        val token = ++backToken
        var acted = false
        // 看门狗：页面 JS 死掉/重载中桥不回话时，300ms 后兜底执行，杜绝「返回键失灵」
        web.postDelayed({
            if (token == backToken && !acted) {
                acted = true
                fallbackBack()
            }
        }, BACK_WATCHDOG_MS)
        web.evaluateJavascript("window.__lwNativeBack ? window.__lwNativeBack() : false") { handled ->
            if (token != backToken || acted) return@evaluateJavascript
            acted = true
            if (handled != "true") fallbackBack()
        }
    }

    private fun fallbackBack() {
        if (isFinishing || isDestroyed) return
        if (web.canGoBack()) web.goBack() else finish()
    }

    override fun onDestroy() {
        web.destroy()
        super.onDestroy()
    }

    companion object {
        private const val TAG = "Longwave"
        private const val WEB_TAG = "LongwaveWeb"
        private const val BACK_WATCHDOG_MS = 300L
    }
}
