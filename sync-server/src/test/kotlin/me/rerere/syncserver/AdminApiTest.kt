package me.rerere.syncserver

import io.ktor.client.request.delete
import io.ktor.client.request.header
import io.ktor.client.request.post
import io.ktor.client.request.put
import io.ktor.client.request.request
import io.ktor.client.request.setBody
import io.ktor.client.statement.bodyAsText
import io.ktor.http.ContentType
import io.ktor.http.HttpHeaders
import io.ktor.http.HttpStatusCode
import io.ktor.http.contentType
import io.ktor.server.testing.ApplicationTestBuilder
import io.ktor.server.testing.testApplication
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.int
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File
import java.util.Base64

class AdminApiTest {
    @get:Rule
    val tmp = TemporaryFolder()

    private val json = Json { ignoreUnknownKeys = true }

    private fun basic(user: String, pass: String): String =
        "Basic " + Base64.getEncoder().encodeToString("$user:$pass".toByteArray())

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

    private fun config(folder: File): SyncServerConfig =
        SyncServerConfig(root = folder.absolutePath, usersFile = File(folder.parentFile, "users-${folder.name}.json").absolutePath)

    private val adminAuth = basic("admin", "adminpass1")
    private val userAuth = basic("plain", "userpass12")

    @Test
    fun `status and webui served`() {
        val cfg = config(tmp.newFolder("admin-status"))
        withServer(cfg, mapOf("admin" to "adminpass1", "plain" to "userpass12"), admins = setOf("admin")) {
            // WebUI 静态页无需鉴权（敏感数据都在 API 侧）
            val ui = client.request("/admin/") { }
            assertEquals(HttpStatusCode.OK, ui.status)
            assertTrue(ui.bodyAsText().contains("RikkaSync"))

            val status = client.request("/admin/api/status") { header(HttpHeaders.Authorization, adminAuth) }
            assertEquals(HttpStatusCode.OK, status.status)
            val obj = json.parseToJsonElement(status.bodyAsText()).jsonObject
            assertEquals(false, obj["openAccess"]?.jsonPrimitive?.booleanOrNullSafe())

            // 健康检查免鉴权（反代探活用）
            assertEquals(HttpStatusCode.OK, client.request("/healthz") { }.status)
        }
    }

    private fun kotlinx.serialization.json.JsonPrimitive.booleanOrNullSafe(): Boolean? =
        content.toBooleanStrictOrNull()

    @Test
    fun `admin api requires admin`() {
        val cfg = config(tmp.newFolder("admin-auth"))
        withServer(cfg, mapOf("admin" to "adminpass1", "plain" to "userpass12"), admins = setOf("admin")) {
            val anon = client.request("/admin/api/users") { }
            assertEquals(HttpStatusCode.Unauthorized, anon.status)
            val nonAdmin = client.request("/admin/api/users") { header(HttpHeaders.Authorization, userAuth) }
            assertEquals(HttpStatusCode.Unauthorized, nonAdmin.status)
        }
    }

    @Test
    fun `user crud lifecycle`() {
        val cfg = config(tmp.newFolder("admin-crud"))
        withServer(cfg, mapOf("admin" to "adminpass1"), admins = setOf("admin")) {
            // 建号
            val create = client.post("/admin/api/users") {
                header(HttpHeaders.Authorization, adminAuth)
                contentType(ContentType.Application.Json)
                setBody("""{"name":"newuser","password":"6+chars!","admin":false}""")
            }
            assertEquals(HttpStatusCode.Created, create.status)

            // 列表含新用户
            val list = client.request("/admin/api/users") { header(HttpHeaders.Authorization, adminAuth) }.bodyAsText()
            assertTrue(json.parseToJsonElement(list).jsonArray.any { it.jsonObject["name"]?.jsonPrimitive?.content == "newuser" })

            // 新用户可登录 WebDAV（per-user 目录出现）
            val put = client.put("/dav/live/settings.json") {
                header(HttpHeaders.Authorization, basic("newuser", "6+chars!"))
                setBody("x")
            }
            assertEquals(HttpStatusCode.Created, put.status)
            assertTrue(File(cfg.root, "newuser/live/settings.json").isFile)

            // 重置密码生效、旧密码失效
            val reset = client.put("/admin/api/users/newuser/password") {
                header(HttpHeaders.Authorization, adminAuth)
                contentType(ContentType.Application.Json)
                setBody("""{"password":"fresh-pass-9"}""")
            }
            assertEquals(HttpStatusCode.OK, reset.status)
            assertEquals(
                HttpStatusCode.Unauthorized,
                client.request("/dav/x") { header(HttpHeaders.Authorization, basic("newuser", "6+chars!")) }.status
            )
            assertEquals(
                HttpStatusCode.NotFound,
                client.request("/dav/x") { header(HttpHeaders.Authorization, basic("newuser", "fresh-pass-9")) }.status
            )

            // 删号
            val del = client.delete("/admin/api/users/newuser") { header(HttpHeaders.Authorization, adminAuth) }
            assertEquals(HttpStatusCode.OK, del.status)
            assertEquals(
                HttpStatusCode.Unauthorized,
                client.request("/dav/x") { header(HttpHeaders.Authorization, basic("newuser", "fresh-pass-9")) }.status
            )
            // 不能删自己
            val self = client.delete("/admin/api/users/admin") { header(HttpHeaders.Authorization, adminAuth) }
            assertEquals(HttpStatusCode.BadRequest, self.status)
        }
    }

