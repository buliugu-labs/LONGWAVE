package me.rerere.rikkahub.data.model

import kotlinx.serialization.Serializable

/**
 * 挂载进本地工作区 Rootfs 的共享存储目录, 以 JSON 列表存在 workspaces.storage_mounts 列。
 *
 * Windows 移植一期：删除了 Android 共享存储路径规范化逻辑
 * （sharedStorageRoot/normalizeStorageMountPath, 依赖 android.os.Environment），
 * workspace 功能（PRoot Rootfs）本身在二期移植。
 */
@Serializable
data class WorkspaceStorageMount(
    /** 共享存储上的绝对路径 */
    val path: String,
    /** AI 写入该目录时免强制审批 */
    val writable: Boolean = false,
)
