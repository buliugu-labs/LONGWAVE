package me.rerere.rikkahub.desktop

import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import me.rerere.rikkahub.data.datastore.DesktopCloseBehavior
import me.rerere.rikkahub.data.paths.DesktopAppPaths
import me.rerere.rikkahub.data.paths.defaultAppRootDir
import me.rerere.rikkahub.data.sync.BackupManager
import me.rerere.rikkahub.utils.JsonInstant
import me.rerere.rikkahub.utils.Log
import java.awt.Color
import java.awt.Cursor
import java.awt.Desktop
import java.awt.Dimension
import java.awt.Font
import java.awt.Graphics
import java.awt.Graphics2D
import java.awt.GraphicsEnvironment
import java.awt.Image
import java.awt.MenuItem
import java.awt.Point
import java.awt.PopupMenu
import java.awt.Rectangle
import java.awt.RenderingHints
import java.awt.SystemTray
import java.awt.TrayIcon
import java.awt.Window
import java.awt.event.ActionEvent
import java.awt.event.KeyEvent
import java.awt.event.MouseAdapter
import java.awt.event.MouseEvent
import java.awt.event.MouseMotionAdapter
import java.awt.geom.RoundRectangle2D
import java.awt.image.BufferedImage
import java.io.File
import java.net.ServerSocket
import java.net.URI
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import javax.swing.AbstractAction
import javax.swing.JButton
import javax.swing.JDialog
import javax.swing.JLabel
import javax.swing.JOptionPane
import javax.swing.JPanel
import javax.swing.KeyStroke
import javax.swing.SwingUtilities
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
                if (showQuitChoiceDialog()) quitAction.run()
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

/**
 * 无边框自绘的「退出 / 留在后台」选择对话框（JOptionPane 的 Metal 风格太旧，这里手动画一套）。
 * 圆角白底面板 + 品牌色主按钮，支持按住拖动，Esc = 留在后台。
 * 模态阻塞调用线程直到用户做出选择；返回 true = 完全退出。任何异常回退到原生 JOptionPane。
 */
