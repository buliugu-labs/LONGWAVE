package me.rerere.rikkahub.data.skills

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.runBlocking
import me.rerere.rikkahub.data.datastore.SettingsStore
import me.rerere.rikkahub.data.model.Assistant
import me.rerere.rikkahub.data.paths.AppPaths
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

/** Windows 移植后的技能层：内置技能从 classpath 资源解出，用户技能读写与清理 */
class SkillManagerTest {

    private class TempPaths(root: File) : AppPaths {
        override val dataDir = File(root, "data").apply { mkdirs() }
        override val cacheDir = File(root, "cache").apply { mkdirs() }
        override val filesDir = File(root, "files").apply { mkdirs() }
    }

    private val skillMd = """
        ---
        name: test-skill
        description: 测试技能
        ---
        # 正文
    """.trimIndent()

    @Test
    fun builtinSkillsExtractFromResourcesAndMergeWithUserSkills() = runBlocking<Unit> {
        val root = File("build/tmp/skills-test").getAbsoluteFile().apply { deleteRecursively(); mkdirs() }
        val paths = TempPaths(root)
        val store = SettingsStore(paths, CoroutineScope(SupervisorJob() + Dispatchers.Default))
        store.awaitLoaded()
        val assistantId = Assistant().id
        store.update { it.copy(assistants = listOf(Assistant(id = assistantId))) }
        val manager = SkillManager(paths, store)

        // 内置技能来自 core 的 classpath 资源（原来在 app 的 assets 里）
        val builtins = manager.listSkills().filter { it.builtin }
        assertTrue("应解出内置技能: ${manager.listSkills().map { it.name }}", builtins.any { it.name == "skill-creator" })
        assertTrue(builtins.first { it.name == "skill-creator" }.skillFile.isFile)
        // 二次调用命中版本戳，不重复解
        val stampFile = File(manager.getBuiltinSkillsDir(), ".version")
        val stamp = stampFile.readText()
        manager.ensureBuiltinSkillsExtracted()
        assertEquals(stamp, stampFile.readText())

        // 用户技能优先，并列出无法识别的目录
        assertNotNull(manager.saveSkill("test-skill", skillMd))
        assertEquals(1, manager.listSkills().filter { !it.builtin }.size)
        assertTrue(manager.findSkill("test-skill")!!.skillDir.isDirectory)

        File(manager.getSkillsDir(), "broken-dir").mkdirs()
        val invalid = manager.listInvalidSkillDirs()
        assertEquals(listOf("broken-dir"), invalid.map { it.dirName })
        assertEquals(InvalidSkillReason.MissingSkillMd, invalid.first().reason)
        assertTrue(manager.deleteInvalidSkillDir("broken-dir"))
        assertTrue(manager.listInvalidSkillDirs().isEmpty())

        // 附属文件读写 + 路径穿越拒绝
        assertTrue(manager.saveSkillFile("test-skill", "assets/data.json", "{\"ok\":true}"))
        val attachment = File(manager.findSkill("test-skill")!!.skillDir, "assets/data.json")
        assertTrue(attachment.isFile)
        assertFalse(manager.saveSkillFile("test-skill", "../escaped.txt", "nope"))
        assertFalse(File(paths.filesDir, "escaped.txt").exists())
        assertTrue(manager.deleteSkillFile("test-skill", "assets/data.json"))
        assertFalse(attachment.exists())

        // 多文件原子写入会校验 SKILL.md 的 name 与目录名一致
        assertFalse(manager.saveSkillFileBytesAtomically("other-name", mapOf("SKILL.md" to skillMd.toByteArray())))
        assertTrue(manager.saveSkillFileBytesAtomically("atomic-skill", mapOf("SKILL.md" to skillMd.replace("test-skill", "atomic-skill").toByteArray())))
        assertNotNull(manager.findSkill("atomic-skill"))

        // 删除技能并清理助手上的启用状态
        store.update { s -> s.copy(assistants = s.assistants.map { it.copy(enabledSkills = setOf("test-skill", "atomic-skill")) }) }
        assertTrue(manager.deleteSkill(manager.findSkill("test-skill")!!))
        assertNull(manager.findSkill("test-skill"))
        assertEquals(setOf("atomic-skill"), store.settingsFlow.value.assistants.first().enabledSkills)
        // 内置技能只读
        assertFalse(manager.deleteSkill(manager.findSkill("skill-creator")!!))

        // 外部删目录后的幽灵技能名清理
        File(manager.getSkillsDir(), "atomic-skill").deleteRecursively()
        val remaining = manager.pruneOrphanedEnabledSkills()
        assertTrue(remaining.none { it.name == "atomic-skill" })
        assertEquals(emptySet<String>(), store.settingsFlow.value.assistants.first().enabledSkills)
    }

    @Test
    fun skillValidatorRejectsBadNames() {
        val cases = mapOf(
            "---\nname: \"\"\ndescription: x\n---" to SkillValidationError.MissingName,
            "---\nname: \" a \"\ndescription: x\n---" to SkillValidationError.NameHasSurroundingWhitespace,
            "---\nname: .hidden\ndescription: x\n---" to SkillValidationError.NameStartsWithDot,
            "---\nname: a/b\ndescription: x\n---" to SkillValidationError.NameHasInvalidChars,
            "---\nname: ok\ndescription: \"\"\n---" to SkillValidationError.MissingDescription,
            "---\nname: ${"a".repeat(65)}\ndescription: x\n---" to SkillValidationError.NameTooLong,
        )
        cases.forEach { (content, expected) ->
            val result = SkillValidator.validate(content)
            assertTrue("$content 应失败", result.isFailure)
            assertEquals(expected, (result.exceptionOrNull() as SkillValidationException).error)
        }
        assertEquals("ok", SkillValidator.validate("---\nname: ok\ndescription: x\n---").getOrNull())
    }

    @Test
    fun skillPathsRejectTraversal() {
        val root = File("build/tmp/skills-paths-test").getAbsoluteFile().apply { mkdirs() }
        assertNull(SkillPaths.resolveSkillDir(root, ".."))
        assertNull(SkillPaths.resolveSkillDir(root, "a/b"))
        assertNull(SkillPaths.resolveSkillDir(root, "  "))
        assertNotNull(SkillPaths.resolveSkillDir(root, "ok"))
        val skillDir = File(root, "ok").apply { mkdirs() }
        assertNotNull(SkillPaths.resolveSkillFile(skillDir, "sub/a.md"))
        assertNull(SkillPaths.resolveSkillFile(skillDir, "../outside"))
    }
}
