package me.rerere.rikkahub.web

import io.ktor.client.request.post
import io.ktor.client.request.setBody
import io.ktor.client.statement.bodyAsText
import io.ktor.http.ContentType
import io.ktor.http.HttpStatusCode
import io.ktor.http.contentType
import io.ktor.serialization.kotlinx.json.json
import io.ktor.server.application.install
import io.ktor.server.plugins.contentnegotiation.ContentNegotiation
import io.ktor.server.plugins.statuspages.StatusPages
import io.ktor.server.response.respond
import io.ktor.server.routing.routing
import io.ktor.server.testing.testApplication
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.runBlocking
import me.rerere.ai.provider.ProviderManager
import me.rerere.rikkahub.data.datastore.SettingsStore
import me.rerere.rikkahub.data.paths.DesktopAppPaths
import me.rerere.rikkahub.utils.JsonInstant
import me.rerere.rikkahub.web.dto.ErrorResponse
import me.rerere.rikkahub.web.routes.settingsRoutes
import okhttp3.OkHttpClient
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import kotlin.uuid.Uuid

/**
 * 提供商/助手/默认模型写端点的往返测试（testApplication + 真 SettingsStore 临时目录）。
 * /provider/models 需要联网，不在这里测。
 */
class SettingsRoutesTest {
    private val providerId = Uuid.random()
    private val modelId = Uuid.random()

    private fun providerJson(enabled: Boolean = true) = """
        {
          "type": "openai",
          "id": "$providerId",
          "enabled": $enabled,
          "name": "Route Test Provider",
          "apiKey": "sk-test",
          "baseUrl": "http://127.0.0.1:1/route-test/v1",
          "models": [
            {
              "id": "$modelId",
              "modelId": "route-test-model",
              "displayName": "Route Test Model",
              "type": "CHAT"
            }
          ]
        }
    """.trimIndent()

    @Test
    fun providerUpsertToggleDeleteAndModelSelect() = testApplication {
        val root = File("build/tmp/settings-routes-test").getAbsoluteFile()
            .apply { deleteRecursively(); mkdirs() }
        val paths = DesktopAppPaths(root)
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
        val store = SettingsStore(paths, scope)
        val providerManager = ProviderManager(
            client = OkHttpClient(),
            cacheDir = paths.cacheDir,
            accountCredentials = { _, _ -> error("not used") },
        )

        application {
            install(ContentNegotiation) { json(JsonInstant) }
            // 与 configureWebApi 一致：ApiException -> 对应状态码
            install(StatusPages) {
                exception<ApiException> { call, cause ->
                    call.respond(cause.status, ErrorResponse(cause.message, cause.status.value))
                }
            }
            routing {
                settingsRoutes(store, providerManager)
            }
        }

        runBlocking { store.awaitLoaded() }

        // 1. upsert 新提供商
        var response = client.post("/settings/provider") {
            contentType(ContentType.Application.Json)
            setBody(providerJson())
        }
        assertEquals(HttpStatusCode.OK, response.status)
        var settings = runBlocking { store.awaitLoaded() }
        assertTrue("provider should exist", settings.providers.any { it.id == providerId })

        // 2. 切全局 chat/fast 模型到它的模型
        response = client.post("/settings/model/chat") {
            contentType(ContentType.Application.Json)
            setBody("""{"modelId": "$modelId"}""")
        }
        assertEquals(HttpStatusCode.OK, response.status)
        response = client.post("/settings/model/fast") {
            contentType(ContentType.Application.Json)
            setBody("""{"modelId": "$modelId"}""")
        }
        assertEquals(HttpStatusCode.OK, response.status)
        settings = runBlocking { store.awaitLoaded() }
        assertEquals(modelId, settings.chatModelId)
        assertEquals(modelId, settings.fastModelId)

        // 3. toggle 禁用
        response = client.post("/settings/provider/toggle") {
            contentType(ContentType.Application.Json)
            setBody("""{"providerId": "$providerId", "enabled": false}""")
        }
        assertEquals(HttpStatusCode.OK, response.status)
        settings = runBlocking { store.awaitLoaded() }
        assertTrue(!settings.providers.first { it.id == providerId }.enabled)

        // 4. upsert 替换同名（id 相同即覆盖），验证 replace 语义：改 enabled 回去
        response = client.post("/settings/provider") {
            contentType(ContentType.Application.Json)
            setBody(providerJson(enabled = true))
        }
        assertEquals(HttpStatusCode.OK, response.status)
        settings = runBlocking { store.awaitLoaded() }
        assertEquals(1, settings.providers.count { it.id == providerId })
        assertTrue(settings.providers.first { it.id == providerId }.enabled)

        // 5. 删除提供商后内置默认会被补回，但目标 id 必须消失
        response = client.post("/settings/provider/delete") {
            contentType(ContentType.Application.Json)
            setBody("""{"providerId": "$providerId"}""")
        }
        assertEquals(HttpStatusCode.OK, response.status)
        settings = runBlocking { store.awaitLoaded() }
        assertTrue("provider should be gone", settings.providers.none { it.id == providerId })

        // 6. 错误路径：不存在模型选 chat -> 404
        response = client.post("/settings/model/chat") {
            contentType(ContentType.Application.Json)
            setBody("""{"modelId": "${Uuid.random()}"}""")
        }
        assertEquals(HttpStatusCode.NotFound, response.status)

        // 7. 错误路径：垃圾 JSON -> 400
        response = client.post("/settings/provider") {
            contentType(ContentType.Application.Json)
            setBody("""{"type": "no-such-provider-type"}""")
        }
        assertEquals(HttpStatusCode.BadRequest, response.status)
    }

