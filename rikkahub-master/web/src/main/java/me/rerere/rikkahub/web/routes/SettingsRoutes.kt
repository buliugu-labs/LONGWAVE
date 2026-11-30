package me.rerere.rikkahub.web.routes

import io.ktor.http.HttpStatusCode
import io.ktor.server.request.receive
import io.ktor.server.response.respond
import io.ktor.server.routing.Route
import io.ktor.server.routing.get
import io.ktor.server.routing.post
import io.ktor.server.routing.route
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import me.rerere.ai.provider.Model
import me.rerere.ai.provider.ModelType
import me.rerere.ai.provider.BuiltInTools
import me.rerere.ai.provider.ProviderManager
import me.rerere.ai.provider.ProviderSetting
import me.rerere.rikkahub.data.datastore.Settings
import me.rerere.rikkahub.data.datastore.SettingsStore
import me.rerere.rikkahub.data.datastore.findModelById
import me.rerere.rikkahub.data.model.Assistant
import me.rerere.rikkahub.utils.JsonInstant
import me.rerere.rikkahub.web.BadRequestException
import me.rerere.rikkahub.web.NotFoundException
import me.rerere.rikkahub.web.dto.DeleteAssistantRequest
import me.rerere.rikkahub.web.dto.DeleteProviderRequest
import me.rerere.rikkahub.web.dto.SelectModelRequest
import me.rerere.rikkahub.web.dto.ToggleProviderRequest
import me.rerere.rikkahub.web.dto.UpdateAssistantInjectionsRequest
import me.rerere.rikkahub.web.dto.UpdateAssistantMcpServersRequest
import me.rerere.rikkahub.web.dto.UpdateAssistantModelRequest
import me.rerere.rikkahub.web.dto.UpdateAssistantReasoningLevelRequest
import me.rerere.rikkahub.web.dto.UpdateAssistantRequest
import me.rerere.rikkahub.web.dto.UpdateBuiltInToolRequest
import me.rerere.rikkahub.web.dto.UpdateFavoriteModelsRequest
import me.rerere.rikkahub.web.dto.UpdateSearchEnabledRequest
import me.rerere.rikkahub.web.dto.UpdateSearchServiceRequest
import java.util.Locale
import kotlin.uuid.Uuid