private fun showQuitChoiceDialog(): Boolean {
    if (GraphicsEnvironment.isHeadless()) return false
    val quit = AtomicBoolean(false)
    runCatching {
        SwingUtilities.invokeAndWait {
            val accent = Color(0x5B, 0x6C, 0xF5)
            val accentPressed = Color(0x4A, 0x59, 0xE0)
            val bg = Color(0xFA, 0xFA, 0xFC)
            val fg = Color(0x1F, 0x23, 0x2A)
            val secondaryBg = Color(0xEC, 0xEE, 0xF2)
            val secondaryPressed = Color(0xDD, 0xDF, 0xE6)

            val baseFont = Font("Microsoft YaHei UI", Font.PLAIN, 13).takeIf { it.canDisplay('退') } ?: Font(Font.SANS_SERIF, Font.PLAIN, 13)

            var dialogHolder: JDialog? = null
            val panel = object : JPanel() {
                init { layout = null }
                override fun paintComponent(g: Graphics) {
                    val g2 = g.create() as Graphics2D
                    g2.setRenderingHint(RenderingHints.KEY_ANTIALIASING, RenderingHints.VALUE_ANTIALIAS_ON)
                    g2.color = bg
                    g2.fillRoundRect(0, 0, width, height, 16, 16)
                    g2.color = Color(0xD5, 0xD8, 0xE0)
                    g2.drawRoundRect(0, 0, width - 1, height - 1, 16, 16)
                    g2.dispose()
                }
            }
            panel.isOpaque = false
            panel.preferredSize = Dimension(400, 172)
            // 无边框窗口没有标题栏，按住空白处可以拖动
            panel.addMouseMotionListener(object : MouseMotionAdapter() {
                override fun mouseDragged(e: MouseEvent) {
                    val d = dialogHolder ?: return
                    val current = panel.mousePosition ?: return
                    d.location = Point(d.x + current.x - e.x, d.y + current.y - e.y)
                }
            })

            fun label(text: String, bold: Boolean, size: Int, y: Int): JLabel =
                JLabel(text).apply {
                    font = baseFont.deriveFont(if (bold) Font.BOLD else Font.PLAIN, size.toFloat())
                    foreground = fg
                    bounds = Rectangle(26, y, 350, 26)
                }

            val title = label("退出 RikkaHub", bold = true, size = 16, y = 24)
            val body1 = label("RikkaHub 窗口已关闭。", bold = false, size = 13, y = 62)
            val body2 = label("要完全退出程序，还是留在后台（系统托盘）继续运行？", bold = false, size = 13, y = 88)
            panel.add(title)
            panel.add(body1)
            panel.add(body2)

            fun button(text: String, primary: Boolean, x: Int): JButton =
                object : JButton(text) {
                    override fun paintComponent(g: Graphics) {
                        val g2 = g.create() as Graphics2D
                        g2.setRenderingHint(RenderingHints.KEY_ANTIALIASING, RenderingHints.VALUE_ANTIALIAS_ON)
                        val pressed = model.isPressed
                        g2.color = if (primary) {
                            if (pressed) accentPressed else accent
                        } else {
                            if (pressed) secondaryPressed else secondaryBg
                        }
                        g2.fillRoundRect(0, 0, width - 1, height - 1, 9, 9)
                        g2.dispose()
                        super.paintComponent(g)
                    }
                }.apply {
                    isContentAreaFilled = false
                    isBorderPainted = false
                    isFocusPainted = false
                    isFocusable = false
                    foreground = if (primary) Color.WHITE else fg
                    font = baseFont.deriveFont(Font.BOLD, 13f)
                    cursor = Cursor.getPredefinedCursor(Cursor.HAND_CURSOR)
                    bounds = Rectangle(x, 122, 104, 34)
                }

            val trayButton = button("留在后台", primary = false, x = 400 - 26 - 104)
            val quitButton = button("完全退出", primary = true, x = 400 - 26 - 104 - 12 - 104)
            panel.add(trayButton)
            panel.add(quitButton)

            val dialog = JDialog().apply {
                dialogHolder = this
                isUndecorated = true
                background = bg
                add(panel)
                isModal = true
                defaultCloseOperation = JDialog.DISPOSE_ON_CLOSE
                setSize(panel.preferredSize)
                // 窗口本体裁成圆角形状：四角物理上不存在，任何合成器下都不会漏出黑角。
                // 平台不支持形状时 setShape 会抛异常，降级为方角即可
                runCatching {
                    shape = RoundRectangle2D.Double(0.0, 0.0, 400.0, 172.0, 16.0, 16.0)
                }.onFailure {
                    Log.w(TAG, "window shaping unsupported, dialog stays square", it)
                }
                setLocationRelativeTo(null)
                // Esc = 留在后台（不退出）
                rootPane.inputMap.put(KeyStroke.getKeyStroke(KeyEvent.VK_ESCAPE, 0), "rikkahub-cancel")
                rootPane.actionMap.put("rikkahub-cancel", object : AbstractAction() {
                    override fun actionPerformed(e: ActionEvent) {
                        dispose()
                    }
                })
            }
            quitButton.addActionListener {
                quit.set(true)
                dialog.dispose()
            }
            trayButton.addActionListener { dialog.dispose() }
            dialog.isVisible = true // 模态：阻塞到这里被 dispose 后返回
        }
    }.onFailure {
        Log.w(TAG, "custom quit dialog failed, falling back to JOptionPane", it)
        // EDT 上可能卡了个没关掉的模态框，先尽力关掉再弹原生对话框
        SwingUtilities.invokeLater { Window.getWindows().filterIsInstance<JDialog>().forEach { it.dispose() } }
        val choice = runCatching {
            JOptionPane.showOptionDialog(
                null,
                "RikkaHub 窗口已关闭。\n要完全退出程序，还是留在后台（系统托盘）继续运行？",
                "退出 RikkaHub",
                JOptionPane.YES_NO_OPTION,
                JOptionPane.QUESTION_MESSAGE,
                null,
                arrayOf("完全退出", "留在后台"),
                "留在后台",
            )
        }.getOrDefault(JOptionPane.NO_OPTION)
        quit.set(choice == JOptionPane.YES_OPTION)
    }
    return quit.get()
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