    @Test
    fun assistantSaveUpsertAndDelete() = testApplication {
        val root = File("build/tmp/settings-routes-assistant-test").getAbsoluteFile()
            .apply { deleteRecursively(); mkdirs() }
        val paths = DesktopAppPaths(root)
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
        val store = SettingsStore(paths, scope)
        val providerManager = ProviderManager(
            client = OkHttpClient(),
            cacheDir = paths.cacheDir,
            accountCredentials = { _, _ -> error("not used") },
        )
        val assistantId = Uuid.random()

        application {
            install(ContentNegotiation) { json(JsonInstant) }
            install(StatusPages) {
                exception<ApiException> { call, cause ->
                    call.respond(cause.status, ErrorResponse(cause.message, cause.status.value))
                }
            }
            routing {
                settingsRoutes(store, providerManager)
            }
        }
        runBlocking { store.awaitLoaded() }

        val assistantJson = """
            {
              "id": "$assistantId",
              "name": "Route Test Assistant",
              "systemPrompt": "be nice"
            }
        """.trimIndent()

        var response = client.post("/settings/assistant/save") {
            contentType(ContentType.Application.Json)
            setBody(assistantJson)
        }
        assertEquals(HttpStatusCode.OK, response.status)
        var settings = runBlocking { store.awaitLoaded() }
        val assistant = settings.assistants.first { it.id == assistantId }
        assertEquals("Route Test Assistant", assistant.name)
        assertEquals("be nice", assistant.systemPrompt)

        // upsert 覆盖名字
        response = client.post("/settings/assistant/save") {
            contentType(ContentType.Application.Json)
            setBody("""{"id": "$assistantId", "name": "Renamed", "systemPrompt": "be nice"}""")
        }
        assertEquals(HttpStatusCode.OK, response.status)
        settings = runBlocking { store.awaitLoaded() }
        assertEquals(1, settings.assistants.count { it.id == assistantId })
        assertEquals("Renamed", settings.assistants.first { it.id == assistantId }.name)

        // 删除
        response = client.post("/settings/assistant/delete") {
            contentType(ContentType.Application.Json)
            setBody("""{"assistantId": "$assistantId"}""")
        }
        assertEquals(HttpStatusCode.OK, response.status)
        settings = runBlocking { store.awaitLoaded() }
        assertTrue(settings.assistants.none { it.id == assistantId })
    }
}
