package me.rerere.rikkahub.service

/**
 * ChatService 用到的英文文案（照抄 app 模块 values/strings.xml 的 en 原文）。
 *
 * Windows 移植一期：错误标题/提示经 WebApi 直接发给 web-ui 显示，
 * 桌面端 i18n 由 web-ui 自己做；这里保留字符串只为错误链路可用。
 */
object ChatServiceStrings {
    const val VOICE_TOOL_APPROVAL = "Tool approval is required. Resolve it, then restart voice mode."
    const val VOICE_EMPTY = "No speech was recognized"
    const val VOICE_RESUME_QUEUE = "The message queue is paused. Resume it first."
    const val VOICE_TOOLS_BEFORE_RESUME = "Resolve pending tool approvals before resuming voice mode"
    const val VOICE_GENERATION_FAILED = "Model generation failed. Check the error in the chat."

    const val ERROR_TITLE_SEND_MESSAGE = "Message send failed"
    const val ERROR_TITLE_GENERATION = "Message generation failed"
    const val ERROR_TITLE_REGENERATE_MESSAGE = "Message regeneration failed"
    const val ERROR_TITLE_TOOL_APPROVAL = "Tool call processing failed"
    const val ERROR_TITLE_TOOL_UNAVAILABLE = "Tool unavailable"
    const val ERROR_TITLE_GENERATE_TITLE = "Auto title generation failed"
    const val ERROR_TITLE_COMPRESS_CONVERSATION = "Conversation compression failed"
    const val ERROR_TITLE_AUTO_COMPRESS = "Auto-compression failed"
    const val ERROR_TITLE_TRANSLATE_MESSAGE = "Message translation failed"

    const val ERROR_MCP_INVALID_SERVER_NAME =
        "Invalid MCP server name (only alphanumeric characters allowed): %1\$s"
    const val TOOLS_WARNING =
        "The current model does not have tool calling enabled. Please enable the model's tool capabilities in the settings to use features like search/MCP."

    const val NETWORK_UNKNOWN_HOST = "Unable to resolve server address"
    const val NETWORK_TIMEOUT = "Connection timed out"
    const val NETWORK_UNREACHABLE = "Unable to connect to server"
    const val NETWORK_DISCONNECTED = "Network connection lost"
    const val NETWORK_RETRYING = "%1\$s. Retrying (%2\$d/%3\$d)…"

    const val COMPRESS_BLOCKED_GENERATING = "Stop the generation before compressing the context"
    const val COMPRESS_COMPRESSING = "Compressing..."
    const val COMPRESS_NOT_ENOUGH_MESSAGES =
        "Not enough messages to compress. Reduce the number of messages to keep."
    const val COMPRESS_NOTHING_TO_COMPRESS = "No new messages to compress since the last summary"
    const val COMPRESS_HANDLE_PENDING_TOOLS = "Handle the pending tool calls before compressing"
    const val COMPRESS_CONVERSATION_CHANGED = "The conversation changed during compression. Please try again."

    const val DEFAULT_ASSISTANT = "Default Assistant"
    const val TRANSLATING = "Translating..."
}
