package me.rerere.syncserver

import io.ktor.client.request.delete
import io.ktor.client.request.header
import io.ktor.client.request.put
import io.ktor.client.request.request
import io.ktor.client.request.setBody
import io.ktor.client.statement.bodyAsText
import io.ktor.http.HttpHeaders
import io.ktor.http.HttpMethod
import io.ktor.http.HttpStatusCode
import io.ktor.server.testing.ApplicationTestBuilder
import io.ktor.server.testing.testApplication
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File
import java.util.Base64

/**
 * 全链路协议测试（对齐 docs/LIVE_SYNC_PROTOCOL.md 的服务器侧要求）：
 * 鉴权 / 路径防护 / manifest 原子写（PUT tmp + MOVE）/ per-user 隔离 /
 * 条件写（If-Match）/ 条件读（If-None-Match → 304）/ PROPFIND 枚举 / 删除传播。
 */
class WebDavProtocolTest {
    @get:Rule
    val tmp = TemporaryFolder()

    private val authRikka = basic("rikka", "secret123")
    private val authOther = basic("other", "otherpass1")

    private fun basic(user: String, pass: String): String =
        "Basic " + Base64.getEncoder().encodeToString("$user:$pass".toByteArray())

    private fun config(folder: File): SyncServerConfig =
        SyncServerConfig(root = folder.absolutePath, usersFile = File(folder.parentFile, "users-${folder.name}.json").absolutePath)

    private fun withServer(
        cfg: SyncServerConfig,
        users: Map<String, String> = emptyMap(),
        admins: Set<String> = emptySet(),
        block: suspend ApplicationTestBuilder.() -> Unit,
    ) {
        testApplication {
            val store = UserStore(cfg.usersFile)
            users.forEach { (u, p) -> store.upsert(u, p, admin = u in admins) }
            application { syncServerModule(cfg, store, SyncAccessLog("")) }
            block() // Ktor 3 测试客户端首次请求自动启动服务
        }
    }

    @Test
    fun `open mode allows anonymous roundtrip`() {
        val cfg = config(tmp.newFolder("open"))
        withServer(cfg) {
            val mk = client.request("/dav/live") { method = HttpMethod("MKCOL") }
            assertEquals(HttpStatusCode.Created, mk.status)
            val put = client.put("/dav/live/manifest.json") { setBody("""{"version":1,"revision":1}""") }
            assertEquals(HttpStatusCode.Created, put.status)
            val get = client.put("/dav/live/manifest.json") { setBody("""{"version":1,"revision":2}""") }
            assertEquals(HttpStatusCode.NoContent, get.status) // 覆盖写 204
            val body = client.request("/dav/live/manifest.json") { }.bodyAsText()
            assertTrue(body.contains("revision\":2"))
        }
    }

    @Test
    fun `auth required and basic works`() {
        val cfg = config(tmp.newFolder("auth"))
        withServer(cfg, mapOf("rikka" to "secret123", "other" to "otherpass1"), admins = setOf("rikka")) {
            val anon = client.request("/dav/live/manifest.json") { }
            assertEquals(HttpStatusCode.Unauthorized, anon.status)
            assertTrue(anon.headers[HttpHeaders.WWWAuthenticate]?.contains("Basic") == true)

            val bad = client.request("/dav/live/manifest.json") { header(HttpHeaders.Authorization, basic("rikka", "wrong")) }
            assertEquals(HttpStatusCode.Unauthorized, bad.status)

            val ok = client.request("/dav/anything") { header(HttpHeaders.Authorization, authRikka) }
            // 不存在也不 401/403：200 不需要，只要不是 401
            assertEquals(HttpStatusCode.NotFound, ok.status)
        }
    }

    @Test
    fun `path traversal rejected`() {
        val cfg = config(tmp.newFolder("traverse"))
        // 在 root 外放一个哨兵文件；三种穿越写法都不得让它可读
        val secret = File(tmp.root, "secret.txt").apply { writeText("top secret") }
        val variants = listOf(
            "/dav/%2e%2e/secret.txt",        // 编码的点段（若被 URL 规范化掉，则落到 root 内不存在的名字 → 404）
            "/dav/live%2F..%2F..%2Fsecret.txt", // 编码斜杠 + 点段
            "/dav/live/../../secret.txt",    // 明文点段（可能被客户端/路由规范化）
        )
        withServer(cfg, mapOf("rikka" to "secret123"), admins = setOf("rikka")) {
            for (v in variants) {
                val res = client.request(v) { header(HttpHeaders.Authorization, authRikka) }
                assertTrue(
                    "variant $v got ${res.status}",
                    res.status == HttpStatusCode.Forbidden || res.status == HttpStatusCode.NotFound || res.status == HttpStatusCode.BadRequest
                )
                assertTrue("sentinel leaked via $v", !res.bodyAsText().contains("top secret"))
            }
        }
        assertTrue(secret.exists())
    }

