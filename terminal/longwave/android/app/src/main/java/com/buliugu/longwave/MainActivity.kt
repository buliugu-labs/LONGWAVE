package com.buliugu.longwave

import android.annotation.SuppressLint
import android.app.Activity
import android.content.Intent
import android.content.res.Configuration
import android.graphics.Color
import android.graphics.drawable.ColorDrawable
import android.animation.ValueAnimator
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.util.Log
import android.view.View
import android.view.WindowInsets
import android.view.WindowInsetsController
import android.view.animation.DecelerateInterpolator
import android.widget.FrameLayout
import android.webkit.ConsoleMessage
import android.webkit.JavascriptInterface
import android.webkit.ValueCallback
import android.webkit.WebChromeClient
import android.webkit.WebResourceRequest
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

    /** #31：AOSP parseResult 语义自提（MIUI 魔改版对 clipData 返 null）：clipData → data → extras */
    private fun extractUrisFromIntent(data: Intent): Array<Uri>? {
        val clip = data.clipData
        if (clip != null && clip.itemCount > 0) {
            val out = mutableListOf<Uri>()
            for (i in 0 until clip.itemCount) {
                clip.getItemAt(i).uri?.let { out.add(it) }
            }
            if (out.isNotEmpty()) return out.toTypedArray()
        }
        data.data?.let { return arrayOf(it) }
        return extractUrisFromExtras(data)
    }

    /** #31：MIUI photopicker 结果兜底提取——扫 extras 里的 Uri / Uri[] / List<Uri> / content 字符串 */
    private fun extractUrisFromExtras(data: Intent): Array<Uri>? {
        val extras = data.extras ?: return null
        val out = mutableListOf<Uri>()
        for (k in extras.keySet()) {
            when (val v = extras.get(k)) {
                is Uri -> out.add(v)
                is Array<*> -> v.forEach { if (it is Uri) out.add(it) }
                is List<*> -> v.forEach { e ->
                    when (e) {
                        is Uri -> out.add(e)
                        is String -> {
                            val u = Uri.parse(e)
                            if (u.scheme == "content") out.add(u)
                        }
                    }
                }
                is String -> {
                    val u = Uri.parse(v)
                    if (u.scheme == "content") out.add(u)
                }
            }
        }
        return if (out.isEmpty()) null else out.toTypedArray()
    }

    /** #31：web-ui <input type=file> 的选择器回调；null = 无选择器在飞 */
    private var fileChooserCallback: ValueCallback<Array<Uri>>? = null
    private val fileChooserRequestCode = 0x5101

    /** web 推过来的应用主题（明暗 + 底色）；null = 尚未收到，沿用系统深浅色 */
    private var webDark: Boolean? = null
    private var webBackground: Int? = null

    @SuppressLint("SetJavaScriptEnabled")
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        if (BuildConfig.DEBUG) {
            // chrome://inspect 远程调试 web-ui
            WebView.setWebContentsDebuggingEnabled(true)
        }

        web = WebView(this)
        if (BuildConfig.DEBUG) {
            // 调试桥：运行时切 forceDark/算法取色并读回状态（配合 DevTools 协议
            // 做 prefers-color-scheme 门控的 A/B 实测，见深色跟随排查记录）
            web.addJavascriptInterface(
                object {
                    // @JavascriptInterface 跑在 JavaBridge 线程，WebView 方法必须
                    // 回主线程调；latch 同步等结果，方便 DevTools 脚本直接读返回
                    @JavascriptInterface
                    @Suppress("DEPRECATION")
                    fun dbgSetForceDark(mode: Int): String = dbgRun {
                        web.settings.forceDark = mode
                        "ok"
                    }

                    @JavascriptInterface
                    fun dbgSetAlgorithmicDarkening(allowed: Boolean): String = dbgRun {
                        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                            web.settings.setAlgorithmicDarkeningAllowed(allowed)
                        }
                        "ok"
                    }

                    @JavascriptInterface
                    @Suppress("DEPRECATION")
                    fun dbgGetState(): String = dbgRun {
                        "forceDark=" + web.settings.forceDark +
                            ",algDark=" + web.settings.isAlgorithmicDarkeningAllowed
                    }

                    @JavascriptInterface
                    fun dbgNight(): String = dbgRun {
                        val uiMode = resources.configuration.uiMode
                        val night = (uiMode and Configuration.UI_MODE_NIGHT_MASK) ==
                            Configuration.UI_MODE_NIGHT_YES
                        "uiMode=$uiMode night=$night"
                    }

                    private fun dbgRun(block: () -> String): String {
                        var out = "?"
                        val latch = java.util.concurrent.CountDownLatch(1)
                        web.post {
                            out = try {
                                block()
                            } catch (t: Throwable) {
                                "ERR=" + t
                            }
                            latch.countDown()
                        }
                        latch.await(2, java.util.concurrent.TimeUnit.SECONDS)
                        return out
                    }
                },
                "__lwDebug",
            )
        }

        // 深浅色「跟随系统」的原生真值桥。WebView 的 prefers-color-scheme 在部分
        // 内核/ROM（小米13Pro/WebView153 实测：系统深色 + 算法取色已开，matchMedia
        // 仍恒报 light）不随系统深浅色变化，web-ui 的「跟随系统」因此失效。
        // 系统深浅色的唯一真值是 App 自己的 Configuration.uiMode——直接暴露给 web，
        // 绕开 WebView 媒体查询管道。桌面（Tauri/WebView2）与浏览器没有这个桥，
        // web 端检测不到 __lwNative 会自动回退 matchMedia，互不影响。
        web.addJavascriptInterface(
            object {
                // 只读 Configuration，不碰 WebView，JavaBridge 线程直接调安全
                @JavascriptInterface
                fun isNight(): Boolean =
                    (resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK) ==
                        Configuration.UI_MODE_NIGHT_YES

                // web 侧真实主题（明暗 + 底色）：应用内主题可能和系统深浅色相反，
                // 状态栏/导航栏要与 web 应用主题一致，而不是只跟系统 uiMode 走。
                @JavascriptInterface
                fun setAppearance(dark: Boolean, backgroundHex: String) {
                    runOnUiThread {
                        val parsed = try {
                            Color.parseColor(backgroundHex)
                        } catch (_: Throwable) {
                            if (dark) Color.BLACK else Color.WHITE
                        }
                        webDark = dark
                        webBackground = parsed
                        applyAppearance(dark, parsed)
                    }
                }
            },
            "__lwNative",
        )

        web.settings.apply {
            javaScriptEnabled = true
            domStorageEnabled = true
            mediaPlaybackRequiresUserGesture = false
            // 壳只服务回环内容，禁文件访问收安全面
            allowFileAccess = false
            cacheMode = WebSettings.LOAD_DEFAULT
            // 明暗由应用自己按 web 主题（class + __lwNative 桥）切换，不交给 WebView
            // 算法取色：算法取色在「系统深色 + 应用浅色」时会把浅色页面强行压暗成
            // #121212，而原生状态栏已被推成白底，造成整页发黑/顶栏错色。
            // 跟随系统的真值走 __lwNative.isNight 桥，不依赖 prefers-color-scheme。
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                setAlgorithmicDarkeningAllowed(false)
            }
        }
        // 这里不能调 applyNightBackground()：它经 applySystemBarAppearance 触到
        // window.insetsController，而此刻 setContentView 还没执行、decor 未安装，
        // Android 11-16 的 PhoneWindow.getInsetsController() 对 null decor 无空保护，
        // 直接 NPE 启动必崩（工单 #24；22755b2 引入，eccc0ef 只加了后置重应用没删
        // 前置调用，故重装新包照崩）。初始外观由 theme 提供，setContentView 之后
        // 会完整重应用（见下方「装饰视图装好后再套一次」）。
        web.webChromeClient = object : WebChromeClient() {
            override fun onConsoleMessage(msg: ConsoleMessage): Boolean {
                Log.d(WEB_TAG, "${msg.message()} (-- ${msg.sourceId()}:${msg.lineNumber()})")
                return true
            }

            // #31：此前未实现 onShowFileChooser，web-ui <input type=file> 无接收方，
            // 相册/文件选择器完全拉不起（移动端发图全坏，Buliugu 2026-12-19 报）。
            // createIntent() 尊重 input 的 accept 类型；多选补 EXTRA_ALLOW_MULTIPLE；
            // 结果在 onActivityResult 里由 parseResult 解析（取消/失败 = null）。
            override fun onShowFileChooser(
                webView: WebView,
                callback: ValueCallback<Array<Uri>>,
                params: FileChooserParams,
            ): Boolean {
                fileChooserCallback?.onReceiveValue(null)
                fileChooserCallback = callback
                return try {
                    val intent = params.createIntent()
                    if (params.mode == FileChooserParams.MODE_OPEN_MULTIPLE) {
                        intent.putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true)
                    }
                    startActivityForResult(intent, fileChooserRequestCode)
                    true
                } catch (e: Exception) {
                    Log.w(TAG, "onShowFileChooser failed", e)
                    fileChooserCallback = null
                    callback.onReceiveValue(null)
                    false
                }
            }
        }
        // 站内导航留在 WebView 内（SPA 路由 + 回环 API）；外链（关于页的
        // GitHub/官网、消息里的引用链接等）交给系统浏览器——否则一点外链
        // 整个应用就被导航到外站，WebView 里没有地址栏可回。
        web.webViewClient = object : WebViewClient() {
            override fun shouldOverrideUrlLoading(
                view: WebView,
                request: WebResourceRequest,
            ): Boolean {
                val url = request.url
                val internal = url.host?.let { it in INTERNAL_HOSTS } == true
                if (internal) return false
                return try {
                    startActivity(Intent(Intent.ACTION_VIEW, url))
                    true
                } catch (e: Exception) {
                    // 没有能处理该 scheme 的应用：留在原地，别把 WebView 带走
                    Log.w(TAG, "no activity for $url", e)
                    true
                }
            }
        }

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
        // 键盘弹出时 bottom padding 直切会让整列内容硬跳一帧。
        // 用 ValueAnimator 在旧值->新值之间插值（220ms，与 IME 自身动画时长
        // 相当），内容平滑滑上/滑下。
        // 关键：只在「目标值变化」时启动动画——WebView 自身 relayout 会反复触发
        // insets 重派发（目标值不变），若每次都重启动画，位移会变成指数拖尾
        //（平板实测：220ms 的动画被拖成 ~1s 的爬行）。
        // 注意：top/left/right 必须每次 dispatch 立即生效——bottom 不变时
        // （如 HyperOS 4 手势条 bottom inset 恒 0）不能跳过 setPadding，
        // 否则状态栏 inset 收了不用，顶栏压到状态栏底下（15 Ultra 实测）。
        var padAnim: ValueAnimator? = null
        var lastTarget = -1
        var sideL = 0
        var sideT = 0
        var sideR = 0
        root.setOnApplyWindowInsetsListener { v, insets ->
            val bars = insets.getInsets(WindowInsets.Type.systemBars())
            val ime = insets.getInsets(WindowInsets.Type.ime())
            sideL = bars.left
            sideT = bars.top
            sideR = bars.right
            // 键盘弹起时容器底部让出 IME 高度（与手势条取大，避免叠加双重 padding；
            // 若个别 ROM 的 adjustResize 真缩了窗口，ime  inset 为 0，也不会双重缩）。
            // 不处理 IME 的话 WebView 不会缩，内部会对聚焦输入框做 scroll-into-view，
            // 把整列内容上顶、首页 logo 裁出屏幕外。
            val target = maxOf(bars.bottom, ime.bottom)
            if (target != lastTarget) {
                lastTarget = target
                padAnim?.cancel()
                val from = v.paddingBottom.toFloat()
                if (from == target.toFloat()) {
                    v.setPadding(sideL, sideT, sideR, target)
                } else {
                    padAnim = ValueAnimator.ofFloat(from, target.toFloat()).apply {
                        duration = 220
                        // 前快后慢（factor 2）：动画前段抢在 IME 自身弹出动画
                        // （MIUI ~150-200ms）之前走完大半，输入框不会中途被键盘盖住
                        interpolator = DecelerateInterpolator(2f)
                        addUpdateListener {
                            v.setPadding(sideL, sideT, sideR, Math.round(it.animatedValue as Float))
                        }
                        start()
                    }
                }
            } else if (padAnim?.isRunning != true &&
                (v.paddingBottom != target || v.paddingTop != sideT ||
                    v.paddingLeft != sideL || v.paddingRight != sideR)
            ) {
                // 目标未变且无动画在跑：把四边（尤其 A1 的 top）立即补齐
                v.setPadding(sideL, sideT, sideR, target)
            }
            // 消费 IME insets，别让 WebView 再做一次「OSK 视觉视口缩短」：
            // 否则 Chromium 自己的 scroll-into-view（视觉视口偏移可冲到上百 px）
            // 和我们这层 padding 动画抢同一段位移，键盘弹起时整页鬼畜抖动
            // （平板实测：visualViewport.height 逐帧 311↔324 抖、offsetTop 0→124→0）。
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                WindowInsets.Builder(insets)
                    .setInsets(WindowInsets.Type.ime(), android.graphics.Insets.NONE)
                    .build()
            } else {
                insets
            }
        }

        setContentView(root)
        // 装饰视图装好后再套一次：setContentView 之前 window.insetsController 可能为
        // null，Android 17 上会导致状态栏图标明暗设置直接丢失（顶部通知栏适配无效）。
        applyNightBackground()
        window.decorView.post { applyNightBackground() }

        // Android 16（API 36）起 ACCESS_LOCAL_NETWORK 是运行时权限：未授予时系统会
        // 对本应用发往局域网的包**静默丢包**（表现为 TCP 连接超时 os error 110，
        // 而不是拒连），同步电台（局域网内）会一直连不上。壳里 lw-server 只绑回环，
        // 但同步流量由 Rust 侧 reqwest 直发局域网，所以启动时主动申请。
        // 低版本系统没有这个权限，跳过（manifest 里的声明会被忽略，无副作用）。
        if (Build.VERSION.SDK_INT >= 36 &&
            checkSelfPermission("android.permission.ACCESS_LOCAL_NETWORK") !=
            android.content.pm.PackageManager.PERMISSION_GRANTED
        ) {
            requestPermissions(arrayOf("android.permission.ACCESS_LOCAL_NETWORK"), 1)
        }

        val port = LongwaveApp.PORT
        if (port <= 0) {
            // Application 起服失败会直接崩，走不到这；兜底防白屏
            Log.e(TAG, "no server port, finishing")
            finish()
            return
        }
        web.loadUrl("http://127.0.0.1:$port/")
    }

    /** #31：文件选择器结果回传（与 onShowFileChooser 配套；parseResult 统一处理取消/失败） */
    @Suppress("DEPRECATION")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        if (requestCode == fileChooserRequestCode) {
            val callback = fileChooserCallback
            fileChooserCallback = null
            // MIUI 魔改 Frameworks 的 FileChooserParams.parseResult 会对标准 clipData
            // 载体返回 null（AOSP 原版见 clipData 必返数组；MIUI 自坏自家 picker 的
            // 标准返回，工单 #31 断点）。不信它，按 AOSP 语义自提：clipData → data → extras。
            val uris = if (data != null && resultCode == Activity.RESULT_OK) {
                extractUrisFromIntent(data)
            } else {
                null
            }
            callback?.onReceiveValue(uris)
            return
        }
        super.onActivityResult(requestCode, resultCode, data)
    }

    // 深浅色切换时 uiMode 在 configChanges 里、Activity 不重建：原生侧背景
    // （WebView 画布 + 窗口底色，edge-to-edge 下状态栏/手势条区域露的就是它）
    // 手动跟着换，免得深色模式下顶一条浅色边。web 内容不会自己跟——部分内核的
    // prefers-color-scheme 不随 configuration 更新（见 __lwNative 桥注释），
    // 这里主动把新的深浅色推给 web。
    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        applyNightBackground()
        pushSystemTheme()
    }

    /** 把当前系统深浅色推给 web（__lwNative 桥的配套推送，系统深浅色变化时触发） */
    private fun pushSystemTheme() {
        val night = (resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK) ==
            Configuration.UI_MODE_NIGHT_YES
        web.evaluateJavascript(
            "window.__lwSystemThemeChange && window.__lwSystemThemeChange($night)",
        ) { }
    }

    private fun applyNightBackground() {
        val systemNight = (resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK) ==
            Configuration.UI_MODE_NIGHT_YES
        // web 推过主题后以 web 应用主题为准（应用内可手动切明暗，与系统相反）
        val dark = webDark ?: systemNight
        val color = webBackground ?: if (dark) Color.BLACK else Color.WHITE
        applyAppearance(dark, color)
    }

    private fun applyAppearance(dark: Boolean, color: Int) {
        web.setBackgroundColor(color)
        window.setBackgroundDrawable(ColorDrawable(color))
        applySystemBarAppearance(dark)
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        // 系统弹窗/通知栏下拉回来后，个别 ROM 会重置状态栏图标明暗；重新聚焦时重申一次
        if (hasFocus) applyNightBackground()
    }

    /**
     * 系统栏图标明暗必须显式设：平台主题默认不跟随深浅色，浅色主题下状态栏会
     * 白底白图标——时钟/电量/信号全看不见（顶部通知栏未适配）。edge-to-edge 下
     * 系统栏背景由窗口底色透出，这里只控制图标颜色。
     */
    private fun applySystemBarAppearance(dark: Boolean) {
        // 浅色底上不要系统自动加的对比度遮罩（Android 15+ edge-to-edge 默认开启，
        // 会在状态栏/导航栏区域压一层灰，与页面底色不一致）
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            @Suppress("DEPRECATION")
            window.isStatusBarContrastEnforced = false
            @Suppress("DEPRECATION")
            window.isNavigationBarContrastEnforced = false
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            val lightMask = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS or
                WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS
            val controller = window.insetsController ?: window.decorView.windowInsetsController
            controller?.setSystemBarsAppearance(
                if (dark) 0 else lightMask,
                lightMask,
            )
        } else {
            @Suppress("DEPRECATION")
            var flags = window.decorView.systemUiVisibility
            @Suppress("DEPRECATION")
            flags = if (dark) {
                flags and View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR.inv() and
                    View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR.inv()
            } else {
                flags or View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR or
                    View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR
            }
            @Suppress("DEPRECATION")
            window.decorView.systemUiVisibility = flags
        }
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
        fileChooserCallback?.onReceiveValue(null)
        fileChooserCallback = null
        web.destroy()
        super.onDestroy()
    }

    companion object {
        private const val TAG = "Longwave"
        private const val WEB_TAG = "LongwaveWeb"
        private const val BACK_WATCHDOG_MS = 300L

        /** WebView 自己的内容只来自本机回环 server */
        private val INTERNAL_HOSTS = setOf("127.0.0.1", "localhost", "::1", "[::1]")
    }
}
