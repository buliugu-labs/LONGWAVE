package me.rerere.rikkahub.desktop

import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import me.rerere.rikkahub.data.datastore.DesktopCloseBehavior
import me.rerere.rikkahub.data.paths.DesktopAppPaths
import me.rerere.rikkahub.data.paths.defaultAppRootDir
import me.rerere.rikkahub.data.sync.BackupManager
import me.rerere.rikkahub.utils.JsonInstant
import me.rerere.rikkahub.utils.Log
import java.awt.Desktop
import java.awt.Graphics2D
import java.awt.Image
import java.awt.MenuItem
import java.awt.PopupMenu
import java.awt.RenderingHints
import java.awt.SystemTray
import java.awt.TrayIcon
import java.awt.event.MouseAdapter
import java.awt.event.MouseEvent
import java.awt.image.BufferedImage
import java.io.File
import java.net.ServerSocket
import java.net.URI
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import javax.swing.JOptionPane
import kotlin.system.exitProcess

private const val TAG = "DesktopMain"

// Windows 自带 Edge 的标准安装位置（app 模式相当于 WebView2 的独立窗口）
private val EDGE_CANDIDATES = listOf(
    "C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe",
    "C:\\Program Files\\Microsoft\\Edge\\Application\\msedge.exe",
    "C:\\Program Files (x86)\\Microsoft\\Edge Core\\msedge.exe",
)

/**
 * 桌面壳入口：起本地 Ktor WebApi（默认只绑 127.0.0.1），
 * 用 Edge app 模式开独立窗口指向 web-ui，托盘常驻。
 *
 * 用法：`gradlew :desktop:run` 或 jpackage 产物。
 * 参数：--data-dir=<目录> --port=<端口> --plain-browser（默认浏览器代替 Edge app 窗口）
 */
fun main(args: Array<String>) {
    val options = parseArgs(args)
    val rootDir = options.dataDir ?: defaultAppRootDir()
    Log.i(TAG, "data dir: ${rootDir.absolutePath}")

    val paths = DesktopAppPaths(rootDir)
    // 上次导入的备份先安装（此时还没有任何 Room/SettingsStore 消费者启动）
    val restored = runBlocking { BackupManager.applyPendingRestore(paths, JsonInstant) }
    if (restored) Log.i(TAG, "applied pending backup restore")

    val app = DesktopApp(paths)
    runBlocking { app.settingsStore.awaitLoaded() }
    if (restored) {
        // 恢复的库可能是安卓备份（simple 分词器已被修复删除），索引要整份重灌
        app.scope.launch {
            runCatching { app.conversationRepo.rebuildAllIndexes() }
                .onFailure { Log.e(TAG, "rebuild FTS indexes after restore failed", it) }
        }
    }

    val port = options.port ?: findFreePort(8080, 50)
    app.webServerManager.start(port = port, localhostOnly = true)
    val state = awaitServerState(app)
    if (state?.isRunning != true) {
        Log.e(TAG, "Web server failed to start: ${state?.error}")
        app.shutdown()
        exitProcess(1)
    }

    val url = "http://127.0.0.1:$port/"
    Log.i(TAG, "RikkaHub web-ui: $url")

    val latch = CountDownLatch(1)
    val quitAction = Runnable {
        Log.i(TAG, "quitting...")
        runCatching { app.webServerManager.stop() }
        runCatching { app.shutdown() }
        latch.countDown()
    }
    Runtime.getRuntime().addShutdownHook(Thread(quitAction, "rikkahub-quit"))

    val profileDir = File(rootDir, "edge-profile")
    val onWindowClosed = Runnable {
        when (app.settingsStore.settingsFlow.value.desktopCloseBehavior) {
            DesktopCloseBehavior.QUIT -> quitAction.run()
            DesktopCloseBehavior.TRAY -> Log.i(TAG, "window closed, staying in tray")
            DesktopCloseBehavior.ASK -> {
                // 从工作线程弹出安全：JOptionPane 内部会调度到 EDT 并阻塞本线程直到用户选择
                val choice = JOptionPane.showOptionDialog(
                    null,
                    "RikkaHub 窗口已关闭。\n要完全退出程序，还是留在后台（系统托盘）继续运行？",
                    "退出 RikkaHub",
                    JOptionPane.YES_NO_OPTION,
                    JOptionPane.QUESTION_MESSAGE,
                    null,
                    arrayOf("完全退出", "留在后台"),
                    "留在后台",
                )
                if (choice == JOptionPane.YES_OPTION) quitAction.run()
                else Log.i(TAG, "window closed, staying in tray (user choice)")
            }
        }
    }
    val openWindow = Runnable {
        if (options.plainBrowser) {
            browse(url)
            return@Runnable
        }
        val process = openEdgeWindow(url, profileDir)
        if (process != null) {
            watchWindowClose(process, profileDir, onWindowClosed)
        } else {
            // Edge 不可用，退回默认浏览器：没有可监听的独立窗口，只能靠托盘退出
            browse(url)
        }
    }
    val trayIcon = installTray(openWindow, quitAction)

    openWindow.run()

    latch.await()
    runCatching { trayIcon?.let { SystemTray.getSystemTray().remove(it) } }
    exitProcess(0)
}

private data class Options(
    val dataDir: File?,
    val port: Int?,
    val plainBrowser: Boolean,
)