    @Test
    fun `weak password rejected`() {
        val cfg = config(tmp.newFolder("admin-pw"))
        withServer(cfg, mapOf("admin" to "adminpass1"), admins = setOf("admin")) {
            val res = client.post("/admin/api/users") {
                header(HttpHeaders.Authorization, adminAuth)
                contentType(ContentType.Application.Json)
                setBody("""{"name":"victim","password":"123"}""")
            }
            assertEquals(HttpStatusCode.BadRequest, res.status)
        }
    }

    @Test
    fun `config get and put persists to file`() {
        val dir = tmp.newFolder("admin-config")
        val cfg = config(dir)
        val cfgFile = File(dir, "sync-server.json")
        cfgFile.writeText("""{"host":"127.0.0.1","port":19080,"adminUser":"keepme","unknown":"preserve"}""")
        testApplication {
            val store = UserStore(cfg.usersFile)
            store.upsert("admin", "adminpass1", admin = true)
            application { syncServerModule(cfg, store, SyncAccessLog(""), cfgFile) }
                val got = client.request("/admin/api/config") { header(HttpHeaders.Authorization, adminAuth) }.bodyAsText()
                val obj = json.parseToJsonElement(got).jsonObject
                assertEquals("/dav", obj["mount"]?.jsonPrimitive?.content)
                // 敏感引导字段不暴露给配置端点
                assertTrue(!got.contains("adminUser") && !got.contains("adminPassword"))

                val put = client.put("/admin/api/config") {
                    header(HttpHeaders.Authorization, adminAuth)
                    contentType(ContentType.Application.Json)
                    setBody("""{"host":"0.0.0.0","port":19181,"mount":"/webdav"}""")
                }
                assertEquals(HttpStatusCode.OK, put.status)
                val saved = cfgFile.readText()
                assertTrue(saved.contains("\"host\": \"0.0.0.0\"") || saved.contains("\"host\":\"0.0.0.0\""))
                // 合并写回：API 不管理的字段必须原样保留
                assertTrue(saved.contains("adminUser") && saved.contains("preserve"))

                // 校验
                val badPort = client.put("/admin/api/config") {
                    header(HttpHeaders.Authorization, adminAuth)
                    contentType(ContentType.Application.Json)
                    setBody("""{"port":99999}""")
                }
                assertEquals(HttpStatusCode.BadRequest, badPort.status)
                val dupMount = client.put("/admin/api/config") {
                    header(HttpHeaders.Authorization, adminAuth)
                    contentType(ContentType.Application.Json)
                    setBody("""{"mount":"/webdav","adminMount":"/webdav"}""")
                }
                assertEquals(HttpStatusCode.BadRequest, dupMount.status)
                val noAuth = client.put("/admin/api/config") {
                    contentType(ContentType.Application.Json)
                    setBody("""{"port":2}""")
                }
                assertEquals(HttpStatusCode.Unauthorized, noAuth.status)
                // 校验失败的请求不得污染配置文件
                assertTrue(cfgFile.readText().contains("preserve"))
        }
    }

    @Test
    fun `status exposes lan urls`() {
        val cfg = config(tmp.newFolder("admin-lan"))
        withServer(cfg, mapOf("admin" to "adminpass1"), admins = setOf("admin")) {
            val obj = json.parseToJsonElement(
                client.request("/admin/api/status") { header(HttpHeaders.Authorization, adminAuth) }.bodyAsText()
            ).jsonObject
            val lans = obj["lanUrls"]!!.jsonArray
            assertTrue(lans.isNotEmpty())
            assertTrue(lans.all { it.jsonPrimitive.content.startsWith("http://") && it.jsonPrimitive.content.endsWith("/dav") })
        }
    }

