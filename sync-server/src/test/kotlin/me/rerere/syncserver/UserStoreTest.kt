package me.rerere.syncserver

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class UserStoreTest {
    @get:Rule
    val tmp = TemporaryFolder()

    private fun store() = UserStore(tmp.newFile("users.json").absolutePath)

    @Test
    fun `upsert verify basics`() {
        val s = store()
        assertTrue(s.isEmpty())
        s.upsert("rikka", "secret123", admin = true)
        assertFalse(s.isEmpty())
        assertTrue(s.hasAdmins())
        assertNotNull(s.verify("rikka", "secret123"))
        assertEquals(null, s.verify("rikka", "wrong-pass"))
        assertEquals(null, s.verify("nope", "secret123"))
        // 同名再 upsert = 改密，admin 标记保留
        s.upsert("rikka", "newpass456", admin = false)
        assertEquals(null, s.verify("rikka", "secret123"))
        assertTrue(s.verify("rikka", "newpass456")!!.admin)
    }

    @Test
    fun `persist reload roundtrip`() {
        val path = tmp.newFile("users2.json").absolutePath
        UserStore(path).upsert("alice", "passphrase1", admin = false)
        val reloaded = UserStore(path)
        assertNotNull(reloaded.verify("alice", "passphrase1"))
        assertEquals(null, reloaded.verify("alice", "passphrase2"))
    }

    @Test
    fun `plaintext import migration`() {
        val path = tmp.newFile("users3.json").absolutePath
        val s = UserStore(path)
        assertTrue(s.importPlaintext(mapOf("bob" to "plaintext")))
        assertNotNull(s.verify("bob", "plaintext"))
        assertFalse(s.importPlaintext(mapOf("bob" to "plaintext"))) // 已存在不重复导入
    }

    @Test
    fun `invalid username rejected`() {
        val s = store()
        val bad = listOf("a", "with space", "../evil", "中文名", "a".repeat(65))
        for (name in bad) {
            try {
                s.upsert(name, "password1")
                throw AssertionError("should reject: $name")
            } catch (e: IllegalArgumentException) {
                // expected
            }
        }
    }
}
