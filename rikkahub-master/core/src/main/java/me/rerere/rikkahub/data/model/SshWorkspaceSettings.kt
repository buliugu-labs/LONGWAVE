package me.rerere.rikkahub.data.model

import kotlinx.serialization.Serializable

// Windows 移植一期：workspace 模块（me.rerere.workspace.ssh）未迁移。
// 这里内联 SshAuthType / SshHostKey 两个叶子类型，保持 ssh_config 列的 JSON 格式兼容；
// workspace 模块迁移后应改回引用其权威定义并删除本文件内的重复声明。

enum class SshAuthType {
    PASSWORD,
    PRIVATE_KEY,
}

/** 信任的主机公钥 */
@Serializable
data class SshHostKey(
    /** 算法名, 如 ssh-ed25519 */
    val type: String,
    /** Base64 编码的公钥 blob */
    val key: String,
)

/**
 * SSH 工作区的持久化配置, 以 JSON 存在 workspaces.ssh_config 列。
 *
 * 凭据字段只存 SecretCipher 加密后的密文（Windows 端密钥存储实现待接）。
 */
@Serializable
data class SshWorkspaceSettings(
    val host: String,
    val port: Int = 22,
    val username: String,
    val authType: SshAuthType = SshAuthType.PASSWORD,
    /** 远程工作目录, 绝对路径 */
    val remoteDir: String,
    /** 用户确认过的主机公钥 */
    val hostKey: SshHostKey? = null,
    val encryptedPassword: String? = null,
    val encryptedPrivateKey: String? = null,
    val encryptedPassphrase: String? = null,
    /** 经跳板机连接; 为 null 表示直连, 旧数据没有这个字段 */
    val jumpHost: SshJumpHostSettings? = null,
)

/** 跳板机的持久化配置, 凭据同样只存密文 */
@Serializable
data class SshJumpHostSettings(
    val host: String,
    val port: Int = 22,
    val username: String,
    val authType: SshAuthType = SshAuthType.PASSWORD,
    /** 用户确认过的跳板机主机公钥, 和目标主机的分开保存 */
    val hostKey: SshHostKey? = null,
    val encryptedPassword: String? = null,
    val encryptedPrivateKey: String? = null,
    val encryptedPassphrase: String? = null,
)
