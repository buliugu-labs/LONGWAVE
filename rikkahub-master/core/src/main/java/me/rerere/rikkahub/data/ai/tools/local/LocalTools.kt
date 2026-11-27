package me.rerere.rikkahub.data.ai.tools.local

import me.rerere.ai.core.Tool

/**
 * Windows 移植：只保留桌面可用的本地工具。
 * Tts（speech 模块二期）、ScreenTime/Calendar/PhoneUse（Android 专属）不提供；
 * [LocalToolOption] 里保留它们的枚举值只为兼容已持久化的设置 JSON。
 */
class LocalTools {
    val javascriptTool by lazy { buildJavascriptTool() }

    val timeTool by lazy { buildTimeInfoTool() }

    val clipboardTool by lazy { buildClipboardTool() }

    val askUserTool by lazy { buildAskUserTool() }

    val chartDisplayTool by lazy { buildChartDisplayTool() }

    fun getTools(options: List<LocalToolOption>): List<Tool> {
        val tools = mutableListOf<Tool>()
        if (options.contains(LocalToolOption.JavascriptEngine)) {
            tools.add(javascriptTool)
        }
        if (options.contains(LocalToolOption.TimeInfo)) {
            tools.add(timeTool)
        }
        if (options.contains(LocalToolOption.Clipboard)) {
            tools.add(clipboardTool)
        }
        if (options.contains(LocalToolOption.AskUser)) {
            tools.add(askUserTool)
        }
        if (options.contains(LocalToolOption.ChartDisplay)) {
            tools.add(chartDisplayTool)
        }
        return tools
    }
}