    @Test
    fun `clientUrls covers dual stack and single addresses`() {
        val base = SyncServerConfig()
        // '::' 双栈：v4 裸写、v6 按 URL 规范包方括号、绝不出现需要区域 ID 的 link-local
        val dual = clientUrls(base.copy(host = "::", port = 19099, mount = "/dav"))
        assertTrue(dual.isNotEmpty())
        assertTrue(dual.all {
            it.startsWith("http://") && it.endsWith(":19099/dav") && !it.contains("[fe80")
        })
        assertTrue(dual.filter { it.contains('[') }.all { Regex("^http://\\[[0-9a-fA-F:]+]:19099/dav$").matches(it) })
        // 单地址：v6 字面量自动包方括号
        assertEquals(
            listOf("http://[fd00::1]:19099/webdav"),
            clientUrls(base.copy(host = "fd00::1", port = 19099, mount = "/webdav")),
        )
        // 单地址：v4 原样
        assertEquals(
            listOf("http://10.0.0.5:80/dav"),
            clientUrls(base.copy(host = "10.0.0.5", port = 80, mount = "/dav")),
        )
    }

    @Test
    fun `config PUT root hot-switches and migrates data`() {
        val dir = tmp.newFolder("admin-root")
        val rootA = File(dir, "data-a")
        val rootB = File(dir, "data-b")
        val cfg = SyncServerConfig(root = rootA.absolutePath, usersFile = File(dir, "users.json").absolutePath)
        val cfgFile = File(dir, "sync-server.json")
        testApplication {
            val store = UserStore(cfg.usersFile)
            store.upsert("admin", "adminpass1", admin = true)
            application { syncServerModule(cfg, store, SyncAccessLog(""), cfgFile) }

            // 先写一份数据到旧根
            val put1 = client.put("/dav/live/settings.json") {
                header(HttpHeaders.Authorization, adminAuth); setBody("hello-old-root")
            }
            val oldFile = File(rootA, "admin/live/settings.json")
            assertTrue("PUT1 status=${put1.status} body=${put1.bodyAsText()} exists=${oldFile.absolutePath}:${oldFile.isFile}", oldFile.isFile)

            // 只改 root：即时切换 + 自动搬迁，不需要重启
            val put = client.put("/admin/api/config") {
                header(HttpHeaders.Authorization, adminAuth)
                contentType(ContentType.Application.Json)
                setBody("""{"root":"${rootB.absolutePath.replace('\\', '/')}"}""")
            }
            assertEquals(HttpStatusCode.OK, put.status)
            val r = json.parseToJsonElement(put.bodyAsText()).jsonObject
            assertEquals(true, r["rootChanged"]!!.jsonPrimitive.content.toBoolean())
            assertEquals(false, r["restartRequired"]!!.jsonPrimitive.content.toBoolean())

            // 数据整体搬到新根（旧根清空），此后新写入也落新根
            val newFile = File(rootB, "admin/live/settings.json")
            assertTrue(newFile.isFile)
            assertEquals("hello-old-root", newFile.readText())
            assertTrue(!oldFile.exists())
            assertTrue(rootA.listFiles().orEmpty().isEmpty())
            client.put("/dav/live/manifest.json") {
                header(HttpHeaders.Authorization, adminAuth); setBody("{}")
            }
            assertTrue(File(rootB, "admin/live/manifest.json").isFile)

            // status / config / 配置文件 全部反映新路径
            val norm = { s: String -> s.replace('\\', '/').lowercase() }
            assertTrue(norm(json.parseToJsonElement(
                client.request("/admin/api/status") { header(HttpHeaders.Authorization, adminAuth) }.bodyAsText()
            ).jsonObject["root"]!!.jsonPrimitive.content).endsWith("data-b"))
            assertTrue(norm(json.parseToJsonElement(
                client.request("/admin/api/config") { header(HttpHeaders.Authorization, adminAuth) }.bodyAsText()
            ).jsonObject["root"]!!.jsonPrimitive.content).endsWith("data-b"))
            assertTrue(norm(cfgFile.readText()).contains("data-b"))

            // 拒绝：目标目录非空（防误覆盖/混数据），且不切换
            val dirD = tmp.newFolder("admin-root-d"); File(dirD, "stale").writeText("x")
            val badTarget = client.put("/admin/api/config") {
                header(HttpHeaders.Authorization, adminAuth)
                contentType(ContentType.Application.Json)
                setBody("""{"root":"${dirD.absolutePath.replace('\\', '/')}"}""")
            }
            assertEquals(HttpStatusCode.BadRequest, badTarget.status)
            assertTrue(badTarget.bodyAsText().contains("not empty"))
            // 拒绝：新根位于旧根内（迁移会自嵌套）
            val nested = client.put("/admin/api/config") {
                header(HttpHeaders.Authorization, adminAuth)
                contentType(ContentType.Application.Json)
                setBody("""{"root":"${File(rootB, "nested").absolutePath.replace('\\', '/')}"}""")
            }
            assertEquals(HttpStatusCode.BadRequest, nested.status)
            assertTrue(nested.bodyAsText().contains("inside"))
            // 两次拒绝后存储仍在 rootB
            client.put("/dav/live/after.json") {
                header(HttpHeaders.Authorization, adminAuth); setBody("still-b")
            }
            assertTrue(File(rootB, "admin/live/after.json").isFile)
        }
    }

