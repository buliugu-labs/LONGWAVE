package me.rerere.rikkahub.data.ai.mcp

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.runBlocking
import io.modelcontextprotocol.kotlin.sdk.types.ToolSchema
import kotlinx.serialization.json.Json
import me.rerere.ai.core.InputSchema
import me.rerere.rikkahub.data.datastore.SettingsStore
import me.rerere.rikkahub.data.db.AppDatabaseFactory
import me.rerere.rikkahub.data.files.FilesManager
import me.rerere.rikkahub.data.repository.FilesRepository
import me.rerere.rikkahub.data.model.Assistant
import me.rerere.rikkahub.data.paths.AppPaths
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import kotlin.uuid.Uuid

/** Windows 移植后的 MCP 运行时：连接参数比较、OAuth 头注入、schema $ref 内联、McpManager 冒烟 */
class McpTest {

    private class TempPaths(root: File) : AppPaths {
        override val dataDir = File(root, "data").apply { mkdirs() }
        override val cacheDir = File(root, "cache").apply { mkdirs() }
        override val filesDir = File(root, "files").apply { mkdirs() }
    }

    @Test
    fun connectionKeyIgnoresToolChangesButTracksUrlAndToken() {
        val base = McpServerConfig.StreamableHTTPServer(
            commonOptions = McpCommonOptions(name = "srv", headers = listOf("A" to "1")),
            url = "http://127.0.0.1:9999/mcp",
        )
        assertEquals(base.connectionKey(), base.copy(url = "http://127.0.0.1:9999/mcp").connectionKey())

        // 工具开关联动不该触发重连
        val withTools = base.copy(
            commonOptions = base.commonOptions.copy(
                tools = listOf(McpTool(name = "t", enable = false)),
            ),
        )
        assertEquals(base.connectionKey(), withTools.connectionKey())

        // URL / 名称 / 头部变化必须重连
        assertNotEquals(base.connectionKey(), base.copy(url = "http://127.0.0.1:10000/mcp").connectionKey())
        assertNotEquals(
            base.connectionKey(),
            base.copy(commonOptions = base.commonOptions.copy(name = "other")).connectionKey(),
        )

        // OAuth token 会被注入 Authorization 头，进而参与连接键
        val withToken = base.copy(
            commonOptions = base.commonOptions.copy(
                oauth = McpOAuthState(enabled = true, accessToken = "tok"),
            ),
        )
        assertNotEquals(base.connectionKey(), withToken.connectionKey())
    }

    @Test
    fun toolSchemaInlinesLocalRefs() {
        val schema = Json.decodeFromString<ToolSchema>(
            """
            {
              "type": "object",
              "properties": {
                "where": { "@ref": "#/@defs/Location" },
                "items": {
                  "type": "array",
                  "items": { "@ref": "#/@defs/Location", "description": "keep sibling" }
                }
              },
              "required": ["where"],
              "@defs": {
                "Location": {
                  "type": "object",
                  "properties": { "city": { "type": "string" } },
                  "required": ["city"]
                }
              }
            }
            """.trimIndent().replace("@", "$"),
        )
        val result = schema.toSchema() as InputSchema.Obj

        val where = result.properties["where"] as kotlinx.serialization.json.JsonObject
        assertEquals("object", (where["type"] as kotlinx.serialization.json.JsonPrimitive).content)
        assertTrue(where.containsKey("properties"))

        // $ref 同级关键字（description）应覆盖被引用定义
        val items = result.properties["items"] as kotlinx.serialization.json.JsonObject
        val itemSchema = (items["items"] as kotlinx.serialization.json.JsonObject)
        assertEquals("keep sibling", (itemSchema["description"] as kotlinx.serialization.json.JsonPrimitive).content)
        assertTrue(itemSchema.containsKey("properties"))
    }

    @Test
    fun mcpManagerSmokeWithEmptySettings() = runBlocking<Unit> {
        val root = File("build/tmp/mcp-test").getAbsoluteFile().apply { deleteRecursively(); mkdirs() }
        val paths = TempPaths(root)
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
        val store = SettingsStore(paths, scope)
        store.awaitLoaded()
        val db = AppDatabaseFactory.create(paths)
        val filesManager = FilesManager(paths, FilesRepository(db.managedFileDao()), scope)

        val manager = McpManager(store, scope, filesManager)
        assertTrue(manager.syncingStatus.value.isEmpty())
        // 无配置时所有入口都应是安全空操作
        assertTrue(manager.getAllAvailableTools(Assistant()).isEmpty())
        assertEquals(null, manager.getClient(McpServerConfig.StreamableHTTPServer()))
    }
}
