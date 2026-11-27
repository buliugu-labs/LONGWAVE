package me.rerere.rikkahub.desktop

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withContext
import me.rerere.ai.provider.AccountCredentialProvider
import me.rerere.ai.provider.ModelType
import me.rerere.ai.provider.ProviderManager
import me.rerere.ai.provider.ProviderSetting
import me.rerere.rikkahub.data.datastore.SettingsStore
import me.rerere.rikkahub.data.db.AppDatabaseFactory
import me.rerere.rikkahub.data.paths.DesktopAppPaths
import me.rerere.rikkahub.data.paths.defaultAppRootDir
import me.rerere.rikkahub.utils.Log
import okhttp3.OkHttpClient
import kotlin.system.exitProcess
import kotlin.uuid.Uuid

private const val TAG = "SeedTool"

/**
 * 种子工具：把局域网 OpenAI 兼容 API（无 key）灌进桌面端设置，省得在还没有
 * 提供商 CRUD 的 web-ui 里手动配置。用法（应用必须先停止，DataStore 单进程）：
 *
 *   gradlew :desktop:seedTool -PseedArgs="--base-url=http://192.168.1.21:8080/v1 [--model=xxx]"
 *
 * 行为：GET {base}/models 拉模型列表 → 新建（或替换同 baseUrl 的）OpenAI provider
 * → 把全局 chatModelId 指向第一个 chat 类型模型。
 */
fun main(args: Array<String>) {
    val baseUrl = args.firstOrNull { it.startsWith("--base-url=") }
        ?.substringAfter('=')
        ?.trimEnd('/')
        ?: "http://192.168.1.21:8080/v1"
    val forceModel = args.firstOrNull { it.startsWith("--model=") }?.substringAfter('=')

    val paths = DesktopAppPaths(defaultAppRootDir())
    val db = AppDatabaseFactory.create(paths)
    runBlocking(Dispatchers.Default) {
        val store = SettingsStore(paths, this)
        store.awaitLoaded()

        val providerManager = ProviderManager(
            client = OkHttpClient(),
            cacheDir = paths.cacheDir,
            accountCredentials = AccountCredentialProvider { _, _ -> error("not used") },
        )
        val probe = ProviderSetting.OpenAI(
            name = "Local LAN",
            apiKey = "",
            baseUrl = baseUrl,
        )
        val models = withContext(Dispatchers.IO) {
            runCatching { providerManager.getProviderByType(probe).listModels(probe) }
                .getOrElse {
                    Log.e(TAG, "list models failed: $it", it)
                    emptyList()
                }
        }
        if (models.isEmpty()) {
            Log.e(TAG, "no models from $baseUrl/models (and no --model override)")
            exitProcess(1)
        }
        val chatModel = models.firstOrNull { forceModel != null && it.modelId == forceModel }
            ?: models.firstOrNull { it.type == ModelType.CHAT }
            ?: models.first()

        store.update { settings ->
            val existing = settings.providers
                .filterIsInstance<ProviderSetting.OpenAI>()
                .firstOrNull { it.baseUrl == baseUrl }
            val provider = probe.copy(
                id = existing?.id ?: Uuid.random(),
                models = models,
            )
            settings.copy(
                providers = settings.providers.map { if (it.id == provider.id) provider else it }
                    .let { if (it.any { p -> p.id == provider.id }) it else it + provider },
                chatModelId = chatModel.id,
                // 局域网模型不挑，标题/建议这类快调用也用它
                fastModelId = chatModel.id,
            )
        }

        val seeded = checkNotNull(
            store.awaitLoaded().providers
                .filterIsInstance<ProviderSetting.OpenAI>()
                .firstOrNull { it.baseUrl == baseUrl }
        ) { "provider not persisted?" }
        Log.i(
            TAG,
            "seeded provider '${seeded.name}' (${seeded.id}) with ${seeded.models.size} models; " +
                "chatModel=${chatModel.modelId} (${chatModel.displayName})",
        )
        db.close()
    }
}