    @Test
    fun `manifest atomic write - put tmp then move`() {
        val cfg = config(tmp.newFolder("move"))
        withServer(cfg, mapOf("rikka" to "secret123"), admins = setOf("rikka")) {
            // 模拟客户端 manifest 原子写：PUT tmp -> MOVE 覆盖正式名（RikkaHub 发绝对 URL Destination）
            client.put("/dav/live/manifest.json.tmp-rikka-1") { header(HttpHeaders.Authorization, authRikka); setBody("rev-1") }
            val move1 = client.request("/dav/live/manifest.json.tmp-rikka-1") {
                method = HttpMethod("MOVE")
                header(HttpHeaders.Authorization, authRikka)
                header(HttpHeaders.Destination, "http://localhost/dav/live/manifest.json")
            }
            assertEquals(HttpStatusCode.Created, move1.status)
            val body1 = client.request("/dav/live/manifest.json") { header(HttpHeaders.Authorization, authRikka) }.bodyAsText()
            assertEquals("rev-1", body1)
            // tmp 已被搬走
            assertEquals(
                HttpStatusCode.NotFound,
                client.request("/dav/live/manifest.json.tmp-rikka-1") { header(HttpHeaders.Authorization, authRikka) }.status
            )

            // 第二次覆盖（manifest 原子写依赖覆盖语义）
            client.put("/dav/live/manifest.json.tmp-rikka-2") { header(HttpHeaders.Authorization, authRikka); setBody("rev-2") }
            val move2 = client.request("/dav/live/manifest.json.tmp-rikka-2") {
                method = HttpMethod("MOVE")
                header(HttpHeaders.Authorization, authRikka)
                header(HttpHeaders.Destination, "http://localhost/dav/live/manifest.json")
            }
            assertEquals(HttpStatusCode.Created, move2.status)
            assertEquals("rev-2", client.request("/dav/live/manifest.json") { header(HttpHeaders.Authorization, authRikka) }.bodyAsText())
        }
    }

    @Test
    fun `per-user isolation`() {
        val root = tmp.newFolder("isolate")
        val cfg = config(root)
        withServer(cfg, mapOf("rikka" to "secret123", "other" to "otherpass1"), admins = setOf("rikka")) {
            client.put("/dav/live/settings.json") { header(HttpHeaders.Authorization, authRikka); setBody("rikka-data") }
            client.put("/dav/live/settings.json") { header(HttpHeaders.Authorization, authOther); setBody("other-data") }

            assertEquals(
                "rikka-data",
                client.request("/dav/live/settings.json") { header(HttpHeaders.Authorization, authRikka) }.bodyAsText()
            )
            assertEquals(
                "other-data",
                client.request("/dav/live/settings.json") { header(HttpHeaders.Authorization, authOther) }.bodyAsText()
            )
            // 磁盘布局：各自目录，互不可见
            assertEquals("rikka-data", File(root, "rikka/live/settings.json").readText())
            assertEquals("other-data", File(root, "other/live/settings.json").readText())
        }
    }

    @Test
    fun `conditional get and put`() {
        val cfg = config(tmp.newFolder("cond"))
        withServer(cfg, mapOf("rikka" to "secret123"), admins = setOf("rikka")) {
            client.put("/dav/live/conversations/a.json") { header(HttpHeaders.Authorization, authRikka); setBody("v1") }

            val etag = client.request("/dav/live/conversations/a.json") { header(HttpHeaders.Authorization, authRikka) }.headers[HttpHeaders.ETag]
            assertNotNull(etag)
            assertTrue(etag!!.startsWith("\""))

            // If-None-Match 命中 → 304
            val notMod = client.request("/dav/live/conversations/a.json") {
                header(HttpHeaders.Authorization, authRikka); header(HttpHeaders.IfNoneMatch, etag)
            }
            assertEquals(HttpStatusCode.NotModified, notMod.status)

            // If-Match 过期 → 412（服务器侧 manifest 双保险）
            val conflict = client.put("/dav/live/conversations/a.json") {
                header(HttpHeaders.Authorization, authRikka); header(HttpHeaders.IfMatch, "\"deadbeef-0\""); setBody("v2")
            }
            assertEquals(HttpStatusCode.PreconditionFailed, conflict.status)

            // If-Match 当前值 → 成功
            val ok = client.put("/dav/live/conversations/a.json") {
                header(HttpHeaders.Authorization, authRikka); header(HttpHeaders.IfMatch, etag); setBody("v2")
            }
            assertEquals(HttpStatusCode.NoContent, ok.status)
        }
    }

