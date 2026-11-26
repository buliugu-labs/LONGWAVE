package me.rerere.rikkahub.ui.theme

import kotlinx.serialization.Serializable
import kotlin.uuid.Uuid

/**
 * Windows 移植：只保留 @Serializable 数据字段（Settings.customThemes 存的是这份 JSON）。
 * 原 generateColorScheme()（dynamiccolor/material3 生成 Compose ColorScheme）留在 app 侧，
 * 桌面端配色由 web-ui CSS 变量按 primaryColorArgb 自己算。
 */
@Serializable
data class CustomTheme(
    val id: String = Uuid.random().toString(),
    val name: String = "",
    val primaryColorArgb: Long = 0xFF6750A4,
    val secondaryColorArgb: Long? = null,
    val tertiaryColorArgb: Long? = null,
)