fun Route.settingsRoutes(
    settingsStore: SettingsStore,
    providerManager: ProviderManager,
) {
    route("/settings") {
        post("/assistant") {
            val request = call.receive<UpdateAssistantRequest>()
            val assistantId = request.assistantId.toUuid("assistantId")

            settingsStore.selectAssistant(assistantId)
            call.respond(HttpStatusCode.OK, mapOf("status" to "ok"))
        }

        post("/assistant/model") {
            val request = call.receive<UpdateAssistantModelRequest>()
            val assistantId = request.assistantId.toUuid("assistantId")
            val modelId = request.modelId.toUuid("modelId")

            val settings = settingsStore.settingsFlow.value
            if (settings.assistants.none { it.id == assistantId }) {
                throw NotFoundException("Assistant not found")
            }

            val model = settings.findModelById(modelId)
                ?: throw NotFoundException("Model not found")
            if (model.type != ModelType.CHAT) {
                throw BadRequestException("modelId must be a chat model")
            }

            settingsStore.updateAssistantModel(assistantId, modelId)
            call.respond(HttpStatusCode.OK, mapOf("status" to "ok"))
        }

        post("/assistant/thinking-budget") {
            val request = call.receive<UpdateAssistantReasoningLevelRequest>()
            val assistantId = request.assistantId.toUuid("assistantId")

            val settings = settingsStore.settingsFlow.value
            if (settings.assistants.none { it.id == assistantId }) {
                throw NotFoundException("Assistant not found")
            }

            settingsStore.updateAssistantReasoningLevel(assistantId, request.reasoningLevel)
            call.respond(HttpStatusCode.OK, mapOf("status" to "ok"))
        }

        // 通用设置补丁：按顶层 key 合并进当前 Settings 后整体反序列化做全量校验。
        // providers/assistants 有各自的专用端点（带引用校验），不允许从这里整表覆盖。
        post("/patch") {
            val incoming = call.receive<JsonObject>()
            val forbidden = setOf("providers", "assistants")
            val offending = incoming.keys.filter { it in forbidden }
            if (offending.isNotEmpty()) {
                throw BadRequestException("Cannot patch reserved keys: ${offending.joinToString()}")
            }

            settingsStore.update { current ->
                val merged = runCatching {
                    val currentJson = JsonInstant.encodeToJsonElement(Settings.serializer(), current)
                        as JsonObject
                    JsonInstant.decodeFromJsonElement(
                        Settings.serializer(),
                        JsonObject(currentJson + incoming),
                    )
                }.getOrElse {
                    throw BadRequestException("Invalid settings patch: ${it.message}")
                }
                merged
            }
            call.respond(HttpStatusCode.OK, mapOf("status" to "ok"))
        }

        // 桌面壳（Tauri）查询：关窗行为等原生层要读的少量设置，避免 Rust 去解析 DataStore protobuf
        get("/desktop-state") {
            val settings = settingsStore.settingsFlow.value
            call.respond(buildJsonObject {
                put("desktopCloseBehavior", JsonPrimitive(settings.desktopCloseBehavior.name))
                put("desktopThemeMode", JsonPrimitive(settings.desktopThemeMode.name))
            })
        }

        post("/assistant/mcp") {
            val request = call.receive<UpdateAssistantMcpServersRequest>()
            val assistantId = request.assistantId.toUuid("assistantId")

            val settings = settingsStore.settingsFlow.value
            if (settings.assistants.none { it.id == assistantId }) {
                throw NotFoundException("Assistant not found")
            }

            val validServerIds = settings.mcpServers.map { it.id }.toSet()
            val requestedServerIds = request.mcpServerIds.map { it.toUuid("mcpServerIds") }.toSet()
            if (!validServerIds.containsAll(requestedServerIds)) {
                throw BadRequestException("mcpServerIds contains unknown server id")
            }

            settingsStore.updateAssistantMcpServers(assistantId, requestedServerIds)
            call.respond(HttpStatusCode.OK, mapOf("status" to "ok"))
        }

        post("/assistant/injections") {
            val request = call.receive<UpdateAssistantInjectionsRequest>()
            val assistantId = request.assistantId.toUuid("assistantId")

            val settings = settingsStore.settingsFlow.value
            if (settings.assistants.none { it.id == assistantId }) {
                throw NotFoundException("Assistant not found")
            }

            val validModeInjectionIds = settings.modeInjections.map { it.id }.toSet()
            val requestedModeInjectionIds =
                request.modeInjectionIds.map { it.toUuid("modeInjectionIds") }.toSet()
            if (!validModeInjectionIds.containsAll(requestedModeInjectionIds)) {
                throw BadRequestException("modeInjectionIds contains unknown injection id")
            }

            val validLorebookIds = settings.lorebooks.map { it.id }.toSet()
            val requestedLorebookIds = request.lorebookIds.map { it.toUuid("lorebookIds") }.toSet()
            if (!validLorebookIds.containsAll(requestedLorebookIds)) {
                throw BadRequestException("lorebookIds contains unknown lorebook id")
            }

            val validQuickMessageIds = settings.quickMessages.map { it.id }.toSet()
            val requestedQuickMessageIds =
                request.quickMessageIds.map { it.toUuid("quickMessageIds") }.toSet()
            if (!validQuickMessageIds.containsAll(requestedQuickMessageIds)) {
                throw BadRequestException("quickMessageIds contains unknown quick message id")
            }

            settingsStore.updateAssistantInjections(
                assistantId = assistantId,
                modeInjectionIds = requestedModeInjectionIds,
                lorebookIds = requestedLorebookIds,
                quickMessageIds = requestedQuickMessageIds,
            )
            call.respond(HttpStatusCode.OK, mapOf("status" to "ok"))
        }

        post("/search/enabled") {
            val request = call.receive<UpdateSearchEnabledRequest>()
            val assistantId = request.assistantId.toUuid("assistantId")

            val settings = settingsStore.settingsFlow.value
            if (settings.assistants.none { it.id == assistantId }) {
                throw NotFoundException("Assistant not found")
            }

            settingsStore.updateAssistantWebSearch(assistantId, request.enabled)
            call.respond(HttpStatusCode.OK, mapOf("status" to "ok"))
        }

        post("/search/service") {
            val request = call.receive<UpdateSearchServiceRequest>()

            settingsStore.update { settings ->
                if (settings.searchServices.isEmpty()) {
                    throw BadRequestException("No search services configured")
                }
                if (request.index !in settings.searchServices.indices) {
                    throw BadRequestException("search service index out of range")
                }
                settings.copy(searchServiceSelected = request.index)
            }
            call.respond(HttpStatusCode.OK, mapOf("status" to "ok"))
        }

        post("/model/built-in-tool") {
            val request = call.receive<UpdateBuiltInToolRequest>()
            val modelId = request.modelId.toUuid("modelId")
            val targetTool = parseBuiltInTool(request.tool)

            settingsStore.update { settings ->
                val model = settings.findModelById(modelId)
                    ?: throw NotFoundException("Model not found")
                if (model.type != ModelType.CHAT) {
                    throw BadRequestException("modelId must be a chat model")
                }

                val updatedModel = model.copy(
                    tools = if (request.enabled) {
                        model.tools + targetTool
                    } else {
                        model.tools - targetTool
                    }
                )

                settings.copy(
                    providers = settings.providers.map { provider ->
                        provider.editModel(updatedModel)
                    }
                )
            }

            call.respond(HttpStatusCode.OK, mapOf("status" to "ok"))
        }

        post("/favorite-models") {
            val request = call.receive<UpdateFavoriteModelsRequest>()
            val favoriteModelIds = request.modelIds.map { it.toUuid("modelId") }

            settingsStore.update { settings ->
                settings.copy(favoriteModels = favoriteModelIds)
            }
            call.respond(HttpStatusCode.OK, mapOf("status" to "ok"))
        }

        // ---- 提供商 CRUD ----

        post("/provider") {
            val provider = decodeProvider(call.receive<JsonObject>())
            if (provider.name.isBlank()) {
                throw BadRequestException("provider name is required")
            }

            settingsStore.update { settings ->
                val exists = settings.providers.any { it.id == provider.id }
                val providers = if (exists) {
                    settings.providers.map { if (it.id == provider.id) provider else it }
                } else {
                    settings.providers + provider
                }
                settings.copy(providers = providers)
            }
            call.respond(HttpStatusCode.OK, mapOf("status" to "ok"))
        }

        post("/provider/models") {
            // 前端传未落库的 provider 原始 JSON 就能拉模型（新建表单里边填边测）
            val provider = decodeProvider(call.receive<JsonObject>())
            val models = runCatching {
                withContext(Dispatchers.IO) {
                    providerManager.getProviderByType(provider).listModels(provider)
                }
            }.getOrElse {
                throw BadRequestException("Failed to fetch models: ${it.message ?: it::class.simpleName}")
            }
            call.respond(
                HttpStatusCode.OK,
                buildJsonObject {
                    put("models", JsonArray(models.map { JsonInstant.encodeToJsonElement(Model.serializer(), it) }))
                },
            )
        }

        post("/provider/toggle") {
            val request = call.receive<ToggleProviderRequest>()
            val providerId = request.providerId.toUuid("providerId")

            settingsStore.update { settings ->
                if (settings.providers.none { it.id == providerId }) {
                    throw NotFoundException("Provider not found")
                }
                settings.copy(
                    providers = settings.providers.map {
                        if (it.id == providerId) it.copyProvider(enabled = request.enabled) else it
                    }
                )
            }
            call.respond(HttpStatusCode.OK, mapOf("status" to "ok"))
        }

        post("/provider/delete") {
            val request = call.receive<DeleteProviderRequest>()
            val providerId = request.providerId.toUuid("providerId")

            settingsStore.update { settings ->
                if (settings.providers.none { it.id == providerId }) {
                    throw NotFoundException("Provider not found")
                }
                settings.copy(providers = settings.providers.filterNot { it.id == providerId })
            }
            call.respond(HttpStatusCode.OK, mapOf("status" to "ok"))
        }

        // ---- 全局默认模型 ----

        post("/model/chat") {
            val request = call.receive<SelectModelRequest>()
            val modelId = request.modelId.toUuid("modelId")

            settingsStore.update { settings ->
                val model = settings.findModelById(modelId)
                    ?: throw NotFoundException("Model not found")
                if (model.type != ModelType.CHAT) {
                    throw BadRequestException("modelId must be a chat model")
                }
                settings.copy(chatModelId = modelId)
            }
            call.respond(HttpStatusCode.OK, mapOf("status" to "ok"))
        }

        post("/model/fast") {
            val request = call.receive<SelectModelRequest>()
            val modelId = request.modelId.toUuid("modelId")

            settingsStore.update { settings ->
                val model = settings.findModelById(modelId)
                    ?: throw NotFoundException("Model not found")
                if (model.type != ModelType.CHAT) {
                    throw BadRequestException("modelId must be a chat model")
                }
                settings.copy(fastModelId = modelId)
            }
            call.respond(HttpStatusCode.OK, mapOf("status" to "ok"))
        }

        // ---- 助手 CRUD ----

        post("/assistant/save") {
            val assistant = runCatching {
                JsonInstant.decodeFromJsonElement(Assistant.serializer(), call.receive<JsonObject>())
            }.getOrElse {
                throw BadRequestException("Invalid assistant JSON: ${it.message}")
            }

            settingsStore.update { settings ->
                val exists = settings.assistants.any { it.id == assistant.id }
                val assistants = if (exists) {
                    settings.assistants.map { if (it.id == assistant.id) assistant else it }
                } else {
                    settings.assistants + assistant
                }
                settings.copy(assistants = assistants)
            }
            call.respond(HttpStatusCode.OK, mapOf("status" to "ok"))
        }

        post("/assistant/delete") {
            val request = call.receive<DeleteAssistantRequest>()
            val assistantId = request.assistantId.toUuid("assistantId")

            settingsStore.update { settings ->
                if (settings.assistants.none { it.id == assistantId }) {
                    throw NotFoundException("Assistant not found")
                }
                if (settings.assistants.size <= 1) {
                    throw BadRequestException("Cannot delete the last assistant")
                }
                settings.copy(assistants = settings.assistants.filterNot { it.id == assistantId })
            }
            call.respond(HttpStatusCode.OK, mapOf("status" to "ok"))
        }
    }
}

/** 提供商原始 JSON -> 多态 ProviderSetting（"type" 判别字段，SerialName 如 openai/google/claude） */
private fun decodeProvider(json: JsonObject): ProviderSetting {
    return runCatching { JsonInstant.decodeFromJsonElement(ProviderSetting.serializer(), json) }
        .getOrElse { throw BadRequestException("Invalid provider JSON: ${it.message}") }
}

private fun parseBuiltInTool(tool: String): BuiltInTools {
    return when (tool.trim().lowercase(Locale.ROOT)) {
        "search" -> BuiltInTools.Search
        "url_context", "url-context", "urlcontext" -> BuiltInTools.UrlContext
        "image_generation", "image-generation", "imagegeneration" -> BuiltInTools.ImageGeneration
        else -> throw BadRequestException("Unsupported built-in tool")
    }
}