private fun parseArgs(args: Array<String>): Options {
    var dataDir: File? = null
    var port: Int? = null
    var plainBrowser = false
    for (arg in args) {
        when {
            arg.startsWith("--data-dir=") -> dataDir = File(arg.substringAfter('=')).getAbsoluteFile()
            arg.startsWith("--port=") -> port = arg.substringAfter('=').toIntOrNull()
            arg == "--plain-browser" -> plainBrowser = true
            else -> Log.w(TAG, "ignored argument: $arg")
        }
    }
    return Options(dataDir, port, plainBrowser)
}

private fun findFreePort(preferred: Int, attempts: Int): Int {
    for (offset in 0 until attempts) {
        val candidate = preferred + offset
        try {
            ServerSocket(candidate).use { return candidate }
        } catch (_: Exception) {
            // 端口被占，继续下一个
        }
    }
    // 兜底让系统挑
    return ServerSocket(0).use { it.localPort }
}

private fun awaitServerState(app: DesktopApp): me.rerere.rikkahub.web.WebServerState? {
    // WebServerManager.start 是异步的，轮询到 running/error 为止
    repeat(100) {
        val state = app.webServerManager.state.value
        if (state.isRunning || state.error != null) return state
        Thread.sleep(100)
    }
    return app.webServerManager.state.value
}

/** 打开（或复用）Edge app 模式窗口；返回我们启动的进程句柄，Edge 不可用时返回 null */
private fun openEdgeWindow(url: String, profileDir: File): Process? {
    val edge = EDGE_CANDIDATES.firstOrNull { File(it).exists() }
    if (edge == null) {
        Log.w(TAG, "msedge.exe not found, falling back to default browser")
        return null
    }
    profileDir.mkdirs()
    // --app 模式：无地址栏的独立窗口；同一 user-data-dir 复用已有窗口（天然单实例）
    return runCatching {
        ProcessBuilder(
            edge,
            "--app=$url",
            "--user-data-dir=${profileDir.absolutePath}",
            "--window-size=1280,860",
            "--no-first-run",
            "--no-default-browser-check",
        ).start()
    }.onFailure {
        Log.w(TAG, "failed to launch edge app window", it)
    }.getOrNull()
}

/**
 * 后台监听窗口关闭：父 edge 进程退出后，再等所有命令行带同一 profile 目录的 edge 进程
 * （崩溃重启/子进程残留）全部消失，才认定用户真的关掉了窗口，然后回调 [onClosed]。
 * 守护线程，进程退出时自然终止。
 */
private fun watchWindowClose(process: Process, profileDir: File, onClosed: Runnable) {
    Thread({
        runCatching { process.waitFor() }
        while (edgeWindowAlive(profileDir)) {
            Thread.sleep(1000)
        }
        Log.i(TAG, "edge app window closed")
        runCatching { onClosed.run() }
            .onFailure { Log.e(TAG, "close action failed", it) }
    }, "rikkahub-window-watch").apply { isDaemon = true }.start()
}

private fun edgeWindowAlive(profileDir: File): Boolean {
    val needle = profileDir.absolutePath.lowercase()
    return ProcessHandle.allProcesses().anyMatch { handle ->
        handle.info().commandLine().orElse("").lowercase().contains(needle)
    }
}

private fun browse(url: String) {
    runCatching { Desktop.getDesktop().browse(URI(url)) }
        .onFailure { Log.e(TAG, "failed to open browser for $url: $it") }
}

private fun installTray(openWindow: Runnable, quitAction: Runnable): TrayIcon? {
    if (!SystemTray.isSupported()) {
        Log.w(TAG, "system tray not supported")
        return null
    }
    return runCatching {
        val tray = SystemTray.getSystemTray()
        val menu = PopupMenu().apply {
            add(MenuItem("打开 RikkaHub").apply {
                addActionListener { openWindow.run() }
            })
            addSeparator()
            add(MenuItem("退出").apply { addActionListener { quitAction.run() } })
        }
        val icon = TrayIcon(createTrayImage(), "RikkaHub", menu).apply {
            isImageAutoSize = true
            // 双击回到窗口
            addMouseListener(object : MouseAdapter() {
                override fun mouseClicked(e: MouseEvent) {
                    if (e.clickCount == 2) openWindow.run()
                }
            })
        }
        tray.add(icon)
        icon
    }.onFailure {
        Log.w(TAG, "failed to install tray icon", it)
    }.getOrNull()
}

private fun createTrayImage(): Image {
    // 没有现成 .ico 资源，先画一个 R 字圆角图标
    val size = 32
    val image = BufferedImage(size, size, BufferedImage.TYPE_INT_ARGB)
    val g = image.createGraphics()
    g.setRenderingHint(RenderingHints.KEY_ANTIALIASING, RenderingHints.VALUE_ANTIALIAS_ON)
    g.color = java.awt.Color(0x5B, 0x6C, 0xF5)
    g.fillRoundRect(0, 0, size, size, size / 3, size / 3)
    g.color = java.awt.Color.WHITE
    g.font = java.awt.Font("SansSerif", java.awt.Font.BOLD, size * 3 / 4)
    val metrics = g.fontMetrics
    g.drawString(
        "R",
        (size - metrics.stringWidth("R")) / 2,
        (size - metrics.height) / 2 + metrics.ascent,
    )
    g.dispose()
    return image
}