    @Test
    fun `propfind depth1 and delete`() {
        val cfg = config(tmp.newFolder("prop"))
        withServer(cfg, mapOf("rikka" to "secret123"), admins = setOf("rikka")) {
            client.put("/dav/live/conversations/a.json") { header(HttpHeaders.Authorization, authRikka); setBody("aa") }
            client.put("/dav/live/conversations/b.json") { header(HttpHeaders.Authorization, authRikka); setBody("bbbb") }
            val pf = client.request("/dav/live/conversations") {
                method = HttpMethod("PROPFIND")
                header(HttpHeaders.Authorization, authRikka)
                header("Depth", "1")
            }
            assertEquals(HttpStatusCode.MultiStatus, pf.status)
            val xml = pf.bodyAsText()
            assertTrue(xml.contains("a.json") && xml.contains("b.json"))
            assertTrue(xml.contains("getcontentlength") && xml.contains("getetag"))

            val del = client.delete("/dav/live/conversations/b.json") { header(HttpHeaders.Authorization, authRikka) }
            assertEquals(HttpStatusCode.NoContent, del.status)
            // 幂等靠客户端侧吞 404，服务器如实回 404
            assertEquals(
                HttpStatusCode.NotFound,
                client.delete("/dav/live/conversations/b.json") { header(HttpHeaders.Authorization, authRikka) }.status
            )
        }
    }

    @Test
    fun `put auto-mkdirs deep path`() {
        // RikkaHub 引擎敢直接 PUT 深层路径，依赖这条容错
        val cfg = config(tmp.newFolder("deep"))
        withServer(cfg, mapOf("rikka" to "secret123"), admins = setOf("rikka")) {
            val res = client.put("/dav/live/files/upload/deep/a/b/c.png") {
                header(HttpHeaders.Authorization, authRikka)
                setBody(byteArrayOf(1, 2, 3))
            }
            assertEquals(HttpStatusCode.Created, res.status)
            assertEquals(
                HttpStatusCode.OK,
                client.request("/dav/live/files/upload/deep/a/b/c.png") { header(HttpHeaders.Authorization, authRikka) }.status
            )
        }
    }

    @Test
    fun `range single and clamped`() {
        val cfg = config(tmp.newFolder("range"))
        withServer(cfg, mapOf("rikka" to "secret123"), admins = setOf("rikka")) {
            client.put("/dav/live/f.json") { header(HttpHeaders.Authorization, authRikka); setBody("0123456789") }
            val res = client.request("/dav/live/f.json") {
                header(HttpHeaders.Authorization, authRikka)
                header(HttpHeaders.Range, "bytes=2-5")
            }
            assertEquals(HttpStatusCode.PartialContent, res.status)
            assertEquals("2-5/10", res.headers[HttpHeaders.ContentRange]?.removePrefix("bytes "))
            assertEquals("2345", res.bodyAsText())

            // RFC 7233：终点越界钳制，起点越界才 416
            val clamped = client.request("/dav/live/f.json") {
                header(HttpHeaders.Authorization, authRikka)
                header(HttpHeaders.Range, "bytes=5-99")
            }
            assertEquals(HttpStatusCode.PartialContent, clamped.status)
            assertEquals("5-9/10", clamped.headers[HttpHeaders.ContentRange]?.removePrefix("bytes "))
            val unsat = client.request("/dav/live/f.json") {
                header(HttpHeaders.Authorization, authRikka)
                header(HttpHeaders.Range, "bytes=99-")
            }
            assertEquals(HttpStatusCode.RequestedRangeNotSatisfiable, unsat.status)
        }
    }

    @Test
    fun `options is anonymous and advertises dav`() {
        val cfg = config(tmp.newFolder("options"))
        withServer(cfg, mapOf("rikka" to "secret123"), admins = setOf("rikka")) {
            val res = client.request("/dav/live") { method = HttpMethod.Options }
            assertEquals(HttpStatusCode.OK, res.status)
            assertEquals("1", res.headers["DAV"])
            assertTrue(res.headers[HttpHeaders.Allow]?.contains("PROPFIND") == true)
        }
    }

    @Test
    fun `head returns headers without body`() {        val cfg = config(tmp.newFolder("head"))
        withServer(cfg, mapOf("rikka" to "secret123"), admins = setOf("rikka")) {
            client.put("/dav/live/settings.json") { header(HttpHeaders.Authorization, authRikka); setBody("0123456789") }
            val res = client.request("/dav/live/settings.json") {
                method = HttpMethod.Head
                header(HttpHeaders.Authorization, authRikka)
            }
            assertEquals(HttpStatusCode.OK, res.status)
            assertTrue(res.headers[HttpHeaders.ETag] != null)
        }
    }
}