    @Test
    fun `files browser scoped to caller with download and traversal guard`() {
        val cfg = config(tmp.newFolder("admin-files"))
        withServer(cfg, mapOf("admin" to "adminpass1", "plain" to "userpass12"), admins = setOf("admin")) {
            client.put("/dav/live/settings.json") { header(HttpHeaders.Authorization, adminAuth); setBody("admin-data") }
            client.put("/dav/live/other.txt") { header(HttpHeaders.Authorization, userAuth); setBody("plain-private") }

            val list = json.parseToJsonElement(
                client.request("/admin/api/files?path=live") { header(HttpHeaders.Authorization, adminAuth) }.bodyAsText()
            ).jsonObject
            val names = list["entries"]!!.jsonArray.map { it.jsonObject["name"]!!.jsonPrimitive.content }
            assertTrue("settings.json 应可见: $names", names.contains("settings.json"))
            assertTrue("他人数据必须不可见", !names.contains("other.txt"))

            val dl = client.request("/admin/api/files/download?path=live/settings.json") { header(HttpHeaders.Authorization, adminAuth) }
            assertEquals(HttpStatusCode.OK, dl.status)
            assertEquals("admin-data", dl.bodyAsText())

            // 越界（逃逸出自己命名空间）一律 403
            val esc = client.request("/admin/api/files?path=../../plain/live") { header(HttpHeaders.Authorization, adminAuth) }
            assertEquals(HttpStatusCode.Forbidden, esc.status)
            val escDl = client.request("/admin/api/files/download?path=../../plain/live/other.txt") { header(HttpHeaders.Authorization, adminAuth) }
            assertEquals(HttpStatusCode.Forbidden, escDl.status)

            // 普通用户进不了文件页 API
            val noAdmin = client.request("/admin/api/files?path=") { header(HttpHeaders.Authorization, userAuth) }
            assertEquals(HttpStatusCode.Unauthorized, noAdmin.status)
        }
    }

    @Test
    fun `server dir browse for settings folder picker`() {
        val dir = tmp.newFolder("browse-src")
        File(dir, "sub1").mkdirs(); File(dir, "sub2").mkdirs(); File(dir, "afile.txt").writeText("x")
        val cfg = config(tmp.newFolder("browse-cfg"))
        withServer(cfg, mapOf("admin" to "adminpass1"), admins = setOf("admin")) {
            val list = json.parseToJsonElement(
                client.request("/admin/api/browse?path=${dir.absolutePath}") { header(HttpHeaders.Authorization, adminAuth) }.bodyAsText()
            ).jsonObject
            val names = list["entries"]!!.jsonArray.map { it.jsonObject["name"]!!.jsonPrimitive.content }
            assertTrue("sub1: $names", names.contains("sub1") && names.contains("sub2"))
            assertTrue("文件不应出现在目录浏览里", !names.contains("afile.txt"))
            assertEquals(dir.canonicalPath, list["path"]!!.jsonPrimitive.content)

            // 空 path = 磁盘根列表（Windows 至少 C:\）
            val roots = json.parseToJsonElement(
                client.request("/admin/api/browse") { header(HttpHeaders.Authorization, adminAuth) }.bodyAsText()
            ).jsonObject["entries"]!!.jsonArray
            assertTrue(roots.isNotEmpty())

            val bad = client.request("/admin/api/browse?path=${dir.absolutePath}\\no-such-dir") { header(HttpHeaders.Authorization, adminAuth) }
            assertEquals(HttpStatusCode.NotFound, bad.status)
            val noAdmin = client.request("/admin/api/browse") { header(HttpHeaders.Authorization, userAuth) }
            assertEquals(HttpStatusCode.Unauthorized, noAdmin.status)
        }
    }

    @Test
    fun `logs reflect write operations`() {
        val cfg = config(tmp.newFolder("admin-logs"))
        withServer(cfg, mapOf("admin" to "adminpass1"), admins = setOf("admin")) {
            client.put("/dav/live/settings.json") { header(HttpHeaders.Authorization, adminAuth); setBody("hello-logs") }
            val logs = client.request("/admin/api/logs?limit=10") { header(HttpHeaders.Authorization, adminAuth) }.bodyAsText()
            val entries = json.parseToJsonElement(logs).jsonObject["entries"]!!.jsonArray
            assertTrue(entries.any {
                it.jsonObject["method"]?.jsonPrimitive?.content == "PUT" &&
                    it.jsonObject["path"]?.jsonPrimitive?.content == "live/settings.json"
            })
        }
    }
}
