package me.rerere.rikkahub.desktop

import kotlinx.coroutines.runBlocking
import me.rerere.rikkahub.data.paths.DesktopAppPaths
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.net.ServerSocket
import java.net.URI
import java.net.http.HttpClient
import java.net.http.HttpRequest
import java.net.http.HttpResponse

/**
 * 桌面壳接线冒烟：DesktopApp 全量组装 + WebServerManager 起服 + HTTP 探活 + 干净退出。
 * 不碰浏览器/托盘（headless 环境跑不了）。
 */
class DesktopWiringTest {
    @Test
    fun fullWiringStartsServerAndServesApi() {
        val root = java.io.File("build/tmp/desktop-wiring-test").getAbsoluteFile()
            .apply { deleteRecursively(); mkdirs() }
        val paths = DesktopAppPaths(root)
        val app = DesktopApp(paths)
        runBlocking { app.settingsStore.awaitLoaded() }

        val port = ServerSocket(0).use { it.localPort }
        app.webServerManager.start(port = port, localhostOnly = true)

        try {
            // 轮询等服务器起来（start 是异步的）
            val deadline = System.currentTimeMillis() + 15_000
            while (!app.webServerManager.state.value.isRunning) {
                val error = app.webServerManager.state.value.error
                assertTrue("server did not start: $error", System.currentTimeMillis() < deadline)
                Thread.sleep(100)
            }

            val client = HttpClient.newHttpClient()

            val aiIcon = client.send(
                HttpRequest.newBuilder(URI("http://127.0.0.1:$port/api/ai-icon?name=OpenAI")).GET().build(),
                HttpResponse.BodyHandlers.ofString(),
            )
            assertEquals(200, aiIcon.statusCode())
            assertTrue(aiIcon.body().startsWith("<svg"))

            // 默认关 JWT 时会话列表直接可访问（当前助手的，空库返回 []）
            val conversations = client.send(
                HttpRequest.newBuilder(URI("http://127.0.0.1:$port/api/conversations")).GET().build(),
                HttpResponse.BodyHandlers.ofString(),
            )
            assertEquals(200, conversations.statusCode())
            assertEquals("[]", conversations.body())
        } finally {
            app.webServerManager.stop()
            Thread.sleep(500)
            app.shutdown()
        }
    }
}
