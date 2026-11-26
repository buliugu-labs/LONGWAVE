package me.rerere.rikkahub.data.ai.transformers

import me.rerere.ai.provider.Model
import me.rerere.ai.ui.UIMessage
import me.rerere.ai.ui.UIMessagePart
import me.rerere.rikkahub.data.datastore.SettingsStore
import me.rerere.rikkahub.data.model.Assistant
import java.time.LocalDate
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle
import java.time.temporal.Temporal
import java.util.Locale
import java.util.TimeZone

data class PlaceholderCtx(
    val settingsStore: SettingsStore,
    val model: Model,
    val assistant: Assistant,
)

interface PlaceholderProvider {
    val placeholders: Map<String, PlaceholderInfo>
}

/** Windows 移植：displayName 原来是 @Composable () -> Unit（设置页显示用），改成纯文本，桌面端由 web-ui 展示 */
data class PlaceholderInfo(
    val displayName: String,
    val resolver: (PlaceholderCtx) -> String
)

class PlaceholderBuilder {
    private val placeholders = mutableMapOf<String, PlaceholderInfo>()

    fun placeholder(
        key: String,
        displayName: String,
        resolver: (PlaceholderCtx) -> String
    ) {
        placeholders[key] = PlaceholderInfo(displayName, resolver)
    }

    fun build(): Map<String, PlaceholderInfo> = placeholders.toMap()
}

fun buildPlaceholders(block: PlaceholderBuilder.() -> Unit): Map<String, PlaceholderInfo> {
    return PlaceholderBuilder().apply(block).build()
}

object DefaultPlaceholderProvider : PlaceholderProvider {
    private val osName = System.getProperty("os.name") ?: "unknown"
    private val osVersion = System.getProperty("os.version") ?: ""
    private val osArch = System.getProperty("os.arch") ?: ""

    override val placeholders: Map<String, PlaceholderInfo> = buildPlaceholders {
        placeholder("cur_date", "Current Date") {
            LocalDate.now().toDateString()
        }

        placeholder("model_id", "Model ID") {
            it.model.modelId
        }

        placeholder("model_name", "Model Name") {
            it.model.displayName
        }

        placeholder("locale", "Locale") {
            Locale.getDefault().displayName
        }

        placeholder("timezone", "Timezone") {
            TimeZone.getDefault().displayName
        }

        // Windows 移植：system_version/device_info 原来是 Android SDK 版本与 Build.BRAND/MODEL，
        // battery_level 原来是 BatteryManager；桌面端换成 JVM 可得的系统信息，电池无对应标准 API 直接去掉
        placeholder("system_version", "System Version") {
            "$osName $osVersion"
        }

        placeholder("device_info", "Device Info") {
            "$osName ($osArch)"
        }

        placeholder("nickname", "Nickname") {
            it.settingsStore.settingsFlow.value.displaySetting.userNickname.ifBlank { "user" }
        }

        placeholder("char", "Character") {
            it.assistant.name.ifBlank { "assistant" }
        }

        placeholder("user", "User") {
            it.settingsStore.settingsFlow.value.displaySetting.userNickname.ifBlank { "user" }
        }
    }

    private fun Temporal.toDateString() = DateTimeFormatter
        .ofLocalizedDate(FormatStyle.MEDIUM)
        .withLocale(Locale.getDefault())
        .format(this)
}

/** Windows 移植：原 object + Koin 拿 SettingsStore，改成构造注入 */
class PlaceholderTransformer(
    private val settingsStore: SettingsStore,
) : InputMessageTransformer {
    private val defaultProvider = DefaultPlaceholderProvider

    override suspend fun transform(
        ctx: TransformerContext,
        messages: List<UIMessage>,
    ): List<UIMessage> {
        return messages.map {
            it.copy(
                parts = it.parts.map { part ->
                    if (part is UIMessagePart.Text) {
                        part.copy(
                            text = replacePlaceholders(text = part.text, ctx = ctx)
                        )
                    } else {
                        part
                    }
                }
            )
        }
    }

    private fun replacePlaceholders(
        text: String,
        ctx: TransformerContext,
    ): String {
        var result = text

        val ctx = PlaceholderCtx(
            settingsStore = settingsStore,
            model = ctx.model,
            assistant = ctx.assistant
        )
        defaultProvider.placeholders.forEach { (key, placeholderInfo) ->
            val value = placeholderInfo.resolver(ctx)
            result = result
                .replace(oldValue = "{{$key}}", newValue = value, ignoreCase = true)
                .replace(oldValue = "{$key}", newValue = value, ignoreCase = true)
        }

        return result
    }
}
