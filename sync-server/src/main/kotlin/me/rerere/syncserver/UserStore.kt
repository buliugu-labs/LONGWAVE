package me.rerere.syncserver

import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import org.mindrot.jbcrypt.BCrypt
import java.io.File
import java.io.IOException
import java.util.concurrent.locks.ReentrantReadWriteLock
import kotlin.concurrent.read
import kotlin.concurrent.write

/**
 * 用户存储：users.json 落盘（bcrypt 哈希 + 管理员标记），进程内缓存 + 读写锁。
 * 用户名限制为 [A-Za-z0-9_-]{2,64}，因为用户名直接当数据目录名用（per-user 隔离）。
 */
class UserStore(pathStr: String) {
    @Serializable
    data class UserEntry(
        val name: String,
        val hash: String,
        val admin: Boolean = false,
        val createdAt: Long = 0,
    )

    @Serializable
    private data class UsersFileData(val version: Int = 1, val users: List<UserEntry> = emptyList())

    private val file = File(pathStr)
    private val lock = ReentrantReadWriteLock()
    private var users: MutableMap<String, UserEntry> = LinkedHashMap()

    private val json = Json { prettyPrint = true; ignoreUnknownKeys = true }

    companion object {
        private val NAME_REGEX = Regex("[A-Za-z0-9_-]{2,64}")

        fun hashPassword(plain: String): String = BCrypt.hashpw(plain, BCrypt.gensalt(10))
        fun verifyPassword(plain: String, hash: String): Boolean =
            runCatching { BCrypt.checkpw(plain, hash) }.getOrDefault(false)
    }

    init {
        load()
    }

    private fun load() = lock.write {
        users.clear()
        if (file.isFile) {
            val text = file.readText().trim()
            if (text.isBlank()) return@write // 空文件（测试脚手架/意外中断）视为无用户
            val data = runCatching { json.decodeFromString<UsersFileData>(text) }
                .getOrElse {
                    // 落盘文件损坏时绝不静默清空：抛出让运维先手动备份修复
                    throw IOException("users.json at ${file.absolutePath} is corrupted: ${it.message}", it)
                }
            data.users.forEach { users[it.name] = it }
        }
    }

    private fun persist() {
        // 原子写：tmp + rename（对齐 Live Sync manifest 的做法）
        val tmp = File(file.parentFile ?: File("."), file.name + ".tmp")
        tmp.parentFile?.mkdirs()
        tmp.writeText(json.encodeToString(UsersFileData.serializer(), UsersFileData(users = users.values.toList())))
        if (!tmp.renameTo(file)) {
            file.delete()
            if (!tmp.renameTo(file)) throw IOException("failed to persist ${file.absolutePath}")
        }
    }

    /** 迁移 config 里的明文 users（已是 bcrypt 的直接保留），返回是否发生了变更 */
    fun importPlaintext(map: Map<String, String>): Boolean {
        if (map.isEmpty()) return false
        var changed = false
        lock.write {
            for ((name, pass) in map) {
                if (name !in users) {
                    if (!NAME_REGEX.matches(name)) {
                        System.err.println("[rikka-sync] skip invalid username in config: $name")
                        continue
                    }
                    val stored = if (pass.startsWith("\$2a\$") || pass.startsWith("\$2b\$") || pass.startsWith("\$2y\$"))
                        pass else hashPassword(pass)
                    users[name] = UserEntry(name, stored, admin = false, createdAt = System.currentTimeMillis())
                    changed = true
                }
            }
            if (changed) persist()
        }
        return changed
    }

    /** 幂等建号/改密：已存在则只更新密码 */
    fun upsert(name: String, password: String, admin: Boolean = false): UserEntry {
        require(NAME_REGEX.matches(name)) { "invalid username (allowed: [A-Za-z0-9_-]{2,64}): $name" }
        return lock.write {
            val old = users[name]
            val entry = UserEntry(
                name = name,
                hash = hashPassword(password),
                admin = admin || (old?.admin ?: false),
                createdAt = old?.createdAt ?: System.currentTimeMillis(),
            )
            users[name] = entry
            persist()
            entry
        }
    }

    fun verify(name: String, password: String): UserEntry? = lock.read {
        users[name]?.takeIf { verifyPassword(password, it.hash) }
    }

    fun list(): List<UserEntry> = lock.read { users.values.sortedBy { it.name } }
    fun get(name: String): UserEntry? = lock.read { users[name] }
    fun hasAdmins(): Boolean = lock.read { users.values.any { it.admin } }
    fun isEmpty(): Boolean = lock.read { users.isEmpty() }

    fun remove(name: String): Boolean = lock.write {
        if (users.remove(name) != null) { persist(); true } else false
    }
}
