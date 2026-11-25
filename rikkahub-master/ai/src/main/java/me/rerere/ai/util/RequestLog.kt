package me.rerere.ai.util

/**
 * 打印请求体，只在调试构建里执行。
 *
 * 请求体带着历史消息里所有图片的 base64，可能有几十 MB；[body] 在发布版里不会被调用，
 * 免得为了一行日志把整个请求再序列化一遍。
 *
 * Windows 移植：原实现依赖 Android BuildConfig.DEBUG，改为系统属性 -Drikkahub.debug=true 控制。
 */
internal val DEBUG: Boolean = System.getProperty("rikkahub.debug", "false").toBoolean()

internal inline fun logRequestBody(tag: String, name: String, body: () -> String) {
    if (DEBUG) Log.i(tag, "$name: ${body()}")
}
