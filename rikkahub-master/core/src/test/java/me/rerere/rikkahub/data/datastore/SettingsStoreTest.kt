package me.rerere.rikkahub.data.datastore

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import me.rerere.rikkahub.data.paths.AppPaths
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import kotlin.uuid.Uuid

/** 验证 JVM 版 DataStore（androidx datastore-preferences jvm 变体）读写链路与归一化行为 */
class SettingsStoreTest {
    private class TempPaths(root: File) : AppPaths {
        override val dataDir = File(root, "data").apply { mkdirs() }
        override val cacheDir = File(root, "cache").apply { mkdirs() }
        override val filesDir = File(root, "files").apply { mkdirs() }
    }

    @Test
    fun loadDefaultsUpdateAndPersist() = runBlocking<Unit> {
        val root = File("build/tmp/datastore-test").apply { deleteRecursively(); mkdirs() }
        val paths = TempPaths(root)
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)

        val store = SettingsStore(paths, scope)
        val loaded = store.awaitLoaded()

        // 空盘起步：归一化后应该补上内置提供商/助手/TTS 默认值
        assertEquals(DEFAULT_THEME_ID, loaded.themeId)
        assertEquals(DEFAULT_ASSISTANT_ID, loaded.assistantId)
        assertTrue(loaded.assistants.isNotEmpty())
        assertTrue(loaded.providers.isNotEmpty())
        assertTrue(loaded.ttsProviders.isNotEmpty())

        // 更新模型选择与助手选中
        val chatModelId = Uuid.random()
        val otherAssistantId = Uuid.random()
        store.update { it.copy(chatModelId = chatModelId, enableAutoTitle = false) }
        store.selectAssistant(otherAssistantId)

        val current = store.settingsFlow.value
        assertEquals(chatModelId, current.chatModelId)
        assertEquals(false, current.enableAutoTitle)

        // 文件确实落盘（Android 同名规则：settings.preferences_pb）
        val storeFile = File(paths.dataDir, "settings.preferences_pb")
        assertTrue("datastore 文件应存在: ${storeFile.absolutePath}", storeFile.exists())

        // update 走 normalized 链：不存在的助手 ID 会被 withoutInvalidReferences 回退
        // （otherAssistantId 不在 assistants 里，assistantId 应回退到现存助手而不是保留无效值）
        val afterNormalize = store.settingsFlow.value
        assertNotEquals(
            "无效助手 ID 应被归一化回退",
            otherAssistantId,
            afterNormalize.assistantId,
        )

        // 大字段视图（安全模式用的接口）能跑通
        store.update { it.copy(titlePrompt = "很长的提示词".repeat(100)) }
        val large = store.largeStoredFieldsFlow(100).first()
        // providers 默认值本身很大，这里只验证 title_prompt 出现在大字段列表里
        assertTrue("title_prompt 应出现在大字段列表: ${large.map { it.first }}", large.any { it.first == "title_prompt" })
    }
}
